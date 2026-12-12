"""Compare interpreter and Chaplain on isolated DMB boots and post-boot ticks."""

import argparse
from collections import Counter
import json
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import psutil

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import machine_slot
import winproc

MIB = 1024 * 1024
MC_READY = re.compile(r"^MC initialized at tick (\d+), wall_seconds=([\d.]+)$", re.MULTILINE)
HEADLESS = re.compile(r"^HEADLESS completed_ticks=(\d+) active_seconds=([\d.]+)$", re.MULTILINE)
PLAYING = re.compile(r"^ROUND playing tick=(\d+) ticks_to_playing=\d+ setup_seconds=([\d.]+)$", re.MULTILINE)
ROUND = re.compile(r"^ROUND simulated_ticks=(\d+) final_tick=(\d+) active_seconds=([\d.]+)$", re.MULTILINE)


def percentile(samples, ratio):
    return sorted(samples)[round((len(samples) - 1) * ratio)] if samples else None


def json_rows(output, label):
    return [json.loads(row) for row in re.findall(rf"^\[{label}\] (\{{.*\}})$", output, re.MULTILINE)]


def counter_delta(after, before):
    return {name: after[name] - initial for name, initial in before.items()}


def error_audit(output, first, final, run_directory):
    header = re.search(r"^AUDIT total=(\d+) distinct=(\d+) chain_rows=(\d+)$", output, re.MULTILINE)
    if header is None:
        raise SystemExit("VM did not publish its error audit")
    total, distinct, chain_rows = map(int, header.groups())
    fingerprints = [
        {key: row[key] for key in ("proc", "message", "callers", "count", "first_tick")}
        for row in map(json.loads, re.findall(r"^AUDIT-ERROR (\{.*\})$", output, re.MULTILINE))
    ]
    if len(fingerprints) != chain_rows or sum(row["count"] for row in fingerprints) != total:
        raise SystemExit("Error fingerprints do not reconcile with the VM audit")
    round_errors = list(map(json.loads, re.findall(r"^AUDIT-ROUND-ERROR (\{.*\})$", output, re.MULTILINE)))
    setup = sum(row["count"] for row in round_errors if row["tick"] <= first)
    playing = sum(row["count"] for row in round_errors if first < row["tick"] <= final)
    if setup + playing > total or any(row["tick"] > final for row in round_errors):
        raise SystemExit("Round error counts do not reconcile with the benchmark window")
    return {
        "distinct_proc_errors": distinct,
        "chain_rows": chain_rows,
        "boot_errors": total - setup - playing,
        "round_setup_errors": setup,
        "playing_errors": playing,
        "run_directory": run_directory,
        "fingerprints": fingerprints,
    }


def compare_audits(interpreter, chaplain):
    def counts(audit, use_chain):
        fingerprints = Counter()
        for row in audit["fingerprints"]:
            message = row["message"].replace(audit["run_directory"], "<run-dir>")
            chain = tuple(row["callers"]) if use_chain else ()
            fingerprints[row["proc"], message, chain] += row["count"]
        return fingerprints

    def delta(use_chain):
        baseline = counts(interpreter, use_chain)
        native = counts(chaplain, use_chain)
        return {"interpreter": sum((baseline - native).values()),
                "chaplain": sum((native - baseline).values())}

    return {"by_proc_and_message": delta(False), "including_call_chain": delta(True)}


