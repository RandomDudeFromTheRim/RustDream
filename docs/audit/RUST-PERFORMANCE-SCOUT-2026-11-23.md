# Rust implementation performance scout

Scope: source review at fba6908, anchored to the two most recent release
playtest captures. No runtime changes or new performance benchmarks in this
pass. An allocation or algorithm below is verified from Rust source; its
fraction of live CPU time is unmeasured unless explicitly stated.

## What the measurements establish

| Capture duration | VM drain total | Worst VM slice | Worst poll gap | HUD total |
|---:|---:|---:|---:|---:|
| 159.448 s | 108.881 s | 1.928 s | 1.943 s | 0.294 s |
| 186.959 s | 136.627 s | 2.641 s | 2.644 s | 0.341 s |

These are logs/playtest-gameover.1795414199976.html and
logs/playtest-gameover.1795414414669.html. Stage totals overlap; network poll
includes intentional wait. Captures were made in release with the sampled
profiler, not the older per-call/opcode timer. They are different play windows,
not a controlled before/after comparison.

Lighting dominates the first window's cooperative leaf counts. The second
names gas_mixture/share, process_cell, RunQueue, HandleQueue and ChangeTurf.
These are interpreted game procs: their samples include Rust work underneath
them. They do not measure exact native-function time. Multi-second VM slices
explain a concrete opportunity for queued input to wait before service; the
low post-decode queue metric does not refute this.

## Low-risk implementation work to measure first

### 1. Heap traversal allocates a boxed iterator per visited object

`src/runtime/state.rs:1666`, Fields::entries, constructs a Box around either
the inline-field iterator or dense-field slice iterator. The representation
already supports both cases without heap allocation. The heap walker invokes
this for every reachable object (`refcount.rs:133`). It introduces one boxed
iterator per object visit at source level; confirm remaining allocations in
the optimized binary before assigning a cost.

Replace the erased iterator with a concrete enum iterator or a field visitor.
Keep field order and reference enumeration identical. This can benefit GC
walks without weakening refcount accuracy or changing when game GC runs.
Measure allocator calls and full walk duration before/after, on the large
station heap. Do not advertise the entire GC cost as this one allocation.

### 2. Named method dispatch allocates path strings repeatedly

`src/runtime/dispatch.rs:88`, class_method, walks the inheritance chain and
constructs three formatted strings per visited class: proc, verb and direct
method paths. All three are constructed before the lookup iterator runs.
Repeated calls repeat the allocations and hash lookups.

Cache the resolved result, including misses, by class and normalized method
name, or build a method index when loading the immutable proc definitions.
Preserve nearest-class-first lookup and the current max-proc-id precedence
within each class. Keep dynamic per-object verbs and call_parent resolution
distinct. Audit whether proc definitions can change through any supported
extension before treating the cache as permanently valid.

Measure class_method calls, parent levels visited, strings allocated and time.
This is a good broad interpreter candidate, but current samples do not prove
how many calls pass through this resolver versus direct bytecode proc IDs.

### 3. Field-name lookup clones an ID vector on every call

`client.rs:940`, string_ids, correctly caches the static name index already.
It still clones the matching Vec of IDs on each lookup. field_by_name
(`client.rs:19`) requests that owned vector for a read-only search. Vision
helpers repeatedly request names too.

Offer a borrowed/callback lookup for immutable static IDs, with an optional
dynamic ID path. Preserve duplicate compiled string IDs, binding order,
explicit null values and the empty-name/dynamic-name cases. Do not add another
unbounded string cache. Measure calls and eliminated allocations rather than
claiming the entire string table is being scanned: it is not.

### 4. Proc tracing clones the full argument vector even on successful calls

`dispatch.rs:587` and `scheduler.rs:431` build TraceFrame entries.
`errors.rs:51` clones f.args into a Vec. This happens without a runtime error,
not just while printing one. It adds allocation/copy work at proc-call scale.

Investigate bounded buffer reuse or an inline small-argument representation.
Keep the error snapshot's argument values, frame lifetime and refcount roots
correct. Borrowing mutable/live args instead is not automatically equivalent.
Do not simply disable traces: correct errors and diagnostic stacks matter.

Measure argument-length distribution, trace allocations, calls and copied
bytes. Lots of Rc clones in Frame construction are reference-count increments,
not whole-heap copies; distinguish those from owned Vec clones.

## Larger algorithmic targets

### 5. Growing associative corner tables still performs quadratic scanning

`lists.rs:338`, Lists::set, first searches the association tree, then scans
the full item vector for a new non-positional key. N distinct associated
insertions can perform N(N-1)/2 vector comparisons. TG impacted_corners
(`lighting_source.dm:463` onward) inserts four corner datum keys per visible
turf. Shared keys already in the association tree avoid the vector scan.

The likely fix is coherent ordinary-list membership indexing, not a lighting
special case. It needs duplicate counts/positions and invalidation for every
mutation, alias and special-list path. The earlier cardinality shortcut was
withdrawn because direct args-list writes invalidate its invariant. Repair or
exclude those paths before claiming an index is valid. Deleted/retyped object
tree ranks are another reason not to use association membership as identity.

