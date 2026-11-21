# Working in rustyond (for people and coding agents)

rustyond is a BYOND server runtime in Rust. The target is /tg/station running at parity with
DreamDaemon (`dd.exe`). `docs/RUNTIME-STATUS.md` ("START HERE") has the current state;
`docs/MATERIALS.md` lists every reference source on the machine.

## Prerequisites (everyone has these)

- **BYOND 516.1667**, at `C:\Program Files (x86)\BYOND`, or set `BYOND_BIN` to its `bin`
  folder. The test harnesses check for it and say what is missing.
- The /tg/station checkout next to this repository (`..\tgstation`). It provides the boot
  target, and the 32-bit `rust_g.dll` plus 64-bit `rust_g64.dll` some probes load.
- `..\OpenDream` (MIT) for the OpenDream corpus.

## Build and test

```
cargo build --release
cargo test --release
powershell -NoProfile -ExecutionPolicy Bypass -File tests\probes_diff\run_diff.ps1
python tests\opendream\run_od.py -j 8
```

While iterating, use the fast debug build and the cached, quiet suite:

```
cargo build --profile fast
powershell -NoProfile -ExecutionPolicy Bypass -File tests\probes_diff\run_diff.ps1 -ReuseOracle -Build fast -Quiet
```

- `--profile fast` rebuilds after an edit in about 2 s (release: about 24 s). It keeps
  overflow checks and debug assertions, so a panic there is a real bug release would hide.
  Use release for /tg/station boots and anything timing-sensitive.
- `run_diff.ps1` runs probes in parallel (`-Jobs N`, default the CPU count). Fresh oracles
  take about 50 s; `-ReuseOracle` about 25 s. `-Probe a,b` limits the run, `-Quiet` prints
  only the summary and failures, and every run ends with a `FAILURES:` list. It exits 1 when
  any check fails, including a probe that doesn't compile.
- Before calling network or login work done, also run a /tg/station headless boot
  (`tgstation.dmb --auto --boot --until-mc 3000 --quiet`, about 80 s to MC init) and, when
  nobody is using the machine, the live client kit in `tests/live` (it takes the desktop's
  focus; see its README).

### Running things from an agent's tools (Windows)

These cost the most retries in past sessions:

- Run `cargo` from Bash. Windows PowerShell 5.1 reports exit code 1 when a native program
  writes to stderr, and cargo writes progress there, so a successful build looks failed.
- Call the harness from Bash as
  `powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests/probes_diff/run_diff.ps1 ...`.
  Exit code 1 means a check failed (read the `FAILURES:` list), not that the harness broke.
- Don't put multi-line Python with Windows paths or nested quotes into a Bash heredoc:
  backslashes and quotes break. Write the script to a file and run the file.
- Don't mix shell edits (`sed`, a Python rewrite) and the Edit tool on the same file without
  re-reading it in between; the Edit tool refuses a file changed behind its back.
- Don't wait with fixed sleeps; poll for the condition (a log line, a port, a window).
  `tests/live/seeker.ps1` has `start` (waits for the port and window) and `waitlog`.
- Start servers hidden and time-limited (`timeout 300 ...` from Bash, in the background), and
  stop what you started. Never kill every `dreamseeker.exe`; one may be the user's pager.

## Test output is generated, never committed

dd.exe is the oracle, and every developer has the same BYOND, so oracle output is build
output, like a `.dmb`. The harnesses regenerate it and `.gitignore` keeps it out of git:

| Generated (ignored) | Made by |
|---|---|
| `tests/probes_diff/*/oracle_*.txt`, `oracle_*.key`, `dd_stdout.txt`, `dd_stderr.txt` | dd.exe, through `run_diff.ps1` |
| `tests/probes_diff/*/compile_*.txt`, `ours_log.txt`, `tests/probes_diff/results.tsv` | each `run_diff.ps1` run |
| `tests/opendream/oracle.tsv`, `results.tsv`, `work/` | `run_od.py` |
| `tests/probes_icon/oracle_icon.txt`, `resources/oracle_resource.txt` | the icon harnesses |

