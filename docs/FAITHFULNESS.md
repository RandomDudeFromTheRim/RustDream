# Faithfulness rules (read before touching the VM)

rustyond reproduces BYOND's runtime semantics. Every behaviour is justified by evidence,
not intuition. When evidence is missing, read the reference, decode the DMB or run the
oracle; never add a fallback in its place.

## Evidence: source, docs, probe

The three sources answer different questions:

- **Source** (the decompiled engine): what a function does, in general: every case it
  treats differently, every default and gate.
- **Docs** (the DM reference): what it is supposed to do, in general.
- **Probe** (dd.exe): what it does for one given input.

A probe checks only the cases someone thought to write. It cannot show which inputs the
engine handles differently, so a rule built from probes alone is right where it was tested
and wrong wherever nobody wrote a case. Across a runtime that adds up to many mostly-right
functions with bugs in the minority of inputs. Probes are unit tests, not a way to
reverse-engineer. Work in this order:

1. **Read the source for the rule.** `..\byond-re\ghidra\raw\<program>\<entry>.c` has the
   decompiled C of every function of the four 516.1667 binaries (`INDEX.tsv` maps names);
   `python tools/decomp.py get <addr|name>`, run in byond-re, annotates one on demand. No
   function lacks a body. Clean room: write behaviour in your own words, never code (the
   byond-re README). For more than a few functions, send a source-reader subagent.
2. **Read the docs** for intent and naming: `python tools/scripts/dmref.py <entry>`, and
   OpenDream (`docs/MATERIALS.md`), checked against the source or dd.exe.
3. **Real `.dmb` bytes** for the compiled side. The format is the spec
   (`docs/dmb-format.md`). Diff two DMBs that differ in exactly one construct; that is how
   `set waitfor`'s flag bit 0x04 was found.
4. **Probe to confirm** the rule the source gave, one or two checks aimed at the cases the
   source branches on, under `tests/probes_diff/` (`docs/TESTING.md`). A probe sweep to
   discover a rule is the wrong tool; a brief never names "dd.exe settles it" as the
   method. Where only a probe established a rule, say so where the rule is written (the
   module doc or the audit row) so it gets read against the source.
5. **Guessing is forbidden.** If a behaviour isn't established, list it under "Known gaps"
   in `docs/RUNTIME-STATUS.md` and go find out; don't ship a heuristic.

## Rules

- **No fallback hacks.** Rejected here so far: a blocking-sleep loop, yield-as-null
  continuations for sleeping procs, name heuristics for dispatch, silently swallowing
  unknown opcodes. `--lenient` is diagnostic only, never the real path.
- **Where rustyond knows it differs, it says so.** Report a `[rustyond]` diagnostic
  (`Vm::diagnose`) rather than returning null silently.
- **Compatibility shims are isolated and listed here.** The one today: `fexists()` reports
  `libauxlua.so`, `libdreamluau.so`, `auxlua.dll` and `dreamluau.dll` as present
  (opcode `0xf7` in `src/runtime/execute.rs`), because dreamluau has no 64-bit build.
- **Add a probe for every fixed semantic**, and keep the suite at 0 FAIL.
- **When a test fails, fix the VM**, not the DM code and not the probe, unless the probe is
  shown wrong against dd.exe.

## Established facts

- Class entry field offsets: `var_list` at +0x46, overrides at +0x42 (DMB decoding).
- Type tags 8/9/A/B are mob/obj/turf/area, datum 0x20; DMB default tag 0x3E is a typepath
  plus a u32 id.
- The `.type` intrinsic is string id 37.
- `subtypesof` compiles to `TypesOf` plus `Sub`.
- `set waitfor` is proc flag bit 0x04 (two-DMB diff).
- `world.loop_checks = 0` is bit 0x02 of the DMB header flags word (two-DMB diff). TG
  leaves loop checks on (it sets them off only under `FIND_REF_NO_CHECK_TICK`), so dd.exe
  stops TG recursion at 201 frames with "Maximum recursion level reached".
- `sleep` is a per-proc tick countdown with a `-1` sentinel; no OS threads.
- `FindText` takes 4 arguments, `SplitText` 5, `JoinText` 4, `CopyText` 3
  (`docs/dmasm-spec.md`).
- A bare `new` creates a `/datum` (dd.exe).
- `type2top` is a DM proc, not a native (dd.exe reports "undefined proc").
