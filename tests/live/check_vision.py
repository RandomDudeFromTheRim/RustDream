"""Live vision comparison: dd.exe and rustyond, same client steps, wire captured.

Usage (repo root):
    python tools/scripts/machine_slot.py live -- python -I tests/live/check_vision.py [--build fast] [--engines dd,ours]

Serves tests/live/vision.dmb (compiled here when its .dme is newer) on each
engine behind tools/proxy/wire_relay.py, drives a stock DreamSeeker on the
hidden desktop (seeker.ps1): login with lobby vision, the Join verb (sight 0,
see_invisible 25), twelve steps east (past the received map cache), the Wide
verb (SEE_BLACKNESS). It saves a screenshot after each step group under logs/
and prints, per engine, the vision fields of every s2c 0x0007 and every map
refresh (0x0061 / 0x0012 / 0x0014), so the two runs can be compared.
"""

import argparse
import os
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "tools" / "scripts"))
sys.path.insert(0, str(REPO / "tools" / "proxy"))
import winproc  # noqa: E402
from decode_capture import LINE, decrypt_body, login_key  # noqa: E402

LIVE = REPO / "tests" / "live"
SERVE = REPO / "tools" / "scripts" / "serve.py"
RELAY = REPO / "tools" / "proxy" / "wire_relay.py"
SEEKER = LIVE / "seeker.ps1"
STATE = Path(tempfile.gettempdir()) / "rustyond-serve"
DESKTOP = "rustyond-vision"
TITLE = "Vision Test"
PORTS = {"dd": (26211, 26221), "ours": (26212, 26222)}


def seeker(action, *args):
    cmd = ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(SEEKER),
           "-Action", action, "-Title", TITLE, "-Desktop", DESKTOP, *args]
    r = winproc.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError(f"seeker {action} failed: {r.stdout}{r.stderr}")
    return r.stdout


def wait_log(port, pattern, since=0, timeout=30):
    """Wait for `pattern` in either server log; returns the total line count."""
    end = time.time() + timeout
    while time.time() < end:
        lines = []
        for ext in ("out", "err"):
            path = STATE / f"{port}.{ext}"
            if path.exists():
                lines += path.read_text(encoding="utf-8", errors="replace").splitlines()
        hits = [l for l in lines if pattern in l]
        if len(hits) > since:
            return len(hits)
        time.sleep(0.2)
    raise RuntimeError(f"port {port}: no '{pattern}' within {timeout}s")


def compile_fixture():
    dme, dmb = LIVE / "vision.dme", LIVE / "vision.dmb"
    if not (LIVE / "live.dmi").exists():
        winproc.run([sys.executable, "-I", str(LIVE / "make_dmi.py"), str(LIVE / "live.dmi")], check=True)
    if dmb.exists() and dmb.stat().st_mtime >= dme.stat().st_mtime:
        return dmb
    bin_dir = Path(os.environ.get("BYOND_BIN", r"C:\Program Files (x86)\BYOND\bin"))
    winproc.run([str(bin_dir / "dm.exe"), str(dme)], check=True, capture_output=True)
    return dmb


