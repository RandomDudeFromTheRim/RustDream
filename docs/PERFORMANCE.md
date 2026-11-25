# Performance: measured work and faithful optimization routes

Status: 2026-11-25. The allocator/profiler changes here were first measured in
the separate `RustDream-playground` copy (same source at the time) against real
Voidcrew and the existing perf fixtures. The real tree was not used as a lab.

## Measured results

Workload: `G:/Voidcrew-mothgen/tgstation.dmb`, `--until-mc 300 --serve 26 --quiet`,
release builds, no profiler/capture flags. Same tick count and the same three
pre-existing runtime errors in every run.

| Build | Wall | Peak private |
|---|---:|---:|
| stock release | 26.3 s | 1,324 MiB |
| + mimalloc | 23.6 s | 1,361 MiB |
| + mimalloc + PGO | 21.7 s | 1,364 MiB |

Microbenchmarks (median ms; stock release -> mimalloc -> PGO): mapscale
128x128 heap 1310 -> 1070 -> 946, view 122 -> 84.7 -> 80.7; methodlookup
428 -> 319 -> 216; fieldwalk 117 -> 95.2 -> 81.6; listcorners
549 -> 544 -> 265; listsubtract 56.0 -> 55.2 -> 46.9.

## Implemented in the real tree (2026-11-25)

Four of the faithful routes below are now implemented and validated:

1. **Decoded-icon cache.** `/icon/New` from an immutable resource id reuses one
   decoded base `Rc<Icon>`; every mutating icon proc still copies on write, and
   file/text paths are not cached. `/icon/New` self time fell from 4.88 s to
   ~0.56 s on the 300-tick run; the first step took the run from 23.6 s to
   15.8 s. Memory rose by about 200 MiB (1.36 GiB -> 1.57 GiB private).
2. **`refcount()` / `HandleQueue`.** Snapshot counts are now an id-indexed
   `Vec<u32>` instead of a hashed map, the heap walk counts and queues
   references in one pass without a per-node `held` vector, and `Cut` has a
   no-associations fast path. The exact-count/reuse policy is unchanged.
   `HandleQueue` self time fell from 2.76 s to ~1.9 s.
3. **Type-descendant index.** `typesof()` caches the class ids under a queried
   root in `type_order`; each call still builds a fresh DM list. Combined with
   the assoc-only insert path, `typecacheof` self time fell from ~0.53 s to
   ~0.26 s.
4. **Assoc-only `/list` insert.** Lists whose vector is exactly their assoc keys
   skip the linear membership scan for a new key. Every direct `dmlists`
   mutator marks the list dirty, and the fast path also checks vector and assoc
   lengths. All list/alist/typecache probes pass.

Final 300-tick Voidcrew run: **15.4 s wall, 1,567 MiB private, 300 ticks and
the same three pre-existing runtime errors**. Differential suite: **2475
checks, 2418 PASS, 0 FAIL, 57 N/A**. `cargo test --release`: 257 passed. The
parallel suite occasionally flakes in `byondapi` (a threaded probe); isolated
runs are 45/45.

Remaining work: `master/Initialize` and `early_assets/Initialize` still account
for most measured action time, and `refcount()` remains ~1.8 s of the 300-tick
run. The next faithful gains need generic call/field/list work, not game-specific
shortcuts. The icon cache is currently unbounded; if long-round RSS grows,
add an LRU by decoded bytes (eviction is unobservable; it only re-decodes).

Decisions:

- **mimalloc: adopted.** Small, allocation-only change; no DM semantics.
- **PGO: optional release pipeline.** Workload/machine-specific; train with a
  standard boot/serve plus fixtures, regenerate after large changes, never commit
  the profile data. It is codegen-only.
- **Fat LTO + codegen-units=1: not adopted.** It was neutral or slower on these
  workloads (mapscale heap 1.17 -> 1.43 s in one run).
- **Thin LTO: not adopted.** Within noise.
- **`target-cpu=native`: local experiments only.** Neutral except ~5% on
  methodlookup; not portable.
- **Allocation/hot-path redesign: in progress.** Four routes above are
  implemented; the remaining candidates are below.

## Profiler

`RUSTYOND_PROFILE` (per-proc inclusive/self and per-opcode timer) now:

