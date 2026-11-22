# Parity audit: what rustyond still lacks against DreamDaemon 516.1667

Goal: an exact list of every behaviour where rustyond (this repo) differs from DreamDaemon
(`dd.exe`) or where stock DreamSeeker would see something different, across /tg/station and
the other SS13 codebases. `SUMMARY.md` is the ranked roll-up; each `<area>.md` is one area's
full inventory.

## Sources (read in this order)

| Source | Path | Notes |
|---|---|---|
| Decompiled byondcore.dll 516.1667 (also byondwin.dll, dreamseeker.exe, dreamdaemon.exe) | `../byond-re/ghidra/raw/<program>/<entry>.c` (`INDEX.tsv` per program maps entry -> name; tag `subsys_{interp,net,appearance,loaders,shared}` gives the area, `conf_*` marks annotated). Read one with `python tools/decomp.py get <addr\|name>` inside byond-re, which annotates on demand | Ground truth for engine behaviour. Clean room: write behaviour in your own words; never paste decompiled code or pseudocode mirroring it into this repo |
| Opcode table | `../byond-re/ghidra/annotated/interp/OPCODES.md` | All 397 opcodes with stack effects and semantics |
| Behaviour notes | `../byond-re/notes/` | Reviewed specs |
| DM reference as text | `../byond-re/docs/byond-516.1667/ref-text/` (`INDEX.tsv`: entry -> file) | Documented behaviour of every built-in |
| OpenDream | `../OpenDream` (MIT) | Second implementation; not always BYOND-exact |
| Fugue | `../fugue` | Native client: what DreamSeeker expects on the wire |
| rustyond | `src/` (`runtime/execute.rs` opcodes, `runtime/builtins.rs`, `runtime/state.rs`, `net/`) | The thing being audited |
| Known gaps already listed | `docs/RUNTIME-STATUS.md`, `docs/NETWORK-TODO.md` | Include them; re-check them against current code |

## Per-area file format (`docs/audit/<area>.md`)

1. One line: scope and what was read.
2. **Gap table**, one row per behaviour:
   `| item | DD behaviour (own words, short) | rustyond now (file:line) | status | impact | size |`
   - status: `missing` (not implemented / diagnoses), `wrong` (implemented, differs),
     `partial` (some cases), `unverified` (looks right, no test) — omit rows that are verified
     correct, but give a count of items checked OK at the end.
   - impact: `TG` (reached by /tg/station boot or play), `SS13` (used by other SS13 codebases),
     `rare` (no known SS13 use), `client` (visible to DreamSeeker).
   - size: `S` (< ~30 lines, behaviour fully pinned down), `M`, `L`.
3. **Quick fixes**: every `S` row with the exact change (file, function, what to do) and the
   evidence, so it can be applied without re-reading the sources.
4. **Open questions** that only a dd.exe probe or live capture can settle.
