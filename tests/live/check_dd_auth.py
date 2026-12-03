"""Verify the DD certification handoff with the signed-in stock DreamSeeker."""

import argparse
import os
from pathlib import Path
import re
import socket
import struct
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "scripts"))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import winproc
from key_relay import crc_xfer, decrypt, encrypt, login_key

BYOND = Path(os.environ.get("BYOND_BIN") or r"C:\Program Files (x86)\BYOND\bin")
SEEKER = ROOT / "tests" / "live" / "seeker.ps1"
ORACLE = ROOT / "tools" / "dd_auth"
GAME = """/world
    name = "RustDream certification test"
    mob = /mob/visitor
    maxx = 1
    maxy = 1
    maxz = 1

/mob/visitor

/client/New(TopicData)
    if(findtext(key, "Guest-") == 1)
        world.log << "CERT TEST GUEST"
    else if(ckey != "" && computer_id != "" && isnum(IsByondMember()) && TopicData == "auth_test=1")
        world.log << "CERT TEST ACCOUNT"
    ..()
"""


def available_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def wait_listening(port, process):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline and process.poll() is None:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=0.25):
                return
        except OSError:
            time.sleep(0.1)
    raise SystemExit("test server did not start")


def seeker(*args):
    return winproc.run(
        ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(SEEKER), *args],
        capture_output=True,
        text=True,
        errors="replace",
    )


def compile_world(directory, name):
    result = winproc.run([str(BYOND / "dm.exe"), name], cwd=directory, capture_output=True, text=True)
    if result.returncode:
        raise SystemExit(f"Dream Maker could not compile {name}\n{result.stdout}{result.stderr}")


def check_guest(port, log):
    with socket.create_connection(("127.0.0.1", port), timeout=3) as sock, sock.makefile("rb") as stream:
        handshake = struct.pack("<IIIIIH", 516, 276, 0x7143, (1667 << 16) | 7, 0, 0x4000)
        sock.sendall(struct.pack(">HH", 1, len(handshake)) + handshake)
        opcode, size = struct.unpack(">HH", stream.read(4))
        base = 0x7143 + (276 << 16) + 516
        reply, valid = decrypt(stream.read(size), base)
        if opcode != 1 or not valid:
            raise SystemExit("test guest did not receive a valid handshake")
        key = login_key(base, reply[11:])
        digest = bytes(range(1, 17))
        check = crc_xfer(b"Guest" + digest.hex().encode())
        body = b"\0\xff" + bytes(6) + digest + struct.pack("<I", check) + b"\x1a" + bytes(5)
        cipher = encrypt(body, key)
        sock.sendall(struct.pack(">HHH", 7, 0x1A, len(cipher)) + cipher)
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            if "CERT TEST GUEST" in log.read_text(errors="replace"):
                print("PASS: unsigned login reached the RustDream VM as an unverified guest")
                return
            time.sleep(0.1)
        raise SystemExit("test guest did not reach the RustDream VM")


def check(exe, expected, connections, use_environment=False):
    with tempfile.TemporaryDirectory(prefix="rustdream-dd-auth-") as tmp:
        work = Path(tmp)
        for source in ("oracle.dm", "oracle.dme"):
            (work / source).write_bytes((ORACLE / source).read_bytes())
        (work / "game.dme").write_text(GAME, encoding="utf-8")
        compile_world(work, "oracle.dme")
        compile_world(work, "game.dme")

        oracle_port, game_port = available_port(), available_port()
        while game_port == oracle_port:
            game_port = available_port()
        oracle = [
            str(BYOND / "dd.exe"), "oracle.dmb", str(oracle_port), "-ip", "127.0.0.1",
            "-safe", "-invisible", "-nowebclient", "-quiet",
        ]
        game = [
            str(exe), "game.dmb", "--auto", "--listen", f"127.0.0.1:{game_port}",
        ]
        env = os.environ.copy()
        env.pop("RUSTDREAM_DD_AUTH", None)
        if use_environment:
            env["RUSTDREAM_DD_AUTH"] = f"127.0.0.1:{oracle_port}"
        else:
            game.extend(["--dd-auth", f"127.0.0.1:{oracle_port}"])
        env.pop("RUSTYOND_WIRE_LOG", None)
        with (
            (work / "game.log").open("w") as log,
            winproc.popen(oracle, cwd=work, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as dd,
            winproc.popen(game, cwd=work, stdout=log, stderr=log, env=env) as runtime,
        ):
            try:
                wait_listening(oracle_port, dd)
                wait_listening(game_port, runtime)
                for attempt in range(1, connections + 1):
                    connected = seeker("-Action", "start", "-Port", str(game_port), "-Title",
                                       "RustDream certification test", "-Query", "auth_test=1", "-WaitSec", "35")
                    output = (work / "game.log").read_text(errors="replace")
                    check_login(connected, output, expected, attempt)
                    print(f"PASS: stock DreamSeeker reached the RustDream VM as {expected.lower()} (login {attempt})")
                    seeker("-Action", "close", "-Title", "RustDream certification test")
                    seeker("-Action", "cleanup")
                if expected == "ACCOUNT":
                    check_guest(game_port, work / "game.log")
            finally:
                seeker("-Action", "close", "-Title", "RustDream certification test")
                seeker("-Action", "cleanup")
                runtime.terminate()
                dd.terminate()


def check_login(connected, output, expected, attempt):
    if output.count(f"CERT TEST {expected}") == attempt:
        return
    if "CERT TEST GUEST" in output:
        raise SystemExit("stock DreamSeeker signed in as an unverified guest")
    unexpected = re.search(r"unexpected DD auth frame (0x[0-9a-f]{4})", output)
    if unexpected:
        raise SystemExit(f"certification did not complete (unexpected DD auth frame {unexpected[1]})")
    for reason in (
        "DD auth requires live hub verification",
        "DD auth exchange timed out",
        "DD auth socket closed",
        "DD auth client exchange failed",
        "DD auth client confirmation timed out",
        "DD auth world config is incompatible",
    ):
        if reason in output:
            raise SystemExit(f"certification did not complete ({reason})")
    if "a DreamSeeker is open on the user's desktop" in connected.stderr:
        raise SystemExit("hidden test blocked by an existing DreamSeeker on the user's desktop")
    status = "opened a window" if connected.returncode == 0 else "opened no game window"
    peers = output.count("[net] connect ")
    raise SystemExit(f"stock DreamSeeker {status}; no matching VM login ({peers} TCP connections)")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=ROOT / "target" / "release" / "byond-dmb.exe")
    parser.add_argument("--expect-guest", action="store_true", help="use when stock DreamSeeker is signed out")
    parser.add_argument("--connections", type=int, default=2, choices=range(1, 10))
    parser.add_argument("--environment", action="store_true", help="configure the verifier through TGS-style server.env")
    options = parser.parse_args()
    check(options.exe.resolve(), "GUEST" if options.expect_guest else "ACCOUNT", options.connections, options.environment)
