# Follow-up playtest: saved evidence

The user confirmed game-over buttons now appear. Remaining reports:

1. Employee spawn is dark until movement.
2. FNF player only uses limb animation if already animated before entering.
3. Non-animated game-over body is visible with a white rectangular background.
4. Drag/drop does not work.
5. Round stalls and an extra click_catcher context-menu entry persist.
6. Advanced laser projectile stays still before disappearing.
7. Proper-name control bytes still appear visibly before space's name.
8. Titanium/pod wall connections are missing.

Server PID 11048 on port 25566 was stopped at the user's request after the
active capture flushed. Session logs and launch metadata are archived in
logs/live-issues-playtest-20261123. The report artifacts remain local:

- logs/playtest-gameover.1795414199976.html: 159.448 s; VM drain 108.881 s,
  worst slice 1.928 s; maximum poll gap 1.943 s. Lighting update_corners is
  the largest cooperative leaf sample count (746).
- logs/playtest-gameover.1795414414669.html: 186.959 s; VM drain 136.627 s,
  worst slice 2.641 s; maximum poll gap 2.644 s. Top leaf samples are
  gas_mixture/share (1108), process_cell (640), RunQueue (467), HandleQueue
  (434), ChangeTurf (353), cannonize_contained_turfs_by_zlevel (310).

Timing stages overlap; leaf samples are not exact CPU percentages. Network
poll includes intentional wait. First-window mouse handlers took less than
1 ms, while command queue waits start after decoding and do not measure total
input latency. The measured VM slices delay later network service.

## Rejected white-rectangle hypothesis

register_hud obtains a placement icon through the older null-skipping lookup,
while the appearance record honors icon=null. A one-line consistency candidate
was tested in a separate release build, leaving the playtest executable alone.
The expanded visualgraph case uses a null-icon/null-state/null-colour child
of a black/icon-bearing parent, with the player's mob in its vis_contents.
All three images match DD both before and after the candidate change.
Therefore this reduction does not reproduce or establish the reported white
rectangle's cause. The candidate runtime change was withdrawn. Keep the
expanded fixture and compare the actual body/underlay/render-target graph next.

The hidden-client harness initially refused while the user's DreamSeeker was
open. Its guard was left intact; the comparisons ran after the user closed it.
check_layers.ps1 now accepts RuntimeExe to test a separately built candidate
without replacing a running server binary. Candidate release unit tests passed
235/235, and differential checks were 2301 / 2250 PASS / 0 FAIL / 51 N/A.

## Game-source findings

FNF poses.dm:255-266 falls back to a whole-body bump without a limb rig;
opponents.dm:350-351 explicitly adds Overanimated for NPCs. This explains why
absence of a player rig alone does not demonstrate a missing runtime trait
assignment. Player setup gates still need completion of the source review.

Projectile movement uses pixel animation with ANIMATION_PARALLEL and
ANIMATION_CONTINUE, followed by a zero-time alpha change on deletion
(code/modules/projectiles/projectile.dm:1045-1060). A sequencing discrepancy
has not yet been established; preserve this exact pattern in the reduction.

The requested OpenDream-MOFFUH-attempt review found no smoothing-specific
runtime patch. TG computes group intersections and diagonal '-d' icon states
itself. SET_SMOOTHING_GROUPS in code/__HELPERS/bitflag_lists.dm uses JSON-decoded
IDs, string-keyed 24-bit groups and a shared cache. The icon smoothing subsystem
defers while atom initialization or Master.map_loading is active. Distinguish
queued work from incorrect group/junction computation with an exact mapped
oracle reduction; neither delay nor a runtime list bug is established yet.

No source-driven result here justifies name-based filtering of click_catcher,
injecting an Overanimated trait from the engine, changing projectile timing,
or skipping lighting/atmos work.

Use tools/scripts/profile_summary.py REPORT.html for a bounded summary of
saved profiler stages and leaf sample counts without opening a browser.
