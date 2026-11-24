#!/usr/bin/env python3
"""Start/stop wire_relay.py processes without windows, with pidfiles.

    python tools/proxy/relay.py start --listen 26062 --target 26061 --log cap.txt
    python tools/proxy/relay.py stop --listen 26062
    python tools/proxy/relay.py stop --all

The relay accepts client connections on --listen and forwards them to --target,
writing one raw capture per connection. Each start writes a pidfile under
%TEMP%/rustyond-relay; stop ends only pids from those files.
"""

import argparse
import json
import os
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "scripts"))
from winproc import alive, kill, popen  # noqa: E402

STATE = Path(tempfile.gettempdir()) / "rustyond-relay"
RELAY = HERE / "wire_relay.py"


def listening(port):
    with socket.socket() as sock:
        sock.settimeout(0.3)
        return sock.connect_ex(("127.0.0.1", port)) == 0


def start(args):
    STATE.mkdir(exist_ok=True)
    pidfile = STATE / f"{args.listen}.json"
    if pidfile.exists():
        old = json.loads(pidfile.read_text())
        if alive(old["pid"]):
            raise SystemExit(f"relay {args.listen} is already running (pid {old['pid']})")
    if listening(args.listen):
        raise SystemExit(f"something else is listening on 127.0.0.1:{args.listen}")
    log = Path(args.log).resolve()
    log.parent.mkdir(parents=True, exist_ok=True)
    outfile = (STATE / f"{args.listen}.out").open("w")
    errfile = (STATE / f"{args.listen}.err").open("w")
    proc = popen([sys.executable, "-I", str(RELAY), str(args.listen), str(args.target), str(log)],
                 stdin=subprocess.DEVNULL, stdout=outfile, stderr=errfile)
    pidfile.write_text(json.dumps({"pid": proc.pid, "listen": args.listen, "target": args.target, "log": str(log)}))
    # The relay writes its own line only after bind()/listen(). A cold Python
    # start under a loaded machine can outlast a fixed sleep, and an early TCP
    # probe can fail even though the socket is bound, so wait for that line and
    # then confirm the port answers.
    deadline = time.monotonic() + 30.0
    marker = STATE / f"{args.listen}.out"
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            raise SystemExit(f"relay exited with {proc.returncode}; see {STATE / args.listen}.err")
        if marker.exists() and "relay listening" in marker.read_text(errors="replace") and listening(args.listen):
            break
        time.sleep(0.1)
    else:
        raise SystemExit(f"relay pid {proc.pid} did not announce listening on {args.listen}")
    print(f"relay 127.0.0.1:{args.listen} -> {args.target} (pid {proc.pid}); capture {log}")


def stop(args):
    ports = [p.stem for p in STATE.glob("*.json")] if args.all else [str(args.listen)]
    for port in ports:
        pidfile = STATE / f"{port}.json"
        if not pidfile.exists():
            print(f"{port}: no relay of ours")
            continue
        info = json.loads(pidfile.read_text())
        if alive(info["pid"]):
            kill(info["pid"])
        pidfile.unlink()
        print(f"{port}: stopped relay pid {info['pid']}")


def status():
    if not STATE.exists():
        print("no relays of ours")
        return
    for pidfile in sorted(STATE.glob("*.json")):
        info = json.loads(pidfile.read_text())
        print(f"{pidfile.stem}: {'running' if alive(info['pid']) else 'dead'} pid={info['pid']} -> {info['target']} log={info['log']}")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="action", required=True)
    p_start = sub.add_parser("start")
    p_start.add_argument("--listen", type=int, required=True)
    p_start.add_argument("--target", type=int, required=True)
    p_start.add_argument("--log", required=True)
    p_stop = sub.add_parser("stop")
    p_stop.add_argument("--listen", type=int)
    p_stop.add_argument("--all", action="store_true")
    sub.add_parser("status")
    args = parser.parse_args()
    if args.action == "start":
        start(args)
    elif args.action == "stop":
        if not args.all and args.listen is None:
            p_stop.error("stop needs --listen or --all")
        stop(args)
    else:
        status()


if __name__ == "__main__":
    main()
