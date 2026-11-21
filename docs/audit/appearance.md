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
| suffix | `suffix` string follows the name | the byte after the name is copied from the template, so it is always empty (`src/net/appearance.rs:103,145`) | missing | client | S |
| text | the appearance's `text` string (default first letter of name) | computed label (mob: first letter of icon_state); an explicit `text` is ignored (`appearance.rs:170`, `wire.rs:818`) | partial | rare | S |
| maptext | maptext string, width/height (0 means icon size), x/y offsets | template bytes: empty, 32, 32, 0, 0 (`appearance.rs:116`, `world.rs:34-70`) | missing | TG, client | M |
| appearance word, map atoms | built from live vars (opacity, density, visible, luminosity, gender, dir-valid, mouse_opacity, animate_movement, mouse procs, appearance_flags<<21) | template word; every map `/obj` forced to `0x04` (`wire.rs:819,1678`); TG loses LONG_GLIDE/PIXEL_SCALE/TILE_BOUND/KEEP_TOGETHER/RESET_*, mouse_opacity 0 effects stay clickable | wrong | TG, client | M |
| opacity bit | bit 0 set for opaque atoms; DS draws blackness behind them | never set, so DS shows everything behind walls (`wire.rs:819,1678`) | wrong | TG, client | S |
| appearance word, screen objects | as above, from live vars | compiled class word plus 0x200; only a live invisibility is applied (`wire.rs:949-958`) | partial | TG, client | M |
| appearance word, live mob | as above | the raw `appearance_flags` number (or 6) used as the whole word (`wire.rs:1804-1821`) | wrong | TG, client | S |
| mouse pointer slots | mouse_over/drag/drop_pointer: number, or 2 plus the pointer icon's appearance | template's 0,0,1 always (`appearance.rs:147`) | missing | SS13 (TG `obj/item` drag pointer) | M |
| overlays / underlays on the wire | lists of appids, sorted by layer (underlays taken back to front first), each sent before the parent; a null entry is 0xffff | map atoms (boot snapshot and live changes) send both lists, layer-sorted as DD's bubble sort, with each overlay body interned first and sent first by `ensure_appid` (`src/net/appearance.rs` `put_layered`, `wire.rs` `layered_ids`); overlay bodies are cached per appearance value and carry their own `appearance_flags` in the word; screen objects and the live player mob still send empty lists | partial | TG, client | M |
| negative layer | any layer < 0 written as -1.0 | raw value (`appearance.rs:129`) | wrong | rare | S |
| verb id width | 2 or 4 bytes per id depending on a global (Put2or4c); Fugue reads 2 | always 4 (`appearance.rs:149-151`) | unverified | client | S |
| alpha | carried in the colour word's fourth byte (bit 0x40) | written as mask bit 0x1 (the infra_luminosity byte); DS draws the atom opaque (`appearance.rs:57,80`) | wrong | TG, client | S |
| color forms | colour names, `#rgb`, `#rgba`, `#rrggbbaa` all become RGBA | only `#rrggbb`/`#rrggbbaa` text (`wire.rs:627-636`) | partial | SS13, client | S |
| colour matrix | `color = list(...)` sends 20 floats (bit 0x400) | not parsed or sent | missing | TG (plane masters, lighting), client | M |
| luminosity | byte in mask bit 0x2 and bits 3-5 of the word | not sent | missing | rare | S |
| transform | six floats of the atom's matrix (bit 0x20) | `transform_any` reads `a`..`f` on the atom, not on its matrix, and zero cells fail `hud_number`, so it is never sent (`wire.rs:640-647`) | wrong | TG, client | S |
| filters | bit 0x800: count plus one record per filter | not sent (`AppearanceVars` has no filters) | missing | TG (HUD plane masters), client | L |
| vis_flags | bit 0x2000 u16 | not sent | missing | TG | M |
| TILE_MOVER payload | bit 0x4000 carries a u32 (the second flag word) | writes one byte, so the rest of the body misframes (`appearance.rs:95`) | wrong | SS13, client | S |
| icon_w / icon_z | bit 0x8000, two u16 | not sent | missing | rare | S |
| explicit zero values | a live `alpha = 0`, `pixel_x = 0`, `plane = 0` is what is drawn | `hud_number` drops zeros and falls back to a nonzero class default (`wire.rs:431-439,976-983,1642-1649`) | wrong | TG, client | M |
| boot map appearances | full record with every var | name/icon/state/dir/layer only; plane, pixel offsets, colour, alpha, glide appear only after a mutation; the visual key merges atoms that differ in them (`wire.rs:775-838,1038-1066`) | wrong | TG, client | M |
| visual-change trigger | any appearance var change gives a new appearance | `is_visual_field` misses transform, opacity, density, mouse_opacity, maptext*, suffix, text, luminosity, mouse pointers, icon_w/z, vis_flags, list edits of overlays/underlays/filters (`src/runtime/state.rs:1224-1236`) | partial | TG | S |
| overlays/underlays runtime | each add is converted to an appearance (typepath: its prototype; icon or icon_state string: FLOAT_LAYER/FLOAT_PLANE appearance; atom/image/mutable appearance: its appearance; null/number: a null entry); a runtime-set dir becomes 0; reads give appearances; `-=` drops the last equal entry; a mutable appearance's own lists stay raw until it is converted | as DD, pinned by `tests/probes_diff/overlays` (45 checks); a compiled `/obj` var override such as `pixel_x` reads 0 in the snapshot because the class value is not loaded (separate loader gap) | done | TG | - |
| appearance equality | appearances are interned by content, including overlay contents | interned by content: default-valued vars dropped, list vars keyed by their items, a matrix by its components (`runtime/appearance.rs` `intern_appearance`) | done | TG | - |
| transform read | every read builds a new matrix copy | returns the stored matrix; `var/matrix/M = A.transform; M.Scale(2)` changes A unless it still shares the identity matrix (`src/runtime/builtins.rs:1458-1464`) | wrong | SS13 | M |
| color/alpha read-back | colour stored as RGB and read back as `#rrggbb`; alpha is the colour's alpha byte; luminosity clamped 0-7, alpha 0-255 | stored as assigned | unverified | SS13 | M |
| large-id class overrides | plane, alpha, color, blend_mode, pixel_w/z, filters, render_*, vis_flags, icon_w/z from the class | listed as dropped in large-id DMBs, not re-checked (`docs/RUNTIME-STATUS.md:82`) | unverified | TG | M |
| icon_size | glide, slide and maptext defaults follow world.icon_size | 32-px assumption in glide/slide; maptext dims from template (`RUNTIME-STATUS.md:85`) | partial | SS13 | M |
| animate() | sets the vars to their final values at once and sends `0x00f0` steps (from/to appids, time, loop, easing, flags, delay, tag) to clients | opcode 0x128 pops its args and returns null: no frame, vars unchanged (`src/runtime/execute.rs:1535-1539`) | missing | TG, client | L |
| animate end state | "This change will take place immediately" (DM ref) | not applied, so DM code reading alpha/transform after animate sees the old values | missing | TG | M |
| flick | `0x00c7` + `0x006c` for the atom | sent for screen atoms and held map records (`server.rs:1586`) | unverified | client | - |
| images | client.images adds send `0x0033`, var changes `0x0035`, removal/deletion `0x0034`; override sets word bit 0x40000; image.loc attaches | none sent | missing | TG, client | L |
| vis_contents | turf: `0x00d8`; movable: the inview visContents array | not sent | missing | TG (multi-z, emissives), client | L |
| particles | inview particles array | not sent | missing | TG, client | L |
| step/bounds arrays | inview step_x/step_y and bound_* arrays | only one zeroed pixel record on the initial frame (`wire.rs:2573-2580`) | missing | SS13 | M |
| client.color | rides on the client's own appearance (client appearance, animate kind 5) | client appearance has no var tail (`wire.rs:1466-1476`) | missing | TG (client_colour), client | M |
| client.pixel_x/y/w/z | `0x0007` vision sub-block 0x10 (x,y) and 0x20 (x,y,w,z) | written as zeros (`wire.rs:2544-2547`) | missing | TG, client | S |
| client.eye on another atom | eye descriptor kind 0 with a typed ref | always kind 1 (own mob); only the position follows the eye (`wire.rs:2516`) | partial | TG | M |
| perspective | EYE_PERSPECTIVE sees from the eye; EDGE_PERSPECTIVE stops scrolling at the map edge | not read; the view origin is always clamped (`wire.rs:2361-2370,1881-1887`) | missing | SS13 | M |
| lazy_eye | eye lags the mob by up to N tiles | not read | missing | rare | M |
| client.view number | a number is a radius: 2n+1 tiles | treated as a diameter (`src/main.rs:576-579`) | wrong | SS13 | S |
| sight width | sight above 0xff (SEE_PIXELS, SEE_THRU, SEE_BLACKNESS) goes in vision sub-bit 0x4 as u32 | u8 only, high bits lost (`wire.rs:2537,613`) | partial | TG | M |
| sight/see_invisible changes | DS needs a new vision block | only the initial `0x0007` carries 0x20/0x80; movement frames don't (`wire.rs:2493-2499`) | wrong | TG | M |
| eye value choice | the mob's live value | the maximum over live and class values, so lowering see_invisible or clearing sight bits is ignored (`wire.rs:502-559`) | wrong | TG | M |
| per-client visibility | atoms with invisibility above the viewer's see_invisible are not offered to it (Verb_MatchNameInList); map send follows the view | everything in the cache rectangle is sent; DS hides by invisibility itself (`wire.rs:1957-1979,2695-2699`) | unverified | TG | L |
| darkness | turfs out of light and beyond see_in_dark are dark | not modelled | unverified | SS13 | L |
| map cache follow | the cache is re-armed as the eye moves | only a view resync re-arms it (`docs/NETWORK-TODO.md`) | partial | TG | M |
| eye position, large worlds | stock values for a world larger than the window | guessed (`NETWORK-TODO.md` P1) | unverified | TG | M |
| SIDE_MAP | camera extras for SIDE_MAP | top-down path (`wire.rs:2373-2384`) | unverified | TG | S |
| ISOMETRIC bounds | extent in Y shrinks to half a tile for isometric (Map_IsRectOutsideViewBounds) | only camera extras special-case it | unverified | rare | M |
| eye step size | eye descriptor step size | world tile width (`wire.rs:2520`) | unverified | client | S |

