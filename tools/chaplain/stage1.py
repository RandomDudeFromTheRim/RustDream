"""Verify native execution and interpreter exits for the compiled numeric DMB fixture."""

import argparse
import json
import os
import re
import statistics
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / "tools" / "scripts"))
import winproc


def run(command, env):
    result = winproc.run(command, env=env, capture_output=True, text=True, errors="replace", timeout=30)
    if result.returncode:
        raise SystemExit("\n".join((result.stdout + result.stderr).splitlines()[-40:]))
    return result


def compare(command, indices, baseline, enabled):
    command = [*command, "--quiet", "--exec-seq", ",".join(indices)]
    interpreted = run(command, baseline)
    native = run(command, enabled)
    lines = re.findall(r"^SEQ proc\[.*$", native.stdout, re.MULTILINE)
    if len(lines) != len(indices) or lines != re.findall(r"^SEQ proc\[.*$", interpreted.stdout, re.MULTILINE):
        raise SystemExit(f"Native and interpreter results differ\n{interpreted.stdout[-1600:]}\n{native.stdout[-1600:]}")
    return execution_stats(native)


def execution_stats(result):
    stats = re.search(r"^\[chaplain\] (compiled=\d+(?: [a-z_]+=\d+)+)$", result.stderr, re.MULTILINE)
    if stats is None:
        raise SystemExit(f"Chaplain did not report execution statistics\n{result.stderr[-1600:]}")
    counters = {name: int(value) for name, value in (pair.split("=") for pair in stats[1].split())}
    reasons = re.search(r"^\[chaplain-reasons\] (\{.*\})$", result.stderr, re.MULTILINE)
    if reasons is None:
        raise SystemExit("Chaplain did not report eligibility and exit reasons")
    breakdown = json.loads(reasons[1])
    if (sum(breakdown["field_exits"].values()) != counters["field_guards"]
            or (sum(site["count"] for site in breakdown["field_exit_sites"])
                + breakdown["other_field_exit_sites"] != counters["field_guards"])
            or sum(breakdown["rejections"].values()) + breakdown["other_rejections"] != counters["rejected"]):
        raise SystemExit(f"Chaplain reasons do not reconcile with aggregate counters: {breakdown}")
    procedure_rows = re.search(r"^\[chaplain-procedures\] (\{.*\})$", result.stderr, re.MULTILINE)
    if procedure_rows:
        rows = [proc["work"] for proc in json.loads(procedure_rows[1])["procedures"]]
        for key in ("guards", "call_resumes", "call_guards", "exits", "call_handoffs"):
            if sum(row[key] for row in rows) != counters[key]:
                raise SystemExit(f"Chaplain per-procedure {key} did not match the aggregate count")
        if sum(row["entries"] + row["call_resumes"] for row in rows) != counters["entered"]:
            raise SystemExit("Chaplain per-procedure entries did not match the aggregate count")
    return counters


def verify_scheduler(runtime, dmb, baseline, enabled):
    command = [runtime, dmb, "--auto"]
    proc_list = run(command, baseline).stdout
    procedures = {name: index for index, name in re.findall(r"^proc\[(\d+)\] path=/proc/(w_go|w_get)\b", proc_list, re.MULTILINE)}
    group = [procedures["w_go"], *([procedures["w_get"]] * 12)]
    command += ["--quiet", "--exec-seq", ",".join(group * 2), "--exec-seq-until", "s0;r="]
    for env in (baseline, enabled):
        result = run(command, env)
        lines = re.findall(r"^SEQ proc\[.*$", result.stdout, re.MULTILINE)
        expected = f"SEQ proc[{procedures['w_get']}] -> s0;r=2000000; (tag 0x06)"
        warnings = (result.stdout + result.stderr).count("Infinite loop suspected--switching proc to background.")
        if len(lines) < len(group) * 2 or lines[len(group) - 1] != expected or lines[-1] != expected or warnings != 2:
            raise SystemExit(f"The scheduler fixture did not park and finish in the expected order\n{result.stdout[-1600:]}\n{result.stderr[-1600:]}")
    stats = execution_stats(result)
    if stats["entered"] != 1 or stats["exits"] != 1 or stats["loop_promotions"] != 1:
        raise SystemExit(f"The scheduled loop was not warmed and resumed through the interpreter: {stats}")
    return stats


