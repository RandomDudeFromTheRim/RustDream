# RUNTIME STATUS — 2026-11-17

## START HERE (latest, 2026-11-17 evening)

**Goal:** /tg/station running on this runtime, with stock DreamSeeker connecting. The
runtime must be **64-bit**; 32-bit builds are ruled out.

**Environment:**
- /tg/station checkout: `C:\Users\viher\Documents\GitHub\SS13\tgstation`, compiled with
  BYOND 516.1667 through `BUILD.cmd`, which defines `CBT` (or `dm.exe -DCBT tgstation.dme`).
  Always build with `CBT`: without it, 144 `MAP_SWITCH` uses compile to map-editor values.
- 64-bit rust_g is in place: `rust_g64.dll` plus `rust_g64.pdb` (rust_g 7.0.0, checksums
  verified) next to tgstation's `rust_g.dll`.
- Reverse-engineering workspace: `C:\Users\viher\Documents\GitHub\SS13\byond-re`. It is
  local-only, never pushed, and its README has the clean-room rules. Decompilation is
  paused; resume from `ghidra/annotated/PROGRESS.md`, "Resume here".

**Boot test** (5 minutes, 300 s wall limit), run from the tgstation folder:
`target\release\byond-dmb.exe tgstation.dmb --auto --boot --until-mc 3000 --quiet`.
Add `DM_DEBUG_CALLEXT=1` to log every `call_ext` argument and result, and
`RUST_BACKTRACE=1` for symbolized rust_g panics.

| Commit | Change | /tg/station runtime errors in 300 s |
|---|---|---|
| `ead96e3` | baseline after the split | 1,025 |
| `4651ba7` | real native libraries for `call_ext` (`src/runtime/native.rs`; `rust_g` resolves to `rust_g64.dll` first) | 785 (all 223 DMI-metadata errors gone) |
| `10b63f3` | `world.system_type` = "MS Windows" / "UNIX" (checked against DD) | ~800 (window noise; tgstation now picks the right library names) |
| `4afd7c1` | `istype(x, /list)` and implicit `istype(L)` matched any non-null value; fixed. This caused the rust_g GAGS panics. | **751** |
| `b4e861e` | real `try`/`catch`/`throw` (they were no-ops) and list index bounds checks; OpenDream corpus harness at 294/467 (`docs/audit/OPENDREAM-CORPUS-2026-11-17.md`); audit refresh in `docs/audit/REFRESH-2026-11-17.md` | 742 |

At `b4e861e` the 300 s wall limit expires inside `/datum/component/proc/_GetInverseTypeList`
(tick 145, reached from `paradox_clone/get_preview_icon` → `_AddComponent`), so that loop is
now the boot blocker. The error mix is otherwise unchanged.

**Next commit: `T::parent_type` / `T::type` fixed, and the MC initializes for the first
time.** `T::var` compiles to `initial(var)` on the type in the cache. rustyond looked for
`type`/`parent_type` in the class's default-var table, didn't find them there, and returned
null, so `_GetInverseTypeList`'s `while (current_type != /datum/component)` never ended.
Checked against dd.exe on root, bare, overridden-`parent_type` and instance cases. The boot
now logs `MC initialized at tick 151, wall_seconds=92.806`: 75 subsystems initialize and 22
subsystem fires run within 300 s. The error count is not comparable with the rows above,
because the boot now runs far more code: 179,475 errors in 300 s.

**Then: built-in movement procs behind `..()`.** A `..()` with no DM parent now runs BYOND's
built-in proc for `Move`, `Enter`, `Exit`, `Cross`, `Uncross`, `Entered`, `Exited`, `Crossed`,
`Uncrossed` and `Bump` (`src/runtime/movement.rs`), and so does a call to one of those procs on
an atom with no DM override. `step()` now goes through the `Move` proc instead of setting `loc`.
Hook order, arguments and return values match dd.exe in a probe that traces every hook.
During a boot, the `..()` calls with no DM parent are almost all `/datum/X/New`, whose built-in
does nothing and returns null, so boot behaviour barely moves: MC initialized at tick 135
(81.9 s), with 178,082 errors in 300 s. Client and world built-ins (`/client/New` → `mob.Login`,
`/client/Topic`, `/client/Move`, `/world/Reboot`, ...) are still null. They belong with real
connection handling: `src/main.rs` currently fakes `/client/New` for tg.
`world.movement_mode` reads null instead of 0.

