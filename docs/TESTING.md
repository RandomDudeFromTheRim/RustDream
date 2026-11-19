# TESTING — runtime, oracle probes, differential suite

House rule: **real BYOND is the oracle.** Every semantic change starts as a small probe that is
run under `dd.exe` and under `byond-dmb.exe`, then the differential suite must stay green.

## 1. Build and run the runtime

```powershell
cd C:\Users\moffer\Documents\deepseek-harness\default-workspace\byond500\runtime-modular
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
cargo build --release
```

Binary: `runtime-modular\target\release\byond-dmb.exe`.

Useful flags:

| Flag | Meaning |
|---|---|
| `--auto` | parse/print dmb tables + proc list (`proc[i] path=...`) |
| `--exec N` | execute proc index N directly, then exit (best for map-less probe dmbs) |
| `--boot` | run global initializer/Genesis, then `/world/New` |
| `--serve N` | service scheduler for N ticks after boot |
| `--until-mc N` | keep serving until Master completes or tick N |
| `--disasm N` | disassemble proc index N (combine with `--auto --quiet`) |
| `--boot-progress` | print `BOOT-PROGRESS {json}` milestones + VM/memory stats |
| `--boot-max-rss-mib M` / `--boot-wall-limit S` | memory/wall guard for production boots |
| `--boot-audit` | audit frames/errors during boot/serve |

Examples:

```powershell
# one proc, no map needed
.\target\release\byond-dmb.exe .\probe\truth\truth.dmb --auto --quiet --exec 1

# boot + serve a small amount
.\target\release\byond-dmb.exe G:\Voidcrew-mothgen\tgstation.dmb --auto --boot --serve 12
```

## 2. DD oracle probe recipe

Probes live in `probe\<name>\` and write `result.txt` from `/world/New()` via `text2file`.
The DD run is the `dd_result.txt` oracle; the runtime run is `ours.txt`.

1. Write `<name>.dme` (ASCII only — see traps), with:

```dm
/world/New()
	run_all()

/proc/run_all()
	var/list/L = list()
	L += "case1=[some_builtin()]"
	text2file(jointext(L, "\n") + "\n", "result.txt")
	world.log << "PROBE_DONE"
```

2. Compile with real BYOND:

```powershell
& 'C:\Program Files (x86)\BYOND\bin\dm.exe' <name>.dme
```

3. Run real DreamDaemon (oracle):

```powershell
$p = Start-Process -FilePath 'C:\Program Files (x86)\BYOND\bin\dd.exe' `
  -ArgumentList '"<name>.dmb"','-trusted' -WorkingDirectory $dir `
  -NoNewWindow -RedirectStandardOutput out.log -RedirectStandardError err.log -PassThru
Start-Sleep -Seconds 6
if (-not $p.HasExited) { $p.Kill() }
Copy-Item result.txt dd_result.txt -Force
Remove-Item result.txt
```

4. Run our runtime on the same dmb (find proc index first):

```powershell
$exe = '...\runtime-modular\target\release\byond-dmb.exe'
$idx = (& $exe <name>.dmb --auto 2>&1 | Select-String 'path=/proc/run_all ' |
        ForEach-Object { $_.Line -replace '^proc\[(\d+)\].*','$1' })
