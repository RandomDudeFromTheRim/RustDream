# Parity audit summary (2026-11-21)

What rustyond still lacks before it matches DreamDaemon 516.1667 and serves stock DreamSeeker
the way dd.exe does. Each area file has the full row-by-row inventory with evidence; this file
ranks the work. Method and sources: `README.md`.

The open fix queue after the push is `QUEUE.md`.

## Size of the gap

| Area file | Gap rows | missing / wrong / partial / unverified | Checked OK |
|---|---|---|---|
| `opcodes.md` (397 opcodes) | 182 | 79 / 56 / 37 / 10 | 215 |
| `wire-protocol.md` | 76 | 44 / 16 / 3 / 11 (+1 doc) | 22 |
| `world-builtins.md` | 76 | 37 / 22 / 8 / 9 | 40 |
| `builtins-data.md` | 62 | 13 / 25 / 8 / 15 (+1 stale doc) | 46 |
| `appearance.md` | 52 | 20 / 13 / 9 / 10 | 18 |
| `lifecycle.md` | 50 | 24 / 14 / 4 / 8 | 13 |
| `loaders.md` | 47 | 21 / 10 / 10 / 6 | 32 |
| `builtin-types.md` | 45 | 18 / 16 / 4 / 7 | 22 |
| `opendream.md` | 78 root causes for 140 failing tests | 59 S / 15 M / 4 L | — |
| `corpus-usage.md` | use counts across 11 SS13 codebases | — | — |

Rows overlap between files (for example `arctan` is in opcodes, builtins-data and opendream).
Roughly 450 distinct behaviours differ; about 60% are small (S) and have their exact fix written
down. The batch of S fixes applied on the audit branches is listed in git log.

## The large items, ranked

Ranked by what they break: first what every client sees on every server, then gameplay logic
on /tg/station, then what other codebases need. Use counts are from `corpus-usage.md` (all 11
codebases).

### 1. What DreamSeeker is shown (client-visible on every server)

1. **The appearance record is a template slice** (`appearance.md`, `wire-protocol.md`). Overlays
   and underlays are converted and sent for map atoms, not yet for screen objects or the
   live mob; vis_contents (1665 uses: only entries the client already holds reach it), filters
   (622), particles (1609), colour matrices, transform, maptext, alpha (sent in the wrong
   field), appearance_flags and the opacity bit are missing or wrong. Without the opacity bit
   DreamSeeker shows everything behind walls. TG's plane masters, lighting and every layered
   sprite depend on this. **L.**
2. **animate()** sets the final values and keeps DD's step list (`runtime/animate.rs`).
   `0x00f0` reaches the map objs/mobs a client holds, its own mob, its screen atoms and its
   images, at animate time and again when one comes into view or an image is added; turfs,
   areas, client.color and filters get no frame. Frames are now sent per `animate()` call
   (fresh then appends) with DD's previous-tick delay; their shape/delays were compared
   with a fresh dd.exe balloon capture and confirmed in a fresh rustyond TG capture (6933
   uses). flick is not covered by this work: it sends state names for screen atoms and held
   records only, and diagnoses icon values. **M.**
3. **client.images and image override** are sent (`0x0033`-`0x0035`, `src/net/images.rs`) in
   dd.exe's event order and `client.images` is a real special list; the image-target fix
   worked for TG balloon alerts and runechat in a user live check. **S.**
4. **Visibility.** `view()`/`viewers()`/`hearers()` now follow dd.exe's line of sight,
   lighting, invisibility and sight flags on every probe layout (`src/runtime/vision.rs`). The
   per-client footprint still sends everything in the view rectangle (whether dd.exe culls is
   unverified: needs a wire capture); later sight/see_invisible changes never reach the client;
   client.pixel_*/color/perspective are not sent. **M.**
