"""Compare animation sequence boundaries against DD using an automated hidden client."""
import argparse
from pathlib import Path
import os
import struct
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tools/scripts'))
# `python -I` does not put the script's own directory on sys.path.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from winproc import run, popen
from check_vision import s2c_frames


def sequences(body):
    """Decode a 0x00f0 into (duration, flags, seq, from_appid, to_appid) steps."""
    _, _, _, _, fresh, count = struct.unpack_from('<BIHfBH', body)
    at, want_tag, after_slice = 14, bool(fresh), False
    result = []
    for _ in range(count):
        frm, to, duration, _, _ = struct.unpack_from('<IIfiB', body, at)
        at += 17
        flags = body[at]
        at += 1
        if flags & 0x80:
            flags = (flags & ~0x80) | (struct.unpack_from('<H', body, at)[0] << 16)
            at += 2
        head = bool(flags & (0x40000000 | 4))
        if head or after_slice:
            at += 4
        seq = struct.unpack_from('<H', body, at)[0]
        at += 2
        if head:
            want_tag = True
        if want_tag:
            at += 4
            want_tag = False
        if flags & 0x10000000:
            at = body.index(0, at) + 1
        after_slice = bool(flags & 8)
        if after_slice:
            at += 4
        result.append((duration, flags, seq, frm, to))
    if at != len(body):
        raise AssertionError(f'animation decode used {at}/{len(body)} bytes')
    return result


def cstr_end(body, at):
    return body.index(0, at) + 1


def appearance_pixel(body):
    """The pixel_x/y/w/z tail of a 0x0026 record, or None when it carries none."""
    try:
        at = 4  # appearance id
        at = cstr_end(body, at)  # name
        at = cstr_end(body, at)  # suffix
        at += 4  # icon
        at = cstr_end(body, at)  # icon_state
        at = cstr_end(body, at)  # text
        at = cstr_end(body, at)  # maptext
        at += 4 * 2 + 1 + 4  # maptext sizes and offsets, dir, word
        for _ in range(3):  # mouse pointers
            at += 5 if body[at] == 2 else 1
        at += 4  # icon_ref
        at += 2 + 2 * struct.unpack_from('<H', body, at)[0]  # verbs (small ids)
        for _ in range(2):  # overlays, underlays
            at += 2 + 4 * struct.unpack_from('<H', body, at)[0]
        at += 4  # layer
        at = cstr_end(body, at)  # screen_loc
        first = body[at]
        if first & 0x80:
            mask = struct.unpack_from('<I', body, at)[0] & ~0x80
            at += 4
        else:
            mask, at = first, at + 1
        if not mask & 0x8:
            return None
        if mask & 0x1:
            at += 1
        if mask & 0x2:
            at += 1
        if mask & 0x4:
            at += 1
        return struct.unpack_from('<4h', body, at)
    except (IndexError, ValueError, struct.error):
        return None


def checks(path):
    """Return (interleaved, parallel, pixel endpoints distinct)."""
    interleaved = parallel = pixel = False
    if not path.exists():
        return False, False, False
    pixels = {}
    for kind, body in s2c_frames(path):
        if kind == 0x26:
            pixels[struct.unpack_from('<I', body)[0]] = appearance_pixel(body)
    # Native assigns sequence IDs only to heads; chained IDs are uninitialized.
    for kind, body in s2c_frames(path):
        if kind != 0xf0:
            continue
        steps = sequences(body)
        times = [step[0] for step in steps]
        if times == [100.0, 100.0]:
            interleaved |= not steps[1][1] & (0x40000000 | 4)
        if times == [100.0, 1.0, 0.0]:
            parallel |= (steps[0][2] != steps[1][2]
                         and bool(steps[1][1] & 4) and not steps[2][1] & (0x40000000 | 4))
        for duration, _, _, frm, to in steps:
            if duration == 37.0:
                pixel |= (frm != to and pixels.get(frm) is not None
                          and pixels.get(to) is not None and pixels[frm] != pixels[to])
    return bool(interleaved), bool(parallel), bool(pixel)


def command(argv):
    result = run(argv, cwd=ROOT, capture_output=True, text=True, timeout=90)
    if result.returncode:
        raise RuntimeError(result.stdout[-2000:] + result.stderr[-2000:])
    return result.stdout


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', default='release')
    parser.add_argument('--pixel-only', action='store_true',
                        help='check only that a pixel-only step carries distinct endpoints')
    args = parser.parse_args()
    live = ROOT / 'tests/live'
    compiler = Path(os.environ.get('BYOND_BIN', 'C:/Program Files (x86)/BYOND/bin')) / 'dm.exe'
    if not (live / 'live.dmi').exists():
        command([sys.executable, str(live / 'make_dmi.py'), str(live / 'live.dmi')])
    command([str(compiler), str(live / 'animation_sequences.dme')])
    seeker = ['powershell.exe', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', str(live / 'seeker.ps1')]
    serve = [sys.executable, '-I', str(ROOT / 'tools/scripts/serve.py')]
    desktop = 'rustyond-animation-sequences'
    for engine, port in [('dd', 26211), ('ours', 26212)]:
        relay = None
        started = False
        cap = ROOT / f'logs/animation-sequences-{engine}.wire'
        try:
            command(serve + ['start', '--engine', engine, '--build', args.build,
                            '--dmb', str(live / 'animation_sequences.dmb'), '--port', str(port), '--max-sec', '90'])
            started = True
            relay = popen([sys.executable, '-I', str(ROOT / 'tools/proxy/wire_relay.py'),
                           str(port + 10), str(port), str(cap)], cwd=ROOT)
            command(seeker + ['-Action', 'start', '-Port', str(port + 10), '-Title',
                              'Animation Sequence Test', '-Desktop', desktop, '-WaitSec', '25'])
            stream = 'err' if engine == 'dd' else 'out'
            command(seeker + ['-Action', 'waitlog', '-Log', str(Path(tempfile.gettempdir()) / f'rustyond-serve/{port}.{stream}'),
                              '-Pattern', 'ANIMATION_SEQUENCES: ready', '-Desktop', desktop, '-WaitSec', '15'])
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                got = checks(cap)
                if got[2] if args.pixel_only else got == (True, True, True):
                    break
                time.sleep(.05)
            else:
                raise AssertionError(f'{engine}: interleaved/parallel/pixel checks={got}')
            print(f'{engine}: '
                  + ('pixel-step check PASS' if args.pixel_only
                     else 'explicit continuation, parallel+continue and pixel-step checks PASS'), flush=True)
        finally:
            command(seeker + ['-Action', 'cleanup', '-Desktop', desktop])
            if relay:
                relay.terminate()
                relay.wait(timeout=10)
            if started:
                command(serve + ['stop', '--port', str(port)])


if __name__ == '__main__':
    main()
