# Testing: CLI, probes, traps

House rule: **real BYOND is the oracle.** A semantic change starts as a small probe run
under `dd.exe` and under rustyond, and the differential suite stays at 0 FAIL. The build
and test commands, and what results to expect, are in `AGENTS.md`; the tools are in
`docs/DEBUGGING.md`.

## Runtime command line

`target\release\byond-dmb.exe <world>.dmb [flags]`:

| Flag | Meaning |
|---|---|
| `--auto` | Parse the DMB layout automatically and print its tables and proc list (`proc[i] path=...`) |
| `--quiet` / `--verbose` | Less / more output |
| `--exec N` (`--args a,b,...`), `--exec-seq i,j,...` | Run proc index N (or several in order) directly, then exit; for map-less probe DMBs. These run trusted unless `-safe` is given |
| `-trusted`, `-safe`, `-ultrasafe` | dd.exe's security levels (what `shell()` may do). Default safe, except under `--exec`/`--exec-seq` |
| `--boot` | Run the global initializer and `/world/New` |
| `--serve N` | Run the scheduler for N ticks after boot |
| `--until-mc N` | Keep serving until the Master controller finishes initializing, or tick N |
| `--listen ADDR` | Serve DreamSeeker on `ADDR` (e.g. `127.0.0.1:25567`); add `--ticks` to run DM ticks while serving |
| `--skin F`, `--rsc F`, `--asset F` | Extra skin, resource archive or asset files to serve |
| `--disasm N` | Disassemble proc index N (with `--auto --quiet`) |
| `--error-sites` | `ERROR-SITE {json}` lines per distinct runtime-error site at the end of the run |
| `--boot-progress` | `BOOT-PROGRESS {json}` milestones with VM and memory counters |
| `--boot-max-rss-mib M`, `--boot-wall-limit S` | Memory and wall-time guards |
| `--boot-audit` | Audit frames and errors during boot and serve |
| `--audit-queue t1,t2,...` | Print the scheduler queue at those ticks (needs `--boot`) |
| `--headless-round N`, `--round-sim N` | Drive a headless round (setup tick limit N) / run N round ticks; used by `tests/probes_round` |
| `--lenient` | Keep going past errors (diagnostic only, never the real path) |
| `--force-weird-route` | Voidcrew diagnostic route; with it, `--local-force-login` adds one synthetic client after MC init |
| `--diagnose-skip-ship-loader` | Voidcrew diagnostic: skip the ship loader during boot |

## Writing a probe

```
python tools/scripts/new_probe.py <name> "what it checks"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests/probes_diff/run_diff.ps1 -Probe <name>
```

The probe's `.dme` includes `tests/probes_diff/_shared/oracle.dm`, which writes the oracle
from every `/proc/tN` under dd.exe; add a check by adding a `tN` proc. `run_diff.ps1`
compiles it, takes the dd.exe oracle, runs rustyond and compares. Its last line is
`SUMMARY: checks=… PASS=… FAIL=… N-A=… OTHER=…`; the per-check table is the generated
`results.tsv` (`pack / case / status / oracle / ours`). Commit only the sources.

A probe that needs other build output first ships `prepare.ps1` in its folder; the harness
runs it before compiling. Exit code 1 counts as a compile error; exit code 2 means an
optional prerequisite is missing, and the probe is reported `SKIPPED` with the script's
last line (not a failure). The `byondapi` probe uses it to build its test library twice
(`lib/`, i686 for the 32-bit dd.exe as `byondapi_test.dll`, x86_64 for rustyond as
`byondapi_test64.dll`) when either DLL is older than the library's sources. That needs
`rustup target add i686-pc-windows-msvc`; without it the probe is skipped.

Checks that sleep (the byondapi await and worker-thread checks) are listed in
`run_diff.ps1`'s `$seqSpecs`: rustyond runs them as a start proc, a few `aw_tick` procs
(one tick each) and a read proc, since `--exec` does not wait for a sleeping proc.

## Probe traps

- **ASCII only.** `dm.exe` rejects non-ASCII UTF-8 (Cyrillic, for example) in a `.dme`.
- **Print the shape, not just the value.** Return `isnull/istext/isnum/islist/ispath/length`
  as well as `"[x]"`, so a mismatch says what differs.
- **A movement or map probe needs its `.dmm`.** Without a map every `locate()` is null and
  `null == null` passes.
- **Typed vars for `.len`.** `.len` on an untyped var doesn't compile; use `length(x)` or
  `var/list/L`.
- **Fix the probe's compile errors first.** Don't debug the runtime against a probe dd.exe
  can't compile.
- **Disassemble when semantics are unclear.** `--auto --quiet --disasm <idx>` prints the
  opcode stream; `docs/dmasm-spec.md` has the stack effects.
- **The harness runs `target/<build>/byond-dmb.exe` and never builds it.** Build first.
