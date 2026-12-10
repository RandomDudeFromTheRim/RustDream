# Incremental preparation of value marks

Object fields, list vectors and association trees now retain non-owning summaries
of dynamic string IDs and appearance IDs. A summary covers 256 logical owner IDs;
it is invalidated before a mutable row is exposed, inserted, replaced or retired.
Association value replacement uses the same invalidation boundary as key changes.
Moving packed rows does not change their logical owners or summaries.

The scheduled value scan prepares dirty pages at quiet tick boundaries. Set
`RUSTYOND_VALUE_GC_MARK_SLICE_US` to change the default 1000 microsecond preparation
budget; zero completes preparation inline. Timed slices also stop after 64 pages
per store. Dirty pages use FIFO order and the three stores rotate priority, so
repeatedly changed pages cannot jump ahead of untouched pages. Preparation runs
at most once per simulated tick. No scan cycle is committed, and no new sweep is
queued, until all three stores have complete current summaries. A borrowed store
defers the scan. Manual `scan_values` calls finish preparation inline.

The deadline is soft: it is checked between pages, not inside a large list or
field row. Initial live-owner discovery, native-root enumeration, the first
class-default scan, summary union and string classification remain synchronous.
This change reduces repeated heap traversal; it does not make the entire collector
incremental or establish a hard frame-time bound. Heavy continuous mutation can
defer a cycle indefinitely, conservatively retaining memory.

`[value-gc]` reports each store's cached/dirty pages, key count, summary payload
bytes, rebuilt pages and maximum page time. Aggregate preparation time/calls are
separate from `mark_ms`, which measures the final scan. Periodic
`[value-gc-prepare]` lines identify preparation that has not caught up.
Unmodified pages are reused; empty retired pages retain no summary.

`RUSTYOND_VALUE_GC=observe|guard` enables the existing diagnostic modes.
`RUSTYOND_STRING_RECLAIM` remains **off by default**: native string-root coverage is
still incomplete. The two-cycle condemnation, read/intern rescue and deferred
sweep rules are unchanged. Object/list reference-count reclamation and explicit
deletion are separate mechanisms. A green test suite does not justify enabling
string reclamation for every game.

Regression coverage compares cached summaries with an independent full heap walk,
checks writes/deletions and associative replacement, and checks that newly held
strings survive while removed strings are reclaimed. Deadline, fairness and
high-ID retired-page tests exercise preparation directly.