def verify_reads(runtime, dmb, baseline, enabled, helper, checks, exits):
    command = [runtime, dmb, "--auto"]
    proc_list = run(command, baseline).stdout
    procedures = {name: index for index, name in re.findall(r"^proc\[(\d+)\] path=/proc/(t\d+)\b", proc_list, re.MULTILINE)}
    stats = compare(command, [procedures[f"t{i}"] for i in range(1, checks + 1)], baseline, enabled)
    if stats.get(f"{helper}_reads", 0) < 3 or stats.get(f"{helper}_guards", 0) != exits or stats["exits"] != exits:
        raise SystemExit(f"The {helper} fixture did not exercise numeric reads and precise exits: {stats}")
    return stats


def verify_calls(runtime, dmb, baseline, enabled):
    command = [runtime, dmb, "--auto"]
    proc_list = run(command, baseline).stdout
    names = r"t[123]|yield_begin|yield_status"
    procedures = {name: index for index, name in re.findall(rf"^proc\[(\d+)\] path=/proc/({names})\b", proc_list, re.MULTILINE)}
    for name in ("t1", "t2", "t3"):
        seen = compare(command, [procedures[name]], baseline, enabled)
        if (seen.get("call_handoffs"), seen.get("call_resumes"), seen.get("call_guards")) != (
            2, 1 + int(name == "t1"), int(name == "t2")
        ):
            raise SystemExit(f"The direct call did not exercise the expected continuation for {name}: {seen}")
    follow = [procedures["yield_begin"], procedures["yield_status"]]
    command += ["--quiet", "--exec-seq", ",".join(follow), "--exec-seq-until", "done:"]
    expected = f"SEQ proc[{procedures['yield_status']}] -> done:23:2 (tag 0x06)"
    for env in (baseline, enabled):
        result = run(command, env)
        if expected not in result.stdout.splitlines():
            raise SystemExit(f"The suspended direct call did not finish once: {result.stdout[-1600:]}")
    stats = execution_stats(result)
    if (stats.get("call_handoffs"), stats.get("call_resumes"), stats.get("call_guards")) != (2, 1, 0):
        raise SystemExit(f"The direct call did not suspend through the interpreter: {stats}")
    return stats


def verify_parent_calls(runtime, dmb, baseline, enabled):
    command = [runtime, dmb, "--auto"]
    proc_list = run(command, baseline).stdout
    names = r"t[1234]|yield_begin|yield_status"
    procedures = {name: index for index, name in re.findall(rf"^proc\[(\d+)\] path=/proc/({names})\b", proc_list, re.MULTILINE)}
    for name, handoffs, resumes, guards in (("t1", 1, 1, 0), ("t2", 1, 0, 1), ("t3", 2, 2, 0), ("t4", 1, 0, 0)):
        stats = compare(command, [procedures[name]], baseline, enabled)
        if (stats["parent_handoffs"], stats["call_resumes"], stats["call_guards"]) != (handoffs, resumes, guards):
            raise SystemExit(f"The parent call did not exercise the expected boundary for {name}: {stats}")
    follow = [procedures["yield_begin"], procedures["yield_status"]]
    command += ["--quiet", "--exec-seq", ",".join(follow), "--exec-seq-until", "done:"]
    expected = f"SEQ proc[{procedures['yield_status']}] -> done:5:1 (tag 0x06)"
    for env in (baseline, enabled):
        result = run(command, env)
        if expected not in result.stdout.splitlines():
            raise SystemExit("The suspended parent call did not finish once")
    stats = execution_stats(result)
    if (stats["parent_handoffs"], stats["call_resumes"], stats["call_guards"]) != (1, 0, 0):
        raise SystemExit(f"The parent call did not suspend through the interpreter: {stats}")
    return stats


