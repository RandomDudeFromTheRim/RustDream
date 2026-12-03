# Engine ownership audit

Status: the bounded large-world post-boot completion gate passed, 2026-12-03.
Zero-count payload reclamation is enabled by default, with a diagnostic opt-out.
This remains an ownership inventory and evidence log, not a claim that hours-long
memory is bounded or every native-view parity gap is closed. Headless full-game
boots are recorded below; no listener was opened for the memory validation.

## Completion goal and next task

The requested completion gate is safe large-world reclamation **after boot**,
not just an offline audit. Fix the confirmed native-view and transient-owner
failures, keep the oracle suites green, then validate bounded post-boot collection
with live-state preservation and payload/metadata accounting. Enable the normal
large-world path only after these checks pass; keep the diagnostic guard available.
Commit and push the completed changes.

DreamDaemon-backed player authentication is now proceeding in parallel at the
user's explicit request (2026-12-03). Certification success must be bound to the
exact RustDream client session. Unverified names or matching IP addresses are
not authentication. This does not relax the memory completion gate.

## Ownership model

A `Val` copy in Rust is not automatically an owning engine reference. A scalar
object ID can nevertheless describe a real ownership relationship. Every store
and reentrant Rust local therefore needs an explicit classification: owning,
weak, serialized data, or unresolved. Removing an apparent unused entry without
that classification can delete live game state.

Stored DM edges, native protection against destruction, and the number returned
by DM `refcount()` are separate concerns. Native protection must not silently add
extra DM-visible counts. Views such as `datum.vars` need special treatment:
native reference dispatch charges a view to its owner.

## Inventory checked in this pass

