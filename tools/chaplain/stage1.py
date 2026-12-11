"""Verify native execution and interpreter exits for the compiled numeric DMB fixture."""

import argparse
import json
import os
import re
import sys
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
            or sum(breakdown["rejections"].values()) + breakdown["other_rejections"] != counters["rejected"]):
        raise SystemExit(f"Chaplain reasons do not reconcile with aggregate counters: {breakdown}")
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime", required=True, type=Path)
    parser.add_argument("--library", required=True, type=Path)
    parser.add_argument("--dmb", type=Path, default=ROOT / "tests/probes_diff/chaplain_numeric/chaplain_numeric.dmb")
    parser.add_argument("--loopbudget-dmb", type=Path, default=ROOT / "tests/probes_diff/loopbudget/loopbudget.dmb")
    parser.add_argument("--fields-dmb", type=Path, help="optional compiled chaplain_fields probe")
    parser.add_argument("--lists-dmb", type=Path, help="optional compiled chaplain_lists probe")
    parser.add_argument("--calls-dmb", type=Path, help="optional compiled chaplain_calls probe")
    args = parser.parse_args()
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
    for label, evidence in checks:
        print(f"{label} " + " ".join(f"{key}={value}" for key, value in evidence.items()))


if __name__ == "__main__":
    main()
