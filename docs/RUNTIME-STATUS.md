# Runtime status (START HERE)

## Remote visual contents and connected timing, 2026-12-13

The hidden stock client receives a remote turf, its current appearance, and
the movables located there. The live wire fixture matched two DreamDaemon
captures in all six phases, including appearance changes while projected,
unlinking, and links from turf and mapped object holders. The file-backed
icon fixture on the base branch matched both engines for direct assignment
and map preload. Compiled file handles render their resource name. Loose
DMI handles render the full resolved path, so metadata readers can reopen
an icon after it has been assigned to an atom.

The release icon, preloader and overlay probes passed 99 checks. The full
release differential suite passed 2,745 checks with 63 N/A and zero failures.
The release unit suite for remote visibility and timing passed 464 tests
with four ignored. The station boot with the resolved-path fix reached
Master at tick 1618 in 161.4 seconds. It reported one runtime, the rejected
startup shell call. The earlier DMI metadata error was absent.

The two-minute connected release fixture recorded 1,208 active ticks and 76
command responses. Active tick p95/p99 were 2.065/2.148 ms. The map stage was
the largest timed stage at 1.269/1.314 ms. Command intake to flush was
0.185/0.215 ms, and the localhost relay measured 102.99/105.96 ms from the
command frame to the matching output frame. The fixture runs at 10 fps.
Server private memory started at 25.66 MiB, peaked at 29.67 MiB and ended at
24.13 MiB. This reproduces a single client's scripted workload. Rendering
latency and memory over a full game round remain unmeasured.

## Generic compatibility and performance ports, 2026-12-12

The hidden-client wire comparison runs a fixture twice on DreamDaemon and
once on RustDream. It compares decoded output by script phase, with full
message-type counts for investigation. The nested image fixture matches both
stock captures for overlay and underlay trees and numeric pointers. The
HUD and resize fixture now matches both stock runs for decoded HUD changes,
unchanged-viewport shrink (`0x0012`), shrink with a viewport change (`0x0061`),
and X, combined X/Y, and Z growth. The growth check also compares the order
of bounds, targeted cell refreshes and ready frames, and the refreshed cell
IDs. The comparison does not require byte-identical low-level frame counts.

The release differential suite has **2739 PASS, 0 FAIL, 63 N/A**. New checks
cover mixed-list insertions, global regex cursor edits, invalid alist deletion,
and results consumed on the operand stack or released across sleep and spawn.
The map-shrink alist-key fix now matches the stock handling of deallocated
turf keys without changing circular search topology. All 45 checks in the
focused associative-list and shrink probes passed on the updated release.

The mixed-list insert benchmark fell from 100.77 ms to 15.20 ms (five paired
release runs, same 12,000-key workload). Compiled icon ordinals and targeted
connection lookups also have indexes. The mixed-list benchmark does not
measure their effect on a connected round. HUD refreshes reuse unchanged members,
and client visibility checks use a spatial index instead of scanning all turf
holders. Windows native fault capture preserves the original process exception
and logs runtime context. The updated Windows release suite passed 464 tests
with four ignored, including focused HUD reuse, visibility and fault tests.

The guarded headless station boot reached Master initialization at tick 1616
in 173.7 seconds. Its single logged runtime was a game startup shell call
rejected by the headless runtime's existing shell policy.

## Nested appearance snapshots, 2026-12-12

Reading a mutable appearance now replaces its overlay and underlay lists with
copies of the compiled children. Previously fetched lists retain their original
entries. A plane update can therefore remove the old snapshot before inserting
its replacement. The `nestedappearance` fixture checks six consecutive changes,
each retaining one child and one grandchild, plus aliasing, cycles, membership
and snapshot isolation. `overlays` T69 distinguishes decoded icons from files
when comparing image defaults. These are DM value checks, not a visual test.

## Incremental heap-summary preparation, 2026-12-11

The opt-in value scanner now prepares exact object/list/association summaries in
dirty 256-owner pages across ticks, with mutation invalidation, FIFO work ordering
and rotating store priority. Incomplete or borrowed stores cannot commit a scan.
Preparation defaults to a soft 1000 us slice; native roots and final classification
remain synchronous. String reclamation remains **off by default** pending root
coverage. See [scope and switches](INCREMENTAL-VALUE-MARKS.md).

Release build passes; release units **456 PASS, 0 FAIL, 4 ignored**; full differential
**2717 PASS, 0 FAIL, 63 N/A**. The server-free scheduled test passes disabled,
100-us sliced observation, inline observation and sliced reclamation: 200 held-value
checks per configuration, 197 completed scans in each sliced run and 201 inline.
The sliced observation run rebuilt object pages 17 times total across the entire
run, reusing unchanged summaries; list/association pages rebuilt 229 times each.
Its maximum preparation slice was 103 us (soft budget); this tiny fixture is not
a station performance benchmark. The existing eight-mode large-world release/root
regression also passes. No game server was started for this batch.


## Preserve stored alist keys during deletion, 2026-12-10

Deletion cleanup now retains each association's stored AKey for both removal and
value replacement. Recomputing a freed obj/mob key's rank incorrectly used the
datum rank, leaving the original entry and inserting a duplicate during later
value deletion. In-place replacement cannot insert a missing association.

Fresh DD checks cover obj and mob keys in single, pair and tree storage; the
pre-fix candidate fails both checks with extra entries and reference counts.
All **15 deleteholders checks** now pass. Release units: **450 PASS, 4 ignored**;
full differential: **2717 PASS, 0 FAIL, 63 N/A** (2780 checks). A storage-level
regression also covers replacement/removal in hashed and ordered storage.


## Maintained deletion holders, 2026-12-10

Actual object deallocation erases stored aliases through a non-owning holder index
maintained at field/list/association write sites. Unknown raw vector mutations are
refreshed conservatively; overflow uses a full live-store scan. Zero-count/dead
targets release index metadata. A bounded deletion journal and cached iterator and
pending-root membership avoid scanning unrelated large snapshots and parked frames.
Non-deallocating Del overrides keep their fields; explicit list deletion is unchanged.
See [deletion holders](DELETION-HOLDERS.md) for guarantees and limits.

Release build passes; release unit tests **449 PASS, 0 FAIL, 4 ignored**; full
differential suite **2715 PASS, 0 FAIL, 63 N/A** (2778 checks). Thirteen
fresh native differential cases cover stored aliases, associative keys/values,
retained Del overrides, stack/pending-frame aliases, overflow, raw args writes,
copying and live proc-reference source behavior. The full-map candidate boot
completes at **tick 1597 / 166.766 s**, **1602** served ticks, one expected blocked-shell
error, zero invalid-reagent errors, sampled peak RSS **2,587,205,632 bytes (2.41 GiB)**.
This is functional evidence, not a controlled performance comparison. Rejected
row-rebuild and unconditional frame-scan candidates were stopped and not published.
The final rebuilt tree also includes the merged client-bounds fix from main.


## Client bounds across map resets, 2026-12-10

Client links retain their last queued bounds independently of invalidated map
snapshots. Mob rebinding and movement before a pending refresh no longer lose a
view-size announcement or cancel the required full grid refresh. Signature
comparison uses a fixed-size stack buffer. See [generic parity work](GENERIC-PARITY-PORTS.md).

Release build passes; release unit tests **446 PASS, 0 FAIL, 4 ignored**; full
differential suite **2702 PASS, 0 FAIL, 63 N/A** (2765 checks). The new hidden
DreamSeeker `check_view_bounds.py` passes on DD and RustDream: eight correctly
framed grids each, identical three-step bounds transitions. Existing same-socket
reboot/relogin checks also pass on both engines. Three new unit regression
functions fail on the pre-fix implementation; the unchanged-bounds control passes.

Guarded full-map station boot (`--until-mc 6000 --serve 4`, 4 GiB RSS / 300 s wall
guards) exits normally: MC **tick 1387 / 142.063 s**, **1392** served ticks, one
expected blocked-shell error and zero invalid-reagent errors. Sampled peak and
master-ready RSS are **2,378,645,504 bytes (2.22 GiB)**. This is functional evidence,
not a controlled performance comparison. No test server or client remains running.


## Architectural parity, reclamation, Linux BYONDAPI, pixel movement, and work budgets, 2026-12-06

Completed an eight-priority architectural batch across runtime memory, interpreter
throughput, native FFI, network intake, JSON encoding, and pixel movement:

1. **24-bit reference ID exhaustion (`1a7aafc`):** Added `IdBits`/`SparseIds`/`ShortSlots`
   and `LentIds` across `0x0f`/`0x55`/`0x21`/overflow namespaces with dead-ref `[0x0]`
   and `world_exports` `0x0c` handling.
2. **Packed object arena (`5d13428`):** Replaced the dense object `Vec` with
   `src/runtime/object_arena.rs` (`DIRECT_LIMIT = 262_144`, 128-row nursery, 256-row
   packed blocks, `SparseIds`, creation-order tombstones, and temporary field swaps).
3. **Dynamic string reclamation & frozen appearance transforms (`dfe029e`):** Added
   `src/runtime/string_archive.rs`, paged `src/runtime/strings.rs` (`StringPool` with
   computed recipes, LIFO free-list reuse, and sparse-page evacuation), two-phase
   quiescent mark-sweep in `src/runtime/reclaim.rs`, and `FROZEN_TRANSFORM = 0xFC`
   deduplication in `src/runtime/appearance.rs`.
4. **Interpreter predecoding & field-site caching (`5fea41f`):** Replaced `CodeSnapshots`
   with zero-copy `CodeRef` (`src/runtime/shared_code.rs`), added hot-proc predecoding
   (`src/runtime/predecode.rs`, 64 MiB cap, `RUSTYOND_PREDECODE=0|off`), and monomorphic
   sparse-PC field-site caches (`src/runtime/field_sites.rs`) with `Fields::get_hint`/`insert_hint`.
5. **Linux BYONDAPI support (`5be18e5`, `5c1d3fd`):** Added a self-contained zero-relocation
   ELF64 `ET_DYN` `libbyond.so` generator (`x86_64` and `aarch64`, `DT_SONAME`, W^X
   segments, `PT_GNU_STACK`, SysV `.hash`, PIC jump stubs, `memfd_create` + `dlopen` with
   filesystem fallback) in `src/runtime/byondapi.rs`, plus Unix `lib`-prefix / `./` local
   candidate lookup in `src/runtime/native.rs`.
6. **Per-tick network command work budgets (`ec134b3`):** Added six per-tick budget
   limits/CLI flags in `src/net/limits.rs`, lossless head-of-line `Intake` in
   `src/net/server_intake.rs`, `WorldArgCache` in `src/main.rs`, and disconnect cleanup.
7. **Remaining `json_encode` parity (`9ff477d`, `2bccd10`):** Implemented ASCII-only
   JSON escaping (`\udcXX` controls, lowercase `\uXXXX` + UTF-16 surrogates, macro
   stripping), depth limit 20, `JSON_STRICT` (`"JSON encoding error"`), bare numeric
   special keys, `.vars` proxy object encoding, and all 14 `/filter` types (O(1)
   `known_filter_list_owner` check), verified by `tests/probes_diff/jsonencode/`.
8. **Pixel movement & collision bounds (`73a193d`):** Implemented DMB `flags2`
   `world.movement_mode` parsing, overhang spatial indexing in `ContentsIndex`,
   `src/runtime/pixel_move.rs` (1/1024 px snapping, tile-boundary normalization, turf
   coverage, swept AABB collision clipping, sorted `TouchSet`/`BumpSet`), vector
   destinations, long-slide subdivision with residual carry, `TILE_MOVER` snapping,
   and `step*`/`walk*` pixel stepping, verified by `tests/probes_diff/pixelmove/` and
   `tests/probes_diff/pixelmode/`.
9. **Reboot refcount teardown fix (`b271017`):** Cleared thread-local `ACTIVE_COUNTS`
   via `refcount::deactivate_if` in `Drop for WorldState` to prevent a use-after-free
   across in-process `world.Reboot()`.

