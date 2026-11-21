# Runtime status (START HERE)

rustyond runs compiled BYOND 516 worlds (`.dmb` + `.rsc`) headless and serves them to stock
DreamSeeker. The target is /tg/station at parity with DreamDaemon (`dd.exe`). The runtime is
64-bit only. This file describes the current state; git log has the history.

- How to build, test and work here: `AGENTS.md`.
- Tools and debug switches: `docs/DEBUGGING.md`.
- Probe recipe, CLI flags and traps: `docs/TESTING.md`.
- Network layer: `docs/NETWORK-PROTOCOL.md` (wire grammar), `docs/NETWORK-TODO.md` (what is
  verified, open gaps).
- Reference sources on this machine: `docs/MATERIALS.md`.

## Verified results

Measured on 2026-11-22 at the commit that last rewrote this file. Re-measure, and update
this table, when a change moves any of them.

| Check | Result |
|---|---|
| `cargo build --release` | 0 warnings |
| `cargo test --release` | 88 passed |
| Differential suite (`run_diff.ps1`) | `checks=1363 PASS=1323 FAIL=0 N-A=40`. N/A is 38 rows where dd.exe and rustyond both raise a runtime error, plus the two `controlflow` DRIVER rows |
| OpenDream corpus (`run_od.py`) | `PASS=333` of 509 tests run (133 differ, 42 that dm.exe rejects, 1 with no oracle); another 166 are skipped by their OpenDream flags |
| /tg/station headless boot (`watch_boot.py`, release) | MC initialized at tick 779 after 106 s (wall time varies with machine load: 82 s to 133 s across recent runs); 0 runtime error lines; RSS about 2.7 GiB at MC init |
| Live client (`tests/live`) | Stock DreamSeeker on rustyond shows what it shows on dd.exe: map, player placement, boxes, a wandering NPC, arrow-key movement, the `Where` verb. Two clients on one server each see the other and its movement. Served TG, with two clients: lobby, HUD, Status tab (map, shift time, manifest), fancy tgui chat with ping, on both |

## What works

- **VM.** The bytecode interpreter covers the opcodes /tg/station's boot reaches; runtime
  errors are reported in dd.exe's format, with call stacks. `[rustyond]` diagnostics mark
  places where rustyond knows it differs from dd.exe (an unimplemented built-in, `new` of
  an unsupported type value). They are counted like errors but don't unwind.
- **Built-ins** checked against dd.exe by the suite: lists and alists, text and regex,
  math, `matrix()` and the matrix procs, `filter()` objects, savefiles (including
  `icon2base64()`'s round trip), `/sound` datums, `refcount()`, `shell()` (gated by
  `-trusted`/`-safe`/`-ultrasafe`, default safe as in dd.exe), `text2file`/`file2text`
  with dd.exe's CRLF translation, `world.realtime`/`timeofday`, `step*()` through `Move()`,
  `locate()` by ref and by tag, `initial()`, engine built-in var defaults, `/database`
  and `/database/query` (SQLite; probe `dbsqlite`, OpenDream `Database/*`).
- **Native libraries.** `call_ext` loads real 64-bit libraries (`rust_g64.dll` for TG;
  `src/runtime/native.rs`).
- **/tg/station.** The unmodified DMB boots to MC init with every subsystem initialized.
- **Network.** Login, the world/map/appearance bursts, verbs, topics, mouse input
  (including hover), `input()`/`alert()` prompts, `browse`/`browse_rsc`, winset/winget and
  resource bundles are generated from the DMB, RSC, skin and VM state; nothing is replayed
  from a captured session except a few constants (`docs/NETWORK-TODO.md`). The scene is
  long-lived and patched from the VM's map journal, which is on only while serving. A
  client logs in with the key in its login body; a guest gets `Guest-<computer id>` as
  `client.key`, and a fresh `world.mob` is named after the key. Every client is caught up
  on runtime resources (`browse_rsc`) it has not been sent, including ones created for
  another client. Served TG shows the lobby, HUD, the Status tab and fancy tgui chat to
  every client; the stat panel's `who`, OOC and starting a Restart vote work.

## Known gaps

VM:

- `shell()` runs synchronously and blocks the whole VM.
- `walk()`, `walk_to()`, `walk_towards()`, `walk_away()` and `walk_rand()` are accepted
  and do nothing.
- `del()` of a list does nothing.
- `refcount()` doesn't count references held on outer frames' operand stacks. On worlds
  with 200k+ objects and lists it reuses a reachability snapshot until the snapshot is 20
  walk-times old, so it can be stale.
- `/world/Reboot()` has no built-in behind `..()`, so a passed TG restart vote leaves the
  world in its ending state instead of rebooting.
- `json_encode` prints floats at shortest round-trip precision; dd.exe uses 6 significant
  figures.
- Opcode `0x105` (IconDrawBox) is unimplemented.
- `class_type_tag` (`src/runtime/state.rs`) classifies types by path prefix (`/mob`,
  `/obj`, ...), not by inheritance.
