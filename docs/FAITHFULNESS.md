# Faithfulness rules (read before touching the VM)

rustyond reproduces BYOND's runtime semantics. Every behaviour is justified by evidence,
not intuition. When evidence is missing, read the reference, decode the DMB or run the
oracle; never add a fallback in its place.

## Evidence, highest first

1. **The DM reference and on-disk sources** (`docs/MATERIALS.md`):
   `python tools/scripts/dmref.py <entry>`, OpenDream (check it against dd.exe), and the
   `..\byond-re` decompilation notes (behaviour only, never code).
2. **Real `.dmb` bytes.** The format is the spec (`docs/dmb-format.md`). Diff two DMBs that
   differ in exactly one construct; that is how `set waitfor`'s flag bit 0x04 was found.
3. **The `dd.exe` oracle** settles what the above leave open: a probe under
   `tests/probes_diff/` (`docs/TESTING.md`).
4. **Guessing is forbidden.** If a behaviour isn't established, list it under "Known gaps"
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