def run_boot(options, enabled):
    available_mib = psutil.virtual_memory().available // MIB
    required_mib = options.memory_mib + 768
    if available_mib < required_mib:
        raise SystemExit(f"Another isolated boot needs {required_mib} MiB available. The host has {available_mib} MiB.")
    env = {name: value for name, value in os.environ.items()
           if not name.startswith(("RUSTYOND_", "DM_DEBUG_"))}
    env["RUSTYOND_SLOW_TICK_MS"] = "1"
    if options.max_words is not None:
        env["RUSTYOND_CHAPLAIN_MAX_WORDS"] = str(options.max_words)
    if options.compile_budget_ms is not None:
        env["RUSTYOND_CHAPLAIN_COMPILE_MS"] = str(options.compile_budget_ms)
    if options.profile_only:
        env["RUSTYOND_PROFILE_PROCS"] = "1"
        env["RUSTYOND_CHAPLAIN_PROFILE"] = "1"
    if enabled:
        env["RUSTYOND_CHAPLAIN"] = str(options.library)
        if not options.timing_only:
            env["RUSTYOND_CHAPLAIN_STATS"] = "1"
            if options.phase_timing:
                env["RUSTYOND_CHAPLAIN_PROFILE_PHASES"] = "1"
    command = [options.runtime, options.world, "--auto", "--boot", "--quiet",
               "--until-mc", str(options.tick_limit)]
    if options.steady_ticks:
        command.extend(["--serve", str(options.steady_ticks)])
    if options.round_ticks:
        command.extend(["--headless-round", str(options.tick_limit), "--round-sim", str(options.round_ticks)])
        if options.round_debug_field:
            command.extend(["--round-debug-field", options.round_debug_field])
    with tempfile.TemporaryDirectory(prefix="chaplain-boot-") as directory:
        work = Path(directory)
        for relative, source in options.assets:
            target = work / relative
            if source.is_dir():
                shutil.copytree(source, target, dirs_exist_ok=True)
            else:
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(source, target)
        shutil.copytree(options.seed, work, dirs_exist_ok=True)
        peak = 0
        deadline = time.monotonic() + options.timeout
        with tempfile.TemporaryFile() as logs:
            mode = "Chaplain" if enabled else "interpreter"
            print(f"Starting isolated {mode} boot", file=sys.stderr, flush=True)
            with winproc.popen(command, cwd=work, env=env, stdout=logs, stderr=logs,
                              creationflags=getattr(subprocess, "BELOW_NORMAL_PRIORITY_CLASS", 0)) as process:
                try:
                    child = psutil.Process(process.pid)
                    while process.poll() is None:
                        try:
                            memory = child.memory_info()
                        except psutil.NoSuchProcess:
                            break
                        peak = max(peak, getattr(memory, "peak_wset", memory.rss))
                        if peak > options.memory_mib * MIB:
                            raise SystemExit(f"Stopped boot above {options.memory_mib} MiB RSS")
                        if time.monotonic() > deadline:
                            raise SystemExit(f"Stopped boot after {options.timeout} seconds")
                        try:
                            process.wait(timeout=0.25)
                        except subprocess.TimeoutExpired:
                            pass
                finally:
                    if process.poll() is None:
                        process.kill()
                    process.wait()
            logs.seek(0)
            output = logs.read().decode("utf-8", errors="replace")
    ready = MC_READY.search(output)
    if not ready:
        timed_out = re.search(r"^MC initialization timeout at tick \d+.*$", output, re.MULTILINE)
        status = timed_out[0] if timed_out else f"return code {process.returncode}"
        raise SystemExit(f"Boot did not reach MC initialization ({status})")
    if process.returncode:
        round_error = re.search(r"^ROUND error: (.+)$", output, re.MULTILINE)
        status = round_error[1] if round_error else f"return code {process.returncode}"
        raise SystemExit(f"VM did not complete the benchmark ({status})")
    playing = PLAYING.search(output) if options.round_ticks else None
    requested_ticks = options.round_ticks or options.steady_ticks
    completion = (ROUND if options.round_ticks else HEADLESS).search(output) if requested_ticks else None
    if requested_ticks and (not completion or int(completion[1]) != requested_ticks):
        raise SystemExit("VM did not complete the requested steady ticks")
    if options.round_ticks and (not playing or int(completion[2]) - int(playing[1]) != requested_ticks):
        raise SystemExit("VM did not complete a fixed tick window in playing state")
    jit = re.search(r"^\[chaplain\] (compiled=\d+(?: [a-z_]+=\d+)+)$", output, re.MULTILINE)
    if enabled and not options.timing_only and not jit:
        raise SystemExit("Chaplain did not publish statistics for the completed boot")
    if enabled and options.timing_only and re.search(r"^\[chaplain\]", output, re.MULTILINE):
        raise SystemExit("Chaplain reported a backend error during the timing-only boot")
    jit_stats = dict((key, int(value)) for key, value in
                     (pair.split("=") for pair in jit[1].split())) if jit else {}
    reasons = json_rows(output, "chaplain-reasons")
    if reasons:
        jit_stats["reasons"] = reasons[-1]
    if options.profile_only:
        profile_output = output[completion.end():] if completion else output
        profile = [row for row in json_rows(profile_output, "chaplain-profile") if row["profiled_procedures"]]
        if not profile:
            raise SystemExit("The interpreter did not publish an eligibility profile")
        print(json.dumps(profile[-1], indent=2), flush=True)
        return {}
    timings = json_rows(output, "chaplain-timing")
    if timings:
        jit_stats["phase_timing"] = timings[-1]
    profiles = json_rows(output, "chaplain-procedures")
    if profiles:
        jit_stats["procedures"] = profiles[-1]["procedures"]
    if enabled and options.phase_timing and not timings:
        raise SystemExit("Chaplain did not publish its phase timings")
    tick_rows = json_rows(output, "slow-tick")
    ticks = [row["active_us"] for row in tick_rows if row["mode"] == "boot"]
    result = {
        "chaplain": enabled, "mc_tick": int(ready[1]), "wall_s": float(ready[2]),
        "peak_rss_mib": round(peak / MIB, 1),
        "runtime_errors": len(re.findall(r"^runtime error:", output, re.MULTILINE)),
        "ticks_ge_1ms": len(ticks), "p90_of_ticks_ge_1ms_us": percentile(ticks, 0.9),
        "max_tick_us": max(ticks, default=None), **jit_stats,
    }
    if completion:
        checkpoint = "playing" if playing else "boot"
        tick_mode = "playing" if playing else "headless"
        seconds = float(completion[3] if playing else completion[2])
        post_ticks = [row["active_us"] for row in tick_rows if row["mode"] == tick_mode]
        steady = {
            "ticks": requested_ticks, "active_s": seconds,
            "ticks_per_second": requested_ticks / seconds if seconds else None,
            "ticks_ge_1ms": len(post_ticks),
            "p90_of_ticks_ge_1ms_us": percentile(post_ticks, 0.9),
            "max_tick_us": max(post_ticks, default=None),
        }
        if playing:
            first, final = int(playing[1]), int(completion[2])
            audit_rows = map(json.loads, re.findall(r"^AUDIT-FIRE (\{.*\})$", output, re.MULTILINE))
            audits = [row for row in audit_rows if first < row["tick"] <= final]
            audit_errors = re.search(r"^AUDIT total=(\d+)", output, re.MULTILINE)
            steady.update(
                start_tick=first, final_tick=final, setup_s=float(playing[2]),
                audited_calls=sum(sum((row["calls"] or {}).values()) for row in audits),
                queue_returns=sum(row["queue_returns"] for row in audits),
                queue_failures=sum(row["queue_failures"] for row in audits),
            )
            if audit_errors:
                result["runtime_errors"] = int(audit_errors[1])
            if options.audit_errors:
                result["error_audit"] = error_audit(output, first, final, work.name)
        checkpoint_stats = json_rows(output, f"chaplain-{checkpoint}")
        if enabled and not options.timing_only:
            if not checkpoint_stats:
                raise SystemExit(f"Chaplain did not publish its {checkpoint} checkpoint")
            steady["chaplain"] = counter_delta(jit_stats, checkpoint_stats[-1])
        if timings:
            checkpoint_times = json_rows(output, f"chaplain-{checkpoint}-timing")
            if not checkpoint_times:
                raise SystemExit(f"Chaplain did not publish phase timing at {checkpoint} checkpoint")
            steady["phase_timing"] = counter_delta(timings[-1], checkpoint_times[-1])
        if profiles:
            checkpoint_profiles = json_rows(output, f"chaplain-{checkpoint}-procedures")
            if not checkpoint_profiles:
                raise SystemExit(f"Chaplain did not publish procedure profiles at {checkpoint} checkpoint")
            initial = {proc["proc"]: proc["work"] for proc in checkpoint_profiles[-1]["procedures"]}
            steady["procedures"] = [
                {**proc, "work": counter_delta(proc["work"], initial.get(proc["proc"], {}))
                 if proc["proc"] in initial else proc["work"]}
                for proc in jit_stats["procedures"]
            ]
        result["steady"] = steady
    print(json.dumps(result), flush=True)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime", required=True, type=Path)
    parser.add_argument("--library", type=Path)
    parser.add_argument("--seed", required=True, type=Path,
                        help="read-only input folder with DMB, RSC and offline config")
    parser.add_argument("--asset-root", type=Path, help="directory containing selected runtime assets")
    parser.add_argument("--asset", action="append", type=Path, default=[],
                        help="copy this relative asset path into each disposable run")
    parser.add_argument("--world", default="tgstation.dmb", help="DMB filename under the seed folder")
    parser.add_argument("--pairs", type=int, default=3)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--profile-only", action="store_true",
                      help="rank eligibility blockers in one proc-profiled interpreter boot")
    mode.add_argument("--coverage-only", action="store_true",
                      help="report diagnostics in one Chaplain-enabled boot")
    mode.add_argument("--timing-only", action="store_true",
                      help="compare boots without Chaplain statistics or diagnostic timers")
    parser.add_argument("--timeout", type=int, default=120)
    parser.add_argument("--tick-limit", type=int, default=5000)
    parser.add_argument("--memory-mib", type=int, default=4096)
    tick_window = parser.add_mutually_exclusive_group()
    tick_window.add_argument("--steady-ticks", type=int, default=0,
                        help="post-initialization ticks to run without a game listener")
    tick_window.add_argument("--round-ticks", type=int, default=0,
                        help="run this many ticks in playing state using the headless round driver")
    parser.add_argument("--round-debug-field", help="GLOB field used by the headless round driver")
    parser.add_argument("--audit-errors", action="store_true",
                        help="report error fingerprints and call chains from the headless round audit")
    parser.add_argument("--max-words", type=int, help="override Chaplain's procedure word limit")
    parser.add_argument("--compile-budget-ms", type=int, help="override Chaplain's cumulative compile budget")
    parser.add_argument("--phase-timing", action="store_true",
                        help="measure native lookup, frame preparation, callbacks and writeback")
    options = parser.parse_args()
    options.runtime = options.runtime.resolve(strict=True)
    if not options.profile_only:
        if options.library is None:
            parser.error("--library is required for paired boots")
        options.library = options.library.resolve(strict=True)
    options.seed = options.seed.resolve(strict=True)
    if bool(options.asset_root) != bool(options.asset):
        parser.error("--asset-root and at least one --asset must be supplied together")
    options.assets = []
    if options.asset_root:
        asset_root = options.asset_root.resolve(strict=True)
        for relative in options.asset:
            if relative == Path(".") or relative.is_absolute() or relative.anchor or ".." in relative.parts:
                parser.error("--asset needs a relative file or directory under --asset-root")
            source = (asset_root / relative).resolve(strict=True)
            if not source.is_relative_to(asset_root):
                parser.error("--asset must resolve inside --asset-root")
            options.assets.append((relative, source))
    if Path(options.world).name != options.world or not (options.seed / options.world).is_file():
        parser.error("--world must identify a DMB filename directly under --seed")
    if min(options.pairs, options.timeout, options.tick_limit, options.memory_mib) <= 0:
        parser.error("benchmark limits must be positive")
    if min(options.steady_ticks, options.round_ticks) < 0:
        parser.error("tick counts cannot be negative")
    if options.round_debug_field and not options.round_ticks:
        parser.error("--round-debug-field requires --round-ticks")
    if options.audit_errors and (not options.round_ticks or options.profile_only):
        parser.error("--audit-errors requires a headless round with benchmark reporting")
    if options.max_words is not None and not 1 <= options.max_words <= 1024:
        parser.error("--max-words needs a value from 1 through 1024")
    if options.compile_budget_ms is not None and not 1 <= options.compile_budget_ms <= 500:
        parser.error("--compile-budget-ms needs a value from 1 through 500")
    if options.phase_timing and (options.profile_only or options.timing_only):
        parser.error("--phase-timing needs Chaplain diagnostic reporting")
    runs = {True: [], False: []}
    with machine_slot.acquire("tgboot", None):
        if options.profile_only or options.coverage_only:
            run_boot(options, enabled=options.coverage_only)
            return
        for pair in range(options.pairs):
            for enabled in (bool(pair % 2), not bool(pair % 2)):
                runs[enabled].append(run_boot(options, enabled))
    summary = {}
    for enabled, name in ((False, "interpreter"), (True, "chaplain")):
        summary[f"median_{name}_wall_s"] = statistics.median(run["wall_s"] for run in runs[enabled])
        if options.steady_ticks or options.round_ticks:
            summary[f"median_{name}_steady_s"] = statistics.median(
                run["steady"]["active_s"] for run in runs[enabled])
    if options.audit_errors:
        summary["unmatched_audit_events"] = [
            compare_audits(baseline["error_audit"], native["error_audit"])
            for baseline, native in zip(runs[False], runs[True], strict=True)
        ]
    print(json.dumps(summary))


if __name__ == "__main__":
    main()
