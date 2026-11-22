"""Compile a one-off DM world and run it once on dd.exe and/or rustyond.

For behaviour the differential suite cannot hold through `tN` return values: dd.exe
dying on it (a probe that crashes takes the whole oracle down), the bytes of a file a
world writes, or what is on disk after the world has ended.

    python tools/scripts/dd_world.py WORLD [--name NAME] [--ours BUILD] [--only-ours]
                                           [--timeout S]

WORLD is a .dme file, or a directory holding NAME.dme (default: the only .dme there).
The .dme is compiled in place with dm.exe. The world then runs with no window until
it writes `done.txt` (`text2file("ok", "done.txt")`), exits (for example by calling
shutdown()), or the timeout passes. dd.exe runs first unless `--only-ours`; with
`--ours fast|release|debug` the same .dmb then runs under rustyond as the probe harness
runs it (`target/<build>/byond-dmb.exe <dmb> --auto --quiet --boot`), with `done.txt`
and `log.txt` removed first, so the two engines can be pointed at the same files in turn.

For each run it prints the world's `log.txt` (worlds may log progress with
text2file(..., "log.txt")), the runtime's output, the files next to the world other
than its sources and build, and whether the runtime finished (done.txt), exited
cleanly, crashed (exit code) or hung. Used by tests/dd_worlds/ and
tests/probes_diff/savefileread/writer.
"""

import argparse
import glob
import os
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import winproc  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
SOURCES = {".dme", ".dm", ".dmb", ".dmm", ".dmi", ".png", ".rsc", ".lk", ".int"}
OUTPUTS = {"log.txt", "done.txt", "dd_out.txt", "ours_out.txt"}


def byond_bin():
    b = Path(os.environ.get("BYOND_BIN") or r"C:\Program Files (x86)\BYOND\bin")
    for exe in ("dm.exe", "dd.exe"):
        if not (b / exe).exists():
            sys.exit(f"missing {b / exe}; install BYOND 516.1667 or set BYOND_BIN")
    return b


def run_once(label, cmd, work, out_name, timeout):
    """Run one engine on the world; print its report; return 0 when it finished."""
    done = work / "done.txt"
    log = work / "log.txt"
    done.unlink(missing_ok=True)
    log.unlink(missing_ok=True)
    out_path = work / out_name
    with open(out_path, "w", errors="replace") as so:
        proc = winproc.popen(cmd, cwd=work, stdout=so, stderr=subprocess.STDOUT)
        end = time.time() + timeout
        verdict = None
        while time.time() < end:
            if done.exists():
                time.sleep(0.3)
                verdict = "done (done.txt written)"
                break
            code = proc.poll()
            if code is not None:
                verdict = "clean exit" if code == 0 else f"CRASH (exit code {code & 0xFFFFFFFF:#x})"
                break
            time.sleep(0.1)
        if verdict is None:
            verdict = f"HANG (still running after {timeout:g} s, killed)"
        if proc.poll() is None:
            proc.kill()
            try:
                proc.wait(5)
            except Exception:
                pass
    print(f"=== {label}")
    print("--- log.txt")
    print(log.read_text(errors="replace").rstrip() if log.exists() else "(no log)")
    skip = ("Welcome", "Logging", "Logged in", "connected")
    lines = [l for l in out_path.read_text(errors="replace").splitlines() if l and not l.startswith(skip)]
    if lines:
        print("--- output")
        print("\n".join(lines[:40]))
    left = sorted(p.name for p in work.iterdir()
                  if p.is_file() and p.suffix not in SOURCES and p.name not in OUTPUTS)
    print("--- files left:", " ".join(left) if left else "(none)")
    print("--- result:", verdict)
    return 0 if not verdict.startswith(("CRASH", "HANG")) else 1


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("world", help="the world's .dme, or a directory holding it")
    ap.add_argument("--name", help="the .dme's name (without extension) inside a directory")
    ap.add_argument("--ours", choices=["fast", "release", "debug"], help="also run rustyond's target/BUILD build")
    ap.add_argument("--only-ours", action="store_true", help="skip dd.exe")
    ap.add_argument("--timeout", type=float, default=25.0, help="seconds before a run counts as hung")
    a = ap.parse_args()

    world = Path(a.world).resolve()
    if world.is_dir():
        work = world
        name = a.name
        if not name:
            dmes = glob.glob(str(work / "*.dme"))
            if len(dmes) != 1:
                sys.exit("give --name: expected exactly one .dme in " + str(work))
            name = Path(dmes[0]).stem
    else:
        work, name = world.parent, world.stem
    if a.only_ours and not a.ours:
        sys.exit("--only-ours needs --ours BUILD")

    b = byond_bin()
    built = winproc.run([str(b / "dm.exe"), name + ".dme"], cwd=work, capture_output=True, text=True)
    dmb = name + ".dmb"
    if built.returncode != 0 or not (work / dmb).exists():
        print(built.stdout + built.stderr)
        sys.exit("compile failed")

    status = 0
    if not a.only_ours:
        status |= run_once("dd.exe", [str(b / "dd.exe"), dmb, "-trusted", "-invisible"], work, "dd_out.txt", a.timeout)
    if a.ours:
        ours = ROOT / "target" / a.ours / "byond-dmb.exe"
        if not ours.exists():
            sys.exit(f"missing {ours}; build it with cargo build --profile {a.ours}")
        status |= 2 * run_once("rustyond", [str(ours), dmb, "--auto", "--quiet", "--boot"], work, "ours_out.txt", a.timeout)
    return status


if __name__ == "__main__":
    sys.exit(main())
