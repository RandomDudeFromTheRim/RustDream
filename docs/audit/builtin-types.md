# Built-in types, their vars, and var read/write side effects

Scope: every built-in type's vars (defaults, read-only rules, what a write does, errors),
`vars`/`initial()`/`issaved()`, plus the RUNTIME-STATUS known gaps in this area. Read:
DM reference (`dmref.py`), annotated `interp/functions.c` (`ObjectWriteVar` 11251,
`Atom_WriteBuiltinVar` 13921, `Datum_WriteVar` 14360, `Image_WriteVar` 14392,
`Client_WriteVar` 14460, `Mob_WriteVar` 14892, `Obj_WriteBuiltinVar` 15056,
`Turf_WriteBuiltinVar` 15145, `World_WriteBuiltinVar` 15242, `ObjectReadVar` 10768,
`GetIsSavedVar` 32777, `GetVarList` 33865), rustyond `state.rs` (`get_var`, `set_var`,
`make_vars_list`), `execute.rs` (`assign`, `read_var`), `appearance.rs`, `client.rs`,
`main.rs` (class/world defaults), probe oracles (`vmdefaults`, `movablevars`,
`builtindatum`, `worldstate`).

Var ids in the decompilation are indexes into the fixed prefix of every DMB string table
(0x25 type, 0x27 name, 0x32 loc, 0x33-0x35 x/y/z, 0x3a dir, 0x49 contents, 0x55 tag,
0x5e vars, 0x82 parent_type, 0x106 appearance, 0x119 vis_contents, 0x163 pixloc ...).
A dump of tgstation.dmb's first 0x1a0 strings maps them all.

Not readable in the corpus: the per-type *read* functions (`FUN_10161090` turf,
`1015f460` obj, `1015dc40` mob, `10158f00` area, `1015bd80` client, `10162320` world,
`10209400` builtin raw/initial) and the movable/image write fallback `FUN_10173660`
(obj/mob loc, x/y/z, dir, verbs, screen_loc, animate_movement). Rows that depend on them
are `unverified` or listed under open questions.

## Gap table