Counts: 52 rows; missing 20, wrong 13, partial 9, unverified 10 (flick is listed for
completeness). Checked OK: name, icon and icon_state ordinals, dir, pixel offset order (x, y, w,
z), glide_size on live bodies, blend_mode, plane (int16, FLOAT_PLANE-relative), render_source /
render_target order, screen_loc (including `null` hiding), invisibility byte, screen-list diff
(`0x0076`), `0x003e` bounds, `0x0061`/`0x0020` RLE grids, `"WxH"` client.view, see_in_dark and
see_invisible bytes in the initial frame, mutable_appearance defaults, `filter()` object
semantics, appearance id interning by body: 18.

## Quick fixes

1. `src/net/appearance.rs:appearance` — add `suffix: &str` to `AppearanceParams`; write
   `.cstr(p.suffix)` in place of `.u8(mouse)`; callers pass `text_any(vm, id, "suffix")`.
   Evidence: ServerSendAppearanceMsg writes name, then the suffix string; Fugue decoder field 3.
2. `src/net/wire.rs` (`put_visual`, `hud_appearance_body`, `map_appearance_body`,
   `live_mob_appearance`) — use the atom's own `text` var when it is set, else the current label.
   Evidence: the serializer writes the appearance's text string; DM ref `text` default.
3. `src/net/wire.rs:map_appearance_body` and `Builder::put_visual` — set bit 0 of the word from
   `opacity`: obj `0x04 | opaque`, turf `template word | opaque` (read the template's
   `tail[10..14]`). Evidence: Fugue `Ap::opaque()` is word bit 0 and DS computes line of sight from it
   (`render/scene.cpp` visibleCells); SetAnimVar writes bit 0.
