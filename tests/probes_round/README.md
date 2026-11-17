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
