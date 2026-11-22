# Network layer: what works, what is unverified

Companion to `NETWORK-PROTOCOL.md` (wire grammar) and `RUNTIME-STATUS.md` (runtime
state and suite results).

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
| Engine built-in defaults (`world.view`, `glide_size`, `step_size`, `bounds`, `gender`, ...), `new` on a verb typepath (returns the path and adds it to `loc.verbs`) and `splittext` on empty input | `tests/probes_diff/vmdefaults` 5/5 vs dd.exe |
| Live DreamSeeker on a small world | `tests/live`: same picture and behaviour as on dd.exe |

`moveprobe` includes its `.dmm`: without a map every `locate()` is null and
`null == null` passes. A movement probe must assert on `istype`/`locate`, never
on `m.loc == expected` alone.

## Known gaps, in priority order

### P2 — verb refusals and argument pools

Verb dispatch now checks what dd.exe checks (`runtime/ticker.rs`): the src must have
the verb in `verbs` and be within its `set src` range, and a `set src =` verb takes its
src from that range, so mob verbs (default `src = usr`) run on the client's current mob
whatever src ref the client cached; with no `set src`, a verb defined on `/atom` or
`/atom/movable` takes the default of the object it runs on. Each argument is checked
against its `as` type and atom pool (its `in` clause, or `view()` without one). Verbs
and movement keys reach the tick's command queue in the order the client sent them;
their map changes go out at the next tick's flush. Still missing: `in list(...)`
argument pools, file/icon/sound uploads, the random choice among several `set src =`
candidates, and whatever dd.exe sends the client when it refuses a command (rustyond
only logs `[verb] ... refused`). None of the refusals is compared with dd.exe yet; the
live kit is the place to do it. Object verbs still resolve through the wire ref map and
need a capture of their `0x0002` src refs.

### P1 — per-client culling and mid-session vision updates are unverified

view()/viewers() follow dd.exe's line of sight, lighting, invisibility and sight flags
(`src/runtime/vision.rs`), but the map send does not use them: every turf and atom in the
client's view rectangle is sent and DreamSeeker is left to darken and hide. Whether dd.exe
leaves out atoms behind walls, on dark tiles or with invisibility above the mob's
`see_invisible` has not been captured (needs a wire log of a client next to a wall, a
dark area and an invisibility 101 obj). A `sight`, `see_invisible` or `see_in_dark`
change after login is not sent; dd.exe's message for it has not been captured either.

### P1 — viewport eye position is guessed for large worlds

The `0x0007` world state reports the eye at `(view - 1) / 2`. That reproduces the 12x12
capture (eye 6 on a 13-tile view), but no capture exists of a world larger than
the window, so the clamped-camera case is unverified.

The camera-extras decision (`initial_worldstate_flags`, the boot `0x0008`
header) only special-cases `MAP_ISOMETRIC`. Once the DMB tail parses
`map_format` correctly, /tg/station reports `SIDE_MAP` (2), which takes the
top-down path; whether stock DD treats `SIDE_MAP` like top-down there is
unverified.

### P1 — `0x000a`/`0x006d` are unimplemented or untested

- `0x006d` sound is sent (`Outbound::Sound`, encoded by
  `net::messages::sound_play`) but has not been compared with a capture.
- `0x000a` (the `usr.contents` delta) is never sent.
- `0x00c7` (flick target) and `0x006c` (flick state) are sent by `send_flick`
  for screen atoms and for map records the client holds; `aux` is the record's
  generation key.

### Captured constants still replayed

Not derivable from Fugue, the RE notes or the DMB, so they stay literal and are
commented at their definition: the `0x0072` digest and process word, the
teleport `0x0008` preamble and `0x006a` stat body. (The `0x003b` words
`0x0204`/`0x01ea` are explained: DD's server protocol version 516 and minimum
client version 490, `SERVER_PROTOCOL_VERSION` / `MIN_CLIENT_VERSION`.) Still
constant in `0x003b`: flag bytes 0-2 and 4, the bit-31 extra flags word,
`client.command_text` (always empty) and the trailing DMB compile version
(always 516).