- A run without flags takes fresh oracles from dd.exe. `run_diff.ps1 -ReuseOracle` reuses
  a probe's oracle only while its key (a hash of the BYOND version and the probe's source
  files) matches, so an edited or new probe always gets a fresh oracle. The icon scripts'
  `-ReuseOracle` still reuses whatever is there. `run_od.py` always reuses cached rows and runs dd.exe only for missing ones;
  `--refresh` redoes them all.
- Commit only probe sources and inputs: `.dme`/`.dm`/`.dmm`, images, fixtures, and
  `tests/probes_diff/files/tree/` (byte-exact on purpose).
- Never commit raw dd.exe output. Its webclient banner contains the machine's public IP.
- Record suite results (`PASS=…`) in `docs/RUNTIME-STATUS.md` or the commit message, not as
  committed result files.

### After pulling the commit that made test output generated (2026-11-19)

That commit removed about 280 generated files from git. If the pull refuses with "Your local
changes to the following files would be overwritten" for files under `tests/`, those are
your regenerated logs and oracles. Set them aside and pull again:

```
git stash push -- tests
git pull
git stash drop
```

The first suite run after that regenerates everything from dd.exe.

### Expected results

- Differential suite (`run_diff.ps1`, fresh oracles): no FAIL. N/A rows are only checks
  where dd.exe and rustyond both raise a runtime error (`ORACLE_ERR`), plus the two
  `controlflow` DRIVER rows; `docs/RUNTIME-STATUS.md` has the current count. A check where
  dd.exe errors but rustyond returns a value is a FAIL, not N/A.
- Live client (`tests/live`): a stock DreamSeeker on rustyond shows what it shows on dd.exe.
  This is the only check that opens a real client; run it after network changes.
- On a machine whose code page isn't Windows-1252: dd.exe decodes numeric HTML entities through the Windows ANSI code page, so on a machine
  whose code page isn't Windows-1252 (Cyrillic, for example) the two `textmath` HTML checks
  differ from rustyond. That's a known rustyond gap (it assumes Latin-1), not a broken
  oracle.
- OpenDream corpus: see the latest numbers in `docs/RUNTIME-STATUS.md`.

## Look things up before probing

1. **The DM reference** documents almost every built-in and most quirks. It's a behavioural
   description, so no clean-room handling is needed. Read it in place, never copy it in:
   `python tools/scripts/dmref.py /list/proc/Insert` (`-l /list/proc`, `-s "phrase"`).
2. **OpenDream** (`..\OpenDream`, MIT) is a second DM implementation. It's useful for how a
   type works, but check its behaviour against dd.exe.
3. **dd.exe** settles anything the reference leaves open: write a probe under
   `tests/probes_diff/<name>/<name>.dme` and run `run_diff.ps1 -Probe <name>`.

`byond-re` (decompilation notes) has clean-room rules in its README: behaviour only, never
code.

## Line endings

`.gitattributes` stores all text as LF (`.cmd`/`.bat` keep CRLF for cmd.exe). Git
normalizes on commit, so a tool writing CRLF (Python text mode on Windows, say) causes no
diff. The exception is `tests/probes_diff/files/tree/`, which is `-text` because probes
measure its exact bytes: edit those files in binary mode only. Merge a branch made
before the LF change (`335f604`) with `git merge -X renormalize <branch>`, then run
`git add --renormalize .`.

## Repository notes

- This repository is private: `src/net/world.rs` embeds recorded DreamDaemon output and
  /tg/station UI data for the no-VM protocol tests. Don't push it to any other remote.
- `src/runtime/lists.rs` owns `/list` and `/alist` storage (BYOND's vector plus ordered
  tree). Go through it rather than touching `dmlists`/`assoc` directly.
