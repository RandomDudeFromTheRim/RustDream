# Audit: appearances and what each client is shown

Scope: the appearance record and its `0x0026` encoding, overlays/images/mutable appearances,
client.screen/images/eye/view/color/pixel offsets, sight and visibility, animate/flick/glide,
map formats. Read: byond-re `net/functions.c` (ServerSendAppearanceMsg, ServerSendAnimateMsg,
ServerMakeImageMsg, image/bounds/F7 senders, SortAppearancesByLayer), `net/Appearance.c`
(filter record writer), `loaders/Appearance.c` (SetAnimVar, GetBuiltinVar, BitCompare),
`appearance/functions.c` (MakeProtoObjAppearance, GetLocsAppearance, List_ToTypedIdArray,
IdArray_AddFiltersFromValue, ColorMatrix_Intern, Verb_MatchNameInList), `appearance/Appearance.c`
(ComputeBounds); Fugue `proto/dec_s2c_0026_appearance.cpp`, `dec_s2c_0007_worldstate.cpp`,
`g3_inview.cpp`, `model/world.cpp`, `render/scene.cpp`; DM reference (animate, client.view,
perspective, lazy_eye, text, maptext_width, plane, mutable appearance); rustyond
`src/net/appearance.rs`, `wire.rs`, `view.rs`, `server.rs`, `world.rs` (templates),
`src/runtime/appearance.rs`, `filters.rs`, `colors.rs`, `state.rs`, `spatial.rs`, `execute.rs`,
`src/main.rs` (view sync), `docs/RUNTIME-STATUS.md`, `docs/NETWORK-TODO.md`.

Wire facts this audit relies on (own words). The `0x0026` body is: appid, name, suffix, icon,
icon_state, text, maptext, maptext_width/height (0 means world icon size), maptext_x/y, dir,
a 32-bit appearance word, three mouse-pointer slots (a numeric tag, or tag 2 plus the appid of
the pointer icon), a u32, the verb list, the overlay list, the underlay list (each sorted by
layer and each member sent first), layer (any negative layer is sent as -1), screen_loc, then a
variable mask with payloads in bit order: 0x1 byte (var 0xb4, probably infra_luminosity),
0x2 luminosity byte, 0x4 invisibility byte, 0x8 pixel_x/y/w/z, 0x10 glide_size f32,
0x20 transform (6 f32), 0x40 color as RGBA bytes with alpha in the fourth byte (sent when not
opaque white), 0x100 blend_mode, 0x200 plane, 0x400 colour matrix (20 f32), 0x800 filters,
0x1000 render_source + render_target, 0x2000 vis_flags u16, 0x4000 the second flag word (u32,
bit 0 = TILE_MOVER), 0x8000 icon_w + icon_z. The appearance word holds: bit 0 opacity, bit 1
density, bit 2 visible, bits 3-5 luminosity, bits 6-7 gender, bit 9 dir-valid, bits 12-13
mouse_opacity rotated so 1 encodes as 0, bits 14-15 plus 0x400 the movement-animation mode,
0x800/0x80000/0x100000 mouse-proc flags, 0x40000 image override, bits 21-31 appearance_flags
bits 0-10. Stock DreamSeeker computes line of sight itself from bit 0 of the turf and atom
appearances (Fugue `render/scene.cpp`).

## Gap table

