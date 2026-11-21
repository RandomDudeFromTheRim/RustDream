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

## Docs in this repository

| Path | What |
|---|---|
| `AGENTS.md` | How to build, test and work here (start here) |
| `docs/RUNTIME-STATUS.md` | Current state, verified results, known gaps |
| `docs/DEBUGGING.md` | Shared tools and runtime debug switches |
| `docs/TESTING.md` | CLI flags, writing a probe, probe traps |
| `docs/FAITHFULNESS.md` | Evidence rules for VM changes |
| `docs/NETWORK-PROTOCOL.md`, `docs/NETWORK-TODO.md` | Wire grammar; what the network layer verifies and still lacks |
| `docs/dmasm-spec.md` | Opcode stack and operand reference (large; grep it) |
| `docs/dmb-format.md`, `docs/dmb-layout-reference.md` | DMB binary format |
| `docs/audit/` | Dated snapshots: opcode/built-in coverage scans, the OpenDream corpus and TG boot catalogues |
