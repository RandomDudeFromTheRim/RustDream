# Fix queue after the parity push (2026-11-22)

Open items found after the parity push merged: two live observations on served TG, two
independent branch reviews, and source re-verification of the fixers that relied on dd.exe
probes. Each item names its evidence. Before fixing, read the decompiled function for the
rule, then confirm with one probe (`docs/FAITHFULNESS.md`). Items that say "probe" were
written when only the annotated subset of byond-re existed; every function now has
decompiled C in `ghidra/raw/`, so read it first.

## Live, served TG (top priority)
Seen by the user on 2026-11-22 with a stock DreamSeeker on rustyond serving TG's Runtime
Station (`build_tg.py LOW_MEMORY`, main at 92e1cc7):
- Fixed: the map is no longer washed out white (filters are sent).
- Fixed in code (fix/screen-overlays): the own mob and screen objects (the character-setup
  preview included) send their overlay and underlay lists, members first; the live layers
  fixture matches dd.exe. Not yet seen live as a TG human (the lobby renders).
- Lighting does nothing: everything is fully lit. Likely the same cause: TG's lighting runs
  through plane masters and render relays, screen objects built from overlays.
- Walking past the received view range leaves a patch of darkness instead of new map: the
  client's map cache is re-armed only by a view resync, not as the eye moves.
- Walls don't block line of sight, although wall turfs should send the opacity bit (class
  word since the contributor merge). Check what the wall records carry on the wire against
  dd.exe on the same world, and the eye/vision block.

