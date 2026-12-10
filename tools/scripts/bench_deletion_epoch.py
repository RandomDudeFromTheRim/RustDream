"""Compare release interpreter binaries with and without deletion epochs.

Each workload is timed between CLI sequence markers, excluding DMB loading and
the optional deletion seed. The common sequence-driver boundary remains included.
No functional VM guard is disabled and no server/client is started.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import tempfile
import threading
import time

from winproc import popen, run

ROOT = Path(__file__).resolve().parents[2]
WORKLOADS = {"arithmetic": ("seed_empty", "arithmetic", 0),
             "calls": ("seed_empty", "calls", 0),
             "calls_seeded": ("seed_deletes", "calls", 5000)}


def measure(exe, dmb, seed, workload, expected, env):
    command = [str(exe), str(dmb), "--auto", "--quiet", "--exec-seq", f"{seed},{workload}"]
    with tempfile.TemporaryFile(mode="w+t", encoding="utf-8") as errors:
        process = popen(command, stdout=subprocess.PIPE, stderr=errors, text=True,
                        encoding="utf-8", errors="replace", bufsize=1, env=env)
        watchdog = threading.Timer(60, process.kill)
        watchdog.daemon = True
        watchdog.start()
        started = elapsed = None
        try:
            for line in process.stdout:
                if f"SEQ proc[{seed}] -> {expected} (tag 0x2a)" in line:
                    started = time.perf_counter()
                elif f"SEQ proc[{workload}] -> 100 (tag 0x2a)" in line and started is not None:
                    elapsed = time.perf_counter() - started
            code = process.wait()
            if code or elapsed is None:
                errors.seek(0)
                raise RuntimeError(f"benchmark failed ({code}): {errors.read()[-2000:]}")
            return elapsed
        finally:
            watchdog.cancel()
            if process.poll() is None:
                process.kill()
            process.wait(timeout=5)
            process.stdout.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", action="append", required=True, help="LABEL=release-executable")
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--workloads", default=",".join(WORKLOADS))
    parser.add_argument("--out", type=Path, default=ROOT / "logs/deletion-epoch/results.json")
    args = parser.parse_args()
    executables = [(label, Path(path).resolve()) for label, path in (item.split("=", 1) for item in args.exe)]
    if args.runs < 1 or len({label for label, _ in executables}) != len(executables):
        parser.error("positive run count and unique executable labels required")
    env = os.environ.copy()
    for name in list(env):
        if name.startswith(("RUSTYOND_PROFILE", "RUSTYOND_CAPTURE", "RUSTYOND_TRACE", "DM_TRACE")) or name in ("RUSTYOND_DELETE_STATS", "RUSTYOND_WIRE_LOG"):
            env.pop(name)
    report = {"executables": {label: {"path": str(exe), "sha256": hashlib.sha256(exe.read_bytes()).hexdigest()}
                              for label, exe in executables}, "workloads": {}}
    byond = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin"))
    with tempfile.TemporaryDirectory(prefix="rustdream-epoch-bench-") as temporary:
        folder = Path(temporary)
        for path in (ROOT / "tests/perf/deletion_epoch").iterdir():
            if path.suffix in (".dm", ".dme"):
                shutil.copyfile(path, folder / path.name)
        run([str(byond / "dm.exe"), str(folder / "workload.dme")], capture_output=True, check=True, env=env)
        dmb = folder / "workload.dmb"
        report["dmb_sha256"] = hashlib.sha256(dmb.read_bytes()).hexdigest()
        listing = run([str(executables[-1][1]), str(dmb), "--auto"], capture_output=True, text=True, check=True, env=env)
        procs = {name: int(index) for index, name in re.findall(r"proc\[(\d+)\] path=/proc/(\w+) ", listing.stdout)}
        for name in args.workloads.split(","):
            seed, workload, expected = WORKLOADS[name]
            times = {label: [] for label, _ in executables}
            for iteration in range(args.runs + 1):
                order = executables[iteration % len(executables):] + executables[:iteration % len(executables)]
                for label, exe in order:
                    elapsed = measure(exe, dmb, procs[seed], procs[workload], expected, env)
                    if iteration:
                        times[label].append(elapsed)
                        print(f"{name} {label} run={iteration} seconds={elapsed:.6f}", flush=True)
            report["workloads"][name] = {label: {"seconds": values, "median": statistics.median(values),
                                                "min": min(values), "max": max(values)} for label, values in times.items()}
            args.out.parent.mkdir(parents=True, exist_ok=True)
            args.out.write_text(json.dumps(report, indent=2), encoding="utf-8")
            print(f"MEDIAN {name}: " + ", ".join(f"{label}={statistics.median(values):.6f}s" for label, values in times.items()), flush=True)


if __name__ == "__main__":
    main()