| item | DD behaviour (own words, short) | rustyond now (file:line) | status | impact | size |
|---|---|---|---|---|---|
| maptext | maptext string, width/height (0 means icon size), x/y offsets | live maptext and its box in live records, 0 width/height sent as `world.icon_size`; boot map records send the template's empty maptext | partial | TG, client | M |
| appearance word, map atoms | built from live vars (opacity, density, visible, luminosity, gender, dir-valid, mouse_opacity, animate_movement, mouse procs, appearance_flags<<21) | every kind (turf, area, obj, mob) starts from its class's whole compiled word, as MakeProtoObjAppearance copies it, so a turf compiled with `opacity = 1` sends bit 0 (the wall column in `tests/live/layers.dme`, pixel-compared by `check_layers.ps1`); instance-set opacity, density, mouse_opacity, animate_movement (bits 14-15 plus the zero-movement bit 10) and appearance_flags then replace their bits (`wire.rs:live_word`); runtime changes of gender and luminosity bits are not applied | partial | TG, client | M |
| appearance word, screen objects | as above, from live vars | compiled class word plus 0x200; instance-set opacity, density, mouse_opacity, animate_movement and appearance_flags replace their bits (`wire.rs:live_word`), a live invisibility clears bit 0x4 | partial | TG, client | M |
| mouse pointer slots | mouse_over/drag/drop_pointer: number, or 2 plus the pointer icon's appearance | encoded by `AppearanceRecord` (`Pointer`), but builders still send the template's 0,0,1 | missing | SS13 (TG `obj/item` drag pointer) | M |
| overlays / underlays on the wire | lists of appids, sorted by layer (underlays taken back to front first), each member sent before the parent; a null entry is 0xffff; no gate by atom kind, screen object or own mob (ServerSendAppearanceMsg; the screen-list writer and the mob resync name the atom's own appearance) | map atoms, `client.screen` objects (map_view objects too) and the client's own mob all go through one builder (`wire.rs` `atom_record_body`, `AtomRole`), which interns each member first (`layered_ids`, `LiveOverlays`); every screen and own-mob body goes out after the members it names (`server.rs` `Client::send_appearance`, `ensure_appid`), at login and on later changes. Pinned by the unit test `own_mob_and_screen_records_go_out_after_their_overlay_members` and `tests/live/layers.dme` (`check_layers.ps1`, pixel-equal to dd.exe). Overlay bodies carry their own `appearance_flags` but fewer vars than atom records (no maptext, luminosity, glide_size, filters, icon_w/z: `appearance_value_body` has its own filler) | partial | TG, client | S |
| filters | bit 0x800: count plus one record per filter (type, tag byte, u32 `name` string id, param mask, one payload per set param bit) | live DM `filters` become `FilterRecord`s (`wire.rs:filter_record`/`filter_slots`). Checked against the engine's writer (maybe_Appearance__WriteToMsg): type numbers 1-14, per-type slot sets, layout, tag byte and name id (unit tests `filter_record_layout`, `filter_records_send_every_slot_of_the_type`, `bloom_alpha_is_the_threshold_colours_top_byte`, `filter_record_carries_tag_and_name_id`). A filter object holds every slot's engine default (`runtime/filters.rs:defaults`, dd.exe probe `filterdefaults`: radial_blur size 1, angular_blur 0.01, rays size half the icon width, bloom alpha in the threshold colour), so later `F.x = 3` or `filters[1].y` writes are sent. Tags follow IdArray_NextFreeTagIndex and survive removals and copies (unit test `tags_follow_the_engine_rule`). Not compared with a dd.exe capture of the bytes; `animate()` of filter vars sends only the end state (the engine sends an interpolated animate frame) | partial | TG (HUD plane masters), client | S |
| explicit zero values | a live `pixel_x = 0`, `plane = 0`, `blend_mode = 0`, `glide_size = 0` is what is drawn | `hud_number` still drops zeros for pixel, plane, blend_mode and glide and falls back to a nonzero class default; `alpha` now reads the live value, 0 included | partial | TG, client | M |
| boot map appearances | full record with every var | map turfs, objs and mobs get the same full record as live changes (`wire.rs:appid_for` -> `map_appearance_body`); obj and mob records carry zero pixel offsets because those travel in the inview record (as NewMob and the obj creator split them out); the default turf and area and the client appearance still use the `put_visual` template with no var tail | partial | TG, client | S |
| visual-change trigger | any appearance var change gives a new appearance | `is_visual_field` covers every appearance var the wire encodes, `filters` included (`src/runtime/state.rs`); `filters +=`/`-=` and writes to an attached filter's vars journal the owner (`runtime/filters.rs:note_filters_changed`, `after_var_write`) | done | TG | - |
| overlays/underlays runtime | each add is converted to an appearance (typepath: its prototype; icon or icon_state string: FLOAT_LAYER/FLOAT_PLANE appearance; atom/image/mutable appearance: its appearance; null/number: a null entry); a runtime-set dir becomes 0; reads give appearances; `-=` drops the last equal entry; a mutable appearance's own lists stay raw until it is converted | as DD, pinned by `tests/probes_diff/overlays` (45 checks); a compiled `/obj` var override such as `pixel_x` reads 0 in the snapshot because the class value is not loaded (separate loader gap) | done | TG | - |
| appearance equality | appearances are interned by content, including overlay contents | interned by content: default-valued vars dropped, list vars keyed by their items, a matrix by its components (`runtime/appearance.rs` `intern_appearance`) | done | TG | - |
| run-time /icon in an appearance | an `/icon` set as an appearance's icon is saved into the resource cache (IconMath::AddToCache, SaveIcon: a short DDMI operation string, else a rendered .dmi) and the appearance names that cache file; the client is sent the resource before the appearance | atoms (`A.icon =` and `A.vars["icon"] =`), images, `image()` and `overlays +=` keep a deduplicated cache file (`icons.rs:appearance_icon`, probe `iconblend` T15, T17, `iconproc` T41); `Server::declare_vm_resources` gives each an ordinal and sends incremental `0x000e` entries before map, HUD, image and outbound updates, boot ones join the login list; a record built before its icon had an ordinal is never cached (`IconStore::missed_ordinals`: overlay values are rebuilt, map atoms re-journaled and rebuilt in the same flush); the bytes are shared between the icon store and the resource list; sent as a rendered DMI, never as a DDMI string (Known gaps); live `check_layers.ps1 -Fixture runtimeicon` | partial | TG (human legs, masked icons) | M |
| transform read | every read builds a new matrix copy | `copy_matrix_value` materialises a fresh matrix from the stored components, the omitted identity, or a six-element list (`runtime/builtins.rs`, `runtime/execute.rs`; probes `transformread` T1-T11) | done | SS13 | M |
| color/alpha read-back | colour stored as RGB and read back as `#rrggbb`; alpha is the colour's alpha byte; luminosity clamped 0-7, alpha 0-255 | stored as assigned | unverified | SS13 | M |
| large-id class overrides | plane, alpha, color, blend_mode, pixel_w/z, filters, render_*, vis_flags, icon_w/z from the class | listed as dropped in large-id DMBs, not re-checked (`docs/RUNTIME-STATUS.md:82`) | unverified | TG | M |
| icon_size | glide, slide and maptext defaults follow world.icon_size | 32-px assumption in glide/slide; maptext dims from template (`RUNTIME-STATUS.md:85`) | partial | SS13 | M |
| animate() frames | one `0x00f0` per `animate()` call, with from/to appids, time, loop, easing, flags, delay and tag; the whole list is replayed when the target comes into view | `Server::send_animations` covers map objs/mobs a client holds, its own mob (`self_rec`), its screen atoms (HUD placement ref/ver) and its `/image` targets (kind `0x0d`, per-client image id, version zero); steps are grouped by call id (first fresh, continuations append), delays use DD's previous tick value, and shape/delays were compared with a fresh dd.exe balloon capture and confirmed in a fresh rustyond TG capture (`tools/proxy/animate_summary.py`); no frame for turfs, areas, client.color or filters | partial | TG, client | M |
| flick | `0x00c7` + `0x006c` for the atom | sent for screen atoms and held map records (`server.rs:1586`) | unverified | client | - |
| images | client.images adds send `0x0033`, var changes `0x0035`, removal/deletion `0x0034`, then an image's current `0x00f0`; override sets word bit 0x40000; image.loc attaches | VM events replayed in dd.exe's order (`src/runtime/client_images.rs`, `src/net/images.rs`), override bit set, loc and vis_contents encoded; frames carry the end-of-tick state, ids assigned at first send, animate list replayed on add; image-target frames fixed TG balloon alerts and runechat in a user live check, with remaining differences in `docs/NETWORK-TODO.md` | partial | TG, client | S |
| vis_contents | turf: `0x00d8`; movable: the inview visContents array | `0x00d8` for turf and held obj/mob holders with entries the client holds, dirty-gated per holder and per record change (`src/net/vis.rs`, `Server::flush_vis_contents`, unit tests `vis_records_*`); nullspace/off-view entries, remote turfs, array 9 and images not sent (`docs/NETWORK-TODO.md`) | partial | TG (multi-z, emissives), client | L |
| particles | inview particles array | not sent | missing | TG, client | L |
| step/bounds arrays | inview step_x/step_y and bound_* arrays | only one zeroed pixel record on the initial frame (`wire.rs:2573-2580`) | missing | SS13 | M |
| client.color | rides on the client's own appearance (client appearance, animate kind 5) | client appearance has no var tail (`wire.rs:1466-1476`) | missing | TG (client_colour), client | M |
| client.pixel_x/y/w/z | `0x0007` vision sub-block 0x10 (x,y) and 0x20 (lazy offset + x/y, w, z), sent on the first frame and when they change (byond-re 101e4d00, dirty bit set by the client var writer) | read from the client's vars at each view sync and diffed like the other vision fields (`VisionSent`); the lazy-eye offset is always 0 | partial | TG, client | S |
| client.eye on another atom | eye descriptor kind 0 with the eye's wire ref (DM tag 2 obj, 3 mob); `0x0007` takes the appearance from the eye, and the self record follows whether its atom still has a map appearance | kind 0 with the eye atom's typed wire ref (2 obj, 3 mob) when it has a map record (falling back to `0x29`), eye appid in full/teleport/glide frames; a mob on a turf (or a mapped eye mob) keeps a full record, while moving `client.mob` into a container's `.contents` sends one bare `new` then leaves it out; an obj eye keeps its ordinary `0x0008` record. dd.exe transit/AI-eye captures and unit tests (`wire.rs`, `Server::take_self_record`, `Client::note_self_change`); the combined `EyeState` still samples sight fields from the eye atom instead of `client.mob`, and cache-driven multi-record `0x0007` frames are not packed | partial | TG | M |
| perspective | EYE_PERSPECTIVE sees from the eye (live `0x003b` FormatFlags bit `0x08000000`); EDGE_PERSPECTIVE stops scrolling at the map edge | bit 0 of `client.perspective` is read each view sync and sent on change; EDGE not read, origin always clamped (`messages.rs:set_eye_perspective`, `server.rs:sync_perspective`) | partial | SS13 | M |
| lazy_eye | eye lags the mob by up to N tiles | not read | missing | rare | M |
| client.view number | a number is a radius: 2n+1 tiles | treated as a diameter (`src/main.rs:576-579`) | wrong | SS13 | S |
| sight width | the sight word (sight clamped to 0..65535, see_infrared at bit 16) goes in flag 0x20 as a byte below 0x100, else in vision sub-bit 0x4 as u32 (101e4d00) | as the engine (`VisionDelta`); unit tests, matches dd.exe live (`tests/live/check_vision.py`, SEE_BLACKNESS) | done | TG | M |
| sight/see_invisible changes | DD diffs sight, see_in_dark and see_invisible against what it last sent the link on every map tick; a change goes out in the next `0x0007`, alone (flags 0x01) or in a movement frame; a fresh link forces all three (ClearLink 101c7f60) | as the engine: per-client `VisionSent` (`wire.rs`), sent from the view sync, movement and teleport frames; matches dd.exe byte for byte live (login, Join verb, walk, SEE_BLACKNESS) | done | TG | M |
| eye value choice | `client.mob`'s live values, never `client.eye`'s, clamped as stored (see_in_dark/see_invisible 0..255) | `Vm::mob_vision_vars` (shared with view()), `wire.rs:live_vision` | done | TG | M |
| per-client visibility | atoms with invisibility above the viewer's see_invisible are not offered to it (Verb_MatchNameInList); map send follows the view | everything in the cache rectangle is sent; DS hides by invisibility itself (`wire.rs:1957-1979,2695-2699`) | unverified | TG | L |
| darkness | turfs out of light and beyond see_in_dark are dark | view() models it (`vision.rs`); the map send still sends every atom in the view rectangle and leaves darkness to DS | unverified | SS13 | L |
| map cache follow | DD recentres the turf cache when the view centre drifts more than 4 tiles from where it was last sent (z change: full `0x0061`), sending `0x0014` with only the new cells, then `0x0020` binding only areas new to the client (101e3f60, 101dc390); nothing while the clamped origin stays the same | as the engine (`Client::follow_eye`); the view-origin `0x0008` header and `0x0007` 0x08/0x10 follow each step; matches dd.exe live (`check_vision.py`). Movables are still kept for the whole cache, where DD keeps a view+2 window and retracts objs leaving it (`new` array) | partial | TG | M |
| eye position, large worlds | stock values for a world larger than the window | guessed (`NETWORK-TODO.md` P1) | unverified | TG | M |
| SIDE_MAP | camera extras for SIDE_MAP | top-down path (`wire.rs:2373-2384`) | unverified | TG | S |
| ISOMETRIC bounds | extent in Y shrinks to half a tile for isometric (Map_IsRectOutsideViewBounds) | only camera extras special-case it | unverified | rare | M |
| eye step size | eye descriptor step size | world tile width (`wire.rs:2520`) | unverified | client | S |

Counts: 37 rows; missing 6, wrong 4, partial 15, unverified 9, done 3 (flick is listed for
completeness). Checked OK: name, icon and icon_state ordinals, dir, pixel offset order (x, y, w,
z), glide_size on live bodies (sent as its absolute value), blend_mode, plane (int16,
FLOAT_PLANE-relative), render_source / render_target order, screen_loc (including `null`
hiding), invisibility byte, screen-list diff (`0x0076`), `0x003e` bounds, `0x0061`/`0x0020` RLE
grids, `"WxH"` client.view, see_in_dark and see_invisible bytes in the initial frame,
mutable_appearance defaults, `filter()` object semantics, the `0x800` filter chain for all 14 types,
appearance id interning by body: 19.
Closed by the full `0x0026` record (`src/net/appearance.rs` `AppearanceRecord`/`AppearanceVars`,
unit tests there): field order and every var-tail bit with DD's send conditions, the opacity bit
(map and screen atoms), the live mob word (`eye_flags`), negative layer as -1, verb id width (4
bytes only for large-id worlds with 0xffff+ procs; the handshake's third flag byte, `0x0011`
and c2s verbs follow the same switch, checked against a dd.exe capture of `tests/live`), alpha in the colour word, every colour string
form, colour matrices (`color = list(...)`, 9-12 / 16-20 numbers or 3-5 rows; reduced to a plain
colour when only the diagonal is set), luminosity, infra_luminosity, transform from the atom's
`/matrix`, vis_flags, the TILE_MOVER u32, icon_w/icon_z. [rustyond] The diagonal reduction
rule (exact multiples of 1/255) is ours; the engine's MatrixToColor is not decompiled.

## Quick fixes

1. `src/main.rs:client_view_diameter` — numeric `client.view` n becomes `2n+1` on both axes.
    Evidence: DM ref client.view ("a view depth of 5 corresponds to 11x11").

## Open questions

- Does DD leave atoms with invisibility > see_invisible, or outside light and see_in_dark, out of
  a client's map send, or does it send them and let DS hide them? Two live clients with different
  see_invisible on one map.
- Which var is mask bit 0x1 (var id 0xb4, probably infra_luminosity)?
- Movement-animation encoding (bits 14-15 plus 0x400, var 0xa5) and the dir-valid bit (0x200):
  when does DD set them? A capture of a SLIDE_STEPS obj and a directional obj.
- Read-back of `color` (`"red"` vs `"#ff0000"`) and the alpha/colour interplay for
  `"#rrggbbaa"`; clamp of luminosity and alpha on plain var writes.
- Default view clamping at the world edge without EDGE_PERSPECTIVE, and SIDE_MAP camera extras.