| Owner | Current protection | Release boundary / evidence | Status |
|---|---|---|---|
| Object fields, list items, association keys/values | Maintained counts in `Fields`, `Lists`, `RefCounts` | Replace, Cut, kill, completed destruction | Existing regression coverage; not a proof of every write path |
| Globals and class defaults | Maintained counts; walker seeds defaults | Global replacement; immutable defaults live with world | Inspected |
| World vars, config values, stat lines | Root visitor in `for_each_root_value_filtered` | Setter, line replacement, cycle/link cleanup | Inspected; borrowed-store/reentrancy coverage still needs systematic cases |
| Current frame locals, args, src/usr/dot, cache/cache-key, operand stack | Direct frame/stack scan; realized args list visited separately | Frame/root slot release, native cache replacement before member access | Cache/key are owning counted Values; `cacheroots` covers replacement, sleep and reentrant Del |
| Active caller frames | `ActiveFrame` guards | Call return | Existing caller tests |
| Caller operand prefixes during bytecode callbacks | Counted borrowed-stack scopes around proc/operator/native calls, constructors and reentrant writes | Callback return unpublishes; invocation exit queues discarded stack values | `errorroots` T4 matches DD's outer-stack owner count |
| Suspended tasks, prompts, constant resume results | TaskQueue visitor, `PromptWait`, `PushConst` | Resume/cancel and continuation release | Existing sleep/prompt coverage; cancellation permutations remain |
| Resuming callers' operand stacks | Scoped native roots, in addition to `ActiveFrame` | End of execution slice | New `resleeproots` T2 matches DD |
| Iterator snapshots, realized args | Frame native visitor | Frame release | Inspected; more alias/mutation tests desirable |
| Savefile read/write alias caches | Operation value visitor | Outermost operation completion or handle removal queues released roots | Fixed; new `savefileroots` matches DD |
| Pending engine callback results | Lifecycle queue visitor | Transferred to scoped batch roots until consumer finishes | Fixed; scoped-root unit regression |
| Values held by reentrant Rust scopes | `NativeRootScopes` tied to the world/counter lifetime | Guard drop unregisters and queues zero-count values | Added; nested ownership/borrow/release unit regression |
| Synchronous atom-builtin arguments | Counted borrowed slice registration, scoped to the world | Builtin return unregisters and queues released values | `396a095`; three native Enter/Exit checks; receiver and future iterator members are not extra pins |
| Invocation-local interpreter scratch Values A/B | World-scoped, stack-allocated owning cells, visited in count/candidate/guard scans | Reviewed instruction overwrites and transfers, same-frame catch, return and sleep | Core implemented; ten native arithmetic/catch/sleep checks pass; specialized writer inventory remains incomplete |
| New allocation reference and pending constructor argv | Counted scoped roots before initializers; argv transferred before constructor dispatch | Allocation ownership transfers to result; constructor takes argument ownership | Three native allocation checks pass, including temporary arguments and explicit deletion |
| Datum whose Del omits its parent | Its outgoing fields remain counted; automatic-dispatch bias tracked separately | Default/parent Del performs deallocation and removes metadata | Native `delownership` regression; retained fields must not be dropped merely because the override returned |
| Byondapi args, awaited results, persistent/temporary values | Native visitor | Context/await completion, release, tick boundary | Borrow failure now explicitly makes scan incomplete |
| Regex cursor | Native visitor | Cursor replacement/removal | Borrow failure now explicitly makes scan incomplete; cursor is currently a text value |
| Queued VM client-image snapshots | Native visitor over snapshot fields | Event consumption/disconnect | Inspected; transfer into network-local snapshots needs an explicit no-reentry/ownership review |
| Interned appearance fields, VM animation endpoints | Maintained retain/release calls; pinned derived lists | Step replacement/pruning or world lifetime | Inspected; public appearance/icon reclamation still unresolved |
| Pinned native lists | Pin set | List kill | Dead pin entries now removed; excess set capacity reduced |
| Managed-object vars views | Owner-normalized counters/root keys; weak identity cache | Completed owner destruction invalidates backing and drops indexes | Fixed for tested datum/obj/image cases; 11 native checks including aliases and sleep |
| Object/mob contents views | Owner-normalized counters/root keys; weak contents-index cache | Completed owner destruction kills backing and drops both indexes | Live views replace per-read snapshots; 28 native regression checks cover ownership and operations |
| Turf/area/world contents views | Map/world lifetime; live index-backed reads | Map/world-specific | Turf views do not retain a counted movable owner; turf overhangs remain incomplete |
| Vis/overlay/verb/filter/dir views | Canonical direct aliases normalize to owner; exact builtin field links are weak; filters independent | Owner deletion kills backing data and removes pins/registries | 21 native checks: 20 PASS, one matching error. API tags and unreviewed kinds still open; see VIEW-ROOTS.md |
| Database/query native state | Native handle store, query connection IDs | Close, query finalization, object destruction | Native query owns a connection; ownership of DM wrapper needs separate proof |
| Generators/vectors | Copied numeric/vector/color/matrix payloads | World/store lifetime | No contained DM object/list roots in inspected generator endpoints |
| Proc references | Frame-owned `Rc`, weak registry/caller links | Frame death | Args list already covered by frame; source/src mutation and stale-ref cases remain |
| Trace/error history, mutation journals, owner/tag caches | Diagnostic snapshots or identity lookup data | Reporting/invalidation | Do not automatically turn every remembered ID into a strong root |

The inventory covers declarations in `WorldState`, `Vm`, `Frame`, continuations,
the inspected engine stores and the network transfer boundary. It is not a
machine-checked proof that every short-lived Rust `Val` local is protected.

## Changes already made

- `1a05dd3`: destroying a pinned list removes its pin metadata. Three batches of
  10,000 lists leave one live pin, capacity at most 1,024 entries, and zero item
  capacity for destroyed lists. List IDs remain monotonic: 30,001 table slots
  remain. This fixes metadata growth, not the high-water table footprint.
- `238c574`: savefile operation aliases become native roots, and ending/removing
  an operation schedules zero-count values for reconsideration. An unreadable
  native store makes the candidate scan incomplete; candidates are requeued and
  nothing in that batch is destroyed.
