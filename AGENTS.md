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
- The 32-bit Rust target, for the byondapi probe's test library (dd.exe is 32-bit):
  `rustup target add i686-pc-windows-msvc`. Without it `run_diff.ps1` skips that probe
  (`SKIPPED`) and says so.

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
- Before calling network or login work done, also run a /tg/station boot with
  `python tools/scripts/watch_boot.py` (about 80 s to MC init; it stops itself on a stall)
  and the live client kit in `tests/live` (hidden desktop; safe while the user works).
  While iterating and for live checks of TG behaviour, use TG's Runtime Station instead
  (`python tools/scripts/build_tg.py LOW_MEMORY`, MC init about 21 s; TG's own
  compile-flag presets, `docs/DEBUGGING.md` "/tg/station test builds"); boot the full
  station once before merging.

`docs/DEBUGGING.md` lists the shared tools (probe scaffold, boot watcher, server runner,
baseline builds, edit specs, profiler) and every runtime debug switch.

### How we work

- **Make it a tool.** When a workaround, script or debug print would be needed again,
  commit it as a shared tool (`tools/`, `tests/`, an env-gated switch) instead of using it
  once and deleting it. When a tool fights you, fix the tool rather than writing a rule to
  avoid it.
- **Watch long runs.** Anything that may take minutes prints progress; watch it, and stop
  and fix a run that is slower than expected instead of waiting for a timeout and throwing
  the result away. `watch_boot.py` shows an ETA from the last run and stops on stalls.
- **Batch changes.** Make the related edits, then build and test once. Use the fast build
  and `-Probe`/`-ReuseOracle` while iterating, and the full suite once at the end.
- **Never take the user's input.** The machine is in use while agents work: no focus
  changes, visible windows (consoles included), cursor or keyboard input, or screen
  captures. GUI tests run on a hidden desktop (`tests/live/DesktopDriver.cs`); child
  processes start with no window (`tools/scripts/winproc.py`); `tests/live/window_watch.ps1`
  verifies a tool shows nothing. If a test truly needs the real screen, ask first.
- **Ask the user to look.** For a visual check (is the mob drawn, does the HUD look right),
  ask permission to open a visible DreamSeeker on a server you started and say what to look
  at. It takes them seconds; hidden-desktop screenshots and captures take agents minutes. The
  hidden kit is for automated regression runs.

### Building and serving outside Windows (Linux, ARM)

The runtime is portable Rust: `cargo build --release` produces `target/release/byond-dmb`
(no `.exe`) on any 64-bit target. Only the test harnesses need BYOND and are Windows-first.

- **`serve.py` assumes Windows.** It hardcodes `byond-dmb.exe` and passes `--ticks`, which
  the runtime does not parse (`main.rs` reads `--serve N`). Until those are fixed, launch
  directly: `./byond-dmb tgstation.dmb --auto --listen 0.0.0.0:1337`. Omitting `--serve`
  and `--until-mc` leaves it serving until killed.
- **`--auto` is mandatory for boot.** Without it the DMB layout discovery does not run,
  `lists_off` stays 0, and the binary prints the layout dump and returns before the VM
  starts.
- **Native libraries must match the host arch, not BYOND's.** On x86_64 Linux use the x64
  `librust_g64.so`; on aarch64 you must build rust-g yourself with
  `--features allow_non_32bit` (upstream otherwise refuses any non-32-bit target). Without
  a matching rust-g the boot still completes but greyscale, JSON, sound and cave
  generation raise runtime errors.
- **Memory:** a full /tg/station boot peaks near 3.2 GiB. On an 8 GB board that is tight;
  a release build also needs several GiB and 4+ cores to link in reasonable time.

### Running things from an agent's tools (Windows)

- Under Windows PowerShell 5.1, run cargo as `.\tools\cargo.ps1 <args>`: plain `cargo`
  reports exit code 1 there because 5.1 treats its stderr progress as errors. From Bash,
  plain `cargo` is fine.
- Call the harness from Bash as
  `powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests/probes_diff/run_diff.ps1 ...`.
  Exit code 1 means a check failed (read the `FAILURES:` list), not that the harness broke.
