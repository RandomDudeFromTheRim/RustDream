# MATERIALS — where everything is

## Behaviour references on this machine (read these before probing)

Before implementing or fixing a built-in, read what it is documented to do, then confirm
the edge cases against dd.exe. The DM reference is a behavioural description, so it needs
no clean-room handling. It covers most quirks, such as `Insert` splicing list arguments
and `alist` key order not being under user control. Read sources and documentation in
place; check a licence before copying any code.

| Source | Where | Licence | Use it for |
|---|---|---|---|
| **DM reference** (BYOND 516) | `C:\Program Files (x86)\BYOND\help\ref\info.html` (~930 entries) | BYOND's; read in place, never copy into the repo | What every built-in proc, var, type and operator does. Look up with `python tools/scripts/dmref.py /list/proc/Insert`, `-l /list/proc`, `-s "phrase"` |
| BYOND help files | `C:\Program Files (x86)\BYOND\help\*.chm` (DreamMaker, DreamDaemon, DreamSeeker) | BYOND's | Guide-level material, compiler and server options |
| **dd.exe / dm.exe** | `C:\Program Files (x86)\BYOND\bin` (516.1667) | — | The oracle: behaviour the reference doesn't pin down. Note dd.exe prints the public IP in its webclient banner; keep that out of committed logs |
| **OpenDream** | `..\OpenDream` | MIT (attribution) | A second DM implementation in C#: `OpenDreamRuntime/Objects/Types/` (`DreamList`, `DreamAssocList`, `DreamObjectMatrix`, `Sound`, `Savefile`, `Generator`, `Regex`...), `Procs/Native/` built-ins. Its behaviour isn't always BYOND's, so check against dd.exe. `Content.Tests` is our corpus (`tests/opendream/run_od.py`) |
| Cargo registry | `%USERPROFILE%\.cargo\registry\src\` (~900 crates, `serde_json`, `indexmap`, `fancy-regex`, `png`...) | per crate (mostly MIT/Apache-2.0) | Library internals; offline builds (`cargo build --offline`) |
| fugue | `..\fugue` | public domain | A native BYOND client: protocol and client-side behaviour |
| byond-tracy | `..\byond-tracy` | see its `copying` | Profiler hook into BYOND internals |
| byond-re | `..\byond-re` | local only, clean-room rules in its README | Decompilation notes: behaviour only, never code |
| tgstation, Monkestation2.0, Voidcrew | `..\tgstation` etc. | AGPL-3.0 | Test corpora. Use their DM to understand what a site expects; don't copy code into rustyond |

Not on this machine but worth cloning when needed: SpacemanDMM (GPL-3.0: read for
behaviour, don't copy), and rust-g (MIT; the native library tg loads).

## Historical layout (byond500)

The rest of this file describes the pre-split `byond500/` tree; paths are relative to it.

## Runtime

| Path | What |
|---|---|
| `runtime-modular/src/main.rs` | CLI, dmb load, world/Genesis boot, serve loop, boot progress/guard |
| `runtime-modular/src/binary.rs` | dmb binary reading helpers |
| `runtime-modular/src/bytecode.rs` | value/proc decoding helpers |
| `runtime-modular/src/opcodes.rs` | opcode -> name/operand-kind table |
| `runtime-modular/src/format/` | dmb layout/tables/resources (`layout.rs`, `tables.rs`, `resources.rs`) |
| `runtime-modular/src/runtime/state.rs` | `Val`, `Frame`, `Vm`, globals, lists/assoc, vars, `get_var`/`set_var`, class defaults |
| `runtime-modular/src/runtime/execute.rs` | main opcode interpreter (`exec`), helpers (`dm_add` callers, text/time/vector helpers) |
| `runtime-modular/src/runtime/dispatch.rs` | `call`/`invoke`, argument binding, frame construction |
| `runtime-modular/src/runtime/builtins.rs` | builtin procs, `dm_add`/`dm_sub`/list methods, rendering, JSON, strings, files |
| `runtime-modular/src/runtime/scheduler.rs` | pending tasks/ticks/serve loop, audit |
| `runtime-modular/src/runtime/spatial.rs` | grid/contents/locate semantics |
| `runtime-modular/src/runtime/{icons,colors,regex,text,round,progress}.rs` | icon/color/regex/text/round/progress subsystems |
| `runtime-modular/target/release/byond-dmb.exe` | built binary |
| `runtime/` | **legacy** single-file runtime (reference only; do not edit) |

## Oracle probes and suite

| Path | What |
|---|---|
| `probe/<name>/` | micro-probes: `.dme`, compiled `.dmb`, DD oracle output, our output. Notable: `addsem` (+/null/list table), `assocdiag` (four-checkpoint assoc/iterator diagnostics), `cattree` (log-category tree shape), `truth` (truthiness), `stridx` (string index OOB), `timefmt` (time2text), `vector` (vector type), `newalist`, `callext` (rust_g file funcs), `selfcall` (CallSelf/named args), `numfmt` (number formatting + JSON flags), `stridx`, `opbatch1` |
| `audit/probes_diff/` | 232-check differential harness (`run_diff.ps1`, `results.tsv`, per-pack `.dme`/oracle logs) |
| `audit/probes_diff/<pack>/` | packs: worldstate, spatial, lists, strings, math, files, controlflow, objects, rendering, regex, icon*, mapimport, etc. |
| `audit/claude-archive/INDEX.md` | Claude archive map: sessions, artifacts, Genesis/static-init story |
| `audit/claude-archive/RUNTIME-NOTES.md` | what the archive is useful for (runtime + networking map) |
| `audit/claude-archive/symbols-net-*.txt` | filtered libbyond symbol names for networking (server send/handle, login/cert) |
| `audit/claude-archive/symbols-appearance-map.txt`, `symbols-vm-codegen.txt` | appearance/map and DreamMaker codegen symbol names |
| `audit/claude-archive/byond500-libbyond-symbols.txt` | full 8,256 demangled export names (2013 500.1205 linux build; names only) |
| `audit/claude-archive/out-of-order-statics.txt` | tg global/static initializer emission-order data (Genesis hook proof) |
| `audit/claude-archive/odtests/` | imported BYOND probe sources/logs (`initorder*`, `evalorder`, `numfmt`, `semantics`, `staticinit`, ...) |
| `audit/probes_intrinsics/`, `audit/probes_icon/`, `audit/probes_round/`, `audit/probes_mapping/`, `audit/probes_area/`, `audit/probes_copy/` | older/auxiliary audit packs |

## Docs

| Path | What |
|---|---|
| `docs/RUNTIME-STATUS.md` | current state/verification (read first) |
| `docs/TESTING.md` | build, oracle-probe recipe, suite/production commands, traps |
| `docs/TODO-BYOND500.md` | current backlog |
| `docs/NETWORKING.md` | future network layer notes + external links |
| `docs/FAITHFULNESS.md` | oracle-first ground rules |
| `docs/dmasm-spec.md` | authoritative opcode stack/operand reference (large; use grep) |
| `docs/dmb-format.md`, `docs/dmb-layout-reference.md` | dmb binary format notes |
| `docs/STATUS.md`, `docs/TODO.md` | Sol-era history + long backlog (historical; new docs supersede current state) |

## Logs and runs

| Path | What |
|---|---|
| `logs/voidcrew-regress2.*` | latest 300-tick Voidcrew run (post list-add fix) |
| `logs/voidcrew-regress.*` | previous 300-tick baseline |
| `logs/upstream-boot14.*` | latest upstream tg boot (clean 2-tick serve) |
| `logs/upstream-boot5..13.*`, `logs/upstream-init-trace*.log` | diagnosis history (log-category/Genesis/typepath traces) |
| `logs/milestone-*`, `logs/boot-*`, `logs/error-parity.tsv` | Sol-era milestone logs |

Probe folders also contain `dd_result.txt`/`ours.txt`/`result.txt` and DD `out.log`/`err.log` for
re-runs; copy oracle outputs before re-running ours (`text2file` appends).

## Outgoing / sibling trees

| Path | What |
|---|---|
| `outgoing/handover-sync-2026-11-15/` | last sync artifact prepared for Sol (runtime delta + probes + note) |
| `../byond500-handover/` | Sol's handover tree (older commits; untouched by this work; Sol capped until 2026-11-21) |
| `G:\Voidcrew-mothgen\` | Voidcrew source + production `tgstation.dmb` (58 MB) |
| `C:\Users\moffer\Documents\tgstation-master\` | upstream tg source + prebuilt `tgstation.dmb` (51.9 MB, generality target) |
| `C:\Program Files (x86)\BYOND\bin\` | real BYOND 516.1667: `dm.exe` compiler, `dd.exe` server (oracle) |

## Reference material (historical)

- `byond/`, `byondlinuxmodern/` — real BYOND 500 binaries/sources kept from the handover.
- `ref/dmasm/`, `ref/byond-data-docs` — DMASM spec source + Java dmb parser notes (if still present).
- `tools/` — dmb/string/class helpers, disassembler helpers, ELF symbol tools.

If a path above has moved, start from `START-HERE.md` / `docs/RUNTIME-STATUS.md` and use
`Get-ChildItem` on the listed parent.
