"""Assert stock DreamSeeker relogs over the same TCP socket after world.Reboot."""

import argparse
import json
from contextlib import contextmanager
import os
from pathlib import Path
import shutil
import socket
from socketserver import BaseRequestHandler, ThreadingTCPServer
import struct
from subprocess import DEVNULL
import time
import sys
import tempfile
from threading import Event, Thread

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/scripts"))
import winproc


@contextmanager
def relay(target):
    stopped = Event()
    traces = []

    class Handler(BaseRequestHandler):
        def handle(self):
            frames = []
            hello_lengths = []
            traces.append({"frames": frames, "hello_lengths": hello_lengths})
            with socket.create_connection(("127.0.0.1", target)) as upstream:
                self.request.settimeout(0.2)
                upstream.settimeout(0.2)

                def copy(source, destination, parse=False):
                    buffered = bytearray()
                    sequenced = False
                    try:
                        while not stopped.is_set():
                            try:
                                data = source.recv(65536)
                            except socket.timeout:
                                continue
                            if not data:
                                break
                            if parse:
                                buffered.extend(data)
                                while True:
                                    off = 2 if sequenced else 0
                                    if len(buffered) < off + 4:
                                        break
                                    kind, length = struct.unpack_from(">HH", buffered, off)
                                    header = 4
                                    if kind == 0xa0 and length == 6:
                                        if len(buffered) < off + 10:
                                            break
                                        kind, length = struct.unpack_from(">HI", buffered, off + 4)
                                        header = 10
                                    end = off + header + length
                                    if len(buffered) < end:
                                        break
                                    del buffered[:end]
                                    frames.append(kind)
                                    if kind == 1:
                                        hello_lengths.append(length)
                                        sequenced = True
                            destination.sendall(data)
                    except OSError:
                        pass
                    finally:
                        try:
                            destination.shutdown(socket.SHUT_WR)
                        except OSError:
                            pass

                forward = Thread(target=copy, args=(self.request, upstream, True), daemon=True)
                forward.start()
                copy(upstream, self.request)
                stopped.set()
                forward.join(timeout=2)

    class Server(ThreadingTCPServer):
        daemon_threads = True

    with Server(("127.0.0.1", 0), Handler) as server:
        thread = Thread(target=server.serve_forever, kwargs={"poll_interval": 0.05}, daemon=True)
        thread.start()
        try:
            yield server.server_address[1], traces
        finally:
            stopped.set()
            server.shutdown()
            thread.join(timeout=2)


def seeker(*args):
    return winproc.run(["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass",
                        "-File", str(ROOT / "tests/live/seeker.ps1"), *args],
                       capture_output=True, text=True, errors="replace", timeout=25)


@contextmanager
def certification_oracle(byond, directory, enabled):
    if not enabled:
        yield None
        return
    for name in ("oracle.dme", "oracle.dm"):
        shutil.copyfile(ROOT / "tools/dd_auth" / name, directory / name)
    compiled = winproc.run([str(byond / "dm.exe"), "oracle.dme"], cwd=directory,
                           capture_output=True, text=True, timeout=30)
    if compiled.returncode:
        raise RuntimeError((compiled.stdout + compiled.stderr)[-2500:])
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
    command = [str(byond / "dd.exe"), "oracle.dmb", str(port), "-ip", "127.0.0.1",
               "-safe", "-invisible", "-nowebclient"]
    process = winproc.popen(command, cwd=directory, stdout=DEVNULL, stderr=DEVNULL)
    try:
        deadline = time.monotonic() + 5
        while True:
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=0.1):
                    break
            except OSError:
                if time.monotonic() >= deadline or process.poll() is not None:
                    raise RuntimeError("private DD verifier did not start")
                time.sleep(0.05)
        yield f"127.0.0.1:{port}"
    finally:
        if process.poll() is None:
            process.kill()
        process.wait(timeout=5)