## Test flakes
- `byondapi` T45 (a worker thread's blocking `Byond_ThreadSync`, read after `th_wait`) failed once in a full suite run on 2026-11-22 and passed in every run alone and in the next full run. The failing value wasn't kept. If it recurs, keep `results.tsv` and check how the server thread services blocking ThreadSync calls while the world is busy.

## Client UI messages review (Sonnet reviewer, a91d10a)
1. SECURITY: ftp()/run()/<< file read any host path (absolute, ..). DD runs a path-safety check (MakeFtpToClientMsg -> ServerCheckPathSafety) and sends nothing on failure. Probe what dd.exe accepts; reject paths resolving outside base_dir. execute.rs queue_file_send, builtins.rs file_bytes.
2. Sound number conversions wrap; DD saturates: s1 to [-127,127], s2 to [-32767,32767] (repeat, priority, channel, numeric environment). execute.rs sound_fields to_s1.
3. /sound.params list must use list2params (& separated, URL-encoded), not winset_params.
4. target << file (non-sound) misses `;window=<urlencoded control>` from output(file,"win").
5. Sound atom block 0x400 dropped when client lacks a record; DD always writes it. Check expected id; at least document.
6. wait: null/0/"" -> 0 else 1 (vs truthy). Low.
7. Missing: sound with string/file()/icon file not sent; ftp/run of icon/savefile; key() 0x00a; OutputSoundOld 0x006; client.SoundQuery 0x00fd; verb-arg resolve for `in view()`/`in world` args.
9. 0x009f file offer layout unverified -> live test.
10. Tests missing for the above.

## Opcode re-verification (Sonnet source-reader) — confirm each with a probe first
1. < > <= >= don't dispatch operator overloads (0x39-0x3c), then 0x17d.
2. <=> only tries operator<=>; DD derives from < > pairs and ~= pair; string compare function unknown; null counts as 0.
3. ~= / ~! no overload lookup (0x140/0x141 then 0x17d).
4. ^= no type mismatch; alist target replaced by number.
5. `x in block(a,b)` always false (kind 6); kind 19 pops 7; `5 in 5` may be true.
6. := lacks built-in in-place copy for vector/pixloc targets.
7. ispath(list()) may be 1 (tag 0x28 ambiguity); istype with non-type 2nd arg.
8. statpanel 0xa1 discards name/value; 0xa2 flag always false (stat-panel branch may have changed this — recheck after merge).
9. vector ** 2 / ** -1 errors; DD has a vector routine.
10. unary minus on text/list/matrix gives a number; DD: matrix handler, bad object crash, overload lookup.
11. vector compound assignment with numbers unverified.
12. ++/-- on text/list/datum coerces to number.
13. for-in-world snapshots tables; deleted objects still yielded; for(x in 5) zero loops.
14. PushEval after ++/--/:=.
15. json_decode flags dropped.
16. call() of external-lib value: "call_ext() must be used for external calls"; 0x117 non-text library: "call_ext() must have a library name".
17. typesof(instance) skipped.
18. isloc existence-only in DD.

## World/map re-verification
- step_away / walk_away max 0 -> world-derived value (probably world.view+1?), rustyond hardcodes 5. Probe with world.view = 7.
- Most world/map helpers were implemented from probes; read their source (view family first, `vision.rs` line of sight and lighting).

## Left open by the contributor merge (2026-11-22)
- Tag lookup walks every object (`client.rs` `locate_by_tag`), for `locate(tag)` and now also for a Topic href's `[tag]` or `src=[tag]`. The engine keeps an index: a two-way tree keyed by the interned tag string, updated by SetTag on every tag write by an atom, datum or client (an empty tag unregisters it) and on deletion. Which object wins when two share a tag is not read yet (the tree insert, FUN_10229c50).
- A bare `src=tag` in a Topic href (no brackets) gives a null hsrc on the engine (LocateTextRef needs a `]`); not probed.
- `animate()` of filter vars reaches clients as the end state; the engine sends an interpolated animate frame (SetSrc_Animate).
- Verb definitions (`0x0011`) go out at login for `/verb/` procs, categorised or 0x20-flagged procs and compiled class verbs lists; the engine sends them lazily for any proc in a sent appearance's verbs (ServerSendAppearanceMsg -> ServerSendVerbMsg).
- No dd.exe byte capture of filter records yet; HUD/screen objects keep their pixel offsets in their appearance (unchecked against the source).
- No live TG Topic href check; the engine-level path is checked by `tests/live/topic_ref.py`.
- A damaged savefile whose first use is a read (savefileedge T19) is read-only on both engines when no backup exists. When `<name>_bad_000.sav`/`.txt` already exist, dd.exe recovers it (backs it up under the next free number) and later writes succeed, while rustyond stays read-only. Read the engine's recovery condition (`savefile_vm.rs` `resolve_damage`).

## 0x0026 appearance record review (Sonnet reviewer, 11158cf as merged in a91d10a) — 7 blocking
1. Boot map records (wire.rs put_visual) send template tails; visual_key ignores tail vars -> atoms differing only in plane/colour/pixel_x share an appid. Build boot records via fill_live_record + live_record_body; key by encoded body.
3. live_word: luminosity bits 3-5 never set (DD writes both payload and word bits, clamp 0..7; negative -> 0xffffffff in second flag word).
4. live_word / map_appearance_body: visible bit 0x4 not cleared when invisibility > 0 (HUD path does it). Ghosts etc.
5. hud_number drops explicit 0 (plane/pixel/glide/blend fall back to class default). Use number_any; fix materialisation.
6. Mouse pointer slots never filled from mouse_over/drag/drop_pointer; Pointer::Number(2) must encode [2, ff ff 00 00].
7. Maptext default pinned to template 32x32; set template maptext_size [0,0], pass world icon size.
8. Word bits not derived: gender 6-7, animate_movement 14-15 + 0x400, 0x100 (mouse_drop_zone?), compiled mouse-proc bits on map atoms; appearance_flags must replace bits 21-31, not OR.
9. alpha vs colour-with-alpha precedence: store colour word like DD (last write wins).
10. Colour matrix edge cases (1-entry list, existing matrix, MatrixToColor).
11. clamp_i8/i16 limits ±127/±32767; plane wraps (FloatTos4c then short).
12. Verb dedup by name id, not proc id; drop the capture-based reversal.
13. Overlay/underlay bodies thin: share one filler with atoms. Atom records now share one builder (`atom_record_body`); appearance values still have their own filler, missing maptext, luminosity, glide_size, filters and icon_w/z.
14. Tests: dd.exe wire capture of a non-trivial tail (colour, alpha, matrix, transform, plane, pixel_w, luminosity, invisibility).

## Types/lifecycle re-verification (source: Atom_WriteBuiltinVar 13921, Mob_WriteVar 14892, World_WriteBuiltinVar 15242, Client_WriteVar 14460, Mob_AssignKey 36278 in interp/functions.c)
1. Numeric coercions on built-in var writes missing (state.rs coerce_atom_var): s8 luminosity/infra_luminosity/invisibility; u8 alpha/blend_mode; s16 pixel_x/y/z/w, maptext_x/y, icon_w/z; s32 plane; u16 maptext_width/height, appearance_flags; mouse_opacity mod 4; animate_movement packed; step_size abs; layer via Value2Num (non-number -> 0). Var ids are inferred: dump the string-table prefix (dmb_check.py) to confirm names first.
2. render_source/render_target text-only (non-text -> null).
3. turf/area/mob/datum/image/client `type`/`verbs` write error text (datum. vs atom.) unverified.
4. mob.sight: low 16 bits unsigned and clears see_infrared bit; see_in_dark/see_invisible u8; see_infrared bit.
5. Mob_AssignKey: mob that already has a client getting another player's ckey -> kick old client, Logout this mob, Logout new player's old mob, Login this mob. client.rs assign_mob_key handles only the unattached case.
6. Smaller: client.Center() missing; client.dir only single-bit 1-8; client.fps/tick_lag quantised (0 = world rate); world.tick_lag/fps quantised to 0.01; world.time write sets the clock (fixer's probe said it does not — recheck); world.mob type-only; world.name/status text-only; tag non-text clears; turf/area pixloc write error; obj/mob pixloc/x/y/z writes ignored; area contents = / -=; alist len 0.5; density "" / list() truthiness (empty string false).
7. Client booleans 0x57/0x64/0x6e/0x8f/0xcd -> 0/1; strings 0x7f/0x80 text-only.

## Text/list/math re-verification (most built-ins have no decompiled body; JoinText/Find/Params2List/List2Params do)
1. \a / \an with gender PLURAL -> "some" (and atom `article` var); rustyond looks only at name. (Memory-based; probe.)
2. list2params with a list value -> key=v1&key=v2; null items no '='.
3. copytext / trim read string_of without tag check -> garbage for list/datum args.
4. log(NaN) must error.
5. prob(<=0 or >=100) must still draw from the RNG (seeded streams desync).
6. pick(list) draws in f32; check precision.
7. text2ascii byte form returns code point; DD likely the byte.
8. nonspantext with non-text needle -> treat as "".
9. legacy 0xC2/0xC3 sin/cos plain (pre-516 only).
10-12. matrix_rotation / tan2 / round(a,b) ulp precision.
13. json_decode default flags 2 (comments allowed) and flags ignored.
14. rand(L,H)/rand(H) on raw floats, not truncated.
15. roll("d6") -> rustyond 0.
16. params2list no-'=' key: null vs "".
17. num2text(-0).
18. text2num without radix on "0x1A", "1e3", "inf", " 5".
19. List.Find uses ValuesEquiv at dmb >= 0x201.
20. ckey(non-text) converts to string first.
21. jointext explicit null Start/End -> 0.
22. splittext null delimiter, include as u16.
23. replacetext regex on non-text haystack.
