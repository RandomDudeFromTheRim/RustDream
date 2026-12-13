# Headless round probes

`driver.dme` is a focused scheduler fixture. Compile it with BYOND 516 and run
the release runtime with `--auto --boot --until-mc 20 --headless-round 20
--round-sim 5`. It should reach playing at tick 2 and finish at tick 7.

For full-game tests, run `prepare_game.py GAME_DIR X Y Z` with an independently
verified Voidcrew ship turf. It writes a disposable DME and source overlay in
the game directory. Compile that DME once with Dream Maker and use the same
DMB and config for both runtimes. The source overlay leaves the original
project files intact.

- Create the empty `rustyond-round-audit.enable` marker in the game directory
  and remove any trace from a previous invocation before launch. The build
  records Master readiness, CheckQueue, RunQueue, queue dispatch and the
  direct call to subsystem fire in `rustyond-round-audit.tsv`. Capture the
  two runs in separate files. Run `compare_cadence.py DD_TRACE RUST_TRACE`
  to get a 26-tick table aligned to Master readiness. The fire column counts
  direct dispatch at ignite and excludes subsequent parent proc calls.
- Add `rustyond-explosion.enable` to force the headless game to start and run
  the damage case. The scenario checks the area type before spawning either
  fixture and logs initial and final integrity and deletion status. Capture
  the DD damage line. On Rust, capture stdout with `--boot-audit` and at least
  `--headless-round 300 --round-sim 80`, then run `check_explosion.py LOG`.
  It verifies the measured integrity decrease and the clean Rust audit window.
- Remove both marker files after the run.

The overlay generator and comparison scripts have preflight checks. A
full-game instrumented compile and damage run are still pending.

For the idle fire regression, run `python fire_soak.py LOG --runtime EXE --dmb DMB`
from this directory. It launches the real game, checks the exit status and
requires a complete 12,000-tick round, more than 100,000 fire entries, a
final-tick ignite dispatch and zero reagent or duplicate sign errors. Supplying
only LOG verifies an existing capture.

## Paced nightly round soak

`round_soak.py` starts the existing headless lobby-to-playing transition, then
runs a **single** process for six wall-clock hours at normal tick cadence
with no connected players. It disables the retained per-tick audit in the
accelerated `--round-sim` harness, which would otherwise contribute its
own growth. It records process RSS/private bytes and p95/p99 tick work
per 30-second window, not client/network latency. It fails on premature
exit, reboot, a stopped round, stalled telemetry, or a missing completion
receipt; runtime-error counts are reported (and capped), not used as a
new zero-error gate. Establish a baseline before choosing growth budgets.

Use a staged, dedicated fixture directory containing the desired pinned
Mothgen DMB/RSC, assets, local-only test config and matching native libraries
for the host. Create an empty `.rustdream-soak-fixture` file in that
directory. Do not point it at a live server or copy saves, service
credentials or production endpoints. It runs from a scratch copy without
the source fixture's data directory and keeps only numeric receipts in the
output directory. Start with a short Mothgen pilot on the chosen runner.

```powershell
python -B tests/probes_round/round_soak.py --runtime target/release/byond-dmb.exe --fixture $env:RUSTDREAM_MOTHGEN_FIXTURE --out soak-pilot --seconds 60
```

GitHub-hosted jobs are capped at six hours including setup and artifact
upload. To run the full six hours, copy
`tools/ci/nightly-round-soak.yml` to `.github/workflows/` in an
**access-controlled private CI repository** using a dedicated Windows runner
labeled `mothgen-soak`. Install Rust and Python and set
`RUSTDREAM_MOTHGEN_FIXTURE` on that runner. Do not register the runner with
the public RustDream repository or enable PR jobs on it. The template runs
at 22:17 UTC, or manually on that repository's `main`; it checks out and
records the current RustDream main revision and publishes only the numeric
receipts. Merely merging this template into RustDream does not schedule it.
