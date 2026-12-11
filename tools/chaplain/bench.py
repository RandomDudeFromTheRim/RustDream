"""Compare interpreter and Chaplain on isolated DMB boots and post-boot ticks."""

import argparse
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


def percentile(samples, ratio):
    return sorted(samples)[round((len(samples) - 1) * ratio)] if samples else None


def json_rows(output, label):
    return [json.loads(row) for row in re.findall(rf"^\[{label}\] (\{{.*\}})$", output, re.MULTILINE)]


def counter_delta(after, before):
    return {name: after[name] - initial for name, initial in before.items()}


def run_boot(options, enabled):
    if psutil.virtual_memory().available < (options.memory_mib + 768) * MIB:
        raise SystemExit("Insufficient available memory for another isolated boot")
    env = {name: value for name, value in os.environ.items()
           if not name.startswith(("RUSTYOND_", "DM_DEBUG_"))}
    env["RUSTYOND_SLOW_TICK_MS"] = "1"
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
    with tempfile.TemporaryDirectory(prefix="chaplain-boot-") as directory:
        work = Path(directory)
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
    if process.returncode or not ready:
        timed_out = re.search(r"^MC initialization timeout at tick \d+.*$", output, re.MULTILINE)
        status = timed_out[0] if timed_out else f"return code {process.returncode}"
        raise SystemExit(f"Boot did not reach MC initialization ({status})")
    headless = HEADLESS.search(output)
    if options.steady_ticks and (not headless or int(headless[1]) != options.steady_ticks):
        raise SystemExit("VM did not complete the requested post-boot ticks")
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
        profile_output = output[headless.end():] if options.steady_ticks else output
        profile = [row for row in json_rows(profile_output, "chaplain-profile") if row["profiled_procedures"]]
        if not profile:
            raise SystemExit("The interpreter did not publish an eligibility profile")
        print(json.dumps(profile[-1], indent=2), flush=True)
        return {}
    timings = json_rows(output, "chaplain-timing")
    if timings:
        jit_stats["phase_timing"] = timings[-1]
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
    if headless:
        seconds = float(headless[2])
        post_ticks = [row["active_us"] for row in tick_rows if row["mode"] == "headless"]
        steady = {
            "ticks": int(headless[1]), "active_s": seconds,
            "ticks_per_second": int(headless[1]) / seconds if seconds else None,
            "ticks_ge_1ms": len(post_ticks),
            "p90_of_ticks_ge_1ms_us": percentile(post_ticks, 0.9),
            "max_tick_us": max(post_ticks, default=None),
        }
        boot_stats = json_rows(output, "chaplain-boot")
        if enabled and not options.timing_only:
            if not boot_stats:
                raise SystemExit("Chaplain did not publish its boot checkpoint")
            steady["chaplain"] = counter_delta(jit_stats, boot_stats[-1])
        if timings:
            boot_times = json_rows(output, "chaplain-boot-timing")
            if not boot_times:
                raise SystemExit("Chaplain did not publish phase timing at boot completion")
            steady["phase_timing"] = counter_delta(timings[-1], boot_times[-1])
        result["steady"] = steady
    print(json.dumps(result), flush=True)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime", required=True, type=Path)
    parser.add_argument("--library", type=Path)
    parser.add_argument("--seed", required=True, type=Path,
                        help="read-only input folder with DMB, RSC and offline config")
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
    parser.add_argument("--steady-ticks", type=int, default=0,
                        help="post-initialization ticks to run without a game listener")
    parser.add_argument("--phase-timing", action="store_true",
                        help="measure native lookup, frame preparation, callbacks and writeback")
    options = parser.parse_args()
    options.runtime = options.runtime.resolve(strict=True)
    if not options.profile_only:
        if options.library is None:
            parser.error("--library is required for paired boots")
        options.library = options.library.resolve(strict=True)
    options.seed = options.seed.resolve(strict=True)
    if Path(options.world).name != options.world or not (options.seed / options.world).is_file():
        parser.error("--world must identify a DMB filename directly under --seed")
    if min(options.pairs, options.timeout, options.tick_limit, options.memory_mib) <= 0:
        parser.error("benchmark limits must be positive")
    if options.steady_ticks < 0:
        parser.error("--steady-ticks cannot be negative")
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
        if options.steady_ticks:
            summary[f"median_{name}_steady_s"] = statistics.median(
                run["steady"]["active_s"] for run in runs[enabled])
    print(json.dumps(summary))


if __name__ == "__main__":
    main()
