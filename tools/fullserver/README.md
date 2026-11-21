# Full-server DD vs rustyond comparison

This harness compares the **same TG DMB** under both engines. It is deliberately
headless: no client, no human input, and no changes to the live server on port
25566.

## Run

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\fullserver\compare_fullserver.ps1
```

Useful overrides:

```powershell
... -Dmb 'G:\Voidcrew-mothgen\tgstation.dmb' `
    -OutRoot 'C:\Temp\opencode\fullserver' `
    -DdPort 25567 -RustPort 25568 `
    -DdTimeoutSec 420 -RustTimeoutSec 1500 `
    -UntilMc 3000 -ServeTicks 600 -BootWallLimit 1200
```

To re-analyze logs from a live server or a previous run without starting either
engine:

```powershell
... -NormalizeOnly `
    -ExtraRustLog 'C:\Temp\opencode\normal_server_stderr.log','G:\Voidcrew-mothgen\data\logs\2026\11\21\round-07.02.06\runtime.log' `
    -ExtraDdLog 'C:\Temp\dd\stderr.txt'
```

The script refuses to start if either requested port is already listening.

## Commands used

| Engine | Command |
|---|---|
| dd.exe | `dd.exe <dmb> <ddPort> -trusted -invisible -logself -quiet -map-threads 1` |
| rustyond | `byond-dmb.exe <dmb> --auto --boot --until-mc 3000 --serve 600 --quiet --boot-wall-limit 1200 --error-sites --listen 127.0.0.1:<rustPort>` |

Both run with the DMB's directory as the working directory. The harness records
stdout, stderr, exit code, wall time, timeout, and the exact command in
`<run>/<engine>/meta.json`. It also copies every file under
`<workdir>/data/logs` modified during that engine's run into
`<run>/<engine>/tg_logs/`, so TG's own `runtime.log`, `world.log`, and round logs
are preserved separately for each engine.

## Lanes

1. **Boot/runtime errors (always on).** `tools/fullserver/normalize_errors.py`
   reads rustyond's `ERROR-SITE {...}` JSON and raw runtime reports, dd.exe's
   classic `runtime error:` reports, TG's `[timestamp] RUNTIME: runtime error:`
   lines, `Runtime in code/..., line N: ...` lines, and rustyond's
   `[crash] ... %//%["file",line]` reports. All are keyed by
   `file:line | message template`, where numbers, quoted strings, and type paths
   are placeholders. Each site is assigned a cause, an owner, and an action.
   Definite rustyond gaps stay owned by rustyond; ambiguous sites with no DD
   oracle in the run are marked `needs oracle` rather than blamed on rustyond.
   Output:
   - `report/error_sites.tsv` — sites, counts, cause, owner, and action
   - `report/root_causes.tsv` — grouped causes with top site and owner
   - `report/error_summary.json` — totals and DD crash markers
   - `report/summary.md` — human-readable causes and top sites
2. **Cadence.** `report/cadence_process.tsv` records each engine's wall time and
   exit status. `report/cadence_logs.tsv` extracts `... in Ns!` timing lines from
   the harvested logs. Compare these for map load, atoms init, and MC readiness.
3. **Wire (manual, optional).** Start the servers yourself on separate ports,
   then put the existing relay in front of each one and connect a BYOND client
   to the relay ports:

   ```powershell
   python tools\proxy\wire_relay.py 25569 25567 C:\Temp\opencode\wire\dd.hex
   python tools\proxy\wire_relay.py 25570 25568 C:\Temp\opencode\wire\rust.hex
   python tools\proxy\decode_capture.py C:\Temp\opencode\wire\dd.hex
   python tools\proxy\decode_capture.py C:\Temp\opencode\wire\rust.hex
   python tools\proxy\compare_captures.py C:\Temp\opencode\wire\dd.hex C:\Temp\opencode\wire\rust.hex
   ```

   The relays are one client each and stop when that client disconnects. This
   lane is manual because DD currently crashes before MC in
   `navmap_pathfinder.dll`; a full serve-phase wire comparison needs that native
   issue worked around first.

## Interpreting current results

The DD oracle run is expected to crash in `navmap_pathfinder.dll` after Ore
Generation, before MC completion. That is still useful: it gives a faithful
oracle for boot through subsystem init, where most rustyond error sites fire.
Treat DD-only error sites after the crash marker as unavailable, not as missing
rustyond behaviour. rust-only sites after that point are still actionable.

A clean boot comparison is one where shared sites have similar counts, DD-only
sites before the crash are explained, and rust-only sites are reduced to known,
explicit stand-ins (byondapi/navmap, client-side text measurement, and similar).

Never commit raw logs or captures: they contain machine-specific paths and BYOND
client data. Only the scripts in this directory are source.
