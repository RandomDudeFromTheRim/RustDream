"""Compile a scratch DM world and run it once under dd.exe (and optionally rustyond).

For behaviour that a differential probe can't observe through `tN` return values,
such as the bytes of a file dd.exe writes. The world runs in `dir`, with no
window, until it writes `done.txt` (or a timeout), then the process is ended.

    python tools/scripts/dd_world.py DIR [--name NAME] [--ours BUILD] [--timeout S]

DIR holds NAME.dme (default: the only .dme there). The world should write
`done.txt` when it is finished (`text2file("ok", "done.txt")`). With
`--ours fast|release` the same .dmb then runs under rustyond
(`target/<build>/byond-dmb.exe <dmb> --boot`) after `done.txt` is removed, so
the two engines can be pointed at the same files in turn.
"""

import argparse
import glob
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import winproc  # noqa: E402

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def byond_bin():
    b = os.environ.get("BYOND_BIN") or r"C:\Program Files (x86)\BYOND\bin"
    if not os.path.isfile(os.path.join(b, "dd.exe")):
        sys.exit(f"dd.exe not found in {b}; set BYOND_BIN")
    return b


def wait_done(proc, done, timeout):
    end = time.time() + timeout
    while time.time() < end:
        if os.path.exists(done):
            time.sleep(0.3)
            return True
        if proc.poll() is not None:
            return os.path.exists(done)
        time.sleep(0.1)
    return False


def stop(proc):
    if proc.poll() is None:
        proc.kill()
        try:
            proc.wait(5)
        except Exception:
            pass


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("dir")
    ap.add_argument("--name")
    ap.add_argument("--ours", choices=["fast", "release", "debug"])
    ap.add_argument("--only-ours", action="store_true", help="skip dd.exe")
    ap.add_argument("--timeout", type=float, default=30)
    a = ap.parse_args()
    d = os.path.abspath(a.dir)
    name = a.name
    if not name:
        dmes = glob.glob(os.path.join(d, "*.dme"))
        if len(dmes) != 1:
            sys.exit("give --name: expected exactly one .dme in " + d)
        name = os.path.splitext(os.path.basename(dmes[0]))[0]
    b = byond_bin()
    r = winproc.run([os.path.join(b, "dm.exe"), name + ".dme"], cwd=d, capture_output=True, text=True)
    if r.returncode != 0 or not os.path.exists(os.path.join(d, name + ".dmb")):
        print(r.stdout, r.stderr)
        sys.exit("compile failed")
    done = os.path.join(d, "done.txt")
    status = 0
    if not a.only_ours:
        if os.path.exists(done):
            os.remove(done)
        with open(os.path.join(d, "dd_out.txt"), "w") as so:
            p = winproc.popen([os.path.join(b, "dd.exe"), name + ".dmb", "-trusted", "-invisible"],
                              cwd=d, stdout=so, stderr=so)
            ok = wait_done(p, done, a.timeout)
            stop(p)
        print("dd.exe:", "done" if ok else "TIMEOUT")
        print(open(os.path.join(d, "dd_out.txt"), errors="replace").read())
        status |= 0 if ok else 1
    if a.ours:
        if os.path.exists(done):
            os.remove(done)
        exe = os.path.join(REPO, "target", a.ours, "byond-dmb.exe")
        with open(os.path.join(d, "ours_out.txt"), "w") as so:
            p = winproc.popen([exe, name + ".dmb", "--auto", "--quiet", "--boot"], cwd=d, stdout=so, stderr=so)
            ok = wait_done(p, done, a.timeout)
            stop(p)
        print("rustyond:", "done" if ok else "TIMEOUT")
        print(open(os.path.join(d, "ours_out.txt"), errors="replace").read())
        status |= 0 if ok else 2
    sys.exit(status)


if __name__ == "__main__":
    main()