Measure inserted-key list lengths, tree hits/misses, vector comparisons and
time in the actual lighting workload. The retained batch-subtraction change
already addressed a different quadratic path and measured 4.9x in its own
fixture; that does not establish a whole-round speedup.

### 6. Repeated view calculation rebuilds opacity/light buffers and output

`vision.rs:349,369,507`: view creates opacity, LOS and sometimes lighting
grids, enumerates nearby luminosity sources, and may build a larger opacity
grid for propagation. Output copies each turf's contents into a Vec and
stable-sorts objects before mobs (`:655`). TG calls view for lighting sources.

Start with reusable scratch buffers and allocation-free stable object/mob
partitioning, retaining the exact order of both groups. Count radii, cells,
source counts, light reach, allocations and stage timings. A borrowed traversal
must not hold RefCell borrows across code that mutates the same structures.

Cross-call visibility caching is higher risk: TG temporarily sets source_turf
luminosity before view and restores it afterward. Opacity, area light,
invisibility, contents, position and source light can change within a tick.
Tick-only cache keys would be wrong. Typed turf-only iteration specialization
also requires proof of identical typed filtering and ordering.

### 7. Sleeping chains copy code, frames and stacks repeatedly

`scheduler.rs:370` copies bytecode, stack and Frame at suspension. resume_chain
(`:400`) clones frames[k] before execution. On resuspension it clones the
remaining outer chain with frames[k+1..].to_vec(). Cont owns words: Vec<u32>
(`state.rs:1930`). A deep, repeatedly yielding chain multiplies these copies.

Move owned continuations on resume, and share immutable proc bytecode instead
of storing another owned Vec per frame. Preserve exception catcher search,
outer frame order, spawned slices, pending-task hooks, client Stat completion
and cancellation after src deletion. Benchmark bytes copied/allocated per
suspend/resume, chain depth and total wakeups. This is representation work;
it need not change DM time or which task runs next.

### 8. Pending task selection scans and shifts the queue repeatedly

`scheduler.rs:529`: each drain iteration finds the first due task using
position(), then removes it from a Vec. Up to 50,000 tasks can be processed
before the outer serve loop gets back to network work. Due-task insertion
order is currently observable; newly enqueued tasks are checked in that loop.

Measure queue length, examined entries, shifted entries and wall time per
drain. Design an ordered ready/pending structure only after locking down
ordering with DD. A deadline-only heap changes the order of simultaneously
due tasks. Lowering the cap or inserting arbitrary networking yields is not a
free optimization: it can change command/task interleaving.

### 9. Refcount is reconstructed from a large heap

`refcount.rs:174-276` traverses roots and reachable containers; scratch seen
arrays are sized to total object/list slots. root_values copies and sorts
active frame pointers and copies pending-frame values. Large heaps reuse a
wall-clock snapshot whose age depends on the previous walk cost.

Reuse scratch capacity; measure traversed live objects/lists/edges, total slots,
root sizes, walk frequency and duration. Epoch-stamped visited storage is a
candidate if it preserves each walk's fresh state and handles epoch wrap.
Do not extend snapshot staleness for speed: refcount is observable and its
correctness deserves a separate ownership-accounting project.

### 10. Historical slot count and retained capacity can inflate memory work

Lists::kill (`lists.rs:277`) clears a Vec and marks it dead; clearing retains
capacity. Walk scratch allocation and the large-heap threshold use vector
lengths, including historical slots. This is retained storage, not proof of
an unreachable-object leak. Long map-building sessions can pay cache/memory
cost even after live contents shrink.

Measure live/dead list counts, retained element capacities, fields per object,
string bytes and temporary lists by producer. Releasing oversized dead-list
buffers is much narrower than reusing visible DM IDs. Never reuse IDs without
checking weakrefs, serialized refs and stale values. Per-object fields already
use inline storage plus dense sorted vectors; do not assume a HashMap per
turf. Default-field lookup is already a binary search (`state.rs:605`).

## Work order and acceptance

1. Add bounded opt-in native counters/timers for method resolution, list key
   insertion, view, GC walks and continuation copies. Aggregate output; avoid
   a clock read/log per opcode. Include queue length and worst drain slice.
2. Benchmark concrete allocation reductions: Fields iterator, method index,
   field-ID borrowing, trace-buffer reuse. Keep only measured improvements.
3. Then address membership indexing and continuation ownership using the
   mutation/lifetime inventory; compare a repeated full-station workload.
4. Use the same DMB, inputs, flags and capture mode, three release runs, with
   boot and playing measurements separate. Report median throughput and
   worst/p95 VM/network-service gaps, memory and checksums, not displayed ping.
5. Keep differential zero-FAIL and relevant live DD comparisons. Never speed
   the station by skipping subsystems, changing time, hiding errors or injecting
   game-specific behavior. HUD/network micro-optimizations rank below these VM
   candidates in the current captures.

Existing source notes are in PERFORMANCE-SOURCE-2026-11-23.md. This scout adds
Rust implementation evidence and a measurement order; it does not assign
unmeasured savings or claim any of these changes has been implemented.
