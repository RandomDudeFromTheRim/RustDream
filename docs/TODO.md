# TODO — ordered, faithful only

## Focused production placement milestone (2026-11-16)

1. Trace the Kilo marker path between `New` and `load_map`. Master is
   still waiting for those markers at tick 300 after the spawn fix.
   Verify the production mobile docking port and its turf in both engines
   before pinning the disposable round fixture to its coordinates.
2. Capture 26 awake ticks of matched cadence, a measured damage result,
   and the scripted non-idle soak on the disposable build.
3. Keep 2 GiB as the normal boot regression guard. The 4 GiB and
   600-second override was set per process to measure production z-level
   growth past the normal guard.

Parked for a later round are the remaining opcodes, icon animation
delays, image appearance donor coverage, Linux HTML verification, and
per-turf memory optimization. Sparse per-object fields and shared class
defaults are candidates for the memory work.

## Current priorities after isolated ship import parity (2026-11-16)

1. Track the lifecycle of the four NanoBead ship-upgrade map roots that
   remain alive after the isolated import. The cache, all 437 tile rows,
   mobile port and all other object type counts agree.
2. Continue oracle-covered opcode batches with Num2TextSigFigs,
   RefCount, NewAlist, Params2List, and CallSelfArgs. Track Insert
   animation delays alongside DMI timing support and extend image
   appearance donor coverage. Keep the production 2 GiB guard visible.
   The current run crosses it while allocating z5, before round-start
   ship placement.
3. Verify a round-start ship coordinate under both runtimes before
   compiling the cadence and damage fixture. The verified isolated
   coordinate at (46,32,2) is specific to the loader audit.
4. Run the paired cadence and damage checks, then the non-idle soak.
   Performance remains deferred.

## Current priorities after the regex and z-dispatch fixes (2026-11-16)

1. Trace the DMM model member and attributes lists for one Goon tile.
   The parser computes 19x11 and transit allocation returns an object.
   Each tile then triggers null attributes and baseturfs, and no mobile
   docking port is found. Reduce that import path to a live oracle.
2. Continue opcode coverage with ShiftIcon, IconScale, IconCrop and
   other icon operations. NewAlist still aborts the static bootstrap at
   word 45,305 after the map regex globals have been initialized.
   Keep an oracle and guarded game boot per batch.
3. Verify a ship turf in both runtimes and compile the disposable cadence
   and damage fixture. Record same-build cadence, live damage and a clean
   playing audit before the non-idle soak or performance work.

## Current priorities after the boot stall fix (2026-11-16)

1. Implement and oracle-check the regex functionality used by the DMM
   reader. Start with audit/probes_mapping/size_regex, then trace any
   remaining transit reservation or map placement failure.
2. Verify a ship turf under both runtimes. Compile the single disposable
   DME with cadence hooks and the damage fixture. Complete the common
   26-tick window, damage check and scripted soak.
3. Implement NewAlist using the existing numeric key oracle and rerun the
   guarded idle fire regression. Performance follows the non-idle soak.

## Current priorities after area/GUID clearance (2026-11-16)

1. Trace the boot that exceeds 486 wall seconds before Master readiness after
   the variadic argument fix. Verify hull placement and use an actual Voidcrew
   ship turf in the disposable build under audit/probes_round.
2. Implement NewAlist using the recorded numeric key, Copy, membership and
   iteration oracle. Preserve the ordinary list paths in the differential
   harness.
3. Compile one disposable instrumented game build after the smoke coordinate
   is verified. Capture a 26-tick DD/Rust cadence table, record damage in
   both runs and check the playing-to-end audit.
4. After the damage case passes, run the eventful soak, classify error
   chains and run the idle fire regression. Keep performance work deferred
   until the non-idle soak.

## Current priorities (2026-11-16)

1. Preserve the 12,000-tick firing result. Compare queue and fire cadence
   against a DD game build with matching opt-in audit hooks. The same-DMB
   DD capture confirms at least 26 awake post-init ticks and asset subsystem
   firing but has no per-tick queue trace.
2. Trace Overmap's unique nearstation area registration. The mapped
   area-transfer and maxz reductions pass, and the game still raised 2,346
   errors at the transfer chain in the follow-up audit.
3. Implement GUID's live world.contents view using the recorded oracle
   reduction. Probe NewAlist separately for numeric keys and ordinary list
   interactions. The latest boot cleared the duplicate sign warnings.
4. Build the disposable explosion fixture on a verified ship coordinate,
   record actual damage, then run the scripted non-idle soak. Classify
   remaining Copy and signal chains using the latest boot.
