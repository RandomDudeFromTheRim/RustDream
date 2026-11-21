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

## Test output is generated, never committed

dd.exe is the oracle, and every developer has the same BYOND, so oracle output is build
output, like a `.dmb`. The harnesses regenerate it and `.gitignore` keeps it out of git:

| Generated (ignored) | Made by |
|---|---|
| `tests/probes_diff/*/oracle_*.txt`, `dd_stdout.txt`, `dd_stderr.txt` | dd.exe, through `run_diff.ps1` |
| `tests/probes_diff/*/compile_*.txt`, `ours_log.txt`, `tests/probes_diff/results.tsv` | each `run_diff.ps1` run |
| `tests/opendream/oracle.tsv`, `results.tsv`, `work/` | `run_od.py` |
| `tests/probes_icon/oracle_icon.txt`, `resources/oracle_resource.txt` | the icon harnesses |

- A run without flags takes fresh oracles from dd.exe (about 3 minutes for the suite).
  `-ReuseOracle` (`run_diff.ps1`, the icon scripts) reuses this machine's last oracle
  output. It still runs dd.exe for any probe that has none yet, so it is safe on a fresh
  clone. `run_od.py` always reuses cached rows and runs dd.exe only for missing ones;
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
