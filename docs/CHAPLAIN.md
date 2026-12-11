# Chaplain

Chaplain is a proposed optional JIT for RustDream. It would load the same DMB and keep using the same Rust VM, scheduler and runtime. It can accelerate an eligible procedure while running cold, unsupported or rejected procedures through the interpreter. No `.dm` edits, game-specific procedure names or DreamDaemon hooks are required.

## Stage 0 embedding proof

The standalone harness builds a compiler-only, pinned `holyc-lang` library and calls it from Rust. Native Windows x64, Linux x64 and Linux AArch64 passed in-process source compilation, single-precision arithmetic, calls in both directions with scalar and stack arguments, diagnostic recovery, rejection of an unregistered symbol, and executable memory release. [Hosted Linux results](https://github.com/RandomDudeFromTheRim/RustDream/actions/runs/48651753856)

From the RustDream checkout, run the following with Git, Python and a Rust 2024 compiler. On Windows the harness was built with Zig 0.15.2 and Rust 1.99.1 MSVC. Linux also requires a C compiler and linker.

```powershell
python tools/chaplain/stage0.py --zig C:/path/to/zig.exe
```

```sh
python3 tools/chaplain/stage0.py
```

The harness fetches only the pinned Git revision, builds under `target/chaplain-stage0`, and saves C build diagnostics to `compiler.log` in that directory. It preserves the [upstream BSD-2-Clause notice](../tools/chaplain/holyc-lang.COPYING) in `compiler-src/COPYING`. The repository carries the integration patch and tests.

The Windows shim is a Win64 C DLL. Rust uses `extern "sysv64"` both to enter generated x64 code and for the callback, matching the upstream emitter without substituting Win64 register assignments. Linux uses native SysV x64 or AAPCS64. The backend serializes compilation, discards compiler arenas after each compile, and keeps code and relocated data in independently owned modules. The limits are 1 MiB per executable mapping, 64 live modules and 8 MiB of published code and data. The embedded compiler exposes only registered host symbols. Windows publishes RW memory as RX and flushes the instruction cache. Linux uses the upstream RW-to-RX path and cache synchronization. The test checks page permissions, freeing code, keeping older code callable through another compilation, and reusing a freed slot after the module limit is reached.

### HolyC candidates

| Candidate | Verified in upstream source | Consequence for Chaplain |
| --- | --- | --- |
| [Jamesbarford/holyc-lang](https://github.com/Jamesbarford/holyc-lang/tree/150c0e4d4059d6433c833c528728f84608ff3d03), BSD-2-Clause | `lexPushString` accepts source from memory. `hccJitNewFor`, `hccJitCompileChunk`, `hccJitDefineSymbol`, `hccJitLookup` and `hccJitFree` provide the pieces for an embedder. The compiler models `F32` directly and has x64 and AArch64 emitters. The x64 emitter uses SysV. | Used by the standalone proof. The patch adapts Windows executable memory, uses explicit host symbol registration, and keeps compiler diagnostics and recovery inside the C shim. |
| [Aiwnios](https://github.com/aiwnios/Aiwnios/tree/1ae442151fabef32d3ca43604ecb6470d6da9e23), BSD-3-Clause at the repository root | The stage-0 C compiler and self-hosted compiler share a flat IR and can use MIR or a vendored Cranelift fork. The C lexer/parser and relocation glue use `Fs` task state, hash tables and code heaps. The native application still links SDL2 with the GUI disabled at run time, rejects the MSVC C compiler, and documents Windows x64 MinGW and Linux x64/AArch64 builds. The parser exposes `F64` and has no `F32` scalar. The current native POSIX allocator can map writable executable pages. | A possible HolyC backend if a compiler-only target can isolate task state, replace the code allocator and support per-operation `F32`. The documented app builds don't prove a compatible library or Rust callback. Review notices for the chosen vendored subset before redistribution. |
| [third-temple/HolyC](https://github.com/third-temple/HolyC), AGPL-3.0 at the repository root | The CLI has JIT and AOT modes, keeps TempleOS-specific runtime APIs out of scope, and builds LLVM from its bundled sources. | Leave this candidate out of the first prototype. It adds a bundled LLVM build and a separate license decision for a linked runtime. |

Direct [Cranelift](https://cranelift.dev/) (Apache-2.0 with the LLVM exception) is the smaller alternative for producing native code from typed Rust IR. It exposes explicit `F32` operations and the platform calling convention and supports x86-64 and AArch64. This route skips the HolyC frontend and does not satisfy the HolyC requirement. [LuaJIT](https://github.com/LuaJIT/LuaJIT/blob/v2.1/src/lj_trace.c) (MIT) is a reference for hot-loop detection and interpreter exits. Chaplain can start with whole procedures and postpone traces and on-stack replacement.

### Direct Cranelift comparison

A standalone Rust process built with Rust 1.99.1 for `x86_64-pc-windows-msvc` and `cranelift-jit` 0.137.3 passed a direct Cranelift smoke test. It built the function in memory with `JITModule`, evaluated `F32` addition and subtraction, and called a Rust `extern "C"` function through a registered symbol. The entry and callback took a context pointer and an `f32` bit pattern carried as `u32`. The callback incremented the Rust-owned counter and returned the computed bits.

| `f32` input bits | Computed `(x + 1) - x` bits |
| --- | --- |
| `42280000` (`42`) | `3f800000` (`1`) |
| `4b800000` (`16_777_216`) | `00000000` (`0`) |
| `00000001` (smallest positive subnormal) | `3f800000` (`1`) |

All three results matched Rust's per-operation `f32` results, and the callback counter reached three. `VirtualQuery` reported a committed `PAGE_EXECUTE_READ` entry before calls and `MEM_FREE` after `JITModule::free_memory`. The HolyC harness independently passed these same cases on Windows using the compiler's native `F32` type on the generated function and callback boundaries.

### dmeow reference

The supplied `dmeow-source.zip` is a design reference. Its MPL-2.0 `crates/dmeow` sources show a 32-bit DreamDaemon integration using LLVM MCJIT, a bounded compilation queue and explicit snapshots indexed by bytecode offset for interpreter hand-back. Its reference ownership checks also verify each emitted control-flow path. Chaplain can use those design ideas with RustDream's own frame and scheduler, without reusing the DreamDaemon ABI or copying dmeow source.

### Remaining embedding questions

The harness feeds trusted, generated source. It checks common lexer/parser recovery and unresolved symbol handling. Backend assertions and out-of-memory paths in the upstream compiler still need an audit. Reusing the compiler required keeping register names alive across arena resets and clearing cached inliner AST references before dropping their arenas. Runtime integration also requires validating stack walking and unwind behavior on Windows. Windows ARM64 is a separate ABI and platform check.

## Runtime integration after Stage 0

Stage 1 is opt-in through `RUSTYOND_CHAPLAIN`, set to the absolute path of the library built by `stage0.py`. `RUSTYOND_CHAPLAIN_STATS=1` reports compiled and rejected procedures, native entries, input guards and interpreter exits at VM teardown. The compiler builds and caches a procedure on its first eligible attempt. The cache and all of its native code handles belong to the VM.

The numeric path reads finite numeric arguments through `Frame::argument` and requires locals to be initialized on every incoming path before reads. It lowers numeric constants, locals, arithmetic, comparisons, assignments, increments, conditional branches, checked loops and returns from validated DMB word offsets. References, calls, exceptions, explicit suspension, background frames and other unsupported behavior use the interpreter. Numeric overflow, division by zero and the independent native jump budget return before the unexecuted instruction, with the original PC, live operand stack, changed locals, flag, source position and remaining loop budget. The interpreter then performs that instruction, including the actual loop check and parking when needed.

The Windows verification uses the normal DreamDaemon differential harness and a second check that ensures the fixture really entered native code. Run the numeric probe once to produce its DMB, then point the verifier at the release runtime and compiled library.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tests/probes_diff/run_diff.ps1 -Probe chaplain_numeric,loopbudget -Quiet
python tools/chaplain/stage1.py --runtime target/release/byond-dmb.exe --library target/chaplain-stage0/chaplain_holyc.dll
```

### Later stages

1. **Extend numeric coverage.** Keep explicit opcode semantics and whole-procedure eligibility. `predecode.rs` holds records at every bytecode word, including operand words, so its `Raw` entries cannot establish instruction boundaries. Extend the finite numeric subset only with targeted tests for unset locals, coercions, signed zero, NaN and infinity, and the original interpreter errors. Preserve per-operation `F32` rounding without reassociation or implicit fused operations.
2. **Count and cache boundedly.** Count entries for genuine DMB procedure slices as `predecode.rs` does, and count loop backedges independently on the VM thread. Initially a hot loop can trigger compilation for the next invocation. Cache successes and stable rejections by procedure and DMB code identity, bound compile input and executable memory, and rate-limit new compiles. Keep code VM-owned and release it on teardown/reboot. An executable pointer must outlive any active frame using it. Defer cross-procedure native jumps, eviction of active code, on-stack replacement and background compilation.
3. **Keep the interpreter's exits exact.** Start by guarding numeric inputs and leaving arguments or slots with unsupported tags to the interpreter. For later helpers, record the original PC, live operand stack, local/argument changes, flags, and source position as needed. Place each exit before the unexecuted operation or after the last committed effect so fallback does not repeat a field/list write or call. Native-held references must be visible to existing frame roots, reference counting and deletion handling at every helper or safepoint. Do not retain borrowed field/list pointers across a callback. Reuse the deletion-epoch reconciliation in `execute.rs` at reference-bearing boundaries and keep sleep/spawn continuations in `shared_code.rs` in interpreter format.
4. **Preserve loop timing and measure payoff.** `ticker.rs::loop_back_jump` implements the loop counter, warning and background parking. `execute.rs` charges specific opcodes, including `0x0f9`/`0x0fa` even on their fall-through path. Native code must charge those events and hand a fully materialized frame to the same scheduling path at the exact next PC. Reject cycles that can bypass the verified loop accounting. Compare JIT-on and JIT-off for identical workloads and retain interpreter/oracle differential coverage. Report eligible and rejected procedures, compile time, native time, exit counts, executable bytes and peak memory alongside foreground tick latency and total throughput. Use a representative live profile to decide whether code generation earns back its cost.
