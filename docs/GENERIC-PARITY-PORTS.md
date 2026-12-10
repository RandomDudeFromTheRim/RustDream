# Generic parity extraction

Only engine-wide interoperability, correctness, instrumentation and storage
improvements belong in this batch. Game-specific simulation, world generation,
terrain installation and destructor-bypass contracts are excluded.

## Client bounds and pending map refreshes

A map snapshot is not the record of which dimensions the peer was told. Rebinding
a mob, changing its self reference or replacing a snapshot can invalidate the
snapshot while the client still retains its last bounds. Comparing a new viewport
only against the discarded snapshot loses a necessary bounds announcement.

The connection now records the view words of each successfully queued `0x003e`.
World dimensions remain handled by the existing resize path. The next view sync
announces changed view words before publishing grids, including after snapshot
invalidation. Unchanged bounds are not redundantly announced. Binding an established
link defers a new footprint until that sync; movement and teleport do not cancel a
pending full refresh when the map cache is absent. Comparing signatures uses a
fixed-size stack buffer, with no new per-tick heap allocation.

Native source review confirms bounds-message fields and resize invalidation; it
does not establish that DD uses this particular signature-based bookkeeping.
The client regression compares actual native and runtime bounds transitions and
validates every full map/turf grid against its preceding announced footprint.
It uses a generic world, no game code, screenshots or recorded oracle output.

```powershell
python tools/scripts/machine_slot.py live -- python tests/live/check_view_bounds.py
```

The unit regressions separately exercise mob rebinding, forgotten sent state,
snapshot replacement, deferred footprints and movement before a pending refresh.
Before the fix, three of the four test functions fail; the unchanged-bounds control
passes. This is coverage of these paths, not a complete protocol parity claim.

## Subsequent candidates

- General client differential tooling needs generic scripted scenarios, reviewed
  normalizations and no imported game-specific allowlist. Map traffic rates alone
  cannot prove visual-state equality.
- Appearance compilation/copying and animation publication should be extracted
  with their individual source-derived regression cases.
- Deletion semantics must precede reverse-holder indexing. Every storage writer,
  suspended frame and overflow path needs coverage. A scrub-holder index does not
  replace native-root enumeration for reclamation.
- Incremental marks require write invalidation and complete roots before enabling
  string reclamation by default. Budgeted work cannot compensate for missing roots.

These later candidates are not implemented or validated by the bounds fix.