Top errors now:
1. `Lighting object created in nullspace` ×85,583 (`_stack_trace`) and `null.moles` ×85,566
   (`/datum/gas_mixture/proc/compare`). Both are per-turf. The likely suspect is `..()`
   with no DM parent (from `docs/audit/REFRESH-2026-11-17.md`, unverified): built-in
   `/atom/movable/New(loc)` and `Move` never run, so `loc` is never set.
2. `unimplemented opcode 0x15F` SpliceText ×2,813 (`get_decal_info`, `get_design_id`), then
   0xB0 Index ×140 (`icon2base64`), 0x158 Text2NumRadix ×111, 0x186 Sign ×101
   (`cmp_quirk_asc`), 0x178 RefCount ×5 (`garbage/HandleQueue`), 0x164 Gradient ×5 and
   0x98 Shell ×1.
3. `null.appearance` ×2,316, `Invalid sprite_name ""` ×1,251 (`/datum/design/New`, probably
   downstream of SpliceText), `null.display_order` ×870, `call depth exceeded` ×177
   (`grant_language`).

MC is still not reached within 300 s. The differential suite stays at 227 PASS throughout.

**Remaining top errors** (at `4afd7c1`), roughly in order of payoff:
1. `Cannot read null.appearance` ×347 (`/atom/movable/Initialize`), `null.icon` ×134
   (`/obj/item/proc/worn_overlays`), `null.layer` ×40: appearance and icon values missing
   during atom init. Find what is null and why; probe against DD first.
2. `call depth exceeded` ×74 (`/atom/movable/proc/grant_language`): infinite recursion, so a
   VM semantics bug.
3. `instruction budget exceeded` ×48 (`/datum/component/proc/_GetInverseTypeList`): a loop
   that never ends, also a VM bug.
4. `unimplemented opcode 0x178` (RefCount) ×13.
5. Wrong-type errors (`point_of_interest/New`, armor types, `display_order`, `is_dimorphic`):
   probably type-path or istype edge cases, like the one just fixed.

**Known VM divergences not yet fixed:**
- Calling a method on null or a non-list (e.g. `null.Join()`) returns null silently; DD
  raises "Cannot execute null.Join().". Probe: `byond-re/tests/istype-implicit-null`.
- `textmath html_cases` / `html_entity_limits`: numeric HTML entities decode to a
  different encoding than DD.
- byondapi (`byond:` functions) is not implemented, so dreamluau calls warn and return null.
  dreamluau has no 64-bit release; until byondapi exists, consider building tgstation
  with `DISABLE_DREAMLUAU`.

**2026-11-18: map atoms now initialize.** `for(x in world)` yielded nothing, so SSatoms
never initialized a single map-loaded atom: no turf `air`, no lighting objects, and so on.
That is fixed, along with:
- `/atom/movable/x` instances being treated as datums (no `loc` from `new`, not `isobj`);
- turf/obj/mob `contents` reading empty;
- every class's `dir`/`density`/`opacity` being read from the wrong class-entry bytes (in tg
  nothing was dense or opaque);
- `new /mutable_appearance` returning null, and the missing `appearance` semantics;
- `values_sum`.

Clean boot (`--error-sites`): **MC initialized at tick 112 (197 s), 18,646 errors at 878 sites**,
down from 173,780 at 44 sites with the map uninitialized. Top sites now:
`null.name` in `cmp_name_asc` ×3,415, `null.display_order` ×1,416, `Flick` 0x5C ×1,626
(`vent_pump`), `SpliceText` 0x15F ×2,810, `Sign` 0x186 ×857 (`get_line`),
`point_of_interest` wrong type ×473, `list index out of bounds` in `add_movespeed_modifier` ×458.

Still open from this round:
- tg's large-ID dmb keeps `plane`/`alpha` class overrides somewhere not yet found. Small
  worlds put them in the override list under built-in var ids (alpha 241, plane 269, ...),
  which are still dropped.
- Turf/obj/mob `contents` is a snapshot, not a live list.
- Obj refs print `[0x29...` where dd.exe prints `[0x20...`.

