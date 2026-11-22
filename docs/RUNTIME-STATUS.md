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

Measured on 2026-11-21 at the commit that last rewrote this file. Re-measure, and update
this table, when a change moves any of them.

| Check | Result |
|---|---|
| `cargo build --release` | 0 warnings |
| `cargo test --release` | 84 passed |
| Differential suite (`run_diff.ps1`) | `checks=1621 PASS=1581 FAIL=0 N-A=40`. N/A is 38 rows where dd.exe and rustyond both raise a runtime error, plus the two `controlflow` DRIVER rows |
| OpenDream corpus (`run_od.py`) | `PASS=366` of 509 tests run (100 differ, 42 that dm.exe rejects, 1 with no oracle); another 166 are skipped by their OpenDream flags |
| /tg/station headless boot (`watch_boot.py`, release) | MC initialized at tick 735 after 82 s; 0 runtime error lines; RSS about 2.7 GiB at MC init |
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
  `locate()` by ref and by tag, `initial()`, engine built-in var defaults.
- **Native libraries.** `call_ext` loads real 64-bit libraries (`rust_g64.dll` for TG;
  `src/runtime/native.rs`).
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
- `/world/Reboot()` has no built-in behind `..()`, so a passed TG restart vote leaves the
  world in its ending state instead of rebooting.
- `json_decode` is strict JSON: dd.exe also accepts comments, NaN/Infinity, unquoted and
  number keys and the `{"__number__":...}` form, decodes trailing text ("[1,2] x") as
  null, and words its parse errors differently ("Unknown value at x (character 1)").
  Only the empty-input error matches. The `json_decode(text, flags)` flags are ignored.
- view()/viewers() line of sight (`src/runtime/vision.rs`) is fitted to dd.exe probe
  layouts; a few corners of multi-wall layouts still differ (a wall end beside a
  three-tile pillar, `viewrules` blockers 12,9;12,10;11,11, and a wall with a corner).
  Light sources farther away than the brightest one near the view are not counted.
