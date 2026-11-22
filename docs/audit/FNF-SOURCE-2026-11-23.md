# Live FNF, gags and wall review

BYOND version: 516.1667. Sources: game source, RustDream at 9fb80cd944312e0a6edb127e81ef357068b36ff6, prior engine analysis in `voidcrew-live-review-2026-11-22.md` and `voidcrew-vm-review-2026-11-22.md`. No oracle or live replay in this review. Observations in the report are not independently verified.

## Findings and tests

1. **Train timing vulnerability, game source.** `gags.dm:18,92-99` sets the absolute scene start before dispatching `act`; `trains.dm:67-88` loads two rooms before the 2, 4 and 6.5 second deadlines. A room load that advances world time past those deadlines makes the dialogue occur close together. Test by instrumenting start, both load completions and the three lines on both engines; inject a load longer than each deadline. This is a conditional source finding, not proof the reported run had that delay. The tram is created later after speech or patience and uses visible-content tiles and a pixel animation (`trains.dm:95-119`); inspect that branch independently.

2. **Weird Route pending preparation.** `route.dm:136-165` prepares the factory and lake before moving the player. `places.dm:213-258` builds a 160 by 130 factory with tick checks, then sprite shelves. A substantial wait is expected even on the reference engine, and a slow run alone does not prove failed teleport. Test completion timestamps, reservation success, cancellation and the ready message, comparing both engines under the same load. `logged.txt` lacks a route stack establishing the cause.

3. **Filter animation discrepancy remains.** `animate.rs:363-425` retains the owner as the last target, applies a filter's end state immediately, and does not retain its animated filter step. `scene.dm:426-427` uses a wave-filter animation followed by an omitted-target continuation. Prior engine source analysis of `SetSrc_Animate` (`10218870.c`) documents animated filter changes. Test an attached wave filter with two named/omitted-target steps and a loop, comparing errors and intermediate client frames. This is a source-level mismatch, not an established reason for no teleport.

4. **FNF diagnosis after merge.** `hud.dm:136-162` positions both portraits via pixel animation and separately bops them via transform animation; compare both portrait objects' pixel positions, animation records and intermediate client frames when health changes and a beat overlaps. `poses.dm:256-293,300-320` routes carbon player and NPC poses through their own limb rigs; capture rig existence, keyframe calls and record publication for player versus NPC. The previous review's nullspace publication gap was addressed structurally: `server.rs:878-903,1497-1565` now discovers reachable visual contents recursively and publishes records; do not repeat the old finding as still confirmed. The client display path still needs a post-merge comparison.

5. **Death UI and body are separate gates.** `game_over.dm:100-151,379-393` starts a blackout and schedules buttons 14–32 deciseconds later; the give-up button is unconditional unless the callback returns early or object lifetime changes. Test timer invocation, target lifetime, `retrying`, client screen membership and visibility separately; preview deliberately disables retry. The body is placed in a screen holder's visual contents, so test screen holder plus visible mob and layer/plane/colour on both engines; do not infer missing callbacks from a black screen alone.

6. **Wall smoothing unresolved.** `mineral_walls.dm:260-274,283-286,302-322` gives titanium diagonal and non-diagonal walls different smoothing flags; survival pod walls can connect to a restricted survival-pod group. `logged.txt:361` shows only that the smoothing subsystem initialized, not that each tile was smoothed. Compare a small adjacent titanium/nodiagonal and pod layout, recording initial groups, neighbours, smoothing queue, final `icon_state` and overlays against dd.exe. No specific runtime smoothing defect is established here.

## Open questions

The logged gag-room ambience error (`logged.txt:648-657`) passes null to `get_sound_length`; it does not identify why the train is absent. Neither missing buttons nor player-only animation failure is explained conclusively by these sources. No reproduction, build or test was performed.

## Client screen membership follow-up

Engine source: `AddToClientScreen` (101c7ac0), `DMList::Append` (10115c00), `DelFromClientScreen` (101c9530), `DMList::Remove` (10116320), and `List_RemoveValueOrList` (1017e7e0). The screen insertion path stores objects by identity; adding an already-present object updates its entry instead of creating another. Removal deletes the matching entry. Ordinary DM list subtraction is distinct and removes a last matching occurrence per argument. The implementation session reports that subtracting a previously repeated screen object leaves only the other two objects on dd.exe, while rustyond leaves one copy; this alone does not identify the earlier insertion result.

Tests: record screen membership, length and order immediately after adding A, B, A, C and again after subtracting A; compare an ordinary list with the same values. Also test re-adding A after removal and subtracting an absent object. The first inspection is needed to confirm observable ordering; these tests were not run in this analysis session.
