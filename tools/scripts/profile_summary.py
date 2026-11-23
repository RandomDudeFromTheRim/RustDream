"""Summarize a saved live-profiler HTML capture without opening a browser."""
import argparse
import collections
import json
import re
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('capture', type=Path)
    parser.add_argument('--top', type=int, default=12)
    args = parser.parse_args()
    match = re.search(r'<script type="application/json" id="capture">(.*?)</script>',
                      args.capture.read_text(encoding='utf-8'), re.S)
    if not match:
        parser.error('No embedded capture JSON')
    data = json.loads(match[1])
    print(f"elapsed_s={data['elapsed_us'] / 1e6:.3f}")
    for timing in data['timings']:
        print(f"{timing['stage']}: count={timing['count']} total_s={timing['total_us']/1e6:.3f} max_ms={timing['max_us']/1000:.3f}")
    leaves = collections.Counter()
    for stack, count in data['stacks']:
        if stack:
            leaves[stack[-1]] += count
    print('Leaf samples (cooperative samples, not exact CPU percentages):')
    for proc, count in leaves.most_common(args.top):
        print(f'{count:8} {proc}')


if __name__ == '__main__':
    main()
