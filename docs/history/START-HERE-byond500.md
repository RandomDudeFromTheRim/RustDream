# BYOND `.dmb` runtime — START HERE

From-scratch, headless 64-bit BYOND-compatible `.dmb` runtime in Rust, plus the oracle
probes, logs and reference material used to verify it. Real BYOND (`dm.exe` / `dd.exe`) is
the oracle; OpenDream is a fallback reference only.

**Active tree: `runtime-modular/`** — this is where all current work happens.
`runtime/` (single-file) is legacy/reference only.

## Read these first

| File | Why |
|---|---|
| [docs/RUNTIME-STATUS.md](docs/RUNTIME-STATUS.md) | **current** state, verification results, known gaps (2026-11-17) |
| [docs/TESTING.md](docs/TESTING.md) | build, run modes, oracle-probe recipe, suite and production regression commands |
| [docs/TODO-BYOND500.md](docs/TODO-BYOND500.md) | current prioritised backlog |
| [docs/MATERIALS.md](docs/MATERIALS.md) | map of folders/files inside this tree and where things live |
| [docs/NETWORKING.md](docs/NETWORKING.md) | notes + external links for a future DreamSeeker/networking layer |
| [docs/FAITHFULNESS.md](docs/FAITHFULNESS.md) | ground rules: oracle-first, no silent hacks |
| [docs/dmasm-spec.md](docs/dmasm-spec.md), [docs/dmb-format.md](docs/dmb-format.md), [docs/dmb-layout-reference.md](docs/dmb-layout-reference.md) | bytecode/dmb format references |
| [docs/STATUS.md](docs/STATUS.md), [docs/TODO.md](docs/TODO.md) | Sol-era history and long backlog (historical; RUNTIME-STATUS/TODO-BYOND500 supersede) |

## Current state in one paragraph

The runtime boots both **Voidcrew** (`G:\Voidcrew-mothgen\tgstation.dmb`, 58 MB) and
**upstream tgstation** (`C:\Users\moffer\Documents\tgstation-master\tgstation.dmb`) headless.
Voidcrew completes **300 served ticks** (~184 s, peak ~2.6 GiB, no guard trip) with remaining
errors dominated by the **Batch-2 opcode backlog** and icon/GAGS gaps. Upstream tg boots
cleanly to `Master.Initialize` with **0 runtime errors / 0 CRASH / 0 unimplemented opcodes** on a
short (2-tick) serve; a longer serve and DD phase comparison are still TODO.
The differential suite is at **232 checks, PASS=229, FAIL=0, N/A=3**.

Recent fixes (see [docs/RUNTIME-STATUS.md](docs/RUNTIME-STATUS.md)): BYOND list-add/null
semantics (`dm_add` + `+=`/`Add`), assoc `NewAlist`/`length`/indexing, empty-string truthiness,
`null.len` vs null member errors, `time2text` (BYOND deciseconds-since-2000 epoch + formats),
rust-g `call_ext` file shims, `vector` values, `JsonEncodeFlags`, `CallSelf`/`CallSelfArgs`,
and the Genesis static-init guard (do not call Genesis twice).

## Quick start

Environment: Windows, BYOND 516.1667 at `C:\Program Files (x86)\BYOND\bin`
(`dm.exe`, `dd.exe`), Rust/cargo on PATH, tg sources at `G:\Voidcrew-mothgen` and
`C:\Users\moffer\Documents\tgstation-master`.

```powershell
cd runtime-modular
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
cargo build --release

# run one proc / boot a world / bounded production-style run
.\target\release\byond-dmb.exe G:\Voidcrew-mothgen\tgstation.dmb --auto --quiet --exec 0
.\target\release\byond-dmb.exe G:\Voidcrew-mothgen\tgstation.dmb --auto --boot --serve 12
.\target\release\byond-dmb.exe G:\Voidcrew-mothgen\tgstation.dmb --auto --boot --until-mc 300 --serve 26 --boot-audit --quiet --boot-progress --boot-max-rss-mib 3072 --boot-wall-limit 330

# differential suite (needs Windows PowerShell 5.1 on this box; signature bypass)
cd ../audit/probes_diff
C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\run_diff.ps1 -ReuseOracle
```

See [docs/TESTING.md](docs/TESTING.md) for the DD-oracle probe recipe, traps (`text2file`
append, ASCII-only DM, `--exec` for map-less probes, etc.) and how to read the logs.

## Folder map

- `runtime-modular/src/` — active runtime (`main.rs`, `binary.rs`, `bytecode.rs`, `opcodes.rs`, `format/`, `runtime/`)
- `probe/` — micro-probes used as DD oracle tests (`addsem`, `assocdiag`, `cattree`, `truth`, `timefmt`, `vector`, `stridx`, `newalist`, `callext`, ...)
- `audit/probes_diff/` — 232-check differential harness + cached oracle results (`results.tsv`)
- `audit/claude-archive/` — Claude archive index + libbyond symbol map, networking symbol groups, `odtests` probes
- `logs/` — recent voidcrew/upstream regression logs (`voidcrew-regress2.*`, `upstream-boot14.*`, ...)
- `docs/` — all markdown (current docs + Sol-era history + dmb/dmasm references)
- `outgoing/` — handover-sync artifacts for Sol (`handover-sync-2026-11-15/`)
- `runtime/` — legacy single-file runtime (reference only)

Sibling trees:
- `..\byond500-handover\` — Sol's handover tree, **untouched** at its older commits; Sol is capped until 2026-11-21.
- `G:\Voidcrew-mothgen\` — Voidcrew source + `tgstation.dmb` (production target).
- `C:\Users\moffer\Documents\tgstation-master\` — upstream tg source + prebuilt `tgstation.dmb` (generality target).

## House rules

- **Real BYOND (`dd.exe`) is the oracle.** Add a probe before changing semantics.
- No silent hacks/fallbacks on the real execution path; compatibility shims are allowed and must be labelled.
- Every semantic fix: probe against DD, then `run_diff.ps1` green, then commit separately.
- Keep docs current (`RUNTIME-STATUS`, `TODO-BYOND500`, `TESTING`).
- RE material from the Claude archive stays local/closed; do not paste into OpenDream PRs (see `audit/claude-archive/INDEX.md`).
