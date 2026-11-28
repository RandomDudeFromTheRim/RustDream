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
    parser.add_argument('--ticks', help='comma-separated ticks whose hitch events to print (+/- one tick)')
    parser.add_argument('--match', help='show hottest stacks containing this case-insensitive substring')
    args = parser.parse_args()
    match = re.search(r'<script type="application/json" id="capture">(.*?)</script>',
                      args.capture.read_text(encoding='utf-8'), re.S)
    if not match:
        parser.error('No embedded capture JSON')
    data = json.loads(match[1])
    print(f"elapsed_s={data['elapsed_us'] / 1e6:.3f}")
    print('sampling:', {key: data.get(key) for key in
                       ('missed', 'dropped', 'truncated', 'frame_errors', 'dropped_commands', 'evicted_events')})
    for timing in data['timings']:
        print(f"{timing['stage']}: count={timing['count']} total_s={timing['total_us']/1e6:.3f} max_ms={timing['max_us']/1000:.3f}")
    leaves = collections.Counter()
    inclusive = collections.Counter()
    for stack, count in data['stacks']:
        if stack:
            leaves[stack[-1]] += count
        inclusive.update({proc: count for proc in set(stack)})
    print('Leaf samples (cooperative samples, not exact CPU percentages):')
    for proc, count in leaves.most_common(args.top):
        print(f'{count:8} {proc}')
    print('Inclusive samples (overlap; do not add these percentages):')
    for proc, count in inclusive.most_common(args.top):
        print(f'{count:8} {proc}')
    if args.match:
        print('Matching sampled stacks:')
        matching = [(stack, count) for stack, count in data['stacks']
                    if any(args.match.lower() in proc.lower() for proc in stack)]
        for stack, count in sorted(matching, key=lambda pair: pair[1], reverse=True)[:args.top]:
            print(f'{count:8} ' + ' > '.join(stack))
    if args.ticks:
        wanted = [int(tick) for tick in args.ticks.split(',')]
        print('Retained hitch events near requested ticks (the event ring may have evicted earlier ones):')
        for event in data['events']:
            if any(abs(event.get('tick', -100) - tick) <= 1 for tick in wanted):
                print(json.dumps(event))


if __name__ == '__main__':
    main()
