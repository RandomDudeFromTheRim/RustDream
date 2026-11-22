# Global built-ins for the map, objects, time, files and the outside world

Scope: view/range family, block/locate, get_step*/step*/walk*, turn, del, is* type tests,
sleep/spawn, time2text and world time vars, file procs, shell, call_ext, win* procs,
browse/output/link/ftp/run, input/alert, icon procs, image/animate/flick/filter/matrix/
generator, CRASH/EXCEPTION, ref/refcount/locate-by-ref, splicetext. Read: `execute.rs`
(opcode arms; the `_ =>` fallback at 4236 raises `unimplemented opcode`), `spatial.rs`,
`builtins.rs`, `icons.rs`, `dispatch.rs`, `native.rs`, `security.rs`, `state.rs` world vars;
DM reference entries for every `/proc/*` in the ref-text INDEX outside the text/list/math
family; `OPCODES.md` handler rows; OpenDream `NativeProc_turn`; `tests/opendream/results.tsv`
failures; probes `spatial`, `files`, `textfilenl`, `fileasset`, `realtime`. The view()
helper bodies (FUN_101863a0 and friends) are not in the annotated corpus, so the exact
line-of-sight and lighting rules are open questions. Rows marked *dup* are also in
`lifecycle.md` or `appearance.md`.

## Gap table