Validation (release, `2bccd10`): `cargo build --release` passes with zero warnings;
release unit tests **441 PASS, 0 FAIL, 4 ignored**; differential suite **2701 PASS,
0 FAIL, 63 N/A** (2764 checks, `-ReuseOracle`, including `jsonencode` 11/11, `pixelmove`
12/12, `pixelmode` 3/3); OpenDream corpus **476 PASS, 0 FAIL, 1 NA_ORACLE, 47 SKIP_COMPILE,
169 SKIP_FLAG**; hidden stock DreamSeeker `check_reboot.py` passes on both `dd` and
`rustdream` (`[[22, 21]]` handshake wire lengths); guarded `/tg/station` Runtime Station
(`tgstation.low_memory.dmb`) boot reaches MC init at **tick 466 / 54.064 s**
(`Initializations complete within 48.4 seconds!`, `ERROR-SITES total=0 distinct=0`, 1
expected 32-bit `dreamluau.dll` native warning). GitHub Actions CI (`native.yml`) passes
on both `windows-2022` and `ubuntu-24.04` (including live Linux `x86_64` `libbyond.so`
`memfd_create`/`dlopen`/`Byond_GetVersion` stub execution; `aarch64` ELF64 is verified
structurally via unit tests). Full-map station boot was not separately re-run.

## json_decode parity, live /list row packing, and transfer hardening, 2026-12-06

Completed native BYOND 516.1667 `json_decode` parity (`a505877`: comment flags,
`0x01..=0x20` whitespace, 20-level nesting bound, trailing commas, permissive
unquoted/raw keys and numeric-key formatting, `__number__` strict-mode behavior,
C99 `0x`/`0X` hex floats, invalid keyword checks, and 30-byte UTF-8 error offsets/snippets)
verified with `tests/probes_diff/jsondecode/`. Packed live `/list` vector rows
behind stable list IDs via sparse/direct pages (`ae02fb7`: `src/runtime/list_rows.rs`,
complementing `AssocRows`, zero row storage for empty or destroyed lists). Hardened
resource transfers and socket accounting (`2eb141e`: slice-by-4 `res_id`, `crc32fast`,
zero-copy `BundleStream` preserving resource `kind`, `--net-max-active-transfers` with
deferred `waiting_offers`, `--net-transfer-timeout-secs` with `write_end` progress
refresh and 4 KiB/s transit allowance, duplicate-pull suppression,
`pushed_transfer_bytes` charged against `--net-max-out-bytes`, `--net-max-ids-per-message`
request truncation, per-frame arrival timestamps in `FrameReader`/`C2sFrameReader`, and
`out_written`-anchored `PendingLatency` completion).

Validation (release): `cargo build --release` passes with zero warnings; release unit
tests **414 PASS, 0 FAIL, 4 ignored**; differential suite **2675 PASS, 0 FAIL, 63 N/A**
(2738 checks, `-ReuseOracle`); OpenDream corpus **476 PASS, 1 NA_ORACLE, 47 SKIP_COMPILE,
169 SKIP_FLAG** (0 mismatches); hidden stock DreamSeeker `check_reboot.py` passes on both
`dd` and `rustdream` (`[[22, 21]]` handshake wire lengths). The guarded `/tg/station`
Runtime Station (`tgstation.low_memory.dmb`) boot reaches MC init at **tick 397 /
56.896 s** (`master_ready` RSS **1,544,220,672 bytes** (~1.44 GiB), `378,307` live
list rows vs `1,029,153` list IDs, `ERROR-SITES total=0 distinct=0`, `SERVE: 1 errors
captured over 398 ticks`, no lingering processes). Full-map station boot was not
separately re-run in this batch.

## Retention and immutable-buffer sharing, 2026-12-05

Removed infinite-animation steps now release endpoint holds after the existing
3.5-world-time-unit removal grace; active infinite steps remain retained.
Suspended frames share owned frozen bytecode snapshots through a weak compiled-code
index. Dynamic string pools, intern keys and borrowed text share immutable buffers
without changing public IDs or raw-byte acceptance. See [retention fixes](RETENTION-FIXES.md).

Validation: release units **394 PASS, 4 ignored**; focused animation tests **9 PASS**;
final release build passes; differential **2654 PASS, 0 FAIL, 63 N/A** (2717 checks).
Hidden stock DreamSeeker animation comparisons pass on DD and RustDream.
The guarded full-station boot reaches MC at **tick 2327 / 334.099 s**, exits normally
after **2332 ticks**, and reports one blocked-shell error, zero reagent errors.
Sampled peak RSS: **2,728,816,640 bytes (2.54 GiB)**; master-ready RSS:
**2,515,697,664 bytes**. This is functional validation, not a controlled performance
comparison or evidence of an hours-long memory plateau. No test server remains.
Dense historical storage, unique string/appearance reclamation and resource-transfer
byte/work budgeting remain open.

## Receive-capacity recovery, 2026-12-05

PR #11 review identified a shared-cap deadlock: incomplete frames could consume
all receive room, preventing completion and EOF detection. The pressure policy
now closes one incomplete holder only when all buffered holders are incomplete;
non-active links are preferred. Regression checks cover recovery for another
client and non-eviction of complete frames. Release network suite: **232 PASS**.


## Fork network hardening extraction, 2026-12-05

The synthetic parser corpus from `voidcrew-engine` `0774984` exposed a real
upstream UTF-8 slicing panic in byte-oriented client word matching. The helpers
now use byte slices. Admission tracking, early frame-size checks, per-poll receive
budgets and bounded outbound queues have been adapted to upstream's server;
undispatched traffic retains FIFO order, including across EOF. Output overflow
ends only the affected link instead of silently dropping live UI frames.
The existing private DD certification bridge remains in use.

Release network tests: **230 PASS, 0 FAIL** (`cargo test --release --locked net::
-- --test-threads=1`). `cargo build --release --locked` and the final
`cargo check --release --locked` pass. Hidden stock DreamSeeker signed-account
checks (`python tests/live/check_reboot.py --certify`) pass on both DD and
RustDream: two handshakes on one socket, relogin, fresh mob and retained identity.
The DM differential and OpenDream corpora were not rerun for this network-only batch.

The full-station headless check reached MC at **tick 3309 / 458.842 s**, with
**3314 ticks** in the final serve summary. It logged **11 events / 3 messages**:
five profiling warnings, five sendmaps profiling warnings and one blocked-shell
error. These are the same message classes as the earlier 9-event reference;
the frequency of profiling warnings differs. Invalid-reagent events: **0**.
Sampled peak RSS: **2,620,538,880 bytes (2.44 GiB)**; master-ready RSS:
**2,589,007,872 bytes**. This is functional validation, not a controlled
performance comparison. No test server or client remains running.

```powershell
python tools/scripts/machine_slot.py tgboot -- python -B tools/scripts/watch_boot.py --every 20 --max-sec 660 --logs C:/Temp/rustdream-network-port-headless -- --until-mc 6000 --serve 4 --boot-max-rss-mib 4096 --boot-wall-limit 600
```

[Network policy and remaining protections](NETWORK-LIMITS.md) documents the
operator caps and their scope. [Fork review](FORK-PORT-REVIEW.md) records why the
profiler, crash reporter, storage and reclamation modules require separate ports.
`world.Profile()` remains unimplemented: the fork's timing and reset semantics
need correction before adoption. Sparse arenas and dynamic string-ID reuse were
not imported in this batch.

## Ordinary tile walk_to, 2026-12-04

`walk_to()` now uses a separate rectangle search on each due walker step.
It uses native gap and view rules, seeded direction ordering, and an adaptive
budget with a closest-explored fallback. It does not use or change the legacy
`step_to()` search. `python tests/tools/check_walk_selection.py --path-only`
compares tile positions, directions, Move calls and refcounts to DreamDaemon
516.1667 through the real compiled DM entry point. Pixel motion, custom speed
and overhanging collision bounds remain outside verified coverage.

## Tile away/random walking, 2026-12-04

`walk_away()` and `walk_rand()` now schedule normal tile movement instead of
doing nothing. Away selection enforces the converted signed distance limit,
uses the configured view radius plus one for zero/negative inputs, and checks
mutable density before trying rotated alternatives. Random selection preserves
success/failure state, obstacle-adjacency preference and native draw order.
In-place callback replacement and cancel/restart have distinct state-update
behavior, matching DD. Movements still run ordinary DM Move overrides/hooks.

The engine selection generator uses CRT rand separately from modern DM's
Mersenne Twister. A test-only call_ext library seeds the host CRT after native
first-use initialization, allowing exact path comparisons without any runtime
fixture special cases. `python tests/tools/check_walk_selection.py` passes
**24/24** fresh seeded DD cases, including three seeds, same-position targets,
cross-z movement, mutable density, blocked/refused attempts, invalid facing,
off-map recovery and callback replacement. `--small-world`, `--view 1` and
`--view 19x3` each pass an additional default-distance boundary case (**27 total**).
DM random-stream isolation and independent reference-count auditing also pass.

This covers ordinary tile bounds. Pixel/vector movement, overhanging collision
bounds and backlog interruption remain incomplete. Pre-500 shared engine/DM CRT
state is not modeled.

## Client walking cancellation boundary, 2026-12-04

Automatic walking is cancelled in the default `client.Move`, before its movement
attempt, rather than before dispatching client direction/Move overrides. Overrides
that omit their parent therefore preserve the walk, as native DD does.

`python tools/scripts/machine_slot.py live -- python tests/live/check_walk_cancel.py`
passes **8/8 fresh DD comparisons**, including a real hidden-client direction key,
refusing direction/Move overrides, parent calls and a failed null-destination move.
Default `client.Center` now returns null and cancels its call's usr rather than
unconditionally cancelling client.mob. A direct no-usr call and a mob verb call
cover that distinction. Both test clients and servers are closed by the checker.


## Target-following automatic walking, 2026-12-04

Legacy tile `walk_towards()` now follows the target's containing turf, using x/y
even across z levels. Reaching the target, an off-map target or an area target
pauses the walk; moving the target can resume it. Invalid target types are dropped
on the next due pass. Target values are strong, audited owners and are released
on replacement/cancellation. The interpreter retains its popped operands in the
same scratch slots as native DD, independently of walker ownership. Lag conversion
uses the native f32 reciprocal multiplication before the bounded integer cast.

Focused release validation: `python tests/tools/check_walking.py` **48/48 PASS**
against fresh DD output, with no refcount-audit mismatches. The 15 added cases cover
obj/mob/turf/area targets, cross-z and nested targets, pause/resume, blocking,
invalid/deleted targets, cross-mode replacement and target lifetime. The previous
33 directional cases are included. The broad differential suite was not repeated
for this batch; its recovered prior result is **2637 PASS, 0 FAIL, 63 N/A**.

## Directional automatic walking, 2026-12-04

Scalar-direction `walk()` now schedules legacy tile movement before ready sleeping
procs, rather than doing nothing. Walkers retain their movers through maintained
reference counts and the independent root audit. Cancellation, explicit deletion
and manual client movement release the walker. Replacement preserves elapsed
countdown time; blocked moves keep retrying. DM Move overrides run as engine
entries with mob `usr = src` and obj `usr = 0`, without a synthetic caller reference.

`python tests/tools/check_walking.py` freshly compiles one fixture and compares
**33 cases** against native DD: tick_lag 0.5/1/2, fractional/negative/zero lag,
replacement before/at/past the new interval, zero-lag replacement, mutation inside
Move, blocking, deletion, sleeping and failing Move overrides, mob/obj call context,
callback refcount values, retained mover lifetime and freed-slot reuse order. The
RustDream runs also enable the independent refcount audit and reject mismatches.

Release validation: **363 unit tests PASS, 4 ignored**; full differential suite
**checks=2700 PASS=2637 FAIL=0 N-A=63 OTHER=0**; focused walking comparison
**33/33 PASS**, with no refcount-audit mismatches.

This closes scalar directional tile walking only. Target/path/random walkers,
vector and pixel-speed movement, backlog interruption and tick_lag changes during
an existing walk still need coverage. Manual client cancellation follows the
source-backed input path but is not part of this headless fixture.

## Reboot and BYOND file exchange, 2026-12-04

