"""Compare fixed local workloads as the default map grows (release binaries)."""
import argparse
import json
import os
import re
import statistics
import time
from pathlib import Path

from winproc import run


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('baseline', type=Path)
    parser.add_argument('candidate', type=Path)
    parser.add_argument('--sizes', default='16,64,128')
    parser.add_argument('--operations', default='setup,heap,tag,view')
    parser.add_argument('--runs', type=int, default=3)
    parser.add_argument('--out', type=Path, default=Path('logs/mapscale'))
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    source = root / 'tests/perf/mapscale/workload.dm'
    compiler = Path(os.environ.get('BYOND_BIN', 'C:/Program Files (x86)/BYOND/bin')) / 'dm.exe'
    executables = [('before', args.baseline.resolve()), ('after', args.candidate.resolve())]
    folder = args.out.resolve()
    folder.mkdir(parents=True, exist_ok=True)
    rows = []
    for side in map(int, args.sizes.split(',')):
        if not 16 <= side <= 255:
            parser.error('map sizes must be 16..255')
        dme = folder / f'map_{side}.dme'
        dmm = dme.with_suffix('.dmm')
        dmm.write_text('"a" = (/turf/ground{a=1;b=2;c=3;d=4;e=5;f=6;g=7;h=8},/area)\n(1,1,1) = {"\n'
                       + ('a' * side + '\n') * side + '"}\n', encoding='utf-8')
        dme.write_text(f'#define MAP_SIDE {side}\n#include "{source.as_posix()}"\n#include "{dmm.name}"\n', encoding='utf-8')
        compiled = run([str(compiler), str(dme)], capture_output=True, text=True, timeout=60)
        if compiled.returncode:
            raise RuntimeError(compiled.stdout + compiled.stderr)
        dmb = dme.with_suffix('.dmb')
        listing = run([str(executables[1][1]), str(dmb), '--auto'], capture_output=True, text=True, timeout=60)
        listing.check_returncode()
        for operation in args.operations.split(','):
            found = re.search(r'proc\[(\d+)\] path=/proc/' + re.escape(operation) + r'_bench ', listing.stdout)
            if not found:
                raise RuntimeError(f'No proc for {operation}')
            times = {'before': [], 'after': []}
            for iteration in range(args.runs):
                order = executables if iteration % 2 == 0 else list(reversed(executables))
                for label, executable in order:
                    started = time.perf_counter()
                    result = run([str(executable), str(dmb), '--auto', '--quiet', '--exec', found[1]],
                                 capture_output=True, text=True, timeout=120)
                    elapsed = time.perf_counter() - started
                    result.check_returncode()
                    if 'EXEC ok result=100 (tag 0x2a)' not in result.stdout:
                        raise RuntimeError(result.stdout[-1200:] + result.stderr[-1200:])
                    times[label].append(elapsed)
                    print(f'side={side} cells={side*side} op={operation} {label} run={iteration+1} s={elapsed:.6f}', flush=True)
            row = dict(side=side, cells=side*side, operation=operation, seconds=times,
                       medians={label: statistics.median(values) for label, values in times.items()})
            rows.append(row)
            (folder / 'results.json').write_text(json.dumps(rows, indent=2), encoding='utf-8')
    for row in rows:
        print(f"MEDIAN side={row['side']} op={row['operation']} before={row['medians']['before']:.6f} after={row['medians']['after']:.6f}")


if __name__ == '__main__':
    main()