- Compiled overrides of built-in atom vars kept in a DMB class's override list by
  built-in var number (`luminosity`, `invisibility`, `see_in_dark` outside the mob type
  table, ...) read as the engine default: `/obj/x luminosity = 3` reads 0 and an area's
  `luminosity = 0` reads 1. Run-time assignments work. (Mob `sight`,
  `see_in_dark` and `see_invisible` come from the DMB mob type table and are read.)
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
- With `world.loop_checks` on (TG's default), a proc is switched to the background (it
  prints dd.exe's "Infinite loop suspected" text and sleeps a tick) after 50M instructions
  in one run; dd.exe's budget is a per-tick slice, so the point differs.
- `shutdown()` (0x5d) is unimplemented.
- `json_decode(T, flags)` ignores the flags.
- `vis_contents`/`vis_locs` (`src/runtime/vis.rs`, probe `viscontents`): a kept reference
  to a deleted atom's `vis_contents` stays an empty list; dd.exe reads it as null. `L.type`
  on any list reads as empty text (dd.exe: `/list`).
- `/exception` has `name`, `desc`, `file` and `line`, not `caller`/`callee`.
- byondapi (`call_ext("byond:…")`) isn't implemented.
- `vis_locs` is computed by scanning every atom's `vis_contents`, and deleting an atom
  doesn't take it out of other atoms' `vis_contents`.
- Reading `world.cache_lifespan` should raise "Cannot read from world.cache_lifespan."; it
  reads null.
- Writing `type` through a plain datum's `vars` raises a different error in dd.exe
  ("Undefined variable /T/var/type"); rustyond allows it.
- `locate("[tag]")` and `locate("tag")` scan every object; there is no tag index.
- Matrix `Interpolate` on sheared or flipped matrices differs from dd.exe.
- A compiled override of a built-in appearance var on an `/obj` subtype (`pixel_x = 3`)
  reads 0 on instances, `initial()` and overlay snapshots; dd.exe gives 3. Found by
  `tests/probes_diff/overlays`, not yet probed on its own.
- `"[M]"` for a `/mutable_appearance` with no name prints its type; dd.exe prints "".
- `animate()`: `ANIMATION_SLICE` writes no vars, as dd.exe does, but keeps no slice node
  and sends nothing for it (diagnosed); a relative `color` with a list of color strings
  diagnoses and uses the new color; filter steps set the filter's vars but record no step.
  The step-list bookkeeping is approximate: finished sequences are dropped by end time plus
  DD's 3.5-tick grace, and superseded ones once their successor has started, rather than
  by DD's per-step finish test (which also merges appearances); `ANIMATION_END_NOW` clears
  the earlier steps where DD skips them to their end; the list is always re-sent whole
  (`fresh` 1). None of this is compared with a DD capture yet.
- `flick()` is outside the animate work: with an icon value (not a state name) it diagnoses
  and sends nothing, and only screen atoms and held obj/mob records get the state frames.
- Older items, not re-checked against current code: in large-id DMBs (TG) the class
  overrides of `plane`, `alpha`, `color`, `blend_mode`, `pixel_z`/`pixel_w`, `filters`,
  `render_source`/`render_target`, `vis_flags` and `icon_w`/`icon_z` are not located and
  are dropped (a probe needs a DMB with header `rhs >= 516`); glide results assume a
  32-pixel `icon_size`; `GLOB.vars["x"]` doesn't alias the live global as dd.exe's does.
- A DMB whose line ends were converted to CRLF is refused with a message; dd.exe converts
  it and loads. An even square compile-time view (`"14x14"`) reads back as a number, while
  dd.exe's loader sets `"WxH"` text for it (from the decompiled loader, not probed).

Network (details and priorities in `docs/NETWORK-TODO.md`):

- `/world/IsBanned` isn't called at login, and the connect topic isn't passed to
  `/client/New`.
- `new` on a verb typepath is unsupported, so TG's Preferences menu verbs never register.
- `0x00f0` (animate) is sent for map objs and mobs a client holds, its own mob and its
  screen atoms, and again when one comes into view; turfs, areas, images, `client.color`
  and filters get no frame (`[rustyond] animate(): no 0x00f0 frame ...`, once). The frame
  is not yet compared with a DD capture or checked on a live client.
- DD's mob ref numbering and some appearance flag bits differ on the wire (nothing visible).
- `0x0026` records carry every var-tail field DD sends except `filters` (the parameter
  slots are not mapped yet; a one-time `[rustyond]` warning says so) and mouse pointers. Boot map records send
  the head (suffix and text included), the overlay lists and the opacity bit but not the
  var tail; the full tail appears after the atom's first appearance change.
- Overlays and underlays reach the client for map atoms only: screen objects and the
  live player mob still send empty lists. Overlay ids are never recycled (appearance
  values are never freed).
- Reading `transform` hands out the stored matrix, not a copy, so editing it changes the
  atom or mutable appearance (lowprio T4, overlays T61). Overlay snapshots keep their own
  copy.
- vis_contents reaches clients only for entries the client already holds a record for
  (map objs and mobs in its view) and turfs inside its map cache; images, nullspace or
  off-view atoms and remote turfs are not sent yet (`docs/NETWORK-TODO.md`).
- Keys are not authenticated, and stock DreamSeeker 516's guest credential doesn't hold
  its computer id in plain form, so every connection is a new guest with its own id.
  dd.exe gives a machine one stable key and, when a second connection uses a key, ends
  the older one ("Another connection has been made using your login key"). Neither is
  implemented.
- `client.images` changes are replayed as dd.exe sends them (`0x0033`-`0x0035`) but not yet
  checked on a live client; the remaining differences are listed in `docs/NETWORK-TODO.md`.
- TG's verb panel asks for `spawn_menu_atom_data.json` before its asset mapping arrives
  and gets a 404; not yet compared with dd.exe.
- Legacy stat panels (`client/Stat`, `stat()`, `statpanel()`, `runtime/statpanel.rs`) follow
  the decompiled server but no oracle compares them (PLAUSIBLE). The `statpanels` probe
  checks only stack effects and "bad usr". These `0x006a` values are sent as null: atoms
  off the connection's map (inventory), areas, icons and resources. An atom row is not
  re-sent when only its appearance changes. Link indexes, which stagger the cadence, are
  the lowest free index. dd.exe's link numbering and its per-link tick divisor (taken as 1)
  are unverified.
- TG's first chat message per ckey has an empty `sequence` and fails to parse in the
  page. That is TG's (`SSchat` starts the counter at null), so dd.exe does the same.
- `client.MeasureText()` is estimated server-side; DD sends s2c 0x00fc and sleeps the
  proc until the client's c2s 0x00fc answer. `client.SoundQuery()` (s2c 0x00fd) and the
  verb-argument resolve messages (c2s 0x0039 / 0x003f) are not implemented.
- A `/sound` whose `file` is a path or string (not a cached resource) is not sent: DD
  copies it into the cache first, rustyond prints a `[rustyond]` line instead.
- `ftp()`, `run()` and `target << file` push the file as an uncompressed whole-file
  0x009f offer (DD's FileSender layout); not yet checked against a stock DreamSeeker, and
  icon or savefile values (DD accepts both) print a `[rustyond]` line and send nothing.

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