The built-in `world.Reboot()` reloads the DMB in the same process, retaining the
listener and connected DreamSeeker TCP sockets. Recycled clients receive the
empty `0x001e` message, negotiate a new transport key and run client.New against
the fresh VM. Native DD comparisons cover override parent-call return order,
repeated requests, an override that omits the parent, world.OpenPort after load,
and sleeping world.Del. Shutdown waits up to 30 seconds for Del; reboot waits
for completion instead (a 40-second Del matches DD).

The hidden stock-client regression passes in guest mode and with DD-backed
certification. It checks one TCP connection carrying both handshakes, preserved
account identity, fresh mob creation, and world/client deletion order. The
private verifier gets an initial-format hello with its sequence aligned to the
recycled public link; genuine hub challenge and post-rekey proof remain required.

Direct `world.Export("byond://host:port?query", file)` and `world.Import()`
exchange native server hellos, keyed Topics and attachment pulls. All four
DD/RustDream sender/receiver combinations match for text, number and null replies,
timer progress, 1.1 MB multipart files, compressed content, empty files and named
savefiles. Import context lasts for the initial Topic invocation and can be
consumed once; it is absent after an unrelated sleep.

This is focused interoperability coverage. BYOND persistent exports, explicit
Clients metadata, Hub resolution and optional world-key identity remain missing.
Import cache hits deliberately complete instead of reproducing the observed DD
cached-callback stall; immediate nonpersistent DD calls can also return stale
results, so independent wire cases are separated by a tick. Unnamed native
savefile Export stalled in the fixture and remains unverified. Transfer limits
are documented in NETWORK-TODO.md. Native-extension handles/background jobs and
active server file transfers across reboot need further lifecycle validation.

Combined release validation: **363 unit tests PASS, 4 ignored**; differential
**checks=2700 PASS=2637 FAIL=0 N-A=63 OTHER=0**. The full-station functional run
reached MC at **tick 3373 / 468.095 seconds**, completed through tick **3378**,
and recorded nine known events (eight profiler warnings and one blocked-shell
error), with zero invalid-reagent events. Sampled peak RSS was
**2,790,604,800 bytes (2.60 GiB)**; master_ready RSS was 2,594,926,592 bytes.
Compilation and other checks ran concurrently, so this is not a boot benchmark.
The boot used a snapshot of the combined release before the subsequent
CLI-only sequence-driver and buffered-reader follow-ups. The final build,
unit and differential checks include those changes.

PR review found a valid reboot-boundary framing bug: constructing a fresh
client discarded partial input already read from the retained TCP connection.
Recycling now keeps the complete reader, including its cursor and unread tail.
A regression splits an encrypted keepalive at all six byte boundaries across
reboot and verifies the completed reply; signed-in stock-client reboot passes.

Shared checks:

```powershell
python -B -I tests/tools/check_reboot.py
python -B -I tests/tools/check_reboot.py --repeat
python -B -I tests/tools/check_reboot.py --no-parent
python -B -I tests/tools/check_reboot.py --long-del
python -B -I tests/tools/check_reboot.py --long-shutdown
python tools/scripts/machine_slot.py live -- python -B -I tests/live/check_reboot.py --certify
python -B -I tests/tools/check_byond_export.py
```

The asynchronous byondapi sequence driver now waits for completion under the
same ten-second ceiling as the native DM fixture, rather than reading after four
synthetic ticks. T46 waits for both thread/callback log entries, and T47 adds a deliberately
delayed worker. Existing expected values and error classifications are unchanged.

## Generic BYOND networking and managed startup, 2026-12-04

`world.OpenPort()` now controls the actual listener, including calls from
startup procs and overrides using `..()`. Initial binding happens before
global initialization and world.New, including ephemeral port allocation.
Closing or replacing the listener preserves existing client connections.
Native comparisons cover port conversions, unchanged ports, close/reopen,
and the native close-before-bind behavior on a failed replacement.

