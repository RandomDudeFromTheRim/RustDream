# Chaplain

Chaplain is an opt-in HolyC JIT for RustDream. It loads the same DMB and uses the existing Rust VM, scheduler and runtime. It compiles eligible hot procedures and interprets cold, unsupported and rejected procedures. Games use their existing compiled DMB files.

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

For predicate lowering, DMeow's `codegen/emit.rs` preserves the test flag when it pushes an `IsNull` result. Its `dmir/operand_borrow.rs` limits borrowed operands to a window whose owner stays rooted, and `codegen/refs_contract.rs` checks reference operations by path. Chaplain keeps an argument in the RustDream frame and snapshots only the predicate result. It shares RustDream's null and deletion checks and restores its own frame at the original instruction offset.

### Remaining embedding questions

The harness feeds trusted, generated source. It checks common lexer/parser recovery and unresolved symbol handling. Backend assertions and out-of-memory paths in the upstream compiler still need an audit. Reusing the compiler required keeping register names alive across arena resets and clearing cached inliner AST references before dropping their arenas. Runtime integration also requires validating stack walking and unwind behavior on Windows. Windows ARM64 is a separate ABI and platform check.

## Runtime integration after Stage 0

Chaplain is opt-in through `RUSTYOND_CHAPLAIN`, set to the absolute path of the library built by `stage0.py`. Rebuild the library for compiler ABI 2, which reports executable mapping size. `RUSTYOND_CHAPLAIN_STATS=1` reports promotion, execution and guard counts, total lowering and compile time, peak single-compile time, time inside generated code, and mapped RX bytes at VM teardown.

A procedure becomes a candidate after 32 entries or 256 taken, scheduler-checked backedges. Backedges prepare the next invocation without transferring a running frame. Fresh invocations reuse the admission lookup when they start a backedge sampler. A cached rejection skips bytecode identity checks and lowering. When the 64 compiler attempts are exhausted, unknown procedures go directly to the interpreter without a bytecode scan or hotness update. Existing native entries still verify the original DMB code. Oversized bodies and bodies that only move and return values stay in the interpreter. The per-VM cache holds the hotness, rejection and executable state and is recreated on reboot.

`RUSTYOND_CHAPLAIN_MAX_WORDS` selects the bytecode limit from 1 to 1,024 words and defaults to 256. Validation independently caps decoded instructions at 512, control-flow edges at 768 and generated source at 64 KiB. The compiler shim still enforces its per-mapping and aggregate memory limits. `RUSTYOND_CHAPLAIN_COMPILE_MS` sets the cumulative per-VM compiler budget from 1 to 500 ms and defaults to 500 ms. Spending either the time or attempt budget stops new promotions while keeping existing native code callable. The time budget is checked when a synchronous compilation returns. A hard timeout for an individual compilation requires separate compiler isolation.

The large-body DMB fixture returns the same result under both word limits and enters native code only with the larger limit. One Windows release run spent 29.8 ms compiling it, exceeding half of a 50 ms tick. A separate 1 ms cumulative-budget fixture closed admission after two attempts and continued to enter earlier compiled code.

On the same unmodified /tg/station DMB, an instrumented run with the word limit raised to 1,024 still exhausted all 64 compiler attempts. It compiled one body above 256 words. That 295-word body had 64 initial guards and no native entries before cooldown. The run spent 92.01 ms in compilation, with a 13.57 ms peak. The widened limit exposed more opcode and operand rejections during profiling.

The VM reads stable admission decisions from indexed cells. Rejected and budget-excluded frames bypass the native candidate routine before frame preparation or access to the executable cache.

After 64 consecutive initial guards reject a compiled procedure's frame, the VM skips preparation for its next 256 initial invocations. It retries the still-mapped code at the next invocation and clears the cooldown on a successful entry. A failed retry starts another cooldown. Resumption after an interpreted call still uses the verified successor and preserved jump fuel. Guards inside generated code and guards on call resumption do not count toward the cooldown.

The numeric path reads finite numeric arguments through `Frame::argument` and requires locals to be initialized on every incoming path before reads. It lowers numeric constants, locals, arithmetic, comparisons, assignments, increments, conditional branches, checked loops and returns from validated DMB word offsets. Exceptions, explicit suspension and background frames use the interpreter. Numeric overflow, division by zero and the independent native jump budget return before the unexecuted instruction, with the original PC, live operand stack, changed locals, flag, source position and remaining loop budget. The interpreter then performs that instruction, including the actual loop check and parking when needed.