- `d4016fb`: scoped roots protect queued callback results while callbacks run and
  suspended callers' operand stacks while a chain resumes. Empty callback batches
  do not allocate a scope.
- `98072fd`: managed vars views retain their owners without a counted memo cycle.
  Owner deletion invalidates held aliases, including indexed list reads. Resumed
  root completion settles values after continuation roots are released.
- `5af104e`: memory diagnostics include dense field-vector allocations and unused
  capacity, plus view-alias/cache entry counts and capacities.
- `6bc9f62`: ordinary root stores and optional guard walks propagate incomplete
  enumeration, so a failed borrow cannot authorize candidate destruction.
- `867e332`: direct contents become cached live views, with owner retention,
  independent weak caches and deletion cleanup. Twenty-eight checks match DD.

`6bc9f62` extends the partial-scan rule to world dynamic fields, config sets,
outbound choices, stat values, keyed mobs and pending frames. Candidate scans
combine completeness from both ordinary and native visitors. Optional guard
walks also defer deletion if their seeds, heap stores or animation registry cannot
be read. Count-audit walks return no comparison for an incomplete walk. Safe
points still require the maintained counter table and heap metadata to be
accessible; this is not a general reentrant heap transaction mechanism.

A regression checks that an unreadable middle store marks the whole enumeration
incomplete while roots in other readable stores are still visited. Neither a
borrow panic nor a partial scan is evidence that a value is unreachable.

## Contents-view root omission fixed

The former ordinary movable/turf `.contents` path allocated a new snapshot on
every read. It both missed empty-view ownership and exposed stale membership.
Native getters/reference dispatch (`0x1015f460`, `0x1015d560`, `0x10224600`,
`0x10223d50`) instead use an owner-specific live view; object/mob views retain the
owner even when empty. Turf views have a different, uncounted map lifetime.

`ContentsIndex` now caches direct views weakly; the backing vector is empty and
membership comes from the live index. Owning views normalize to the same owner
key as vars views, but their independent caches do not overwrite each other.
Completed owner destruction removes both caches and kills the backings, including
aliases held in ordinary lists. Repeated reads reuse the cached view instead of
allocating another contents snapshot. No production memory reduction is claimed.

`contentsroots` confirms lifetime/release for empty obj/mob owners, native counts,
vars/contents coexistence, live moves, aliases, turf reads, object-before-mob
ordering, Copy, Add/Remove/RemoveAll/Cut/Insert, length writes, compound
intersection/xor and errors. It also checks native Splice's unusual double-range
path and its separate two-argument Cut dispatch. Expectations are DD-generated.
Turf overhangs, numeric conversion edge cases and Byondapi special-view rewrites
remain separate gaps; this does not generalize every special-list family.

## Vars-view blocker: tested families fixed

Native datum `.vars` values are owner-specific views. The getter and reference
dispatch at `0x1015ad50`, `0x10224600`, `0x10223d50` show owner retention; the
reference-erasure paths `0x10155d10`/`0x10156440` cover invalidation on deletion.
These are behavior findings from the separate source workspace, not copied code.

The original standalone evidence fixture now matches on its covered observations;
the automated regression is in `tests/probes_diff/varsroots`:

```powershell
python tools/scripts/dd_world.py tests/dd_worlds/root_views --ours release
```

The helper returns before checking final destruction, eliminating temporary frame
cache ownership from the observation:

| Observation | DD 516.1667 | Before fix | At `98072fd` |
|---|---|---|---|
| Datum survives while `.vars` is held | yes | no | yes |
| Its declared value remains readable | yes | no | yes |
| Datum is destroyed after the helper releases the view | yes | prematurely | yes |

The same fixture checks a prepared database query after dropping the ordinary
database variable and returning from its creator frame. Both currently return row
1 and value 17, and weak lookup still finds the database wrapper. This positive case
does not establish wrapper destruction or explicit Close semantics. Native
query association/finalization (`0x102bc780`, `0x102bc920`, `0x102bc820`) retains
and releases the underlying connection separately from the outer DM wrapper.