HTTP `world.Export()` GET is no longer restricted to a TGS bridge URL.
Response keys now participate in ordinary list length/iteration. Header case,
duplicate suffixes, hash-map iteration/resize order, STATUS/CONTENT collisions,
Windows status formatting, empty and partial bodies, malformed headers and
connection resets match the live DreamDaemon fixture. A spawned timer runs
while the request waits. This is bounded GET coverage, not complete Export;
see [scope and remaining work](TGS-LINUX.md#remaining-generic-byond-work).

Release build and unit tests pass: **361 PASS, 4 ignored**. Differential:
**checks=2699 PASS=2636 FAIL=0 N-A=63 OTHER=0**. The generic HTTP fixture
passes all 11 cases. OpenPort's direct/override comparisons, launch-parameter
checks, and four upstream-source TGS DMAPI validation/startup cases pass.
Hidden DreamSeeker client/New cases a/c/g pass. Fresh environment-configured
DD certification passes two signed-in desktop logins and an unsigned guest.

The final full-station headless check reached MC at **tick 3069 / 421.317 s**,
completed the four post-MC ticks through **3074**, and left no test processes.
It recorded **9 events / 3 messages**: four profiling warnings, four sendmaps
profiling warnings and one existing blocked-shell error; invalid-reagent events
were **0**. Sampled peak RSS was **2,787,938,304 bytes (2.60 GiB)**; master_ready
RSS was **2,590,089,216 bytes (2.41 GiB)**. Command:

```powershell
python tools/scripts/machine_slot.py tgboot -- python -B tools/scripts/watch_boot.py --every 20 --max-sec 660 --logs "$env:TEMP/rustdream-tgs-dmapi-headless" -- --until-mc 6000 --serve 4 --boot-max-rss-mib 4096 --boot-wall-limit 600
```

This is functional validation, not a controlled timing comparison. An earlier
listening-mode run printed the game's initialization-complete line, then was
incorrectly stopped as stalled because that mode emits no headless MC summary.
The watcher now rejects that combination before launch; listening checks must
select `--until-init-complete`. Seven watcher-completion and three stall-monitor
checks pass. Native release build/tests passed on both Ubuntu and Windows in
[Actions run 47203479316](https://github.com/RandomDudeFromTheRim/RustDream/actions/runs/47203479316).

The real TGS DMAPI source is compiled from the sibling checkout, not vendored.
Validation-only startup terminates the world; normal Startup/Prime and
authenticated health Topic succeed. This does not validate a full TGS host
deployment, watchdog/deployment swaps or native reboot/reconnect.

Three substantial generic gaps remain: default world.Reboot reload/reconnect,
outbound byond:// Export with Import/file transfer, and public Hub publishing
with session-lifetime DD links/player reporting. DD account certification
works locally; independent WAN, Steam/web and cached-only paths remain
unverified or unsupported.

## Large-world collection enabled; DD account certification, 2026-12-03

Large-world zero-count payload reclamation is now enabled by default.
`RUSTYOND_REFCOUNT_COLLAPSE=0` remains a diagnostic opt-out above 200,000 slots;
the independent guard/report modes remain available. IDs and reserved tables
still keep their historical high-water storage: this does not prove bounded
memory across hours-long rounds or eliminate every retention policy.

The full-game validation completed MC at **tick 3302 / 455.365 seconds** and
exited normally after tick 3307. **140/140 audited subsystems initialized**;
reagent errors were **0**. Its nine events were eight profiler warnings across
two fingerprints plus the existing blocked-shell error. Twenty-five subsystem
fire entries occurred in the post-MC window, last at tick 3305. At master_ready,
RSS was **2,592,542,720 bytes (2.41 GiB)** and private commit 2,884,444,160 bytes.
The last detailed memory sample recorded 264,177 dead objects, 2,375,693 dead
lists and zero queued/deferred/pending releases or native-retain records.
Validation used the intentional 4096 MiB / 600-second override; it did not raise
the ordinary guard defaults. Collection adds substantial root-scan work: this
is a correctness/memory milestone, not a boot-speed improvement.

The combined release passes **357 unit tests, 4 ignored**, and differential
**checks=2699 PASS=2636 FAIL=0 N-A=63 OTHER=0**. All 24 new ownership checks are in
the ordinary harness, including the five large-world cases. Eight offline
large-world modes, three post-boot modes (default/enabled/guarded), seven bounded
root-report modes and three watchdog tests pass. The combined default-mode
Runtime Station boot also completes: MC tick 560 / 77.626 seconds, normal exit.
The earlier release-boundary OpenDream run remains 476 PASS, NA_ORACLE=1,
SKIP_COMPILE=47, SKIP_FLAG=169.

Account certification is implemented in commit 815a752. `--dd-auth` uses a
dedicated private native DD oracle, requires a live hub challenge and a
post-rekey proof from the same public client socket before VM login. Stock
DreamSeeker integration passes two signed-in logins/reconnects plus an unsigned
guest on the same server. Without a verifier, claimed names remain unverified
Guest identities. The VM receives the original TCP peer and trusted native
key/CID/membership metadata. See [setup](../tools/dd_auth/README.md).
An independent WAN peer, Steam/web clients and cached-only certification remain
unverified/unsupported; local integration is not a WAN acceptance claim.

## Container release and indexed roots, 2026-12-03

Pop and proc exit now release values before the caller continues, including above
200,000 slots. ListGet/ListSet use native A/B ownership; reentrant indexed writes
retain their RHS through world.Error. Ordinary association keys borrow the vector
entry. Native alist-destruction and failed-index retains are recorded explicitly.
Nested list destruction is synchronous and depth first, preserving unreleased
siblings through Del callbacks. Native list calls settle their released values
before returning. mob.group aliases retain their mob and invalidate on deletion.

Iterator snapshots share immutable storage and a lazily built membership index.
A weak reverse view index handles alias normalization at query time. This removes
the per-query full scan of large map iterators without freezing view ownership.

Release build PASS; release units **352 PASS, 4 ignored**. Differential:
**checks=2694 PASS=2631 FAIL=0 N-A=63 OTHER=0**. OpenDream **476 PASS**,
NA_ORACLE=1, SKIP_COMPILE=47, SKIP_FLAG=169. The 19 new ordinary-world ownership
checks are promoted; five opt-in largeexit checks also match fresh DD oracles.
Six offline large-world modes, two post-boot modes and seven root-report modes
pass, including zero pending release work and cleaned visual-view registries.

The collection-enabled full-game validation used the same target/flags as the
previous gated reference, with a 300-second wall guard. It advanced to tick 2202
and reached area LateInitialize/power propagation, then exited with the expected
wall-guard code 75 after 306 seconds. RSS was about 1.93 GiB at the guard, with
12 planes / 780,300 cells. Four runtime lines are existing profiler warnings;
this is not MC completion. Native-root time fell from the earlier 71 us/query
sample to 3 us/query in this run; ordinary root scans averaged 8 us/query.
These are diagnostic runs with differing generated content, not a controlled
performance comparison.

The next audit run kept the 600-second wall ceiling but reached its configured
3000-tick MC limit after 422 seconds: **135/136 entered subsystems initialized**,
with air.setup_allturfs suspended in stoplag. Source confirms CHECK_TICK yields
inside its finite turf setup/comparison loops. It ended with ten events across
two profiler-warning fingerprints, no reagent errors, RSS **2.35 GiB**, 247,095
dead objects and 2,079,772 dead lists at the last memory sample. Pending releases,
deferred candidates and recorded native retains were all zero there. This is
not MC completion. The next watched run keeps the same 600-second wall ceiling
and gives the conditional MC driver a 10,000-tick timeout; collection remains
opt-in until it completes. Authentication is proceeding in parallel as requested.

## Visual-view ownership and bounded post-boot collection, 2026-12-03

Direct overlays/underlays/verbs/vis views retain their owner without turning the
owner's builtin cache link into a self-reference. User fields/list aliases still
own the same value. Overlay replacement preserves live aliases; completed owner
deletion releases backings, pins and identity registries. The pinned temporary
overlay conversion list is removed. Filters remain independently owned.

The promoted viewroots pack has **20 PASS, one matching runtime error**. Full
release build PASS; units **349 PASS, 4 ignored**. Differential:
**checks=2675 PASS=2612 FAIL=0 N-A=63 OTHER=0**. OpenDream **476 PASS**,
NA_ORACLE=1, SKIP_COMPILE=47, SKIP_FLAG=169. The harness now keys alternate probe
trees correctly, discovers missing labels correctly, and avoids other probes'
temporary-directory races during source enumeration.

Six offline large-world modes pass, including visual alias release. Enabled and
guarded collection preserve five view-only owners until their aliases end, then
reclaim 261 visual objects and all 1,305 view entries. The bounded boot fixture
loads >210,000 slots during world.New, returns, and exercises collection at tick 1;
both modes finish tick 4 with zero pins/view-owner entries. These are synthetic
headless checks with no listener; production and hours-long stability are not
established. The large-world default gate remains unchanged pending validation.

Mapped step now has **3/7** comparisons passing: the original three target-taking
cases pass; plain/random steps and the added named-local step/direct-Move cases
reinsert a Cross-detached mover here when DD leaves it detached. This is
over-retention, rather than a current premature-destruction failure. A source
review distinguishes native guarded unblocked movement from blocked-slide paths;
a blanket old-location check would regress the existing three-tile-map fixture.
See [VIEW-ROOTS.md](VIEW-ROOTS.md) and [the audit](MEMORY-ROOT-AUDIT.md).

## Error, caller-stack and immediate-spawn owners, 2026-12-03

world.Error runs while the failing frame and A/B are still owned, with the original
exception holder separate from its handler argument copy. Its usr is preserved;
errors are delivered once. Caller operand prefixes are published across bytecode
callbacks and reentrant writes, and discarded stacks are released on exit.
Immediate spawn keeps the parent's independent roots alive while the child runs
and settles the completed child's roots. Eight new live errorroots checks pass.

Release build PASS; full units **348 PASS, 4 ignored**. Differential:
**checks=2654 PASS=2592 FAIL=0 N-A=62 OTHER=0**. OpenDream **476 PASS**,
NA_ORACLE=1, SKIP_COMPILE=47, SKIP_FLAG=169. Offline report and large-world checks
pass; no production server was started.

Default large-world reclamation remains gated for a confirmed reason: the new
pending viewroots pack passes **1/6**. Five direct obj visual views lose their
owner early here; DD retains it. Filters correctly own a separate record and
must not be normalized the same way. [VIEW-ROOTS.md](VIEW-ROOTS.md) specifies the
required separation of public owning aliases from internal backing/cache links.
The separate mapped step pack remains **3/5**, with matching entry count 4.

## Invocation/allocation root fixes, 2026-12-03

Interpreter scratch A/B now have separate invocation-owned cells, counted and
visited across nested DM calls, without copying them into sleeping frames.
Reviewed variable, movement and arithmetic paths transfer/replace the slots;
same-frame catch preserves B and clears A. First-sleep and re-sleep boundaries
now settle released temporary owners. The trace.aug_rhs approximation is removed.
New allocation and pending constructor-argument references are rooted during
initializers, then transferred to their result/frame owners.

Ten scratch and three allocation checks match fresh DD oracles. The mapped step
fixture now matches callback count 4 in all five cases, with three complete checks
passing; step/rand post-callback lifetime still differs. An unconditional Move
location check was disproved and rejected. The separate direct-Move probe is 3/3;
`2de0572` prevents a hook-deleted mover from being reinserted into contents.

Release build PASS; full units **348 PASS, 4 ignored**. Differential:
**checks=2646 PASS=2584 FAIL=0 N-A=62 OTHER=0**. OpenDream **476 PASS**,
NA_ORACLE=1, SKIP_COMPILE=47, SKIP_FLAG=169. Seven report-mode checks pass.

The new offline large-world check passes disabled/enabled/guarded modes above
210,000 list slots: enabled collection frees 256 objects, 260 lists, 256 assoc
entries, 4,196,352 list-storage bytes and 24,576 field bytes, preserving an object
held only through vars. Dense ID tables keep their high-water mark. No production
server was started and no hours-long memory claim is made. Collection remains
gated pending remaining writer/view ownership and world.Error lifetime work.
See [the memory audit](MEMORY-ROOT-AUDIT.md).

## Native callback/cache ownership and datum destruction

`396a095` retains synchronous atom-builtin arguments across reentrant DM calls.
Frame cache and cache-key values are now consistently counted owning roots,
including while sleeping. Replacing a bytecode-selected cache releases its old
owner before accessing the final member; operand-stack and assignment values stay
protected if that release runs user Del. Seven new `cacheroots` checks match DD.

This exposed an independent destruction error: datum Del overrides that omit
their parent retain their fields in native BYOND. RustDream now leaves those
owning fields intact, tracks the persistent native deletion bias, suppresses
repeated automatic dispatch and permits later explicit parent cleanup. Six new
`delownership` checks and the three callback-argument checks match live DD.

Release build: PASS. Full release units: **346 PASS, 0 FAIL, 4 ignored**.
Full differential: **checks=2630 PASS=2568 FAIL=0 N-A=62 OTHER=0**.
OpenDream: **PASS=476, NA_ORACLE=1, SKIP_COMPILE=47, SKIP_FLAG=169**.
The seven offline root-report modes also pass. No production server was started.

The separate pending `steproots` fixture remains **0/5**. Builtin argv ownership
fixes survival inside Cross and increases its observed count from 2 to 3; DD's
count is 4. Missing invocation-local scratch Values A/B and their distinct
post-call lifetimes remain the confirmed next fix. Cache ownership does not
replace those slots. Large-world collection remains gated; hours-long memory
stability is not established. See [the audit](MEMORY-ROOT-AUDIT.md) and
[reviewed native lifetime rules](INTERPRETER-ROOTS.md).

## Contents owner lifetime and root-scan safety, 2026-12-02

`867e332` replaces per-read movable/turf contents snapshots with weakly cached
live views. Held obj/mob views retain their owner, even when empty, using the
owner-normalized counter/root machinery shared with vars views. Independent view
caches coexist without a counted self-cycle; completed owner destruction kills
their backings and invalidates tested aliases. Turf views retain map lifetime.

The new mapped `contentsroots` fixture matches DD on 28 checks: lifetime/release,
counts, cached identity, live moves, Copy, list methods and compound operations,
obj-before-mob ordering, invalid reads/writes, deletion and native Splice's
double-range quirk. Returning the native live view also removes the old allocation
of one snapshot list per contents read. No production RSS reduction is claimed.

`6bc9f62` makes ordinary root visitors and optional reachability guards report
incomplete scans instead of panicking or silently skipping borrowed stores.
Candidate batches are deferred when either ordinary or native enumeration is
incomplete. The maintained-counter/heap safe-point contracts still apply.

Release build: PASS. Full release units: 342 PASS, 4 ignored. Differential:
checks=2614 PASS=2552 FAIL=0 N-A=62 OTHER=0. Focused native checks: 79/79.
OpenDream: PASS=476, NA_ORACLE=1, SKIP_COMPILE=47, SKIP_FLAG=169.
No production server was started.

The memory audit remains active. Remaining special-view ownership, transient
engine-held values, a bounded non-deleting candidate report and stable-ID table
storage still need work. Large-world collection remains gated; these changes do
not establish bounded hours-long memory use. See [the audit](MEMORY-ROOT-AUDIT.md).

## Managed vars-view lifetime fixed, 2026-12-02

`98072fd` resolves the confirmed datum vars-view mismatch and covers obj/image
owners too. Owning view edges and root/query keys normalize to the owner; identity
is cached weakly instead of creating a counted self-cycle. Owner destruction drops
the backing and indexes. Explicit deletion invalidates held aliases in locals,
fields and indexed ordinary-list reads. Bad `del(view)` raises `bad del` without
deleting the owner or other aliases. Completing a resumed root now settles its
released values after continuation cleanup; queued engine results are protected.

The new `varsroots` differential fixture is 11/11 against fresh DD oracles,
including lifetime/release, the native counter sequence, heap/global aliases,
cache identity, explicit deletion, contained objects and sleep/resume. The old
standalone mismatch fixture now matches all its covered vars observations. Its
database check also returns from the creator frame and observes the wrapper by a
weak textual ref; both engines keep the query usable and wrapper observable in
that sequence. This does not certify every database Close/destruction path.

`5af104e` adds dense field-vector allocation/spare-capacity and view-index capacity
accounting. A unit regression distinguishes clearing fields from freeing storage.
The JSON metrics were exercised in a copied tiny fixture for one headless tick,
without writing into oracle caches or starting a production server.

Release build and 340 unit tests PASS, 4 ignored. Full owner-fix differential:
checks=2586 PASS=2524 FAIL=0 N-A=62 OTHER=0. OpenDream: PASS=476, NA_ORACLE=1,
SKIP_COMPILE=47, SKIP_FLAG=169. Synthetic hidden-client input smoke records four
complete command timelines. The additional metrics are diagnostic-only.

The [ownership audit](MEMORY-ROOT-AUDIT.md) and goal remain active. Other special
view families, transient network-local transfers, native resource lifetimes and
the non-deleting candidate report still need work. Large-world collection remains
gated; this is not a claim that hours-long growth or the 3+ GiB baseline is solved.

## Engine-root audit and first safety fixes, 2026-12-02

[Memory root audit](MEMORY-ROOT-AUDIT.md) inventories owners, release boundaries,
evidence and the conditions required before enabling large-world collection.
The audit goal is active; ownership completeness has not been proved.

Three logical fixes are committed: dead pinned-list metadata and excess set
capacity are released (`1a05dd3`); savefile alias caches are protected and incomplete
native scans defer collection (`238c574`); scoped native roots protect engine-hook
result batches and resumed caller operand stacks (`d4016fb`). The 30,000-list unit
regression retains one live pin with bounded pin-set capacity; monotonic list table
slots still remain. This is not a GiB reduction claim.

Source review and a standalone DD comparison confirm a major remaining mismatch:
a retained datum `.vars` view keeps its owner alive in DD, but the runtime deletes
the owner early. `tests/dd_worlds/root_views` records this outside the passing
differential catalogue. A counted backlink would create a cycle with today's
counted owner memo; view ownership and weak caching need a coordinated model fix.
The default large-world collapse gate and stable-ID policy are unchanged.

Release unit tests: 338 PASS, 4 ignored. Fresh focused lifetime checks: 40/40.
Full differential: checks=2575 PASS=2513 FAIL=0 N-A=62 OTHER=0. OpenDream: PASS=476,
NA_ORACLE=1 SKIP_COMPILE=47 SKIP_FLAG=169. Synthetic hidden-client input smoke:
four complete command timelines. Merged portability changes pass release checking.
No production server was started; these are not hours-long memory-stability results.

## JSON comment flags and oracle error attribution, 2026-12-01

`ef3856b` implements comment handling for both JSON decoder opcodes: omitted flags
use 2, explicit zero disables comments, and `JSON_STRICT` does not implicitly enable
comments. Line/block markers inside quoted strings remain text; comments separate
tokens rather than joining them. Unconsumed top-level data returns null. Native
rules were reviewed at `0x10135cd0`, `0x10152841`, `0x10177150` and `0x10158d10`
in the separate source workspace, then checked against fresh DD oracles.

The new `jsoncomments` fixture has 10 matching values and 5 matching runtime-error
cases. Native unterminated-block scanning can read beyond the input terminator;
its error suffix is not stable input-derived data. The fixture checks the caught
error class prefix and requires both engines to error for unhandled cases. The
runtime reports the malformed comment safely rather than copying the invalid read.
Permissive keys/strings, extended numbers and the native recursion bound remain
open; this is not a claim that the whole JSON gap is closed.

`e63e8e1` fixes a harness error exposed by the fixture: multiline native exception
messages were not attributed to their procs. The helper now preserves and escapes
them for TSV output; a server-free regression checks attribution and LF/CRLF.
The apparent strict-mode null result was a missed native error, not VM behavior.

Release validation: build PASS; unit tests 335 PASS, 4 ignored; full cached-native
differential checks=2573 PASS=2511 FAIL=0 N-A=62 OTHER=0. OpenDream remains PASS=476,
NA_ORACLE=1 SKIP_COMPILE=47 SKIP_FLAG=169. The focused JSON probe used fresh native
oracles. No existing expectations were relaxed. No production server was started.

## Animation timing fixed; station errors reduced, 2026-12-01

`2e2c884` publishes image animations after between-tick commands, before the saved
world clock advances. Atom animations remain queued for the normal map pass.
Commands without dirty image animations skip the new publication work. Native
behavior was reviewed at `0x10218870`, `0x101dffe0` and `0x10228da0` in the separate
source workspace. No native implementation was copied. The final release passes
all seven animation-sequence checks against DD's seven; the former outside-tick
image-delay mismatch is resolved. Release unit tests: 335 PASS, 4 ignored. Cached
differential: checks=2558 PASS=2501 FAIL=0 N-A=57 OTHER=0. Expectations unchanged.

The earlier 260 station errors were dominated by missing native functionality:
the TG checkout had only the 32-bit rust-g DLL. Its hash matches the declared
7.0.0 release. Installing the matching official 64-bit DLL in the game directory
(outside this runtime repository) removed the JSON, greyscale, sound, cave-generation
and asset cascades. No fallback values or game logic were patched.

Both engines ran the same separately compiled full-station fixture. DD reached
initialization completion after about 108 s of launcher observation (game-reported
86.1062 s), with no runtime errors logged. The final RustDream release reached the
completion marker after about 165 s (game-reported 157.3 s), sampled RSS peak
3,156 MiB and private bytes 3,457 MiB. The Rust run retained the explicit 4 GiB /
600-second guards. Concurrent validation and native-generated caches make these
observations unsuitable as a controlled speed comparison.

RustDream emitted three remaining headers: two profiler warnings caused by the
unconditional null `world.Profile()` implementation, and one shell-safety rejection.
The shell case is expected: the runtime run used default safe mode, while the DD
launcher used `-trusted`. It attempted the game's initialization-toast shell helper;
shell execution was not enabled to suppress its warning. This is a configuration
difference, not evidence that shell rejection is incorrect.

Main promotion was explicitly authorized with the profiler API gap documented. Native source confirms
that it must return measured data, not fabricated empty reports. Exact CPU/overtime
and sendmaps collection rules need further implementation review. Existing exports
are accessible with `decomp.py get --no-annotate` despite Ghidra annotation ownership
restrictions; this does not block the merge. The profiler API is not claimed complete.
All owned validation servers and clients have been stopped.

## Full release validation after archive/list updates, 2026-12-01

Runtime revision `bf5ec24` builds in release. The complete release unit suite passes
335 tests, with 4 benchmarks ignored and no socket/server exclusions. Fresh DD
differential checks=2558 PASS=2501 FAIL=0 N-A=57 OTHER=0, including the updated
list-deletion, re-sleep and mapped-instance probes. OpenDream gives PASS=476,
NA_ORACLE=1 SKIP_COMPILE=47 SKIP_FLAG=169 against cached native oracles.
No expectations were relaxed.

Hidden-client layers and dynamic-area transfer match six 160,000-pixel scenes,
including the filter and area-binding wire assertions. Input instrumentation
records four complete receive-to-flush command timelines; this does not establish
round performance. Animation sequences remain DD 7/7 versus RustDream 6/7: the
previously recorded between-tick image clock mismatch is still current.

A separate full-station fixture compiled with zero errors/warnings from the local
TG checkout (`b3949ec3`, with existing local source edits preserved). Its normal
`tgstation.dmb` was not overwritten. Commands:

```powershell
python tools/scripts/build_tg.py --name validation
python tools/scripts/watch_boot.py --dmb ../tgstation/tgstation.validation.dmb --build release --until-init-complete --max-sec 600 --logs logs/validation-boot -- --listen 127.0.0.1:26391 --boot-max-rss-mib 4096 --boot-wall-limit 600
```

The game printed `Initializations complete within 154.2 seconds!`; watcher elapsed
time was about 163 seconds. The final progress sample was tick 1253 at 161.5 s.
Sampled peak RSS was 3,183 MiB and private bytes 3,492 MiB. The 4 GiB override was
deliberate for this full-map validation; default limits were not changed. Other
checks ran concurrently, so this is not a controlled benchmark or a comparison
against the upstream boot-time report. The watcher stopped its process after the
completion marker. All owned validation clients and servers were stopped.

The boot emitted 260 timestamped DM runtime headers. Largest header-site groups
were icon helpers, greyscale processing and cave generation (51 each), followed by
greyscale previews (20). These are site counts, not root-cause fingerprints, and
have not been classified against a matching native station boot. Initialization
completion does not imply error parity or a clean boot.

The old watcher incorrectly reported zero errors for these headers and rejected
listening-mode completion without the headless-only MC summary. Commit `8e07141`
fixes both validator issues without changing VM behavior. Six server-free tests in
`tests/tools/check_boot_watcher.py` cover the gates and error counter. The original
run's validator exited 2 despite the observed completion marker; its output is not
presented as a successful validator exit.

`README.md` now uses RustDream and the transferred private repository URL. Main
promotion remains deferred because the live animation mismatch and unclassified
station errors remain open. No hours-long memory-stability claim is made.

## Memory retention fixes and offline validation, 2026-12-01

Private icon-mutation results are reclaimed after committing their pixels to the
original slot; aliases and bytecode-visible results are preserved. A 10,000-mutation
test keeps two slots and 128 pixel bytes. Immutable resource decodes now use a
64 MiB retention budget (`RUSTYOND_ICON_CACHE_MIB`, 0 disables strong retention),
linked LRU recency and weak reuse of bases still owned by live values. Pixel
accounting deduplicates shared allocations and includes cache-only decoded bases.

Dead object/list IDs leave filter metadata caches. Retired animation pruning keeps
its allocation, and the disabled-reclamation path clears its zero queue in one
operation without changing counts or deferrals. `RUSTYOND_MEM_LOG` now samples at
15-second intervals and adds `[mem-detail]` storage/capacity, cache, reclamation-gate
and process-memory counters; see [Performance](PERFORMANCE.md).

Release validation without servers: 278 unit tests PASS, 4 benchmarks ignored,
57 socket/server tests filtered out. Offline differential checks=2556 PASS=2498
FAIL=1 N-A=57: the sole failure is `mapinstanceinit <oracle-cache> CACHE_MISS`,
not a compared-value mismatch. Its matching native oracle was unavailable and
DreamDaemon was not started. A further 64 icon checks PASS with the strong cache
disabled. `check_offline_guard.ps1` verifies that the missing-cache path rejects
before starting a process or deleting oracle output. No expectations were relaxed.

This is not evidence that hours-long growth is eliminated. Large-world reclamation
remains gated, returned icon values and dynamic text still need root-aware lifetime
work, and infinite-animation retirement needs exact ownership rules before release
deadlines change. No boot, live-client run or new native oracle was performed.

## Verb list arguments, 2026-11-29

TG's `Jump To Area` no longer needs game-code changes: rustyond now answers the
c2s `0x003f` VerbExpansion and c2s `0x0039` ListResolve frames with server-side
evaluation of the DMB argproc table. The VM returns the filtered area names and
resolves the picked name to the tag-0 area ref the final verb expects. The reply
goes back to the connection that asked, and the client keys remain display-only.
Live check: a stock DreamSeeker on rustyond showed the area picker for `Jump To
Area` and teleported to the selected area; wire logs showed both c2s/s2c round
trips and the final verb frame with no runtime errors.

Release checks: 315 unit tests PASS, 4 ignored; the four known-flaky `net::server`
socket tests failed. Cached differential: checks=2555 PASS=2496 FAIL=2 N-A=57;
both failures are the known-flaky `byondapi` T45/T46.

## Filters on overlay appearances, 2026-11-29

Immutable overlay/underlay appearances now serialize their filters through the same
encoder as live atoms and images. Previously only the live-object path wrote them,
so nested alpha-mask effects were published unmasked. The network accessor reads
the snapshot's filter values without allocating mutable DM list copies.

The generic live layers fixture includes a nested underlay with a runtime alpha-mask
icon. `tests/live/check_overlay_filters.py` checks the native and runtime wire records
for that named underlay, including the filter slots and declared mask resource.
Pixel checks pass before movement, after movement and after returning (160,000 map
pixels each). The live harness refreshes changed generated icon assets and rejects
blank/incomplete oracle scenes. Release checks: 312 unit tests PASS, 4 ignored;
full differential checks=2554 PASS=2497 FAIL=0 N-A=57, including the newly pulled
iteration/world-proc fixtures. OpenDream remains PASS=476 with no mismatches.
The saved pre-fix release fails the wire regression with an absent filter; the
rebuilt release passes. These are correctness checks, not a round-speed claim.

## Caller/text parity and command timing, 2026-11-28

All three recorded corpus mismatches are fixed without changing oracle expectations.
Caller inspection now follows invocation order rather than GC's address-sorted root
enumeration, including inherited constructors and resumed chains. Formatted strings
retain proper/improper controls, and those internal controls intern to the same value
as their compiled bytes. Unrelated invalid UTF-8 stays distinct. File/JSON presentation
continues to consume controls at its existing boundaries.

Release checks: 312 unit tests PASS, 4 benchmarks ignored; full differential
checks=2542 PASS=2485 FAIL=0 N-A=57; OpenDream PASS=476 with no mismatches,
NA_ORACLE=1 SKIP_COMPILE=47 SKIP_FLAG=169. New native cases cover constructor caller
identity, argument aliases through inherited caller chains, post-sleep caller identity,
proper/improper marker equality, conversion operators and datum versus atom gender.
The focused caller/text/SQLite run was 77/77 PASS.

`RUSTYOND_INPUT_LOG` adds bounded asynchronous per-command text timelines. The hidden
release input smoke recorded four complete receive-to-flush-boundary command lifecycles
with zero lost events. This validates instrumentation, not gameplay latency.
[Profiler instructions](PROFILER.md#per-command-text-timings) explain timestamps,
queue delays, first execution slices and the limits of the flush-boundary measurement.
Live round delay attribution awaits a user reproduction; no live speedup is claimed.


## Allocation reductions and parity inventory, 2026-11-28

Image visual fields now memoize their classification by existing string id, keeping
name aliases and invalid-id behavior intact without interning a new set of names.
Image deletion caches the loc id and uses hashed membership for duplicate suppression;
event traversal and update timing are unchanged. Refcount root sets now expose borrowed
iterators; their visitors only count/mark values and do not invoke DM or mutate counts.

Appearance materialization reuses an empty field buffer. Recursive overlay conversion
takes its own buffer; no appearance values or derived looks are cached. Three release
runs of 100,000 appearance reads measured median 329.29 ms before versus 305.90 ms after
(7.1% less wall time, including executable startup). Lookup-only microbenchmarks measured
image classification at 111.75 -> 46.88 ms for two million lookups and root enumeration
at 60.29 -> 38.46 ms for 100,000 traversals of 128 keyed mobs plus 128 pinned lists.
These are workload results, not a claim that live input latency is fixed.

Validation: 310 release unit tests PASS, 4 benchmarks ignored by default; both new
microbenchmarks pass explicitly. Full differential: checks=2535 PASS=2478 FAIL=0 N-A=57.
With collapse and refcount audit enabled, the focused run was 125 PASS, 0 FAIL, 5 N/A
and no refcount-audit mismatch lines. Final release TG smoke boot reached MC at tick
943 in 117.413 s with 0 runtime error lines and stopped itself. Boot time is validation,
not a controlled performance comparison.

The renewed OpenDream corpus has 473 PASS and three failures: caller(), and two
interpolation cases. The hidden-client animation runner also fails its continuation
and parallel checks while passing all three pixel checks. All these failures reproduce
on the saved pre-change release, with DD passing the live checks; they remain open,
not suppressed. [Parity inventory](PARITY-GAPS.md) records them alongside reviewed
source gaps. `tools/scripts/parity_inventory.py` collects full-suite TSV outcomes into
an ignored report, keeping failures separate from oracle/driver/compile exclusions.
Both corpus and animation runners now accept `--exe PATH` for baseline comparisons.


## Indexed pending tasks, 2026-11-28

The scheduler now indexes large pending queues by wake time and insertion sequence.
It still dispatches the first queued eligible task, rather than changing overdue
tasks to wake-time order. Ready continuations stay in the pending root collection
until selected; cancellation, native-await replies, lifecycle hooks and Stat hooks
retain their previous visibility and ordering. The 50,000-resume drain cap is unchanged.
Queues of up to 512 tasks retain the vector path. Crossover measurements rejected
a 64-task cutoff because it made the 128-task case slower.

The ignored release benchmarks in `runtime::task_queue::tests::benchmark_` compare
the old vector selector and the new queue with identical task types and checksums.
Three alternating runs of the 16,000-task mixed-sleeper storage workload measured
median 355.58 ms versus 6.94 ms (about 51x). This includes insertion and both drain
phases, but no DM execution: it is not a measured round-wide speedup. At 2,048
all-ready tasks the microbenchmark measured about 6.7x; at 128 and 512 tasks the
vector path was about 2.5% and 1.2% slower than the direct-vector toy loop. The
8-task toy loop added roughly 0.5 ms over 80,000 task lifetimes. These small-path
costs and the extra index memory must be considered in live-round profiling.

Release unit checks: 310 passed, 0 failed, 2 ignored benchmarks (both pass when
run explicitly). The differential suite with the new generic `taskqueue`
fixture was checks=2535 PASS=2478 FAIL=0 N-A=57. A focused collapse-enabled run
was 44/44 PASS, covering refcounts, lifecycle and the indexed queue. The new DD
fixture exercises more than 512 parked tasks, mixed deadlines, nested spawns and
sleeping datums deleted before they resume. No oracle expectations were relaxed.

The final release TG smoke boot (`watch_boot.py --dmb ../tgstation/tgstation.dmb
--build release --max-sec 240 -- --boot-max-rss-mib 4096`) reached MC at tick 942
in 118.207 seconds with 0 runtime error lines; the watcher stopped the runtime.
This is a boot validation, not a comparable live-round performance measurement.

## Measured runtime optimizations, 2026-11-23

`c75be39` replaces boxed field iterators with a concrete borrowed iterator.
`3252f0f` pre-indexes immutable method paths while preserving inheritance and
namespace precedence. Three alternating release benchmark runs measured
inherited named calls at 0.982553 s to 0.429364 s, and mixed-field heap walking
at 0.167584 s to 0.115405 s. These are fixture results, not a claimed general
application speedup. Scheduling and reference-count semantics are unchanged.

Last release validation after the text-macro fix, live `world.name` refresh and
parity review (2026-11-27): 307 Rust tests pass with `RUST_TEST_THREADS=1`. The
parallel `-ReuseOracle` differential run was `checks=2510 PASS=2453 FAIL=0
N-A=57`; an earlier run was `PASS=2451 FAIL=1` from the known flaky threaded
`byondapi` T45, and `byondapi` is 45/45 PASS in isolation. `locate()` now
returns compiled resource values for `[0xcXXXXXX]` refs, which restores TG's
`icon_ref_map` and TGUI `DmIcon` item icons. The serve loop now
republishes 0x72 when TG assigns `world.name` during MC init; a temporary TG
serve logged `[net] world.name changed: Thanksgiving Waypoint Seventy`.
Client `fps`/`tick_lag` frame times and the world tick now truncate like DD's
`FloatTou4c`/`FloatTos4c`; rounding them up sent `client.fps = 60` as 17 ms
instead of 16 ms. The
`textmacroleak` probe pins all three BYOND boundaries from the decompilation:
`\improper` / `\proper` are consumed for file/console text and inside
`json_encode`/`url_encode` (so tgui titles are clean), but are kept as raw
`FF 15`/`FF 16` on client wire fields: appearance names and `maptext`,
`MeasureText`, `animate()` commands, stat panels, and composed dynamic names.
Latest refcount validation (2026-11-28): maintained counts now cover animation steps and
interned appearance values, so candidate settles no longer rescan those native snapshots.
The large-world proc-exit settle stays bounded at 4096 queued candidates; unconditional
settling still stalled TG, while explicit `refcount()`/`del` safe points settle immediately.
Three fixes cut the remaining cost: a settle candidate produced by the frame being settled
is no longer parked as an invisible suspended frame, a maintained keyed-mob set replaces the
full object scan for login roots, and plain queries skip native-root walks. In profiled
30 s windows `HandleQueue`'s `refcount()` opcode (`0x0178`) fell from ~13 s to ~0.1 s and
root scans from ~84 us to ~1 us per query. With `RUSTYOND_REFCOUNT_COLLAPSE=1`, a full TG
boot reached `MC initialized` at tick 1300 in 139.2 s with 0 runtime error lines; default
mode reached MC at tick 778 in 79.1 s with 0 runtime error lines. The focused refcount
probes were `checks=52 PASS=52 FAIL=0 N-A=0`, release unit tests were `301 passed; 7 failed`
(the known-flaky `net::server` timing tests, left alone; an earlier `RUST_TEST_THREADS=1`
run was `308 passed; 0 failed`), and a full differential run was
`checks=2533 PASS=2474 FAIL=2 N-A=57` (both failures the known-flaky `byondapi` T42/T46;
T45 passed this run). The OpenDream corpus could not run: its checkout is absent from this
machine. TG's garbage subsystem debug `GCs` counter is unaffected by rustyond's reclamation:
`garbage.dm:185` increments it only when `refcount(D) == REFS_WE_EXPECT` (2), then deliberately
leaves the datum queued, so it counts TG soft-GC acceptances, not BYOND reclamation or
safe-point collapse.

rustyond runs compiled BYOND 516 worlds (`.dmb` + `.rsc`) headless and serves them to stock
DreamSeeker. The target is /tg/station at parity with DreamDaemon (`dd.exe`). The runtime is
64-bit only. This file describes the current state; git log has the history.

- How to build, test and work here: `AGENTS.md`.
- Tools and debug switches: `docs/DEBUGGING.md`.
- Probe recipe, CLI flags and traps: `docs/TESTING.md`.
- Network layer: `docs/NETWORK-PROTOCOL.md` (wire grammar), `docs/NETWORK-TODO.md` (what is
  verified, open gaps).
- Reference sources on this machine: `docs/MATERIALS.md`.

## Verified results

The build and test rows were re-measured on 2026-11-26; the other rows keep the dates
shown in them. Re-measure, and update this table, when a change moves any of them.

| Check | Result |
|---|---|
| `cargo build --release` | builds successfully (2026-11-29) |
| `cargo test --release` | 315 passed, 4 known-flaky `net::server` socket failures, 4 ignored benchmarks (2026-11-29) |
| Differential suite (`run_diff.ps1`) | Release cached full suite: checks=2555 PASS=2496 FAIL=2 N-A=57; both failures are the known-flaky `byondapi` T45/T46 (2026-11-29) |
| OpenDream corpus (`run_od.py`) | PASS=476, no mismatches; NA_ORACLE=1 SKIP_COMPILE=47 SKIP_FLAG=169 (2026-11-28). The former caller and two interpolation mismatches are fixed; see [Parity gaps](PARITY-GAPS.md) |
| /tg/station headless boot (`watch_boot.py`, release) | Final allocation-change smoke: MC tick 943, 117.413 s, 0 runtime error lines (2026-11-28), default collapse setting, explicit 4096 MiB guard. Not a controlled performance comparison. TG's wall-time tick budget changes ticks-to-init with machine load |
| Live client (`tests/live`) | 2026-11-22, after merging the VM and network halves. Stock DreamSeeker on rustyond shows what it shows on dd.exe: map, player placement, boxes, arrow-key movement, the `Where` verb (screenshots identical to dd.exe's). Two clients on one server, the second through `tests/live/key_relay.py` so it has its own guest key (every local DreamSeeker sends the same machine digest, and a second connection with one key ends the first, as on dd.exe): each sees the other and its movement. `client_new.py` and `client_new.py --seq` match dd.exe. Served TG with two clients (second through the relay): lobby, HUD buttons, Status tab (map, shift time, manifest), tgui chat with ping, on both; 0 runtime error lines. `check_layers.ps1` (planes, offsets, opacity, a journaled filter, a screen object moved after login) and `check_layers.ps1 -Fixture runtimeicon` (TG-style `ICON_MULTIPLY` leg overlays from boot and from login, objs given a blended icon after login directly and through `vars`) match dd.exe at every map pixel (integrate/visuals). `check_layers.ps1 -Fixture radial` (2026-11-26) matches dd.exe at every map pixel with a blank image holder whose three `vis_contents` children are the only visible sprites; hidden mouse moves and clicks reach both slices' `MouseEntered()`/`Click()` (net/imagevis) |
| Suit-storage radial first open | 2026-11-27, user visual check: the first radial opened after a fresh server login through a clean DreamSeeker matches dd.exe. Previously only the second open worked. The fix republishes stale dynamic overlay bodies after their icon ordinals arrive and sends image-child record updates only after the image frame has named the children (net/imagevis) |
| TG DreamSeeker title (2026-11-26) | The serve loop polls live `world.name` and broadcasts 0x72 on change, so TG's MC-time station name reaches both existing and later DreamSeekers. A temporary TG serve logged `[net] world.name changed: Thanksgiving Waypoint Seventy`; user visual confirmation of the DS title is still pending |
| TG movement cadence (user check, 2026-11-26) | Steady movement through timed relays: DD self-mob frame gaps median 155.148 ms, rustyond median 151.894 ms; the user reports the stutter is gone. Cause: `sleep`/`spawn` delays rounded up to whole ticks, so TG's decaying fractional `sleep_delta` kept `SSinput` on a 2-tick cadence. dd.exe truncates; `sleepticks` now covers it |

## What works

- **VM.** The bytecode interpreter covers the opcodes /tg/station's boot reaches; runtime
  errors are reported in dd.exe's format, with call stacks. `[rustyond]` diagnostics mark
  places where rustyond knows it differs from dd.exe (an unimplemented built-in, `new` of
  an unsupported type value). They are counted like errors but don't unwind.
- **Built-ins** checked against dd.exe by the suite: lists and alists, text and regex,
  math, `matrix()` and the matrix procs, `filter()` objects, savefiles on disk in
  dd.exe's `.sav` format (files either engine writes load in the other; `cd`, `dir`,
  `eof`, `<<`/`>>`, objects through `Write()`/`Read()`, `ExportText`/`ImportText`;
  `docs/savefile-format.md`), `/sound` datums, `refcount()`, `shell()` (gated by
  `-trusted`/`-safe`/`-ultrasafe`, default safe as in dd.exe), `text2file`/`file2text`
  with dd.exe's CRLF translation, `world.realtime`/`timeofday`, `step*()` through `Move()`,
  `locate()` by ref and by tag, `initial()`, engine built-in var defaults, `/database`
  and `/database/query` (SQLite; probe `dbsqlite`, OpenDream `Database/*`).
- **Native libraries.** `call_ext` loads real 64-bit libraries (`rust_g64.dll` for TG;
  `src/runtime/native.rs`). Byondapi (`call_ext(lib, "byond:fn")`, `"byond,await:fn"`)
  passes values, and all 54 `Byond_*`/`ByondValue_*` exports of 516.1667 are served from
  a generated `byondcore.dll` (`src/runtime/byondapi.rs`), with dd.exe's error texts,
  temporary/persistent references, other-thread calls and `Byond_ThreadSync`, checked
  against dd.exe with one test library built for both (`tests/probes_diff/byondapi`).
- **/tg/station.** The unmodified DMB boots to MC init with every subsystem initialized.
- **Network.** Login, the world/map/appearance bursts, verbs, topics, mouse input
  (including hover), `input()`/`alert()` prompts, `browse`/`browse_rsc`, winset/winget and
  resource bundles are generated from the DMB, RSC, skin and VM state; nothing is replayed
  from a captured session except a few constants (`docs/NETWORK-TODO.md`). The scene is
  long-lived and patched from the VM's map journal, which is on only while serving. A
  client logs in as `Guest-<computer id>` (`client.key`; the computer id comes from the
  login body's machine digest, as on dd.exe, and there is no hub for member keys), and a
  fresh `world.mob` is named after the key. Every client is caught up
  on runtime resources (`browse_rsc`) it has not been sent, including ones created for
  another client. Served TG shows the lobby, HUD, the Status tab and fancy tgui chat to
  every client; the stat panel's `who`, OOC and starting a Restart vote work.

## Known gaps

VM:

- `shell()` runs synchronously and blocks the whole VM.
- `walk()`, `walk_towards()`, `walk_away()`, `walk_rand()` and `walk_to()` drive
  ordinary legacy tile movement.
  Vector/pixel-speed movement, overhanging collision bounds, pre-500 shared CRT
  state and backlog behavior remain incomplete.



- Reclamation is enabled by default on large worlds, and frame/operand roots
  are covered by the ownership audit. ID-indexed tables retain high-water
  storage; bounded memory across hours-long rounds is still unproven.
- Reboot reloads the VM and recycles desktop client sockets. Native extension
  handles/background jobs and active server file transfers across reload are
  not yet validated. `startup()` child worlds remain unsupported.
- BYOND Export persistence, Clients metadata, Hub resolution and world-key
  identity are not implemented. HTTP Export supports GET; uploads and the full
  file/persist/client contract remain incomplete.
- `json_decode` supports the comment flag and returns null for trailing text.
  Permissive keys/strings, extended number forms, native recursion bounds and
  complete error wording remain incomplete. The special `{"__number__":...}`
  form is implemented in `json_raw_to_val`.
- view()/viewers() (`src/runtime/vision.rs`) match dd.exe on every probe layout
  (`viewrules`, `viewrules2`, `visibility`, `lighting`, `lightwalls`). Not probed: light
  around walls when the viewer has `see_in_dark`, a wall lit by its area beside an unlit
  one, BLIND together with SEE_MOBS|SEE_OBJS|SEE_TURFS, and SEE_MOBS/OBJS/TURFS viewers()
  in the dark. Light sources farther away than the brightest one near the view are not
  counted.
- Client vision: the `0x0007` vision fields (sight, see_in_dark, see_invisible,
  client.pixel_*) follow `client.mob` live, and the map cache follows the eye
  (`0x0014`), both matched byte for byte with dd.exe by `tests/live/check_vision.py`.
  `client.eye` on another atom sends the kind-0 eye descriptor with the eye atom's
  wire ref (DM tag 2 obj, 3 mob, falling back to a `0x29` VM value without a record) and its
  appearance (`0x0007`). Whether the record is full follows the atom's own map
  appearance: a mob directly on a turf keeps its full record even when the eye
  is elsewhere, and a mapped eye mob keeps a full record; moving `client.mob`
  into a container's `.contents` replaces its positioned record once with a bare
  `new`, then leaves it out. The dd.exe transit-tube and AI-eye captures exercise
  these cases; they also show cache-driven multi-record `0x0007` frames, which
  are not packed yet. `client.perspective` is sent as a live `0x003b` FormatFlags
  bit. Not done: the full `EyeState` split (sight fields from `client.mob` while
  appearance/glide follow `client.eye`), EDGE_PERSPECTIVE, lazy_eye, DD's smaller
  movable window, and multi-record packing. TG lighting on a joined human is not
  yet compared with dd.exe (the 0x0007 vision fields don't gate it:
  see_invisible 25 still shows INVISIBILITY_LIGHTING 20 objects).
- A probe that includes a `.dmm` must not set `world.maxx`/`maxy`/`maxz`: dd.exe then
  starts with a blank map of default turfs and areas (rustyond too).
- A colour matrix assigned at run time (`A.color = list(...)`) is kept as given; dd.exe
  reads it back as a 20-number list it refuses writes into ("cannot write to indexed value
  in this type of list"). rustyond returns a copy on every read.
- `bound_width`/`bound_height` read 32 whatever `world.icon_size` is (bounds() uses the
  icon size).
- A turf's `contents` and `for (x in turf)` list atoms in arrival order; dd.exe lists
  objs before mobs (view()/range() already do).
- Pointers (`&x`, `*p`) are not implemented, so `ispointer()` is always 0.
- `del(null)` compiles to an assignment to `null`, which dd.exe rejects with
  "writing to read-only variable"; rustyond accepts it.
- `class_type_tag` (`src/runtime/state.rs`) classifies types by their root path segment
  (`/mob`, `/obj`, ...), not by inheritance, so `parent_type = /obj` on a `/datum/x`
  leaves it a datum.
- Reading `contents` of a mob, obj or turf gives a snapshot. `+=`, `-=` and `=` move atoms
  as in dd.exe, and `contents.Add()`/`Remove()` don't. dd.exe's list is live (a saved
  `L = A.contents` follows later moves). Area contents is live.
- Text refs (`src/runtime/textref.rs`, probes `locateref`, `reftags`; live
  `tests/live/topic_ref.py`) use dd.exe's type ids (turf 0x01 ... client 0x05, image
  0x0d, datum and `/icon` 0x21, list 0x0f, alist 0x55, filter 0x53) and its reader:
  `locate()` and a Topic href's hsrc resolve any live typed ref and give null for a
  dead one. The ids are rustyond's own: one object table for every kind (dd.exe has
  one per kind).
- Ref ids past 0xFFFFFF: the engine's ref format has a 24-bit id field. It prints
  `[0x` + hex of the 32-bit `type << 24 | id` + `]` (StringEditor::AddRef), so past
  0xFFFFFF the OR spills into the type byte, and rustyond does exactly the same. dd.exe
  reuses freed ids and stays below the limit; this VM never frees list or object slots,
  so a long round can pass it, and then refs name the wrong type (TG's `REF()`,
  `IS_NORMAL_LIST`, `GET_TYPEID`, `locate()`). Refs for 64-bit ids need their own design
  pass covering both rustyond's ref format and the DM-side code that parses refs (TG's
  `REF()`, `IS_NORMAL_LIST`, `GET_TYPEID`, `locate()` callers), which may itself change;
  not started.
- `json_decode(T, flags)` ignores the flags.
- `vis_contents`/`vis_locs` (`src/runtime/vis.rs`, probes `viscontents`, `vislists`): a
  kept reference to a deleted atom's vis list dies with it (`lists.rs` `kill`): a var
  holding it reads null, as in dd.exe; a copy held inside another list is empty and
  its procs fail as on null. `L.type` on any list reads as empty text (dd.exe: `/list`).
- `/exception` has `name`, `desc`, `file` and `line`, not `caller`/`callee`.
- Byondapi (`src/runtime/byondapi.rs`) runs on 64-bit Windows only (no `libbyond.so`
  exports on Linux; there a `byond:` call gives null with a one-time warning). A runtime
  error in a Byondapi call with no `try` open kills the calling proc in dd.exe at once,
  unwinding through the library; rustyond can't unwind through foreign frames, so the
  library function runs on to its return (its later Byondapi calls fail without effect,
  but its own side effects still happen), its result is dropped and the error is raised
  at the `call_ext()` site. `Byond_CRASH()` works the same deferred way. DM pointers
  don't exist, so `Byond_ReadPointer`/`WritePointer` always fail. Byondapi references
  only feed `Byond_Refcount`; the VM's own counters do not know about them. The `/list`
  type path shares rustyond's list tag, so a library sees it as a list (0x0F, dd.exe
  0x28). `Byond_WriteList` on an atom's `verbs` list takes any value (dd.exe: "wrong type
  of value for list"), and `Byond_XYZ` fails on a forged obj reference (dd.exe reads an
  unused slot and succeeds).
