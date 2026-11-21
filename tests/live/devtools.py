"""Inspect DreamSeeker's browser controls (WebView2) over the DevTools protocol.

Start the client with `seeker.ps1 -Action start -DevTools 9222`, which opens a
remote-debugging port on 127.0.0.1. Nothing is shown on screen; this only
talks to that port. Standard library only.

  python -I tests/live/devtools.py list   [--port 9222]
  python -I tests/live/devtools.py eval   [--port 9222] <page> <js-expression>
  python -I tests/live/devtools.py console [--port 9222] [--sec 3] <page>

<page> matches a target's URL or title (substring, case-insensitive), e.g.
`statbrowser`. `console` prints the buffered console messages and exceptions
the page has logged so far, then whatever arrives within --sec seconds.
An expression that starts with `-` goes after `--`.
"""

import argparse
import base64
import json
import os
import select
import socket
import struct
import sys
import time
import urllib.request

sys.stdout.reconfigure(encoding="utf-8", errors="replace")


def targets(port):
    with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/list", timeout=5) as r:
        return json.load(r)


def find(port, page):
    page = page.lower()
    hits = [t for t in targets(port) if t.get("type") == "page"
            and (page in t.get("url", "").lower() or page in t.get("title", "").lower())]
    if not hits:
        raise SystemExit(f"no page matching {page!r}; try `list`")
    return hits[0]


class Socket:
    """Minimal RFC 6455 client: text frames out (masked), frames in."""

    def __init__(self, url):
        rest = url.split("://", 1)[1]
        hostport, path = rest.split("/", 1)
        host, port = hostport.split(":")
        self.sock = socket.create_connection((host, int(port)), timeout=10)
        key = base64.b64encode(os.urandom(16)).decode()
        self.sock.sendall((f"GET /{path} HTTP/1.1\r\nHost: {hostport}\r\nUpgrade: websocket\r\n"
                           f"Connection: Upgrade\r\nSec-WebSocket-Key: {key}\r\n"
                           "Sec-WebSocket-Version: 13\r\n\r\n").encode())
        head = b""
        while b"\r\n\r\n" not in head:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise SystemExit("websocket handshake failed")
            head += chunk
        if b" 101 " not in head.split(b"\r\n", 1)[0]:
            raise SystemExit(f"websocket handshake refused: {head[:200]!r}")
        self.buf = head.split(b"\r\n\r\n", 1)[1]
        self.next_id = 1

    def _read(self, n):
        while len(self.buf) < n:
            chunk = self.sock.recv(65536)
            if not chunk:
                raise EOFError
            self.buf += chunk
        out, self.buf = self.buf[:n], self.buf[n:]
        return out

    def recv(self):
        message = b""
        while True:
            b0, b1 = self._read(2)
            n = b1 & 0x7F
            if n == 126:
                n = struct.unpack(">H", self._read(2))[0]
            elif n == 127:
                n = struct.unpack(">Q", self._read(8))[0]
            payload = self._read(n)
            opcode = b0 & 0x0F
            if opcode == 0x8:
                raise EOFError("DevTools closed the connection")
            if opcode == 0x9:
                self._send_frame(0xA, payload)
                continue
            if opcode == 0xA:
                continue
            message += payload
            if b0 & 0x80:
                return json.loads(message)

    def send(self, method, params=None):
        mid = self.next_id
        self.next_id += 1
        self._send_frame(0x1, json.dumps({"id": mid, "method": method, "params": params or {}}).encode())
        return mid

    def _send_frame(self, opcode, data):
        mask = os.urandom(4)
        n = len(data)
        if n < 126:
            length = bytes([0x80 | n])
        elif n < 65536:
            length = bytes([0x80 | 126]) + struct.pack(">H", n)
        else:
            length = bytes([0x80 | 127]) + struct.pack(">Q", n)
        self.sock.sendall(bytes([0x80 | opcode]) + length + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(data)))

    def call(self, method, params=None, events=None):
        mid = self.send(method, params)
        while True:
            msg = self.recv()
            if msg.get("id") == mid:
                if "error" in msg:
                    raise SystemExit(f"{method}: {msg['error']}")
                return msg.get("result", {})
            if events is not None:
                events.append(msg)


def describe(event):
    method, p = event.get("method"), event.get("params", {})
    if method == "Runtime.consoleAPICalled":
        args = " ".join(str(a.get("value", a.get("description", a.get("type")))) for a in p.get("args", []))
        return f"console.{p.get('type')}: {args}"
    if method == "Runtime.exceptionThrown":
        d = p.get("exceptionDetails", {})
        exc = d.get("exception", {}).get("description") or d.get("text")
        return f"exception at {d.get('url', '')}:{d.get('lineNumber')}:{d.get('columnNumber')}: {exc}"
    if method == "Log.entryAdded":
        e = p.get("entry", {})
        return f"log.{e.get('level')} [{e.get('source')}] {e.get('text')} {e.get('url', '')}"
    return None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("command", choices=["list", "eval", "console"])
    ap.add_argument("page", nargs="?")
    ap.add_argument("expr", nargs="?")
    ap.add_argument("--port", type=int, default=9222)
    ap.add_argument("--sec", type=float, default=3)
    a = ap.parse_intermixed_args()
    if a.command == "list":
        for t in targets(a.port):
            print(f"{t.get('type'):8} {t.get('title', '')[:40]:40} {t.get('url', '')[:150]}")
        return
    if not a.page:
        raise SystemExit("name a page")
    ws = Socket(find(a.port, a.page)["webSocketDebuggerUrl"])
    if a.command == "eval":
        if not a.expr:
            raise SystemExit("give a JS expression")
        r = ws.call("Runtime.evaluate", {"expression": a.expr, "returnByValue": True, "awaitPromise": True})
        if "exceptionDetails" in r:
            print("exception:", r["exceptionDetails"].get("exception", {}).get("description", r["exceptionDetails"]))
        else:
            print(json.dumps(r.get("result", {}).get("value"), indent=1, ensure_ascii=False))
        return
    events = []
    ws.call("Runtime.enable", events=events)
    ws.call("Log.enable", events=events)
    end = time.time() + a.sec
    while time.time() < end:
        if ws.buf or select.select([ws.sock], [], [], 0.2)[0]:
            try:
                events.append(ws.recv())
            except (socket.timeout, TimeoutError, EOFError):
                break
    for e in events:
        line = describe(e)
        if line:
            print(line)


if __name__ == "__main__":
    main()