def run_world(engine, executable, directory, source, verifier):
    shutil.copyfile(source, directory / "reboot.dmb")
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
    command = [str(executable), "reboot.dmb"]
    if engine == "dd":
        command += [str(port), "-ip", "127.0.0.1", "-safe", "-invisible", "-nowebclient"]
    else:
        command += ["--auto", "--quiet", "--listen", f"127.0.0.1:{port}"]
    env = os.environ.copy()
    env.pop("RUSTDREAM_DD_AUTH", None)
    if verifier:
        command += ["-params" if engine == "dd" else "--params", "require_account=1"]
        if engine != "dd":
            command += ["--dd-auth", verifier]
    with (directory / "server.txt").open("w", encoding="utf-8") as log:
        process = winproc.popen(command, cwd=directory, stdout=log, stderr=log, env=env)
        try:
            with relay(port) as (relay_port, traces):
                started = seeker("-Action", "start", "-Port", str(relay_port),
                                 "-Title", "Live Reboot Regression", "-WaitSec", "20", "-SkipPortCheck")
                if started.returncode:
                    raise RuntimeError(f"hidden client launch failed: {started.stderr[-1500:]}")
                try:
                    # The optional native verifier has its own 30-second deadline.
                    if process.wait(timeout=45):
                        raise RuntimeError(f"{engine} exited with {process.returncode}")
                except Exception as error:
                    log.flush()
                    markers = directory / "reboot.txt"
                    observed = markers.read_text(errors="replace") if markers.exists() else "no VM markers"
                    diagnostics = [line for line in (directory / "server.txt").read_text(errors="replace").splitlines()
                                   if any(word in line.lower() for word in ("error", "auth", "checksum", "expected"))]
                    raise RuntimeError(f"{engine}: {error}\n{observed}\n" + "\n".join(diagnostics)[-2000:]) from error
                connections = [trace["frames"] for trace in traces
                               if trace["frames"] and trace["frames"][0] == 1]
                if len(connections) != 1 or connections[0].count(1) != 2:
                    raise RuntimeError(f"{engine} did not recycle one socket: {connections}")
                print(f"{engine} handshake wire lengths: {[trace['hello_lengths'] for trace in traces]}", flush=True)
        finally:
            seeker("-Action", "close", "-Title", "Live Reboot Regression")
            seeker("-Action", "cleanup")
            if process.poll() is None:
                process.kill()
            process.wait(timeout=5)
    lines = (directory / "reboot.txt").read_text(encoding="utf-8-sig").splitlines()
    for generation in (1, 2):
        raw = (directory / f"maps{generation}.json").read_text(encoding="utf-8-sig")
        rows = json.loads(raw)
        active = {r["name"]: r["calls"] for r in rows if r["calls"] > 0 and r.get("unit") == "s"}
        if "SendMaps: Per client" in active:
            raise RuntimeError(f"{engine} unexpectedly counted the worker aggregate")
        if active.get("SendMaps: Per client: Map data") != active.get("SendMaps: Per client: Map data: Check eye position"):
            raise RuntimeError(f"{engine} inconsistent eye checks: {active}")
        required = {"SendMaps", "SendMaps: Per client: Map data",
                    "SendMaps: Per client: Map data: Check eye position"}
        if missing := required - active.keys():
            raise RuntimeError(f"{engine} generation {generation} missing {missing}, got {active}")
        print(f"{engine} generation {generation} active SendMaps rows: {len(active)}", flush=True)
    if "2:client-New identity=1 mob=1" not in lines:
        raise RuntimeError(f"{engine} lost the client across reboot: {lines}")
    if verifier and ("1:account=1" not in lines or "2:account=1" not in lines):
        raise RuntimeError(f"{engine} lost certified account identity: {lines}")
    print(f"PASS: {engine} same-socket reboot, two handshakes, relogin and fresh mob", flush=True)
    return lines


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", choices=("dd", "both"), default="both")
    parser.add_argument("--certify", action="store_true")
    args = parser.parse_args()
    byond = Path(os.environ.get("BYOND_BIN", "C:/Program Files (x86)/BYOND/bin"))
    with tempfile.TemporaryDirectory(prefix="rustdream-live-reboot-") as temporary:
        work = Path(temporary)
        shutil.copyfile(ROOT / "tests/live/reboot/reboot.dme", work / "reboot.dme")
        result = winproc.run([str(byond / "dm.exe"), "reboot.dme"], cwd=work,
                             capture_output=True, text=True, timeout=30)
        if result.returncode:
            raise RuntimeError((result.stdout + result.stderr)[-2500:])
        engines = {"dd": byond / "dd.exe"}
        if args.engine == "both":
            engines["rustdream"] = ROOT / "target/release/byond-dmb.exe"
        results = {}
        with certification_oracle(byond, work, args.certify) as verifier:
            for engine, executable in engines.items():
                directory = work / engine
                directory.mkdir()
                results[engine] = run_world(engine, executable, directory, work / "reboot.dmb", verifier)
        if args.engine == "both" and results["dd"] != results["rustdream"]:
            raise RuntimeError(f"Reboot lifecycle order differs: {results!r}")
        if args.engine == "dd":
            print("\n".join(results["dd"]))


if __name__ == "__main__":
    main()