| item | DD behaviour (own words, short) | rustyond now (file:line) | status | impact | size |
|---|---|---|---|---|---|
| overlays / underlays list kind | Special list: entries are converted to appearances when added (obj, type, icon, text all snapshot); `A.overlays = L` copies L's items into A's own list; a mutable appearance's lists are plain | as DD: the atom's list is registered with its owner, `+=`/`|=`/`-=`/`Add`/`Insert`/`Remove`/`RemoveAll`/`Splice` convert, `=` copies, `L[i] = x`, `Swap` and growing `len` are errors, every change marks the atom's look changed for the client (`runtime/appearance.rs`) | done | TG, client | - |
| contents of obj/mob/turf | Live special list: `+=` moves the atom in, `-=` moves it out, `contents = L` replaces | Snapshot list built per read (`state.rs:990`); `+=`/`-=`/`=` are silent no-ops (only area `+=` turf is handled, `execute.rs:3346`) | partial (known gap) | TG | M |
| vis_contents / vis_locs | Empty special lists on turf/obj/mob; vis_locs is kept as the inverse of everyone's vis_contents; `=` copies | Done: `src/runtime/vis.rs` (entries, cycles, sorted vis_locs, list procs, `^=` toggling, `Swap` and its vis_locs error, class defaults, deletion), probe `viscontents`; a kept ref to a deleted holder's list stays an empty list (dd.exe: null) | partial | TG (269 uses), client | S |
| client.images | Empty list by default; image values only ("wrong type of value for list"), no duplicates, `client.images = L` refills it, `target << image` adds, deleting an image removes it | all of these, plus `Insert` adding like `Add`, `Cut` removing from the end and `client.images = L` cutting before refilling (byond-re `List_Insert`, `List_Cut`, `Interp_AssignListVar`) (`src/runtime/client_images.rs`); index writes, `len`, `Swap` and `Splice` are still plain list ops | partial | TG (191 uses) | S |
| client.view default | Starts as world.view | Null until DM sets it (`client.rs:71`); the wire falls back to the DMB view, DM reads see null | missing | TG | S |
| movable locs | Read-only list of the turfs the bounding box covers (`list(loc)` for a normal 32x32 movable on a turf); writing errors "Cannot write to atom.locs." | No default and no computation: reads null | missing | TG (407 uses) | M |
| bounds text | Computed from bound_x/y/width/height | Constant class default "32,32" (`main.rs:2081`), not recomputed after bound_* writes | partial | rare | M |
| engine defaults of atom vars | maptext_width/height 32 (icon size), appearance_flags 0, blend_mode 0, infra_luminosity 0, pixel_w 0, maptext_x/y 0, vis_flags 0, override 0, mouse_drop_zone 0, icon_w/icon_z 0 | Not in `engine_num_defaults` (`main.rs:1932`): read as null ("" in text, isnull true) | wrong | TG | S |
| mob defaults | see_in_dark 2, see_invisible 0, sight 0, see_infrared 0; group = empty list | Not seeded (`main.rs:1932`): null; the wire then sends 0 for see_in_dark | wrong | TG, client | S |
| atom text default | Reference: first letter of the name | Null | unverified | rare | M |
| read-only datum vars | `vars`, `parent_type` (and type, see open questions) error "Cannot write to datum.%s." | Stored as an ordinary field (`state.rs:1305`); `D.vars = x` is ignored on read, `D.type = x` changes what `D.type` reads | missing | rare | S |
| read-only atom vars | type, verbs (direct `=`), and on turf/area loc, x, y, z, screen_loc: "Cannot write to atom.%s."; movable locs same; area/turf pixloc "Cannot write to %s.%s." | Stored; a turf's `loc = A` changes what loc reads without moving it | missing | rare | S |
| mob.group | Read-only: "Cannot write to mob.group." | Stored | missing | rare | S |
| read-only world vars | contents, domain, cpu, turf, area, realtime, loop_checks, port, executor, byond_version, system_type, timeofday, internet_address, host, icon_size, map_format, reachable, byond_build, timezone, movement_mode: "Cannot write to world.%s." | Stored in `dynamic_fields` (`state.rs:256`); most then read back the written value | missing | rare | S |
| read-only client vars | type, verbs, address, gender, vars, script, inactivity, authenticate, parent_type, virtual_eye, computer_id, connection, timezone, byond_version, byond_build: "Cannot write to client.%s." | Stored | missing | rare | S |
| appearance value writes | Every write: "Static appearances are not modifiable. (Attempted to assign appearance.%s.)" | `field_target` falls back to `src`, so `A.icon_state = x` on an appearance writes **src's** icon_state (`state.rs:469`, `:1305`) | wrong | SS13 | S |
| list vars | Only len, tag, type (/list), vars, parent_type (null) exist; anything else errors "undefined variable ..." (DMB >= 515) | `L.type`, `L.tag` and any other name read and write **src's** field through the `field_target` fallback (`state.rs:1097`, `:1305`) | wrong | rare | M |
| alist len | Only 0 allowed: "length of strict associative list can only be set to 0" | `lists().resize` on any value (`state.rs:1299`) | missing | rare | S |
| x/y/z write on movables | Reference: assigning x/y/z moves the movable to that turf (details in `FUN_10173660`, not readable) | Stored in fields; reads use `atom_coords`, so the write is silently ignored | wrong | rare | M |
| area x/y/z | Coordinates of the area's turf with the lowest z, then y, then x | `atom_coords` looks the area up in turf positions and returns 0 (`state.rs:743`) | wrong | rare | S |
| loc write coercion | Obj/mob loc goes through the engine's loc setter (value checks in `FUN_10173660`) | `set_loc` stores any value, e.g. a number, as loc (`state.rs:538`) | unverified | rare | M |
| boolean atom vars | opacity, density, mouse_drop_zone, override are flag bits: any truthy value reads back 1, falsy 0 | Raw value stored (`density = "yes"` reads "yes") | wrong | SS13 | S |
| gender | Only "neuter"/"male"/"female"/"plural"; anything else errors "bad gender" | Any value stored | missing | rare | S |
| text atom vars | name, desc, suffix, text, icon_state, maptext keep only text; any other value becomes null | Raw value stored | wrong | rare | S |
| numeric atom var coercion | Integer storage: luminosity/invisibility/infra_luminosity signed 8-bit, alpha/blend_mode unsigned 8-bit, pixel_x/y/z/w and maptext_x/y signed 16-bit, plane signed 32-bit, appearance_flags/maptext_width/height unsigned 16-bit, mouse_opacity wraps mod 4, animate_movement packed, step_size absolute value, turf/area dir strict number to byte; layer any number | All stored raw, so `pixel_x = 1.5` reads 1.5 and `alpha = 300` reads 300 | wrong | TG | M |
| visual-change journal | Any appearance var write updates the client | `is_visual_field` (`state.rs:1224`) omits `transform` and `screen_loc`, which the wire encodes (`wire.rs:965`, `:974`), so writing them alone doesn't refresh the map | wrong | client | S |
| world built-in constants | byond_version 516, byond_build 1667, cpu/map_cpu numbers, timezone (hours), visibility 1, version 0, sleep_offline 0, loop_checks 1, cache_lifespan 30, game_state 0, movement_mode LEGACY | None of these is seeded (`main.rs:2754`) nor listed in `WORLD_VARS` (`main.rs:2622`): reads are null. TG prints "BYOND Version: ." (`getrev.dm:81`), statpanel CPU blank, time2text gets a null zone | missing | TG | S |
| world.movement_mode | Read-only; LEGACY_MOVEMENT_MODE by default | Undefined (null), not in `vars` | missing (known gap) | SS13 | S |
| world compile-time vars | hub, hub_password, cache_lifespan, loop_checks, visibility, status, version come from the DMB | Only name, view, tick, icon_size, map_format, mob/turf/area are loaded (`main.rs:2754`) | unverified | TG | M |
| world.time write | Allowed: sets the clock | Stored, but `get` returns the clock, so ignored (`state.rs:225`) | wrong | rare | S |
| world.tick_lag / fps = 0 | Zero means the default rate (tick_lag 1) | Ignored (`state.rs:259`) | wrong | rare | S |
| world.log = text | A text path opens that file as the log, after a path-safety check | Anything but a file resets to the console (`state.rs:257`) | wrong | rare | M |
| world.name / status / hub write | Re-broadcast to clients and hub when changed | Stored only | missing | client | M |
| /vector vars | len (2 or 3) reads and writes ("bad vector size"), size write rescales, z write on a 2D vector errors, type is /vector, other names error | len reads null, size write ignored, z write stored silently, other names null (`state.rs:948`, `:1283`) | partial | rare | S |
| /pixloc and atom.pixloc | /pixloc type (loc/x/y/z/step_x/step_y with bounds errors); obj/mob pixloc write moves the atom | Not implemented | missing | rare | L |
| /particles | Built-in defaults (width/height/count 100, spawning 1, bounds, scale 1 ...); list values for vector vars become vectors | A plain datum with only DM-declared values | missing | TG (336 uses), client | L |
| /callee, caller/callee | `callee`/`caller` give /callee values (args, caller, file, line, name, proc, src, usr, type) | `AM_CALLER`/`AM_CALLEE` decode to `Var::Other` and read null (`state.rs:469`) | missing | rare | M |
| issaved() | Built-ins: a fixed saved/unsaved set (loc, x/y/z, verbs, type, vars, key, locs, bound_* unsaved; most appearance vars saved, some version-gated); user vars saved unless tmp/const/global | `AM_IS_SAVED` decodes to `Var::Other`, so it is always null (`state.rs:451`); var flags (tmp) aren't decoded at all | missing | TG (`map_export.dm:332`) | M |
| initial() of an indexed var / built-ins | `initial(O.vars[name])` returns the initial value; built-ins come from the engine (`FUN_10209400`) | `Var::Initial` handles only `Field`, so `initial(x.vars[v])` is null; built-ins without a class default (x, loc, contents) are null | partial | TG (`map_export.dm:332`) | M |
| ref() text | Per-type id byte (turf 01, obj 02, mob 03, area 04, client 05, image 0d, list 0f, datum 21 ...) | Runtime tag byte: every object is `[0x29…]`, lists `[0x28…]` (`execute.rs:1029`); `locate()` resolves only 0x29 refs (`execute.rs:2153`) | wrong (known gap) | TG | M |
| class_type_tag | By inheritance (parent_type overrides too) | By path prefix with no `/` boundary: `/mobile` would be a mob, `/datum/x parent_type=/obj` stays a datum (`state.rs:1904`) | wrong (known gap) | rare | S (boundary) / M (inheritance) |
| /sound defaults | Reference: falloff 1, environment -1, frequency 0, pitch 0 | falloff and environment null (`appearance.rs:285`); channel/repeat/wait null matches dd.exe | unverified | SS13 | S after a probe |
| /exception desc | Filled only when world.Error handles an uncaught error | Always filled from the origin (`execute.rs:305`) | unverified | rare | S |
| Large-id class overrides | plane, alpha, color, blend_mode, pixel_z/w, filters, render_*, vis_flags, icon_w/z overrides must be read | Known gap, not re-checked here | unverified | TG | M |
| `GLOB.vars["x"]` / `global.vars` aliasing | Live alias of the global | Only World and Obj proxies exist (`state.rs:579`) | unverified (known gap) | TG | M |

