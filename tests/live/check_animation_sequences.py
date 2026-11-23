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
from winproc import run, popen
from check_vision import s2c_frames


def sequences(body):
    _, _, _, _, fresh, count = struct.unpack_from('<BIHfBH', body)
    at, want_tag, after_slice = 14, bool(fresh), False
    result = []
    for _ in range(count):
        _, _, duration, _, _ = struct.unpack_from('<IIfiB', body, at)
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
        result.append((duration, flags, seq))
    if at != len(body):
        raise AssertionError(f'animation decode used {at}/{len(body)} bytes')
    return result


def checks(path):
    interleaved = parallel = False
    if not path.exists():
        return False, False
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
    return bool(interleaved), bool(parallel)


def command(argv):
    result = run(argv, cwd=ROOT, capture_output=True, text=True, timeout=90)
    if result.returncode:
        raise RuntimeError(result.stdout[-2000:] + result.stderr[-2000:])
    return result.stdout


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', default='release')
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
                if checks(cap) == (True, True):
                    break
                time.sleep(.05)
            else:
                raise AssertionError(f'{engine}: interleaved/parallel checks={checks(cap)}')
            print(f'{engine}: explicit continuation and parallel+continue sequence checks PASS', flush=True)
        finally:
            command(seeker + ['-Action', 'cleanup', '-Desktop', desktop])
            if relay:
                relay.terminate()
                relay.wait(timeout=10)
            if started:
                command(serve + ['stop', '--port', str(port)])


if __name__ == '__main__':
    main()
