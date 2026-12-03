"""Compile external TGS DMAPI with Dream Maker and verify the bridge end to end."""

import argparse
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import shutil
import socket
import struct
from subprocess import TimeoutExpired
import sys
import tempfile
from threading import Thread
import time
from urllib.parse import parse_qs, urlencode, urlsplit
from xml.etree import ElementTree

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT / "tools" / "scripts"))
import winproc

LOOPBACK = "127.0.0.1"
ACCESS_IDENTIFIER = "dmapi+private&test"
INSTANCE = "DMAPI integration"
REVISION = "0123456789abcdef0123456789abcdef01234567"
STARTUP, PRIME = 1, 2
HEALTH_CHECK = 7
SAFE, INVISIBLE = 1, 2


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


@contextmanager
def bridge(host_version, api_version, validate_only):
    # Match the TGS BridgeController, BridgeResponse and RuntimeInformation
    # contract. The world still runs and validates the real DMAPI code.
    accepted = []
    errors = []

    class BridgeHandler(BaseHTTPRequestHandler):
        timeout = 3

        def log_message(self, message_format, *args):
            pass

        def do_GET(self):
            try:
                url = urlsplit(self.path)
                require(url.path == "/api/Bridge", f"Unexpected bridge path {url.path}")
                request = json.loads(parse_qs(url.query, strict_parsing=True)["data"][0])
                if request.get("accessIdentifier") != ACCESS_IDENTIFIER:
                    errors.append("Bridge rejected the Startup access identifier")
                    self.send_error(401)
                    return

                command = request["commandType"]
                response = {}
                if command == STARTUP:
                    require(accepted == [], "Unexpected repeat Startup")
                    require(request.get("version") == api_version, "Startup sent the wrong interop version")
                    require(request.get("minimumSecurityLevel") == SAFE, "Startup sent the wrong security level")
                    information = {
                        "serverVersion": host_version,
                        "serverPort": self.server.server_port,
                        "instanceName": INSTANCE,
                        "revision": {"commitSha": REVISION, "timestamp": "2026-01-01T00:00:00Z"},
                        "securityLevel": SAFE,
                        "visibility": INVISIBLE,
                        "testMerges": [],
                        "channels": [],
                    }
                    if validate_only:
                        information["apiValidateOnly"] = 1
                    response["runtimeInformation"] = information
                else:
                    require(command == PRIME and accepted == [STARTUP] and not validate_only,
                            f"Unexpected bridge command {command}")
                accepted.append(command)
            except (RuntimeError, ValueError, KeyError) as error:
                errors.append(str(error))
                response = {"errorMessage": str(error)}

            body = json.dumps(response).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    with HTTPServer((LOOPBACK, 0), BridgeHandler) as server:
        worker = Thread(target=server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True)
        worker.start()
        try:
            yield server.server_port, accepted, errors
        finally:
            server.shutdown()
            worker.join()


def query_health(port, access_identifier):
    query = urlencode({"tgs_data": json.dumps({"commandType": HEALTH_CHECK,
                                               "accessIdentifier": access_identifier})})
    request = bytes(5) + b"?" + query.encode("ascii") + b"\x00"
    with socket.create_connection((LOOPBACK, port), timeout=3) as sock, sock.makefile("rb") as reply:
        sock.sendall(struct.pack(">HH", 0x0083, len(request)) + request)
        header = reply.read(4)
        require(len(header) == 4, f"Truncated health Topic reply header {header!r}")
        opcode, size = struct.unpack(">HH", header)
        payload = reply.read(size)
    require(opcode == 0x0083 and len(payload) == size and payload.startswith(b"\x06")
            and payload.endswith(b"\x00"), f"Invalid health Topic reply {payload!r}")
    return json.loads(payload[1:-1])