4. `src/net/wire.rs:live_mob_appearance` — replace the raw `appearance_flags` (`unwrap_or(6)`)
   with `eye_flags(vm, mob)`. Evidence: appearance_flags occupy bits 21+ (SetAnimVar var 0x10e;
   Fugue `longGlide = flags >> 21 & 1`); the boot mob record already uses `eye_flags`.
5. `src/net/appearance.rs:appearance` — write `-1.0` for any negative layer. Evidence:
   ServerSendAppearanceMsg clamps layer < 0 to -1.0.
6. `src/net/appearance.rs:AppearanceVars` and the three builders in `wire.rs` — drop `alpha` from
   mask bit 0x1; put alpha in `color[3]` (RGB defaults to white), read it with `number_any` so 0
   counts, emit bit 0x40 when the RGBA is not `ff ff ff ff`. Evidence: GetBuiltinVar reads alpha
   as the colour word's top byte; mask 0x40 is sent when the word is not all ones; bit 0x1 is the
   byte at +0x52 (var 0xb4); Fugue draws alpha from `colorA` only.
7. `src/net/wire.rs:color_any` — parse with `runtime::colors::parse` (make `mod colors`
   `pub(crate)` or re-export `parse`) so names, `#rgb` and `#rgba` work. Evidence: MakeProto and
   SetAnimVar convert any colour string to RGB.
