# Engine ownership audit

Status: in progress, 2026-12-02. This is an ownership inventory and evidence log,
not a claim that large-world reclamation is safe or long-round memory is bounded.
The large-world collapse gate stays disabled by default. No production server was
started for this audit.

## The distinction that matters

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
| Current frame locals, args, src/usr/dot, operand stack | Direct frame/stack scan; realized args list visited separately | Frame/root slot release | Existing refcount probes |
| Active caller frames | `ActiveFrame` guards | Call return | Existing caller tests |
| Suspended tasks, prompts, constant resume results | TaskQueue visitor, `PromptWait`, `PushConst` | Resume/cancel and continuation release | Existing sleep/prompt coverage; cancellation permutations remain |
| Resuming callers' operand stacks | Scoped native roots, in addition to `ActiveFrame` | End of execution slice | New `resleeproots` T2 matches DD |
| Iterator snapshots, cached list keys, realized args | Frame native visitor | Frame release | Inspected; more alias/mutation tests desirable |
| Savefile read/write alias caches | Operation value visitor | Outermost operation completion or handle removal queues released roots | Fixed; new `savefileroots` matches DD |
| Pending engine callback results | Lifecycle queue visitor | Transferred to scoped batch roots until consumer finishes | Fixed; scoped-root unit regression |
| Values held by reentrant Rust scopes | `NativeRootScopes` tied to the world/counter lifetime | Guard drop unregisters and queues zero-count values | Added; nested ownership/borrow/release unit regression |
| Byondapi args, awaited results, persistent/temporary values | Native visitor | Context/await completion, release, tick boundary | Borrow failure now explicitly makes scan incomplete |
| Regex cursor | Native visitor | Cursor replacement/removal | Borrow failure now explicitly makes scan incomplete; cursor is currently a text value |
| Queued VM client-image snapshots | Native visitor over snapshot fields | Event consumption/disconnect | Inspected; transfer into network-local snapshots needs an explicit no-reentry/ownership review |
| Interned appearance fields, VM animation endpoints | Maintained retain/release calls; pinned derived lists | Step replacement/pruning or world lifetime | Inspected; public appearance/icon reclamation still unresolved |
| Pinned native lists | Pin set | List kill | Dead pin entries now removed; excess set capacity reduced |
| Object vars views | Synthetic list plus memo in owner's fields | Not equivalent to native owner-specific reference handling | Confirmed mismatch; blocks wider collapse |
| Contents/vis/overlay/verb/filter/dir views | Mixed lists, pins and owner-ID maps | Owner/view-specific | Must classify individually; do not assume datum.vars rule applies to every view |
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

The partial-scan rule covers native stores using fallible borrows, including the
Byondapi and regex stores. Other root visitors still use infallible borrows;
their reentrancy rules need testing. Neither a borrow panic nor a partial scan is
evidence that a value is unreachable.

## Confirmed blocker: views retain their owner

Native datum `.vars` values are owner-specific views. The getter and reference
dispatch at `0x1015ad50`, `0x10224600`, `0x10223d50` show owner retention; the
reference-erasure paths `0x10155d10`/`0x10156440` cover invalidation on deletion.
These are behavior findings from the separate source workspace, not copied code.

Run the standalone evidence fixture, outside the green differential catalogue:

```powershell
python tools/scripts/dd_world.py tests/dd_worlds/root_views --ours release
```

The helper returns before checking final destruction, eliminating temporary frame
cache ownership from the observation:

| Observation | DD 516.1667 | Current RustDream |
|---|---|---|
| Datum survives while `.vars` is held | yes | no |
| Its declared value remains readable | yes | no |
| Datum is destroyed after the helper releases the view | yes | yes, but prematurely |

The same fixture checks a prepared database query after dropping the ordinary
database variable. Both currently return row 1 and value 17. This positive case
does not establish wrapper destruction or explicit Close semantics. Native
query association/finalization (`0x102bc780`, `0x102bc920`, `0x102bc820`) retains
and releases the underlying connection separately from the outer DM wrapper.

### Required view fix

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

Concrete implementation boundaries: `state.rs::make_vars_list_with` currently
stores the memo as a counted `ObjSlot.fields` entry, while `VarProxy::Obj` stores
an uncounted owner ID. Move identity caching out of counted fields, then define
view-owner normalization for counter updates, query keys and candidate/root keys
in `refcount.rs`. List operations still need a valid view backing; completed owner
destruction must invalidate it and remove indexes in the deletion path. Test weak
cache identity, multiple view aliases, nesting in ordinary lists/fields, explicit
deletion and sleep/resume. Do not repair only the direct-local-variable example.

## Gates before large-world reclamation

1. Fix and verify the owner/view model above.
2. Finish the Rust-local audit at every call back into DM. Use scoped roots where
   values have left a visited VM store; verify cancellation, errors and early exit.
3. Audit retain/release symmetry for appearance/animation snapshots and API holds;
   distinguish true ownership from weak indexes and serialized resource IDs.
4. Add a bounded, non-deleting candidate report and compare candidates against an
   independently seeded reachability walk. Existing `RUSTYOND_REFCOUNT_GUARD`
   protects candidates but is not that non-deleting mode; do not describe it as one.
5. Run repeated offline large allocation/release batches with owner-specific
   survival and destruction assertions. Then perform an explicitly authorized
   controlled long-round test before changing the default gate.

## Separate memory work

Even correct collection will not shrink dense ID tables below their historic high
water mark. Page-backed storage or another stable-ID indirection needs its own
measurement and API design. Interned text, public icon/resource values and retired
infinite animations also have separate lifetime policies. The 64 MiB decoded cache
limit covers only retained immutable decodes, not every live icon allocation.

Existing memory reports omit the heap capacity behind dense object fields and do
not fully count association-tree/allocator overhead. Add those measurements before
attributing the remaining GiBs or promising a specific memory reduction.

## Validation for the implemented fixes

- Release build: PASS; full unit suite: 338 PASS, 4 ignored.
- Focused lifetime probes: 40/40 matched fresh DD oracles.
- Full differential: checks=2575 PASS=2513 FAIL=0 N-A=62 OTHER=0.
- OpenDream: PASS=476, NA_ORACLE=1, SKIP_COMPILE=47, SKIP_FLAG=169.
- Hidden synthetic-client input smoke: four complete command timelines. This is
  a connection/instrumentation regression, not a production-round test.
- The concurrently merged portability change only adds explicit static lifetimes
  to a constant and adjusts the launcher/docs; merged HEAD passes release checking.

The standalone owner-view fixture remains a known mismatch and is not included
among passing checks. Root completeness and long-round stability remain unproven.