- Await (`byond,await:`): after the resume, dd.exe 516.1667's first proc return returns
  one level too many (the returning proc's caller ends with its own `.`); rustyond does
  the same (probe `byondapi` t37-t40, t44). When the resumed chain sleeps again before any
  proc returns, rustyond drops that extra return and prints a `[rustyond]` diagnostic;
  dd.exe's behaviour there isn't measured. A `Byond_Return()` made during the call takes
  effect at the next scheduler drain.
- /tg/station ships 32-bit `dreamluau.dll` and `navmap_pathfinder.dll`; rustyond needs
  their 64-bit builds (`dreamluau64.dll`, `navmap_pathfinder64.dll`) next to the DMB.
  Without them dreamluau calls give null (a shimmed library) and navmap's version check
  raises the load error, which TG catches to use its DM pathfinder.
- `vis_locs` is computed by scanning every atom's `vis_contents`, and deleting an atom
  doesn't take it out of other atoms' `vis_contents`.
- Reading `world.cache_lifespan` should raise "Cannot read from world.cache_lifespan."; it
  reads null.
- Writing `type` through a plain datum's `vars` raises a different error in dd.exe
  ("Undefined variable /T/var/type"); rustyond allows it.
- `locate("[tag]")` and `locate("tag")` scan every object; there is no tag index.
- Matrix `Interpolate` on sheared or flipped matrices differs from dd.exe.
- A verbs list iterates oldest-first; dd.exe's iterates newest-first. A class's `verbs`
  default lacks the entries dd.exe lists for verb overrides (`/mob/sub/x()` overriding
  `/mob/verb/x`); verb dispatch matches an override to its base verb (`verbaccess` probe).
- `world.cpu`/`world.map_cpu` are the last tick period's measured share; dd.exe's
  averaging is not pinned. `world.Profile()` provides proc and basic SendMaps
  reports; see [verified coverage and limitations](WORLD-PROFILE.md).
- A background proc's first loop park in a tick resumes in that tick and later ones wait
  for the next tick. dd.exe parks a background loop once its 50 ms slice is used up, so
  events already due (a `spawn(0)`) run while it spins (`loopbudget` t5); when the parked
  proc resumes, and whether `world.time` moves meanwhile, is not pinned (a timed check
  gave different answers from run to run on dd.exe).
- Verb dispatch: a `set src =` verb with several qualifying srcs takes the first (dd.exe
  picks at random); an argument with no `as` type takes any value; `in list(...)`
  argument pools and file/icon/sound arguments are not checked or are refused; a
  client's command backlog is capped at 64 (dd.exe's limit is not pinned). The refusal
  logic has unit tests but no dd.exe comparison (no headless probe can send a command).
