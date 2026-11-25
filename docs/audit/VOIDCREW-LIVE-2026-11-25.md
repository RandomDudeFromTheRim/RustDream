# Voidcrew live issues — 2026-11-25

Live test against the patched runtime on `G:/Voidcrew-mothgen/tgstation.dmb`.
Server log archive: `logs/voidcrew-live-2026-11-25/` (ignored by git).

## Reported

1. **Hover/examine on turfs reports `space`.** Hovering a visible shuttle floor
   reads `space`; clicking a tile examines `space`. Explicit machinery, mobs and
   objects examine correctly. This is client map-cell identity/name, not the verb
   argument checker: the same run has no `[verb]` refusals.
2. **Black/absent wooden floor.** Some floor tiles draw pitch black.
3. **Storm/lightning broken.** Storm overlay is wrong, lightning janky on the
   planet, and the "storm has begun" warnings/tells are absent.
4. **Shutters retracting/extending animate weirdly.**
5. **Drag-click does not work.**
6. **Client crashed after being shot by the hermit hunter.** No server panic; the
   client disconnected. Suspect a malformed/filter animation or appearance
   frame, not projectile DM logic.
7. **Input lag** (long-standing).

## Progress

- **Filter animation (2026-11-25).** `animate(filter, alpha=...)` is legal for
  every filter kind; DD resolves the filter target to its owner and schedules an
  ordinary owner animation between appearances that differ in the filter. Alpha
  is now accepted, stored and encoded as the filter colour's alpha, and a filter
  step records the attached filter objects' before/after fields. The net
  `0x00f0` builder swaps those filter fields while building each endpoint
  appearance, so the owner gets a real interpolated filter frame. A live
  `tests/live/filteranim.dme` run produced three `0x00f0` frames (where the old
  path sent none). Suite: 2475 checks / 2418 PASS / 0 FAIL / 57 N/A; cargo
  tests 258.
- **Area appearance changes (candidate fix, 2026-11-25).** Weather overlays are
  mutable appearances on `area.overlays`. `overlays`/`underlays` list writes now
  journal a visual mutation even though they are list mutations, and a live area
  mutation publishes a fresh area appearance and `0x0086 [area index][appid]`
  binding instead of silently replacing the cached body the client never
  reloads. This is aimed at storm/lightning/warning overlays; needs a live
  weather check.
- **Default-turf appearance name (candidate fix, 2026-11-25).** Appearance id 0
  is `world.turf` and was still built from the inherited `name`, unlike the
  per-cell map records. Map floors that are the default turf therefore kept the
  base `/turf` name. It now uses the same own-name / DMB class `obj_name` rule.
  Suite: 2475 checks / 2418 PASS / 0 FAIL / 57 N/A; cargo tests 258.
- **Mouse pointer appearance slots (candidate fix, 2026-11-25).** The appearance
  wire used only the captured stock template's default pointers. TG sets
  `mouse_over_pointer` / `mouse_drag_pointer` / `mouse_drop_pointer` on items,
  mobs and machinery; the drag slot is the one the client needs to begin a
  drag. `atom_record_body` now sends numeric values from those VM vars. The
  hidden-client drag harness (`tests/live/drag_test.ps1`, `tests/live/drag.dme`)
  still does not cause DreamSeeker to emit `MouseDrag`/`MouseDrop` under
  synthetic posted messages; a real-client check is still needed. Suite: 2475
  checks / 2418 PASS / 0 FAIL / 57 N/A; cargo tests 258.

- **Map appearance names (candidate fix, 2026-11-25).** The wire builder used
  the instance's inherited `name` value. Map-loaded instances often have no own
  `name` field, so they inherited `/turf` -> `turf` instead of the DMB class
  record's initial object name. `atom_record_body` now uses the instance's own
  name when present (including an explicit empty name), otherwise the class
  record's `obj_name`. This is the name the client shows in its hover/status
  line. Suite: 2475 checks / 2418 PASS / 0 FAIL / 57 N/A; cargo tests 258.
  Needs a live hover check on a shuttle floor and a wall.

## Client crash — Windows evidence

Windows Application log: two `dreamseeker.exe` crashes at **16:32:51** and
**16:33:22** on 2026-11-25, both:

- `dreamseeker.exe` 5.0.516.1667, faulting module `VCRUNTIME140.dll`
  14.50.35719.0, offset `0xf093`
- exception `0xc0000005` (access violation), report IDs
  `555683b7-ee5a-4c1e-8509-f826ee79521a` and
  `628c2d4c-d23b-479b-b2e1-e96f6ca85705`
- minidumps:
  `%LOCALAPPDATA%/CrashDumps/dreamseeker.exe.20364.dmp` (16:32:52) and
  `dreamseeker.exe.23048.dmp` (16:33:23)

Both dumps have the same fault: `VCRUNTIME140+0xf093`, with the exception
context's `ESI=0`, return address `dreamseeker.exe+0x49605` (preferred
`0x449605`) in `FUN_004495c0`. That function starts with
`strchr(param_2, '\n')`; its `param_2` is loaded from `[ebp+0xc]`, which is
**zero** in both dumps. The fault is therefore `strchr(NULL, 10)`, not a
rendering/DirectX fault.

Call chain in the dump:

`byondcore FUN_1007bca0` (client tick callback, vtable slot +0x178) ->
`dreamseeker CWclientDlg` vtable method `FUN_004529d0` ->
`FUN_004495c0` (splits a multi-line output string, parses `[[` markup, calls
`FUN_00448880`/DungClient output) -> VCRUNTIME `strchr(NULL, '\n')`.

So DreamSeeker received a **null text pointer in its client output/chat text
buffer**. The byondcore tick callback builds a per-link 12-byte queue entry whose
`+8` field is a `DMString`; it passes that string's data pointer to the client
vtable method. In both dumps the data pointer is null, so the client's
`strchr(NULL, '\n')` faults. This is a server-produced text/stat/output edge
case, not the projectile code or the renderer. A test world that sent empty
`<<`, empty `output()`, empty stat rows and a null stat value did not reproduce
it. The next diagnostic is a live run with `RUSTYOND_WIRE_LOG=ui` (the `[out]`
lines) to identify the last output frame before the crash, and to check whether
it is an empty/nulled `0x0027` or `0x00a7` body.

## Evidence so far

- `/mob/verb/examinate` had been refused with `argument 1: argument out of
  range` in the first session. The descriptor is `[23, 0x7d01, ...]` and parses
  as `view()` correctly; the target simply was not in the computed pool. In the
  later session explicit objects/mobs work and no refusals are logged.
- The visible planet/floor/storm layers are not map turfs. The server logs
  `vis_contents: 1 entries not sent (images, atoms in nullspace or out of the
  client's view, and remote turfs need records rustyond does not create yet;
  docs/NETWORK-TODO.md)`. This is the documented P1 vis_contents gap.
- `animate(): no 0x00f0 frame is sent for turf, area, image, client and filter
  targets yet` and repeated `filter argument alpha not found` from TG's
  irradiated outline filter (`animate(filter, alpha=...)`). Filter animation is
  approximated by writing the end state, not by an interpolated `0x00f0`.
- `0x00f1` only carries a cell's new appid/area. A `ChangeTurf` replacement
  updates `turf_ids` but does not publish a new turf object record. This is a
  second candidate for the hover/examine-`space` symptom.
- Logs also show `0x006d`/`0x00f0` known gaps and many GC dummy failures; those
  are not necessarily the reported symptoms.

## Next probes

- Log a live hover with the client's `over`/`location` refs and the server-side
  cell/turf/appid/name for that coordinate. Need to distinguish:
  - client cell really holds the default space turf; or
  - the floor is a vis_contents/image/overlay and the underlying turf is space.
- Capture `0x0061`/`0x0020` and `0x0026` bodies for a known floor tile against
  dd.exe.
- Implement nullspace/remote `vis_contents` records (the documented P1 path)
  after the cell identity is understood; that likely fixes storm/floor too.
- Trace filter `0x00f0` and shutter `animate()` targets separately.
- Capture the client crash with the wire relay and the hermit encounter; check
  the last `0x0026`/`0x00f0`/filter body before disconnect.

## Constraints

Maximum parity: no game-specific shortcuts, no skipping queued work, no
observable stale state. Every fix needs a probe/oracle and the full suite.