| item | DD behaviour (own words, short) | rustyond now (file:line) | status | impact | size |
|---|---|---|---|---|---|
| `turn(dir, angle)` direction | Positive angle turns counter-clockwise: `turn(NORTH,90)` is WEST, `turn(EAST,90)` NORTH | Ring order is clockwise, so 90 gives the opposite side (`execute.rs:2292`, ORDER `[1,5,4,6,2,10,8,9]`). OpenDream corpus `Builtins/turn.dm` fails on `turn(EAST, 90) == NORTH` | wrong | TG | S |
| `turn()` non-multiple angle | Angle snaps to the multiple of 45 nearest zero (truncation) | Rounds `angle/45` (`execute.rs:2302`) | wrong | TG | S |
| `turn()` invalid dir | 0, UP, DOWN etc. give a random direction unless the angle is 0 | Returns the dir unchanged | wrong | rare | S |
| `turn(icon, angle)` / `turn(vector)` | Returns a rotated copy of the icon; vectors rotate (2D) or error | Icon and vector fall into the dir path and return 0 | missing | SS13 | M |
| view/range default Center | `Center` defaults to `usr` | Defaults to `src` (`spatial.rs:368`) | wrong | TG | S |
| view/range text size | `Dist` may be a view size such as `"19x15"` (rectangular). TG calls `view(client.view, mob)` (point.dm, verb_metadata.dm, dash_weapon.dm) | Text reads as 0 through `as_f32`, so only the centre tile is returned (`spatial.rs:412`) | wrong | TG | S |
| view(client) | Uses the client's eye and view size | A client value is not 0x08..0x0A, so the list is empty (`spatial.rs:385`) | missing | SS13 | S |
| view(): lighting | Unlit tiles are not visible unless within a mob centre's `see_in_dark`; area luminosity lights the area, atom light spreads around walls (not through them) one step weaker per tile; a wall lit only from its far side stays dark | Implemented (`vision.rs` lit_around, probes `lighting`, `lightwalls`, `visibility`); light with `see_in_dark` around walls not probed | ok | TG | - |
| view(): invisibility | Atoms with `invisibility` above the viewer's `see_invisible` (100 for a non-mob centre) are left out | Implemented; compiled invisibility read from the class's built-in value list (probe `visibility` T22); not checked on a large-id DMB | ok | TG | - |
| view(): `sight` flags | BLIND sees nothing, SEE_THRU ignores walls, SEE_MOBS+SEE_OBJS+SEE_TURFS together see every tile; each alone changes nothing; `see_infrared` shows infra-luminous movables on unlit tiles | Implemented (probe `visibility` T23-T25, T32) | ok | TG | - |
| view(): line of sight | DD's own opacity algorithm | Implemented from probe-measured behaviour (`vision.rs` Los), matches every probe layout | ok | TG | - |
| viewers/hearers set | Mobs on turfs whose own view includes the centre; mobs inside objs or mobs count for nothing | Implemented (probes `viewrules`, `visibility` T26, T27, T35) | ok | TG | - |
| viewers/hearers, centre in a container | A centre inside a container has no viewers | Implemented (probe `visibility` T35) | ok | TG | - |
| viewers vs hearers | viewers uses each mob's sight (darkness, invisibility, BLIND, SEE_THRU, and SEE_MOBS/OBJS/TURFS past walls); hearers needs line of sight only | Implemented (probes `visibility` T26, T36); SEE_* viewers in the dark not probed | ok | TG | - |
| `block(x1,y1,z1,x2,y2,z2)` defaults | Omitted or null end coordinates default to the start's | Null reads as 0, so `block(3,3,1)` returns x1..3, y1..3 (`execute.rs:5131`) | wrong | SS13 | S |
| `locate(ref) in container` | A ref or tag text is resolved and returned only if it is in the container. TG: `locate(href_list["x"]) in GLOB.mob_list` | `locate_type` returns null for text (`execute.rs:4748`); OD `Builtins/LocateIn.dm` fails | missing | TG | S |
| `locate("[0x...]")` for non-objects | Lists and other ref'd values resolve | Only rustyond's 0x29 object refs resolve (`execute.rs:2153`) | partial | SS13 | M |
| `locate(type)` in world order | DD's world search order (mobs, objs, areas, turfs per the for-in-world note) | Object table creation order (`execute.rs:4767`) | unverified | SS13 | S |
| `ref()` / `\ref` prefix | Type byte per kind (`[0x2000005]` obj, `[0x3...]` mob, `[0xf...]` list) | `[0x29...]` / `[0x28...]` (`execute.rs:1029`). Known gap | wrong | client | M |
| `isloc()` | True only for mob, obj, turf, area | True for any 0x29 object, datums and clients included (`execute.rs:1489`) | wrong | SS13 | S |
| `del` of a non-deletable value | `del(5)`, `del("x")` raise `bad del` | Silently ignored (`execute.rs:3768`) | missing | rare | S |
| `del(turf)` | Replaces the turf with `world.turf` after Del() | Ignored before Del() runs (`spatial.rs:285`) | missing | SS13 | M |
| `del(area)` | Calls Del() and deallocates | Ignored | missing | rare | M |
| `del(list)` | Frees the list | No-op. Known gap | missing | SS13 | M |
| `del(client)` *dup* | Disconnects the client | Ignored (`spatial.rs:281`); TG kicks with `qdel(client)` | missing | TG | M |
| `del(world)` / `shutdown()` / `startup()` *dup* | Shut down / launch a world | `del(world)` ignored; opcodes 0x5d, 0x5e, 0xb6 unimplemented. TG `world.dm:216` calls `shutdown()`; every OD test ends on 0x5d | missing | TG | M |
| `sleep(n)`, n < 0 *dup* | -5 < n < 0: continue unless the server is behind; n <= -5: no sleep | Always sleeps one tick (`execute.rs:1141-1142`) | wrong | TG | S |
| `sleep(0)` *dup* | Re-queues within the same tick | Waits a full tick (`max(1)`) | wrong | TG | M |
| `walk*()` *dup* | Starts or stops a walker | No-op (`execute.rs:1970`). Known gap | missing | SS13 | L |
| `step_away` / `get_step_away` obstacles | Picks a passable step away from Trg | Moves straight away by sign, ignoring density | unverified | SS13 | M |
| `step_away(.., max=0)` | 0 means a world-derived default distance | Explicit 0 refuses every step (`spatial.rs:636`) | wrong | rare | S |
| `get_steps_to()` | Path of dirs to Trg | Opcode 0x175 unimplemented | missing | rare | M |
| step/walk `Speed` | Pixel speed for pixel movement | Popped and ignored (`execute.rs:1945`) | partial | SS13 | M |
| `bounds()` / `bounds_dist()` tile size | Uses `world.icon_size` | Hard-coded 32 (`execute.rs:57`) | partial | SS13 | S |
| `pixloc()` / `bound_pixloc()` | 516 pixel locations | Opcodes 0x17f, 0x181 unimplemented | missing | rare | M |
| `missile()` | Sends a projectile effect | Opcode 0x0b unimplemented (runtime error) | missing | rare | M |
| `time2text` `Day` token | Full weekday name (TG: `"Day, Month DD"`) | Not a token, printed literally; a stray `DAY` token prints nothing (`execute.rs:5398-5408`) | wrong | TG | S |
| `time2text` time-of-day range | Values 0..864000 are a time on the current date | Counted from 2000-01-01; 0 and non-numbers give the current time (`execute.rs:5355`) | wrong | TG | S |
| `time2text` local zone | Local time of each timestamp (DST per date, presumably) | Machine's current offset applied to every stamp (`execute.rs:5311`) | unverified | TG | S |
| `world.timezone` | Local UTC offset in hours | Not a world var (null) (`main.rs:2622`) | missing | SS13 | S |
| `world.timeofday` *dup* | Local time since midnight, sub-second (probe `realtime` notes it is local) | UTC seconds since midnight, whole seconds (`state.rs:203`) | wrong | TG | S |
| `ftime(file, creation)` | File modify or creation time as a realtime value | Opcode 0x16f unimplemented | missing | rare | S |
| `fdel("dir/")` | Deletes the directory and everything in it. TG `server_maint.dm:22` runs `fdel("tmp/")` | `remove_file` fails on a directory (`execute.rs:695`, `builtins.rs:737`) | wrong | TG | S |
| `fcopy("a/", "b/")` | Copies a directory tree | Reads the source as one file and fails (`execute.rs:665`) | missing | SS13 | S |
| `fcopy(savefile, dst)` | A savefile source is written out | `file_bytes` gives the savefile's `.sav` bytes (`savefile_vm.rs savefile_bytes`) | done | rare | M |
| `file2text` of a missing file | Returns null (to confirm) | Returns "" (`execute.rs:2765`) | unverified | SS13 | S |
| `load_resource()` | Preloads a resource on clients | Opcode 0x165 unimplemented | missing | rare | M |
| `shell()` blocking | Parks only the calling proc | Whole VM waits (`execute.rs:1719`). Known gap | wrong | TG | M |
| `call_ext("byond:...")` | byondapi call | Implemented (`runtime/byondapi.rs`, probe `byondapi`: values, vars, procs, lists, refs, await, worker threads, forged refs); the deferred abort is a Known gap | done | SS13 | L |
| `load_ext()` / `call_ext(...)(arglist())` | Loaded-function handles; arglist form | 0x117 (arglist form) goes through `Vm::call_ext` with 0x116, Byondapi included; opcodes 0x179-0x17b (`load_ext`) unimplemented | partial | SS13 | M |
| `call_ext` load failure | Runtime error. For `byond:` functions dd.exe says `The specified procedure could not be found.` for a missing library and a missing function alike (probe `byondapi` t31/t32) | Both interfaces raise it; the shimmed libraries (`native::shimmed_library`: rust_g's fallback, auxlua/dreamluau, whose 32-bit TG DLL a 64-bit rustyond can't load) give null with a one-time warning | done | SS13 | S |
| `link()` output | `target << link(url)` opens the URL in the client. TG wiki/forum/rules verbs | Opcode 0x07 unimplemented (runtime error) | missing | TG | M |
| `ftp()` / `run()` output | Sends a file to save or run. TG `getlogs.dm` | Opcodes 0x08, 0x09 (and 0x0a key) unimplemented | missing | TG | M |
| `target << image` | Shows the image to those players | Renders `/image` as chat text (`execute.rs:3633`) | wrong | SS13 | M |
| `target << 'sound.ogg'` | Plays a sound file (to confirm) | Dropped (`execute.rs:3631`) | unverified | rare | S |
| `winclone()` | Sends a clone command; the client duplicates the control. TG `map_popups.dm:79` | No-op (`execute.rs:3995`) | missing | client | M |
| `winset()` on a non-client | Raises `bad client` in some cases | Silently dropped (`execute.rs:3984`) | unverified | rare | S |
| `alert`/`input` recipient | Defaults to `usr` only | Falls back to `src` too (`execute.rs:4461`) | wrong | rare | S |
| `alert` with no client | Returns at once (value to confirm) | Returns the first button | unverified | SS13 | S |
| `animate()` *dup* | Sets the end vars at once, sends the animation, errors on a non-atom | Pops the args, pushes null (`execute.rs:1535`); OD `animate_bad_obj.dm` fails | missing | TG | L |
| `flick(icon_value, obj)` *dup* | An icon value flicks that icon | Sends the rendered text as a state name (`execute.rs:4231`) | partial | SS13 | M |
| `generator()` | Builds a /generator datum (TG particle definitions, 77 uses) | Implemented (`runtime/generator.rs`, probe `generator`): every type and distribution, ranges crossing zero, the draws degenerate ranges skip, descriptions, errors, `rand(G)`, subtypes. Gap: generator arithmetic and `turn()` | partial | TG | S |
| `icon.DrawBox()` | Fills a box (null clears). TG `beam.dm`, `event_logger.dm` | Implemented, method and opcode 0x105 (probe `iconops`) | done | TG | - |
| `icon.SwapColor()` | Replaces one colour. TG `wanted_poster.dm` | Implemented, method and opcode 0xe2 (probe `iconproc`) | done | TG | - |
| `icon.SetIntensity()` | Scales RGB. TG `RLD.dm` | Implemented, method and opcode 0xe1 (probe `iconops`) | done | TG | - |
| `icon.Turn()` / `icon.Flip()` | Rotate or mirror. TG `escape_menu.dm` | Implemented, methods and opcode 0xdf (probe `iconproc`). Right angles (odd sizes too) and Flip exact; dd.exe ignores the antialias flag, and so does rustyond. Other angles are not dd.exe's sampling (about 4% of pixels differ, `tests/probes_icon/turnmap`; diagnosed) | partial | TG | M |
| /icon procs change the icon in place | `B = A; A.Turn(90)` changes B too, `A == B` stays true, every proc returns null; `atom.icon = A` takes a copy | Both the method and the opcode paths write into A's pixel slot (`icons.rs` `icon_in_place`); `.icon =` copies (probe `iconproc` T33-T36). An /icon in `overlays` still follows later changes | partial | TG | M |
| `icon.Blend()` short form | Blend at 1,1 (opcode 0xe0) | Opcode 0xe0 unimplemented (0x119 form works) | missing | SS13 | S |
| `icon.IconStates()` method | Same as `icon_states(icon)` | Missing from `icon_method_call` | missing | SS13 | S |
| `icon_states(icon, mode)` | Mode picks tiled sub-states | Mode popped and ignored (`execute.rs:1814`) | partial | rare | S |
| matrix `~=` / `~!` | Equivalence compares matrix components (and list contents) | `val_eq` reference compare (`execute.rs:990`); all OD `Builtins/Matrix/*` fail on `~!` | wrong | SS13 | S |
| `splicetext(null, s, e)` | Null text with no insert gives null | Gives "" (`execute.rs:2378`); OD `splicetext.dm` | wrong | rare | S |
| `refcount()` | Exact count | Misses outer frames' stacks; stale snapshot on big worlds. Known gap | partial | TG | M |
| `world.Export` / `Import` *dup* | HTTP or byond:// topic | Unresolved built-in, null | missing | SS13 | L |
| `GetConfig("env", ...)` *dup* | Reads the process environment | Only values set this run (`builtins.rs:774`); OD `world_config.dm` | partial | SS13 | S |
| `ispointer()` | Tests pointer values | Opcode 0x166 unimplemented | missing | rare | S |
| `/exception` `caller`/`callee` | Proc vars present | Missing (OD `callee.dm`, `caller.dm`). Known gap | missing | rare | M |

