# TODO — byond500 (current backlog)

Current runtime commit: `632bac7` (+ docs commit). Status: `docs/RUNTIME-STATUS.md`.
Historical/complete backlog: `docs/TODO.md` (Sol-era; do not delete, it has older context).

## P0 — Batch-2 opcodes (biggest measured error source)

Implement with DD oracle probes (`probe/<name>/`), then suite + Voidcrew 300-tick rerun.

- [ ] `0x15f SpliceText` — 308 hits in 300-tick Voidcrew serve (`/datum/paintable_decal_category/proc/get_decal_info`)
- [ ] `0xb0 Index` — 140 hits (older indexing opcode; DMASM spec notes savefile/string edge semantics)
- [ ] `0x178 RefCount` — 8 hits (`/datum/controller/subsystem/garbage/proc/HandleQueue` etc.)
- [ ] `0xb8 Params2List` — 2 hits
- [ ] `0x113 Rgba` — check if reached; implement with same oracle pass if so

Acceptance: `unimplemented opcode` count in a 300-tick Voidcrew run drops from 458 to 0;
232-check suite green; commit per opcode batch.

## P1 — Voidcrew error triage after Batch 2

- [ ] `Cannot read null.gases` ×1,121 (`/datum/gas_mixture/proc/has_gas`) — determine whether this
      is BYOND-correct unmasking (more subsystems now run) or a remaining runtime bug; compare
      against DD behavior/probe.
- [ ] Icon pixel-data errors ×16,087 (`/icon/New`, `Width/Height/IconStates`,
      `GetColoredIconByType`/GAGS) — known image-appearance gap; build an icon probe set and
      work through it (separate from networking/ship work).
- [ ] DMI metadata read errors (known noisy; track down whether path/resource cache gaps or
      expected for this dmb).
- [ ] `rustg_read_toml_file` crash in `gen_voice_packs` — add a `call_ext("rust_g", …)` shim for
      TOML read (and audit other `rustg_*` calls used at startup: `rustg_*_toml`, json, job, etc.).

Acceptance: Voidcrew 300-tick runtime-error count substantially reduced; no new boot failures.

## P2 — Upstream long-serve / DD phase comparison

- [ ] Run upstream tg for longer (e.g. `--serve 600` or until subsystem init) and compare phases
      with real DD over the same wall-clock/ticks.
- [ ] Verify `subsystem_Init > 0`, Master loop reaches the expected stage, and the formerly
      45 CRASH / 61 runtime errors stay at 0.
- [ ] Document `subsystem_Init=0` at short serve as a timing artifact only after the comparison.

Acceptance: upstream boot milestone documented with a DD control; no unexplained divergence.

## P3 — Voidcrew ship placement (production-round blocker; parked)

- [ ] `/obj/modular_map_root` markers created by map load return from `New` but never reach
      `Initialize` / `load_map`; `wait_for_upgrade_modules` waits until timeout.
- [ ] Trace `INITIALIZE_IMMEDIATE` generated `New` → `SSatoms.InitAtom` → `A.Initialize(arglist(args))`
      path for map-created atoms; check `args`/arglist, containment, and map-read initialization
      (see `INITIALIZE_IMMEDIATE` macro and `atoms_initializing_EXPENSIVE.dm`).
- [ ] Verify the production docking port coordinate and clear `wait_for_upgrade_modules`.

Acceptance: Kilo marker enters Initialize/load_map and is qdel'd; production ship placement/docking
coordinate reproduced. This is the gate to a real headless round.

## P4 — Runtime correctness/performance cleanup

- [x] Mob binding transfer: `mob.key`/`mob.ckey` are canonicalized as one identity pair;
      writes to `mob.client`, `mob.key`/`mob.ckey` and `client.mob` now share one detach/attach
      path (old `Logout()`, new `client.mob`/`statobj`/`eye`, then `Login()`). The live round-3
      oracle also fixed the kick path (`/client/Del` before `Logout()`) and reattaching after
      `client.mob = null`. Covered by `tests/probes_diff/keyckey` and live DreamSeeker probes.
- [ ] `GLOB.vars` aliasing: dd.exe makes `.vars` on a global datum read/write the live global
      slot; this runtime builds a detached copy, so `GLOB.vars["admin_datums"]` is empty.
      Normal field access is unaffected.
- [ ] Associate-list model remaining edges: typed iteration/aliasing, `Cut`/`Copy` on mixed
      positional/assoc lists, `+=` aliasing; extend `probe/assocdiag` into the differential suite.
- [ ] Icon/image system gaps: icon animation delays, image appearance coverage, GAGS; compare with
      `docs/STATUS.md` icon backlog.
- [ ] DMB/binary edge checks: class override/default normalization (large-dmb encodings),
      `initial()` typepath tag handling (already partly fixed), map-less dmb layout profile.
- [ ] Memory: 2.6 GiB at 300 ticks is allowed (64-bit) but per-z-plane growth should eventually be
      reduced/accounted; do after behavior cleanup.
- [ ] Remove any remaining debug env hooks from hot paths; keep diagnostics behind cached gates.

## P5 — Native extension ABI / Sol review handoff

- [ ] The generic `call_ext`/native-extension ABI is Sol's design task (high risk: x86/x64, pointer
      widths, Rust/C ABI). Do not grow the ad-hoc shim into a framework.
- [ ] Keep the current shim table structured so it can be replaced by Sol's ABI layer.
- [ ] Package a handover-sync artifact for Sol (tree diff + status + probes) before 2026-11-21:
      `outgoing/handover-sync-<date>/` (previous: `handover-sync-2026-11-15/`).

## P6 — Networking (future, after runtime stable)

- [ ] Read `docs/NETWORKING.md` + `audit/claude-archive/INDEX.md` symbol groups.
- [ ] Capture real DD ↔ DreamSeeker traffic; map Fugue `proto/dec_s2c_*` IDs to libbyond
      `ServerSend*`/`NetMsg` names.
- [ ] Do not start until ship placement/round smoke and Batch 2 are done; no RE material into
      OpenDream PRs (legal/archival rule).

## Housekeeping

- [ ] Keep `docs/RUNTIME-STATUS.md`, `docs/TODO-BYOND500.md`, `docs/TESTING.md` current after each
      milestone.
- [ ] Keep `docs/STATUS.md`/`docs/TODO.md` as historical records; new work goes here.
- [ ] Commit separately per semantic fix; run the suite before each commit.