- `world.tick_usage` is elapsed wall time since the tick began, as in dd.exe: it keeps
  rising through map sends and between-tick events and can exceed 100. `sleep(-1)` no
  longer treats that as a backlog. DD checks whether its first eligible ordinary timer
  is more than 500 ms overdue; rustyond approximates that from one tick deadline, so
  empty-list, in-flight and immediate-timer cases can differ. `lifecycle2` T5 burns past
  100% and checks that `sleep(-1)` still continues; T6 forces the tick timer overdue and
  burns past 7 ds with a tick timer armed and checks `sleep(-1)` still costs no tick
  (byond-re proves the backlogged zero wake); T7 checks wake-0 drain ordering
  with two `spawn(0)` markers; T8 checks that a NaN delay also zero-wakes. Rustyond
  still drains every due wake-0 task; DD's source has an extra one-waiter cap
  when its timer probe remains true. The zero wake is the modern-DMB behavior; pre-0x13e
  DMBs are not modelled. Still open in the tick package: `world.Profile()`, `sleep(0)`
  ordering and the recursion limit.
- Savefiles: a second handle on an open file doesn't copy dd.exe's first-path quirk;
  turfs, appearances, images and clients are not stored (diagnosed); no locking between
  processes; `dir` order of a file loaded from disk can differ; whether a damaged file is
  recovered or read-only follows the first use, and dd.exe sometimes also depends on
  state rustyond can't see (`docs/savefile-format.md`, "Damaged files", "Not matched yet").