- dumps at the end of headless runs, including MC-timeout runs;
- prints totals and percentages instead of only raw microseconds;
- has `[proaction]`, the root scheduler action each nested proc rolls up into;
- has `RUSTYOND_PROFILE_PROCS` (proc/action only, lower overhead) and
  `RUSTYOND_PROFILE_OPS` (opt into the per-opcode timer).

The sampled capture profiler (`RUSTYOND_CAPTURE_FLAG`, live serve) remains the
lower-overhead view; use the per-call timer for rankings, not literal CPU shares.

Representative 300-tick profile (proc-only mode; wall 21.7 s, self total 17.0 s):

| Proc | self | share |
|---|---:|---:|
| `/icon/New` | 4.88 s | 28.6% |
| `garbage/HandleQueue` | 2.76 s | 16.2% |
| `master/Initialize` | 2.33 s | 13.7% |
| `greyscale/GetColoredIconByType` | 0.53 s | 3.1% |
| `typecacheof` | 0.53 s | 3.1% |

Top actions: `early_assets/Initialize` 6.65 s (39%), `master/Initialize` 3.88 s
(22.7%), `master/Loop` 2.76 s (16.2%), `greyscale/Initialize` 1.92 s (11.3%).

## Faithful optimization routes

These are checkable against the engine in `../byond-re`; none relies on skipping
game work, changing scheduling, or game-specific fast paths.

### 1. `/icon/New` decoded-icon cache

Engine: icon values are mutable; the engine's decoded icon/resource contexts are
copied or moved rather than shared as mutable DM values. The runtime already
represents icon pixels with `Rc<Icon>` and copies on mutation (`Rc::make_mut`).

Route: cache the **immutable decoded base Icon** by exact resource bytes (not by
file name alone), return a shared `Rc` to it, and let any mutation copy-on-write.
Selection (`icon(file, state, dir, frame, moving)`) either caches per parameter
tuple or reuses the cached base and builds the selected copy. Invalidate by
content; never cache a mutated icon or a mutable DM list.

Validation: `icon`, `iconproc`, `iconops`, `iconblend`, `iconstates`, greyscale
probes, plus explicit mutation/selection tests; bounded cache memory.

### 2. `garbage/HandleQueue`

Engine: `refcount()` is an exact current count (the byondapi call computes it and
excludes the temporary reference); `List_Cut` is a native list operation with
plain-list semantics. The runtime's refcount snapshot cache is documented as a
correctness approximation, so do not make it staler.

Route: treat this as generic list/refcount work. Optimize `Lists::cut` for plain
lists (avoid collecting removed values when no associations need cleanup),
list index reads, and exact reference counting. Do not special-case
`HandleQueue`, skip queue entries, or change qdel/GC ordering.

Validation: list and lifecycle probes, `refcount`/qdel order, and a served round
with the queue populated; profile native callees rather than guessing.

### 3. `master/Initialize` / `early_assets/Initialize`

Engine: the DMB loader builds the type tree once at load (`LoadDMB_BuildTypeTree`),
and `typesof`/subtypes work from that hierarchy. There is no engine shortcut for
subsystem initialization.

Route: runtime-general work only — cache immutable descendant class-id vectors
from the class parent table in the existing type order, use them to build fresh
`typesof`/`subtypesof` result lists, and reduce repeated field/list access.
Never cache a mutable returned DM list; class sets are fixed for a DMB.

Validation: `typesof`/subtypes probes and existing boot/round tests; ordering
must match dd.exe.

### 4. `typecacheof`

The returned list is mutable and visible to DM, so it must not be cached.

Route: optimize what it calls — the type descendant index above, and the
associative-list insert path in `Lists::set`. For a `/list`, a new non-positional
key joins the item vector only when no item is the same value; the current
implementation scans the item vector for every new key. An internal membership
index can make this O(1)-ish while preserving duplicates, positional order and
assoc values.

Validation: list model/alist/list-corner probes; `typecacheof` is just one user
of the general list behavior.

### 5. Greyscale initialization

DM code, no engine fast path. The cost is icon decode/selection plus list/type
work underneath. Route: the decoded-icon cache and generic list/type index
changes above; do not cache greyscale configuration results in the runtime.

Validation: existing icon/greyscale probes and a served round with greyscale
previews; no visual or wire differences.

## Not faithful

Caching mutable DM results, skipping game subsystem work, stale refcounts,
approximate pathfinding/view order, parallelizing VM execution, game-specific
queue shortcuts, and fast-math/FP reassociation.
