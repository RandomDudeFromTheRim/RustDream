"""Compare animation sequences and endpoint appearances against DD with a hidden client."""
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


def appearance_info(body):
    """(word, pixel_x/y/w/z, screen_loc) from a 0x0026 record.

    Pixel is None when the record carries no pixel tail.
    """
    try:
        at = 4  # appearance id
        at = cstr_end(body, at)  # name
        at = cstr_end(body, at)  # suffix
        at += 4  # icon
        at = cstr_end(body, at)  # icon_state
        at = cstr_end(body, at)  # text
        at = cstr_end(body, at)  # maptext
        at += 4 * 2 + 1  # maptext sizes and offsets, dir
        word = struct.unpack_from('<I', body, at)[0]
        at += 4
        for _ in range(3):  # mouse pointers
            at += 5 if body[at] == 2 else 1
        at += 4  # icon_ref
        at += 2 + 2 * struct.unpack_from('<H', body, at)[0]  # verbs (small ids)
        for _ in range(2):  # overlays, underlays
            at += 2 + 4 * struct.unpack_from('<H', body, at)[0]
        at += 4  # layer
        end = body.index(0, at)
        screen = body[at:end].decode('utf-8', 'replace')
        at = end + 1
        first = body[at]
        if first & 0x80:
            mask = struct.unpack_from('<I', body, at)[0] & ~0x80
            at += 4
        else:
            mask, at = first, at + 1
        pixel = None
        if mask & 0x8:
            if mask & 0x1:
                at += 1
            if mask & 0x2:
                at += 1
            if mask & 0x4:
                at += 1
            pixel = struct.unpack_from('<4h', body, at)
        return word, pixel, screen
    except (IndexError, ValueError, struct.error):
        return 0, None, ''


def checks(path):
    """Return continuation, parallel, three endpoint checks and main-tick clock."""
    interleaved = parallel = pixel = hud_pixel = pixel_zero = False
    clock, seen, outside_clock = True, False, False
    if not path.exists():
        return (False,) * 7
    appearances = {}
    for kind, body in s2c_frames(path):
        if kind == 0x26:
            appearances[struct.unpack_from('<I', body)[0]] = appearance_info(body)
    # Native assigns sequence IDs only to heads; chained IDs are uninitialized.
    for kind, body in s2c_frames(path):
        if kind != 0xf0:
            continue
        steps = sequences(body)
        times = [step[0] for step in steps]
        delay = struct.unpack_from('<f', body, 7)[0]
        if times == [83.0]:
            outside_clock |= delay == 10.0
            continue
        clock &= delay == 0.0
        seen = True
        if times == [100.0, 100.0]:
            interleaved |= not steps[1][1] & (0x40000000 | 4)
        if times == [100.0, 1.0, 0.0]:
            parallel |= (steps[0][2] != steps[1][2]
                         and bool(steps[1][1] & 4) and not steps[2][1] & (0x40000000 | 4))
        for duration, _, _, frm, to in steps:
            frm_word, frm_pixel, frm_screen = appearances.get(frm, (0, None, ''))
            to_word, to_pixel, to_screen = appearances.get(to, (0, None, ''))
            if duration == 37.0:
                pixel |= (frm != to and frm_pixel is not None
                          and to_pixel is not None and frm_pixel != to_pixel)
            if duration == 53.0:
                # DD's screen endpoint bodies carry the screen-list 0x200 bit
                # and screen_loc along with the interpolated pixel offsets.
                hud_pixel |= (frm != to and frm_pixel is not None and to_pixel is not None
                              and frm_pixel != to_pixel and frm_screen and to_screen
                              and bool(frm_word & 0x200) and bool(to_word & 0x200))
            if duration == 67.0:
                # A zero pixel tail is omitted from the 0x0026 entirely.
                pixel_zero |= (frm != to and frm_pixel is not None and frm_pixel[3] == 40
                               and (to_pixel is None or to_pixel == (0, 0, 0, 0)))
    return (bool(interleaved), bool(parallel), bool(pixel),
            bool(hud_pixel), bool(pixel_zero), bool(clock and seen), bool(outside_clock))


def command(argv):
    result = run(argv, cwd=ROOT, capture_output=True, text=True, timeout=90)
    if result.returncode:
        raise RuntimeError(result.stdout[-2000:] + result.stderr[-2000:])
    return result.stdout


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', default='release')
    parser.add_argument('--exe', type=Path, help='alternate rustyond executable for baseline comparisons')
    parser.add_argument('--pixel-only', action='store_true',
                        help='check only map/HUD pixel endpoints and an explicit pixel-zero endpoint')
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
            start = serve + ['start', '--engine', engine, '--build', args.build,
                             '--dmb', str(live / 'animation_sequences.dmb'), '--port', str(port), '--max-sec', '90']
            if engine == 'ours' and args.exe:
                start += ['--exe', str(args.exe.resolve())]
            command(start)
            started = True
            relay = popen([sys.executable, '-I', str(ROOT / 'tools/proxy/wire_relay.py'),
                           str(port + 10), str(port), str(cap)], cwd=ROOT)
            command(seeker + ['-Action', 'start', '-Port', str(port + 10), '-Title',
                              'Animation Sequence Test', '-Desktop', desktop, '-WaitSec', '25'])
            stream = 'err' if engine == 'dd' else 'out'
            command(seeker + ['-Action', 'waitlog', '-Log', str(Path(tempfile.gettempdir()) / f'rustyond-serve/{port}.{stream}'),
                              '-Pattern', 'ANIMATION_SEQUENCES: ready', '-Desktop', desktop, '-WaitSec', '15'])
            # Instant commands arriving between main ticks use the accumulated
            # native clock. Several pulses avoid depending on a single arrival phase.
            for _ in range(3):
                command(seeker + ['-Action', 'text', '-Title', 'Animation Sequence Test',
                                  '-Text', 'Pulse', '-Desktop', desktop])
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                got = checks(cap)
                pixel_ok = got[2] and got[3] and got[4]
                if pixel_ok if args.pixel_only else got == (True,) * 7:
                    break
                time.sleep(.05)
            else:
                raise AssertionError(f'{engine}: interleaved/parallel/pixel checks={got}')
            print(f'{engine}: '
                  + ('map, HUD and pixel-zero step checks PASS' if args.pixel_only
                     else 'explicit continuation, parallel+continue, pixel-step and both tick-clock checks PASS'), flush=True)
        finally:
            command(seeker + ['-Action', 'cleanup', '-Desktop', desktop])
            if relay:
                relay.terminate()
                relay.wait(timeout=10)
            if started:
                command(serve + ['stop', '--port', str(port)])


if __name__ == '__main__':
    main()