Checked OK (probe or live coverage, code agrees with the reference): get_step, get_step_to,
get_step_towards, get_step_rand, get_dist, get_dir, step/step_to/step_towards via Move,
range/orange/view/oview ordering and area placement at small distances, block(turf,turf),
locate(x,y,z), locate(type) in list/atom/area, locate("tag"), bounds/obounds/bounds_dist
boxes, flist, file(), fexists, file2text/text2file newline rules, fcopy of a file,
fcopy_rsc, isfile, isicon, ismob/isobj/isturf/isarea/ismovable, istype, hascall, call(),
md5/sha1 of files, CRASH text, `shell()` safety and exit code, icon(), Scale, Crop, Shift,
Blend (0x119), Insert, MapColors, GetPixel, Width/Height, icon_states, image() argument
forms, filter(), matrix() constructors and Turn, spawn, winset/winget/winexists/winshow,
browse/browse_rsc/output, sound(), input()/alert() round trip: 40 items.

## Quick fixes (S rows)

1. `execute.rs` opcode 0x6b (turn): make the ring counter-clockwise, `[1, 9, 8, 10, 2, 6, 4, 5]`
   (N, NW, W, SW, S, SE, E, NE), take `steps = trunc(angle / 45)`, and for a dir outside the
   eight return a random one of the eight when `steps != 0` (OpenDream returns 0 when the
   angle is 0). Evidence: DM ref `/proc/turn` ("counterclockwise", "closest multiple of 45 to
   0", random for invalid dir); OD corpus `Builtins/turn.dm` assertion `turn(EAST, 90) == NORTH`.
2. `spatial.rs` `range_items`: when Center is null use `f.usr`, not `f.src`. Evidence: DM ref
   `view(Dist=5,Center=usr)`, `range(Dist,Center=usr)`, `viewers(Depth,Center=usr)`.
3. `spatial.rs` `range_items`: when `distance` is text, parse `"WxH"` (or a bare number in
   text) and use `(W/2, H/2)` as `(rx, ry)`, as the default path already does with
   `view_size`. Evidence: DM ref range/view ("an explicit view size such as "11x17"").
4. `spatial.rs` `range_items`: a client centre should use the client's `eye` (or mob)
   as the centre and its `view` as the default distance. Evidence: DM ref view
   (`view(usr.client)`).
5. `execute.rs` opcodes 0xe5..0xe8: collect mobs only from turf cells' contents (and mobs
   that are themselves cells when the centre is inside them), and when the centre is inside
   a container walk the `loc` chain up to the turf, adding mob holders. Evidence: DM ref
   viewers ("mobs that can see the center"); view() of a mob in a container only covers
   the container.