Items checked OK (behaviour matches, usually with a probe): built-in datum `vars` order
(/sound, /matrix, /regex, /savefile, /database, /generator), datum `vars` tail
tag/type/parent_type/vars, /matrix identity default and constructors, /sound
volume/status/channel/repeat/wait, mob key/ckey linkage and uniqueness, mob.client and
client.mob assignment, world.maxx/maxy/maxz resize, `transform =` stores a copy,
`filters =` stores copies, appearance read/intern/assign (mutable extras), per-object
`verbs` copy, typepath var reads and "Cannot modify /x.y." writes, "Cannot modify
null.x.", area contents live, `vmdefaults` atom defaults (dir, layer, plane, alpha,
gender, step/bound/glide), world.view/icon_size/map_format, tick_usage, realtime, params
list, fps/tick_lag read, procpath name/desc/category. Count: 22.

## Quick fixes (every S row)

Read-only checks must go in `execute.rs:assign` (DM writes only), not `state.rs:set_var`,
which engine code also uses to seed client/world fields.

1. `execute.rs:assign` — before `set_var`, reject DM writes to read-only built-ins:
   datum `vars`/`parent_type` -> `Cannot write to datum.<v>.`; atom `type`, `verbs`
   (direct `=`), and on turf/area `loc`/`x`/`y`/`z`/`screen_loc` -> `Cannot write to
   atom.<v>.`; obj/mob `locs` -> `Cannot write to atom.locs.`; mob `group` -> `Cannot
   write to mob.group.`; the world list in the table -> `Cannot write to world.<v>.`;
   the client list in the table -> `Cannot write to client.<v>.`. Evidence:
   `Datum_WriteVar` 14360, `Atom_WriteBuiltinVar` 13921, `Mob_WriteVar` 14892,
   `World_WriteBuiltinVar` 15242, `Client_WriteVar` 14460.
