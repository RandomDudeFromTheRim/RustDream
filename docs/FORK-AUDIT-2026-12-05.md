# Remaining fork opportunities, 2026-12-05

Follow-up: [retired animations, shared continuation code and dynamic string buffers](RETENTION-FIXES.md) now have implementation/regression coverage. The audit below records the original findings; dense arenas, value reclamation and transfer budgets remain open.

Source audit of upstream `a61fe09` against local `voidcrew-engine` `cf148af`.
No server, performance benchmark or new oracle was run for this audit. Findings
below distinguish code-proven retention/copying from fixes still needing parity
validation. No game-specific code or captured protocol material is included.

## Already upstream

PRs #11–#19 include network admission/framing/output bounds, `world.Profile`,
packed counters, dynamic-call selector errors, matrix field-ID caching, suspended
root reuse, held-image indexing, slow synchronous tick reports, numeric color
matrix alpha writes and repeated Export coverage. Those are not remaining ports.
The scheduler already has a wake index; a generic "add a heap" recommendation
would ignore its insertion-order and native-root requirements.

## Highest-value remaining findings

| Priority | Verified upstream fact | Candidate / prerequisite |
|---|---|---|
| 1: definite retention defect | `AnimCache::retire` keeps full old steps. `prune` releases endpoints only when `retain_until >= 0`; a retired infinite step has a negative end and cannot pass this condition at any later time. `send_animation_frames_with` retires unmatched old step IDs. | Fork retirement stores only endpoints/expiry, gives cancelled infinite steps a finite retirement boundary, and expires through a heap. First verify replacement/cancellation/publication ordering: freeing an endpoint still used by a client's live loop would corrupt appearances. Add a replacement/cancel/delete regression; do not expire active infinite loops. |
| 2: structural long-round memory | Objects remain `Vec<ObjSlot>`, lists `Vec<Vec<Val>>`, associations `Vec<Assoc>`. Payload clearing does not remove historical headers. Appearance interning appends entries/index keys and counts retained values; no normal release path for those entries is present. | Fork `heap/arena.rs` and `lists/rows.rs` separate stable public IDs from recyclable physical rows. This addresses header high-water retention; the packed-counter port did not address these arenas. Preserve creation/iteration order, live aliases and deletion behavior. Audit appearance holders before reclaiming appearance values. |
| 3: string retention plus duplicate ownership | `alloc_string` stores a new unique string in both `dyn_strings` and the intern map. Static spellings are also cloned into that map. `string_view` can retain another owned spelling in its cache. Dynamic strings have no normal reclamation path. | Extract fork string indexing/storage before its GC. An ID/hash index or shared spelling storage can remove duplicate buffers without reusing IDs. Preserve raw-byte acceptance and duplicate DMB-string behavior. Full reclamation/ID reuse still requires the native-holder audit; do not turn it on wholesale. Unique profiler JSON/output text is one producer that can exercise this retention. |
| 4: avoidable suspension copying | `Cont.words` owns a full bytecode vector; `suspend_frame` and explicit continuation constructors copy the procedure with `words.to_vec()`. Ordinary suspended copies can therefore retain many copies of identical compiled code. | Fork `CodeRef::capture` reuses immutable compiled code by identity and uses owned `Rc<[u32]>` for alternate programs. This is a smaller next port than predecode. Verify alternate-program snapshots, continuation PCs, cancellation and reload/native-await lifetimes. Dot's root cache does not remove these code copies. |
| 5: resource memory/work outside current caps | Resource declarations clone each requested file before building an owned bundle. Transfers retain the payload until completion/removal; the socket/UI cap excludes this memory, and upstream has no transfer TTL/retained-byte budget. A single valid frame may also request substantial synchronous work. | Fork `client_limits.rs`, transfer accounting/expiry and request splitting are still useful. Add retained-byte limits, bounded active transfers and request-work budgets while preserving FIFO, legitimate large downloads and slow-client behavior. Shared immutable resource backing can avoid copies. Authentication is not a resource budget. |

## Measurement blind spots

`slow_tick` explicitly measures synchronous tick sections. The main loop also
dispatches commands, argument requests and publication work between ticks. A low
slow-tick total does not exclude long stalls there. Existing latency/input traces
are useful, but they are not client-render latency measurements:

- Input commands inherit the connection's latest socket-read timestamp. With
  deferred buffered frames, a newer read can timestamp an older queued command.
  Per-frame arrival/completion tracking would make the queue-age measurement
  reliable under sustained input/backlog.
- `pending_latency` is drained after a flush attempt, without requiring that the
  relevant bytes actually left the output queue. `flush_boundary` is a boundary,
  not proof of socket delivery. Track enqueue/written byte positions per link;
  client receipt/rendering requires separate client-side evidence.

## Later ports

Field-site caches, predecoded operands and reused call buffers remain candidates,
but need invalidation, observer, alternate-program and ownership checks. They are
not substitutes for fixing permanent retention. The fork's crash reporter is also
still useful, but its process-lifetime proc-name `OnceLock` needs reload handling;
the non-Windows fallback is not native fatal-signal coverage.

Recommended sequence: retire/cancel correctness and bounded-retention regression;
shared continuation code; duplicate-free string indexing; paged list/object
storage; then ownership-safe dynamic value reclamation. Public deployments should
take the transfer/work budgets in parallel with that sequence. Use current stage
and input traces to select CPU optimizations; no throughput or whole-process RSS
improvement is claimed from this source audit.
