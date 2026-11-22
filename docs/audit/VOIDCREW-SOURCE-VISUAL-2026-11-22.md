# Voidcrew visual review (bounded)

BYOND version: 516.1667. Runtime baseline: 6f52b5120191f1aadaec196e1f865b49b4c48531. Source: game DM, runtime source, and limited decompilation index and function inspection. Historical symptoms are not confirmed against this baseline.

## Findings

- The merged runtime contains screen location serialization and layered overlay/underlay serialization in `src/net/appearance.rs` (see `AppearanceRecord`, `AppearanceParams`, and `sort_layered`). This is evidence those paths exist, not proof that all game HUD elements are sent or rendered correctly. No independent source-level defect was established in this bounded pass.
- Weird Route uses a fullscreen `solid` image at `voidcrew/modules/weird_route/screen.dm:82-90`, with `screen_loc = "WEST,SOUTH to EAST,NORTH"`. A white cover can therefore originate in a screen appearance or its lifecycle, but its cause is unverified. Test the fill's color, alpha, layer, removal and rebuild against DreamDaemon, including the exact ranged screen location.
- FNF death screen uses fullscreen overlays (`voidcrew/modules/fnf/game_over.dm:100-102,130-133,170-172`) and embeds the singer and other props using `vis_contents` (lines 183-204). Its blackout, figure, buttons, and nested movable publication must be checked separately; observing a blackout does not establish that the others were published. Compare creation, HUD rebuild, deletion, and moving embedded objects against DreamDaemon.
- FNF stage props place light panels into `vis_contents` and animate their alpha (`voidcrew/modules/fnf/props.dm:50-69`); the prop itself uses matrix animation at lines 95-96. Test panel visibility, alpha progression, world movement, parent transforms and cleanup. The historical boombox movement symptom is not attributable to a specific defect from this review.

## Source evidence and limits

The local `ghidra/raw/byondcore.dll/INDEX.tsv` identifies `CappearanceVisible` at 0x10027830; its visibility decision reads appearance properties and viewing context. That function alone does not establish correctness of runtime publication, nested vis_contents, screen overlays, or the reported symptoms. `maybe_IconMapper__FillScreenIconList` at 0x1002b4d0 is only a low-confidence name; its behavior was not reviewed. No decompiled code is included here.

## Open questions / tests

- Run exact game scenarios on both runtimes and inspect screen membership, appearance records, icon resources, alpha, maptext, and screen coordinates for missing HUD and game-over buttons.
- Compare visibility and movement of a screen parent containing a mob, and a world parent containing a panel, with addition/removal and HUD rebuild.
- Inspect icon/resource export for the actual game assets and test the fullscreen color and dimensions. No resource defect was established here.
- Limb rig, DMI export, full filter/matrix completion, and publication lifecycle were not sufficiently inspected to claim parity. Filter continuation is covered separately by the VM review. No probes or server were run in this analysis pass.

## Engine source follow-up: screen and visual publication

The following compares the fixed `6f52b5120191f1aadaec196e1f865b49b4c48531` runtime, not the later working-tree HEAD. Function names and confidence below are from the on-disk index; behavioral descriptions are independently phrased. No DreamDaemon tests were run in this pass.

### Screen coordinates and client ownership

- `byondcore.dll` `DS_Screen::PreParseScreenLoc` at `0x10083fa0` (INDEX match_high; caller `0x10046490` in CALLS) clears parsed coordinates for empty or invalid text. For valid coordinates it retains both endpoints, per-axis anchoring flags and pixel offsets, and orders the endpoints where the anchor modes permit. Invalid text may issue a warning once. The full function was inspected; the lower-level `ParseMapCoords` was not, so mapping every flag to cardinal names and exact range expansion is unresolved.
- `maybe_IconMapper__FillScreenIconList` at `0x1002b4d0` (match_low) collects screen entries for a position and applies offsets to their icon records. A conditional legacy path marks neighboring cells with orientation-dependent coordinates and bounds checks. This function does not itself prove how the cardinal range is parsed. Both functions are in the client-side screen/icon mapper path, not evidence that a server needs to reproduce rendering. RustDream serves stock DreamSeeker: `src/net/appearance.rs` writes `screen_loc` as text, and `src/net/wire.rs` builds it from the live field. Therefore the presence of a ranged expression alone is not a runtime discrepancy. A test should check the bytes sent for `WEST,SOUTH to EAST,NORTH` and client behavior after changing or clearing it; no incorrect bytes have been demonstrated.

### Screen membership and embedded movables

- `AddToClientScreen` at `0x101c7ac0` (conf_high) marks a valid client link's screen state dirty and appends only obj/mob values; `DelFromClientScreen` at `0x101c9530` marks it dirty on successful removal. The runtime instead rebuilds a per-client snapshot on a changed HUD fingerprint (`src/net/server.rs`, `refresh_client_hud`); this establishes an update path, not complete equivalence for all list operations.
- `maybe_VisContents_Add` at `0x101efcb0` (conf_low, mapping inferred) rejects a direct self-reference, rejects a cycle for non-turf children, avoids duplicates, maintains reverse references and marks the holder for visual refresh. `src/runtime/vis.rs`, `vis_can_add` and `vis_add_at`, implements the corresponding self, duplicate and non-turf cycle gates, reverse link and dirty marking. The engine's exact turf flag and all insertion semantics have not been checked.
- **Concrete runtime publication limitation, high relevance to FNF death screen:** `src/net/server.rs` `vis_records` only sends a movable holder when it exists in `held_by_object`; it also only includes a movable child when that same table contains it. `sync_objects` populates that table from map-cache objects and explicitly excludes the client's own mob. Screen placements and the own mob are instead recognized separately by `resolve_ref`; they are not added to `held_by_object` through that path. Consequently a nullspace screen holder and the client's own mob child cannot be emitted by this `vis_contents` path under those conditions. Game caller `voidcrew/modules/fnf/game_over.dm:183-186` places the singer inside the screen figure. This identifies an omitted publication case, not proof it caused the historical partial-black screen: validate screen holder creation, screen membership, self-mob child, teardown and client visibility against DD. The same limitation can affect other nullspace/out-of-cache children; the source explicitly counts such entries as unsent. Whether engine publication uses a distinct wire route for each case remains to be traced before implementation.

### Change invalidation

- `Atom_MarkVisualChanged` at `0x101f8bf0` (conf_medium) distinguishes turf, obj/mob and image: a turf is dirtied and broadcast; obj/mob changes trigger recursive refresh and mark seeing clients; images set a change flag, refresh their location and trigger image update. `maybe_MarkRefreshRecursive` at `0x10220f30` (conf_low) marks visited movable records and walks their contents, and follows an image's location; the exact meaning of the recursive refresh is not established. `maybe_Atom_PushVisualUpdate` at `0x10214510` has an additional unidentified predicate before obj/mob and image update paths; do not assume its gate's meaning.
- Runtime `refresh_client_images` replays queued image events and `images.rs::record` rebuilds image appearance, loc and visual contents; `refresh_client_hud` fingerprints screen state; `sync_objects` and `vis_records` republish when held map records change. These cover several update paths, but the holder/child identity restriction above persists and recursive parity with engine refresh is unproven. Test changes to an already visible image's appearance and location, plus updates to an embedded screen child without changing the parent list. No claim is made that image invalidation itself is broken.