def verify_nulls(runtime, dmb, baseline, enabled):
    command = [runtime, dmb, "--auto"]
    proc_list = run(command, baseline).stdout
    procedures = {name: index for index, name in re.findall(r"^proc\[(\d+)\] path=/proc/(t[123])\b", proc_list, re.MULTILINE)}
    stats = compare(command, [procedures[name] for name in ("t1", "t2", "t3")], baseline, enabled)
    if stats.get("null_arg_entries", 0) < 7 or stats["guards"] or stats["exits"] != 1:
        raise SystemExit(f"The isnull fixture did not exercise native truth tests and the numeric-only fallback: {stats}")
    return stats


def verify_argument_writes(runtime, dmb, baseline, enabled):
    command = [runtime, dmb, "--auto"]
    proc_list = run(command, baseline).stdout
    procedures = {name: index for index, name in re.findall(r"^proc\[(\d+)\] path=/proc/(t[1234])\b", proc_list, re.MULTILINE)}
    stats = compare(command, [procedures[name] for name in ("t1", "t2", "t3", "t4")], baseline, enabled)
    if (stats.get("argument_writebacks", 0) != 6 or stats["exits"] != 1
            or stats["call_resumes"] != 1 or stats["call_guards"] != 1):
        raise SystemExit(f"The argument fixture missed writeback, call resumption, or guarded replacement: {stats}")
    return stats


def verify_return_slot(runtime, dmb, baseline, enabled):
    command = [runtime, dmb, "--auto"]
    proc_list = run(command, baseline).stdout
    procedures = {name: index for index, name in re.findall(r"^proc\[(\d+)\] path=/proc/(t[12345])\b", proc_list, re.MULTILINE)}
    stats = compare(command, [procedures[name] for name in ("t1", "t2", "t3", "t4", "t5")], baseline, enabled)
    if (stats.get("dot_writebacks", 0) != 5 or stats["parent_handoffs"] != 1
            or stats["call_resumes"] != 2 or stats["call_guards"] != 1 or stats["exits"] != 1):
        raise SystemExit(f"The return-slot fixture missed native writeback or mixed calls: {stats}")
    return stats


def verify_tagged(runtime, dmb, baseline, enabled):
    command = [runtime, dmb, "--auto"]
    proc_list = run(command, baseline).stdout
    names = r"t[123456]|yield_begin|yield_status"
    procedures = {name: index for index, name in re.findall(rf"^proc\[(\d+)\] path=/proc/({names})\b", proc_list, re.MULTILINE)}
    stats = compare(command, [procedures[f"t{i}"] for i in range(1, 7)], baseline, enabled)
    if (stats.get("tagged_entries", 0) < 17 or stats.get("tagged_ops", 0) < 18
            or stats["exits"] < 2 or stats["call_resumes"] < 2 or stats["call_guards"] < 1):
        raise SystemExit(f"The tagged fixture missed native payload handling or guarded effects: {stats}")
    follow = [procedures["yield_begin"], procedures["yield_status"]]
    command += ["--quiet", "--exec-seq", ",".join(follow), "--exec-seq-until", "done:"]
    expected = f"SEQ proc[{procedures['yield_status']}] -> done:11:10:1 (tag 0x06)"
    for env in (baseline, enabled):
        result = run(command, env)
        if expected not in result.stdout.splitlines():
            raise SystemExit("The suspended call with a list operand did not finish once")
    suspended = execution_stats(result)
    if suspended.get("tagged_entries") != 1 or suspended["call_handoffs"] != 1:
        raise SystemExit(f"The tagged call did not reach the interpreter's sleep path: {suspended}")
    return stats


