"""Live check: a Topic href naming a datum by ref reaches that datum's Topic.

Serves tests/live/topicref/topicref.dme on dd.exe and on rustyond. For each case it
reads the datum ref the world logged at boot, connects one stock DreamSeeker on the
hidden test desktop (seeker.ps1) with that ref in the connection URL, waits for the
world's `TR: done` line and compares the `TR:` lines of the two engines. The ref
itself differs by engine and is left out of the comparison.

    python tools/scripts/machine_slot.py live -- python -I tests/live/topic_ref.py [--build fast]

Cases: `src` (byond://...?src=<ref>;case=src, hsrc from href_list["src"]) and `lead`
(byond://...?<ref>cmd;case=lead, hsrc from the leading ref, hsrc_command "cmd...").
Exit code 1 when the engines differ or a case never reaches the datum.
"""

import argparse
import os
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "tools" / "scripts"))
import winproc  # noqa: E402

WORLD = HERE / "topicref" / "topicref.dme"
SERVE = ROOT / "tools" / "scripts" / "serve.py"
SEEKER = HERE / "seeker.ps1"
LOGDIR = Path(tempfile.gettempdir()) / "rustyond-serve"
PORTS = {"dd": 26051, "ours": 26052}
TITLE = "Live Test TopicRef"


def byond_bin():
    return Path(os.environ.get("BYOND_BIN") or r"C:\Program Files (x86)\BYOND\bin")


def seeker(*args):
    cmd = ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(SEEKER), *args]
    return winproc.run(cmd, capture_output=True, text=True, errors="replace")


def tr_lines(port):
    out = []
    for suffix in (".out", ".err"):
        p = LOGDIR / f"{port}{suffix}"
        if p.exists():
            out += [l.split("TR: ", 1)[1].strip() for l in p.read_text(errors="replace").splitlines() if "TR: " in l]
    return out


def wait_for(port, pred, timeout):
    end = time.time() + timeout
    while time.time() < end:
        lines = tr_lines(port)
        if any(pred(l) for l in lines):
            return lines
        time.sleep(0.3)
    return tr_lines(port)


def run_engine(engine, dmb, build, timeout):
    port = PORTS[engine]
    cmd = [sys.executable, "-I", str(SERVE), "start", "--engine", engine, "--dmb", str(dmb), "--port", str(port)]
    if engine == "ours":
        cmd += ["--build", build]
    r = winproc.run(cmd, capture_output=True, text=True, errors="replace")
    if r.returncode != 0:
        return [f"(server did not start: {r.stdout.strip()} {r.stderr.strip()})"]
    try:
        lines = wait_for(port, lambda l: l.startswith("ref="), timeout)
        ref = next((l[4:] for l in lines if l.startswith("ref=")), None)
        if not ref:
            return lines + ["(no ref logged)"]
        for case, query in (("src", f"src={ref};case=src"), ("lead", f"{ref}cmd;case=lead")):
            seeker("-Action", "start", "-Port", str(port), "-Title", TITLE, "-WaitSec", "15", "-Query", query)
            wait_for(port, lambda l, c=case: l == f"done case={c}", timeout)
            seeker("-Action", "close", "-Title", TITLE)
            seeker("-Action", "cleanup")
            time.sleep(1.5)
        return [l for l in tr_lines(port) if not l.startswith("ref=")]
    finally:
        winproc.run([sys.executable, "-I", str(SERVE), "stop", "--port", str(port)], capture_output=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--build", default="fast", help="rustyond build (target/<build>)")
    ap.add_argument("--engines", default="dd,ours")
    ap.add_argument("--timeout", type=float, default=30)
    a = ap.parse_args()
    r = winproc.run([str(byond_bin() / "dm.exe"), WORLD.name], cwd=WORLD.parent, capture_output=True, text=True)
    if r.returncode != 0:
        print(r.stdout + r.stderr)
        sys.exit(f"compile failed: {WORLD}")
    got = {}
    for engine in a.engines.split(","):
        got[engine] = run_engine(engine, WORLD.with_suffix(".dmb"), a.build, a.timeout)
        print(f"--- {engine}")
        for l in got[engine]:
            print("  " + l)
    bad = len(set(tuple(v) for v in got.values())) > 1
    if bad:
        print("*** engines differ")
    for engine, lines in got.items():
        for case in ("src", "lead"):
            if f"datum Topic case={case}" not in lines:
                bad = True
                print(f"*** {engine}: case {case} never reached the datum")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