- `generator()`: arithmetic and `turn()` on a generator (`/generator/proc/operator+`
  etc.) are not implemented. Seeded generator values are not compared with dd.exe value for
  value; the probe `generator` checks dd.exe's formulas and draw order.
- `icon.Turn()` at angles other than multiples of 90 is not dd.exe's pixel sampling: about
  4% of pixels differ in the `tests/probes_icon/turnmap` measurements (more at 30 and 45
  degrees), and each such call prints a `[rustyond]` diagnostic. Right angles, odd sizes
  included, are exact, and `Turn(angle, 1)` gives the same pixels as `Turn(angle)` in both.
- A run-time `/icon` an appearance uses (`atom.icon = I`, an image's icon, `overlays += I`)
  becomes a cache file, and the clients get it as a rendered DMI (resource kind 3) declared
  with an incremental `0x000e` before the appearance. The engine sends a short DDMI
  operation string instead when the icon's operations fit (IconMath::SaveIcon,
  IconOpString::Write) and the client replays it; rustyond does not build those strings,
  and `length()`/`md5()` of such a cache file use the one-state reference form
  `fcopy_rsc` already had, not the engine's operation string. What is drawn is the same.
- A Blend that grows a 1-frame state to the other icon's frame count takes one state flag
  bit from the other icon in the engine (FUN_10095880; not identified); rustyond copies
  frame delays cyclically and leaves the flags alone.
