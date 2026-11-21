# Network layer: what works, what is unverified

Status after the `0x0007`/`0x0008`/`0x0026` rework. Companion to
`NETWORK-PROTOCOL.md` (wire grammar) and `RUNTIME-STATUS.md` (runtime state).

## Verified against the oracle

| Area | Evidence |
|---|---|
| `/world/Error` for uncaught errors and `throw` | `tests/probes_diff/worlderror` 4/4 vs dd.exe |
| Movement through `Move()`/`step()` | `tests/probes_diff/moveprobe` 7/7 vs dd.exe |
| `0x0026` appearance layout | 9 captured records rebuilt byte-for-byte (`src/net/appearance.rs` tests) |
| `0x0007` initial frame | byte-for-byte vs `WORLDSTATE_INIT` |
| `0x0007` movement frames (4 dirs) | byte-for-byte vs the four captures |
| `0x0061` / `0x0020` framing | byte-for-byte vs captures; `0x0020` cells are area **indices** |
| `0x0008` 1/2/255/256 objects | `inview_keeps_one_record_per_object` |
| Full differential suite | 943 checks, 918 pass, 0 fail, 25 N/A |

`moveprobe` is only meaningful because it now **includes its `.dmm`**. The
earlier version had no map, so every `locate()` was null and `null == null` made
it "pass" 6/6. Any movement probe must assert on `istype`/`locate`, never on
`m.loc == expected` alone.

## Known gaps, in priority order

### P0 — engine built-in defaults are missing

The VM applies only the DMB's `initialized_vars`; BYOND's engine defaults never
appear there, so they read as null. `tests/probes_diff/vmdefaults` records the
dd.exe values:

| Var | dd.exe | Ours |
|---|---|---|
| `world.view` after `/world view = "15x15"` | `7` (normalized) | null |
| `glide_size` | `0` | null |
| `mouse_opacity` | `1` | null |
| `invisibility` | `0` | null |
| `luminosity` | `0`, `/area` `1` | null |
| `pixel_x`/`pixel_y`/`pixel_z` | `0` | null |
| `step_size` | `32` | null |
| `bound_width`/`bound_height` | `32` | null |
| `bound_x`/`bound_y` | `0` | null |
| `bounds` | `"32,32"` | null |
| `animate_movement` | `1` | null |
| `gender` | `"neuter"` | null |

`world.view` is never seeded from the `/world` class at all, so voidcrew's
`world/view = "15x15"` leaves it null. `client.view` defaults to `world.view`,
so it is null too. Consequences seen on voidcrew:

- `getviewsize(null)` → `list index out of bounds` from
  `/client/proc/apply_clickcatcher` and from parallax `update_o`.
- `Undefined operation: 32 / null` in `/datum/hud/proc/update_parallax`.

Fix shape: a built-in default table applied on read (and by `initial()`), keyed
by the class's atom tree tag; seed `world` from the `/world` class defaults
before the manual world fields.

### P1 — `new` on a verb typepath is unsupported

`/client/proc/initialize_menus` does `new child(src)` for every menu entry,
where `child` is a verb path (constant tag `0x26`). dd.exe appends the verb path
to the location's `verbs` list and returns the path:

```
new /datum/vtest/verb/ping(mob) -> /datum/vtest/verb/ping, mob.verbs.len == 1
```

We diagnose `new on unsupported type value ...` and return null, so the
Preferences menu verbs are never registered.

### P1 — verb invocation source for mob verbs

Voidcrew's log showed `/mob/verb/up` and `/mob/verb/say_verb` running with
`src` = `/client`, so `usr.can_z_move()` and `say()` resolved on the client and
reported undefined procs. Client verbs (src kinds `0x08`/`0x00`) still dispatch
with `src` = `/client`. A mob verb sent with a `0x02` object src now dispatches
with `src` = the client's **current** `mob`: the wire ref can name the mob that
owned the verb when the client cached it (often the lobby mob), which made TG's
`/mob/verb/abandon_mob` read `stat` from the old object and answer "You must be
dead to use this!" after ghosting. Object verbs still resolve through the wire
ref map and need a capture of their `0x0002` src refs before further changes.

### P1 — built-in `/client/Move()`

TG's `SSinput` calls `client.Move(new_loc, dir)` from
`/atom/movable/keyLoop()`. Its override calls `..()`, which used to report
`unimplemented built-in proc /client/Move()` and return null, so WASD movement
never reached the mob's real `Move()` chain. The built-in now forwards to the
current `client.mob`'s `Move()`, including its DM overrides and movement hooks.
Wire arrow-key intents still call the mob directly; they do not set TG's
`intended_direction`, so they are a separate input path.

### P2 — `splittext` differs on empty input

dd.exe returns an empty list for `splittext(null, "x")` and
`splittext("", "x")`; we return a one-element list holding `""`. Probe
`vmdefaults` T5.

### P0 — the map is still a boot snapshot