2. `execute.rs:assign` — when `f.cache` has tag `APPEARANCE` (0x3A) and the var is a
   Field, return `Err("Static appearances are not modifiable. (Attempted to assign
   appearance.<v>.)")` instead of falling through to src. Evidence: `ObjectWriteVar`
   11540.
3. `execute.rs:assign` — `L.len = n` on an alist with n != 0 -> `Err("length of strict
   associative list can only be set to 0")`; n == 0 clears it. Evidence: `List_SetLen`
   14863.
4. `main.rs` `engine_num_defaults` (1932) — add maptext_width = tile_w, maptext_height =
   tile_h, and 0 for appearance_flags, blend_mode, infra_luminosity, pixel_w, maptext_x,
   maptext_y, vis_flags, override, mouse_drop_zone, icon_w, icon_z. For mob classes (tag
   0x08) also add see_in_dark 2, see_invisible 0, sight 0, see_infrared 0. Evidence: DM
   reference default values. Extend `tests/probes_diff/vmdefaults` to pin them.
5. `appearance.rs:ensure_overlay_list` (168) — also create an empty list on the first
   read of `vis_contents`/`vis_locs` (turf/obj/mob) and mob `group`. Evidence: DM
   reference ("Empty list"). This removes the `null += x` breakage; the special-list
   semantics stay an M item.
6. `client.rs:init_client_builtin_fields` (87) — add `"images"` to the list of vars
   created as empty lists, and set `view` to `world.view` when it is null. Evidence: DM
   reference client.images / client.view defaults.
