"""Compare native/client rebind view footprints and grid framing, without screenshots.

Run with tools/scripts/machine_slot.py live -- python tests/live/check_view_bounds.py.
Captures are temporary and never committed.
"""
import argparse
from contextlib import ExitStack
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

import check_vision as live


def grid_end(body, offset, limit):
    cells = 0
    while cells < limit and offset < len(body):
        if offset + 4 > len(body):
            raise AssertionError("partial grid cell")
        if body[offset:offset + 4] == b"\xff" * 4:
            if offset + 5 > len(body):
                raise AssertionError("partial grid run")
            cells += body[offset + 4] + 1
            offset += 5
        else:
            cells += 1
            offset += 4
    return cells, offset


def audit(capture):
    told = None
    announcements = []
    grids = 0
    for kind, body in live.s2c_frames(capture):
        if kind == 0x003e:
            if len(body) != 24:
                raise AssertionError("unexpected bounds message length")
            told = struct.unpack("<12H", body)
            if not announcements or announcements[-1] != told:
                announcements.append(told)
        elif kind in (0x0020, 0x0061):
            if told is None:
                raise AssertionError("grid before bounds announcement")
            want = min(told[0], told[2]) * min(told[1], told[3])
            cells, end = grid_end(body, 6 if kind == 0x0061 else 0,
                                   float("inf") if kind == 0x0061 else want)
            if cells != want:
                raise AssertionError(f"grid has {cells} cells, announced footprint is {want}")
            if kind == 0x0020:
                if end + 2 > len(body):
                    raise AssertionError("missing turf area bindings")
                end += 2 + struct.unpack_from("<H", body, end)[0] * 8
            if end != len(body):
                raise AssertionError("grid does not fit announced footprint")
            grids += 1
    changed = next((i for i, words in enumerate(announcements) if words[6:8] == (19, 15)), None)
    if changed is None or grids < 3:
        raise AssertionError(f"missing resize coverage: bounds={announcements}, grids={grids}")
    return announcements[changed:], grids


def capture_session(engine, dmb, work, build, *, label=None, finished="BOUNDS: finished"):
    port, relay_port = (26351, 26361) if engine == "dd" else (26352, 26362)
    capture = work / f"{label or engine}.capture.txt"
    def close_client():
        try:
            live.seeker("close")
        finally:
            live.seeker("cleanup")

    def close_relay(relay):
        relay.terminate()
        relay.wait(timeout=5)

    with ExitStack() as cleanup:
        live.winproc.run([sys.executable, str(live.SERVE), "start", "--engine", engine,
                          "--dmb", str(dmb), "--port", str(port), "--build", build,
                          "--max-sec", "90", "--wait-sec", "30"], check=True,
                         capture_output=True, text=True)
        cleanup.callback(live.winproc.run,
                         [sys.executable, str(live.SERVE), "stop", "--port", str(port)],
                         capture_output=True, check=True)
        relay = live.winproc.popen([sys.executable, str(live.RELAY), str(relay_port), str(port),
                                   str(capture)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        cleanup.callback(close_relay, relay)
        cleanup.callback(close_client)
        live.seeker("start", "-Port", str(relay_port), "-WaitSec", "25")
        live.wait_log(port, finished, timeout=35)
    return capture


def run(engine, dmb, work, build):
    capture = capture_session(engine, dmb, work, build)
    result = audit(capture)
    print(f"{engine}: PASS, {result[1]} correctly framed grids; view changes "
          f"{[words[4:6] for words in result[0]]}", flush=True)
    return result[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", default="release")
    parser.add_argument("--engine", choices=("dd", "both"), default="both")
    args = parser.parse_args()
    live.TITLE = "View Bounds Regression"
    live.DESKTOP = "rustdream-view-bounds"
    byond = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin"))
    with tempfile.TemporaryDirectory(prefix="rustdream-bounds-") as temporary:
        work = Path(temporary)
        dme = work / "view_bounds.dme"
        dme.write_bytes(Path(__file__).with_name("view_bounds.dme").read_bytes())
        live.winproc.run([str(byond / "dm.exe"), str(dme)], capture_output=True, check=True)
        native = run("dd", dme.with_suffix(".dmb"), work, args.build)
        if args.engine == "dd":
            return
        ours = run("ours", dme.with_suffix(".dmb"), work, args.build)
        if ours != native:
            raise AssertionError(f"bounds transitions differ: DD={native}, RustDream={ours}")


if __name__ == "__main__":
    main()
