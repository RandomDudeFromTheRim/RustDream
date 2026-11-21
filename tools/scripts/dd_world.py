"""Compile a one-off world and run it once on dd.exe (or rustyond), reporting a crash or
a hang and the files the world left behind.

For behaviour the differential suite cannot hold: dd.exe dying on it (a probe that
crashes takes the whole oracle down), or what is on disk after the world has ended.
The worlds live in tests/dd_worlds/. Each logs its progress with
text2file(..., "log.txt") and calls shutdown() at the end; this prints that log, the
files next to the world (other than its sources and build), and whether the runtime
crashed, hung past the limit, or exited cleanly.

    python tools/scripts/dd_world.py tests/dd_worlds/db_second_close.dme [--timeout 25]
    python tools/scripts/dd_world.py tests/dd_worlds/db_exit.dme --ours fast

The .dme is compiled in place with dm.exe; .dmb, log.txt and database files there are
ignored by git. dd.exe runs with no window; rustyond runs as the probe harness runs it
(byond-dmb.exe <dmb> --auto --quiet --boot, from target/<build>).
"""

import argparse
import os
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import winproc  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
SOURCES = {".dme", ".dm", ".dmb", ".dmm", ".dmi", ".png", ".rsc", ".lk", ".int"}


def byond_bin():
    return Path(os.environ.get("BYOND_BIN", r"C:\Program Files (x86)\BYOND\bin"))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("dme", help="the world's .dme")
    ap.add_argument("--timeout", type=float, default=25.0, help="seconds before the run counts as hung")
    ap.add_argument("--ours", metavar="BUILD", help="run rustyond's target/BUILD/byond-dmb.exe instead of dd.exe")
    args = ap.parse_args()

    dme = Path(args.dme).resolve()
    bindir = byond_bin()
    dm, dd = bindir / "dm.exe", bindir / "dd.exe"
    for exe in (dm, dd):
        if not exe.exists():
            sys.exit(f"missing {exe}; install BYOND 516.1667 or set BYOND_BIN")
    work = dme.parent
    log = work / "log.txt"
    log.unlink(missing_ok=True)

    built = winproc.run([str(dm), dme.name], cwd=work, capture_output=True, text=True)
    if built.returncode != 0:
        print(built.stdout + built.stderr)
        sys.exit("compile failed")
    dmb = dme.with_suffix(".dmb").name
    if args.ours:
        ours = ROOT / "target" / args.ours / "byond-dmb.exe"
        if not ours.exists():
            sys.exit(f"missing {ours}; build it with cargo build --profile {args.ours}")
        cmd = [str(ours), dmb, "--auto", "--quiet", "--boot"]
    else:
        cmd = [str(dd), dmb, "-trusted", "-invisible"]

    proc = winproc.popen(cmd, cwd=work, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    try:
        out, _ = proc.communicate(timeout=args.timeout)
        code = proc.returncode
        verdict = "clean exit" if code == 0 else f"CRASH (exit code {code & 0xFFFFFFFF:#x})"
    except subprocess.TimeoutExpired:
        proc.kill()
        out, _ = proc.communicate()
        verdict = f"HANG (still running after {args.timeout:g} s, killed)"

    print("--- log.txt")
    print(log.read_text(errors="replace").rstrip() if log.exists() else "(no log)")
    skip = ("Welcome", "Logging", "Logged in", "connected")
    lines = [l for l in out.splitlines() if l and not l.startswith(skip)]
    if lines:
        print("--- output")
        print("\n".join(lines[:40]))
    left = sorted(p.name for p in work.iterdir() if p.is_file() and p.suffix not in SOURCES and p != log)
    print("--- files left:", " ".join(left) if left else "(none)")
    print("--- result:", verdict)
    return 0


if __name__ == "__main__":
    sys.exit(main())
