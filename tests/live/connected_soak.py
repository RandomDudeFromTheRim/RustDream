"""Measure a scripted release session on a hidden stock client and localhost.

Run under machine_slot.py live. Sample private bytes using psutil and capture
tick stages and server-side input timing. The relay clocks the matching output
frame for each Pulse verb. The fixture makes one response per verb.
"""
import argparse
from contextlib import ExitStack
import csv
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

import psutil

import check_vision as live
from input_latency_report import percentile, report


def metrics(values, units=1000):
    if not values:
        raise ValueError("no timing samples")
    return {"n": len(values), **{f"p{q}_ms": percentile(values, q) / units for q in (50, 95, 99)},
            "max_ms": max(values) / units}


def frame_latencies(path):
    pending = None
    result = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.startswith("#"):
            continue
        stamp, direction, kind, size, *_ = line.split("\t")
        if direction == "c2s" and kind == "0x0002":
            pending = int(stamp)
        # The fixture's only output has the 8-byte wire body for "pulse".
        if direction == "s2c" and kind == "0x0027" and size == "8" and pending is not None:
            result.append(int(stamp) - pending)
            pending = None
    return result


def run(seconds, out, dmb):
    port, relay_port = 26371, 26372
    live.TITLE = "Connected Release Soak"
    live.DESKTOP = "rustdream-connected-soak"
    serve = [sys.executable, "-B", str(live.SERVE)]
    input_path = out / "input.tsv"
    frames_path = out / "frames.tsv"
    stderr_path = live.STATE / f"{port}.err"
    env = dict(os.environ, RUSTYOND_SLOW_TICK_MS="all", RUSTYOND_INPUT_LOG=str(input_path))
    with ExitStack() as cleanup:
        live.winproc.run(serve + ["start", "--engine", "ours", "--build", "release",
                                  "--dmb", str(dmb), "--port", str(port),
                                  "--max-sec", str(seconds + 90)], check=True, env=env)
        cleanup.callback(live.winproc.run, serve + ["stop", "--port", str(port)], check=True)
        pid = json.loads((live.STATE / f"{port}.json").read_text())["pid"]
        server = psutil.Process(pid)
        relay = live.winproc.popen(
            [sys.executable, "-B", str(live.REPO / "tools/proxy/latency_relay.py"),
             str(relay_port), str(port), str(frames_path)],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )

        def stop_relay():
            relay.terminate()
            relay.wait(timeout=5)

        cleanup.callback(stop_relay)
        cleanup.callback(live.seeker, "cleanup")
        live.seeker("start", "-Port", str(relay_port), "-WaitSec", "25")
        live.wait_log(port, "SOAK: connected")
        time.sleep(2)
        offset = stderr_path.stat().st_size
        private_bytes = []
        commands = 0
        started = time.monotonic()
        while time.monotonic() - started < seconds:
            live.seeker("text", "-Text", "Pulse")
            commands += 1
            private_bytes.append(server.memory_info().private)
            if commands % 10 == 0:
                print(f"{time.monotonic() - started:.0f}s, {commands} pulses", flush=True)
            time.sleep(1)
        time.sleep(1)
        with stderr_path.open("rb") as stream:
            stream.seek(offset)
            tick_log = stream.read().decode("utf-8", "replace")
    (out / "tick.log").write_text(tick_log, encoding="utf-8")
    ticks = [json.loads(line[len("[slow-tick] "):]) for line in tick_log.splitlines()
             if line.startswith("[slow-tick] ")]
    timings = frame_latencies(frames_path)
    if len(timings) != commands:
        raise AssertionError(f"expected {commands} live pulse responses, captured {len(timings)}")
    with input_path.open(encoding="utf-8") as stream:
        rows = list(csv.DictReader((line for line in stream if not line.startswith("#")), delimiter="\t"))
    flush = [int(row["age_us"]) for row in rows
             if row["phase"] == "flush_boundary" and row["kind"] == "verb"]
    if len(flush) != commands:
        raise AssertionError(f"expected {commands} input flush samples, captured {len(flush)}")
    (out / "input-summary.txt").write_text(report(input_path), encoding="utf-8")
    stages = ("advance", "sleepers", "commands", "world", "memory_log", "map", "outbound", "bookkeeping")
    return {"seconds_requested": seconds, "commands": commands,
            "active_tick": metrics([tick["active_us"] for tick in ticks]),
            "stages": {stage: metrics([tick["stages_us"].get(stage, 0) for tick in ticks]) for stage in stages},
            "relay_input_to_output": metrics(timings, units=1_000_000),
            "server_input_to_flush": metrics(flush),
            "private_bytes": {"start": private_bytes[0], "end": private_bytes[-1],
                              "peak": max(private_bytes), "samples": private_bytes}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="new directory for generated receipts")
    parser.add_argument("--seconds", type=int, default=120)
    args = parser.parse_args()
    if args.seconds < 10:
        parser.error("--seconds must be at least 10")
    out = args.out.resolve()
    out.mkdir(parents=True)
    bin_dir = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin"))
    with tempfile.TemporaryDirectory(prefix="rustdream-connected-soak-") as directory:
        dme = Path(directory) / "connected_soak.dme"
        dme.write_bytes(Path(__file__).with_name(dme.name).read_bytes())
        live.winproc.run([str(bin_dir / "dm.exe"), str(dme)], capture_output=True, check=True)
        result = run(args.seconds, out, dme.with_suffix(".dmb"))
    (out / "summary.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({key: value for key, value in result.items() if key != "stages"}))


if __name__ == "__main__":
    main()