### Applied design and remaining view work

1. Represent view ownership explicitly, including the owner and view kind. A
   synthetic ordinary list is not sufficient by itself.
2. Keep the owner's cached view identity as a weak engine lookup, rather than a
   counted field. Adding a simple list-to-owner backlink to today's counted
   owner-to-list memo creates a permanent cycle.
3. Normalize retain/release and `refcount()` to the native owner for owning view
   kinds. Include direct/root-stack aliases as well as heap fields and lists.
4. On explicit deletion, invalidate views and release metadata at the correct
   boundary. Verify Del callbacks, held aliases and suspended users before
   reclaiming their payloads. Do not reuse IDs to save table space.
5. Test datum, obj and image views separately; world, area and turf views have
   different lifetime rules. Move confirmed-green cases into the main suite.

`state.rs::make_vars_list_with` now uses a weak counter-side identity lookup for
managed views instead of a counted `ObjSlot.fields` entry. `refcount.rs` normalizes
stored edges, query keys and candidate/root keys to the owner. Synthetic backing
lists do not become independent owning roots merely because their storage is
pinned. Completed owner destruction invalidates backing data and removes indexes.
The fix includes contained objects, not just directly deleted datums. Native cases
verify weak caching, multiple aliases, list/field/global storage, bad `del(view)`,
explicit deletion and sleep/resume. World/area/turf/client and other special-list
families have not been generalized by assumption.

## Gates before large-world reclamation

1. Extend the owner/view audit beyond the tested vars and contents families.
   Native object visual/appearance view tags route reference operations to their
   owner, whereas the corresponding turf tags are uncounted. Identify exact
   per-kind mappings and deletion rules before changing vis/overlay/verb/filter/dir
   storage; do not create counted owner/cache cycles.
2. Finish the Rust-local audit at every call back into DM. Use scoped roots where
   values have left a visited VM store; verify cancellation, errors and early exit.
3. Audit retain/release symmetry for appearance/animation snapshots and API holds;
   distinguish true ownership from weak indexes and serialized resource IDs.
4. Use the bounded, non-deleting candidate report described below to compare the
   counter/candidate path with a separate heap reachability traversal. Shared
   omissions in the root inventory can still fool both. This is diagnostic
   evidence, not proof that all candidate deletion is safe.
5. Run repeated offline large allocation/release batches with owner-specific
   survival and destruction assertions. Then perform an explicitly authorized
   controlled long-round test before changing the default gate.

## Non-deleting candidate report

`RUSTYOND_REFCOUNT_DRY_RUN=1` suppresses automatic reclamation for all world sizes,
including when `RUSTYOND_REFCOUNT_COLLAPSE=1` is also set. It does not suppress
explicit DM deletion. Reports inspect the most recent bounded queue sample,
compare direct/native root hits with a heap walk seeded from map, globals,
defaults and known engine owners, and write JSON to stderr. No report history is
retained in memory. The zero queue is cleared so a diagnostic run cannot build
an unlimited candidate backlog; it is not a simulation of cascaded collection.

Defaults are 32 reports, one per 1024 settle calls (including the first), and 64
queue entries inspected per report. `_LIMIT`, `_EVERY`, `_SAMPLE`, `_WALK_SLOTS`
and `_WALK_EDGES` appended to `RUSTYOND_REFCOUNT_DRY_RUN` control the limits.
Walk arrays are skipped above 1,000,000 object+list slots; traversal stops after
250,000 node/edge operations. The sample cap is 4096. Root enumeration itself is
still proportional to known root stores; these are not hard wall-clock limits.