`WireWorld` is built once at startup. Consequences:

- A turf whose type/icon changes after boot keeps its old appearance id.
- Objects created or deleted after boot never appear/disappear.
- `turf_index_of` searches the boot `turf_ids` vector, not live occupancy.
- A viewport that moves outside the snapshot's cached footprint used to render
  grey because the grids named appids whose `0x0026` bodies were never sent.
  `resync_view` now publishes those cached bodies first, but the scene is still
  the snapshot: a turf or object changed after the snapshot is not re-extracted.
- A viewport on `z > 1` used to receive an all-`0xffff` map grid: `turf_appid()`
  rejected nonzero z and always indexed layer 0. It now indexes the requested
  level in the z-major `turf_appids` table, which is why an observer placed at
  `observer_start` on an upper level saw only void while the lobby (z=1) worked.
- The snapshot used `field_id()` (the first interned id) for `icon`, `icon_state`
  and the other structural vars. DMBs can intern built-in names more than once,
  so a mapped atom could get `icon = 0xffff` and render as empty space. All
  structural reads now go through `field_any()`, which checks every interned id
  plus class defaults.

Fix shape: a live scene extractor (`MapGrid` + `ContentsIndex` + atom fields)
that produces the per-client visible set, plus a delta builder that compares
against `view_sent`. `ClientView` is the right home for this.

### P0 — nothing is retracted when it leaves the view

There is no separate removal opcode. `0x000a` is the `usr.contents` delta, not
a view removal; the removal path is an `0x0008` `pos` record at the
`(0xffff, 0xffff)` OffView sentinel, which `offview_body` builds. What is
missing is the live view comparison that would call it for objects that moved
out of range, so an object that leaves the view stays on the client until
reconnect. `0x006e`/`0x006f` (gone answers) are also unimplemented.

### P1 — `0x0008` uses ids that only this server understands

Record ids are allocated at snapshot time from a contiguous run per table. They
are stable for a session and correct in shape, but they are **not** VM object
ids and are not reused the way DreamDaemon reuses slots. Two consequences:

- A new object created after boot has no id until the map is re-extracted.
- Ids can only be checked against dd.exe with a multi-object capture, which we
  do not have yet.

Do not "fix" this by substituting VM object ids without a capture: the wire id
space is per table and per client.

### P1 — viewport eye position is guessed for large worlds

`worldstate_body` reports the eye at `(view - 1) / 2`. That reproduces the 12x12
capture (eye 6 on a 13-tile view), but no capture exists of a world larger than
the window, so the clamped-camera case is unverified.

### P1 — `0x000a`/`0x00c7`/`0x006d` are unimplemented or untested

- `0x006d` sound has an encoder (`net::messages::sound_play`) and an
  `Outbound::Sound` path, but **nothing emits it**: `/sound` is not a VM type.
  Implementing `/sound` means a built-in datum with `file`, `volume`, `channel`,
  `repeat`, `status`, `pan`, `x/y/z`, `falloff`, plus the `sound()` proc and
  `target << sound`. That is a self-contained piece of work, but it is not
  small: `new /sound(...)` arrives as a type-path value and has no DMB class.
- `0x00c7` (flick prelude) and `0x006c` (flick payload) are not sent.

### P2 — captured login fixtures remain

`net/tg_login*.bin` still supply lobby UI, skin, verb frames and browser
windows. They are the reason login works at all. Replacing them means
generating that traffic from the DMB; not started.

## Things that are correct but look wrong

- `0x0008`'s `new` array is empty by design. `pos` creates the record
  (`fresh=true` in Fugue's model). Sending both retracts the position.
- Mobs and objs are numbered independently; both may be id 0. The client sets
  `0x8000_0000` for mobs itself.
- The initial `0x0007` names the player's **base** appearance (flags `0x86`);
  all four movement frames name directional records (flags `0x286`).
- The tool sees two different `0x0037` meanings: our capture uses it for tick
  timing (`[tick ms][frame ms]`), while an older code path used it for extended
  configuration. Verify before changing either.

## Verification commands

```
cargo test --release
powershell -NoProfile -ExecutionPolicy Bypass -File tests\probes_diff\run_diff.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File tests\probes_diff\run_diff.ps1 -Probe moveprobe
```

`run_diff.ps1 -Probe a -Probe b` is accepted; `-Probe a,b` is **not** (the
parameter is `[string[]]`, so a comma list is bound as one name and matches
nothing).

The release binary is what the harness runs, and `cargo test` does not rebuild
it. Run `cargo build --release` after changing `src/` or the suite silently
tests the previous build.

## Reference

`toomykins/fugue` (Unlicense) is the authority used here. Read
`proto/g3_inview.cpp` for the object arrays, `proto/g2_mapview.cpp` for the
refresh machine, and `model/world.cpp` for what a record does to the client's
model. Behaviour only; do not copy code into this repo.
