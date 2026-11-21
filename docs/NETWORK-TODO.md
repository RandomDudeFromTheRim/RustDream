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
| `0x0008`/`0x0007` record frames above 255, mob routing | `object_frames_split_above_255_and_route_mobs_to_0007`, `initial_inview_sends_every_frame` (unit tests, not a capture) |
| Two clients: own self refs, mob deltas, retraction, input refs | `two_clients_get_their_own_self_records_and_see_each_other` (in-process mock clients) |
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

### The scene: boot snapshot plus live journal

`WireWorld` is built once at startup and then patched in place from the VM's map
journal (`MapMutation`). What that covers now:

- Every movable standing on a turf is in the scene (`ids::ObjectIndex`, keyed by VM
  id with a 16-tile chunk index), not only the ones inside the boot cache. Created
  atoms appear when they reach a turf, deleted ones are retracted, moved ones
  follow, and an atom that enters a container leaves the map.
- Positions are read from the live VM when the journal is drained, not from the
  entry, so a journal that keeps one entry per atom (or repeats one) still
  converges. The journal could therefore be a set of touched ids.
- A turf whose appearance changes gets a fresh (interned) appid and an `0x00f1`
  to the clients whose map cache covers the cell; others pick it up from the live
  grid on their next `0x0061`. A ChangeTurf replacement updates `turf_ids`.
- Movable appearance changes (`Visual` on an obj/mob) rebuild its body and resend
  its record to the clients holding it.
- Area appearance changes only refresh the cached body (no capture of a live area
  change exists).

Still not covered: area membership changes of a cell, `0x0020` area binds outside
the boot footprint, and `0x0061` re-sends on plain arrow-key movement (the map
cache is re-armed only by a view resync, so a long walk can leave the cache).

### Per-connection object state

Each connection keeps the records it holds (`Client::held`, by table and ref) and
the footprint its last `0x0061` armed. Boot, view resync, own movement, teleport
and journal flushes all diff against that: new or changed records go out as table
frames after their `0x0026` bodies, records that left the cache get an OffView
`pos` with their real key, and destroyed ones are named in the `new` array.
Nothing map-related is sent to a connection before its world burst.

Input (verb src/args, mouse over/location) resolves obj and mob refs only against
what that connection holds, its own mob and its screen atoms. An unknown ref is
refused; it is never read as a raw VM object id.

c2s `0x000b`/`0x003d` (the client's atom-table poll, Fugue `model/resync.h`) are
answered with `0x0009`/`0x0024` binds, or `0x006e`/`0x006f` for ids no longer in
the scene. No capture of DD's answer exists; the shapes follow Fugue.

### Record ids: per table, allocated once

`ids::WireRefs` hands out refs per table (mob, obj) keyed by VM object id, with
a wrapping generation key that skips 0. Map movables and `client.screen` atoms
share it, so a screen obj can never collide with a map obj. A destroyed atom's
ref is recycled with a new key, which makes the client tear the old record down.
The boot preview mob owns mob ref 0 (the single-client captures); every live
client gets its own mob's ref as its self record (`0x0071`, `0x0009`, the
`0x0007` object arrays, teleports, flicks).

Mobs other than the client's own go in the mob table, which only `0x0007`
addresses, so they are sent as a `0x0007` with flags 1 (no eye prologue) carrying
just the object arrays. A dd.exe capture of `tests/live` confirms the shape: the
wandering NPC arrives and moves in exactly such frames.

Ref numbers are not DD's (DD's are its slot indices), and a client whose mob is
not the preview gets ref 1+ where a stock single-player world would use 0. Any
consistent numbering works for DreamSeeker; matching DD exactly needs a capture.

### Appearance ids: one allocator

`ids::AppidAllocator` is the only source of appids: boot scene, HUD screen atoms,
client verb refreshes and journaled map changes. Its low-range cursor starts at 6
as stock's first post-login id does and skips reserved ids; HUD runs start at the
high-water mark. Map bodies are interned (identical bodies share an id) and
reference counted; an id with no users is recycled, and every connection is made
to receive its new body before a frame names it.

### Login

The world burst waits for the VM to place the client's mob, as before, but a mob
inside a container binds to the outermost turf and one in nullspace binds to the
fallback view. If the mob is still not placed `BURST_WAIT` (10 s) after the
client asked for the world, the burst goes out anyway. Pre-skin UI buffering is
capped at 16 MiB. What stock DD sends for a nullspace eye is not captured.

A guest's computer id comes from its `0x001a` credential (layout from Fugue's
`net/guest.h`), so each guest gets its own `Guest-<id>` key and
`client.computer_id`; a body in another layout gets a per-connection id.

### P1 — viewport eye position is guessed for large worlds

`worldstate_body` reports the eye at `(view - 1) / 2`. That reproduces the 12x12
capture (eye 6 on a 13-tile view), but no capture exists of a world larger than
the window, so the clamped-camera case is unverified.

The camera-extras decision (`initial_worldstate_flags`, the boot `0x0008`
header) only special-cases `MAP_ISOMETRIC`. Once the DMB tail parses
`map_format` correctly, /tg/station reports `SIDE_MAP` (2), which takes the
top-down path; whether stock DD treats `SIDE_MAP` like top-down there is
unverified.

### P1 — `0x000a`/`0x006d` are unimplemented or untested

- `0x006d` sound has an encoder (`net::messages::sound_play`) and an
  `Outbound::Sound` path, but nothing emits it: `/sound` is not a VM type.
- `0x000a` (the `usr.contents` delta) is never sent.
- `0x00c7` (flick target) and `0x006c` (flick state) are sent by `send_flick`
  for screen atoms and for map records the client holds; `aux` is the record's
  generation key.

### Captured constants still replayed

Not derivable from Fugue, the RE notes or the DMB, so they stay literal and are
commented at their definition: the `0x003b` words `0x0204`/`0x01ea`, the
`0x0072` digest and process word, the teleport `0x0008` preamble and `0x006a`
stat body.

## Things that are correct but look wrong

- `0x0008`'s `new` array is empty by design. `pos` creates the record
  (`fresh=true` in Fugue's model). Sending both retracts the position.
- Mobs and objs are numbered independently; both may be id 0. The client sets
  `0x8000_0000` for mobs itself, so lookups (input refs, polls) always carry the
  table.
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
