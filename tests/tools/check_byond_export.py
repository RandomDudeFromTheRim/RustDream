"""Compare BYOND server Topics between DreamDaemon and RustDream."""

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import random
import shutil
import socket
from subprocess import TimeoutExpired
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/scripts"))
import winproc

LOOPBACK = "127.0.0.1"
FILES = {
    "payload": random.Random(5161667).randbytes(1_100_000),
    "compressible": b"server file transfer\x00\n" * 10_000,
    "empty": b"",
}


def command(engine, world, port, params):
    executable, native = engine
    cmd = [str(executable), world.name]
    if native:
        return cmd + [str(port), "-ip", LOOPBACK, "-safe", "-invisible", "-nowebclient", "-params", params]
    return cmd + ["--auto", "--listen", f"{LOOPBACK}:{port}", "--quiet", "-safe", "--params", params]


def child_environment():
    env = os.environ.copy()
    env.pop("RUSTDREAM_DD_AUTH", None)
    return env


@contextmanager
def listener(engine, world, port):
    with (world.parent / "receiver.log").open("wb") as log:
        process = winproc.popen(command(engine, world, port, ""), cwd=world.parent,
                                stdout=log, stderr=log, env=child_environment())
        try:
            deadline = time.monotonic() + 10
            while process.poll() is None and time.monotonic() < deadline:
                if (world.parent / "ready.txt").is_file():
                    break
                time.sleep(0.05)
            else:
                raise RuntimeError(f"{engine[0].name} Topic receiver did not start ({process.poll()})")
            yield
        finally:
            if process.poll() is None:
                process.kill()
            process.wait(timeout=5)


def ports():
    with socket.socket() as receiver, socket.socket() as sender:
        receiver.bind((LOOPBACK, 0))
        sender.bind((LOOPBACK, 0))
        return receiver.getsockname()[1], sender.getsockname()[1]


def check(sender, receiver, root, compiled):
    world_files = []
    for role in ("sender", "receiver"):
        directory = root / role
        directory.mkdir()
        world = directory / compiled.name
        shutil.copyfile(compiled, world)
        world_files.append(world)
    sender_world, receiver_world = world_files
    for name, payload in FILES.items():
        (sender_world.parent / f"{name}.bin").write_bytes(payload)
    receive_port, send_port = ports()
    with listener(receiver, receiver_world, receive_port):
        # Native DD can lose the callback for an already cached resource.
        # Exercise cache hits against RustDream separately from wire parity.
        params = f"peer={receive_port}" + ("&repeat=1" if not receiver[1] else "")
        try:
            result = winproc.run(command(sender, sender_world, send_port, params),
                                 cwd=sender_world.parent, env=child_environment(), capture_output=True,
                                 text=True, errors="replace", timeout=25)
        except TimeoutExpired as error:
            send_log = (error.stdout or b"").decode(errors="replace")
            receive_log = (receiver_world.parent / "receiver.log").read_text(errors="replace")
            cases = [line for line in (send_log + receive_log).splitlines() if "BYOND EXPORT CASE:" in line]
            progress = sender_world.parent / "progress.txt"
            if progress.is_file():
                cases += progress.read_text(errors="replace").splitlines()
            raise RuntimeError(f"Export timed out\n" + "\n".join(cases)[-2500:]) from error
        output = sender_world.parent / "export.json"
        if result.returncode or not output.is_file():
            evidence = [line for line in (result.stdout + result.stderr).splitlines()
                        if "error" in line.lower() or "export" in line.lower()]
            raise RuntimeError(f"{sender[0].name} Export did not complete ({result.returncode}):\n"
                               + "\n".join(evidence)[-2500:])
        observed = json.loads(output.read_text(encoding="utf-8-sig"))
    actual_port = observed.pop("local_port")
    actual_address = observed.pop("address")
    assert actual_port == send_port, (send_port, actual_port)
    assert actual_address == f"{LOOPBACK}:{send_port}|1|1", (send_port, actual_address, observed)
    for name, payload in FILES.items():
        path = receiver_world.parent / f"{name}.received"
        assert path.is_file() and path.read_bytes() == payload, (name, observed)
    return observed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native-only", action="store_true", help="run the DreamDaemon oracle alone")
    args = parser.parse_args()
    default_byond = "C:/Program Files (x86)/BYOND/bin" if os.name == "nt" else "/usr/local/byond/bin"
    byond = Path(os.environ.get("BYOND_BIN", default_byond)).resolve()
    compiler = byond / ("dm.exe" if os.name == "nt" else "DreamMaker")
    daemon = byond / ("dd.exe" if os.name == "nt" else "DreamDaemon")
    runtime = ROOT / "target/release" / ("byond-dmb.exe" if os.name == "nt" else "byond-dmb")
    engines = {"DreamDaemon": (daemon, True)}
    if not args.native_only:
        engines["RustDream"] = (runtime, False)
    for executable in (compiler, *(path for path, _ in engines.values())):
        if not executable.is_file():
            raise RuntimeError(f"Missing executable {executable}")

    with tempfile.TemporaryDirectory(prefix="rustdream-byond-export-") as temporary:
        work = Path(temporary)
        source = ROOT / "tests/tools/byond_export/byond_export.dme"
        shutil.copyfile(source, work / source.name)
        compiled = winproc.run([str(compiler), source.name], cwd=work, capture_output=True, text=True, timeout=30)
        dmb = (work / source.name).with_suffix(".dmb")
        if compiled.returncode or not dmb.is_file():
            raise RuntimeError((compiled.stdout + compiled.stderr)[-2500:])

        expected = {"empty": "echo:", "text": "export réponse", "number": -12.75, "null": None,
                    "unsupported": None, "path": "echo:/path?x=1", "delayed": "awake", "timer": 1,
                    "file": 1, "late_import": 1, "compressible": 1, "empty_file": 1,
                    "savefile": "BYOND savefile export",
                    "missing_file": 1, "outside_topic": 1}
        for sender in engines:
            for receiver in engines:
                print(f"Checking {sender} to {receiver}", flush=True)
                directory = work / f"{sender}-{receiver}"
                directory.mkdir()
                result = check(engines[sender], engines[receiver], directory, dmb)
                if receiver == "RustDream":
                    assert result.pop("cached") == 1, result
                assert result == expected, (expected, result)
                print(f"PASS: {sender} to {receiver} Topics, timers and file transfers", flush=True)


if __name__ == "__main__":
    main()
