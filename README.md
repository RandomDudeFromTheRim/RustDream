# rustyond (private working name)

A from-scratch server runtime for BYOND worlds, written in Rust. It loads compiled `.dmb`
worlds and their `.rsc` resources, runs DM bytecode, and speaks the BYOND network protocol
so stock DreamSeeker can connect. Target: running /tg/station as a full DreamDaemon
replacement, with real DreamDaemon as the reference for behaviour.

"rustyond" is a private development name only; a public release needs a name with no BYOND
branding.

> **Private repository.** `src/net/tg_*.bin` and `src/net/world.rs` embed recorded
> DreamDaemon output (and /tg/station UI data), so the repository must stay private until
> those fixtures are replaced by generated messages. Push only to the private `origin`.

## Layout

| Path | Contents |
|---|---|
| `src/` | The runtime: `main.rs` (CLI), `binary.rs`/`bytecode.rs`/`opcodes.rs`, `format/` (.dmb/.rsc parsing), `runtime/` (VM), `net/` (protocol server) |
| `tests/probes/` | Small DM probe worlds checked against real DreamDaemon |
| `tests/probes_diff/` | The differential suite: `run_diff.ps1` compiles each probe, runs it under `dd.exe` (the oracle), runs it under this runtime and compares |
| `tests/probes_*` | Other probe sets (icons, intrinsics, mapping, round, area, copy) |
| `tools/proxy/` | `wire_relay.py` (logging relay between client and server), `decrypt_relay.py` (decrypts a relay log) |
| `tools/scripts/` | `.dmb` analysis helpers, and `gen_opcodes.py` (regenerates `src/opcodes.rs` from a dmasm checkout) |
| `tools/run_server.cmd`, `tools/run_probes.ps1` | Convenience launchers |
| `docs/` | `RUNTIME-STATUS.md` (current state), `TODO-BYOND500.md` (backlog), `TESTING.md`, `dmb-format.md`, `dmasm-spec.md`, ... |
| `docs/history/` | Original notes from the byond500 tree and the handoff (their paths are stale) |

## Build and test

```
cargo build --release
cargo test --release
powershell -NoProfile -ExecutionPolicy Bypass -File tests\probes_diff\run_diff.ps1
```

The differential suite needs BYOND 516.1667 installed at `C:\Program Files (x86)\BYOND` (or
`BYOND_BIN` set). It regenerates its dd.exe oracles locally; test output is never committed.
See `AGENTS.md` for the conventions, including what to do after pulling that change.

## Provenance

- History before the split comes from the `byond500` tree (now a local read-only archive at
  `C:\Users\viher\Downloads\byond500`). Only commits touching its `runtime-modular/` folder
  were carried over.
- The 2026-11-17 handoff, which added `src/net/`, is the first commit after the split.
- Reverse-engineering material (BYOND binaries, symbol maps, Ghidra and Frida tooling) lives
  in the separate local-only `byond-re` workspace, never in this repository.