Generated code reads the procedure's immutable `F32` constants through a separate pointer. Per-call buffers are sized for arguments, local slots, the operand stack and fixed control values. Frame preparation visits the argument and local indices identified by validation.

Scalar read helpers cover ordinary fields on `src` or the already-selected receiver and positional reads from an ordinary list argument. The helpers share the interpreter's field and list resolution rules and return only finite numeric values. The VM frame retains the receiver through the call and the helper checks the deletion epoch before reading. Unsupported receivers, proxy or contents lists, alists, nonnumeric results and invalid positions fall back before the original read. Fused list reads restart at the receiver load and reject jumps into the fused sequence. Field and list read and guard counts are included in per-VM statistics.

A direct global or parent procedure call hands the materialized frame to the existing interpreter at the call instruction. Parent calls support implicit argument forwarding and explicit positional arguments. A synchronous result can enter the verified native continuation when the stack and local guards succeed after deletion reconciliation. The native jump budget is shared across these entries. When a result requires interpreter handling, execution continues after the completed call. Errors and sleeps follow the existing interpreter call and continuation paths. Procedures that only forward arguments and return a call result remain interpreted.

Positional method calls use the same handoff for both expression and statement calls. The VM resolves the original operand and receiver, executes the method, and retains its normal exception and sleep behavior. Tagged code can resume after a text result. When the verified successor is an immediate `Pop`, the VM discards a returned list or object and can resume natively at the next instruction. The discard runs through the interpreter's existing reference handling. A managed call result that stays on the operand stack and an argument-list call use the interpreter path.

The warmed `chaplain_methods` fixture checks a discarded list result, a retained list result and a call that sleeps before returning the discarded list. In a 6,000-call release fixture, the result and all 6,000 method effects matched. The earlier build guarded all 5,969 warmed resumptions. The updated build resumed all 5,969 natively. Across five runs per mode, the wrapper's median profiled self time was 12.74 ms interpreted, 15.88 ms with the earlier JIT and 15.54 ms with the updated JIT. This measures a short statement wrapper where spanning the dispatch still costs more than interpreting it.

Linux x64 and Linux AArch64 CI also execute the runtime's generated function from its initial entry and the verified successor of a direct call. The tests check stack and fuel across that boundary and verify native updates and guarded exits for a scalar argument shadow. [Chaplain Linux execution checks](https://github.com/RandomDudeFromTheRim/RustDream/actions/runs/48785784168)

### Tagged operands

The compiler resolves mob constants through the current world's mob table
and classifies generic typepaths from the class path before emitting code.
Invalid indices keep the procedure in the interpreter. Run Stage 1 with
`--types-dmb tests/probes_diff/chaplain_types/chaplain_types.dmb` to check
three native returns with a mob table ordered differently from the classes.

A procedure that contains a supported null, text or typepath constant can use a separate 64-bit operand lane. Zero selects the existing `F32` lane, and other words preserve the BYOND tag and 32-bit payload. Pure scalar procedures keep the original numeric guards and do not initialize the tagged lane. Arithmetic and scalar writes guard before reading a tagged operand. The runtime uses its existing truth, null and equality rules for tagged operands and restores each live operand at a call, return or interpreter exit.

Native object and list operands borrow from the frame's `src` or its argument vector. Those owners remain visible to reclamation. Native writes cannot replace `src` or an argument slot holding a reference. The native helpers read VM state and the interpreter restores normal ownership before it mutates a list or dispatches a call. Operations that would place a reference in interpreter scratch, reference-valued call results that remain on the operand stack, and arguments accessed through a materialized argument list use the interpreter. The `chaplain_tagged` fixture checks exact native execution, identity, a list mutation during a delegated call, a division error with a live borrowed operand, and sleep.

On actual receiver deletion, the deletion-epoch check ends the matching active frame with its existing return slot `.`. A nested callee with a different receiver can finish, and a suspended frame keeps the scheduler's existing deletion checks. The `chaplain_src` fixture checks returned source identity, a delegated call that removes the receiver, preservation of a previously assigned return slot, and direct self-deletion.