& $exe <name>.dmb --auto --quiet --exec $idx 2>$null | Out-Null
Copy-Item result.txt ours.txt -Force
```

5. Diff `dd_result.txt` vs `ours.txt` (Python `difflib` or `fc`). Expect a trailing-newline
difference because DD's `text2file` adds a newline on top of the written text; ignore that.

### Probe traps (learned the hard way)

- **ASCII only.** `dm.exe` rejects UTF-8 non-ASCII (e.g. Cyrillic) in `.dme`; use ASCII test strings.
- **`/world/New()` is required.** A probe dme without it opens the world but never runs the test.
- **Map-less dmb + `--boot`.** Tiny probes have no map section; `--boot` may not resolve
  `/world/New`. Use `--auto` + `--exec <index>` for probe dmbs.
- **`text2file` appends.** Copy DD's `result.txt` to `dd_result.txt` and delete it before running
  ours, otherwise outputs concatenate.
- **DD needs a few seconds.** Wait 6–8 s and kill; check `err.log` for runtime errors if no result.
- **Typed vars for `.len`.** `.len` on an untyped var fails to compile; use `length(x)` or
  `var/list/L = ...`.
- **Don't guess missing values.** Print `isnull/istext/isnum/islist/ispath/length` and the rendering
  (`[x]`) so mismatches are diagnosable.
- **DD-only compile checks.** If the dme fails to compile, pull the DD compile errors first; don't
  debug the runtime against an invalid probe.
- **Disasm when semantics are unclear.** `--auto --quiet --disasm <idx>` prints opcode stream;
  combine with `docs/dmasm-spec.md` for stack effects.

## 3. Differential suite

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tests\probes_diff\run_diff.ps1
```

- `powershell.exe` 5.1 is used because `pwsh` 7 is not installed on this box; the bypass flag is
  needed for the unsigned script.
- Oracles are generated, not committed (see `AGENTS.md`). A plain run takes fresh oracles from
  dd.exe; `-ReuseOracle` reuses this machine's last ones, and still runs dd.exe for a probe that
  has none.
- The console's last line is `SUMMARY: checks=… PASS=… FAIL=… N-A=…`; the per-check table is in
  the generated `results.tsv`.
- A regression means a `FAIL` row; columns are `pack / case / status / oracle / ours`.
- Adding a probe: create `tests/probes_diff/<name>/<name>.dme` whose `/world/New()` writes
  `label=value` lines to `oracle_<name>.txt` and whose `/proc/<name>_<label>()` procs return each
  value, then run `run_diff.ps1 -Probe <name>`. Commit only the sources.

## 4. Production Voidcrew regression

```powershell
cd G:\Voidcrew-mothgen
& ...\byond-dmb.exe tgstation.dmb --auto --boot --until-mc 300 --serve 26 --boot-audit --quiet `
  --boot-progress --boot-max-rss-mib 3072 --boot-wall-limit 330
```

Read from the captured logs:

- `SERVE: N errors captured over M ticks` (audit caps at 5000; `stderr` has the full count).
- `AUDIT-MC-SLEEP {"tick":...}` — Master progressed to the target tick.
- `BOOT-PROGRESS` `private_bytes` — take the max for peak private memory.
- `runtime error:` / `[crash]` counts, and `unimplemented opcode 0x...` distributions.
- DMI metadata errors are noisy and known.

Typical current baseline (2026-11-17): 300 ticks, ~184 s, ~2.6 GiB peak, no guard trip,
458 unimplemented opcodes (Batch 2), large icon/GAGS error mass. See `docs/RUNTIME-STATUS.md`.

## 5. Upstream tgstation check

```powershell
cd C:\Users\moffer\Documents\tgstation-master
& ...\byond-dmb.exe tgstation.dmb --auto --boot --serve 2
```

This target checks generality (non-Voidcrew code). It currently boots clean on a 2-tick serve.
A real DD control on upstream is slow (still loading maps at 150 s), so compare phases over
longer runs rather than wall-clock seconds.

## 6. Logs and debugging

- Regression logs: `byond500\logs\` (`voidcrew-regress*.out/err.log`, `upstream-boot*.out/err.log`).
- DD probe logs: per-probe folder `out.log`/`err.log`; DD writes runtime errors to stderr.
- Runtime error reports already go to stderr; `--boot-progress` gives VM counters
  (proc calls, list/assoc sizes, icon bytes, live objects, peak private/RSS).
- Debug traces (e.g. `DM_TRACE_*` env gates) have been removed from hot paths deliberately:
  a `std::env::var` per proc call is expensive. If adding new diagnostics, cache the env check
  in a `OnceLock`/`Cell` and remove before production runs.
