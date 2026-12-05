# Retention fixes, 2026-12-05

## Retired animations

Only step IDs absent from the complete new animation snapshot enter retirement.
Surviving steps retain their existing endpoint holds. Retired entries now keep
only endpoint IDs and an expiry boundary, not the old command text and wire-step
metadata. A previously infinite step receives the retirement time as its end;
finite steps retain the existing end/grace behavior. The existing grace is **3.5
world-time units**, not 3.5 wall seconds. Active infinite steps are not expired.

Native source review confirms that removed animation nodes release their endpoint
holds, while surviving/parallel/tagged nodes can remain live. The wire grace is
RustDream's existing publication policy, not a native duration inferred from a
probe. Tests cover live owners sharing endpoint IDs, active infinite loops,
expiry boundaries and 1,000 repeated retired-loop cycles. The hidden client
comparison checks actual sequence and endpoint publication against DD.

## Continuation bytecode

Suspended frames share immutable **owned** bytecode snapshots. The same compiled
procedure shares a snapshot among live sleepers; another suspension of a resumed
snapshot reuses that allocation. Delayed spawns bind it to the spawned frame.
Alternate programs are copied/frozen on first capture and retain their own
identity. PCs, instruction contents and DM value ownership are unchanged.

The compiled index uses weak references. Its owner is `Rc<Vec<u32>>` deliberately:
the vector buffer is freed when the last strong owner dies, even while the weak
index retains the small control/header allocation. A weak `Rc<[u32]>` would keep
the entire inline allocation reserved. The weak index is bounded by the compiled
code table; alternate-program addresses are not accumulated in it. Owning the
snapshot also preserves the former freeze/lifetime behavior across native waits
and teardown, instead of assuming a borrowed code table outlives every holder.

## Immutable text buffers

Dynamic string-ID rows and intern keys share one immutable spelling allocation.
Borrowed dynamic text returns the same `Rc<String>` directly; it no longer creates
another spelling or an ever-growing dynamic-ID text-cache entry. Static cached
text can reuse an existing intern-key allocation.

Canonical ID assignment, first-static-ID selection, duplicate spellings, raw-byte
acceptance and public string IDs remain unchanged. No IDs are reused and no
string GC is enabled. Owned-string APIs still return owned copies. A one-megabyte
buffer test verifies that pool, lookup and borrowed view retain the same backing
allocation and that a live view survives dropping other owners.

The memory snapshot's `intern_key_bytes` now counts only extra static-key buffers;
dynamic-key bytes are already included in `dynamic_string_bytes`. Progress's
`interned_string_bytes` remains a logical key-size metric and overlaps the pool;
it must not be summed as exclusive physical storage.

## Remaining work

These fixes do not reclaim dense object/list/association headers or unreferenced
string/appearance IDs. Native-holder coverage must precede value reclamation.
Resource transfer byte/work budgets and end-to-end input timestamp improvements
also remain open. No whole-round memory plateau or throughput gain is claimed.