The four receiver checks matched fresh DreamDaemon output with Chaplain disabled. With Chaplain enabled, 174 targeted differential checks passed. The warmed source fixture entered tagged code, handed off the deleting call and returned the saved `.` without a native resumption.

Windows release verification exercised 18 tagged native entries and 20 tagged operations in the fixture, including two numeric resumptions and an interpreter continuation with a managed result. The same unmodified /tg/station DMB admitted 27 of 1,595 candidates and ran 55 tagged entries, with zero direct runtime-error lines. Field helpers recorded 4,583 successful reads. The existing equal-work scalar benchmark returned the same result and took 73.04 ms interpreted and 11.03 ms through Chaplain in the median run.

After tagged operands, method statements were the first blocker for 153 live candidates. The interpreter profile attributed 280 ms of exclusive time to six of the highest-cost procedures first blocked by expression method calls. Both bytecodes use the same VM dispatch path. This makes them a suitable boundary for testing tagged arguments, method effects, returned values and suspension together.

The method batch passed 131 Windows release differential checks and the warmed native verifier. The same /tg/station DMB admitted 62 of 1,595 candidates and recorded 14,784 native entries, including 2,885 tagged entries and 3,289 method handoffs. Across all call forms, 3,622 handoffs resumed natively and 970 continued in the interpreter at a result guard. The boot completed with zero direct runtime-error lines. Cached member loads and list creation were the most frequent remaining first blockers.

The Windows verification uses the normal DreamDaemon differential harness and a second check that ensures the fixture really entered native code. Run the numeric probe once to produce its DMB, then point the verifier at the release runtime and compiled library.