7. `state.rs:set_var` Field branch (1305) — for atom owners (tags 0x08-0x0B), store
   `opacity`, `density`, `override` and `mouse_drop_zone` as `Val::num(1.0)` when truthy,
   else `Val::num(0.0)`. Evidence: `Atom_WriteBuiltinVar` stores them as flag bits.
8. `execute.rs:assign` — atom `gender`: accept only the texts neuter/male/female/plural,
   otherwise `Err("bad gender")`. Evidence: `Atom_WriteBuiltinVar` (ids 0x58-0x5b).
9. `state.rs:set_var` (1305) — atom `name`, `desc`, `suffix`, `text`, `icon_state`,
   `maptext`: a non-text value is stored as null. Evidence: `Atom_WriteBuiltinVar`
   text-only branch (medium confidence; add a probe line `A.name = 5; world.log << isnull(A.name)`).
10. `state.rs:is_visual_field` (1224) — add `"transform"` and `"screen_loc"` to `NAMES`.
    Evidence: the wire appearance encodes both (`wire.rs:965`, `:974`).
11. `main.rs` world fields (2754) and `WORLD_VARS` (2622) — seed byond_version 516,
    byond_build 1667, cpu 0, map_cpu 0, movement_mode 0 (LEGACY_MOVEMENT_MODE),
    visibility 1, version 0, sleep_offline 0, loop_checks 1, cache_lifespan 30,
    game_state 0, timezone = `local_utc_offset_hours()` (`execute.rs:5311`), and list the
    names in `WORLD_VARS` so `world.vars` has them. Evidence: DM reference world var
    defaults; TG reads them (`getrev.dm:81`, `statpanel.dm:155`, `events.dm:197`).
12. `state.rs:WorldState::set` (256) — `time` write sets `self.time` (value as
    deciseconds); `tick_lag`/`fps` = 0 sets tick_lag 1.0. Evidence:
    `World_WriteBuiltinVar` (time = n x rate; zero rate -> default).
13. `state.rs:get_var` / `set_var` VEC_TAG branches (948, 1283) — read `len` as
    `vec.dim`; write `size` scales x/y/z by new/old size (no-op when old size is 0);
    write `len` accepts only exact 2 or 3 (else `bad vector size`, via assign). Evidence:
    `ObjectWriteVar` vector branch 11678-11731.
14. `state.rs:atom_coords` (743) — for an area (0x0B), return the minimum (z, y, x) over
    its turfs (`ContentsIndex::area_items`). Evidence: DM reference x var (atom).
15. `state.rs:class_type_tag` (1904) — match `p == "/mob" || p.starts_with("/mob/")` (and
    the same for /obj, /atom/movable, /turf, /area) so a sibling such as `/mobile` stays
    a datum. Evidence: prefix check without a boundary.

## Open questions (need a dd.exe probe)

- Does `D.type = x` on a plain datum error? `Datum_WriteVar` lists id 0x26 (`public`),
  not 0x25 (`type`); the atom path lists 0x25. Probe the exact text for both.
- Integer coercions: do the signed/unsigned conversions truncate, round, or saturate?
  Probe `pixel_x = 1.5`, `-1.5`, `alpha = 300`, `alpha = -1`, `layer = "x"`,
  `mouse_opacity = 4`, `luminosity = 200`.
- Obj/mob writes of `x`, `y`, `z` (out of bounds? 0?), `loc = 5`, `dir = 0`/`dir = 3`,
  `screen_loc = 5`, `verbs = null`: all go through `FUN_10173660`, which isn't in the
  corpus.
- Assigning a non-list to `contents`, `vis_contents`, `client.screen`
  (`Interp_AssignListVar` not read). (`overlays = "state"` empties the list:
  `tests/probes_diff/overlays` T44.)
- Exact error text for an unknown var on a list (`L.foo`) and on a vector: is the prefix
  `list`, `/list` or `alist`?
- `initial(A.x)`, `initial(A.loc)`, `initial(A.contents)`, `initial(A.locs)` on atoms.
- `locs` of a movable inside another movable, or in nullspace.
- `bounds` text after `bound_width = 64` and after `step_x = 5`.
- /sound defaults falloff and environment (the reference says 1 and -1; channel was
  already shown to differ from the reference).
- `atom.text` default when the DM code never sets it.
- `vars` membership per type (`GetVarList` tables aren't dumped): verify the rustyond
  lists in `main.rs:2546` for image, client and world with a `vars` dump probe.
