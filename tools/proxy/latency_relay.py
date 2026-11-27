"""Transparent BYOND relay with input-to-response latency capture.

Usage: python latency_relay.py <listen_port> <target_port> <log_path>

The relay timestamps every complete wire frame. A c2s input frame (0x0002,
0x0081, or 0x006b) starts a sample; the first s2c frame that is not a
keepalive/handshake/sync marker ends it. Samples are printed as p50/p95/p99
every 100 inputs and on Ctrl-C, and raw frame events are written to the log.

This is intentionally a measurement tool: it forwards bytes unchanged and does
not reinterpret or delay them.
"""

import signal
import socket
import struct
import sys
import threading
import time

listen_port = int(sys.argv[1])
target_port = int(sys.argv[2])
log_path = sys.argv[3]

INPUT_TYPES = {0x0002, 0x0081, 0x006B}
IGNORED_RESPONSES = {0x0001, 0x0016, 0x0090, 0x00BF}


class FrameParser:
    def __init__(self):
        self.buf = bytearray()
        self.sequenced = False

    def feed(self, chunk):
        self.buf.extend(chunk)
        out = []
        while True:
            frame = self.next()
            if frame is None:
                break
            out.append(frame)
        return out

    def next(self):
        data = self.buf
        off = 2 if self.sequenced else 0
        if len(data) < off + 4:
            return None
        seq = struct.unpack_from(">H", data, 0)[0] if self.sequenced else None
        typ, ln = struct.unpack_from(">HH", data, off)
        hdr = 4
        if typ == 0x00A0 and ln == 6:
            if len(data) < off + 10:
                return None
            typ, ln = struct.unpack_from(">HI", data, off + 4)
            hdr = 10
        end = off + hdr + ln
        if len(data) < end:
            return None
        payload = bytes(data[off + hdr:end])
        del data[:end]
        return seq, typ, payload


lock = threading.Lock()
files = {}
next_file = [1]
samples = []
printed = [0]


def open_log():
    with lock:
        n = next_file[0]
        next_file[0] += 1
        path = log_path if n == 1 else f"{log_path}.{n}"
        f = open(path, "w", encoding="utf-8", buffering=1)
        files[n] = f
        print(f"connection {n} -> {path}", flush=True)
        return f


def report(force=False):
    with lock:
        if not samples:
            return
        if not force and len(samples) - printed[0] < 100:
            return
        printed[0] = len(samples)
        ordered = sorted(samples)
        at = lambda q: ordered[(len(ordered) - 1) * q // 100]
        print(
            f"latency n={len(ordered)} p50={at(50) / 1e6:.2f}ms "
            f"p95={at(95) / 1e6:.2f}ms p99={at(99) / 1e6:.2f}ms "
            f"max={ordered[-1] / 1e6:.2f}ms",
            flush=True,
        )


class Connection:
    def __init__(self, client):
        self.client = client
        self.server = socket.create_connection(("127.0.0.1", target_port))
        self.file = None
        self.c2s = FrameParser()
        self.s2c = FrameParser()
        self.pending = []

    def log(self, t_ns, direction, typ, seq, payload):
        if self.file is None:
            self.file = open_log()
        tag = "" if seq is None else f"\tseq={seq:04x}"
        self.file.write(f"{t_ns}\t{direction}\t0x{typ:04x}\t{len(payload)}{tag}\n")

    def observe(self, direction, typ, seq, payload, t_ns):
        self.log(t_ns, direction, typ, seq, payload)
        with lock:
            if direction == "c2s" and typ in INPUT_TYPES:
                self.pending.append(t_ns)
            elif direction == "s2c" and typ not in IGNORED_RESPONSES and self.pending:
                start = self.pending.pop(0)
                samples.append(t_ns - start)
        report()

    def pump(self, src, dst, parser, direction):
        try:
            while True:
                chunk = src.recv(65536)
                if not chunk:
                    break
                now = time.perf_counter_ns()
                for seq, typ, payload in parser.feed(chunk):
                    self.observe(direction, typ, seq, payload, now)
                    if direction == "s2c" and typ == 0x0001:
                        self.c2s.sequenced = True
                dst.sendall(chunk)
        except Exception as exc:
            if self.file is not None:
                self.file.write(f"# {direction} error: {exc}\n")
        finally:
            try:
                dst.shutdown(socket.SHUT_WR)
            except OSError:
                pass

    def run(self):
        threads = [
            threading.Thread(target=self.pump, args=(self.client, self.server, self.c2s, "c2s"), daemon=True),
            threading.Thread(target=self.pump, args=(self.server, self.client, self.s2c, "s2c"), daemon=True),
        ]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
        self.client.close()
        self.server.close()
        if self.file is not None:
            self.file.close()
        report(force=True)


def stop(*_):
    report(force=True)
    raise SystemExit(0)


signal.signal(signal.SIGINT, stop)
signal.signal(signal.SIGTERM, stop)

if "/" in log_path and log_path.rsplit("/", 1)[0]:
    import os
    os.makedirs(log_path.rsplit("/", 1)[0], exist_ok=True)

relay = socket.socket()
relay.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
relay.bind(("127.0.0.1", listen_port))
relay.listen(8)
print(f"latency relay 127.0.0.1:{listen_port} -> 127.0.0.1:{target_port}", flush=True)

while True:
    client, _ = relay.accept()
    try:
        conn = Connection(client)
    except OSError as exc:
        print(f"target unreachable: {exc}", flush=True)
        client.close()
        continue
    threading.Thread(target=conn.run, daemon=True).start()
