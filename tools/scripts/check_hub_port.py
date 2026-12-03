"""Verify the private DD and public RustDream listeners can share a port."""

import argparse
from contextlib import contextmanager
import ipaddress
import os
from pathlib import Path
import socket
import struct
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import winproc

LOOPBACK = "127.0.0.1"
WORLD = '/world\n\tvisibility = 0\n\tmaxx = 1\n\tmaxy = 1\n\tmaxz = 1\n'
CONNECTION_TEST = struct.pack(">HH", 0x00BF, 0)
CONNECTION_REPLY = struct.pack(">HHB", 0x00BF, 1, 1)


def local_ipv4():
    # Resolve which local interface would be used without sending a packet.
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as route:
        route.connect(("192.0.2.1", 1))
        return route.getsockname()[0]


def unused_port(bind):
    with socket.socket() as private, socket.socket() as game:
        private.bind((LOOPBACK, 0))
        port = private.getsockname()[1]
        game.bind((bind, port))
        return port


@contextmanager
def background(command, work):
    process = winproc.popen(command, cwd=work, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        yield process
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


def wait_probe(host, port, process, server):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline and process.poll() is None:
        try:
            with socket.create_connection((host, port), timeout=0.5) as conn, conn.makefile("rb") as wire:
                conn.sendall(CONNECTION_TEST)
                if wire.read(len(CONNECTION_REPLY)) != CONNECTION_REPLY or wire.read(1):
                    raise SystemExit(f"{server} returned an invalid BYOND reachability reply")
                return
        except OSError:
            time.sleep(0.1)
    raise SystemExit(f"{server} did not answer the BYOND reachability probe")


def run(bind, runtime, maker, daemon):
    port = unused_port(bind)
    with tempfile.TemporaryDirectory(prefix="rustdream-hub-preflight-") as directory:
        work = Path(directory)
        (work / "private.dme").write_text(WORLD, encoding="utf-8")
        compiled = winproc.run([str(maker), "private.dme"], cwd=work, capture_output=True, text=True)
        if compiled.returncode:
            raise SystemExit(f"Dream Maker could not compile the test world\n{compiled.stdout}{compiled.stderr}")
        private = [str(daemon), "private.dmb", str(port), "-ip", LOOPBACK, "-safe", "-invisible", "-nowebclient"]
        game = [
            str(runtime), "private.dmb", "--auto", "--listen", f"{bind}:{port}",
            "--dd-auth", f"{LOOPBACK}:{port}",
        ]
        with background(private, work) as dd:
            wait_probe(LOOPBACK, port, dd, "DreamDaemon")
            with background(game, work) as rust:
                wait_probe(bind, port, rust, "RustDream")
                wait_probe(LOOPBACK, port, dd, "DreamDaemon")
    print("PASS: both listeners answered the BYOND reachability probe on the same TCP port")


def main():
    windows = os.name == "nt"
    default_byond = os.environ.get("BYOND_BIN") or (r"C:\Program Files (x86)\BYOND\bin" if windows else None)
    runtime_name = "byond-dmb.exe" if windows else "byond-dmb"
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bind", type=ipaddress.IPv4Address, help="local non-loopback interface to test")
    parser.add_argument("--runtime", type=Path, default=ROOT / "target" / "release" / runtime_name)
    parser.add_argument("--byond-bin", type=Path, default=default_byond)
    args = parser.parse_args()
    if args.byond_bin is None:
        parser.error("set --byond-bin or BYOND_BIN to the BYOND installation's executable directory")
    bind = args.bind or ipaddress.IPv4Address(local_ipv4())
    if bind.is_loopback or bind.is_unspecified or bind.is_multicast:
        parser.error("--bind needs an assigned non-loopback IPv4 address")
    maker = (args.byond_bin / ("dm.exe" if windows else "DreamMaker")).resolve()
    daemon = (args.byond_bin / ("dd.exe" if windows else "DreamDaemon")).resolve()
    run(str(bind), args.runtime.resolve(), maker, daemon)


if __name__ == "__main__":
    main()
