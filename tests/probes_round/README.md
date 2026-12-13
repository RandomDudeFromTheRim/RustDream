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

The **Nightly Mothgen soak** workflow builds the pinned public Mothgen
revision and runs one headless playing round for 90 wall-clock minutes on
hosted Linux, with no connected players and DreamLuau disabled. It runs
nightly at 22:17 UTC or manually; PRs that touch the hosted workflow or
runner script get a one-minute pilot instead. It uses no secrets and never
uploads game files or raw logs.

The accelerated round driver's detailed, retained per-tick audit is off,
so it does not inflate the memory trend. The soak reports RSS, Linux
private resident bytes (Windows private commit in local runs), p95/p99 tick
work per 30-second window, and growth after ten minutes of warm-up. It
measures idle subsystem work, not client/network latency. Early exit,
reboot, stalled telemetry or an incomplete playing window fail the run.
Runtime errors are counted (capped) but do not yet have a zero-error gate.
Establish a baseline before choosing growth budgets.

For a local run, prepare a dedicated fixture with a pinned Mothgen DMB/RSC,
runtime assets, local-only test config and native libraries for the OS.
Create an empty .rustdream-soak-fixture file in it. The runner copies the
fixture and starts with an empty data directory. Never point it at a live
server or include production credentials.

~~~powershell
python -B tests/probes_round/round_soak.py --runtime target/release/byond-dmb.exe --fixture $env:RUSTDREAM_MOTHGEN_FIXTURE --out soak-pilot --seconds 60
~~~

Use --seconds 21600 for a full six wall-clock hours on your own dedicated
runner. A standard GitHub-hosted job cannot fit that plus setup and report
upload.
