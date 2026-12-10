# Deletion reference holders

Actual object deallocation now erases surviving references in globals, object
fields, ordinary list slots and associations. Ordinary list slots become null
without changing length. Deleted associative keys lose their association;
associated values become null. Cleanup preserves the stored tree key rather than
reconstructing an object type rank after its row was freed. Associated values
are replaced in place, without inserting a second association. A Del override that omits its parent keeps its
object and outgoing fields. Explicit list deletion is unchanged.

Native source review establishes tracked-reference erasure and the distinct list
slot/key/value rules. The live differential fixture `deleteholders` verifies
globals, fields, duplicate slots, associations, non-deallocating Del overrides,
operand stacks, a deleted proc owner, overflow and mutated holders, a sleeping
frame's arguments and locals, alist entries, realized args, copied lists and a
live proc reference's special source value. Native analysis of additional
list-destructor paths
is currently limited by local Ghidra project ownership. These checks do not prove
complete native-extension or every built-in view lifetime coverage.

## Index and invalidation

A reverse index is maintained beside stored-reference counts. Field writers and
list/association writers record their holder when installing a reference. Existing
counter initialization also seeds these edges. Ordinary list operations do not
rebuild their whole row during deletion. Raw mutable vector access instead marks
that particular list for conservative refresh; these exceptional rows are read
before lookup. Whole-store fallback is reserved for overflowed targets. The index
is non-owning and does not change counters or public IDs.

One holder is stored inline. More holders use a bounded vector; beyond 128,
lookup falls back to an exact current-store scan. This is a conservative fallback,
not truncation. Object and list reference namespaces stay distinct. No public
IDs are reused and the index is not an owning root.

Old holder entries can remain after a write removes an edge; erasure checks the
container's current contents before changing it. The entire value entry is removed
when its stored count reaches zero or its target is destroyed. Metadata maps shrink
after substantial population loss. A 100,000-value churn regression checks release
of entries and excess capacity. Holder vectors are capped, so stale holders cannot
grow without limit for a long-lived value. Raw-list refresh and overflow scanning
are not constant-time operations; no blanket latency claim is made.

## Interpreter boundaries

Parked frames and prompt choices are scrubbed after actual deallocation, invalidating
their cached root indexes. Active frames normalize deleted object references at
the next interpreter boundary using a world-local deletion epoch, including their
operand stacks, locals, arguments, temporary receiver cells and iterator snapshots.
Shared iterator snapshots detach before mutation and discard their derived indexes.
A bounded 4096-ID deletion journal and cached iterator membership avoid scanning
large snapshots for unrelated deletions. If a frame missed more history than the
journal retains, it falls back to a complete check. Parked-frame root caches remain
valid when the deleted object is absent.

`RUSTYOND_DELETE_STATS=1` enables bounded counters for stored-reference erasure,
pending-frame work, proc-reference work and active-frame cleanup. Output contains
no VM values or game names. `frame_us` can overlap pending-frame time; do not sum
it as an exclusive extra stage.

This index does not establish string/appearance root completeness and does not
enable string reclamation by default. Incremental marking is separate work.

## Epoch cost

The generic release microbenchmark and its limits are recorded in
[performance notes](PERFORMANCE.md#deletion-epoch-microbenchmarks-2026-12-10).
It separates normal calls from calls after the journal fills; no production
switch disables deletion checks.
