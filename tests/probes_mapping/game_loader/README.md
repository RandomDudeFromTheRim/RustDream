# Isolated game map loader audit

`prepare.py GAME` creates a disposable _rustyond_map_audit.dme beside the
game DME and hooks both cache-building call sites in the original reader.
Compile the disposable DME with Dream Maker. The audit entry point makes
one additional level, loads the tiny test file and the actual NanoBead
map through the game's parsed_map.load(), and captures each turf,
its area and baseturfs, model attribute lists, object type counts and
mobile docking ports.

Run `run_compare.ps1 -Game GAME -Runtime EXE -Output OUTPUT` with that
compiled DMB and RSC. It copies the fixture and required map files into
an audit directory where both executables can write, captures runtime
errors, and keeps Rust's 2 GiB boot guard active. Then run
`python compare.py OUTPUT/dd.jsonl OUTPUT/rust.jsonl`. The audit entry
point skips normal round setup. Its coordinates describe the two test
placements on z2.

The ordinary harness case `mapimport` independently covers a tiny cell,
text indexing, negative CopyText bounds, atom path tags, area Add through a
live contents view, and typed atom iteration. Its mapped fields are
applied by the fixture's DM preloader before constructor checks.
