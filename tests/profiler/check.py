"""Check local capture and measure active versus inactive release VM overhead."""

import argparse
import json
import os
from pathlib import Path
import re
from statistics import median
import sys
from tempfile import TemporaryDirectory
from time import monotonic, sleep

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "tools/scripts"))
from winproc import popen, run


def wait_for(log, match, server):
    deadline = monotonic() + 30
    while monotonic() < deadline:
        text = log.read_text(encoding="utf-8", errors="replace")
        if match in text:
            return text
        if server.poll() is not None:
            break
        sleep(0.01)
    raise RuntimeError(f"Missing {match!r} in {log.name}:\n{text[-2500:]}")


def trial(work, enabled, trace=False):
    env = os.environ.copy()
    for key in ("RUSTYOND_PROFILE", "RUSTYOND_SERVE_TIMING", "RUSTYOND_CAPTURE_GAME_TRACE"):
        env.pop(key, None)
    flag = work / "capture.flag"
    env["RUSTYOND_CAPTURE_FLAG"] = str(flag)
    if enabled:
        flag.touch()
    if trace:
        env["RUSTYOND_CAPTURE_GAME_TRACE"] = "1"
    stdout = work / "stdout"
    stderr = work / "stderr"
    with stdout.open("w") as out, stderr.open("w") as err:
        server = popen(
            [REPO / "target/release/byond-dmb.exe", "capture.dmb", "--auto",
             "--listen", "127.0.0.1:0", "--ticks"],
            cwd=work, env=env, stdout=out, stderr=err,
        )
    try:
        wait_for(stderr, "[capture] watching", server)
        if enabled:
            wait_for(stderr, "[capture] started", server)
        wait_for(stdout, "CAPTURE_TEST_READY", server)
        start = monotonic()
        (work / "run-profile").touch()
        text = wait_for(stdout, "CAPTURE_TEST_DONE", server)
        elapsed_ms = (monotonic() - start) * 1000
        checksum = re.search(r"checksum=(\S+)", text)[1]
        if enabled:
            flag.unlink()
            wait_for(stderr, "[capture] saved", server)
            report, = work.glob("capture.*.html")
            raw = report.read_text(encoding="utf-8").split('id="capture">', 1)[1].split("</script>", 1)[0]
            capture = json.loads(raw)
            assert capture["frame_errors"] == 0, capture["frame_errors"]
            assert any(path[-1].endswith(("/leaf", "/work")) for path, _ in capture["stacks"]), capture["stacks"]
            assert {"tick work", "VM drain", "HUD", "network poll (includes wait)"} <= {
                row["stage"] for row in capture["timings"]}
            assert any(row["kind"] == "VM drain" and row["duration_us"] >= 100_000
                       for row in capture["events"]), capture["events"][-4:]
            if trace:
                events = [row for row in capture["events"] if row.get("proc", "").endswith("/show_buttons")]
                assert {row["kind"] for row in events} == {"enter", "resume", "yield", "return"}, events
            print(f"  samples={sum(count for _, count in capture['stacks'])}, "
                  f"missed={capture['missed']}, dropped={capture['dropped']}", flush=True)
            report.unlink()
        (work / "quit-profile").touch()
        assert server.wait(timeout=10) == 0
        return elapsed_ms, checksum
    finally:
        if server.poll() is None:
            server.terminate()
            server.wait(timeout=10)
        for name in ("run-profile", "quit-profile", "capture.flag"):
            (work / name).unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pairs", type=int, default=5)
    args = parser.parse_args()
    if args.pairs < 1:
        parser.error("--pairs must be positive")
    byond = Path(os.environ.get("BYOND_BIN", r"C:\Program Files (x86)\BYOND\bin"))
    with TemporaryDirectory(prefix="rustyond-capture-") as temp:
        work = Path(temp)
        (work / "capture.dme").write_bytes(Path(__file__).with_name("capture.dme").read_bytes())
        compiled = run([byond / "dm.exe", "capture.dme"], cwd=work, capture_output=True, text=True)
        if compiled.returncode or not (work / "capture.dmb").is_file():
            raise RuntimeError(compiled.stdout[-2000:] + compiled.stderr[-2000:])
        checksums = {trial(work, True, trace=True)[1]}
        results = {False: [], True: []}
        for pair in range(args.pairs):
            for enabled in (bool(pair % 2), not bool(pair % 2)):
                wall, checksum = trial(work, enabled)
                checksums.add(checksum)
                results[enabled].append(wall)
                print(f"pair {pair + 1}: {'active' if enabled else 'inactive'} "
                      f"{wall:.1f} ms wall", flush=True)
        assert len(checksums) == 1, checksums
        off, on = (median(results[mode]) for mode in (False, True))
        print(f"Median inactive {off:.1f} ms, active {on:.1f} ms ({(on/off - 1):+.1%})")


if __name__ == "__main__":
    main()
