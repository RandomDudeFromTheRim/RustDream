"""Compare HTTP GET world.Export() results with DreamDaemon on a loopback fixture.

    python -B -I tests/tools/check_http_export.py [--engine dd] [--runtime PATH]
"""

import argparse
from contextlib import contextmanager
from itertools import zip_longest
import json
import os
from pathlib import Path
import shutil
import socket
from socketserver import StreamRequestHandler, TCPServer
from subprocess import TimeoutExpired
import sys
import tempfile
from threading import Thread
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/scripts"))
import winproc

LOOPBACK = "127.0.0.1"


def response(status, body=b"", headers=(), *, content_length=None):
    length = len(body) if content_length is None else content_length
    lines = (f"HTTP/1.1 {status}", "Connection: close", f"Content-Length: {length}", *headers)
    return "\r\n".join(lines).encode("ascii") + b"\r\n\r\n" + body


RESPONSES = {
    "/ok": response("200 OK", b"hello HTTP\nnext line\n", ("Content-Type: text/plain",)),
    "/empty": response("204 No Content", headers=("X-Empty: yes",)),
    "/missing": response("404 Archive Missing", b"missing\n"),
    "/headers": response("200 OK", b"headers\n", (
        "X-Repeat: one", "X-Repeat: two", "x-repeat: lower", "X-Repeat322: explicit", "X-Repeat: three",
        "X-Space:    padded  ", "X-Tab: \tpadded\t ", "X-Empty:",
    )),
    "/many": response("200 OK", b"many headers\n", tuple(f"X-Many-{i:03d}: value-{i}" for i in range(110))),
    "/invalid": response("200 OK", b"invalid headers\n", ("X-Invalid Name: field",)),
    "/reset": b"",
    "/redirect": response("302 Found", b"discard this redirect body", (
        "Location: /ok", "X-Redirect: intermediate",
    )),
    "/partial": response("200 OK", b"truncated", ("X-Partial: yes",), content_length=50),
    "/collision": response("200 OK", b"collision body\n", (
        "STATUS: one", "CONTENT: header value", "STATUS: two", "Content: mixed case",
    )),
    "/delayed": response("200 OK", b"timer unblocked HTTP\n"),
}
EXPECTED_ROUTES = ["/ok", "/empty", "/missing", "/headers", "/many", "/invalid", "/reset", "/redirect", "/ok",
                   "/partial", "/collision", "/delayed"]


@contextmanager
def http_peer(timer_marker):
    requests = []
    delayed_after_timer = []

    class Handler(StreamRequestHandler):
        timeout = 3

        def handle(self):
            request = self.rfile.readline(4096).split()
            if len(request) != 3:
                return
            while self.rfile.readline(4096) not in (b"\r\n", b""):
                pass
            method, path, _ = request
            route = path.decode("ascii")
            requests.append((method, route))
            if route == "/delayed":
                deadline = time.monotonic() + 3
                while not timer_marker.is_file() and time.monotonic() < deadline:
                    time.sleep(0.01)
                delayed_after_timer.append(timer_marker.is_file())
            reply = RESPONSES.get(route, response("404 Unexpected Route"))
            self.wfile.write(reply)

    with TCPServer((LOOPBACK, 0), Handler) as server:
        worker = Thread(target=server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True)
        worker.start()
        try:
            yield server.server_address[1], requests, delayed_after_timer
        finally:
            server.shutdown()
            worker.join()


