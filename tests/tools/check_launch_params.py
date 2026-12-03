"""Compare managed launch parameters and pre-New port with native DreamDaemon."""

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


def checked(command, directory):
    result = winproc.run(command, cwd=directory, capture_output=True, text=True, timeout=30)
    if result.returncode:
        raise AssertionError(f"launch failed ({result.returncode}): {result.stderr[-1500:]}")


def main():
    byond = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin"))
    compiler = byond / ("dm.exe" if os.name == "nt" else "DreamMaker")
    daemon = byond / ("dd.exe" if os.name == "nt" else "DreamDaemon")
    runtime = ROOT / "target/release" / ("byond-dmb.exe" if os.name == "nt" else "byond-dmb")
    for executable in (compiler, daemon, runtime):
        if not executable.is_file():
            raise SystemExit(f"missing {executable}; install BYOND/set BYOND_BIN and build release")
    with tempfile.TemporaryDirectory(prefix="rustdream-launch-") as temporary:
        work = Path(temporary)
        for source in (ROOT / "tests/tools/launch_params").iterdir():
            shutil.copyfile(source, work / source.name)
        checked([str(compiler), "launch_params.dme"], work)
        with socket.socket() as reservation:
            reservation.bind(("127.0.0.1", 0))
            port = reservation.getsockname()[1]
        for values in ([], ["token=a%2Bb&dupe=one&flag&empty=", "dupe=two&space=hello+world"]):
            oracle_args = [str(daemon), "launch_params.dmb", str(port), "-ip", "127.0.0.1", "-invisible", "-safe", "-nowebclient"]
            runtime_args = [str(runtime), "launch_params.dmb", "--auto", "--quiet", "--listen", f"127.0.0.1:{port}"]
            for value in values:
                oracle_args.extend(["-params", value])
                runtime_args.extend(["--params", value])
            result_file = work / "launch.json"
            checked(oracle_args, work)
            oracle = json.loads(result_file.read_text(encoding="utf-8-sig"))
            result_file.unlink()
            checked(runtime_args, work)
            actual = json.loads(result_file.read_text(encoding="utf-8-sig"))
            assert actual == oracle, (oracle, actual)
            assert actual["port"] == port, actual
            print(f"PASS: {'repeated encoded' if values else 'empty'} launch params, global initializer, pre-New port", flush=True)
            result_file.unlink()


if __name__ == "__main__":
    main()