def verify_methods(runtime, dmb, baseline, enabled):
    command = [runtime, dmb, "--auto"]
    proc_list = run(command, baseline).stdout
    names = r"t[123456]|yield_begin|yield_discard_begin|yield_status"
    procedures = {name: index for index, name in re.findall(rf"^proc\[(\d+)\] path=/proc/({names})\b", proc_list, re.MULTILINE)}
    for name in ("t1", "t2", "t3", "t4", "t5", "t6"):
        stats = compare(command, [procedures[name]], baseline, enabled)
        if (stats["method_handoffs"], stats["call_resumes"], stats["call_guards"]) != (
            1, int(name in ("t1", "t2", "t3", "t6")), int(name == "t5")
        ):
            raise SystemExit(f"The method fixture missed native dispatch or resumption for {name}: {stats}")
    for begin, output in (("yield_begin", "3:12:1"), ("yield_discard_begin", "3:1")):
        follow = [procedures[begin], procedures["yield_status"]]
        yielding = [*command, "--quiet", "--exec-seq", ",".join(follow), "--exec-seq-until", "done:"]
        expected = f"SEQ proc[{procedures['yield_status']}] -> done:{output} (tag 0x06)"
        for env in (baseline, enabled):
            result = run(yielding, env)
            if expected not in result.stdout.splitlines():
                raise SystemExit("The suspended method did not return after applying its effect once")
        suspended = execution_stats(result)
        if (suspended["method_handoffs"], suspended["call_resumes"], suspended["call_guards"]) != (1, 0, 0):
            raise SystemExit(f"The method fixture missed the interpreter sleep path: {suspended}")
    return stats


def verify_src(runtime, dmb, baseline, enabled):
    command = [runtime, dmb, "--auto"]
    procs = {name: index for index, name in re.findall(
        r"^proc\[(\d+)\] path=/proc/(t[1234])\b", run(command, baseline).stdout, re.MULTILINE
    )}
    for name, entries, handoffs in (("t4", 0, 0), ("t1", 1, 0), ("t2", 1, 1), ("t3", 1, 1)):
        if name not in procs:
            raise SystemExit(f"The src DMB did not contain {name}")
        stats = compare(command, [procs[name]], baseline, enabled)
        if (stats["tagged_entries"], stats["call_handoffs"], stats["call_resumes"]) != (entries, handoffs, 0):
            raise SystemExit(f"The src fixture took an unexpected execution path for {name}: {stats}")
    return stats


