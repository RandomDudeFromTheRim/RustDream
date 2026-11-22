"""Per-client HUD refresh cost on a served /tg/station, with one hidden client.

Usage (repo root):
    python tools/scripts/machine_slot.py live -- python -I tools/scripts/hud_timing.py [--exe PATH] [--build release] [--seconds 60]

Serves TG's Runtime Station (tgstation.low_memory.dmb, `build_tg.py LOW_MEMORY`)
on rustyond with RUSTYOND_WIRE_LOG=hud, connects one stock DreamSeeker on a
hidden desktop (tests/live/seeker.ps1), waits, and prints the server's `[hud]`
lines: the mean time of the screen fingerprint and of rebuilds per refresh,
and how many refreshes were skipped. `--exe` measures another build (a
baseline copy) the same way.
"""

import argparse
import os
import sys
import tempfile
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "tools" / "scripts"))
import winproc  # noqa: E402

SERVE = REPO / "tools" / "scripts" / "serve.py"
SEEKER = REPO / "tests" / "live" / "seeker.ps1"
STATE = Path(tempfile.gettempdir()) / "rustyond-serve"
DESKTOP = "rustyond-hud-timing"
TITLE = "Station 13"


def seeker(*args):
    cmd = ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(SEEKER),
           *args, "-Desktop", DESKTOP]
    r = winproc.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError(f"seeker {args[1]} failed: {r.stdout}{r.stderr}")
    return r.stdout


def default_dmb():
    """tgstation.low_memory.dmb beside the checkout (a worktree's checkout too)."""
    for parent in REPO.parents:
        tg = parent / "tgstation"
        if tg.is_dir():
            return tg / "tgstation.low_memory.dmb"
    return REPO.parent / "tgstation" / "tgstation.low_memory.dmb"


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--exe", help="rustyond executable to measure (default: the --build one)")
    ap.add_argument("--build", default="release")
    ap.add_argument("--seconds", type=float, default=60)
    ap.add_argument("--port", type=int, default=26301)
    ap.add_argument("--dmb", default=str(default_dmb()))
    args = ap.parse_args()
    env = dict(os.environ, RUSTYOND_WIRE_LOG="hud")
    start = [sys.executable, "-I", str(SERVE), "start", "--engine", "ours", "--dmb", args.dmb,
             "--port", str(args.port), "--build", args.build, "--max-sec", str(args.seconds + 400),
             "--wait-sec", "240"]
    if args.exe:
        start += ["--exe", str(Path(args.exe).resolve())]
    print("serving", args.dmb, flush=True)
    if winproc.run(start, env=env).returncode != 0:
        sys.exit("server did not start")
    log = STATE / f"{args.port}.err"
    try:
        seeker("-Action", "start", "-Port", str(args.port), "-Title", TITLE, "-WaitSec", "120")
        seeker("-Action", "waitlog", "-Log", str(log), "-Pattern", "world burst sent", "-WaitSec", "120")
        print(f"client in; measuring for {args.seconds:.0f} s", flush=True)
        end = time.time() + args.seconds
        seen = 0
        while time.time() < end:
            time.sleep(min(5, max(0.1, end - time.time())))
            lines = [l for l in log.read_text(encoding="utf-8", errors="replace").splitlines()
                     if l.startswith("[hud]")]
            for line in lines[seen:]:
                print(line, flush=True)
            seen = len(lines)
        if not seen:
            print("no [hud] lines (fewer than 500 refreshes?)")
    finally:
        try:
            seeker("-Action", "cleanup")
        finally:
            winproc.run([sys.executable, "-I", str(SERVE), "stop", "--port", str(args.port)])


if __name__ == "__main__":
    main()
