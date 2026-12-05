# Fork port review — 2026-12-05

Compared upstream `f59c855` with the local `voidcrew-engine` checkout at
`0774984`. These are source-review findings, not claims that the fork's features
already have upstream parity or measured upstream performance gains.

Follow-up: proc profiling and packed/sparse reference counters are now ported.
See [implementation, verification and remaining scope](WORLD-PROFILE.md).

## Network: first extraction

The synthetic deterministic parser corpus is ported without captured account/login
records. It found an upstream panic: byte-oriented word matching sliced a UTF-8
string inside a character. The matching helpers now operate on byte slices while
keeping their public string interfaces.

Admission tracking and early frame-header checks were adapted to upstream's
existing server. Receive processing has explicit byte/frame budgets and retains
undispatched traffic in FIFO order, including after EOF. A handshake is dispatched
before parsing the next frame, so its prefix-mode change is respected.

Outbound socket and deferred-UI queues share one configurable bound. Overflow
ends that connection with a diagnostic; continuing a live connection with dropped
HUD/UI frames would leave client state inconsistent. Our private DreamDaemon
certification bridge remains the authentication path and uses the same queue bound.

See [network limit policy](NETWORK-LIMITS.md). This is a partial hardening port.
Per-VM-tick command quotas, request-vector splitting, resource-transfer retention
and request-specific workload limits still need extraction. A frame budget alone
does not bound the cost of one large appearance/resource request.

## Other candidates

| Component | Source findings | Upstream decision |
|---|---|---|
| `runtime/world_profile.rs` | Contained report formatter and generic DM fixture, but `real=total`, `over=0`; generation invalidation, selector handling and clear behavior also differ from the native rules. | Adapt, do not copy wholesale. Native review confirms proc-index row order, seconds, average division of all four timing fields, case-insensitive `sendmaps`, unknown selectors returning null, and sendmaps clear returning a report. Suspension wall-time accounting still needs a focused oracle regression before timing hooks are implemented. |
| `crash_record.rs`, `crash_record/windows.cpp` | Pre-opened receipt file, atomic VM context and bounded Windows fatal-handler output. Non-Windows fallback covers Rust panics/normal exit, not native fatal signals. Proc-name table uses process-lifetime `OnceLock`. | Port separately, fixing DMB-reload context first: one process can load a different proc table after reboot. Review handler coexistence and hidden fatal-process tests; do not describe the fallback as native Linux crash coverage. |
| `runtime/id_pages.rs`, `heap/arena.rs` | Sparse handle-to-packed-row mapping; bounded dense prefix and hot recent-ID window. Iteration explicitly preserves logical handle order; field buffers can move without changing VM handles. | Highest-value storage investigation, but coupled to object access, iteration and deletion. Establish allocation accounting and churn invariants before changing the arena. Sparse storage is not permission to reuse public IDs. |
| `runtime/refcount/counters.rs` | Inline byte counts with overflow map; bounded dense prefix, sparse higher-ID pages released when empty. | Smaller storage pilot before the object arena. Preserve full count range, zero-candidate behavior and collector mode-switch high-water metadata; test overflow and sparse-page churn. |
| `runtime/lists/rows.rs` | Paged list rows plus cleanup hooks/atomic metadata; not an isolated `Vec` replacement. | Keep list storage behind `Lists`; audit aliases, live views and refcount writers before extraction. |
| `runtime/field_sites.rs` | Monomorphic field-site plans, generation-sensitive access state, original-program identity guard, profiling bypass. | Port only with the invalidation/observer rules and special-field gates. A cache hit must not bypass live views or refcount barriers. |
| `runtime/predecode.rs` | Fixed-width operands retain original word PCs, preserving branch and continuation coordinates. | Benchmark on upstream after interpreter dispatch integration; verify alternate programs, parked frames, errors and profiling PCs. |
| `runtime/exec_ctx.rs` | Reused invocation state and context guards are tied to the fork's execution refactor. | Extract independently of predecode; nested native calls and suspension must restore context and release retained values. |
| `runtime/reclaim.rs` | Ownership observation/guard modes and producer diagnostics distinguish table-only strings. String reclamation is enabled by default in the fork, and ordinary reclamation can reissue released string IDs; guard mode suppresses reuse. | Observation first. Diagnostics do not prove dynamic string/appearance reclamation is safe; client-visible IDs and all native holders remain constraints. |

The fork's alternative authentication gateway, game content, recorded protocol
material and unrelated deployment changes are excluded. Sparse arenas, caches and
profiler changes have not been merged into the interpreter by this network batch.