def check(engine, exe, dmb, host_version, api_version, validate_only, timeout):
    mode = "validation only" if validate_only else "startup and health"
    print(f"Checking {engine} ({mode})", flush=True)
    with bridge(host_version, api_version, validate_only) as (bridge_port, accepted, errors):
        with socket.socket() as sock:
            sock.bind((LOOPBACK, 0))
            game_port = sock.getsockname()[1]
        params = urlencode({"server_service_version": api_version, "tgs_port": bridge_port,
                            "tgs_key": ACCESS_IDENTIFIER})
        if engine == "dd":
            args = [str(exe), dmb.name, str(game_port), "-ip", LOOPBACK,
                    "-safe", "-invisible", "-nowebclient", "-quiet", "-params", params]
        else:
            args = [str(exe), dmb.name, "--auto", "--listen", f"{LOOPBACK}:{game_port}",
                    "-safe", "--params", params]
        log_path = dmb.parent / "server.log"
        env = os.environ.copy()
        env.pop("RUSTDREAM_DD_AUTH", None)
        with log_path.open("wb") as log:
            process = winproc.popen(args, cwd=dmb.parent, stdout=log, stderr=log, env=env)
            try:
                deadline = time.monotonic() + timeout
                while time.monotonic() < deadline:
                    contents = log_path.read_text(errors="replace")
                    if process.poll() is not None or errors or "DMAPI ready" in contents:
                        break
                    time.sleep(0.05)
                contents = log_path.read_text(errors="replace")
                require(not errors, "; ".join(errors))
                if validate_only:
                    require(accepted == [STARTUP], f"Expected only Startup, got {accepted}")
                    require(process.poll() == 0, f"DMAPI validation did not exit cleanly: {process.poll()}")
                    require("DMAPI validation, exiting..." in contents, "No validation exit logged")
                    require("DMAPI startup |" not in contents, "Validation returned to normal startup")
                else:
                    status = f"DMAPI startup |1|2|{host_version}|{api_version}|{INSTANCE}|{SAFE}|{INVISIBLE}|{REVISION}"
                    require(status in contents, "Game did not report the expected DMAPI runtime information")
                    require("DMAPI ready" in contents and accepted == [STARTUP, PRIME],
                            f"Expected completed Startup and Prime, got {accepted}")
                    require("TGS error:" not in contents, "DMAPI logged a bridge error")
                    require(query_health(game_port, ACCESS_IDENTIFIER) == {"clientCount": 0},
                            "DMAPI rejected authenticated health Topic")
                    rejection = query_health(game_port, "invalid-access-identifier")
                    require(rejection == {"errorMessage": "Failed to decode accessIdentifier or it does not match!"},
                            f"Unexpected unauthenticated health Topic response {rejection}")
            except (RuntimeError, OSError, ValueError) as error:
                # Avoid printing complete DreamDaemon output, which can contain public addresses.
                evidence = [line for line in log_path.read_text(errors="replace").splitlines()
                            if any(marker in line for marker in ("DMAPI", "TGS", "runtime error", "error:"))]
                raise RuntimeError(f"{engine} ({mode}): {error}\n" + "\n".join(evidence)[-4000:]) from error
            finally:
                if process.poll() is None:
                    process.kill()
                process.wait(timeout=3)
    print(f"PASS: {engine} ({mode})", flush=True)


def main():
    default_byond = r"C:\Program Files (x86)\BYOND\bin" if os.name == "nt" else "/usr/local/byond/bin"
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tgs", type=Path, default=ROOT.parent / "larp-daemon", help="TGS source checkout")
    parser.add_argument("--byond-bin", type=Path, default=Path(os.environ.get("BYOND_BIN", default_byond)))
    parser.add_argument("--runtime", type=Path,
                        default=ROOT / "target" / "release" / ("byond-dmb.exe" if os.name == "nt" else "byond-dmb"))
    parser.add_argument("--engine", choices=("both", "dd", "rustdream"), default="both")
    parser.add_argument("--timeout", type=float, default=15, help="per-session timeout in seconds")
    args = parser.parse_args()
    if args.timeout <= 0:
        parser.error("--timeout must be positive")
    byond = args.byond_bin.resolve()
    dm = byond / ("dm.exe" if os.name == "nt" else "DreamMaker")
    dd = byond / ("dd.exe" if os.name == "nt" else "DreamDaemon")
    engines = {"dd": dd, "rustdream": args.runtime.resolve()}
    if args.engine != "both":
        engines = {args.engine: engines[args.engine]}
    for binary in (dm, *engines.values()):
        require(binary.is_file(), f"Missing executable {binary}")
    versions = ElementTree.parse(args.tgs / "build" / "Version.props")
    host_version = versions.findtext(".//{*}TgsCoreVersion")
    api_version = versions.findtext(".//{*}TgsInteropVersion")
    require(host_version and api_version, "Missing TGS version metadata")

    with tempfile.TemporaryDirectory(prefix="rustdream-tgs-") as temporary:
        work = Path(temporary)
        shutil.copytree(args.tgs / "src" / "DMAPI", work / "DMAPI")
        shutil.copyfile(HERE / "world.dme", work / "world.dme")
        result = winproc.run([str(dm), "-clean", "-DRUSTDREAM", "world.dme"], cwd=work,
                             capture_output=True, text=True, errors="replace", timeout=30)
        dmb = work / "world.dmb"
        require(result.returncode == 0 and dmb.is_file(),
                f"Dream Maker failed to compile TGS DMAPI\n{(result.stdout + result.stderr)[-4000:]}")
        for engine, exe in engines.items():
            for validate_only in (True, False):
                check(engine, exe, dmb, host_version, api_version, validate_only, args.timeout)


if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, OSError, TimeoutExpired) as error:
        sys.exit(f"FAIL: {error}")