**Error reports (now):** runtime errors print in dd.exe's format, with `source file: file,line`,
`usr`, `src`, `src.loc` and the call stack (from tg's `DbgFile`/`DbgLine`; `src/runtime/errors.rs`).
The full report is printed for the first occurrence of each site; repeats print the two-line form.
Add `--error-sites` to a boot to get `ERROR-SITE {json}` lines at the end (also when a guard stops
the run), grouped by message+file+line, most frequent first, each with a sample report and the
call chain with per-frame lines. A 300 s boot gives 177,250 errors at 49 distinct sites.
Caught `/exception`s now carry `file`, `line` and `desc`, as in dd.exe.

**Workflow:** probe a behaviour against `dd.exe` first (`byond-re/tests/run-dd.sh` or the
differential suite), fix it, keep `tests/probes_diff` at 227 or better, then rerun the boot.

---

## Post-split baseline (rustyond, 2026-11-17)

The runtime now lives in the `rustyond` repository with the crate at the root, and includes
the handoff's `src/net/` layer. Sections below this one describe the byond500 state at
`632bac7`, before the handoff, and their paths use the old `runtime-modular/` layout.

| Check | Result |
|---|---|
| `cargo build --release` | ok, 71 warnings |
| `cargo test --release` | 27 passed (all in `net/`) |
| Differential suite, handoff build (`3b722fe`) | **5 PASS / 232.** Regression: the handoff's `src/format/layout.rs` primary parser fails on small map-less worlds ("LAYOUT failed"). The fallback layout finds a truncated string table (438 vs 671 strings on `math`), so procs print as `#439` instead of `/proc/t1`, and the harness reports `OURS_NOPROC`. |
| Differential suite after the layout fix | **227 PASS**, 2 FAIL (`textmath html_cases`, `html_entity_limits`: numeric HTML entities decode to a different encoding than DD), 2 DRIVER, 1 ORACLE_ERR. This is identical to the pre-handoff archive binary. |
| /tg/station headless boot (`-DCBT` build of 516.1667, `--until-mc 3000`, 300 s wall limit) | MC not reached within 300 s; 1,025 runtime errors. Top: `null.appearance` 338, DMI metadata 223 (rust_g not loaded), `null.icon` 133, call depth exceeded 72 (`grant_language`), blank 72 (greyscale), instruction budget 46 (`_GetInverseTypeList`), `null.layer` 40. Unchanged by the layout fix. |
| Same suite, archive binary (`byond500/runtime-modular/target/release`, built before the handoff) | 227 PASS, 2 FAIL (`textmath html_cases`, `html_entity_limits`), 2 DRIVER (`controlflow TR1`, `TR3`), 1 ORACLE_ERR (`strings T17`). This shows the harness and oracle data moved intact. |
| Fixed during the split | `3b722fe`: panic at `main.rs:1167` when only the fallback layout parses (it crashed every probe with exit code 101). |

**Next:** load the real rust_g instead of the five hand-written `call_ext` functions, then
the /tg/station boot errors above (see the roadmap in the project notes).

---

Active runtime: `runtime-modular/` in this repo (`byond500`).
Runtime commit at time of writing: **`632bac7`** (docs commit follows it).
Binary: `runtime-modular/target/release/byond-dmb.exe`.

This file supersedes the Sol-era status entries in `docs/STATUS.md` for *current* state.
`docs/STATUS.md` remains the detailed history up to the handover.

## Verification snapshot

| Check | Result | Evidence |
|---|---|---|
| Differential suite | **232 checks — PASS=229, FAIL=0, N/A=3** | `audit/probes_diff/results.tsv` |
| Upstream tgstation boot (`C:\Users\moffer\Documents\tgstation-master\tgstation.dmb`) | **clean**: Genesis handled by global init, world loaded, `/world/New ok`, `Master.Initialize`, **0 runtime errors / 0 CRASH / 0 unimplemented opcodes** | `logs/upstream-boot14.*` (2-tick serve; 66,445 proc calls) |
| Voidcrew production (`G:\Voidcrew-mothgen\tgstation.dmb`) | **300 ticks completed**, 183.5 s, peak private **2,572 MiB**, memory guard not tripped | `logs/voidcrew-regress2.*` |
| Voidcrew known errors | 26,768 runtime errors; 31 CRASH; **458 unimplemented opcodes** (`0x15f` 308, `0xb0` 140, `0x178` 8, `0xb8` 2); icon pixel-data 16,087; `null.gases` 1,121; decal-incompat 3,655 (unchanged) | same log |
| Voidcrew logging categories | 0 category errors | same log |

## What was fixed in this phase (latest → oldest)

- **`632bac7` — BYOND list-add/null semantics** (general, not log-specific):
  `dm_add` rewritten to the DD oracle table (`null + list(x)` copies, `null + "x"`/`null + 5`
  pass through, `num/text + list` = null, `list + null` appends null, `+` creates a new list,
  `+=` mutates), and `Add` opcode routed through `dm_add` instead of its own inline list path.
  Also list interpolation renders `/list` (was `type40`).
  **This fixed the upstream log-category cascade: 63 → 0 errors.**
- **`ed96aa5` — stripped hot-path debug traces** (`std::env::var` per proc call was hurting serve).
- **`6565cec` — Genesis static-init guard + BYOND semantics:**
  - `genesis_seen` guard: the dmb's global initializer already calls `world/Genesis`
    (tg has `code/genesis_call.dme` static hook); do not call it again. Removed duplicate
    Tracy/Debugger init, missing config entries, logger cascade.
  - empty-text truthiness (`Vm::truthy`): `""` is false in BYOND.
  - `null.len` = 0, but other member reads on null are runtime errors.
  - assoc numeric indexing: literal `list("a"=3)` returns the **key** on `[1]`, `alist(...)`
    returns null; `length()`/`len` count assoc entries; `in` checks keys.
  - imported Claude archive material + networking symbol map (`audit/claude-archive/`).
- **`1a3c517` — earlier batch:**
  - rust-g `call_ext` file shim: `file_read/file_write/file_append/file_exists`, `fcopy/fdel/frename`,
    parent-dir creation, file-tag path handling.
  - `time2text`: BYOND epoch = deciseconds since 2000-01-01, tz in hours, `0` = now,
    formats `YYYY/YY/MM/DD/hh/mm/ss/Month/MMM/DDD`, default local format.
  - Batch-1 opcodes: `IsNaN`, `Rgb`, `RollStr` + numeric `Roll`, `NullAnimate`, `Num2TextSigFigs`.
  - `NewAlist` + assoc `len`/`length` fixes.
  - vector values (`NewVector`, `.x/.y/.z/.size`, arithmetic/indexing/istype/render/JSON).
  - `JsonEncodeFlags` (BYOND pretty format: tabs, `": "`, trailing space after commas).
  - `CallSelf` / `CallSelfArgs` (named-arg self recursion).

Earlier work (imported from the Sol handover + this repo's pre-existing commits): spatial
semantics, `locate` container scoping, `.vars` proxy lists, regex, icons/images batch,
map import, fire/scheduler fixes, etc. See `docs/STATUS.md`.

## Known gaps / open problems

1. **Batch-2 opcodes (biggest measurable error source):**
   `0x15f SpliceText` (308 in 300-tick Voidcrew run), `0xb0 Index` (140), `0x178 RefCount` (8),
   `0xb8 Params2List` (2). Plus `0x113 Rgba` if hit. These account for the entire remaining
   unimplemented-opcode count.
2. **Native extension coverage:** only a few `rust_g` functions are shimmed. `rustg_read_toml_file`
   still crashes (`gen_voice_packs` global init on Voidcrew); other `rustg_*`/`call_ext`
   functions may be missing. Generic native-extension ABI is deliberately deferred to Sol.
3. **Icon/GAGS/DMI gaps:** `/icon/New` "expected an icon with pixel data" ×16k on Voidcrew
   (greyscale `GetColoredIconByType`), DMI metadata read errors, GAGS config misses. Known
   image-appearance backlog; needs its own probe set.
4. **Voidcrew `Cannot read null.gases` ×1,121** (`/datum/gas_mixture/proc/has_gas`) — appeared
   after list-add fix (more subsystems now run); triage whether it is BYOND-correct unmasking or
   a remaining runtime bug.
5. **Upstream long-serve validation:** current clean result is a **2-tick** serve; `subsystem_Init=0`
   at tick 2 is a timing artifact (DD was still loading navmap at 150 s). Need a longer upstream
   run and DD phase comparison before claiming full subsystem init.
6. **Voidcrew ship placement blocker (parked):** `/obj/modular_map_root` markers never reach
   `Initialize`/`load_map`; `wait_for_upgrade_modules` waits until timeout. This is still the
   production-round blocker. See `docs/STATUS.md` history and TODO.
7. **Memory/performance:** 2.6 GiB peak for 300 ticks (64-bit allowed; growth is bounded but
   large per-z-plane). Deferred until behavior is clean.
8. **Networking:** not started. See `docs/NETWORKING.md`.

## Where the evidence lives

- Raw runs: `logs/` — latest `voidcrew-regress2.*`, `upstream-boot14.*`; older baselines
  `voidcrew-regress.*`, `upstream-boot5..13.*`, boot-progress/guard logs.
- Oracle probes: `probe/` (micro-probes) and `audit/probes_diff/` (suite packs + cached DD results).
- Claude archive map/symbols: `audit/claude-archive/INDEX.md`, `RUNTIME-NOTES.md`.
- Todo/next: `docs/TODO-BYOND500.md`.
