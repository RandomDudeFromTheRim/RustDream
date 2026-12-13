"""Run a paced RustDream soak against a dedicated, disposable game fixture."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

SAMPLE = "ROUND soak_sample "
COMPLETE = "ROUND soak_complete "


def read_receipt(log):
    samples, completions = [], []
    with log.open(encoding="utf-8", errors="replace") as stream:
        for line in stream:
            if line.startswith(SAMPLE):
                samples.append(json.loads(line[len(SAMPLE):]))
            elif line.startswith(COMPLETE):
                completions.append(json.loads(line[len(COMPLETE):]))
    return samples, completions


def validate(samples, completions, seconds):
    target = seconds * 1000
    if len(completions) != 1 or len(samples) < 2:
        raise ValueError("missing a completed round and memory samples")
    receipt = completions[0]
    start, end = samples[0], samples[-1]
    if (receipt["elapsed_ms"] < target or end["wall_ms"] < target
            or start["tick"] != receipt["first_tick"]
            or end["tick"] != receipt["final_tick"] or start["wall_ms"] > 1000):
        raise ValueError("receipt does not cover the requested playing window")
    for left, right in zip(samples, samples[1:]):
        if not (0 < right["wall_ms"] - left["wall_ms"] <= 90_000
                and right["tick"] >= left["tick"]):
            raise ValueError("round telemetry stopped or went backwards")
    if (end["tick"] <= start["tick"] or end["world_ds"] <= start["world_ds"]
            or sum(x["ticks_in_window"] for x in samples) != end["tick"] - start["tick"]):
        raise ValueError("round ticks did not progress throughout the receipt")
    ticks_per_window = [x for x in samples if x["ticks_in_window"]]
    if any(x["rss_bytes"] is None for x in samples):
        raise ValueError("RSS telemetry unavailable")
    memory = {}
    for key in ("rss_bytes", "private_bytes", "private_resident_bytes"):
        if all(x.get(key) is not None for x in samples):
            values = [x[key] for x in samples]
            warm = next((x[key] for x in samples if x["wall_ms"] >= 600_000), None)
            memory[key] = {"start": values[0], "end": values[-1], "peak": max(values),
                           "growth": values[-1] - values[0],
                           "growth_after_10m": None if warm is None else values[-1] - warm}
    return {"memory": memory, "worst_window_p99_tick_us": max(x["p99_tick_us"] for x in ticks_per_window),
            "tick_overruns": sum(x["overruns_in_window"] for x in samples),
            "runtime_errors_at_start_capped": start["runtime_errors_capped"],
            "runtime_errors_at_end_capped": end["runtime_errors_capped"],
            "runtime_errors_during_soak_at_least": (
                end["runtime_errors_capped"] - start["runtime_errors_capped"]
            ), **receipt}


def run_child(command, game, log, seconds, setup_allowance):
    started = time.monotonic()
    last_live = None
    with log.open("wb") as stream, subprocess.Popen(
        command, cwd=game, stdout=stream, stderr=subprocess.STDOUT,
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    ) as child, log.open("rb") as reader:
        try:
            while child.poll() is None:
                now = time.monotonic()
                while True:
                    offset = reader.tell()
                    line = reader.readline()
                    if not line.endswith(b"\n"):
                        reader.seek(offset)
                        break
                    if line.startswith(SAMPLE.encode()):
                        last_live = now
                        row = json.loads(line[len(SAMPLE):])
                        print(f"Soak: {row['wall_ms'] // 1000}s, tick {row['tick']}", flush=True)
                reason = None
                if now - started > seconds + setup_allowance:
                    reason = "engine exceeded the playing-duration and setup allowance"
                elif last_live is None and now - started > setup_allowance:
                    reason = "engine did not enter the playing state within the setup allowance"
                elif last_live is not None and now - last_live > 120:
                    reason = "no round telemetry for two minutes"
                elif log.stat().st_size > 1_073_741_824:
                    reason = "engine log exceeded 1 GiB"
                if reason:
                    return reason
                time.sleep(0.25 if seconds < 10 else 2)
            return None if child.returncode == 0 else f"engine exited with status {child.returncode}"
        finally:
            if child.poll() is None:
                child.kill()
                child.wait()



def run(args):
    fixture = args.fixture.resolve(strict=True)
    if not (fixture / ".rustdream-soak-fixture").is_file():
        raise ValueError("provide a dedicated fixture with a .rustdream-soak-fixture marker")
    if args.world != Path(args.world).name or not args.world.lower().endswith(".dmb"):
        raise ValueError("world must be a DMB filename inside the fixture")
    if not (fixture / args.world).is_file():
        raise ValueError("the fixture does not contain the requested DMB")
    runtime = args.runtime.resolve(strict=True)
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(prefix="rustdream-round-soak-") as temp:
        game = Path(temp) / "game"
        # Exclude mutable runtime state and repository metadata. The prepared
        # fixture itself must not contain credentials or point at production.
        shutil.copytree(fixture, game, ignore=shutil.ignore_patterns(
            ".git", "data", "node_modules", "*.dyn.rsc", "*.dyn.rsc.lk"))
        (game / "data").mkdir(exist_ok=True)
        command = [str(runtime), args.world, "--auto", "--quiet", "--boot",
                   "--until-mc", "30000", "--serve", "4", "--headless-round", "30000",
                   "--round-soak-seconds", str(args.seconds)]
        log = Path(temp) / "engine.log"
        failure = run_child(command, game, log, args.seconds, args.setup_allowance)
        samples, completions = read_receipt(log)
        (out / "samples.json").write_text(json.dumps(samples, indent=2) + "\n", encoding="utf-8")
        try:
            if failure:
                raise ValueError(failure)
            summary = validate(samples, completions, args.seconds)
        except (ValueError, KeyError) as error:
            (out / "summary.json").write_text(json.dumps({"failure": str(error)}) + "\n", encoding="utf-8")
            raise
        (out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(summary), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime", required=True, type=Path)
    parser.add_argument("--fixture", required=True, type=Path)
    parser.add_argument("--world", default="tgstation.dmb")
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--seconds", type=int, default=21600)
    parser.add_argument("--setup-allowance", type=int, default=900)
    args = parser.parse_args()
    if not 1 <= args.seconds <= 86400 or args.setup_allowance < 1:
        parser.error("seconds must be 1..86400 and setup allowance positive")
    try:
        run(args)
    except (ValueError, KeyError, OSError) as error:
        parser.exit(1, f"soak: {error}\n")


if __name__ == "__main__":
    main()
