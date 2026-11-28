"""Check per-command timing publication with a hidden release DreamSeeker session."""
import csv
import os
from pathlib import Path
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/scripts"))
from winproc import run


def checked(command, **kwargs):
    result = run(command, capture_output=True, text=True, **kwargs)
    if result.returncode:
        raise RuntimeError(f"{command}: {result.stdout[-1500:]}{result.stderr[-1500:]}")
    return result.stdout


def main():
    live = ROOT / "tests/live"
    compiler = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin")) / "dm.exe"
    checked([str(compiler), str(live / "live.dme")], cwd=live)
    serve = [sys.executable, "-I", str(ROOT / "tools/scripts/serve.py")]
    seeker = ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(live / "seeker.ps1")]
    desktop = "rustyond-input-latency"
    trace = ROOT / f"logs/input-smoke-{os.getpid()}.txt"
    environment = dict(os.environ, RUSTYOND_INPUT_LOG=str(trace))
    port = 26231
    started = False
    try:
        checked(serve + ["start", "--engine", "ours", "--build", "release", "--dmb", str(live / "live.dmb"),
                         "--port", str(port), "--max-sec", "90"], env=environment)
        started = True
        checked(seeker + ["-Action", "start", "-Port", str(port), "-Desktop", desktop, "-WaitSec", "25"])
        checked(seeker + ["-Action", "waitlog", "-Log", str(Path(os.environ["TEMP"]) / f"rustyond-serve/{port}.err"),
                          "-Pattern", "world burst sent", "-Desktop", desktop, "-WaitSec", "15"])
        checked(seeker + ["-Action", "keys", "-Keys", "up,up,right", "-Desktop", desktop])
        checked(seeker + ["-Action", "text", "-Text", "Where", "-Desktop", desktop])
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            if trace.is_file():
                with trace.open(encoding="utf-8") as stream:
                    rows = list(csv.DictReader((line for line in stream if not line.startswith("#")), delimiter="\t"))
                phases = {}
                for row in rows:
                    phases.setdefault(row["id"], set()).add(row["phase"])
                expected = {"received", "enqueued", "dequeued", "dispatch_start", "dispatch_end", "flush_boundary"}
                complete = [events for events in phases.values() if expected <= events]
                if len(complete) >= 4:
                    assert not any("dropped" in events for events in phases.values())
                    checked([sys.executable, str(ROOT / "tools/scripts/input_latency_report.py"), str(trace), "--out", str(trace.with_suffix(".summary.txt"))])
                    print(f"PASS: {len(complete)} complete command timelines; {trace}")
                    return
            time.sleep(.1)
        raise AssertionError(f"missing complete input timings; see {trace}")
    finally:
        checked(seeker + ["-Action", "cleanup", "-Desktop", desktop])
        if started:
            checked(serve + ["stop", "--port", str(port)])


if __name__ == "__main__":
    main()
