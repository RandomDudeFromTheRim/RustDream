"""Compare listener changes through world.OpenPort() with native DreamDaemon."""

import json
import os
from pathlib import Path
import shutil
import socket
import struct
import sys
import tempfile
import time
from urllib.parse import urlencode

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/scripts"))
import winproc

LOOPBACK = "127.0.0.1"


def reserve():
    listener = socket.socket()
    listener.bind((LOOPBACK, 0))
    listener.listen()
    return listener


def wait_json(path, process):
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline and process.poll() is None:
        try:
            return json.loads(path.read_text(encoding="utf-8-sig"))
        except (FileNotFoundError, json.JSONDecodeError):
            time.sleep(0.05)
    raise AssertionError(f"missing {path.name} (process status {process.poll()})")


def topic(listener_port, mode, **args):
    query = b"\0" * 5 + b"?" + urlencode({"mode": mode, **args}).encode("ascii") + b"\0"
    with socket.create_connection((LOOPBACK, listener_port), timeout=3) as sock, sock.makefile("rb") as reply:
        sock.sendall(struct.pack(">HH", 0x0083, len(query)) + query)
        header = reply.read(4)
        assert len(header) == 4, (listener_port, mode, header)
        opcode, size = struct.unpack(">HH", header)
        payload = reply.read(size)
        assert opcode == 0x0083 and len(payload) == size and payload[:1] == b"\x06", (mode, payload)
        return payload[1:-1].decode("ascii")


def assert_closed(port):
    try:
        with socket.create_connection((LOOPBACK, port), timeout=0.5):
            raise AssertionError(f"port {port} still accepts connections")
    except (ConnectionRefusedError, TimeoutError):
        pass


def reopen(directory, marker, process):
    (directory / marker).touch()
    result = wait_json(directory / f"{marker}.json", process)
    port = result["port"]
    assert result["result"] == port and port > 0, result
    assert topic(port, "read") == str(port)
    return port


def check(executable, is_oracle, directory, has_override):
    with reserve() as original, reserve() as moved, reserve() as occupied, reserve() as wrap_target:
        initial = original.getsockname()[1]
        startup = moved.getsockname()[1]
        blocked = occupied.getsockname()[1]
        wrapped = wrap_target.getsockname()[1]
        original.close()
        moved.close()
        wrap_target.close()
        params = f"startup={startup}"
        stem = "override" if has_override else "open_port"
        command = [str(executable), f"{stem}.dmb"]
        command += ([str(initial), "-ip", LOOPBACK, "-safe", "-invisible", "-nowebclient", "-params", params]
                    if is_oracle else ["--auto", "--quiet", "--listen", f"{LOOPBACK}:{initial}", "--params", params])
        log = directory / "server.log"
        with log.open("wb") as output:
            process = winproc.popen(command, cwd=directory, stdout=output, stderr=output)
            try:
                result = wait_json(directory / "startup.json", process)
                expected = {"initial": initial, "port": startup, "result": startup, "overrides": int(has_override)}
                assert result == expected, (expected, result)
                assert_closed(initial)
                unchanged = f"{startup}|{startup}"
                assert topic(startup, "number", port=startup) == unchanged
                assert topic(startup, "number", port=f"{startup}.9") == unchanged
                assert topic(startup, "default") == unchanged
                assert topic(startup, "null") == unchanged
                assert topic(startup, "text", port=f"+{startup}suffix") == unchanged
                assert topic(startup, "text", port="AnY") == unchanged
                assert topic(startup, "text", port="AuTo") == unchanged

                assert topic(startup, "number", port=wrapped + 65536) == f"{wrapped}|{wrapped}"
                assert_closed(startup)
                assert topic(wrapped, "number", port=blocked, reopen="after_failure") == "0|0"
                assert_closed(wrapped)
                current = reopen(directory, "after_failure", process)
                assert topic(current, "text", port="NoNe", reopen="after_close") == "0|0"
                assert_closed(current)
                current = reopen(directory, "after_close", process)
                assert topic(current, "text", port="LoCaL", reopen="after_local") == "0|0"
                assert_closed(current)
                current = reopen(directory, "after_local", process)
                assert topic(current, "shutdown") == "bye"
                assert process.wait(timeout=8) == 0
            except Exception as error:
                raise AssertionError(f"{executable.name}: {error}\n{log.read_text(errors='replace')[-2500:]}") from error
            finally:
                if process.poll() is None:
                    process.kill()
                process.wait(timeout=8)


def main():
    byond = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin"))
    compiler = byond / ("dm.exe" if os.name == "nt" else "DreamMaker")
    daemon = byond / ("dd.exe" if os.name == "nt" else "DreamDaemon")
    runtime = ROOT / "target/release" / ("byond-dmb.exe" if os.name == "nt" else "byond-dmb")
    for executable in (compiler, daemon, runtime):
        if not executable.is_file():
            raise SystemExit(f"missing {executable}; install BYOND/set BYOND_BIN and build release")

    with tempfile.TemporaryDirectory(prefix="rustdream-open-port-") as temporary:
        work = Path(temporary)
        for source in (ROOT / "tests/tools/open_port").iterdir():
            shutil.copyfile(source, work / source.name)
        (work / "override.dme").write_text('#define OVERRIDE_OPEN_PORT\n#include "open_port.dm"\n', encoding="ascii")
        for stem in ("open_port", "override"):
            compiled = winproc.run([str(compiler), f"{stem}.dme"], cwd=work, capture_output=True, text=True, timeout=30)
            assert compiled.returncode == 0, (compiled.stdout + compiled.stderr)[-2500:]
            for name, executable in (("DreamDaemon", daemon), ("RustDream", runtime)):
                directory = work / f"{stem}-{name}"
                directory.mkdir()
                shutil.copyfile(work / f"{stem}.dmb", directory / f"{stem}.dmb")
                check(executable, name == "DreamDaemon", directory, stem == "override")
                print(f"PASS: {name} {stem}: startup, same port, Any, bind failure, close and reopen", flush=True)


if __name__ == "__main__":
    main()
