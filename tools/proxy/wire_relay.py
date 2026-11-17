"""Transparent BYOND wire relay with raw-frame logging.

Usage: python wire_relay.py <listen_port> <target_port> <log_path>
"""

import socket
import struct
import sys
import threading

listen_port = int(sys.argv[1])
target_port = int(sys.argv[2])
log_path = sys.argv[3]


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
        need = off + 4
        if len(data) < need:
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
        payload = bytes(data[off + hdr : end])
        del data[:end]
        return seq, typ, payload


log_file = open(log_path, "w", encoding="utf-8", buffering=1)
log_lock = threading.Lock()
state = {"sequenced": False}


def log(direction, seq, typ, payload):
    tag = "" if seq is None else f" seq={seq:04x}"
    with log_lock:
        log_file.write(
            f"{direction}{tag} type=0x{typ:04x} len={len(payload)} {payload.hex(' ')}\n"
        )
        log_file.flush()


def pump(src, dst, parser, direction):
    try:
        while True:
            chunk = src.recv(65536)
            if not chunk:
                break
            # Only c2s frames carry the 2-byte sequence prefix. DreamDaemon's
            # s2c frames stay unsequenced for the whole session.
            if direction == "c2s" and parser.sequenced != state["sequenced"]:
                parser.sequenced = state["sequenced"]
            for seq, typ, payload in parser.feed(chunk):
                log(direction, seq, typ, payload)
                if direction == "s2c" and typ == 0x0001:
                    state["sequenced"] = True
                    c2_parser.sequenced = True
            dst.sendall(chunk)
    except Exception as exc:
        with log_lock:
            log_file.write(f"{direction} error: {exc}\n")
            log_file.flush()
    finally:
        try:
            dst.shutdown(socket.SHUT_WR)
        except OSError:
            pass


relay = socket.socket()
relay.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
relay.bind(("127.0.0.1", listen_port))
relay.listen(1)
print(f"relay listening 127.0.0.1:{listen_port} -> 127.0.0.1:{target_port}", flush=True)

client, caddr = relay.accept()
print(f"client {caddr}", flush=True)
server = socket.create_connection(("127.0.0.1", target_port))
print("server connected", flush=True)

c2_parser = FrameParser()
s2_parser = FrameParser()

threads = [
    threading.Thread(target=pump, args=(client, server, c2_parser, "c2s"), daemon=True),
    threading.Thread(target=pump, args=(server, client, s2_parser, "s2c"), daemon=True),
]
for thread in threads:
    thread.start()
for thread in threads:
    thread.join()

client.close()
server.close()
relay.close()
log_file.close()
