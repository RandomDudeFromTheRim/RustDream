# RUNTIME STATUS — 2026-11-17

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
