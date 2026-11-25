#!/usr/bin/env python3
"""Start and stop the BYOND wire relay without windows, with a pidfile.

    python tools/scripts/relay.py start --listen 26062 --target 26061 --log-dir "$env:TEMP\rustyond-wire" --name dd-transit
    python tools/scripts/relay.py status
    python tools/scripts/relay.py stop --listen 26062

A start with no --log uses a timestamped name under --log-dir, so an earlier
capture is never overwritten. --log names an exact path and is refused if that
file exists unless --force is given. The relay stays up until stopped.
"""

import argparse
import json
import os
import socket
import sys
import tempfile
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from winproc import alive, kill, popen  # noqa: E402  (no console windows)

STATE = Path(tempfile.gettempdir()) / "rustyond-relay"


def listening(port):
    with socket.socket() as s:
        s.settimeout(0.3)
        return s.connect_ex(("127.0.0.1", port)) == 0


def start(args):
    STATE.mkdir(exist_ok=True)
    pidfile = STATE / f"{args.listen}.json"
    if pidfile.exists():
        old = json.loads(pidfile.read_text())
        if alive(old["pid"]):
            raise SystemExit(f"port {args.listen} already has our relay (pid {old['pid']}); stop it first")
    if listening(args.listen):
        raise SystemExit(f"something else is already listening on {args.listen}")

    log_dir = Path(args.log_dir).resolve() if args.log_dir else Path.cwd().resolve()
    log_dir.mkdir(parents=True, exist_ok=True)
    if args.log:
        log = Path(args.log).resolve()
    else:
        log = log_dir / f"{args.name}-{time.strftime('%Y%m%d-%H%M%S')}.hex"
    if log.exists() and not args.force:
        raise SystemExit(f"capture already exists: {log}; choose another path or pass --force")

    script = REPO / "tools" / "proxy" / "wire_relay.py"
    out = open(STATE / f"{args.listen}.out", "w")
    err = open(STATE / f"{args.listen}.err", "w")
    proc = popen(
        [sys.executable, "-I", str(script), str(args.listen), str(args.target), str(log)],
        stdout=out, stderr=err,
    )
    pidfile.write_text(json.dumps({
        "pid": proc.pid,
        "listen": args.listen,
        "target": args.target,
        "log": str(log),
    }))
    deadline = time.time() + args.wait_sec
    while time.time() < deadline:
        if proc.poll() is not None:
            pidfile.unlink(missing_ok=True)
            raise SystemExit(f"relay exited with {proc.returncode}; see {STATE / f'{args.listen}.err'}")
        if listening(args.listen):
            print(f"relay listening on 127.0.0.1:{args.listen} -> 127.0.0.1:{args.target} "
                  f"(pid {proc.pid}); log {log}")
            return
        time.sleep(0.2)
    kill(proc.pid)
    pidfile.unlink(missing_ok=True)
    raise SystemExit(f"pid {proc.pid} did not open {args.listen} after {args.wait_sec} s")


def stop_port(port):
    pidfile = STATE / f"{port}.json"
    if not pidfile.exists():
        return f"{port}: nothing of ours"
    info = json.loads(pidfile.read_text())
    if alive(info["pid"]):
        kill(info["pid"])
    pidfile.unlink()
    return f"{port}: stopped relay pid {info['pid']}"


def stop(args):
    ports = [p.stem for p in STATE.glob("*.json")] if args.all else [str(args.listen)]
    for port in ports:
        print(stop_port(port))


def status(_args):
    rows = sorted(STATE.glob("*.json")) if STATE.exists() else []
    if not rows:
        print("no relays of ours")
    for p in rows:
        info = json.loads(p.read_text())
        state = "running" if alive(info["pid"]) else "gone"
        print(f"{p.stem}: {info['listen']} -> {info['target']} pid {info['pid']} {state} {info['log']}")


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("start")
    s.add_argument("--listen", type=int, required=True)
    s.add_argument("--target", type=int, required=True)
    s.add_argument("--log")
    s.add_argument("--log-dir")
    s.add_argument("--name", default="capture")
    s.add_argument("--force", action="store_true")
    s.add_argument("--wait-sec", type=float, default=10)
    t = sub.add_parser("stop")
    t.add_argument("--listen", type=int)
    t.add_argument("--all", action="store_true")
    sub.add_parser("status")
    args = ap.parse_args()
    if args.cmd == "start" and args.log and args.log_dir:
        raise SystemExit("use either --log or --log-dir, not both")
    if args.cmd == "stop" and not (args.listen or args.all):
        raise SystemExit("stop needs --listen or --all")
    {"start": start, "stop": stop, "status": status}[args.cmd](args)


if __name__ == "__main__":
    main()