6. `execute.rs` `pop_block_coords`: pop all six values first; for x2/y2/z2 use the
   matching start value when the popped value is not a number. Evidence: DM ref block
   ("leave any of EndX, EndY, EndZ as null ... default to StartX..."); OPCODES 0x170.
7. `execute.rs` `locate_type`: when `kind` is text, resolve it with the 0x5b logic
   (`[0x29...]` ref, `[tag]`, bare tag) and return it only if it is an item of the list
   container or in the atom's contents (area: its turfs and their contents). Evidence: OD
   `Builtins/LocateIn.dm` (`locate(ref(obj1)) in things`), OPCODES 0x097 FindTypeIn.
8. `execute.rs` opcode 0x13 (isloc): true only when the class tag is 0x08..=0x0B (and
   the slot is not deleted). Evidence: DM ref isloc ("ismob || isobj || isturf || isarea").
9. `execute.rs` opcode 0x0c (del): for a value that is not null, not 0x29, not a list and
   not `WORLD`, return `Err("bad del")`. Evidence: OPCODES 0x00c ("any other tag logs
   'Del(ref type=%hu)' and CrashProc 'bad del'").
10. `execute.rs` opcode 0x24 (sleep): if `d < 0`, continue without parking (rustyond has
    no "server behind" state; -5 and below never park). Evidence: OPCODES 0x024.
11. `spatial.rs` `step_away`: treat a numeric `max` of 0 like null (no limit, or the
    default once probed). Evidence: OPCODES 0x088/0x120 (max 0 replaced by a default).
12. `execute.rs` `bounds_items`/`pixel_box`/`bounds_distance`: take the tile size from
    `world.icon_size` instead of `PIXELS_PER_TILE`. Evidence: DM ref bounds (pixel units of
    the world icon size); RUNTIME-STATUS notes the same 32-pixel assumption for slides.
13. `execute.rs` `render_time_format`: add `("Day", full weekday name)` before `"DDD"`/`"DD"`
    (Sunday..Saturday) and drop the empty `("DAY", ...)` entry. Evidence: DM ref time2text
    token list ("Day Monday, Tuesday, ..."); TG `time2text(world.realtime, "Day, Month DD")`.
14. `execute.rs` `format_time_text`: a number in `0..864000` is a time of day on today's
    (local) date; only use the current time for a non-number. Evidence: DM ref time2text
    ("values in this range are treated as a time for the current date"). Probe whether the
    zone offset is added to such values before landing.
15. `main.rs` WORLD_VARS + `state.rs` `WorldState::get`: add `timezone`, returning
    `local_utc_offset_hours()`. Evidence: DM ref `/world/var/timezone`.
16. `state.rs` `realtimeofday`: local time since midnight in deciseconds from sub-second
    system time (UTC seconds plus the local offset, mod 864000). Evidence: probe
    `realtime` comment (dd.exe's timeofday is local); RUNTIME-STATUS (whole seconds).
17. `execute.rs` new arm 0x16f (ftime): pop `is_creation` (bool), resolve the path, read
    `created()` or `modified()`, return `(unix_secs - 946684800) * 10`; null on error.
    Evidence: OPCODES 0x16f, DM ref ftime.
18. `execute.rs` opcode 0x0b4 and `builtins.rs` `fdel`: if the path ends in `/`,
    `remove_dir_all`; otherwise `remove_file`. Evidence: DM ref fdel ("ends in '/' ...
    contents (including sub-directories) are deleted"); TG `server_maint.dm` `fdel("tmp/")`.
19. `execute.rs` opcode 0x09b and `builtins.rs` `fcopy`: if source and destination both end
    in `/`, copy the tree recursively (create directories). Evidence: DM ref fcopy.
20. `execute.rs` opcode 0x9a: return null instead of "" when the file can't be read,
    after a probe confirms. Evidence: builtin path already returns null (`builtins.rs:712`).
21. `execute.rs` `prompt_client`: try only `target` then `f.usr`, not `f.src`. Evidence: DM
    ref alert/input (`Usr=usr`).
22. `icons.rs` `icon_method_call`: add `"IconStates"` (same as `icon_states`), and an
    `execute.rs` arm for 0x105 plus a `"DrawBox"` method: fill x1..x2, y1..y2 (inclusive,
    one point if x2/y2 omitted, 1-based from bottom-left) in every state, dir and frame
    with the colour, null clearing to transparent. Evidence: DM ref `/icon/proc/DrawBox`,
    OPCODES 0x105; RUNTIME-STATUS lists 0x105.
23. `icons.rs` + `execute.rs` arm 0xe1 (SetIntensity): multiply R, G, B of every pixel by
    r, g, b (g and b default to r), clamped to 255, alpha kept. Evidence: DM ref
    `/icon/proc/SetIntensity`, OPCODES 0x0e1.
24. `execute.rs` arm 0xe0: `icon.Blend(other, function)` at 1,1 via the existing
    `icon_blend`. Evidence: OPCODES 0x0e0.
25. `execute.rs` opcode 0x114: pass the mode to `icon_states` and keep today's output for
    mode 0 (non-tiled maps make the modes equal). Evidence: DM ref icon_states.
26. `execute.rs` opcodes 0x140/0x141: for two matrices compare the six components; for two
    lists compare items (and assoc values) in order. Evidence: DM ref `~=`; OD
    `Builtins/Matrix/*.dm`, `Operators/equivalence.dm`.
27. `execute.rs` opcode 0x15f/0x160: when Text is not text and Insert is empty or null,
    push null. Evidence: OD `Builtins/splicetext.dm` (`splicetext(null, 4, 5) == null`,
    `splicetext(null, 4, 5, "test") == "test"`).
28. `builtins.rs` GetConfig: for set `"env"` with a name, read `std::env::var` when nothing
    was set this run; `SetConfig("env", name, text)` sets the process variable and a
    non-text value clears it. Evidence: OD `Builtins/world_config.dm`.
29. `execute.rs` new arm 0x166 (ispointer): flag true for pointer values (rustyond's pointer
    tag), false otherwise. Evidence: DM ref ispointer.
30. `native.rs` / 0x116: confirm by probe whether a missing library or symbol is a runtime
    error in dd.exe; if so return `Err` instead of null.

## Open questions (probe or capture needed)

- view(): light around walls for a viewer with `see_in_dark`, and SEE_MOBS/OBJS/TURFS
  viewers() in the dark (both unprobed).
- `turn(0, 0)` and `turn(UP, 0)`: 0 or the dir itself?
- time2text on 0..864000 values: is the zone offset applied? Is `world.timeofday` local?
- `sleep(0)` placement inside the tick relative to other sleepers and spawns.
- `file2text` of a missing file: null or ""? `call_ext` (string interface) with a missing
  DLL: error or null? (The `byond:` form is a runtime error.)
- `step_away` default distance when Max is 0 (the field read at +0x60), and whether
  get_step_away avoids dense turfs.
- `target << 'file.ogg'`: does it play?
- `alert()` to a mob with no client: what does it return, and when?
- `locate(type)` with no container: world order, and does it find non-atom datums?