def verify_admission(runtime, dm_compiler, baseline, enabled, timing_runs):
    with tempfile.TemporaryDirectory(prefix="chaplain-admission-") as directory:
        source = Path(directory) / "admission.dme"
        procs = "".join(f"/proc/f{i}(x)\n\treturn x + {i + 1}\n" for i in range(65))
        large_body = "\ttotal += 1\n" * 80
        fill = "".join(f"\t\tsum += f{i}(i)\n" for i in range(64))
        source.write_text(procs + """\
/proc/rejected(x)
	var/list/items = list(x)
	return items[1]

/proc/check_admission()
	var/sum = 0
	for(var/i in 1 to 40)
		sum += rejected(i)
	for(var/i in 1 to 32)
""" + fill + """\
	for(var/i in 1 to 40)
		sum += f0(i)
		sum += f64(i)
	return sum

/proc/passthrough(x)
	return x

/proc/measure_rejected()
	var/sum = 0
	for(var/i in 1 to 200000)
		sum += passthrough(1)
	return sum

/proc/check_cooldown()
	var/sum = 0
	for(var/i in 1 to 32)
		sum += f0(i)
	for(var/i in 1 to 340)
		sum += f0(null)
	for(var/i in 1 to 256)
		sum += f0(i)
	return sum

/proc/resume_after_batch(x)
	return nested_batch(x) + x

/proc/nested_batch(x)
	if(x == 2)
		var/list/items = list(x)
		for(var/i in 1 to 70)
			resume_after_batch(null)
		return items[1] + 1
	return 3

/proc/check_cooldown_resume()
	for(var/i in 1 to 31)
		resume_after_batch(1)
	return resume_after_batch(2) + 1

/proc/large_numeric(x)
	var/total = x
""" + large_body + """\
	return total

/proc/check_large_body()
	var/sum = 0
	for(var/i in 1 to 32)
		sum += large_numeric(i)
	return sum
""", encoding="ascii")
        build = winproc.run([dm_compiler, source.name], cwd=directory, env=baseline,
                            capture_output=True, text=True, errors="replace", timeout=30)
        dmb = source.with_suffix(".dmb")
        if build.returncode or not dmb.exists():
            raise SystemExit(f"Admission budget fixture failed to compile\n{build.stdout[-1600:]}\n{build.stderr[-1600:]}")
        source_command = [runtime, dmb, "--auto"]
        names = r"check_admission|measure_rejected|check_cooldown|check_cooldown_resume|check_large_body"
        proc_dump = run(source_command, baseline).stdout
        procs = {name: index for index, name in re.findall(
            rf"^proc\[(\d+)\] path=/proc/({names})\b", proc_dump, re.MULTILINE
        )}
        profiled = enabled | {"RUSTYOND_CHAPLAIN_PROFILE_PHASES": "1"}
        command = [*source_command, "--quiet", "--exec", procs["check_admission"]]
        for env in (baseline, profiled):
            result = run(command, env)
            if "EXEC ok result=105452 (tag 0x2a)" not in result.stdout.splitlines():
                raise SystemExit(f"Admission budget fixture result differs: {result.stdout[-1600:]}")
        stats = execution_stats(result)
        timing = phase_timing(result)
        if (stats["compiled"], stats["rejected"], stats["entered"]) != (64, 1, 104):
            raise SystemExit(f"Chaplain did not retain admitted procedures after exhausting its budget: {stats}")
        if (timing["lookup_budget_exhausted_checks"], timing["lookup_rejected_checks"],
                timing["lookup_compiled_checks"]) != (40, 8, 40):
            raise SystemExit(f"Chaplain did not bypass the expected budget and rejection checks: {timing}")
        if timing_runs:
            command = [*source_command, "--quiet", "--exec", procs["measure_rejected"]]
            measurements = []
            elapsed_ms = []
            unprofiled = enabled.copy()
            unprofiled.pop("RUSTYOND_CHAPLAIN_STATS", None)
            unprofiled.pop("RUSTYOND_CHAPLAIN_PROFILE_PHASES", None)
            for _ in range(timing_runs):
                result = run(command, profiled)
                timing = phase_timing(result)
                if ("EXEC ok result=200000 (tag 0x2a)" not in result.stdout.splitlines()
                        or timing["lookup_rejected_checks"] != 199_968):
                    raise SystemExit(f"The cached-rejection timing run did different work: {timing}")
                measurements.append(timing["lookup_rejected_ns"] / timing["lookup_rejected_checks"])
                start = time.perf_counter_ns()
                plain = run(command, unprofiled)
                elapsed_ms.append((time.perf_counter_ns() - start) / 1e6)
                if "EXEC ok result=200000 (tag 0x2a)" not in plain.stdout.splitlines():
                    raise SystemExit("The uninstrumented cached-rejection run did different work")
            print(json.dumps({"cached_rejections_per_run": 199_968,
                              "profiled_ns_per_rejection": measurements,
                              "median_profiled_ns_per_rejection": statistics.median(measurements),
                              "uninstrumented_elapsed_ms": elapsed_ms,
                              "median_uninstrumented_elapsed_ms": statistics.median(elapsed_ms)}))
        checks = [("Compilation budget, stable rejections and remaining native entries", stats)]
        limited = run([*source_command, "--quiet", "--exec", procs["check_admission"]],
                      profiled | {"RUSTYOND_CHAPLAIN_COMPILE_MS": "1"})
        limited_stats = execution_stats(limited)
        if ("EXEC ok result=105452 (tag 0x2a)" not in limited.stdout.splitlines()
                or '"promotion_limit":"CompileTime"' not in limited.stderr
                or not 0 < limited_stats["compiled"] < 64
                or limited_stats["entered"] != limited_stats["compiled"] + 40):
            raise SystemExit(f"Chaplain did not preserve existing code after spending its time budget: {limited_stats}")
        checks.append(("Cumulative compiler time budget", limited_stats))
        body = re.search(r"^proc\[\d+\] path=/proc/large_numeric\b.* len=(\d+)$", proc_dump, re.MULTILINE)
        if body is None or not 256 < int(body[1]) <= 1024:
            raise SystemExit("Large-body fixture did not exceed the default bytecode word limit")
        for limit, entered in ((256, 0), (1024, 1)):
            large = run([*source_command, "--quiet", "--exec", procs["check_large_body"]],
                        profiled | {"RUSTYOND_CHAPLAIN_MAX_WORDS": str(limit)})
            large_stats = execution_stats(large)
            if "EXEC ok result=3088 (tag 0x2a)" not in large.stdout.splitlines() or large_stats["entered"] != entered:
                raise SystemExit(f"Incorrect native admission for a body over the default size limit: {large_stats}")
        checks.append(("Larger verified procedure under configured word limit", large_stats))
        for name, result_value, expected in (
            ("check_cooldown", 34_052, (20, 65, 2, 512, 1, 0)),
            ("check_cooldown_resume", 6, (2, 64, 1, 6, 0, 1)),
        ):
            cooldown = verify_cooldown(source_command, procs[name], baseline, profiled, result_value, expected)
            checks.append((name, cooldown))
        return checks


