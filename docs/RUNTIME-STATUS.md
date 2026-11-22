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
| `cargo test --release` | 102 passed |
| Differential suite (`run_diff.ps1`) | `checks=1656 PASS=1616 FAIL=0 N-A=40`. N/A is 38 rows where dd.exe and rustyond both raise a runtime error, plus the two `controlflow` DRIVER rows |
| OpenDream corpus (`run_od.py`) | `PASS=366` of 509 tests run (100 differ, 42 that dm.exe rejects, 1 with no oracle); another 166 are skipped by their OpenDream flags |
| /tg/station headless boot (`watch_boot.py`, release) | MC initialized at tick 812 after 110 s on a shared machine; 0 runtime error lines; RSS about 2.7 GiB at MC init. The tick count follows wall time: TG's `CHECK_TICK` sleeps once `world.tick_usage` (wall time since the tick began) passes its limit, so a slower or busier run uses more ticks (the same build gave 735 at 82 s and 761 at 103 s) |
| Live client (`tests/live`) | Stock DreamSeeker on rustyond shows what it shows on dd.exe: map, player placement, boxes, a wandering NPC, arrow-key movement, the `Where` verb. Two clients on one server each see the other and its movement. Served TG, with two clients: lobby, HUD, Status tab (map, shift time, manifest), fancy tgui chat with ping, on both |

## What works

- **VM.** The bytecode interpreter covers the opcodes /tg/station's boot reaches; runtime
  errors are reported in dd.exe's format, with call stacks. `[rustyond]` diagnostics mark
  places where rustyond knows it differs from dd.exe (an unimplemented built-in, `new` of
  an unsupported type value). They are counted like errors but don't unwind.
- **Built-ins** checked against dd.exe by the suite: lists and alists, text and regex,
  math, `matrix()` and the matrix procs, `filter()` objects, savefiles on disk in
  dd.exe's `.sav` format (files either engine writes load in the other; `cd`, `dir`,
  `eof`, `<<`/`>>`, objects through `Write()`/`Read()`, `ExportText`/`ImportText`;
  `docs/savefile-format.md`), `/sound` datums, `refcount()`, `shell()` (gated by
  `-trusted`/`-safe`/`-ultrasafe`, default safe as in dd.exe), `text2file`/`file2text`
  with dd.exe's CRLF translation, `world.realtime`/`timeofday`, `step*()` through `Move()`,
  `locate()` by ref and by tag, `initial()`, engine built-in var defaults, `/database`
  and `/database/query` (SQLite; probe `dbsqlite`, OpenDream `Database/*`).
- **Native libraries.** `call_ext` loads real 64-bit libraries (`rust_g64.dll` for TG;
  `src/runtime/native.rs`). Byondapi (`call_ext(lib, "byond:fn")`, `"byond,await:fn"`)
  passes values, and all 54 `Byond_*`/`ByondValue_*` exports of 516.1667 are served from
  a generated `byondcore.dll` (`src/runtime/byondapi.rs`), with dd.exe's error texts,
  temporary/persistent references, other-thread calls and `Byond_ThreadSync`, checked
  against dd.exe with one test library built for both (`tests/probes_diff/byondapi`).