- `contents` of a mob, obj or turf is a snapshot: `+=`/`-=` through it don't move atoms.
  Area contents is live.
- Object refs print as `[0x29…]`; dd.exe prints `[0x20…]`.
- `world.movement_mode` isn't defined.
- `/exception` has `name`, `desc`, `file` and `line`, not `caller`/`callee`.
- byondapi (`call_ext("byond:…")`) isn't implemented.
- `world.timeofday` advances in whole seconds; dd.exe's is finer.
- The `findtext` family ignores negative `Start`/`End`.
- `locate("[tag]")` and `locate("tag")` scan every object; there is no tag index.
- Matrix `Interpolate` on sheared or flipped matrices differs from dd.exe.
- Older items, not re-checked against current code: in large-id DMBs (TG) the class
  overrides of `plane`, `alpha`, `color`, `blend_mode`, `pixel_z`/`pixel_w`, `filters`,
  `render_source`/`render_target`, `vis_flags` and `icon_w`/`icon_z` are not located and
  are dropped (a probe needs a DMB with header `rhs >= 516`); slide/glide results assume a
  32-pixel `icon_size`; `GLOB.vars["x"]` doesn't alias the live global as dd.exe's does.
- Numeric HTML entities decode as Windows-1252; dd.exe uses the machine's ANSI code page,
  so on a non-1252 machine the two `textmath` HTML checks fail.
- `/database` (`src/runtime/database.rs`) links a current SQLite; dd.exe embeds 3.7.12.1.
  Error messages changed since 2012 differ, so code matching `ErrorMsg()` text sees
  other words: a UNIQUE violation is "UNIQUE constraint failed: u.v" here and "column v
  is not unique" on dd.exe, an unfinished statement is "incomplete input" here.
  `SELECT 1` on a file that is not a database fails here and runs on dd.exe; newer SQL
  features work here only. A `file` passed to `/database/query` `Add()` becomes `NULL`
  with a diagnostic (dd.exe writes a blob of its resource reference). A second close of
  a used database crashes dd.exe (`tests/dd_worlds/db_second_close.dme`); rustyond
  reports it and carries on. Text from SQLite that dd.exe keeps raw but a Rust string
  cannot hold (a lone 0xFF, a surrogate, a code point past U+10FFFF) reads as U+FFFD,
  with a diagnostic.
- The legacy MySQL built-ins (`_dm_db_*`, opcodes 0xe9-0xf4; Bay, Aurora) are not
  implemented and not investigated to completion. byond-re's function metadata shows
  dd.exe loading `libmariadb.dll` or `libmysql.dll` at run time and resolving 19
  functions of the C API; the handlers themselves are not annotated. The database.rs
  module notes list what is known and what an implementation needs.
- Numbers of 2^31 and more that are whole print as integers here (`"[5e9]"` is
  `5000000000`); dd.exe prints them with 6 significant digits (`5e+09`, `4.29497e+09`).

Network (details and priorities in `docs/NETWORK-TODO.md`):

- `new` on a verb typepath is unsupported, so TG's Preferences menu verbs never register.
- DD's mob ref numbering and some appearance flag bits differ on the wire (nothing visible).
- Keys are not authenticated, and stock DreamSeeker 516's guest credential doesn't hold
  its computer id in plain form, so every connection is a new guest with its own id.
  dd.exe gives a machine one stable key and, when a second connection uses a key, ends
  the older one ("Another connection has been made using your login key"). Neither is
  implemented.
- TG's verb panel asks for `spawn_menu_atom_data.json` before its asset mapping arrives
  and gets a 404; not yet compared with dd.exe.
- TG's first chat message per ckey has an empty `sequence` and fails to parse in the
  page. That is TG's (`SSchat` starts the counter at null), so dd.exe does the same.

Performance: memory keeps growing after MC init (persistent subsystem work), so a long-
running served TG round hasn't been tried. Profile with `watch_boot.py --profile` and
`RUSTYOND_MEM_LOG` before changing that.

## Running a boot by hand

`watch_boot.py` is the normal way (it watches progress and stops on a stall). By hand,
from the tgstation folder:

```
..\rustyond\target\release\byond-dmb.exe tgstation.dmb --auto --boot --until-mc 3000 --quiet --boot-wall-limit 300 --error-sites
```

`--error-sites` prints `ERROR-SITE {json}` lines, most frequent first: message, file, line,
count, first tick, a sample report and the call chain. Build TG with `dm.exe -DCBT
tgstation.dme`; without `CBT`, `MAP_SWITCH` compiles to map-editor values.
`tools/fullserver/` compares the same DMB headless under dd.exe and rustyond, error site by
error site. dd.exe has crashed in `navmap_pathfinder.dll` before MC init there, which
limits the oracle to subsystem init.

## Environment

- /tg/station checkout next to this repository (`..\tgstation`), with the 64-bit
  `rust_g64.dll` next to its `rust_g.dll`.
- OpenDream checkout (`..\OpenDream`) for the corpus.
- `..\byond-re`: local-only decompilation notes (clean-room rules in its README).