def verify_cooldown(command, procedure, baseline, profiled, result_value, expected):
    command = [*command, "--quiet", "--exec", procedure]
    for env in (baseline, profiled):
        result = run(command, env)
        if f"EXEC ok result={result_value} (tag 0x2a)" not in result.stdout.splitlines():
            raise SystemExit(f"Entry cooldown fixture result differs: {result.stdout[-1600:]}")
    stats = execution_stats(result)
    counters = ("entered", "guards", "cooldown_starts", "cooldown_skips", "cooldown_recoveries", "call_resumes")
    if tuple(stats[key] for key in counters) != expected:
        raise SystemExit(f"Chaplain did not bypass and retry entry guards as expected: {stats}")
    return stats


def phase_timing(result):
    timing = re.search(r"^\[chaplain-timing\] (\{.*\})$", result.stderr, re.MULTILINE)
    if timing is None:
        raise SystemExit("Chaplain did not publish phase timings")
    return json.loads(timing[1])


def time_null_args(runtime, dmb, baseline, enabled, pairs):
    command = [runtime, dmb, "--auto"]
    proc_list = run(command, baseline).stdout
    procedure = re.search(r"^proc\[(\d+)\] path=/proc/bench_null_args\b", proc_list, re.MULTILINE)
    if procedure is None:
        raise SystemExit("The null fixture is missing /proc/bench_null_args")
    command += ["--quiet", "--exec", procedure[1]]
    expected = "EXEC ok result=96000 (tag 0x2a)"
    calls = 6_000
    # The first two numeric calls contribute 128 checked backedges each.
    native_entries = calls - 4
    proof = run(command, enabled | {"RUSTYOND_CHAPLAIN_PROFILE_PHASES": "1"})
    stats = execution_stats(proof)
    timings = phase_timing(proof)
    if (expected not in proof.stdout.splitlines() or stats["null_arg_entries"] != native_entries
            or stats["loop_promotions"] != 1):
        raise SystemExit(f"The null benchmark did not complete the expected invocations: {stats}")
    samples = {False: [], True: []}
    for pair in range(pairs):
        for use_jit in (bool(pair % 2), not bool(pair % 2)):
            env = (enabled if use_jit else baseline) | {"RUSTYOND_PROFILE_PROCS": "1"}
            env.pop("RUSTYOND_CHAPLAIN_STATS", None)
            result = run(command, env)
            row = re.search(r"^\[proself\]\s+(\d+)us\s+[\d.]+% calls=(\d+)\s+/proc/accumulate_or_default$",
                            result.stderr, re.MULTILINE)
            if expected not in result.stdout.splitlines() or row is None or int(row[2]) != calls:
                raise SystemExit("The timed null run did not execute equivalent work")
            samples[use_jit].append(int(row[1]))
    print(json.dumps({
        "procedure": "/proc/accumulate_or_default", "calls_per_run": calls,
        "instrumented_work_check_native_entries": native_entries,
        "instrumented_prepare_ns": timings["prepare_ns"],
        "instrumented_generated_ns_excluding_helpers": timings["native_excluding_helpers_ns"],
        "interpreter_self_us": samples[False], "chaplain_self_us": samples[True],
        "median_interpreter_self_us": statistics.median(samples[False]),
        "median_chaplain_self_us": statistics.median(samples[True]),
    }))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime", required=True, type=Path)
    parser.add_argument("--library", required=True, type=Path)
    parser.add_argument("--dmb", type=Path, default=ROOT / "tests/probes_diff/chaplain_numeric/chaplain_numeric.dmb")
    parser.add_argument("--loopbudget-dmb", type=Path, default=ROOT / "tests/probes_diff/loopbudget/loopbudget.dmb")
    parser.add_argument("--fields-dmb", type=Path, help="optional compiled chaplain_fields probe")
    parser.add_argument("--lists-dmb", type=Path, help="optional compiled chaplain_lists probe")
    parser.add_argument("--calls-dmb", type=Path, help="optional compiled chaplain_calls probe")
    parser.add_argument("--parents-dmb", type=Path, help="optional compiled chaplain_parents probe")
    parser.add_argument("--nulls-dmb", type=Path, help="optional compiled chaplain_nulls probe")
    parser.add_argument("--arguments-dmb", type=Path, help="optional compiled chaplain_arguments probe")
    parser.add_argument("--return-slot-dmb", type=Path, help="optional compiled chaplain_return_slot probe")
    parser.add_argument("--tagged-dmb", type=Path, help="optional compiled chaplain_tagged probe")
    parser.add_argument("--types-dmb", type=Path, help="optional compiled chaplain_types probe")
    parser.add_argument("--methods-dmb", type=Path, help="optional compiled chaplain_methods probe")
    parser.add_argument("--src-dmb", type=Path, help="optional compiled chaplain_src probe")
    parser.add_argument("--dm-compiler", type=Path, help="path to dm.exe for the admission budget fixture")
    parser.add_argument("--time-admission", type=int, default=0,
                        help="run this many profiled cached-rejection measurements with --dm-compiler")
    parser.add_argument("--time-nulls", type=int, default=0,
                        help="run this many paired proc-timed comparisons on the null fixture")
    args = parser.parse_args()
    if args.time_nulls < 0 or (args.time_nulls and args.nulls_dmb is None):
        parser.error("--time-nulls needs a positive pair count and --nulls-dmb")
    if args.time_admission < 0 or (args.time_admission and args.dm_compiler is None):
        parser.error("--time-admission needs a positive run count and --dm-compiler")
    if os.name == "nt" and args.dm_compiler and args.dm_compiler.resolve().name.lower() == "dreammaker.exe":
        parser.error("--dm-compiler needs dm.exe, the command-line compiler")
    command = [args.runtime.resolve(strict=True), args.dmb.resolve(strict=True), "--auto"]
    baseline = os.environ.copy()
    baseline.pop("RUSTYOND_CHAPLAIN", None)
    baseline.pop("RUSTYOND_CHAPLAIN_STATS", None)
    proc_list = run(command, baseline).stdout
    procedures = {name: index for index, name in re.findall(r"^proc\[(\d+)\] path=/proc/(t\d+)\b", proc_list, re.MULTILINE)}
    indices = [procedures[name] for name in sorted(procedures, key=lambda name: int(name[1:]))]
    if len(indices) != 8:
        raise SystemExit(f"Expected eight numeric fixture checks, found {len(indices)}")
    enabled = baseline | {
        "RUSTYOND_CHAPLAIN": str(args.library.resolve(strict=True)),
        "RUSTYOND_CHAPLAIN_STATS": "1",
    }
    cold = compare(command, [procedures["t4"]], baseline, enabled)
    if cold["compiled"] or cold["entered"]:
        raise SystemExit(f"A cold procedure entered native code: {cold}")
    warmed = compare(command, [procedures["t4"], procedures["t3"]], baseline, enabled)
    if warmed["loop_promotions"] != 1 or warmed["call_promotions"] != 0 or warmed["entered"] != 1:
        raise SystemExit(f"The checked backedge did not promote the second invocation: {warmed}")

    calls = compare(command, [procedures["t1"]] * 32, baseline, enabled)
    if calls["call_promotions"] == 0 or calls["loop_promotions"] != 0 or calls["entered"] != 1:
        raise SystemExit(f"The 32nd call did not promote the scalar procedure: {calls}")

    stats = compare(command, indices * 32, baseline, enabled)
    # The fixture exercises five numeric callees, a text input and three different side exits.
    if stats["compiled"] < 5 or stats["entered"] < 8 or stats["guards"] < 1 or stats["exits"] < 3:
        raise SystemExit(f"The warmed fixture did not exercise the expected native paths: {stats}")
    if not (0 < stats["code_bytes"] <= 8 << 20 and 0 < stats["compile_peak_ns"] <= stats["compile_ns"]):
        raise SystemExit(f"The warmed fixture reported invalid code size or compile timing: {stats}")
    scheduler = verify_scheduler(command[0], args.loopbudget_dmb.resolve(strict=True), baseline, enabled)
    checks = [("Cold loop", cold), ("Warm backedge", warmed), ("Warm calls", calls),
              ("Numeric and fallback checks", stats), ("Scheduler park and resume", scheduler)]
    for helper, dmb, probes, exits in (("field", args.fields_dmb, 2, 1), ("list", args.lists_dmb, 3, 2)):
        if dmb:
            stats = verify_reads(command[0], dmb.resolve(strict=True), baseline, enabled, helper, probes, exits)
            checks.append((f"{helper.capitalize()} helper and precise exits", stats))
    if args.calls_dmb:
        stats = verify_calls(command[0], args.calls_dmb.resolve(strict=True), baseline, enabled)
        checks.append(("Direct calls, errors and suspension", stats))
    if args.parents_dmb:
        stats = verify_parent_calls(command[0], args.parents_dmb.resolve(strict=True), baseline, enabled)
        checks.append(("Parent calls, flags, errors and suspension", stats))
    if args.nulls_dmb:
        stats = verify_nulls(command[0], args.nulls_dmb.resolve(strict=True), baseline, enabled)
        checks.append(("IsNull arguments and numeric fallback", stats))
    if args.arguments_dmb:
        stats = verify_argument_writes(command[0], args.arguments_dmb.resolve(strict=True), baseline, enabled)
        checks.append(("Argument assignment, writeback and guarded replacement", stats))
    if args.return_slot_dmb:
        stats = verify_return_slot(command[0], args.return_slot_dmb.resolve(strict=True), baseline, enabled)
        checks.append(("Numeric procedure return-slot loads and stores", stats))
    if args.types_dmb:
        types = [command[0], args.types_dmb.resolve(strict=True), "--auto"]
        listing = run(types, baseline).stdout
        index = re.search(r"^proc\[(\d+)\] path=/proc/t1\b", listing, re.MULTILINE)
        if not index:
            raise SystemExit("Missing typepath probe t1")
        stats = compare(types, [index.group(1)], baseline, enabled)
        if stats["entered"] != 3 or stats["guards"] or stats["exits"]:
            raise SystemExit(f"Typepath returns must run natively: {stats}")
        checks.append(("World-relative typepath constants", stats))
    if args.tagged_dmb:
        stats = verify_tagged(command[0], args.tagged_dmb.resolve(strict=True), baseline, enabled)
        checks.append(("Tagged values, ownership boundaries and suspension", stats))
    if args.methods_dmb:
        stats = verify_methods(command[0], args.methods_dmb.resolve(strict=True), baseline, enabled)
        checks.append(("Positional method calls, tagged results and suspension", stats))
    if args.src_dmb:
        stats = verify_src(command[0], args.src_dmb.resolve(strict=True), baseline, enabled)
        checks.append(("Borrowed src identity and deletion at a delegated call", stats))
    if args.dm_compiler:
        checks.extend(verify_admission(command[0], args.dm_compiler.resolve(strict=True), baseline,
                                       enabled, args.time_admission))
    for label, evidence in checks:
        print(f"{label} " + " ".join(f"{key}={value}" for key, value in evidence.items()))
    if args.time_nulls:
        time_null_args(command[0], args.nulls_dmb.resolve(strict=True), baseline, enabled, args.time_nulls)


if __name__ == "__main__":
    main()