- **/tg/station.** The unmodified DMB boots to MC init with every subsystem initialized.
- **Network.** Login, the world/map/appearance bursts, verbs, topics, mouse input
  (including hover), `input()`/`alert()` prompts, `browse`/`browse_rsc`, winset/winget and
  resource bundles are generated from the DMB, RSC, skin and VM state; nothing is replayed
  from a captured session except a few constants (`docs/NETWORK-TODO.md`). The scene is
  long-lived and patched from the VM's map journal, which is on only while serving. A
  client logs in as `Guest-<computer id>` (`client.key`; the computer id comes from the
  login body's machine digest, as on dd.exe, and there is no hub for member keys), and a
  fresh `world.mob` is named after the key. Every client is caught up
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
- `/world/Reboot()` has no built-in behind `..()` (it prints a `[rustyond]` line), so a
  passed TG restart vote leaves the world in its ending state instead of rebooting.
- A `world/Del` run by `del world`/`shutdown()` that sleeps is not waited for (dd.exe
  waits up to 30 s); `startup()` child worlds are not supported.
- `world.Export`/`Import` are unimplemented.
- `json_decode` is strict JSON: dd.exe also accepts comments, NaN/Infinity, unquoted and
  number keys and the `{"__number__":...}` form, decodes trailing text ("[1,2] x") as
  null, and words its parse errors differently ("Unknown value at x (character 1)").
  Only the empty-input error matches. The `json_decode(text, flags)` flags are ignored.
- view()/viewers() (`src/runtime/vision.rs`) match dd.exe on every probe layout
  (`viewrules`, `viewrules2`, `visibility`, `lighting`, `lightwalls`). Not probed: light
  around walls when the viewer has `see_in_dark`, a wall lit by its area beside an unlit
  one, BLIND together with SEE_MOBS|SEE_OBJS|SEE_TURFS, and SEE_MOBS/OBJS/TURFS viewers()
  in the dark. Light sources farther away than the brightest one near the view are not
  counted.
- A probe that includes a `.dmm` must not set `world.maxx`/`maxy`/`maxz`: dd.exe then
  starts with a blank map of default turfs and areas (rustyond too).
- Compiled overrides of built-in atom vars kept only in a DMB class's built-in value
  list read as the engine default, except `invisibility`, `luminosity` and
  `infra_luminosity`, which are read from it (probes `lighting` T9, `visibility` T22).
  Mob `sight`, `see_in_dark`, `see_invisible` and `see_infrared` come from the DMB mob
  type table. Not checked on a large-id DMB such as /tg/station.
- `bound_width`/`bound_height` read 32 whatever `world.icon_size` is (bounds() uses the
  icon size).
- A turf's `contents` and `for (x in turf)` list atoms in arrival order; dd.exe lists
  objs before mobs (view()/range() already do).
- Pointers (`&x`, `*p`) are not implemented, so `ispointer()` is always 0.
- `del(null)` compiles to an assignment to `null`, which dd.exe rejects with
  "writing to read-only variable"; rustyond accepts it.
- `class_type_tag` (`src/runtime/state.rs`) classifies types by their root path segment
  (`/mob`, `/obj`, ...), not by inheritance, so `parent_type = /obj` on a `/datum/x`
  leaves it a datum.
- Reading `contents` of a mob, obj or turf gives a snapshot. `+=`, `-=` and `=` move atoms
  as in dd.exe, and `contents.Add()`/`Remove()` don't. dd.exe's list is live (a saved
  `L = A.contents` follows later moves). Area contents is live.
- Object refs print as `[0x29…]`; dd.exe prints `[0x<type><id>]` with its own type ids
  (obj 0x02, mob 0x03, datum 0x21, list 0x0f, ...) and per-type id spaces. The topic
  parser in `main.rs` reads the `0x29` form, so the two change together.
- Stat panels: `stat()` (0x05) is unimplemented, `statpanel(panel, name, value)` sends
  nothing, and `statpanel(panel)` is never the current panel.
- `target << link(url)`, `ftp(file, name)` and `run(file)` send nothing: the wire layer has
  no message for them.
- `json_decode(T, flags)` ignores the flags.
- `/exception` has `name`, `desc`, `file` and `line`, not `caller`/`callee`.
- Byondapi (`src/runtime/byondapi.rs`) runs on 64-bit Windows only (no `libbyond.so`
  exports on Linux; there a `byond:` call gives null with a one-time warning). A runtime
  error in a Byondapi call with no `try` open kills the calling proc in dd.exe at once,
  unwinding through the library; rustyond can't unwind through foreign frames, so the
  library function runs on to its return (its later Byondapi calls fail without effect,
  but its own side effects still happen), its result is dropped and the error is raised
  at the `call_ext()` site. `Byond_CRASH()` works the same deferred way. DM pointers
  don't exist, so `Byond_ReadPointer`/`WritePointer` always fail. Byondapi references
  only feed `Byond_Refcount` (rustyond has no refcount garbage collection). The `/list`
  type path shares rustyond's list tag, so a library sees it as a list (0x0F, dd.exe
  0x28). `Byond_WriteList` on an atom's `verbs` list takes any value (dd.exe: "wrong type
  of value for list"), and `Byond_XYZ` fails on a forged obj reference (dd.exe reads an
  unused slot and succeeds).
- Await (`byond,await:`): after the resume, dd.exe 516.1667's first proc return returns
  one level too many (the returning proc's caller ends with its own `.`); rustyond does
  the same (probe `byondapi` t37-t40, t44). When the resumed chain sleeps again before any
  proc returns, rustyond drops that extra return and prints a `[rustyond]` diagnostic;
  dd.exe's behaviour there isn't measured. A `Byond_Return()` made during the call takes
  effect at the next scheduler drain.
- /tg/station ships 32-bit `dreamluau.dll` and `navmap_pathfinder.dll`; rustyond needs
  their 64-bit builds (`dreamluau64.dll`, `navmap_pathfinder64.dll`) next to the DMB.
  Without them dreamluau calls give null (a shimmed library) and navmap's version check
  raises the load error, which TG catches to use its DM pathfinder.
- `vis_locs` is computed by scanning every atom's `vis_contents`, and deleting an atom
  doesn't take it out of other atoms' `vis_contents`.
- Reading `world.cache_lifespan` should raise "Cannot read from world.cache_lifespan."; it
  reads null.
- Writing `type` through a plain datum's `vars` raises a different error in dd.exe
  ("Undefined variable /T/var/type"); rustyond allows it.
- `locate("[tag]")` and `locate("tag")` scan every object; there is no tag index.
- Matrix `Interpolate` on sheared or flipped matrices differs from dd.exe.
- A verbs list iterates oldest-first; dd.exe's iterates newest-first. A class's `verbs`
  default lacks the entries dd.exe lists for verb overrides (`/mob/sub/x()` overriding
  `/mob/verb/x`); verb dispatch matches an override to its base verb (`verbaccess` probe).
- `world.cpu`/`world.map_cpu` are the last tick period's measured share; dd.exe's
  averaging is not pinned. `world.Profile()` returns null.
- A background proc's first loop park in a tick resumes in that tick and later ones wait
  for the next tick (dd.exe advances `world.time` under a spinning background loop,
  `loopbudget` t5); dd.exe's exact rule for when it resumes in the same tick is not pinned.
- Verb dispatch: a `set src =` verb with several qualifying srcs takes the first (dd.exe
  picks at random); an argument with no `as` type takes any value; `in list(...)`
  argument pools and file/icon/sound arguments are not checked or are refused; a
  client's command backlog is capped at 64 (dd.exe's limit is not pinned). The refusal
  logic has unit tests but no dd.exe comparison (no headless probe can send a command).