- `icon.Blend()` colour operands accept `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, hex in
  either case, and BYOND's 16 basic colour names (probe `iconblend` T18). Remaining
  divergences: exact-lowercase `none` is transparent black in dd.exe but still raises
  `invalid icon blend color` here; the hex parser is stricter than dd.exe's `strtoul`
  front end (it rejects whitespace, sign, or `0x` after `#`); invalid colour errors have
  different text; and an invalid blend function is a silent no-op in dd.exe but an error
  here (pre-existing).
- Generator values, like lists, objects and vectors, are never freed. An object nothing
  refers to is not collected either: dd.exe deletes a new mob with no loc and no
  reference (`tests/live/client_new.py` case d), rustyond keeps it.
- `"[M]"` for a `/mutable_appearance` with no name prints its type; dd.exe prints "".
- `animate()`: `ANIMATION_SLICE` writes no vars, as dd.exe does, but keeps no slice node
  and sends nothing for it (diagnosed); a relative `color` with a list of color strings
  diagnoses and uses the new color; filter steps set the filter's vars and the owner's
  appearance reaches clients at its end state, with no interpolated step.
  The step-list bookkeeping is approximate: finished sequences are dropped by end time plus
  DD's 3.5-tick grace, and superseded ones once their successor has started, rather than
  by DD's per-step finish test (which also merges appearances); `ANIMATION_END_NOW` clears
  the earlier steps where DD skips them to their end. On the wire, each `animate()` call
  now gets its own `0x00f0` (fresh for the first call, append for a continuing call),
  with delays measured from DD's previous tick value; only a list replayed on view
  entry is sent whole. Frame shape and delays were compared with a fresh dd.exe
  balloon/runechat capture and confirmed in a fresh rustyond TG capture
  (`tools/proxy/animate_summary.py`): per-call frames use chain `1/0/0` with
  `0.500` delays. Replays on image re-add keep the original (negative) start
  delay, as byond-re's sender does.
- `flick()` is outside the animate work: with an icon value (not a state name) it diagnoses
  and sends nothing, and only screen atoms and held obj/mob records get the state frames.
- Older items, not re-checked against current code: glide results assume a 32-pixel
  `icon_size`; `GLOB.vars["x"]` doesn't alias the live global as dd.exe's does.
- Bits 11 and 20 of the class flags word (set on tgstation's `/atom`) aren't tied to a
  var (`docs/dmb-format.md`). The large-id class layout is checked on `tgstation.dmb` and
  by a unit test, not by a dd.exe probe (no probe compiles to large ids).
- Worlds built by older compilers load through DD's version gates (classes, strings,
  vars, world block), checked on rewritten 514/515-layout probe worlds and on real GEN 495
  files, but DD's GEN-gated appearance quirks (var 0xEB as 0xBD above GEN 489) and the
  root-type pass above GEN 515 aren't modelled.
- A DMB whose line ends were converted to CRLF is refused with a message; dd.exe converts
  it and loads. An even square compile-time view (`"14x14"`) reads back as a number, while
  dd.exe's loader sets `"WxH"` text for it (from the decompiled loader, not probed).
- Numeric HTML entities decode as Windows-1252; dd.exe uses the machine's ANSI code page,
  so on a non-1252 machine the two `textmath` HTML checks fail.
- `/database` (`src/runtime/database.rs`) links a current SQLite; dd.exe embeds 3.7.12.1.
  Error messages changed since 2012 differ, so code matching `ErrorMsg()` text sees
  other words: a UNIQUE violation is "UNIQUE constraint failed: u.v" here and "column v
  is not unique" on dd.exe, an unfinished statement is "incomplete input" here.
  `SELECT 1` on a file that is not a database fails here and runs on dd.exe; newer SQL
  features work here only. A `file` passed to `/database/query` `Add()` becomes `NULL`
  with a diagnostic (dd.exe writes a blob of its resource reference). A second close of
  a used database crashes dd.exe (`tests/dd_worlds/db_second_close.dme`); rustyond
  reports it and carries on. Text from SQLite that dd.exe keeps raw but a Rust string
  cannot hold (a lone 0xFF, a surrogate, a code point past U+10FFFF) reads as U+FFFD,
  with a diagnostic.
- The legacy MySQL built-ins (`_dm_db_*`, opcodes 0xe9-0xf4; Bay, Aurora) are not
  implemented and not investigated to completion. byond-re's function metadata shows
  dd.exe loading `libmariadb.dll` or `libmysql.dll` at run time and resolving 19
  functions of the C API; the handlers themselves are not annotated. The database.rs
  module notes list what is known and what an implementation needs.
- Numbers of 2^31 and more that are whole print as integers here (`"[5e9]"` is
  `5000000000`); dd.exe prints them with 6 significant digits (`5e+09`, `4.29497e+09`).

Network (details and priorities in `docs/NETWORK-TODO.md`):

- `new` on a verb typepath is unsupported, so TG's Preferences menu verbs never register.
- `0x00f0` (animate) is sent for map objs and mobs a client holds, its own mob, its
  screen atoms and its `client.images` images, and again when one comes into view or
  the image is added; turfs, areas, `client.color` and filters get no frame
  (`[rustyond] animate(): no 0x00f0 frame ...`, once). Image frames use kind `0x0d`,
  that client's image id and a zero version. The image-target fix was checked live on
  TG by the user (balloon alerts and runechat both work). Frames are now sent per
  `animate()` call rather than packed as a whole list, with DD's `0.5` same-tick
  delay; the shape and delays were compared with a fresh dd.exe balloon capture and
  confirmed in a fresh rustyond TG capture. Pixel-only steps keep the movable's
  pixel offsets in the endpoint `0x0026` bodies, so `from`/`to` appids differ as they do
  on dd.exe; screen atoms keep their `0x200` word and `screen_loc`, and an endpoint that
  animates a pixel var to zero sends no pixel tail. Checked live against dd.exe by
  `tests/live/check_animation_sequences.py --pixel-only` (the map/nullspace case that
  makes `vis_contents` children such as FNF notes move, plus HUD and zero-endpoint cases).
- DD's mob ref numbering and some appearance flag bits differ on the wire (nothing visible).
- `0x0026` records carry every var-tail field DD sends except mouse pointers. Every
  atom kind's flags word starts from its compiled class word (a turf compiled opaque
  blocks sight). The `filters` chain is built from live filter objects for all 14 types:
  slot sets, defaults, tags and name ids follow the engine (unit tests, `filterdefaults`
  probe), not yet compared with a dd.exe byte capture. Boot map records are the full
  live record; the default turf, default area and client appearance still send the
  template var tail.
- Verbs: the server accepts any proc in src's `verbs` (`verbs += /client/proc/x`
  included), as the engine does, but a client can only send a verb it has a `0x0011`
  definition for. rustyond sends definitions at login for `/verb/` procs, procs with a
  category or proc flag 0x20, and procs in compiled class `verbs` lists. The engine
  sends them lazily for any proc in a sent appearance's verbs, so a plain `/client/proc`
  with no category, added at runtime, can't be invoked here (TG's admin verbs all set
  a category, so they work).
- Overlay and underlay bodies carry fewer vars than atom records: no maptext,
  luminosity, glide_size, filters or icon_w/icon_z (`wire.rs` `appearance_value_body`
  has its own filler). Overlay ids are never recycled (appearance values are never
  freed).
- Client visual contents include reachable movables and remote map cells. Movable
  children of `client.images` holders are published after the image frame so their
  visuals and pointer targets resolve. See [NETWORK-TODO.md](NETWORK-TODO.md) for
  remaining publication gaps.
- Without a DD verifier, claimed account names remain unverified Guest identities.
  The optional private verifier requires a live hub challenge and post-rekey proof
  on the same public socket before VM admission. Signed-in desktop reconnect and
  reboot are covered; independent WAN, Steam/web and cached-only paths are not.
- Reboot and direct BYOND Export/Import are implemented with the focused coverage
  at the top of this document. Persistence, Clients metadata, Hub resolution and
  world-key identity remain incomplete. Inbound Topic null replies are verified;
  unsupported result kinds are diagnosed and return null.
- `client.images` changes are replayed as dd.exe sends them (`0x0033`-`0x0035`) and
  checked on a live client with `tests/live/check_layers.ps1 -Fixture radial`: a blank
  image holder with two clickable slices and a third added later matches dd.exe at
  every map pixel, and both slices' `Click()` and the first slice's `MouseEntered()`
  fire on both engines. The remaining differences are listed in `docs/NETWORK-TODO.md`.
- TG's verb panel asks for `spawn_menu_atom_data.json` before its asset mapping arrives
  and gets a 404; not yet compared with dd.exe.
- Legacy stat panels (`client/Stat`, `stat()`, `statpanel()`, `runtime/statpanel.rs`) follow
  the decompiled server but no oracle compares them (PLAUSIBLE). The `statpanels` probe
  checks only stack effects and "bad usr". These `0x006a` values are sent as null: atoms
  off the connection's map (inventory), areas, icons and resources. An atom row is not
  re-sent when only its appearance changes. Link indexes, which stagger the cadence, are
  the lowest free index. dd.exe's link numbering and its per-link tick divisor (taken as 1)
  are unverified.
- TG's first chat message per ckey has an empty `sequence` and fails to parse in the
  page. That is TG's (`SSchat` starts the counter at null), so dd.exe does the same.
- `client.MeasureText()` is estimated server-side; DD sends s2c 0x00fc and sleeps the
  proc until the client's c2s 0x00fc answer. `client.SoundQuery()` (s2c 0x00fd) and the
  verb-argument resolve messages (c2s 0x0039 / 0x003f) are not implemented.
- A `/sound` whose `file` is a path or string (not a cached resource) is not sent: DD
  copies it into the cache first, rustyond prints a `[rustyond]` line instead.
- `ftp()`, `run()` and `target << file` push the file as an uncompressed whole-file
  0x009f offer (DD's FileSender layout); not yet checked against a stock DreamSeeker, and
  icon or savefile values (DD accepts both) print a `[rustyond]` line and send nothing.

Performance: memory keeps growing after MC init (persistent subsystem work), so a long-
running served TG round hasn't been tried. Profile with `watch_boot.py --profile` and
`RUSTYOND_MEM_LOG` before changing that.

## Running a boot by hand

`watch_boot.py` is the normal way (it watches progress and stops on a stall). By hand,
from the tgstation folder:

```
..\rustyond\target\release\byond-dmb.exe tgstation.dmb --auto --boot --until-mc 3000 --quiet --boot-wall-limit 300 --error-sites
```

`--error-sites` prints `ERROR-SITE {json}` lines, most frequent first: message, file, line,
count, first tick, a sample report and the call chain. Build TG with `dm.exe -DCBT
tgstation.dme`; without `CBT`, `MAP_SWITCH` compiles to map-editor values.
`tools/fullserver/` compares the same DMB headless under dd.exe and rustyond, error site by
error site. dd.exe has crashed in `navmap_pathfinder.dll` before MC init there, which
limits the oracle to subsystem init.

## Environment

- /tg/station checkout next to this repository (`..\tgstation`), with the 64-bit
  `rust_g64.dll` next to its `rust_g.dll`.
- OpenDream checkout (`..\OpenDream`) for the corpus.
- `..\byond-re`: local-only decompilation notes (clean-room rules in its README).