`roots_readable` only establishes that the inspected stores could be borrowed.
`walk_complete` only establishes completion within the configured traversal
budget. Incomplete reachability is JSON null, never false. Neither field proves
the ownership inventory complete or labels an object safe to delete. Sampling
the newest entries can miss older candidates. Retained objects/lists still own
their outgoing values, so this diagnostic mode can change later DM counts and
must not be used to generate normal semantic oracle expectations.

`python tests/tools/check_root_report.py` compiles a tiny fixture and runs seven
headless release cases: default, explicitly disabled, enabled, collection
override, edge limit, slot limit and report limit. Default/disabled destroy the
same objects; all five enabled cases run zero automatic Del calls and preserve
the live global. The report limit and unknown truncated walks are asserted.
No server or DreamDaemon is started by this check.

## Newly confirmed interpreter root omission

The five cases in `tests/probes_pending/steproots` are separate from the green
default regression total. Before callback-argv ownership
was fixed, RustDream destroyed the detached mover during Cross and reported an
entry count of 2 versus DD's 4. Registering the builtin argument buffer fixes
survival inside Cross and raises the count to 3; it does not supply the missing
invocation scratch owner or its post-call release boundary. The new invocation
slots make the entry count match DD's 4 in all five cases, and the three
target-taking step checks now pass. Step and step_rand still differ after the
callback. A proposed unconditional Move old-location gate was rejected because
the direct-Move oracle contradicts it. Native step can select a four-argument
pixel-offset Move path; the exact remaining branch/lifetime difference is open.

The source identifies two invocation-local scratch Values, separate from
cache/cache_key, and counted argument arrays held by builtin callback dispatch.
Scratch operands can outlive a synchronous call and are replaced by later
instructions; a call-only pin would give incorrect release behavior. The native
root visitor includes these Values, and suspension/return clears them. The
reviewed rules and remaining writer inventory are in
[Interpreter scratch roots](INTERPRETER-ROOTS.md). This is the current fix
priority; the audit and large-world gate remain open.

## Invocation and allocation roots implemented

Scratch A/B have stack-allocated Cell storage registered for each active interpreter
invocation, scoped to its world. Nested invocations remain independently visible.
They are not cloned into pending frames. Reviewed GetVar/SetVar address modes,
step operands, comparisons, Test/type tests, LocateType, Throw/Del, common binary
and compound arithmetic update or transfer these owners. The old diagnostic
trace.aug_rhs approximation is removed. Numeric Mod/Pow and numeric compound
shift/modulo preserve B as native does; null compound-add transfers B into A.
This is not a claim that every specialized instruction branch has been covered.

Same-frame catch clears A while preserving B. Both the first sleep and a re-sleep
settle released invocation roots after persistent frame copies are queued. Normal
frame caches remain owned across sleep. New allocation and pending constructor
arguments now survive initializers; the constructor receives transferred argv,
and the allocation reference stays owned until the result is published. Explicit
deletion still invalidates the object. Ten scratch and three allocation oracle
checks cover these boundaries.

world.Error now runs before the failing frame, stack and A/B are cleaned up.
Its separate original exception holder stays rooted while the handler owns its
argument copy, and usr is forwarded. Per-invocation bookkeeping prevents duplicate
delivery after cleanup; native-opcode adapters keep their own error transport.
Unwound frames and discarded stacks queue their released values. Immediate
spawn registers its live parent, owns its child frame separately, and releases
the completed child's roots. Eight live oracle cases cover these boundaries.

## Remaining confirmed activation blocker: visual views

The source-derived `viewroots` reduction is 1/6: filters correctly do not retain
the owner, while overlays, underlays, verbs, vis_contents and vis_locs all destroy
their obj owner prematurely. Native direct views retain it. These cases are kept
outside the default green suite with generated oracle expectations intact.

[VIEW-ROOTS.md](VIEW-ROOTS.md) records the source tag/ownership table and concrete
design constraint: external owner-backed aliases must be distinct from internal
field/backing list references, or normalization creates an uncollectible cycle.
Property replacement, explicit deletion and native API conversion need coverage.
This is a demonstrated blocker to default large-world collection, not an unknown
RSS attribution or a reason to flip the gate optimistically.