- Still open in the tick package: `world.tick_usage` keeps growing while input runs
  between ticks, `world.Profile()`, `sleep(0)`/`sleep(-1)`, and the recursion limit.
- Savefiles: a second handle on an open file doesn't copy dd.exe's first-path quirk;
  turfs, appearances, images and clients are not stored (diagnosed); no locking between
  processes; `dir` order of a file loaded from disk can differ; whether a damaged file is
  recovered or read-only follows the first use, and dd.exe sometimes also depends on
  state rustyond can't see (`docs/savefile-format.md`, "Damaged files", "Not matched yet").
- `generator()`: arithmetic and `turn()` on a generator (`/generator/proc/operator+`
  etc.) are not implemented. Seeded generator values are not compared with dd.exe value for
  value; the probe `generator` checks dd.exe's formulas and draw order.
- `icon.Turn()` at angles other than multiples of 90 is not dd.exe's pixel sampling: about
  4% of pixels differ in the `tests/probes_icon/turnmap` measurements (more at 30 and 45
  degrees), and each such call prints a `[rustyond]` diagnostic. Right angles, odd sizes
  included, are exact, and `Turn(angle, 1)` gives the same pixels as `Turn(angle)` in both.
- `ICON_OVERLAY`/`ICON_UNDERLAY` of a translucent source over a translucent or opaque
  pixel round some channels one step differently from dd.exe (no single integer or float
  formula tried fits every measured pixel; `iconproc` T37 keeps the offsets that agree).
- An `/icon` added to `overlays` is held by reference, so a later `I.Blend()` (or any
  icon proc, which change the icon in place as in dd.exe) also changes the overlay;
  dd.exe converts it to an appearance when it is added. `atom.icon = I` takes a copy.
- Generator values, like lists, objects and vectors, are never freed.
- Older items, not re-checked against current code: in large-id DMBs (TG) the class
  overrides of `plane`, `alpha`, `color`, `blend_mode`, `pixel_z`/`pixel_w`, `filters`,
  `render_source`/`render_target`, `vis_flags` and `icon_w`/`icon_z` are not located and
  are dropped (a probe needs a DMB with header `rhs >= 516`); glide results assume a
  32-pixel `icon_size`; `GLOB.vars["x"]` doesn't alias the live global as dd.exe's does.
- Worlds built by older compilers load through DD's version gates (classes, strings,
  vars, world block), checked on rewritten 514/515-layout probe worlds and on real GEN 495
  files, but rustyond still reads past the maptext fields, high flags word, transform and
  colour matrix of a class record, and DD's GEN-gated appearance quirks (var 0xEB as
  0xBD above GEN 489) and the root-type pass above GEN 515 aren't modelled.
- A DMB whose line ends were converted to CRLF is refused with a message; dd.exe converts
  it and loads. An even square compile-time view (`"14x14"`) reads back as a number, while
  dd.exe's loader sets `"WxH"` text for it (from the decompiled loader, not probed).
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

- `/world/IsBanned` isn't called at login, and the connect topic isn't passed to
  `/client/New`.
- The `/sound` `environment` var isn't sent (the wire message has no field for it yet).
- DD's mob ref numbering and some appearance flag bits differ on the wire (nothing visible).
- Keys are not authenticated, and stock DreamSeeker 516's guest credential doesn't hold
  its computer id in plain form, so every connection is a new guest with its own id.
  When a second connection uses a ckey, rustyond ends the one with the older input
  with `0x0000` reason 3 as dd.exe does ("Another connection has been made using your
  login key"); the initial input tick of a link is unverified.
- `world/Reboot()`'s built-in (s2c `0x001e`, recycled links, an in-process DMB reload)
  and `world.Export` are missing; inbound world Topic (`0x0083`) answers number and text
  results only, and what dd.exe sends for other results is not known.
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