def run_engine(engine, executable, work, dmb):
    print(f"Checking {engine} HTTP Export", flush=True)
    world = work / dmb.name
    shutil.copyfile(dmb, world)
    with http_peer(work / "timer.txt") as (http_port, requests, delayed_after_timer):
        with socket.socket() as reservation:
            reservation.bind((LOOPBACK, 0))
            game_port = reservation.getsockname()[1]
        command = [str(executable), world.name]
        params = f"http_port={http_port}"
        if engine == "dd":
            command += [str(game_port), "-ip", LOOPBACK, "-safe", "-invisible", "-nowebclient", "-params", params]
        else:
            command += ["--auto", "--listen", f"{LOOPBACK}:{game_port}", "-safe", "--params", params]
        env = os.environ.copy()
        env.pop("RUSTDREAM_DD_AUTH", None)
        result = winproc.run(command, cwd=work, capture_output=True, text=True, errors="replace",
                             env=env, timeout=15)
        output = work / "export.json"
        if result.returncode or not output.is_file():
            evidence = [line for line in (result.stdout + result.stderr).splitlines()
                        if "error" in line.lower() or "export" in line.lower()]
            raise RuntimeError(f"{engine} did not complete ({result.returncode}):\n" + "\n".join(evidence)[-3000:])
        observed = json.loads(output.read_text(encoding="utf-8-sig"))
        if requests != [(b"GET", route) for route in EXPECTED_ROUTES]:
            raise RuntimeError(f"{engine} sent unexpected HTTP requests {requests!r}")
        if delayed_after_timer != [True] or observed.get("timer_ran") != 1:
            raise RuntimeError(f"{engine} did not run the spawned timer while waiting for HTTP")
        ok = observed.get("ok")
        if not isinstance(ok, dict) or ok.get("content") != {"file": "hello HTTP\nnext line\n"}:
            raise RuntimeError(f"{engine} did not read back the Export resource: {ok}")
        return observed


def report_difference(name, expected, actual):
    if not isinstance(expected, dict) or not isinstance(actual, dict):
        print(f"{name}: DreamDaemon {expected!r}, RustDream {actual!r}")
        return
    for key in ("length", "status", "content"):
        if expected[key] != actual.get(key):
            print(f"{name}.{key}: DreamDaemon {expected[key]!r}, RustDream {actual.get(key)!r}")
    pairs = zip_longest(expected["entries"], actual.get("entries", ()))
    for index, (expected_entry, actual_entry) in enumerate(pairs, 1):
        if expected_entry != actual_entry:
            print(f"{name}.entry[{index}]: DreamDaemon {expected_entry!r}, RustDream {actual_entry!r}")
            break


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", choices=("both", "dd"), default="both")
    parser.add_argument("--runtime", type=Path,
                        default=ROOT / "target/release" / ("byond-dmb.exe" if os.name == "nt" else "byond-dmb"))
    args = parser.parse_args()
    default_byond = "C:/Program Files (x86)/BYOND/bin" if os.name == "nt" else "/usr/local/byond/bin"
    byond = Path(os.environ.get("BYOND_BIN", default_byond)).resolve()
    compiler = byond / ("dm.exe" if os.name == "nt" else "DreamMaker")
    daemon = byond / ("dd.exe" if os.name == "nt" else "DreamDaemon")
    engines = {"dd": daemon}
    if args.engine == "both":
        engines["rustdream"] = args.runtime.resolve()
    for executable in (compiler, *engines.values()):
        if not executable.is_file():
            raise RuntimeError(f"Missing executable {executable}")

    with tempfile.TemporaryDirectory(prefix="rustdream-http-export-") as temporary:
        work = Path(temporary)
        source = ROOT / "tests/tools/http_export/http_export.dme"
        shutil.copyfile(source, work / source.name)
        compiled = winproc.run([str(compiler), source.name], cwd=work, capture_output=True, text=True, timeout=30)
        dmb = (work / source.name).with_suffix(".dmb")
        if compiled.returncode or not dmb.is_file():
            raise RuntimeError("Dream Maker failed to compile fixture\n" + (compiled.stdout + compiled.stderr)[-3000:])
        results = {}
        for engine, executable in engines.items():
            directory = work / engine
            directory.mkdir()
            results[engine] = run_engine(engine, executable, directory, dmb)

        oracle = results["dd"]
        if args.engine == "dd":
            for name, value in oracle.items():
                print(f"{name} {json.dumps(value)}")
            return
        actual = results["rustdream"]
        for name, expected in oracle.items():
            received = actual.get(name)
            if received != expected:
                report_difference(name, expected, received)
        if actual != oracle:
            raise RuntimeError("RustDream HTTP Export results differ from DreamDaemon")
        print("PASS: HTTP Export status, ordered headers, body files, redirects and asynchronous completion")


if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, ValueError, OSError, TimeoutExpired) as error:
        sys.exit(f"FAIL: {error}")