## Offline large-world allocation/release check

`python tests/tools/check_large_roots.py` crosses the 200,000-slot gate using a
tiny headless fixture with 210,264 list slots, then releases four batches of 64
objects with list payloads, associations and spilled field vectors. It starts no
server or DreamDaemon. A live object is retained only through its vars view.

| Measurement | Collection disabled | Enabled | Enabled + reachability guard |
|---|---:|---:|---:|
| Destroyed batch objects | 0 | 256 | 256 |
| Live object slots | 258 | 2 | 2 |
| Dead list slots | 0 | 260 | 260 |
| List storage bytes | 12,184,320 | 7,987,968 | 7,987,968 |
| Field heap bytes | 24,744 | 168 | 168 |
| Association entries | 257 | 1 | 1 |

All three modes preserve the padding and vars-held object's payload/sentinel.
The enabled paths free 4,196,352 list-storage bytes and 24,576 field bytes while
keeping the same stable-ID table high-water mark. Counter, association-header
and object/list slot tables are not reclaimed by this test. Guard agreement
only checks known roots; shared omissions are still possible. These fixture
numbers are neither a production RSS prediction nor hours-long leak validation.

## Cache and destruction-boundary corrections

The frame cache and cached list key are owning Values, not borrowed identities.
They now participate consistently in count queries, candidate protection and the
independent walk. A seven-case native fixture covers replacement, cache-key
counts and sleep/resume. Bytecode GetVar/SetVar and cache-pop replacement settle
the old owner before the final member access; reentrant Del sees the assignment
operand still owned. Existing evaluation stacks are temporarily published to the
root visitor across this reentry without treating unpublication as a release.
Other reentrant opcode paths still need the invocation-scratch audit.

The earlier borrowed-cache workaround hid a second bug: automatic datum deletion
unconditionally cleared fields after a user Del override returned. Native keeps
those fields unless the default/parent Del is reached. The corrected path tracks
the persistent native deletion bias, suppresses repeated automatic dispatch,
permits later explicit cleanup, and reports the native DM-visible biased count.
The six-case `delownership` probe also distinguishes compiler-cleared locals from
actual destruction. This is intentional native retention, not memory RustDream
may reclaim just because the object is no longer reachable through DM locals.

These corrections improve lifetime correctness. They do not prove all root stores
covered, establish bounded long-round RSS, or justify enabling global collection.

## Separate memory work

Visual views now pass 20 native checks plus the matching forbidden-verbs-write
error. Weak builtin caches do not retain their owner; external aliases and user
fields do. Replacing overlays preserves a held alias, and owner deletion invalidates
the tested views. The pinned overlay-conversion temporary is removed.

The expanded large-world test creates 261 visual objects and 1,305 native-view
backings. Enabled and guarded modes preserve five view-held objects until their
aliases end, then leave zero view-owner entries, zero aliases and zero pins.
The post-boot variant loads the >210,000-slot padding in world.New and releases
the test objects after world.New returns, at tick 1; both modes finish at tick 4
with the same cleanup. This is a bounded fixture, not a production leak claim.

The separate mapped-step mismatch is over-retention: the runtime moves a
Cross-detached mover back onto the destination. The new named-local/direct-Move
cases demonstrate this even without temporary-object lifetime effects. Native
unblocked movement checks the old location, while a blocked-slide path can bypass
that guard. The exact branch distinction still needs implementation; a blanket
old-location guard is contradicted by the existing three-tile-map fixture.

Even correct collection will not shrink dense ID tables below their historic high
water mark. Page-backed storage or another stable-ID indirection needs its own
measurement and API design. Interned text, public icon/resource values and retired
infinite animations also have separate lifetime policies. The 64 MiB decoded cache
limit covers only retained immutable decodes, not every live icon allocation.