5. **Wire housekeeping.** Dropped/requested appearances (`0x0073`, `0x000c`, `0x0023`),
   keepalive echoes, sound `0x006d` (DD's layout), winclone/winshow, link/ftp/run, stat-panel
   rows and drag/drop/wheel are now handled; winclone/winshow layouts and the stat panel are
   not yet checked against a capture, and verb-argument resolve is still missing. Mostly S/M.

### 2. Engine semantics TG gameplay hits

6. **Lists that should be live.** `contents` of obj/mob/turf is a snapshot (`+=`/`-=` do
   nothing, 328 TG uses); `locs` (407 TG uses) reads null (`vis_contents`/`vis_locs` are
   now special lists, `src/runtime/vis.rs`). **M.**
7. **Tick loop.** Input runs between ticks as it is polled (no one-verb-per-tick, no
   `set instant`); ticks only run with `--ticks` while serving; `world/Tick` is never called;
   `world.cpu`/`map_cpu`/`tick_usage` and `world.Profile` aren't computed; a 50M-instruction cap
   exists that dd.exe doesn't have; recursion stops at 64 instead of dd.exe's limit and message.
   **M.**
8. **world/Reboot** has no built-in behind `..()` (TG restart votes leave the world ending);
   `del(world)` and `shutdown()` don't work. **M.**
9. **Var writes are unchecked.** Read-only built-ins accept writes, values aren't converted to
   the var's type, and some appearance/list writes land on `src`. World constants
   (byond_version, cpu, timezone, ...) read null. **M.**
10. **Savefiles** are on disk in dd.exe's `.sav` format, both ways, with `cd`/`dir`/`eof`,
    objects, ExportText/ImportText (`docs/savefile-format.md`). Left: `dir` order, images,
    appearances and turfs in savefiles, cross-process locks. **S.**
11. **Verb dispatch** accepts any `/verb/` id with any src: no check against the client's verbs
    or the `set src` range, no argument type checks. **M.**
12. **Built-in semantics** across text, math, lists and the map (S each, mostly applied on the
    audit branches): arctan/tan in radians, text2num prefixes, num2text precision and padding,
    weighted pick, regex proc replacement, splittext, turn() direction, view() sizes and
    centre, `in` on atoms, `~=`, alist operations (including a VM panic in `alist.Insert`).

### 3. Login, security and the outside world

13. **Authentication.** The connect query string is taken as the key (anyone can log in as any
    name); `world/IsBanned` is never called; `client/New` returning null doesn't refuse; a
    duplicate key doesn't end the older connection; kicking sends the reboot frame so the
    client reconnects; the guest computer_id rule is now pinned down. **M.**
14. **world/Topic inbound, world.Export, hub reporting** are missing (TGS, status queries).
    **M.**

### 4. Needed by other codebases (not reached by a TG boot)

15. **byondapi** (`call_ext("byond:…")`): implemented (`src/runtime/byondapi.rs`, probe
    `byondapi`); not yet run against Paradise's rustlibs or Aurora's bapi, which need
    64-bit builds. Remaining differences are in RUNTIME-STATUS Known gaps. **L.**
16. **Legacy stat panels**: implemented from the decompiled server, with no oracle check
    yet. Values for atoms off the client's map (inventory) are sent as null (goon, bay, vg,
    cm, aurora). **S.**
17. **Database**: `/database` (SQLite) is done (`runtime/database.rs`); the legacy MySQL `_dm_db_*` built-ins (Bay, Aurora) remain.
    **L.**
18. `newlist()`, `text()`, `set background`. S/M each. (generator(), the icon procs and
    in-place /icon semantics are implemented; generator arithmetic and icon Turn at
    non-right angles remain, see `world-builtins.md`.)
19. **Older DMBs** compiled by 514/515 don't load correctly (class-entry fields, world-settings
    block order). All 11 sampled codebases currently compile as 516. **M.**

### Out of scope for now

auxtools, byond-tracy and Monkestation's memorystats hook BYOND internals; all sampled
codebases use them only as optional debuggers or profilers. They will be adapted at the source
once the rest is at parity.

## Open questions that need dd.exe or a live capture

Collected in each area file. The ones that block large items:

- The exact culling rule. The user's understanding: dd.exe culls everything the client can't
  see, so dark tiles, tiles out of line of sight and tiles out of view range reach the client
  as darkness with no data. That is what makes SS13 resistant to information cheats, so
  rustyond must never send what dd.exe culls. The exact rule (what counts as dark, how
  invisibility and sight flags enter) still has to be pinned down for item 4.
- Whether `sleep(0)` resumes within the same tick, and dd.exe's recursion limit.
- Several unexplained wire messages (`0x0077`, `0x0068`, `0x0101`, `0x005f`, `0x009b`), the 516
  winclone/winshow ids, sound pan encoding.