The Windows x64 release passed 70 targeted differential checks for the Chaplain fixtures, arithmetic, checked loops, argument dispatch, callback and cache roots, and sleep continuations. An earlier run passed 67 checks for lists, alists, atom views, argument lists, callback roots, cache roots and sleep continuations.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tests/probes_diff/run_diff.ps1 -Probe chaplain_numeric,chaplain_fields,chaplain_lists,chaplain_calls,chaplain_parents,chaplain_nulls,chaplain_arguments,chaplain_return_slot,loopbudget -Quiet
python tools/chaplain/stage1.py --runtime target/release/byond-dmb.exe --library target/chaplain-stage0/chaplain_holyc.dll --fields-dmb tests/probes_diff/chaplain_fields/chaplain_fields.dmb --lists-dmb tests/probes_diff/chaplain_lists/chaplain_lists.dmb --calls-dmb tests/probes_diff/chaplain_calls/chaplain_calls.dmb --parents-dmb tests/probes_diff/chaplain_parents/chaplain_parents.dmb --nulls-dmb tests/probes_diff/chaplain_nulls/chaplain_nulls.dmb --arguments-dmb tests/probes_diff/chaplain_arguments/chaplain_arguments.dmb --return-slot-dmb tests/probes_diff/chaplain_return_slot/chaplain_return_slot.dmb
```

### Measure an unmodified headless boot

`bench.py` alternates interpreter and Chaplain runs from fresh copies of the same offline seed folder. Prepare the seed with the compiled DMB, its matching RSC, the local native libraries it needs, and a default offline configuration. The runner uses `psutil` for peak RSS and resource limits, holds the compiler settings constant, and stops after MC initializes. It does not open a game listener. Its tick timings include all active ticks that reached the existing 1 ms slow-tick logging threshold.

```powershell
python tools/chaplain/bench.py --runtime target/release/byond-dmb.exe --library target/chaplain-stage0/chaplain_holyc.dll --seed <offline-seed-folder> --pairs 3
```

The Windows x64 release at `1504dbf` completed three boot pairs of an unmodified /tg/station DMB using an offline copy of its assets and tracked configuration from `b3949ec3`. The DMB SHA-256 was `add2d789a317f73620f2868c20d6d613ad4c909ad7279c8d5e836c72a4305cf8`. All six boots reached MC initialization with zero direct runtime-error lines.

| Measurement across three boots | Interpreter | Chaplain |
| --- | ---: | ---: |
| Median time to MC ready | 46.489 s | 46.269 s |
| Range of times to MC ready | 46.101–46.824 s | 46.126–46.354 s |
| Median peak RSS | 1,473.2 MiB | 1,479.0 MiB |
| Median of per-run p90 active ticks at or above 1 ms | 142.915 ms | 144.598 ms |

Each Chaplain boot compiled 16 procedures, rejected 1,579 candidates and recorded 3,944 native entries. No candidate hit the compile limit. The compiled procedures occupied 64 KiB of RX mappings. Median total compile time was 9.84 ms, peak single-compile time was 1.25 ms, and median time inside generated code was 1.21 ms. Each boot recorded 1,206 native field reads and 2,216 field guard exits. These boots gave mixed paired timings and cover startup with zero clients. Chaplain stays opt-in pending representative round measurements.

### Diagnose coverage

The `[chaplain-reasons]` record breaks down promotion rejections and field exits. It records the first eligibility blocker per rejected body, up to 64 distinct reason buckets with a separate overflow count. Field exits distinguish receiver state, special field kinds, invalidation, and the returned value's type and finiteness. It reports up to 32 field-exit buckets keyed by procedure index, original DMB word offset and reason, with a separate overflow count. Use `bench.py --coverage-only` for one instrumented game boot. Counts refer to actual attempts within enabled executions.

Use `bench.py --profile-only` for a separate, interpreter-only boot. It uses the exclusive procedure profiler and runs the same eligibility analysis after execution for the 128 most expensive procedures. The report ranks blocker families by the summed interpreted self time of those procedures and reports their executed segment counts. The first blocker identifies where lowering stopped. The attributed time covers the procedure's entire measured self work, including any built-in work, so it cannot estimate the time spent in that individual opcode or the speedup from adding it. Bodies that exceed the validation size cap are visible in this profile even when live promotion bypasses them.

Use paired runs with `--timing-only` for wall measurements with Chaplain's diagnostic timers and reporting disabled. Collect promotion and exit counts in separate runs from the same seed.

`--steady-ticks N` runs the existing scheduler for exactly `N` ticks after initialization without a listener. The runner reports elapsed post-boot tick time and throughput separately from startup, labels the 1 ms tick-sample cutoff, and reports Chaplain counters accrued after the boot checkpoint. A separate `--coverage-only --phase-timing` run measures cache lookup by outcome, pre-lowering hotness bookkeeping, resumed interpreter sampling, frame preparation, native callbacks and frame restoration. The budget-exhausted lookup count is a count of bypassed invocations, including procedures that would have stayed cold. The native interval excludes the measured callback bodies in its exclusive figure. These timers add instrumentation overhead. Use timing-only runs to compare wall times.

`--round-ticks N` uses the existing headless round driver for DMBs with its round globals. Set `--round-debug-field` to the game's existing debug field on `GLOB` when it differs from the driver's default `Debug2`. It measures setup separately, waits for playing state, then measures exactly `N` in-round ticks. It reports the existing scheduler audit counts and snapshots Chaplain counters at the start of the timed window. The same seed can be used without editing its DMB. This measures an idle round without player interaction.

Non-round benchmark runs count direct `runtime error:` lines. Historical boot-only error counts use that measure. The round audit also counts uncaught errors delivered to the game's `world.Error` handler. `--audit-errors` reports the boot, setup and playing counts and groups them by procedure, message and call chain. Paired comparisons normalize each run's disposable directory name and retain the original messages in each run's report.

Use `--asset-root` and repeated `--asset` paths to include files that game code or a native extension reads directly from disk. Each run copies the selected relative paths into its disposable directory before overlaying the seed DMB and offline configuration. For the measured /tg/station build, Greyscale's RustG jobs read `code/datums/greyscale/json_configs`, and DMI metadata reads use raw paths under `icons`. The DMB and RSC alone leave those files unavailable to RustG.

On runtime `a909078` and /tg/station `b3949ec3`, an interpreter/Chaplain pair with the lightweight seed reproduced 4,454 audited errors in each mode. The counts matched by procedure and message after normalizing the disposable directory. Including call chains left six differently attributed events per mode. The largest clusters were 2,517 dependent IconForge config lookup errors, 650 config-load and JSON errors, and 693 DMI metadata errors. The Chaplain run compiled 64 procedures and entered native code 27,750 times.

Adding the static runtime assets reduced the totals to 691 and 711. All were boot events. The interpreter reported 345 failed behavior-tree loads, and Chaplain reported 355. Each failed load generated two events. The remaining event in each mode was RustDream blocking the optional Windows startup toast's shell command. The source checkout contained all 57 named compiled trees under `build/behavior_trees`, which /tg/station's deployment script includes.

With the compiled tree directory included and `TOAST_NOTIFICATION_ON_INIT` commented out in the offline config, both modes completed initialization, round setup and 240 playing ticks with **zero audited errors** and **zero queue failures**. The DMB, RSC and RustG DLL matched the lightweight seed byte for byte. Chaplain compiled 64 procedures and entered native code 129,160 times across the run, including 15,198 entries during playing ticks. Peak RSS was 2,822 MiB interpreted and 2,804 MiB with Chaplain. The two runs recorded different numbers of audited calls, so these results verify the error outcome for the fixture.

For this build, the complete-input run used these paths from the matching game checkout. The seed contains the DMB, RSC, RustG DLL and offline configuration.

```powershell
python tools/chaplain/bench.py --runtime target/release/byond-dmb.exe --library target/chaplain-stage0/chaplain_holyc.dll --seed <offline-seed-folder> --asset-root <game-checkout> --asset _maps --asset build/behavior_trees --asset code/datums/greyscale/json_configs --asset icons --asset strings --asset sound --asset html --asset interface --asset tgui/public --asset tgui/packages/tgfont/dist --round-ticks 240 --round-debug-field debugging_enabled --audit-errors --pairs 1 --memory-mib 3300 --timeout 240
```

The phase report includes a bounded row for each compiled procedure. It records compiler time and mapped bytes, attempted entry guards and successful starts, native resumptions and guarded resumptions, interpreter handoffs, and native frame costs. The workload window shows activity since its checkpoint. The guard streak and peak streak describe the procedure's lifetime in this VM. Entry guard streaks distinguish repeated failures before native work from procedures that run part of the body before exiting.

Two timing-only pairs using the same unmodified /tg/station DMB and its existing `debugging_enabled` field completed 240 playing-state ticks per run. Median initialization was 45.38 seconds interpreted and 46.06 seconds with Chaplain. The playing-state medians were 5.64 and 5.71 seconds, respectively. All four runs recorded 4,454 cumulative audited errors and zero queue failures. The pairs recorded 18,866/18,859 and 19,061/19,072 audited calls. These idle rounds showed no throughput improvement.

The separate phase run before entry cooldown recorded 4,220 initial guards during playing ticks. The wardrobe procedure that hands an item to storage accounted for 4,068 guards and had no successful native entry. The game source passes that item to other procedures. Its attempts took 1.31 ms of the 4.26 ms measured in frame preparation. The cooldown applies to this repeated entry failure using observed guards in any procedure.

The corresponding 240-tick phase run with cooldown recorded 16 initial guards and 4,280 skipped preparations. Total measured preparation was 3.02 ms, compared with 4.26 ms before cooldown. The runs recorded 7,714 and 7,819 native entries respectively, with slightly different subsystem call counts. Both recorded 4,454 cumulative audited errors and zero queue failures.

With the wider word limit, an interpreter profile of the same playing-state workload ranked explicit `src` loads first. They blocked eight of the 128 analyzed bodies, representing 122,492 executed segments and 1.09 seconds of measured self time. The `0x6d` family was next at 0.67 seconds, and cached member reads followed at 0.49 seconds. The timings cover the whole rejected procedures.

An instrumented 240-tick before/after pair confirmed that the shared lookup preserved 64 compiled procedures, 1,547 rejections and zero direct runtime-error lines through the end of the run. The two runs made about 2.5 million timed lookups from startup through tick completion, at 60.7 and 59.5 ns per lookup. The timer covered the primary lookup and excluded the second lookup removed by the change. The two runs took 6.33 and 6.21 seconds for the post-boot ticks, with 8,751 and 8,756 native entries. This single instrumented pair is insufficient to establish a throughput gain.

Pass `--dm-compiler` with the path to `dm.exe` to make `stage1.py` generate and compile its capacity fixture. That fixture fills the 64-attempt budget, confirms that a previously compiled procedure still enters native code, and checks that warm rejected and budget-excluded calls produce the same result as the interpreter.

With the budget bypass in place, the same offline DMB completed 240 post-boot ticks in 6.13 seconds with zero direct runtime-error lines and 1,565 MiB peak RSS. The new phase counters recorded 446,985 post-boot lookups. Cached rejections accounted for 396,401 of those lookups and 24.43 ms of the 29.17 ms measured there. The cap bypassed 35,275 invocations. Hotness bookkeeping took 0.11 ms and compiled frames took 7.79 ms to prepare. The runtime made 8,751 native entries and spent 1.68 ms in the generated intervals after subtracting measured callback time.

With `--dm-compiler` and `--time-admission 7`, the admission fixture times 200,000 calls to one interpreted procedure with Chaplain enabled. It checks the result and confirms 199,968 cached rejections in each instrumented run. Comparing the cap change to the direct rejection path in before/after/after/before order, the median elapsed time without diagnostic timers fell from 139.45 to 135.92 ms across 14 runs per build. Elapsed time includes process startup. The timed lookup itself stayed around 52 ns per rejection on both builds. This fixture measures the host cost of bypassing native setup in a workload dominated by cached rejections.

In the 6,000-call scalar fixture, immutable constants and sparse frame preparation cut instrumented preparation from 1.51–1.54 ms to 0.75–0.80 ms. Both builds produced the same result and verified 5,996 native entries. Across ten timed runs per build without Chaplain diagnostic timers, median procedure self time fell from 11.00 to 10.36 ms.

A diagnostic rerun on the same /tg/station DMB reproduced 16 compilations and 1,579 rejections. It recorded 1,206 successful field reads and 2,218 field exits, two more exits than the earlier runs. Of those exits, 1,349 returned a nonnumeric value and 869 returned null. The interpreter profile put the size cap first for 59 of the 128 analyzed bodies, representing 22.88 seconds of measured self time. The largest of those bodies uses map block creation, reference iteration, list updates and calls. Within the size cap, `IsNull` (`0x9e`) was the highest-ranked first blocker, accounting for 13 procedures and 1.12 seconds of their self time. It was also the first blocker for 257 live promotion candidates.

Chaplain lowers `isnull` on procedure arguments and on values already proven numeric. Argument predicates share the interpreter's treatment of null and deleted values. The VM snapshots predicate results at each native entry after reconciling deletion. If the same argument appears in numeric code, the native path checks the argument's numeric tag at that later read. This lets a null branch finish natively and preserves the original read PC on any subsequent numeric fallback. Fused argument predicates reject control flow into the middle of the sequence.

In an exploratory release test, a wrapper containing only an argument null test and a return took a median 20.71 ms interpreted and 48.66 ms through Chaplain across 120,000 equivalent invocations. A null test by itself therefore does not satisfy the promotion work check.

To compare equivalent predicate work, compile the `chaplain_nulls` probe and pass its DMB to `stage1.py --nulls-dmb` with `--time-nulls 5`. The tool first verifies native entry counts and then runs paired procedure-timed comparisons with Chaplain's diagnostic timers disabled. Each timed run checks the result and the total procedure invocation count and measures the time spent in the procedure separately from startup time.

On Windows x64 the five mixed-work pairs each made 6,000 calls, split between a null fast return and 128 checked arithmetic iterations. Both modes returned 96,000. The separate instrumented run recorded 5,996 native entries after promotion by checked backedges. Median procedure self time was 73.80 ms interpreted and 10.76 ms with Chaplain. Repeating the same five pairs after the return-slot changes gave 72.86 ms and 11.04 ms. This measures a synthetic numeric workload.

The unmodified /tg/station boot with predicate lowering still compiled 16 of 1,595 candidates and recorded zero native argument-predicate entries. Argument assignment (`0x34` with `AM_ARG`) went from the first blocker for 5 candidates to 203. A separate interpreter-only profile ranked it as the first blocker for 11 of the 128 analyzed procedures, covering 60,990 executed segments and 1.05 seconds of their exclusive work.

Scalar argument assignment covers `SetVar` and assignment used as an expression. The generated code admits stores only to an existing, unmaterialized argument vector slot whose original value is null or numeric. It updates the numeric and null information within the native segment, and writes back changed slots before returning, handing off a call, or falling back at an instruction. Materialized argument lists and replacement of a reference-valued argument use the interpreter's normal write and ownership path. DMeow's explicit distinction between exposed argument storage and shadow slots informed this boundary.

With argument stores, the same /tg/station boot admitted 17 of 1,595 candidates. It performed 118 native argument writebacks and recorded 118 additional field exits classified as special fields. The ordinary-field successes and previous null and nonnumeric exit counts held steady. Both boots completed without runtime errors, and wall time was 47.58 seconds interpreted and 47.62 seconds with Chaplain in that pair.

The site report attributed all 118 new exits to the return of `color` in the blood-type getter. Its data is a color string or matrix and belongs on the interpreter path. The largest nonnumeric bucket was the getter returning a gas-mixture datum, and the null bucket was the airlock timer's fallback field. No coordinate, contents, type, or location guard fired in this boot. The site report distinguishes unsupported value types from field resolution failures.

Implicit parent calls (`0x2c`) were the first blocker for 308 candidates after argument stores were added. Chaplain uses the decoded successor for both parent-call lengths. The VM still resolves the parent or built-in, determines the test flag, and handles the result and any suspension. DMeow's separate forwarded and explicit parent-call forms informed the check, while runtime dispatch stays in RustDream.

Enabling parent calls admitted 21 of 1,595 candidates on the same /tg/station boot. The VM recorded 441 native handoffs to its parent dispatcher and 441 native resumptions. The boot had zero direct runtime-error lines. Assignment to the procedure return slot `.` then became the first blocker for 299 candidates.

An interpreter-only profile ranked return-slot assignment as the first blocker for eight of the 128 analyzed procedures, with 31,870 executed segments and 683 ms of their exclusive work. Chaplain supports numeric reads and assignments of `.` and commits a changed slot before any call, fallback or return. Reads of an unset or nonnumeric slot and writes over a reference-valued slot use the original interpreter operation.

Return-slot support raised admission on the same /tg/station boot to 24 of 1,595 candidates, from 16 before these coverage changes. That run made 7,998 native entries, committed 2,936 numeric return-slot updates, compiled in 18.12 ms and held 96 KiB of executable mappings. Time inside generated code was 3.10 ms. The remaining first blockers were led by text constants, cached member access and method calls. The boot completed with zero direct runtime-error lines. The coverage counts do not establish a /tg/station speedup.

In the final interpreter profile, 59 of the top 128 bodies still hit the size cap and accounted for 22.92 seconds of exclusive work. Among bodies within the cap, the highest attributed costs came from icon creation (1.09 s), a cached-field increment in world resizing (0.72 s), list creation (0.54 s), typepath constants (0.51 s), and an atom-kind predicate (0.43 s). Those times cover whole procedures. The next coverage work needs to account for tagged values, allocations, and ownership during interpreter hand-back.

### Further coverage and performance checks

1. **Extend numeric coverage.** Keep explicit opcode semantics and whole-procedure eligibility. `predecode.rs` holds records at every bytecode word, including operand words, so its `Raw` entries cannot establish instruction boundaries. Extend the finite numeric subset only with targeted tests for unset locals, coercions, signed zero, NaN and infinity, and the original interpreter errors. Preserve per-operation `F32` rounding without reassociation or implicit fused operations.
2. **Measure compilation pacing.** The current VM uses bounded synchronous promotion. Measure per-tick compile latency on representative workloads before changing compile pacing, eviction or publication. Keep procedure identity tied to the original DMB code and executable pointers alive through their native calls.
3. **Keep the interpreter's exits exact.** Start by guarding numeric inputs and leaving arguments or slots with unsupported tags to the interpreter. For later helpers, record the original PC, live operand stack, local/argument changes, flags, and source position as needed. Place each exit before the unexecuted operation or after the last committed effect so fallback does not repeat a field/list write or call. Native-held references must be visible to existing frame roots, reference counting and deletion handling at every helper or safepoint. Do not retain borrowed field/list pointers across a callback. Reuse the deletion-epoch reconciliation in `execute.rs` at reference-bearing boundaries and keep sleep/spawn continuations in `shared_code.rs` in interpreter format.
4. **Preserve loop timing and measure payoff.** `ticker.rs::loop_back_jump` implements the loop counter, warning and background parking. `execute.rs` charges specific opcodes, including `0x0f9`/`0x0fa` even on their fall-through path. Native code must charge those events and hand a fully materialized frame to the same scheduling path at the exact next PC. Reject cycles that can bypass the verified loop accounting. Compare JIT-on and JIT-off for identical workloads and retain interpreter/oracle differential coverage. Report eligible and rejected procedures, compile time, native time, exit counts, executable bytes and peak memory alongside foreground tick latency and total throughput. Use a representative live profile to decide whether code generation earns back its cost.
