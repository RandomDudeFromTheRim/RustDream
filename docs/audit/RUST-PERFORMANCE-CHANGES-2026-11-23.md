# First measured Rust implementation optimizations

Baseline: 03d14d3, with the release executable built from its unchanged runtime
sources at a42b9d5. Both new fixtures were first compiled/run against live DD
and the baseline. Generated oracle output remains ignored.

## Allocation-free field traversal

`Fields::entries` previously returned a boxed trait-object iterator. It now
returns a concrete borrowed iterator over the same inline or dense fields.
It preserves sorted field order, empty/spilled representation behavior and
values. No refcount ownership rules, collection timing, snapshot age or GC
reachability rules changed. A unit test exercises sizes 0 through 9, sorted
iteration, exact remaining length, repeated exhaustion and clear/reuse.

The fieldwalk DM fixture constructs 12,000 datums with mixed small/dense
field sets and performs 60 refcount queries below the large-heap snapshot
threshold. Its oracle check also covers references between two field layouts.
Commit c75be39 contains this change and fixture.

## Pre-indexed named method resolution

The proc table is built once in main and then borrowed immutably by each VM.
A per-VM OnceCell now indexes method names by owner path, borrowing strings
from that table. Repeated class_method calls no longer construct three full
paths per inheritance level. The index is bounded by the proc table rather
than arbitrary requested names; a miss does not add an entry.

Nearest-class-first traversal remains unchanged. At each class, the old lookup
took the maximum proc ID across its direct, /proc and /verb paths. Index
construction preserves that choice, including the case where a /proc owner
path itself can be queried as a direct owner. An exact-path equivalence unit
test includes these overlapping namespaces and misses. Four new DD checks
cover inheritance, parent calls, verbs, hascall, misses and unrelated classes.
Dynamic object verb lists are not replaced by this index.

The borrowed index makes the VM lifetime invariant. The refcount walk's return
type now names that existing lifetime explicitly; this is a type correction,
not a change to walking or caching behavior.

## Release measurements

Three alternating baseline/candidate runs per fixture, after the release build
completed and before starting the regression jobs. No per-call profiler or
active playtest server. Times include process startup and fixture setup.

| Workload | Baseline runs (s) | Candidate runs (s) | Baseline median | Candidate median |
|---|---|---|---:|---:|
| 250,000 inherited named calls | .977338, .986845, .982553 | .434181, .429012, .429364 | .982553 s | .429364 s |
| Mixed-field heap walk | .158983, .167584, .167763 | .115207, .115405, .119143 | .167584 s | .115405 s |

Named calls are 2.29x faster in this fixture (56.3% less elapsed time). The
heap-walk fixture takes 31.1% less time. The final candidate contains both
changes. The iterator-only intermediate benchmark was .160899 to .115141 s,
confirming a gain before introducing the method index too.

These fixtures establish implementation gains, not a whole-station or FNF
speedup. The saved round samples do not isolate how much time is spent inside
class_method or Fields::entries. The remaining major candidates are lighting
list membership, repeated view computation and continuation copies. No
scheduling changes, skipped subsystem work, longer refcount cache staleness,
or game-specific fast paths were introduced.

Reproduce with saved release binaries and freshly compiled fixtures:

```
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests/probes_diff/run_diff.ps1 -Build release -Probe fieldwalk,methodlookup -Quiet
python tools/scripts/bench_tagscan.py BEFORE.exe AFTER.exe --dmb tests/probes_diff/fieldwalk/fieldwalk.dmb
python tools/scripts/bench_tagscan.py BEFORE.exe AFTER.exe --dmb tests/probes_diff/methodlookup/methodlookup.dmb
```

Do not run builds or other test jobs concurrently with the timing comparisons.

## Final regression checks

- cargo build --release: pass.
- cargo test --release -- --test-threads=1: 237 passed, zero failures.
- Full run_diff.ps1 -Build release -ReuseOracle -Quiet -Jobs 6: 2306 checks,
  2255 PASS, zero FAIL, 51 N/A. Five new live-DD checks are included.
- Full G:/Voidcrew-mothgen/tgstation.dmb watched release boot: MC initialized
  at tick 4809, wall_seconds=69.798, with two runtime-error lines.
  Command: watch_boot.py --build release --max-sec 240 --every 15
  --logs logs/optimization-boot -- --until-mc 10000 (with --dmb pointing at
  that production DMB). The process was stopped by the watcher at MC init.

The single full-station boot is a regression check, not a three-run median
comparison or evidence that client input latency improved by a given amount.
The separate method-index commit is 3252f0f. Both code commits and their DD
fixtures are retained; the user server remains stopped.