8. `src/net/wire.rs:transform_any` — read the atom's `transform` var (an object), then
   `number_any(vm, matrix, "a".."f")`, defaulting each cell to the identity value; drop the
   `hud_number` nonzero filter. Evidence: the components live on the `/matrix` datum
   (`builtins.rs:matrix_components`); bit 0x20 carries six floats.
9. `src/net/appearance.rs:AppearanceVars::write` — `if self.tile_mover { w.u32le(1); }`.
   Evidence: the serializer writes the second flag word with Put4c; Fugue `varWidth(0x4000) == 4`;
   SetAnimVar moves appearance_flags bit 11 into that word's bit 0.
10. `src/net/appearance.rs:AppearanceVars` — add `icon_wz: Option<[i16; 2]>`, mask 0x8000,
    written last as two u16 when either is nonzero; fill from `icon_w`/`icon_z`. Evidence:
    serializer bit 0x8000 (two u16 at +0x5c/+0x5e = vars 0x161/0x162); Fugue width 4.
11. `src/net/appearance.rs:AppearanceVars` — add `luminosity: Option<u8>`, mask 0x2, one byte
    when nonzero. Evidence: serializer bit 0x2 is the byte MakeProto fills from var 0x2e.
12. `src/runtime/state.rs:is_visual_field` — add `transform`, `opacity`, `density`,
    `mouse_opacity`, `maptext`, `maptext_width`, `maptext_height`, `maptext_x`, `maptext_y`,
    `suffix`, `text`, `luminosity`, `mouse_over_pointer`, `mouse_drag_pointer`,
    `mouse_drop_pointer`, `icon_w`, `icon_z`, `vis_flags`, `infra_luminosity`, `screen_loc`.
    Evidence: all are appearance fields in MakeProtoObjAppearance/SetAnimVar.
13. `src/main.rs:client_view_diameter` — numeric `client.view` n becomes `2n+1` on both axes.
    Evidence: DM ref client.view ("a view depth of 5 corresponds to 11x11").
14. `src/net/wire.rs:worldstate_body_at_with_eye` + `EyeState` — carry the client's
    `pixel_x/pixel_y/pixel_w/pixel_z` and write them in the sub-0x10 pair (x, y) and the sub-0x20
    quad (x, y, w, z) instead of zeros. Evidence: Fugue `model/world.cpp` 0x0007 handler reads
    viewOrigin and screenOffset as client.pixel_*.
15. (after a probe) `src/net/appearance.rs:appearance` — verb ids as u16 when the DMB is not
    large-id. Evidence: Put2or4c width follows a global; Fugue reads u16 ids. Unsettled.

## Open questions

- Does DD leave atoms with invisibility > see_invisible, or outside light and see_in_dark, out of
  a client's map send, or does it send them and let DS hide them? Two live clients with different
  see_invisible on one map.
- Which var is mask bit 0x1 (var id 0xb4, probably infra_luminosity)?
- Movement-animation encoding (bits 14-15 plus 0x400, var 0xa5) and the dir-valid bit (0x200):
  when does DD set them? A capture of a SLIDE_STEPS obj and a directional obj.
- Does a mid-session change of sight, see_invisible or client.pixel_x send a `0x0007` vision
  block, and how does sight above 0xff split between flag 0x20 and sub-bit 0x4?
- Verb id width in a small-id DMB's `0x0026`.
- Read-back of `color` (`"red"` vs `"#ff0000"`) and the alpha/colour interplay for
  `"#rrggbbaa"`; clamp of luminosity and alpha on plain var writes.
- Default view clamping at the world edge without EDGE_PERSPECTIVE, and SIDE_MAP camera extras.