Memory reports now include `object_field_heap_bytes` and
`object_field_spare_bytes`, separately from inline `object_table_bytes`. A regression
distinguishes clearing a dense field vector from actually releasing its capacity.
Counter reports include `view_alias_entries`, `view_alias_capacity`,
`view_cache_entries` and `view_cache_capacity`. A copied, isolated fixture running
one headless tick produced the new fields (24 object slots, 72 field-heap bytes,
zero spare bytes, one active view alias/cache). It is not a game-memory benchmark.
Association-tree/allocator overhead is still not fully accounted for. Do not
attribute the remaining GiBs or promise a reduction without those measurements.

## Validation for the implemented fixes

- Visual-view release build PASS; full release units: 349 PASS, 4 ignored.
  Differential: checks=2675 PASS=2612 FAIL=0 N-A=63 OTHER=0. OpenDream: PASS=476,
  NA_ORACLE=1, SKIP_COMPILE=47, SKIP_FLAG=169. Six offline large-world modes,
  two bounded post-boot modes and seven non-deleting report modes pass.
  Mapped step remains 3/7, including the two new location regressions.

- Error/caller/spawn owner release build: PASS; full release units: 348 PASS,
  4 ignored. Differential: checks=2654 PASS=2592 FAIL=0 N-A=62 OTHER=0.
  OpenDream: PASS=476, NA_ORACLE=1, SKIP_COMPILE=47, SKIP_FLAG=169. Seven bounded
  report modes and large-world disabled/enabled/guarded checks pass. Separate
  pending checks: step 3/5; visual views 1/6. No production server was started.
- Invocation/allocation release build: PASS; full release units: 348 PASS,
  4 ignored. Full differential: checks=2646 PASS=2584 FAIL=0 N-A=62 OTHER=0.
  OpenDream: PASS=476, NA_ORACLE=1, SKIP_COMPILE=47, SKIP_FLAG=169. Seven bounded
  report modes and the three large-world allocation modes pass. No production run.
- Callback/cache/destruction release build: PASS; full release units: 346 PASS,
  4 ignored. Focused native checks: 98/98. Full differential:
  checks=2630 PASS=2568 FAIL=0 N-A=62 OTHER=0. OpenDream: PASS=476,
  NA_ORACLE=1, SKIP_COMPILE=47, SKIP_FLAG=169. Seven offline non-deleting report
  modes pass. The separate pending scratch fixture is 0/5, with the remaining
  count/release mismatches shown above. No production run was performed.
- Latest contents/root-scan release build: PASS; full unit suite: 342 PASS,
  4 ignored. Focused DD checks: 79/79. Full differential:
  checks=2614 PASS=2552 FAIL=0 N-A=62 OTHER=0. OpenDream remains PASS=476,
  NA_ORACLE=1, SKIP_COMPILE=47, SKIP_FLAG=169. No production run was performed.
- Owner fix release build: PASS; full unit suite: 339 PASS, 4 ignored. With the
  additional allocation-accounting regression: 340 PASS, 4 ignored.
- Focused owner/count/deletion checks: 62/62 matched fresh DD oracles; the new
  vars ownership fixture is 11/11.
- Full differential at the owner fix: checks=2586 PASS=2524 FAIL=0 N-A=62 OTHER=0.
- OpenDream: PASS=476, NA_ORACLE=1, SKIP_COMPILE=47, SKIP_FLAG=169.
- Hidden synthetic-client input smoke: four complete command timelines. This is
  a connection/instrumentation regression, not a production-round test.
- The concurrently merged portability change only adds explicit static lifetimes
  to a constant and adjusts the launcher/docs; merged HEAD passes release checking.

The former standalone vars mismatch is resolved and has automated coverage.
Root completeness and long-round stability remain unproven; the audit goal is active.

## Container-release checkpoint, 2026-12-03