5. Measure steady-state performance after the scripted soak and comparable
   DD instrumentation are available.

The following sections retain the previous audit and investigation order.

## Current priorities (2026-11-15; supersedes the handover list below)

The full DreamDaemon boot capture is documented in STATUS. Obtain an observed
26-tick post-init window before declaring steady-state parity. Keep the
no-client, offline world setting explicit in comparisons. TTS failure is shared.

### Headless round milestone

1. The real ticker reached playing and `setup_done` at tick 30 without clients
   and completed 20 additional ticks. Use the round audit to reduce the 186
   setup errors and verify a ship turf after area and z-level support is ready.
2. Compile the test build with `audit/probes_round/explosion.dm` and run it
   under both runtimes. The scenario spawns a mob and damageable fixture,
   invokes the game's explosion proc and checks damage after the queue drains.
   Use the Rust log checker for the clean simulation window assertion.
3. The ten-minute idle soak completed with three post-setup errors. Master
   still checked the queue at tick 12,030, with no subsystem fire entries
   after tick 1,220. Diagnose that gap before interpreting steady-state
   timings. Then run 10–30 simulated minutes with scripted events and collect
   per-tick fingerprints and hard crashes.
4. Measure boot-to-Master and steady-state tick time across three comparable
   runs once the scripted round is playable and has a DD reference.

### Remaining parity chains

1. **Overmap area and lighting**: Mapped replacement preserves the area during
   `/turf/Initialize`. The next failure is in
   `ChangeTurf → set_turf_to_area → change_area`. Trace registration of
   `GLOB.areas_by_type[/area/space/nearstation]` and reduce the missing destination
   to an oracle probe. Lighting also reaches missing `ismovable` (`0x149`).
2. **Tile asset/callback recursion**: Resolve the
   `assets → populate_rtd_datums → tile Initialize → seeds Copy` chain that ends
   at the depth guard. Test dispatch and receiver selection in a focused probe.
3. **Genesis warnings**: Probe the duplicate `sign_change_name` messages and
   initial typepath values. The named constructor fix cleared the stack-recipe
   group. Follow the other Genesis fingerprints in the boot audit.
4. **Remaining image and icon operations**: The greyscale blend-mode lookup
   and JSON key warnings are both at zero after static initialization and
   associative subtraction fixes. Reduce the global initializer's missing
   `NewImage` (`0x61`) and verify dynamic icon serialization, animation metadata
   and remaining fishing operations with focused probes.
5. **Profiling**: Start with per-proc and per-subsystem attribution on a verified
   boot. The median runs establish wall time. Keep spatial edge cases outside
   the current boot blockers.

## Old handover priorities (kept for history)

Implement and oracle-check the object `.vars` intrinsic before rechecking the
reagent registry. With procedure-level error containment, the managed global
initializer runner now fails on `Cannot read null.len` before its initializer
loop. Genesis returns because its caller survives this error.

1. Implement and oracle-check IconBlend, the current Genesis blocker.
   `init_holographic_window` loads the grille and window DMI states and
   blends the window onto the grille with `ICON_OVERLAY`. Then verify
   the full-game registry is populated. The audit proves the registry
   initializer is skipped after the icon error. The compiled path uses
   `New 2` on the text type `/icon` with an RSC resource (tag 0x0C) and a
   state name. The runtime needs resource lookup, DMI state selection and
   pixel-backed icon values before applying the blend.
2. Use `--boot --until-mc 300 --serve 4` to run through Master.Initialize
   and four additional ticks. Run three comparable boots for median
   wall time, index costs and location mutation counts. Attribute proc and
   subsystem time after confirming the game reaches the same boot milestones.
3. Keep the spatial edge cases deferred while boot is blocked.

Rules: every item must be grounded in (a) real dmb/libbyond evidence, (b) real BYOND
behaviour via the `dd.exe`/`dm.exe` oracle, or (c) our compiled probes. No fallbacks,
no blocking hacks, no "close enough". See `FAITHFULNESS.md`.

## P0 — unblock boot (Genesis)
1. **Fix the call-stack accounting / entire-chain suspension.**
   Evidence: crash-time `call_stack` depths are 5 and 11 for what must be depth 2, with
   impossible parents (`disease/Copy`, `parallax/set_random_parallax_layer`); frames leak.
   - Audit every `call_stack.borrow_mut().push` for returns that skip the matching pop
     (e.g. `?` after push).
   - Then implement faithful `sleep`: suspend the **whole caller chain**, capture each
     frame's `(words, pc, stack, Frame)` plus call-stack, store `wake_tick`; scheduler
     resumes the chain in order and returns the callee result to the caller frame.
     Natives: per-proc tick countdown, `-1` sentinel, no thread sleeping.
