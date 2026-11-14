# BYOND DMB runtime — first modularization pass

This is a conservative source-layout refactor of the supplied Rust project. The goal is to make the existing parser, bytecode tooling, and runtime easier to inspect before deciding whether the reader should become its own crate or be ported to another language.

## Layout

```text
src/
├── main.rs                 # CLI, file loading, orchestration, report output
├── binary.rs               # Header, Reader, grid/string decoding
├── bytecode.rs             # access modifiers, operand decoding, disassembly
├── opcodes.rs              # existing generated opcode metadata (unchanged)
├── format/
│   ├── mod.rs
│   ├── tables.rs            # list/proc/var section and string-table discovery
│   └── layout.rs            # class/instance tables and complete layout parsing
└── runtime/
    ├── mod.rs
    ├── state.rs             # values, variables, frames, VM state
    ├── builtins.rs          # built-ins, list operations, formatting, JSON
    ├── dispatch.rs          # proc invocation and call dispatch
    ├── execute.rs           # bytecode interpreter
    └── scheduler.rs         # suspended frames and task draining
```

`main.rs` is now 777 lines instead of 5,387. The parser/format pieces are no longer interleaved with VM execution. `opcodes.rs` was carried over unchanged.

## What changed

- Existing code was moved into modules by responsibility.
- `pub(crate)` visibility was added to declarations, fields, and methods that need to be shared across sibling modules. This is deliberately crate-private rather than a public API.
- Module imports were made explicit.
- The CLI argument names and orchestration code were retained.
- The VM's instruction execution logic was not rewritten.

No parser or runtime algorithm changes were intended in this pass.

## What this does not do yet

This is a module split inside the existing Cargo package, not yet a separate `dmb-reader` Cargo crate or independent reader executable. That is the next architectural boundary to test: give the format code a stable parsed-file model, then make the runtime consume it as a dependency. Doing that after validating this mechanical split avoids mixing source extraction with API redesign.

The large `runtime/execute.rs` file contains the existing interpreter's single `exec` function. It is kept together intentionally; splitting its opcode match into handlers would be a behavior-affecting refactor and should be a separate, probe-driven task.

## Validation status

The environment used to prepare this archive did not have `cargo`, `rustc`, or `rustfmt` installed, so a compiler check could not be run here. Delimiter-balance and module-boundary checks were performed, but those do **not** establish that the project compiles.

On a Rust toolchain, the first checks should be:

```sh
cargo check
cargo build --release
```

Then rerun the existing BYOND 500/516 and TGStation oracle probes and compare their output with the pre-refactor build. Treat any mismatch as a regression; do not repair it with fallback parsing heuristics as part of this structural pass.

## Rollback

`backup/main.rs.before-modularization` is the original 5,387-line source from the supplied archive. `backup/main.rs.bak` is the pre-existing backup that was already in that archive.
