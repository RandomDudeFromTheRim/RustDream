"""Compare automatic-walk cancellation through default and overridden client procs."""

import json
import os
from pathlib import Path
import shutil
import socket
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/scripts"))
import winproc
from check_reboot import seeker


def run_world(engine, executable, directory, source):
    shutil.copyfile(source, directory / "walkcancel.dmb")
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
    command = [str(executable), "walkcancel.dmb"]
    if engine == "dd":
        command += [str(port), "-ip", "127.0.0.1", "-safe", "-invisible", "-nowebclient"]
    else:
        command += ["--auto", "--quiet", "--listen", f"127.0.0.1:{port}"]
    env = os.environ.copy()
    env.pop("RUSTDREAM_DD_AUTH", None)
    print(f"Checking {engine} client walk cancellation", flush=True)
    with (directory / "server.txt").open("w", encoding="utf-8") as log:
        process = winproc.popen(command, cwd=directory, env=env, stdout=log, stderr=log)
        try:
            started = seeker("-Action", "start", "-Port", str(port),
                             "-Title", "Automatic Walk Cancellation", "-WaitSec", "15")
            if started.returncode:
                raise RuntimeError(f"hidden client launch failed: {started.stderr[-1500:]}")
            output = directory / "walkcancel.json"
            deadline = time.monotonic() + 15
            input_sent = False
            center_sent = False
            while not output.exists():
                if not input_sent and (directory / "input_ready.txt").exists():
                    sent = seeker("-Action", "keys", "-Keys", "up",
                                  "-Title", "Automatic Walk Cancellation")
                    if sent.returncode:
                        raise RuntimeError(f"hidden direction key failed: {sent.stderr[-1500:]}")
                    input_sent = True
                if not center_sent and (directory / "center_ready.txt").exists():
                    sent = seeker("-Action", "text", "-Text", "CenterWalk",
                                  "-Title", "Automatic Walk Cancellation")
                    if sent.returncode:
                        raise RuntimeError(f"hidden Center verb failed: {sent.stderr[-1500:]}")
                    center_sent = True
                if process.poll() is not None or time.monotonic() >= deadline:
                    raise RuntimeError(f"{engine} cancellation fixture failed: "
                                       + (directory / "server.txt").read_text(errors="replace")[-2000:])
                time.sleep(0.05)
            return json.loads(output.read_text(encoding="utf-8-sig"))
        finally:
            seeker("-Action", "close", "-Title", "Automatic Walk Cancellation")
            seeker("-Action", "cleanup")
            if process.poll() is None:
                process.kill()
            process.wait(timeout=5)


def main():
    byond = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin"))
    with tempfile.TemporaryDirectory(prefix="rustdream-walkcancel-") as temporary:
        work = Path(temporary)
        shutil.copyfile(ROOT / "tests/live/walkcancel/walkcancel.dme", work / "walkcancel.dme")
        compiled = winproc.run([str(byond / "dm.exe"), "walkcancel.dme"], cwd=work,
                               capture_output=True, text=True, timeout=30)
        if compiled.returncode:
            raise RuntimeError((compiled.stdout + compiled.stderr)[-2500:])
        results = {}
        for engine, executable in (("dd", byond / "dd.exe"),
                                   ("rustdream", ROOT / "target/release/byond-dmb.exe")):
            directory = work / engine
            directory.mkdir()
            results[engine] = run_world(engine, executable, directory, work / "walkcancel.dmb")
        if results["dd"] != results["rustdream"]:
            raise RuntimeError(f"cancellation mismatch: {results!r}")
        print(f"PASS: {len(results['dd'])} native client-walking cancellation cases")


if __name__ == "__main__":
    main()
