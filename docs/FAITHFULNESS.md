# FAITHFULNESS CHARTER — read before touching the VM

This project reproduces BYOND's **runtime** semantics. Every behaviour must be justified by
evidence, not intuition. If evidence is missing, the correct action is to **inspect the
native / dump the bytecode / run the oracle**, never to add a fallback.

## Ground-truth hierarchy (highest first)
1. **`byond/bin/libbyond.so`** (BYOND 500.1205, ELF32 x86, 8,556 symbols).
   - Symbols: parse the ELF `.symtab/.dynsym` directly from Python (no objdump needed on
     Windows). Demangle by eye (`_ZN...` → class::method).
   - Code: disassemble with **capstone** (installed, 5.0.7). Map vaddr→file offset via
     section headers (SHT_PROGBITS). Look for `cmp al, imm` / flag tests to recover tags,
     sentinels and bit layouts.
   - Known useful symbols: `GetTypePathStr` 0x17F190, `ProcCode::PushConstVal` 0x15AEC0,
     `GetProcSleepTicks` 0x27D0E0, `GetSleepTicks` 0x278280, `SleepThread` 0x3329C0
     (no-op stub), `ServerRecalcSleepTime` 0x278E10, `GetVarType`, `LocGetVarDefaultVal`.
2. **Real `.dmb` bytes.** The format is the spec. Verify offsets/counts by decoding
   (`docs/dmb-format.md`). Prefer diffing two dmbs that differ in exactly one construct
   (this is how `set waitfor`'s flag bit 0x04 was found: proc-table flags byte, 0x00 vs 0x04).
3. **The `dd.exe` oracle** (console DreamDaemon, BYOND 516, under
   `C:\Program Files (x86)\BYOND\bin\`). Compile tiny probes with `dm.exe`, run under `dd.exe`
   with `-trusted -verbose` from the probe directory, capture stdout+stderr for ~5s, kill.
   This settles observable DM behaviour (bare `new` → `/datum`; `type2top` undefined as native).
4. **OpenDream source** — semantics reference only, when the above are silent.
5. **Guessing is forbidden.** If a behaviour is not established, mark it in TODO.md and go
   inspect; do not ship a heuristic in its place.

## Non-negotiable rules
- **No fallback hacks.** Examples rejected in this project: blocking-sleep loop, yield-as-null
  continuation for sleeping procs, name heuristics for dispatch, silently swallowing unknown
  opcodes on the boot path. `--lenient`/`--serve` error capture is diagnostic only and must
  never be the shipped behaviour on the real path.
- **No bulk/region edits to `main.rs`.** That caused the worst incident (a region replace
  deleted ~50 opcode arms). Use surgical, brace-matched replacements; assert the exact old
  text exists; build + probe after each edit; `git commit` before and after.
- **Compatibility shims are exceptions and must be isolated + documented**: currently
  `fexists` pretends `libauxlua.so`/`libdreamluau.so` exist, and `call_ext` is a stub.
  Both are deliberate and listed here; nothing else may be silently stubbed.
- **Keep the probe suite green** (16/16 in `run_probes.cmd`). Add a probe for every fixed
  semantic (ordering of `sleep`/`spawn`/`waitfor`, `.vars`, `params`, list arithmetic, etc.).
- **Commit every round.** `git -C byond500 log --oneline` must show the round's changes.
- When a test fails, fix the VM — not the DM code, and not the probe, unless the probe is
  demonstrably wrong against the oracle.

## How to verify a change
1. State the hypothesis and the evidence source (symbol? dmb bytes? oracle output?).
2. Make the smallest change that implements it.
3. Build: `cargo build --release --manifest-path byond500/runtime/Cargo.toml`.
4. Run `byond500/run_probes.cmd` → must stay 16/16 (or grow).
5. Run `byond500/run_server.cmd` (or `byond-dmb.exe tgstation.dmb --auto --boot --serve N`)
   and compare the boot/scheduler lines with the previous run; record the delta in STATUS.md.
6. Commit.

## Evidence log (append as facts are established)
- 516 dmb layout (see STATUS.md) — from ground-truth dmb decoding.
- Class entry field offsets, var_list +0x46, overrides +0x42 — from dmb + libbyond.
- Type tags 8/9/A/B (mob/obj/turf/area), datum 0x20; dmb default tag 0x3E = typepath+u32 id —
  from `GetTypePathStr` disassembly + `[df3e]` instrumentation.
- `.type` intrinsic is string id 37 — from config-entry naming failure and tg bytecode.
- `subtypesof` = `TypesOf` + `Sub` — from Master/New disassembly; forced list `-`/`+`.
- `set waitfor` = proc flags bit 0x04 — from two-dmb binary diff.
- sleep = per-proc tick countdown, `-1` sentinel, no OS threads — from native disassembly.
- `FindText` 4-arg, `SplitText` 5-arg, `JoinText` 4-arg, `CopyText` 3-arg — dmasm spec.
- bare `new` = `/datum` — dd.exe oracle probe (`probe/barenew`).
- `type2top` is a DM proc, not a native — dd.exe oracle ("undefined proc").
