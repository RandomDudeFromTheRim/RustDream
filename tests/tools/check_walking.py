"""Compare automatic walking with the installed native DreamDaemon."""

import argparse
import json
import os
from pathlib import Path
import shutil
import socket
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/scripts"))
import winproc


def run_world(engine, executable, directory, source, towards_only):
    shutil.copyfile(source, directory / "walking.dmb")
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
    command = [str(executable), "walking.dmb"]
    if engine == "dd":
        command += [str(port), "-ip", "127.0.0.1", "-safe", "-invisible", "-nowebclient"]
    else:
        command += ["--auto", "--quiet", "--listen", f"127.0.0.1:{port}"]
    if towards_only:
        command += ["-params" if engine == "dd" else "--params", "towards_only=1"]
    env = os.environ.copy()
    env.pop("RUSTDREAM_DD_AUTH", None)
    if engine != "dd":
        env["RUSTYOND_REFCOUNT_AUDIT"] = "1"
        env["RUSTYOND_REFCOUNT_AUDIT_EVERY"] = "1"
    print(f"Checking {engine} walking", flush=True)
    result = winproc.run(command, cwd=directory, env=env, capture_output=True,
                         text=True, errors="replace", timeout=65)
    output = directory / "walking.json"
    if result.returncode or not output.is_file():
        raise RuntimeError(f"{engine} walking fixture failed ({result.returncode}):\n{(result.stdout + result.stderr)[-2500:]}")
    if "[refcount-audit]" in result.stderr:
        raise RuntimeError(f"{engine} walking ownership audit failed:\n{result.stderr[-2500:]}")
    return json.loads(output.read_text(encoding="utf-8-sig"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", choices=("dd", "both"), default="both")
    parser.add_argument("--towards-only", action="store_true")
    args = parser.parse_args()
    byond = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin"))
    with tempfile.TemporaryDirectory(prefix="rustdream-walking-") as temporary:
        work = Path(temporary)
        for source in (ROOT / "tests/tools/walking").iterdir():
            shutil.copyfile(source, work / source.name)
        result = winproc.run([str(byond / "dm.exe"), "walking.dme"], cwd=work,
                             capture_output=True, text=True, timeout=30)
        if result.returncode:
            raise RuntimeError((result.stdout + result.stderr)[-2500:])
        engines = {"dd": byond / "dd.exe"}
        if args.engine == "both":
            engines["rustdream"] = ROOT / "target/release/byond-dmb.exe"
        results = {}
        for engine, executable in engines.items():
            directory = work / engine
            directory.mkdir()
            results[engine] = run_world(engine, executable, directory, work / "walking.dmb", args.towards_only)
        if args.engine == "dd":
            for name, result in results["dd"].items():
                print(f"{name}: {json.dumps(result, separators=(',', ':'))}")
        else:
            if results["dd"].keys() != results["rustdream"].keys():
                raise RuntimeError("walking result case sets differ")
            differences = [name for name, expected in results["dd"].items()
                           if results["rustdream"].get(name) != expected]
            if differences:
                name = differences[0]
                raise RuntimeError(f"mismatched cases={differences}: first {name}: DD={results['dd'][name]!r}; RustDream={results['rustdream'][name]!r}")
            print(f"PASS: {len(results['dd'])} automatic-walk cases; timing, replacement, cancellation, blocked moves, ownership and slot order")


if __name__ == "__main__":
    main()
