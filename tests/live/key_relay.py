"""Relay that gives a live client its own guest key.

Usage: python -I tests/live/key_relay.py <listen_port> <target_port> [--salt N]

Every stock DreamSeeker on one machine sends the same machine digest in its
0x001a login, so rustyond (like dd.exe) keys them all as one `Guest-<id>`, and
a second connection ends the first. To run two clients on one server, connect
the second through this relay: it decrypts the login, changes one digest byte
(XOR with the salt, default 1), recomputes the guest check word, re-encrypts it
and passes every other byte through unchanged. Each salt is a distinct,
stable computer id, so the client gets a key of its own.

This is test plumbing only; the server sees an ordinary, valid guest login.
"""

import argparse
import socket
import struct
import threading


def crc_xfer(data):
    """BYOND's resource CRC (CRC-32/XFER), as `src/net/resource.rs` res_id."""
    crc = 0xFFFFFFFF
    for b in data:
        crc ^= b << 24
        for _ in range(8):
            crc = ((crc << 1) ^ 0xAF) if crc & 0x80000000 else (crc << 1)
            crc &= 0xFFFFFFFF
    return crc


def decrypt(cipher, key):
    out = bytearray()
    s = 0
    for x in cipher[:-1]:
        p = (x - s - ((key >> (s & 31)) & 0xFF)) & 0xFF
        out.append(p)
        s = (s + p) & 0xFF
    return bytes(out), bool(cipher) and cipher[-1] == s


def encrypt(plain, key):
    out = bytearray()
    s = 0
    for p in plain:
        out.append((p + s + ((key >> (s & 31)) & 0xFF)) & 0xFF)
        s = (s + p) & 0xFF
    out.append(s)
    return bytes(out)


def login_key(base, nonce):
    n = len(nonce) // 4
    i = 0
    while i < n:
        w = struct.unpack_from("<I", nonce, i * 4)[0]
        if ((((w + 0x71BD632F) & 0xFFFFFFFF) >> 1) & 0x02004000) == 0:
            break
        i += 1
    j = i + 1
    return base if j >= n else (base + struct.unpack_from("<I", nonce, j * 4)[0]) & 0xFFFFFFFF


def rewrite_login(body, salt):
    """The login body with a different machine digest, laid out as
    `src/net/server.rs` parse_login reads it. None when it has no digest."""
    n = len(body)
    if n < 6:
        return None
    code = body[n - 6]
    tail_len = 6 if code == 0 else 12 if code <= 5 else code + 6
    if tail_len < 22 or tail_len > n:
        return None
    start = n - tail_len
    out = bytearray(body)
    digest = out[start + 6:start + 22]
    if not any(digest):
        return None
    # Change the first byte; keep it nonzero so the hex length stays the same.
    new = digest[0] ^ salt
    digest[0] = new if new else 0xFF
    out[start + 6:start + 22] = digest
    used = max(i for i, b in enumerate(digest) if b) + 1
    hexs = digest[:used].hex().encode()
    if tail_len >= 32:
        # The guest check word, where the tail is long enough to hold one.
        out[start + 22:start + 26] = struct.pack("<I", crc_xfer(b"Guest" + hexs))
    return bytes(out), crc_xfer(hexs)


class Link:
    def __init__(self, client, target_port, salt):
        self.client = client
        self.server = socket.create_connection(("127.0.0.1", target_port))
        self.salt = salt
        self.base = None
        self.key = None
        self.key_ready = threading.Event()

    def c2s(self):
        """Parse c2s frames until the login is rewritten, then pass bytes raw."""
        buf = bytearray()
        sequenced = False
        try:
            while True:
                chunk = self.client.recv(65536)
                if not chunk:
                    break
                buf.extend(chunk)
                out = bytearray()
                while buf is not None:
                    off = 2 if sequenced else 0
                    if len(buf) < off + 4:
                        break
                    typ, ln = struct.unpack_from(">HH", buf, off)
                    hdr = 4
                    if typ == 0x00A0 and ln == 6:
                        if len(buf) < off + 10:
                            break
                        typ, ln = struct.unpack_from(">HI", buf, off + 4)
                        hdr = 10
                    end = off + hdr + ln
                    if len(buf) < end:
                        break
                    frame = bytearray(buf[:end])
                    del buf[:end]
                    payload = bytes(frame[off + hdr:])
                    if not sequenced and typ == 0x0001:
                        proto, field2, field3 = struct.unpack_from("<III", payload, 0)
                        self.base = (field3 + (field2 << 16) + proto) & 0xFFFFFFFF
                        sequenced = True
                        out.extend(frame)
                        continue
                    if typ == 0x001A:
                        self.key_ready.wait(30)
                        plain, ok = decrypt(payload, self.key) if self.key is not None else (b"", False)
                        changed = rewrite_login(plain, self.salt) if ok else None
                        if changed:
                            body, cid = changed
                            frame[off + hdr:] = encrypt(body, self.key)
                            print(f"login rewritten: computer_id {cid} (Guest-{cid})", flush=True)
                        else:
                            why = "no digest" if ok else "undecodable (wrong key?)"
                            print(f"login passed unchanged ({why}): {plain.hex(' ')}", flush=True)
                        out.extend(frame)
                        out.extend(buf)
                        buf = None
                        break
                    out.extend(frame)
                if out:
                    self.server.sendall(out)
                if buf is None:
                    break
            while True:
                chunk = self.client.recv(65536)
                if not chunk:
                    break
                self.server.sendall(chunk)
        except OSError:
            pass
        finally:
            try:
                self.server.shutdown(socket.SHUT_WR)
            except OSError:
                pass

    def s2c(self):
        """Read the first s2c frame (the 0x0001 reply) for K_login; pass all bytes."""
        buf = bytearray()
        try:
            while True:
                chunk = self.server.recv(65536)
                if not chunk:
                    break
                if not self.key_ready.is_set():
                    buf.extend(chunk)
                    if len(buf) >= 4:
                        typ, ln = struct.unpack_from(">HH", buf, 0)
                        if len(buf) >= 4 + ln:
                            if typ == 0x0001 and self.base is not None:
                                plain, ok = decrypt(bytes(buf[4:4 + ln]), self.base)
                                if ok:
                                    self.key = login_key(self.base, plain[11:])
                            self.key_ready.set()
                self.client.sendall(chunk)
        except OSError:
            pass
        finally:
            self.key_ready.set()
            try:
                self.client.shutdown(socket.SHUT_WR)
            except OSError:
                pass

    def run(self):
        threads = [threading.Thread(target=self.c2s, daemon=True), threading.Thread(target=self.s2c, daemon=True)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        self.client.close()
        self.server.close()


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("listen_port", type=int)
    ap.add_argument("target_port", type=int)
    ap.add_argument("--salt", type=int, default=1, help="1-255; each value is its own computer id")
    args = ap.parse_args()
    salt = args.salt & 0xFF or 1
    relay = socket.socket()
    relay.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    relay.bind(("127.0.0.1", args.listen_port))
    relay.listen(8)
    print(f"key relay listening 127.0.0.1:{args.listen_port} -> 127.0.0.1:{args.target_port} salt {salt}", flush=True)
    while True:
        client, addr = relay.accept()
        try:
            link = Link(client, args.target_port, salt)
        except OSError as exc:
            print(f"client {addr}: server unreachable: {exc}", flush=True)
            client.close()
            continue
        threading.Thread(target=link.run, daemon=True).start()


if __name__ == "__main__":
    main()
