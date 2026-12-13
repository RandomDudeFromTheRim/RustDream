# Debugging and tooling

Shared tools for the work that kept being redone by hand. Prefer extending one of
these over writing a one-off script; if a one-off turns out to be needed twice,
move it here.

Public listener admission, receive-work and outbound-buffer controls are documented
in [NETWORK-LIMITS.md](NETWORK-LIMITS.md).

## Tools

| Tool | What it does |
|---|---|
| `cargo build --profile fast` | Debug build that rebuilds in ~2 s; overflow checks and debug assertions on. Release for TG boots. |
| `tests/probes_diff/run_diff.ps1` | Differential suite against dd.exe. `-ReuseOracle -Build fast -Quiet` while iterating (~25 s); `-Probe a,b`; ends with a `FAILURES:` list. |
| `tools/scripts/run_hidden.ps1` | Runs a PowerShell test script on a never-shown desktop under Windows PowerShell 5.1. Use `-Script tests/probes_diff/run_diff.ps1 -Parameters @{Probe='cacheroots';Build='release';ReuseOracle=$true;Quiet=$true} -Log logs/check.txt`; named parameters are a hashtable, and the script returns the child's real exit code. |
| `tools/scripts/new_probe.py` | Creates a probe whose oracle is written from every `/proc/tN` (shared `tests/probes_diff/_shared/oracle.dm`). |
| `tools/scripts/make_dmi.py` | Writes DMI fixtures (states, dirs, frames, movement, delays, per-pixel RGBA) from a JSON spec, e.g. `tests/probes_diff/iconblend/fixtures.json`. |
| `tools/scripts/dd_world.py` | Compiles a one-off world (a `.dme`, or a directory holding one, e.g. `tests/dd_worlds/`) and runs it once on dd.exe (no window), then with `--ours fast` under rustyond too (`--only-ours` skips dd.exe). Each run stops on `done.txt`, exit or timeout and reports the world's `log.txt`, its output, the files it left, and whether it finished, exited, crashed or hung. For behaviour a `tN` probe can't hold: dd.exe crashing, bytes of a file a world writes, files after the world ends. |
| `tools/scripts/machine_slot.py` | Runs a command while holding one of N machine-wide slots (`build` 3, `suite` 2, `tgboot` 1, `live` 1), so parallel agents queue for RAM-heavy builds, suites and TG boots instead of exhausting the 16 GB machine. |
| `tools/scripts/watch_boot.py` | Boot (TG by default) with progress, ETA and automatic stop on stall or MC init. `--until-init-complete` instead requires the game's initialization-complete line; listening mode requires this option because it has no headless MC summary. Counts VM diagnostics and timestamped DM runtime headers. `--profile` adds the profiler. |
| `tests/tools/check_reboot.py` | Native reboot/Del ordering and override checks; `--repeat`, `--no-parent`, `--long-del`, `--long-shutdown`. |
| `tests/tools/check_walking.py` | Fresh DD-vs-release comparison of directional and target-following walk timing, callback context/refcounts, replacement, cancellation, blocking, deletion, yielding/error containment and mover/target lifetime/slot order; enables the independent refcount audit. `--towards-only` limits the matrix, `--engine dd` prints only native observations. |
| `tests/live/check_reboot.py` | Hidden DreamSeeker reboot over one TCP socket; `--certify` also requires DD-certified account identity before and after reload. |
| `tests/live/wire_diff.py --out logs/wire/session.json` | Captures a scripted hidden-client session twice on DreamDaemon and once on RustDream. Reports frame counts and compares decoded HUD, map, image, animation and resource events between script markers. Use `--fixture image_composition` for nested images, `--fixture remote_vis` for projected turf and object updates, or `--captures DD1 DD2 OURS` to recheck saved captures. |
| `python tools/scripts/machine_slot.py live -- python -B tests/live/connected_soak.py --out logs/connected-soak` | Windows release measurement with a hidden DreamSeeker and a generic map workload. Requires Python's `psutil`. Reports active tick stages, command receipt to server flush, and localhost command to matching output frame. Samples server private bytes and retains the underlying timing logs. |
| `tools/scripts/bench_mixedlist.py OLD.exe NEW.exe` | Pairs release timings for 12,000 keyed inserts into a mixed list. Both binaries must produce the expected result. The timed interval excludes DMB loading. |
| `tests/live/check_walk_cancel.py` | Fresh DD-vs-release cancellation checks for default and overridden client movement and Center's usr-specific cancellation/null result, including a direction key on the hidden desktop; leaves the user's input untouched and closes its clients/servers. Run under `machine_slot.py live`. |
| `tests/tools/check_byond_export.py` | Four-way DD/RustDream Topic, attachment and savefile interoperability checks. |
| `tests/tools/check_walk_selection.py` | Exact seeded DD-vs-release tile away/random selection. Builds a test-only CRT seed DLL for i686/x64; the runtime has no fixture hooks. `--case random:plain:5:42` isolates one case; `--small-world` and `--view 1`/`--view 19x3` check default-distance boundaries. Failure JSON stays under ignored `logs/walk-selection/`. |
| `tests/tools/check_open_port.py` | Live native-oracle comparison of world.OpenPort startup, overrides, port changes, failed binds and close/reopen. |
| `tests/tools/check_http_export.py` | Generic HTTP Export comparison with native DD: ordered response lists, duplicate headers, body files, redirects, errors and timer progress. |
| `tests/integration/tgs_dmapi/check.py` | Compile the sibling TGS DMAPI source and verify Startup/Prime, validation-only shutdown and authenticated health Topic on both engines. |
| `tools/scripts/build_tg.py` | Builds /tg/station with one of its own compile-flag presets (`ABSOLUTE_MINIMUM`, `LOW_MEMORY`, `TESTING`...) or `-D` flags into `../tgstation/tgstation.<preset>.dmb`, leaving the normal `tgstation.dmb` alone. `watch_boot.py` and `serve.py` warn when a tgstation `.dmb` is older than the checkout's last commit or an uncommitted `.dm`/`.dme`/`.dmm`/`.dmf` edit, and print the rebuild command. The flags and presets come from TG's documented `tools/build/build_flags.jsonc`; `--list` prints them. See "/tg/station test builds" below. |
| `tools/scripts/serve.py` | Starts dd.exe or rustyond servers with no window and a pidfile; `stop` ends only what it started; a watchdog ends forgotten servers. |
| `tools/scripts/hud_timing.py` | Serves TG's Runtime Station with `RUSTYOND_WIRE_LOG=hud`, connects one hidden DreamSeeker and prints the per-client HUD refresh cost (fingerprint, rebuilds, skips); `--exe` measures a baseline copy. Run under `machine_slot.py live`. |
| `tests/live/seeker.ps1` | Drives stock DreamSeeker on a hidden desktop (no focus, cursor, visible window or screen capture); several clients at once with `-ClientPid`. See `tests/live/README.md`. |
| `tests/live/client_new.py` | Live check of `client/New`'s return value: serves the `tests/live/clientnew/case_*.dme` worlds on dd.exe and rustyond, connects one hidden DreamSeeker to each, and compares the `CN:` lines they log (connection kept or ended, the client's mob). Run under `machine_slot.py live`. |
| `tests/live/devtools.py` | Reads a live client's browser controls (tgui pages) over WebView2's DevTools port: page list, JS eval, console and network errors. |
| `tools/proxy/wire_relay.py` | Relay between client and server that logs every frame, one log per connection; `decode_capture.py` decrypts a log (`--hex N` for raw bytes), `compare_captures.py` diffs two. |
| `tools/proxy/animate_summary.py` | Decodes `0x00f0` frames in a wire capture and prints per-call shape, chain/count, delays and step fields (`--kind 0d` for image frames, `--stats` to aggregate); used to compare the per-call alignment with a dd.exe balloon capture. |
| `tools/scripts/at_rev.py` | Builds any revision once into `.worktrees/` and prints (or runs a command with) its binary, for before/after comparisons. |
| `tools/scripts/dead_code.py` | Splits compiler warnings into dead code (delete) and code only tests use (`#[cfg(test)]`). |
| `tools/scripts/checkout.py` | `sibling("tgstation")`: the repositories next to the main checkout, also from a git worktree. |
| `tools/scripts/resolve_conflicts.py` | Resolves a file's merge-conflict hunks by choosing `ours`/`theirs`/`both` per hunk, in order (read the hunks first). |
| `tools/scripts/replace.py` | Exact-text multi-file edits from a JSON spec, all or nothing, line endings kept. |
| `tools/cargo.ps1` | cargo for Windows PowerShell 5.1 with the real exit code (5.1 reports stderr output as failure). |
| `tools/scripts/session_timing.py`, `session_friction.py` | Where a Claude Code session's time went; which tool calls failed and why. |
| `tools/scripts/dmref.py` | Looks up the DM reference. |
| `tests/tools/check_root_report.py` | Seven offline headless checks of bounded non-deleting root reports. Compiles its tiny fixture in an owned temporary directory; starts neither DD nor a game server. |
| `tests/tools/check_large_roots.py` | Six offline headless checks above the 200,000-slot collection gate: disabled, enabled and guarded payload/visual runs; asserts vars/view-only owner survival, payload release and visual-cache cleanup. No server or DD; stable-ID tables remain allocated. |
| `tests/tools/check_large_boot.py` | Bounded headless boot with >210,000 slots created in world.New, then visual-owner allocation/release after New returns. Asserts tick progress, held-alias survival, destruction and cache cleanup with and without the reachability guard. No listener or DD. |
| `byond-dmb.exe game.dmb --auto --quiet --exec N --exec-list` | Runs a proc and prints its returned list as `EXEC-LIST` JSON rows with rendered keys, associated values and tags. Useful for inspecting production Spawn type lists without starting a client. |
| `--exec-seq-until PREFIX` | After `--exec-seq`, repeats its final read proc until its rendered result starts with PREFIX. Bounded to 1,000 extra polls and ten seconds. Used to wait for background-loop completion before comparing the complete oracle result. |
| `tools/scripts/dmb_rewrite.py` | Rewrites a `.dmb` into another GEN / min-compatibility layout (514, 515, class compat 468..516), lossless or refused; `--show` prints the version-gated fields. Used by `run_diff.ps1 -DmbRewrite` and `tools/scripts/dmb_versions.py`. |
| `tools/scripts/dmb_check.py` | Independent Python walk of a large-id 516 `.dmb` (all sections, with asserts), `--class PATH` field dump, `--string ID` string-table entry (the engine's fixed string ids, e.g. 5 = `Login`), `--exe` cross-check of `byond-dmb`'s section offsets. Checks `docs/dmb-format.md`. |
| `tools/scripts/savdump.py` | Decodes a `.sav` savefile block by block: header, nodes, unscrambled names and value bytes (`docs/savefile-format.md`). |
| `tools/scripts/show_oracle.py PROBE [--fail [--words]]` | A probe's oracle one check at a time; `--fail` puts rustyond's value beside it and `--words` prints only the differing words of long `name=value` lines. |

## Regression checks without DreamDaemon

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tests/probes_diff/run_diff.ps1 -OfflineOracle -Build release -Quiet
```

This compiles probes and executes Rust procs against matching cached native output.
It never generates fresh DreamDaemon oracles. A missing/stale cache is a failing
`CACHE_MISS`, not a pass or N/A; refresh it later with a normal authorized run.
`tests/probes_diff/check_offline_guard.ps1` tests the launch/deletion guard.

## /tg/station test builds

/tg/station has compile flags for testing, documented in `../tgstation/tools/build/build_flags.jsonc` (the same file drives its VS Code build tasks). `tools/scripts/build_tg.py <preset>` builds one beside the normal `.dmb`; boot it with `watch_boot.py --dmb ../tgstation/tgstation.<preset>.dmb` or serve it with `serve.py --dmb ...`.

None of TG's flags compiles code out: every subsystem initializes in every preset. They only choose which maps load (`SSmapping`), and the map decides what there is to run.

- `LOW_MEMORY`: Runtime Station (`FORCE_MAP="runtimestation"`), `SKIP_LAVALAND`, `SKIP_SPACE_LEVELS`. A small real station: APCs, an SMES and RTG, lights, air alarms, pipes, airlocks, computers. MC init in about 21 s on rustyond (354k objects; the full station: about 105 s, 1.37M). Use it for TG boots while iterating and for live-client checks of TG behaviour (verbs, HUD, chat, tgui, lighting, power).
- `ABSOLUTE_MINIMUM`: `runtimestation_minimal`, a 3 KB patch of space with one area, plus `MINIMAL_CENTCOM`, the two skips and `AUTOSTART_GAME` (no lobby). The station subsystems have almost nothing to process, and it boots no faster than `LOW_MEMORY` (about 20 s), so it is only worth it for checks that need no station at all.
- The full station (`tgstation.dmb`, `watch_boot.py` with no `--dmb`) is still the check before merging: it also loads Lavaland, space ruins (`seedRuins` template placement) and away missions, and at 1.37M objects it is where per-tick whole-world costs show.
- `TESTING`, `TESTING_LOW_MEMORY`, `MAP_TESTING`: TG's debug builds (`testing()` output, timer debug, live reference tracking).
- Single flags with `-D`, for example `-D UNIT_TESTS` (run TG's unit tests and shut down) or `-D REFERENCE_TRACKING_STANDARD`.

A client connecting from localhost gets TG's `!localhost!` admin rank (`ENABLE_LOCALHOST_RANK` in `config/config.txt`), so it sees admin verbs and context-menu entries that a remote player doesn't. Check player-facing behaviour with that in mind.

## Runtime switches (environment variables)
## Runtime switches (environment variables)

Set to any value to enable unless noted.

| Variable | Effect |
|---|---|
| `RUSTYOND_CRASH_LOG` | Path to a local fault log. Rust panics include details, PID, thread, simulation tick and active DM procedure index when available. Windows also records unhandled native exceptions with their code, fault address, module and relative offset when available. The file's parent directory must exist. Standard panic output and OS exception handling are preserved. |
| `RUSTYOND_PROFILE` | Per-proc inclusive (`[prof]`), self (`[proself]`) and root-action (`[proaction]`) time, plus per-opcode time (`[profop]`, `[proftarget]`), with totals and percentages. Printed every `RUSTYOND_PROFILE_EVERY` seconds (default 30) for the interval just ended, and at the end of a headless run even when MC initialization times out. Roughly doubles run time. |
| `RUSTYOND_PROFILE_PROCS` | Like `RUSTYOND_PROFILE` but skips the per-opcode timer: proc/action timing only, lower overhead. |
| `RUSTYOND_PROFILE_OPS` | Adds the per-opcode timer when `RUSTYOND_PROFILE_PROCS` is set. |
| `RUSTYOND_CAPTURE_FLAG` | [Live round profiler](PROFILER.md) with sampled DM call trees, serve timings, optional game-flow trace, and a local HTML report. |
| `RUSTYOND_SLOW_TICK_MS` | Positive millisecond threshold or `all` for every tick (disabled by default). Logs one `[slow-tick]` JSON row per selected active tick in live serving, `--until-mc`, or headless `--serve N`. `active_us` and `stages_us` measure synchronous work. Use `RUSTYOND_PROFILE_PROCS` separately if a slow VM stage needs proc-level attribution. |
| `RUSTYOND_MEM_LOG` | Initial and 15-second `[mem]` / `[mem-detail]` samples: live/dead IDs, reserved tables, list payloads, strings, unique pixels, caches, refcount queues and RSS/private bytes. Header estimates exclude some container/allocator overhead. |
| `RUSTYOND_ICON_CACHE_MIB` | Estimated decoded-icon LRU retention budget in MiB (default 64; 0 disables strong retention). Live values and stable resource bytes are separate owners. |
| `RUSTYOND_REFCOUNT_COLLAPSE` | Large-world reclamation is enabled by default. `0` is a diagnostic opt-out above 200,000 slots; maintained counts still update. `1` explicitly enables it and permits bounded collapse tracing. |
| `RUSTYOND_REFCOUNT_DRY_RUN` | `1` disables automatic reclamation on both small and large worlds (overrides `COLLAPSE=1`) and samples the zero queue without deleting candidates. Explicit DM `del()` is unchanged. Diagnostic-only: retained outgoing edges can change later counts. |
| `RUSTYOND_REFCOUNT_DRY_RUN_EVERY`, `_LIMIT`, `_SAMPLE`, `_WALK_SLOTS`, `_WALK_EDGES` | Defaults: every 1024 settle calls, at most 32 reports, inspect the latest 64 queue entries, at most 1,000,000 object+list slots and 250,000 heap-walk operations. Sample caps at 4096. Incomplete walks report unknown reachability. See [the ownership audit](MEMORY-ROOT-AUDIT.md). |
| `RUSTYOND_REFCOUNT_COLLAPSE_LOG_LIMIT` | Maximum `[refcount-collapse]` reclamation lines (default 50). |
| `RUSTYOND_REFCOUNT_GUARD`, `RUSTYOND_REFCOUNT_GUARD_LOG`, `RUSTYOND_REFCOUNT_GUARD_STATS` | Reachability safety net for collapse: skip reachable candidates, and log or time the walk. |
| `RUSTYOND_REFCOUNT_SETTLE_STATS` | `[refcount-settle]` queue counters and cumulative drain/direct/root/native time per query. `RUSTYOND_REFCOUNT_SETTLE_EVERY` sets the reporting interval (default 1000 queries). |
| `RUSTYOND_REFCOUNT_SCRATCH_LOG` | Opt-in A/B replacement trace with proc path and tagged old/new values. Streams to stderr without retaining history; normal runs avoid the log work. |
| `RUSTYOND_REFCOUNT_EXIT_THRESHOLD` | Diagnostic proc-exit batching override (default 1). Values above 1 postpone observable Del side effects; `0` disables this boundary. Explicit `refcount()`/`del` safe points still settle. |
| `RUSTYOND_REFCOUNT_AUDIT`, `RUSTYOND_REFCOUNT_AUDIT_EVERY`, `RUSTYOND_REFCOUNT_WATCH`, `RUSTYOND_REFCOUNT_HOLDERS` | Compare maintained counts with the old walk, watch one id, or dump its holders. |
| `RUSTYOND_WIRE_LOG` | Network logging by category, a comma list: `net` (frames, per-client events), `ui` (outbound browse/output/winset, topics, verbs, mouse), `map` (every map, journal and visual mutation; millions of lines on a TG boot), `hud` (every 500 per-client HUD refreshes: mean fingerprint and rebuild time, skips). `all` turns on all three; any other value (`1`) means `net,ui`. Client lifecycle lines (`[client]` New/Login/Logout) are `net`. |
| `DM_DEBUG_LAYOUT` | DMB layout parsing: offsets, view size, icon size, map format. |
| `DM_DEBUG_CLS` | Class table discovery when the layout walk fails. |
| `DM_DUMP_CLASS=/obj/x,/mob/y` | Print those classes' entry fields (text, desc, maptext, flags word, mob vision), raw entry bytes, and their overrides, var_list and builtin-overrides lists with names and values. Works on small- and large-id files; diff two one-override compiles with it to place a field. |
| `DM_DEBUG_INIT`, `DM_DEBUG_VAS`, `DM_DEBUG_SUB`, `DM_DEBUG_TOPIC` | Boot-time initializer, var-assignment, subsystem and topic tracing (see their call sites in `src/main.rs`). |
| `DM_DEBUG_ANIMATE` | Each `animate()` argument list as the opcode receives it, and the step it recorded (`src/runtime/animate.rs`). |
| `DM_DEBUG_MI`, `DM_DEBUG_NEW`, `DM_DEBUG_CALLEXT`, `DM_DEBUG_PARENT`, `DM_DEBUG_LEN`, `DM_DEBUG_STAGE`, `DM_DEBUG_ISIN`, `DM_DEBUG_ASSIGN`, `DM_DEBUG_DYN`, `DM_DEBUG_SOUND` | VM tracing for MC init frames, `new`, `call_ext`, `..()`, `len`, boot stages, `in`, assignments, dynamic strings and sounds (`DebugFlags` in `src/runtime/state.rs`). |

When a question needs new tracing, add it behind one of these (or a new `DM_DEBUG_*`
in `DebugFlags`, listed here) rather than as temporary `eprintln!` lines that get
deleted afterwards.

## Stock BYOND parity CI

The **Stock BYOND parity** workflow downloads the portable Windows release of
BYOND 516.1667 from the SS13 community mirror, verifies its pinned SHA256,
builds RustDream, and generates fresh DreamDaemon
oracles for a small, fixture-only suite on pull requests. No game checkout,
credentials, or pre-existing oracle outputs are needed. Its selected probes
and minimum comparable check counts live in `tests/probes_diff/run_ci.ps1`.
Missing, skipped, or mismatching cases fail the smoke check; new cases in each
selected probe are automatically included.

Use **Run workflow → full** for the complete differential inventory, including
the x86/x64 native-call fixtures. This is diagnostic, not part of the PR gate:
known differences can fail it, and cases that both engines reject or the
driver cannot compare are reported separately. It does not boot real games or
run the GUI/wire tests.

From PowerShell 7 with BYOND 516.1667 installed:

```powershell
cargo build --release --locked
./tests/probes_diff/run_ci.ps1
# Optional: rustup target add i686-pc-windows-msvc
./tests/probes_diff/run_ci.ps1 -Suite full
```

### Wall-clock headless tests

Use `--auto --boot --serve N --paced` when a test sleeps in world ticks but
checks deadlines against `world.timeofday`. Each served tick waits out the
unused part of its current tick period. Startup and `--until-mc` still run
at full speed. Omit `--paced` for accelerated simulation.
