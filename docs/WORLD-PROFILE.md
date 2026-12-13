# Built-in profiling and packed counters

## `world.Profile()`

The implementation combines the fork's report interface with native frame-timing
rules reviewed through the separate source-reader workflow. It does not use the
fork's `real=total` or `over=0` approximations.

- Commands clamp to 0–255 and truncate before flag evaluation.
- Starting a stopped profiler resets active frames' timing baselines. Repeating
  start while running does not reset them. Clear removes aggregate data without
  resetting active baselines; stop disables collection without flushing frames.
- Fresh DM invocations increment calls while collection is enabled. Sleep resumes
  and spawned continuations do not increment the containing proc's call count.
- Self time sums exclusive execution intervals; total includes child execution
  within each execution segment. Real time is credited on completion and includes
  suspended wall time. A spawned body's wall interval starts when it executes.
- Overrun uses actual tick entry and the current `tick_lag`, so an in-proc lag
  change affects the same tick. It credits the whole exclusive interval when
  overdue at that interval's endpoint. It is not `total - self` and is not always zero.
- Procedure rows appear in compiled-proc index order, excluding zero-call rows.
  Average divides all four times, leaving calls unchanged. Times are seconds.
- With fewer than three arguments, argument two is format. With three arguments,
  arguments two and three are selector and format. A null/non-text selector means
  proc profiling; `sendmaps` is case insensitive; other text selectors return null.
  Only exact lowercase `json` selects JSON; other formats produce flat lists.
- Proc clear returns null. SendMaps clear returns JSON `[]`, or a list containing
  headers followed by null slots allocated for the rows that existed before clear.

Execution clocks use the host C `clock()` domain, as the reviewed native path does;
real time uses the monotonic wall clock. Windows release builds and DD 516.1667
are oracle-checked. Linux timing values and long-running clock overflow are not
oracle-verified.

The persistent frame state contains only clock metadata, not DM values or new GC
roots. Frame copies preserve suspension baselines. No per-call heap allocation or
clock sampling is added while profiling is disabled; the active-frame vector is
reused so a proc may enable profiling inside an existing call chain.

### SendMaps scope

Proc profiling and map profiling have independent controls. Four map-pass counters
are currently instrumented: `SendMaps`, `SendMaps: Initial housekeeping`,
`SendMaps: Client loop`, and `SendMaps: Cleanup`. Their report labels, units and
clear-list behavior match a live zero-client DD run. With a connected client,
RustDream also records HUD update, stat panel update, map data, and eye-position
checks. The live reboot fixture verifies that map data and eye-position counts
agree before and after reload; it observed seven active rows in RustDream and
nineteen in DD.

These are measurements of RustDream's own publication pipeline: early HUD
reconciliation, map mutation/view publication, and the final outbound/image/animation
drain. Existing `world.map_cpu` accounting is unchanged. The remaining native
per-client subphases, the movable-examination counter, native worker-copy merge
behavior, and full connected-client phase/call-count parity are still open. A report
must not be treated as a complete native renderer profile or a timing comparison
between engines.

### Regression commands

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tests/probes_diff/run_diff.ps1 -Probe worldprofile -Build release -Quiet
python tests/tools/check_world_profile.py
```

The differential fixture covers controls, reports, argument dispatch, case handling,
byte-command conversion and average. The realtime fixture compiles its own world
and runs both DD and the release runtime on private loopback listeners. It compares
two-sleep accounting, spawn counts, format overloads, dynamic-lag overruns,
SendMaps rows and clear null slots; it stops its processes and removes its
temporary files.

## Packed reference counters

Adapted from `voidcrew-engine`'s `refcount/counters.rs` and the page/directory portion
of `id_pages.rs`. The two reference-counter vectors now use a bounded byte-dense
prefix (2,097,152 IDs per table), sparse pages for higher IDs, and a wide overflow
map for counts above 255. Empty sparse pages/directories release their backing;
one spare page/group is retained for boundary churn.

This changes storage only. Public IDs, object/list payload storage, root enumeration,
owner/view aliases, zero-candidate behavior and the historical-high-water metadata
remain unchanged. In particular, an already-zero removal within the historical
range still queues the same candidate as the previous vector implementation.

Tests cover the dense/sparse boundary, crossing 255 in both directions, saturation
at `u32::MAX`, mixed churn against wide counters, and sparse IDs up to 300 million.
Three such high-ID counters use less than 128 KiB of estimated counter storage;
releasing them drops sparse backing while preserving the high-water ID. This is
not a claim about whole-process RSS: object arenas, list arenas, strings and
appearance caches remain separate work. The counter-byte diagnostic includes the
new sparse/overflow estimate instead of assuming four bytes per historical slot.