2. **GLOB double-init.** With `Master/New` proven single-shot (parent `/world/proc/Genesis`,
   depth 1), `global_vars/New` still runs twice. After (1) is fixed, re-trace with the
   `[gvnewop]` diagnostic; if it persists, instrument the exact Master/New bytecode pc and
   the `GLOB` global read at that pc (suspect `Var::Global` write/read or re-entrant
   `Initialize()` path via `InitGlobal*`).
3. After Genesis passes: expect `subsystem_Init > 0`, `subsystem_fire > 0`; use
   `run_server.cmd` + `--serve` to mass-catch missing opcodes/natives and fix in order.

## P1 — missing natives / VM semantics (known, with evidence)
- **`.vars` builtin** (assoc `name -> value` of an object; needed by `global_vars/New`,
  `Initialize` warning "Expected 0 got null", VV/admin code). Must return a **copy-safe**
  assoc list built from `obj.fields` using strings, including class defaults.
- **`params` global list** (world params from daemon command line; map selection etc.).
- Remove the dead `type2top` builtin shim (it is a DM proc, not a native).
- Review builtin predicates (`ispath/islist/istype/...`) against real BYOND edge cases
  (`istype` on typepaths vs objects; `ispath` on object refs).
- Audit dumped/implied opcodes flagged by `--serve`: each new one needs a dmb/spec-grounded
  implementation, not a stub.

## P2 — correctness sweeps
- `Turn` direction convention verification against a probe (listed as unverified).
- `world.time`/`tick_lag`/`fps` semantics: scheduler must advance `world.time` by tick_lag
  (deciseconds) per tick, not by 1 arbitrary unit.
- `spawn(n)` semantics: delay + independent chain (mirror waitfor task path).
- `call_ext`/`CallLib` and `fexists` auxtools shim: document as intentional compatibility
  shims (they are the ONE allowed deviation, and must stay isolated + documented).
- `qdel`/`del` semantics: current Del is tolerant/no-op-ish; implement deferred delete
  (`QDEL_IN` tasks) faithfully when the queue matters.

## P3 — process/tooling
- Add a "boot snapshot" script: run `dd.exe` on `G:\Voidcrew-mothgen\tgstation.dmb`
  (cwd = game dir, `-trusted -verbose`) and capture output up to
  "Initializations complete!" as the reference trace; diff our `--serve` log against it
  (line ordering + first divergence).
- Keep `run_probes` green at 16/16 after every change; extend it with new verified probes
  (waitfor ordering probe, sleep-nesting ordering probe, `.vars` probe, params probe).
- Native-inspection snippets (capstone + ELF symtab) live in `tools/`; reuse them instead
  of guessing.

## Definition of done for the objective
`run_server.cmd` boots the real `tgstation.dmb` through `Genesis` → `world/New` →
`Master.Initialize` → all subsystems `Initialize()` → scheduler `fire()` ticks, with no
unimplemented opcodes on that path, all behaviour grounded in libbyond/dmb/oracle evidence,
and the 16+ probe suite green.

---

## ADDENDUM 2026-11-13 - probe/typekey byte-level evidence (not yet fixed)

Attempted the "generic (vgen>=516, low rhs) class-entry overrides" fix. Empirical findings
from `probe/typekey/t2.dmb` (header `world bin v516` + `min compatibility v514 468`,
`large=false`, classes@0x38 count=27, entries start 0x3A, strings@0x64d, lists@0x2088,
vars@0x381c):

- Class entries in this profile are **56 bytes** (our generic branch consumes 56 and reads
  sane names/parents: class0 `/datum/config_entry/str_list/motd` parent 1, class1
  `/datum/config_entry/str_list` parent 2, class2 `/datum/config_entry` parent 3 `/datum`).
  The old "38-byte RHS=468" note in `dmb-format.md` does not match this file.
- Field walk (narrow ids = u16) that matched the data:
  `6 ids, u8 dir, u8 special, id text, id suffix, u32 flags, id verb, id proc,
   id initializer, id initializedVars, id varTable, u32 unknown, 6 ids (tail),
   f32 layer, u16, u16` = 56 bytes.
- The 6-id tail starts at byte **0x24**; the entry's list reference is `tail[3]`
  at byte **0x2A** (NOT tail[4], which is what the generic branch currently reads).
