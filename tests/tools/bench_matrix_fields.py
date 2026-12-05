"""Compare release runtimes on two synthetic DM matrix workloads (Windows)."""

import argparse
from pathlib import Path
import re
from statistics import median
import sys
import tempfile
from time import perf_counter

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools" / "scripts"))
from winproc import run


SOURCE = """
/proc/matrix_mutate()
	var/matrix/m = matrix()
	for(var/i in 1 to 200000)
		m.Translate(1, -1)
	return "mutate:[m.c]:[m.f]"

/proc/matrix_copy()
	var/matrix/m = matrix(1, 2, 3, 4, 5, 6)
	var/total = 0
	for(var/i in 1 to 50000)
		var/matrix/n = matrix(m)
		total += n.c
	return "copy:[total]"
"""

EXPECTED = {"matrix_mutate": "mutate:200000:-200000", "matrix_copy": "copy:150000"}


def invoke(binary, args, folder):
    result = run([str(binary), *args], cwd=folder, capture_output=True,
                 text=True, errors="replace", timeout=60, check=False)
    if result.returncode:
        raise RuntimeError(f"{binary} exited {result.returncode}: {result.stderr[-3000:]}")
    return result.stdout


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--samples", type=int, default=9)
    parser.add_argument("--dm", type=Path,
                        default=Path(r"C:\Program Files (x86)\BYOND\bin\dm.exe"))
    args = parser.parse_args()
    binaries = [args.baseline.resolve(), args.candidate.resolve()]
    with tempfile.TemporaryDirectory(prefix="rustdream-matrix-") as folder:
        source = Path(folder) / "matrix_workload.dme"
        source.write_text(SOURCE, encoding="utf-8")
        invoke(args.dm.resolve(), [source.name], folder)
        dmb = source.with_suffix(".dmb").name
        procs = dict((name, pid) for pid, name in re.findall(
            r"(?m)^proc\[(\d+)\] path=/proc/(\w+)\b",
            invoke(binaries[0], [dmb, "--auto"], folder),
        ))
        for proc, checksum in EXPECTED.items():
            command = [dmb, "--auto", "--quiet", "--exec", procs[proc]]
            samples = [[], []]
            for i in range(-1, args.samples):
                for variant in ([0, 1] if i % 2 == 0 else [1, 0]):
                    start = perf_counter()
                    output = invoke(binaries[variant], command, folder)
                    elapsed = (perf_counter() - start) * 1000
                    if f'EXEC ok result="{checksum}" (string)' not in output:
                        raise RuntimeError(f"{proc} checksum mismatch:\n{output[-3000:]}")
                    if i >= 0:
                        samples[variant].append(elapsed)
            for name, row in zip(("baseline", "candidate"), samples):
                print(f"{proc} {name}: median {median(row):.1f} ms; "
                      f"samples {[round(x, 1) for x in row]}")
            ratios = [100 * (1 - new / old) for old, new in zip(*samples)]
            print(f"{proc} median paired reduction: {median(ratios):.2f}%")


if __name__ == "__main__":
    main()
