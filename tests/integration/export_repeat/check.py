"""Run a tiny compiled world against a loopback HTTP server; never contacts an external host."""
import argparse
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import shutil
import subprocess
import tempfile
import threading
import time


EXPECTED_PATHS = ["/changing", "/changing", "/plain", "/plain"]


def check(dmb, command, stock=False):
    requests = []

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            conditional = bool(self.headers.get("If-None-Match") or self.headers.get("If-Modified-Since"))
            requests.append((self.path, conditional))
            body = str(len(requests)).encode()
            self.send_response(200)
            if self.path == "/changing":
                self.send_header("Cache-Control", "no-store")
                self.send_header("ETag", '"fixture"')
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    with tempfile.TemporaryDirectory(prefix="rustdream-export-") as directory, HTTPServer(("127.0.0.1", 0), Handler) as http:
        directory = Path(directory)
        shutil.copyfile(dmb, directory / "fixture.dmb")
        (directory / "fixture_port.txt").write_text(str(http.server_port), encoding="ascii")
        thread = threading.Thread(target=http.serve_forever)
        thread.start()
        result = directory / "fixture_result.txt"
        args = ["fixture.dmb", "0", "-safe", "-invisible", "-nowebclient"] if stock else [
            "fixture.dmb", "--auto", "--listen", "127.0.0.1:0",
        ]
        try:
            with (directory / "engine.log").open("w+", encoding="utf-8", errors="replace") as log:
                with subprocess.Popen(command + args, cwd=directory, stdout=log, stderr=subprocess.STDOUT) as proc:
                    try:
                        deadline = time.monotonic() + 15
                        while not result.exists() and proc.poll() is None and time.monotonic() < deadline:
                            time.sleep(0.025)
                        # Once the fixture writes its output, let the engine shut down
                        # before reading so a result file can't be partially written.
                        if result.exists():
                            proc.wait(timeout=5)
                    except subprocess.TimeoutExpired as exc:
                        log.seek(0)
                        raise RuntimeError(f"fixture did not shut down:\n{log.read()[-3000:]}") from exc
                    finally:
                        if proc.poll() is None:
                            proc.kill()
                            proc.wait()
                bodies = result.read_text(encoding="ascii").strip() if result.exists() else None
                if proc.returncode != 0 or bodies != "1|2|3|4" or requests != [(path, False) for path in EXPECTED_PATHS]:
                    log.seek(0)
                    raise RuntimeError(f"exit={proc.returncode}, bodies={bodies!r}, requests={requests!r}\n{log.read()[-3000:]}")
        finally:
            http.shutdown()
            thread.join()
    print("PASS: four fresh GETs and four distinct response bodies")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stock", action="store_true", help="use DreamDaemon launch arguments")
    parser.add_argument("dmb", type=Path)
    parser.add_argument("command", nargs=argparse.REMAINDER, help="absolute executable path and any wrapper arguments")
    args = parser.parse_args()
    command = args.command[1:] if args.command[:1] == ["--"] else args.command
    if not command:
        parser.error("an engine command is required after the DMB")
    check(args.dmb, command, args.stock)