Commits f49c0c2 and e22fc96 correct indexed operand lifetimes, ordinary association
key counts, synchronous nested releases, the native list-call release boundary
and mob.group ownership. Pending detached payloads retain their existing edges
until their turn; nested callbacks cannot consume an outer destructor's siblings.
The independent walker includes these detached edges and native retained Values.
Reports separate pending_list_releases from retained_native_values.

BYOND 516 itself retains keys when an alist is destroyed and retains the popped
RHS when an indexed setter throws. These are source-reviewed and oracle-tested;
the runtime tracks them explicitly, and explicit deletion invalidates the records.
Cut/Remove release alist keys normally. Do not remove these native retains merely
to improve a memory number.

Validation: 352 release units, 2631 differential passes / zero failures, 476
OpenDream passes. All 24 focused new DD checks pass (19 promoted, five opt-in
large-world checks). Six offline, two post-boot and seven report modes pass.
The 300-second full-game run reclaimed 1,631,077 objects/lists cumulatively by its
last settle sample and reached area LateInitialize at tick 2202; the wall guard
stopped it before MC returned. RSS was 1.93 GiB with 12 z planes. Its four runtime
lines were profiler warnings, not a new game error class. This does not close
the production gate; a watched completion run is still required.

Remaining direct-view parity includes client screen/images link ownership and
world/global proxy count semantics. Client objects are excluded from automatic
zero-count deletion, so the former is also an explicit-disconnection cleanup
question; these cases must not be described as already verified. Stable-ID
tables still retain their historical high-water storage after payload collection.

The subsequent 600-second-ceiling run ended at the separate 3000-tick MC timeout,
422 seconds, in air.setup_allturfs -> stoplag. Of 136 entered subsystems, 135 had
initialized; it did not fail a frame or trigger the memory guard. Last memory
sample: 247,095 dead object slots, 2,079,772 dead lists, RSS 2.35 GiB, zero pending
list releases/deferred candidates/native-retain records. Ten errors collapse to
two existing profiler-warning fingerprints. A new conditional-MC run retains
the 600-second wall ceiling with a larger tick timeout because the source loop
legitimately yields on CHECK_TICK; it is not being declared successful early.

## Full-game completion and default path

The larger conditional-MC timeout completed, rather than merely reaching a fixed
tick: MC tick 3302, 455.365 seconds, normal exit after tick 3307. The source-reviewed
air turf loops finished. All 140 audited subsystems initialized; there were zero
reagent errors and nine events in three existing fingerprints (eight profiler
warnings, one blocked shell call). Post-MC audit recorded 25 subsystem fire entries,
last at tick 3305. The master_ready sample used 2,592,542,720 bytes RSS and
2,884,444,160 private bytes; the last detailed sample contained 264,177 dead objects
and 2,375,693 dead lists, with no queued/deferred/pending release work or
native-retain records.
No listener was opened.

The normal large-world path is now enabled. Explicit COLLAPSE=0 and dry-run/guard
diagnostics remain. Default-mode regressions compare identical payload and
retained-alias assertions against explicit enablement and the independent guard:
eight offline modes, three bounded post-boot modes and seven report modes pass.
The combined release has 357 passing units (four ignored), 2636 differential passes
(zero failures, 63 N/A), and a normal default-mode Runtime Station completion at
tick 560 / 77.626 seconds. Five largeexit checks are promoted to the ordinary suite.

The gate concerns release safety and payload/metadata cleanup after boot.
Dense historical ID storage, client/world view parity noted above, large active
appearance graphs and long-round churn remain follow-up work. The observed full
boot is slower than the earlier gated reference; generated content and release
behavior differ, so no controlled performance ratio is claimed. Native-root
indexing reduced its measured scan component, but ordinary root scans still cost
time and must be profiled before promising a faster collection-enabled boot.

DD-backed account implementation proceeded in parallel and passed native local
stock-client handoff/reconnect and unsigned-guest checks. Remote-WAN acceptance
is not established; see tools/dd_auth/README.md.