- The Bash tool turns every `\\` in a command into `\` before the shell sees it, even
  inside single quotes and quoted heredocs (`<<'EOF'`); a lone `\`, quotes, backticks and `$`
  pass through unchanged. To get `\\` to the shell, type `\\\\`. When backslashes stack
  (a Windows path inside JSON or a Python string), the count is easy to get wrong: put the text
  in a file with the Write tool, which needs only the file format's own escaping.
- For multi-file or multi-line edits, write a JSON spec and run
  `python -I tools/scripts/replace.py spec.json` (all or nothing, line endings kept) instead
  of an inline Python heredoc.
- After editing a file with a script, re-read it before using the Edit tool on it; the Edit
  tool refuses a file changed behind its back.
- Wait for conditions, not times: `seeker.ps1 -Action waitlog`, `serve.py start` (returns
  when the port listens), `watch_boot.py`.
- Start servers with `tools/scripts/serve.py` (no window, pidfile, watchdog) and stop them
  with `serve.py stop`; it never touches processes it didn't start.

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
- OpenDream corpus: see the latest numbers in `docs/RUNTIME-STATUS.md`.

## Look things up before probing

Source says what a function does in general, docs what it is supposed to do, a probe what
it does for one input. Rules come from the source; probes confirm them
(`docs/FAITHFULNESS.md`).

**Source code is always the primary source.** Probes of any kind (dd.exe probes, live
DreamSeeker runs, wire captures, screenshot diffs) are tests: they catch regressions and
bugs that can't be found in the code. They take a long time, so run one only with a good
reason, never to find out how something behaves while the source is on disk. Diagnose a bug
from the decompilation and rustyond's code; run the relevant regression checks once, after
the fix. A brief for a subagent says this too.

1. **The byond-re decompilation** gives the rule: every case, default and gate. Read each
   function with `python tools/decomp.py get <addr|name>` in `..\byond-re` (it annotates the
   function first if nobody has); grep `ghidra\raw\` only to find candidates. Its README has
   the clean-room rules: behaviour only, never code. Send a source-reader subagent for more
   than a few functions, and put the `decomp.py get` rule in its brief.
2. **The DM reference** documents almost every built-in and most quirks. It's a behavioural
   description, so no clean-room handling is needed. Read it in place, never copy it in:
   `python tools/scripts/dmref.py /list/proc/Insert` (`-l /list/proc`, `-s "phrase"`).
3. **OpenDream** (`..\OpenDream`, MIT) is a second DM implementation. It's useful for how a
   type works, but check its behaviour against the source or dd.exe.
4. **/tg/station's source** (`..\tgstation`) says exactly which built-ins, vars and wire
   features a TG behaviour uses. Read it before diagnosing anything seen on TG, instead of
   guessing what TG probably does. It's ordinary source: no clean-room rule applies.
5. **dd.exe** confirms the rule with one or two checks aimed at the cases the source
   branches on: write a probe under `tests/probes_diff/<name>/<name>.dme` and run
   `run_diff.ps1 -Probe <name>`. It is not how a rule is found.

## Line endings

`.gitattributes` stores all text as LF (`.cmd`/`.bat` keep CRLF for cmd.exe). Git
normalizes on commit, so a tool writing CRLF (Python text mode on Windows, say) causes no
diff. The exception is `tests/probes_diff/files/tree/`, which is `-text` because probes
measure its exact bytes: edit those files in binary mode only. Merge a branch made
before the LF change (`335f604`) with `git merge -X renormalize <branch>`, then run
`git add --renormalize .`.

## Repository notes

- `src/net/world.rs` embeds recorded DreamDaemon output and /tg/station UI data for the
  no-VM protocol tests. Keep that material out of forks and other remotes: it is recorded
  from a third-party engine, not generated by this repository.
- `src/runtime/lists.rs` owns `/list` and `/alist` storage (BYOND's vector plus ordered
  tree). Go through it rather than touching `dmlists`/`assoc` directly.