def run_engine(engine, dmb, build, out_dir):
    port, relay_port = PORTS[engine]
    cap = out_dir / f"vision-{engine}.cap.txt"
    for old in out_dir.glob(f"vision-{engine}.cap.txt*"):
        old.unlink()
    winproc.run([sys.executable, "-I", str(SERVE), "start", "--engine", engine, "--dmb", str(dmb),
                 "--port", str(port), "--build", build, "--max-sec", "180", "--wait-sec", "30"], check=True)
    relay = winproc.popen([sys.executable, "-I", str(RELAY), str(relay_port), str(port), str(cap)],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        time.sleep(0.5)
        seeker("start", "-Port", str(relay_port), "-WaitSec", "30")
        wait_log(port, "VISION: login")
        shots = []

        def shot(name):
            time.sleep(1.2)
            path = out_dir / f"vision-{engine}-{name}.png"
            seeker("shot", "-Out", str(path))
            shots.append(path)

        shot("0-login")
        seeker("text", "-Text", "Join")
        wait_log(port, "VISION: join")
        shot("1-join")
        moved = 0
        for _ in range(12):
            seeker("keys", "-Keys", "right")
            moved = wait_log(port, "VISION: moved", moved)
            time.sleep(0.15)
        shot("2-walked")
        seeker("text", "-Text", "Wide")
        wait_log(port, "VISION: wide")
        shot("3-wide")
        return cap, shots
    finally:
        try:
            seeker("cleanup")
        finally:
            winproc.kill(relay.pid)
            winproc.run([sys.executable, "-I", str(SERVE), "stop", "--port", str(port)])


def s2c_frames(cap, *, strict=False):
    base = key = None
    with open(cap, encoding="utf-8") as fh:
        for line in fh:
            m = LINE.match(line.strip())
            if not m:
                continue
            direction, _seq, typ_s, _len, hex_s = m.groups()
            typ, payload = int(typ_s, 16), bytes.fromhex(hex_s.replace(" ", ""))
            if direction == "c2s" and typ == 1 and base is None:
                proto, f2, f3 = struct.unpack_from("<III", payload, 0)
                base = (f3 + (f2 << 16) + proto) & 0xFFFFFFFF
            elif direction == "s2c" and typ == 1 and key is None and base is not None:
                plain = decrypt_body(payload, base)
                key = login_key(base, plain[11:])
            elif direction == "s2c" and key is not None:
                body = decrypt_body(payload, key)
                if body is not None:
                    yield typ, body
                elif strict:
                    raise ValueError(f"{cap.name}: invalid checksum for 0x{typ:04x}")


def vision_fields(body):
    """The 0x0007 prologue's vision part (Fugue dec_s2c_0007_worldstate)."""
    r = 0
    flags = body[r]; r += 1
    out = {"flags": f"0x{flags:02x}"}
    if flags & 0x02:
        out["x"] = struct.unpack_from("<HH", body, r); r += 4
    if flags & 0x04:
        out["y"] = struct.unpack_from("<HH", body, r); r += 4
    if flags & 0x06:
        kind = body[r]; r += 1
        if kind == 0:
            r += 5
        r += 1 + 8 + 8 + 4
    if flags & 0x08:
        out["view_ox"] = struct.unpack_from("<H", body, r)[0]; r += 2
    if flags & 0x10:
        out["view_oy"] = struct.unpack_from("<H", body, r)[0]; r += 2
    if flags & 0x20:
        out["sight"] = body[r]; r += 1
    if flags & 0x40:
        if body[r] != 4:
            out["dm_value"] = "unparsed"
            return out
        r += 9
    if flags & 0x80:
        sub = body[r]; r += 1
        out["sub"] = f"0x{sub:02x}"
        if sub & 1:
            out["see_in_dark"] = body[r]; r += 1
        if sub & 2:
            out["see_invisible"] = body[r]; r += 1
        if sub & 4:
            out["sight_wide"] = struct.unpack_from("<I", body, r)[0]; r += 4
        for bit, n, name in ((8, 4, "rect"), (0x10, 2, "origin"), (0x20, 4, "screen"), (0x40, 4, "bounds")):
            if sub & bit:
                out[name] = struct.unpack_from(f"<{n}H", body, r); r += 2 * n
    return out


def summarize(cap):
    lines = []
    for typ, body in s2c_frames(cap):
        if typ == 0x0007 and body and body[0] != 0x01:
            lines.append(f"0x0007 {vision_fields(body)}")
        elif typ in (0x0061, 0x0012, 0x0014):
            ox, oy, z = struct.unpack_from("<HHH", body, 0)
            tail = f" {body.hex(' ')}" if typ == 0x0014 else ""
            lines.append(f"0x{typ:04x} origin=({ox},{oy},{z}) len={len(body)}{tail}")
        elif typ == 0x0020:
            lines.append(f"0x0020 {body.hex(' ')}")
        elif typ == 0x0008 and len(body) <= 20:
            lines.append(f"0x0008 {body.hex(' ')}")
        elif typ == 0x003e:
            lines.append(f"0x003e {body.hex(' ')}")
    return lines


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--build", default="fast")
    ap.add_argument("--engines", default="dd,ours")
    ap.add_argument("--summarize", nargs="*", help="only summarize these existing captures")
    args = ap.parse_args()
    if args.summarize:
        for cap in args.summarize:
            print(f"== {cap}")
            print("\n".join(summarize(cap)))
        return
    out_dir = REPO / "logs"
    out_dir.mkdir(exist_ok=True)
    dmb = compile_fixture()
    for engine in args.engines.split(","):
        cap, shots = run_engine(engine, dmb, args.build, out_dir)
        print(f"== {engine}: {cap}")
        print("\n".join(summarize(cap)))
        print("screenshots: " + ", ".join(str(s) for s in shots))
    compare_shots(out_dir)


def compare_shots(out_dir):
    """Compare each step's map area between the dd and ours screenshots."""
    try:
        from PIL import Image, ImageChops
    except ImportError:
        print("(Pillow missing: screenshots not compared)")
        return
    box = (10, 50, 328, 452)  # the map pane, without window chrome
    for step in ("0-login", "1-join", "2-walked", "3-wide"):
        a, b = (out_dir / f"vision-{e}-{step}.png" for e in ("dd", "ours"))
        if not (a.exists() and b.exists()):
            continue
        diff = ImageChops.difference(Image.open(a).convert("RGB").crop(box),
                                     Image.open(b).convert("RGB").crop(box)).getbbox()
        print(f"{step}: " + ("map identical" if diff is None else f"map differs in {diff}"))


if __name__ == "__main__":
    main()