## How the wire layer keeps state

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

A login's computer id follows DD's key handler: the byte six from the end of
the `0x001a` body codes the tail length, the tail holds a 16-byte machine
digest, and the id is the resource CRC of the digest's lowercase hex (up to its
last nonzero byte). The leading cstring is the connect URL's TopicData, never
the key; it is passed to `client/New(TopicData)`, and the built-in `client/New`
calls `client/Topic` with it once the mob is bound. With no hub, every player is
`Guest-<computer id>`. Two clients on one machine therefore share one key, as
on dd.exe, and the second connection is resolved as `Login_KickDuplicateKey`
does: links match on ckey, and since every rustyond key is a guest (equal login
priority) the link whose latest input tick is not later than the other's gets
`0x0000` reason 3 (a tie drops the newcomer). An older link that is ended has
its `client/Del` run before the newcomer's `client/New`. Unverified: rustyond
starts a link's input tick at its connect time; the annotation does not show
the initial value, and two Guest clients on dd.exe have not been compared. A
body without a
valid guest check word is logged (dd.exe refuses a guest record with reason 6)
but kept, because rustyond cannot tell a guest record from a member's.

## World lifecycle on the wire

With the VM serving, a login waits for `world/IsBanned(key, address,
computer_id, "seeker")` before the link gets its config, skin and resource
frames, as in DD's `CheckBans`; an `IsBanned` that sleeps is waited for (the
engine hooks the suspended call and finishes the login when it returns). A
refusal sends `0x00b6` "Banned by host: <message>" (when the result list has a
`message`, or else a `desc`) and `0x0000` reason 10. Once `client/New`
returns, however long it sleeps, a client with no mob gets `0x0000` reason 0
and is deleted (`Link_FinishLogin`). New's return value is not read: dd.exe's
check ignores it, so a `client/New` that calls `..()` and returns null keeps
its client, despite the DM reference. A `0x0083` world Topic on a fresh link
(TGS, status tools) calls `world/Topic(T, "ip[:port]", null, Keys)` (Keys is
null unless flag 2 names a key) and gets `0x0083 [0x2a][f32]` or
`[0x06][cstring]` back, also after a sleep. DD's per-IP limiter applies
(`ServerRecordSrv2SrvMessage`: loopback and the world's own address exempt; 100
messages within 5 s or 200 within 10 s ban the IP for the session and drop the
link). A shutdown (`del world`, `shutdown()`) runs `world/Del` and closes every
link.

Unverified against dd.exe: the reply bytes (the reply callback is not
decompiled; the format matches OpenDream and status tools), what DD sends for
a null or object result (rustyond sends nothing and prints a `[rustyond]`
line), and whether DD closes a topic link after replying (rustyond leaves it
open, so idle topic links are not timed out). A login from an IP the limiter
banned is logged but not refused (dd.exe treats it as a host ban).

Still missing (re-queued as their own packages): `world/Reboot()`'s built-in
(s2c `0x001e` to every link, the recycled-link re-handshake, and reloading the
DMB in-process; `run()` has to keep the `Server` across a VM rebuild; `..()`
prints a `[rustyond]` line and the world keeps running), `world.Export` to
`byond://` and `http://`, `world.Import`, c2s `0x002a`, `0x0000` reasons 6-9,
and the encrypted key tail of `0x0083`.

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

The harness runs `target/<build>/byond-dmb.exe` (`-Build`, default release) and
never builds it; `cargo test` doesn't either. Run `cargo build --release` (or
`--profile fast` with `-Build fast`) after changing `src/`, or the suite tests
the previous build.

## Reference

`toomykins/fugue` (Unlicense) is the authority used here. Read
`proto/g3_inview.cpp` for the object arrays, `proto/g2_mapview.cpp` for the
refresh machine, and `model/world.cpp` for what a record does to the client's
model. Behaviour only; do not copy code into this repo.
