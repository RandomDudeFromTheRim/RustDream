# RustDream

RustDream is an experimental BYOND-compatible server runtime written in Rust. It loads
compiled DM worlds (`.dmb`) and their `.rsc` resources, executes DM bytecode, and speaks
the network protocol used by stock DreamSeeker clients. The goal is faithful
DreamDaemon behavior, with the native engine as the reference.

Development currently happens on [`refcount-clean`](https://github.com/RandomDudeFromTheRim/RustDream/tree/refcount-clean).
Compatibility and long-round reliability are still works in progress.

> **Private repository.** Recorded DreamDaemon protocol fixtures and /tg/station UI
> data are embedded in `src/net/world.rs` for regression tests. Keep the repository
> private and push only to the configured private `origin`.

## Current capabilities

- DM objects, type paths, lists and associative lists, initializers, proc dispatch,
  runtime-error containment, and sleeping/spawned proc continuations.
- Map loading, spatial indexing and queries, dynamic areas and turf updates.
- Icons and DMI resources, appearances, overlays, filters and animation publication.
- Regexes, matrices, savefiles, JSON, SQLite and native-extension integration.
- DreamSeeker connections, map/HUD updates, input, verbs and argument pickers,
  sound and browser/UI delivery.
- Headless boot/round drivers, differential probes, live-client regressions,
  profiling and memory diagnostics.

These are implemented areas, not a claim that every engine behavior is covered.
[Runtime status](docs/RUNTIME-STATUS.md), [parity gaps](docs/PARITY-GAPS.md) and
[network coverage](docs/NETWORK-TODO.md) record the limits.

## Recent work

The latest branch includes read-only DMB/RSC mappings and reuse of the boot DMB
mapping during server setup. It also includes mapped-instance initializer work,
explicit list-deletion handling and additional re-sleep regression coverage.

Memory work reclaims private icon-mutation results, bounds retained resource
decodes with a byte-budgeted LRU, reuses decoded bases still owned by live values,
and clears filter metadata when its IDs die. Animation pruning reuses its buffer,
and memory reports now distinguish live payloads, reserved tables and reclamation
settings. The default decoded-cache budget is 64 MiB (`RUSTYOND_ICON_CACHE_MIB`).
See [performance and memory notes](docs/PERFORMANCE.md).

Root-aware lifetime reclamation and hours-long memory stability remain open work.
Large-world zero-count reclamation is still opt-in (`RUSTYOND_REFCOUNT_COLLAPSE`)
while native-root coverage is under review.

## Recorded validation

Results below are dated evidence, not a fresh certification of every later commit.
The December 1 results cover the memory-fix series through `977827f`; the archive
mapping and list-deletion commits pulled afterward have not been revalidated here.

| Check | Last recorded result | Coverage / limits |
|---|---|---|
| Release unit tests, 2026-12-01 | 278 passed; 4 benchmarks ignored | 57 socket/server tests excluded from the server-free run |
| Offline differential suite, 2026-12-01 | 2,498 matched; 57 N/A; one `CACHE_MISS` | Nonzero exit: `mapinstanceinit` lacked a matching cached oracle; no compared-value mismatches |
| Icon checks with strong decode-cache retention disabled, 2026-12-01 | 64 passed | Additional cached-native comparisons |
| OpenDream corpus, last recorded 2026-11-29 | 476 passed; no compared mismatches | 1 oracle exclusion, 47 compile skips, 169 flag skips |

N/A and skipped rows are not successful behavior checks. Native comparisons,
unit tests and live-client checks cover different parts of the runtime.

## Build

Use a Rust toolchain and the native build tools required by its target.
The development and oracle tooling is primarily Windows-oriented.

```powershell
git clone --branch refcount-clean https://github.com/RandomDudeFromTheRim/RustDream.git
cd RustDream
.\tools\cargo.ps1 build --release
```

The executable is `target\release\byond-dmb.exe`. Use release builds for gameplay
and performance measurements. From a shell without the Windows PowerShell stderr
quirk, `cargo build --release` works directly.

## Run a compiled world

The managed launcher uses the world's directory for its working files and keeps
a pidfile and logs:

```powershell
python tools/scripts/serve.py start --engine ours --dmb C:\games\example\world.dmb --port 25567 --build release --max-sec 0
python tools/scripts/serve.py stop --port 25567
```

Connect DreamSeeker to `byond://127.0.0.1:25567`. `--max-sec 0` leaves the server
running until stopped; the launcher otherwise has a watchdog. Native libraries
must match the runtime's architecture.

## Test

```powershell
.\tools\cargo.ps1 test --release
powershell -NoProfile -ExecutionPolicy Bypass -File tests\probes_diff\run_diff.ps1 -Build release
python tests/opendream/run_od.py -j 8
```

The differential harness uses BYOND 516.1667 at
`C:\Program Files (x86)\BYOND\bin`, or the directory set in `BYOND_BIN`.
The byondapi oracle library also needs the `i686-pc-windows-msvc` Rust target
because native DreamDaemon is 32-bit on Windows.

For checks that do not start server tests or generate DreamDaemon oracles:

```powershell
.\tools\cargo.ps1 test --release -- --test-threads=1 --skip net::server
powershell -NoProfile -ExecutionPolicy Bypass -File tests\probes_diff\run_diff.ps1 -OfflineOracle -Build release -Quiet
```

`-OfflineOracle` fails on missing or stale native caches. `-ReuseOracle` reuses
valid caches but starts DreamDaemon when they need refreshing. Generated outputs,
wire captures and oracle files stay out of git.

## Project map

| Path | Purpose |
|---|---|
| `src/format/` | DMB/RSC parsing and archive mappings |
| `src/runtime/` | VM, values, objects, lists, scheduling and intrinsics |
| `src/net/` | DreamSeeker protocol and client-state publication |
| `tests/probes_diff/` | Native DreamDaemon differential regressions |
| `tests/opendream/` | Additional language/runtime corpus |
| `tests/live/` | Stock-client regression tooling |
| `tools/scripts/` | Build, server, boot-watching, analysis and profiling tools |
| `docs/` | [Current status](docs/RUNTIME-STATUS.md), [debugging](docs/DEBUGGING.md), [testing](docs/TESTING.md), [profiler](docs/PROFILER.md), and [reference materials](docs/MATERIALS.md) |

## Behavior and provenance

Engine source analysis establishes behavior; DM documentation and native probes
support and test it. OpenDream is an additional implementation and test corpus,
while DreamDaemon remains the oracle. See [faithfulness rules](docs/FAITHFULNESS.md).

The project grew out of `runtime-modular/` in the earlier `byond500` tree; the
network implementation joined the split repository in November 2026.
Native binaries and reverse-engineering material remain in the separate local
`byond-re` workspace.