- That single list is **combined**: it holds both own-var declarations `(varId, 0)` and
  real overrides `(varId, ValueWords...)`.
  Verified:
  - class1 str_list: list id 0x26 = `[180, 0x20, 1]` -> `abstract_type = class 1`
    (= `/datum/config_entry/str_list`, exactly the oracle expectation)
  - class2 config_entry: list id 0x27 = `[180, 0]` -> own-var declaration, value from
    vars-table entry 180 (= `abstract_type` var index).
  - motd class: tail[3] = 0xFFFF (no list).
- Attempted wiring (overrides = tail_ids[3]; defaults builder treats `(varId,0)` as
  "use vars-table/global default") did NOT fix the probe: `abstractcheck` stayed 2 and
  `initval` returned tag 0x20 data=0; the 16-probe suite dropped to 14/16. Reverted
  (tree clean at `32768d3` + docs).
- Likely remaining issue is in the defaults *application* for this profile (globals[180]
  / Initial() subject resolution / chain merge), not in locating the list. Next session
  should instrument the built `class_defaults` rows for classes 0/1/2 and the
  `globals[180]` value, then re-apply the tail[3] wiring only once the merge is proven
  correct against `probe/typekey` (abstractcheck=1, initval=class 1).

## Next (after 2026-11-14 evening round)

Priority order for full tgstation boot:
1. **Spatial opcodes + map index** (largest boot blocker): `GetStep 0x90`, `GetDist 0x95`, `GetDir 0x96`, `LocateType 0x97`, `LocatePos 0x5A`, `Range 0x59`, `Step 0x86`, `view/oview/range/orange` iteration kinds 6/7/8/13/14/19. Needs a turf grid `(x,y,z)->turf object` plus object->turf `loc` chain in the Vm (main already builds `cell_turf` while loading the map; store dims + cell->turf and a reverse turf->coords map).
2. **`world` intrinsic object**: `AM_WORLD` currently yields null; `world.time`, `world.tick_lag`, `world.name`, `world.port`, `world.maxx/maxy/maxz` etc. are read/written all over tg (world vars object with defaults; update `time` each tick).
3. **`args`/`caller`/`callee` access modifiers** (AM_ARGS 936 sites etc.), and `.vars` alias view for objects (`d.vars["x"] = 21` must write `d.x`).
4. **List model refactor to BYOND semantics**: assoc values are attached to items (not a separate map). Fixes `.len`, numeric indexing into assoc lists, for-in key/value, `Copy/Cut` preserving assoc, `in`, Join semantics. Currently assoc is split positional Vec + map, which works for common cases only.
5. **Remaining opcode gaps** from `docs/audit/opcodes_missing.md`: `FList 0xAC`, `CKey 0xA8`, `Params2List 0xB8`, `NewAlist 0x17C`, `image 0x61/D3/D4`, `MatrixNew 0x12A`, `Rgb/Rgba/RgbEx`, `Sin2/Cos2/Tan2`, `SetCacheJmpIfNull 0x13D`, `Spawn 0x25` (parent/child inverted), ForRange fractional/reversed bounds, call arglist `65535` marker, `Text2NumRadix 0x158`, `KeyValueIter` filters.
6. **Genesis crash**: `init_crafting_recipes` -> `/datum/crafting_recipe/stack/New` CRASH "Invalid stack recipe type41" (object render + likely missing `fexists`/assoc behavior); investigate after list model refactor.
7. **Performance**: full boot currently takes minutes; profile hot procs (e.g. `/datum/controller/subsystem/assets/Initialize`) once correctness is better.
8. Keep `audit/probes_diff/run_diff.ps1` green (currently 90/95) and add probes for spatial/world/args/list-model as they are implemented.

## Next (after spatial round)

1. **Spatial fidelity follow-up**: expand the passing mapped oracle pack to pathfinding costs and tie-breaking, multi-obstacle visibility, movement callbacks, and replacement or stacked turfs.
2. **Boot profiling**: the spatial index eliminates whole-object scans from `range/block/view`. Profile the remaining 6M DM proc calls per 12 ticks independently of the spatial query benchmark.
3. **Reagent/list-object crash** (78x "Invalid reagent found ... type41"): diagnose with a probe; likely assoc-list split model and/or `ispath`/`typesof` on typepaths; then the full assoc model refactor.
4. Remaining boot opcodes: `FList 0xAC` (ticker/title), `CKey 0xA8`, `Params2List 0xB8`, `NewAlist 0x17C`, `Text2NumRadix 0x158`.
5. Genesis crafting-recipe CRASH (`init_crafting_recipes` -> `/datum/crafting_recipe/stack/New`, "Invalid stack recipe type41") - separate from spatial; trace after list model.
6. World intrinsic object (`world.time/tick_lag/...`), args/caller/callee, `.vars` alias view, then tier-C opcode batches.
