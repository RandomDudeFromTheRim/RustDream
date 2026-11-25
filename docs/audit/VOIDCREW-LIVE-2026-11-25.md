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

- **Map appearance names (candidate fix, 2026-11-25).** The wire builder used
  the instance's inherited `name` value. Map-loaded instances often have no own
  `name` field, so they inherited `/turf` -> `turf` instead of the DMB class
  record's initial object name. `atom_record_body` now uses the instance's own
  name when present (including an explicit empty name), otherwise the class
  record's `obj_name`. This is the name the client shows in its hover/status
  line. Suite: 2475 checks / 2418 PASS / 0 FAIL / 57 N/A; cargo tests 257.
  Needs a live hover check on a shuttle floor and a wall.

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
