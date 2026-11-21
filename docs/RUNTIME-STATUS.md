# RUNTIME STATUS — 2026-11-21

## START HERE (current state, 2026-11-21)

The [Voidcrew Mothgen triage](audit/VOIDCREW-MOTHGEN-2026-11-21.md) records
the live rendering observations and separates confirmed runtime gaps
from game and environment issues. Direct file output now creates missing
parent directories, verified against DD 516.1667. The differential suite
on `mothgentake2` is 1289 pass, zero fail and 40 N/A. The fast-profile
Rust suite is 84/84.

The hidden DreamSeeker layer fixture now matches DD across the entire map
region. Map and player appearances carry their planes at login, movable
records carry pixel offsets, and the login burst preserves the live player's
appearance. The Voidcrew headless check still reached the 3,000-tick MC
deadline and reproduced preview-icon runtimes during Early Assets.

**Update 2026-11-21 (review pass over `mofferslopfactory`, merged to main):** a review of
the collaborators' branch found VM, network, state and tooling bugs; they are fixed on
`fix/mofferslop-review` together with the branch itself. Highlights:
- VM: `%%=`, `refcount()` (now walks reachable references; TG's GC check holds),
  every `matrix()` form and post-multiplied transforms, savefile slot leaking into later
  `<<`, `shell()` gated by `-trusted`/`-safe`/`-ultrasafe` (default safe, like dd.exe),
  step/walk speed opcodes, pixel `bounds()`, real `filter()` objects, typepath var access,
  `del()` running `Del()` and deleting datums, text2file/file2text CRLF translation,
  built-in datum `type`/`vars`, rectangular `world.view` and `icon_size`, and
  `map_format` (TG now reads SIDE_MAP; it read TOPDOWN before).
- Network: no per-call world copies, all inview frames sent (not just 255 movables),
  per-table refs, client input limited to refs the connection holds, per-client self
  records, one appearance-id allocator, gated deltas. Worlds without a `/client` type
  get a built-in client; `/mob/Login`'s default placement follows dd.exe (map-order
  scan with `Move()`, only for mobs with a client).
- State: the map journal is off unless serving and indexed (it was quadratic during a
  headless boot), DMI export covers every state, direction keys go through
  `/client/North..` and `/client/Move`, shrinking `maxx`/`maxy` deletes the cut turfs.
- Live client: `tests/live` drives a stock DreamSeeker; on rustyond it now matches dd.exe
  (map, player placement, boxes, a wandering NPC, arrow-key movement, the `Where` verb).
  TG served to DreamSeeker shows the lobby, HUD, statpanel tabs and tgui chat; the Status
  tab stays on "Loading…".

Results on the merged branch: differential suite (fresh oracles)
`checks=1324 PASS=1284 FAIL=0 N-A=40` (38 both-error rows, 2 controlflow DRIVER rows);
`cargo test --release` 84/84; OpenDream corpus 327 (from 317, no regressions); icon and
resource harnesses pass; headless TG boot reaches MC init at tick 609 in about 80 s,
where the collaborators' original branch tip was still before MC at the 400 s wall limit.

Known gaps left: `shell()` still blocks the whole VM; `walk*` never moves; `del(list)` is a
no-op; `refcount` misses outer operand stacks and, on large worlds, counts heap
references from a snapshot up to 20 walk-times old (real reference counting would make it
exact and O(1)); matrix `Interpolate` on sheared and flipped
matrices differs from dd.exe; DD's mob ref numbering and some appearance flag bits differ
on the wire (nothing visible); rustyond logs clients in as `Guest`.

**Update 2026-11-21 (live client work):** `--force-weird-route` now parks the
`/datum/weird_route` launch until `/datum/controller/master/Initialize` has returned.
Previously a login during MC boot tried to place the forced human before `SSmapping` had
z levels and crashed on a null z level. The parked client/mob pair is drained from
`launch_pending_routes()` once `vm.master_completed` is set; production logins still come
from the wire, and `--local-force-login` remains a diagnostic-only synthetic login. The
deferred path was validated with `--auto --listen 127.0.0.1:25567 --force-weird-route
--local-force-login --ticks --boot-audit`: `SSmapping.z_list len=4` followed by
`[force] launched weird_route object=1032605`, with no z-level crash.

Mouse hover is now implemented: c2s `0x0002` subtype `0x08` is parsed as a `MouseCommand`,
and `dispatch_mouse` keeps per-connection `HoverState` so an unchanged target produces
`MouseMove`, a changed target produces `MouseExited` on the old atom followed by
`MouseEntered` on the new one, and a null "over" clears the state after `MouseExited`.
Client overrides are called when present; otherwise the atom proc is invoked directly.
`tests/probes_diff/initialfield` (3/3 against dd.exe) covers `initial()` on scalar and
list fields, including initializer-mutated lists; `cargo test --release` is green with the
new `hover_input_layout` parser test. Live DreamSeeker validation is deliberately held
until the boot memory curve is acceptable.

**Performance triage (no-login `--ticks`, Voidcrew DMB):** the apparent re-entry of
`SSmapping.Initialize` was ruled out with frame-chain tracing: the suspended chain resumes
at the correct PCs and `preloadTemplates` is entered once. The RSS/field/list growth comes
from the real one-time MC boot work — `CreateAtoms` (`/atom/New`, signals, components),
lighting setup, icon smoothing and `SSair.setup_allturfs` — spread over ~1,350 ticks. A
10-minute run reached `objects=901323 fields=8449587 lists=3255517`, RSS 2,593.7 MiB and
366 CPU seconds. A 15-minute run finished with RSS 3,049 MiB, 546 CPU seconds and
`objects=1042895 fields=10129708 lists=4600550 items=25192996` at tick 2171: growth
continues through persistent subsystem work (`wardrobe/fire`, `master/Loop`) rather than
plateauing, so DreamSeeker restart remains on hold. The live profile also showed that
`mutable_appearance` (218k), `/turf/open/space/basic` (149k), lighting objects/corners
(159k) and matrices (53k) dominate the retained object counts. No source fix has been
applied to mask this growth.

The built-in type probe is now 23/23: `t5` (`icon2base64()` via `savefile.ExportText()`)
matches dd.exe after emitting BYOND's canonical base64 DMI wrapper, and `t21` now raises
the same bare-typepath `Join()` runtime error as dd.exe. The harness also normalizes
BYOND null to the empty string it produces in a text file, so the recorded result matches.

Bare typepath reads of list-valued class vars now use the DMB list-prototype id as an
empty non-list sentinel. Instances still get their real lists, while `initial()` and
`T.var` reproduce dd.exe's empty render, `length() == 0`, non-list/non-null identity,
and runtime errors on indexing and list procs. See `defaults2`, `defaults3`,
`defaults4`, `typepathvars`, `livesem`, `argcast`, and `argcast2`.

`shell()` now implements opcodes `0x98` (direct process start; null when the executable
cannot start) and `0xd9` (the no-argument permission probe). `shellop` is 4/4 against
dd.exe, and `instancelists` is 5/5 for real per-instance list defaults.

Full differential suite after these changes: `checks=1137 PASS=1097 FAIL=0 N-A=39 OTHER=1`.
The `OTHER` is the compile-only `assethash` probe. `cargo test --release` is green at
68/68, including the DMB tail-layout and shared appid allocator regressions.

The wire scene is now long-lived: the VM records `MapMutation`s for atom
creation/deletion, movement and visual changes, and `flush_map_mutations` applies
them as targeted deltas instead of replacing the world with a post-MC VM rescan.
`WorldResized` rebases the existing map cache in place when TG expands
`world.maxx/maxy/maxz`, preserving published appids and invalidating client view
bounds; it does not take a fresh VM snapshot. The deltas are stock-shaped:
`0x0026` plus `0x00f1` for turf/area visuals, `0x0008` for object add/remove, and
compact `0x0008`/`0x0007`/`0x006a` for a teleport. All six minimal `mapupd_*`
DMBs match stock post-login frames byte-for-byte in fresh DreamSeeker captures.

Post-login appearance ids now come from one high-water allocator shared by screen
atoms and map deltas. A minimal collision world that previously sent HUD appid `8`
and dynamic turfs `6,8,9` now matches stock with HUD `8` and turfs `9,10,11`;
unchanged HUD bodies stay cached across ticks so their ids do not churn. The same
capture exposed a shifted DMB defaults tail that made `0x00c8` advertise a `768x0`
tile size and crash DreamSeeker; `world_defaults` now searches a short backward
window for the plausible `[tile_w, tile_h, map_format]` triple, and the repaired
capture sends stock's `20 00 20 00 00 00`. TG wire validation is authorized and
resuming.

`tools/fullserver/` now provides a repeatable headless DD-vs-rustyond comparison on the
same DMB, with normalized `file:line + message template` error sites, process cadence,
and TG log harvesting. `normalize_errors.py` also parses TG `RUNTIME: runtime error:`
reports, `Runtime in ...` reports, and rustyond `[crash] ... %//%["file",line]` reports;
every site now carries a cause, owner, and next action, with grouped results in
`root_causes.tsv`; ambiguous sites with no DD oracle are owned by `needs oracle`,
not rustyond. `compare_fullserver.ps1 -NormalizeOnly -ExtraRustLog ... -ExtraDdLog ...`
re-analyzes existing logs without starting engines. DD still crashes in
`navmap_pathfinder.dll` before MC, so the oracle covers subsystem init; the wire lane
remains a manual, optional follow-up.

Association maps now have dedicated empty, one-entry, two-entry and tree states
instead of allocating a `BTreeMap` node for every signal/component table. Object
fields use the same idea: up to four are inline in `ObjSlot`, then they spill to a
sorted vector. The compact association storage alone measured 2,455.9 MiB at
600 seconds, down from 2,587.9 MiB in the earlier 600-second run; the combined
field+association build finished at **2,396.4 MiB and 370.3 CPU seconds** over
the same 600 seconds. Growth is slower but still not flat, so DreamSeeker remains
on hold.

## START HERE (archived state, 2026-11-19)

**Goal:** /tg/station running on this runtime, with stock DreamSeeker connecting. The
runtime must be **64-bit**; 32-bit builds are ruled out.

### Where it stands

A clean 300 s /tg/station boot initializes the whole map and logs **`MC initialized at tick
127` (195 s)**, with **16,956 runtime errors at 1,015 distinct sites** (silent-fallback sweep,
after `0f8edf2`). Distinct sites went up on purpose: gaps that used to return null now report.
The differential suite is at 349/352 (three N/A: two `controlflow` DRIVER rows and `strings`
T17, where dd.exe itself errors).
The OpenDream corpus is at 303/467.

**Update 2026-11-19 (after the mob-type and list-storage merges):** MC at tick 132 (182 s),
**11,828 errors at 271 sites**; every subsystem initializes cleanly. Fresh-oracle suite
**326/329** (three N/A, no failures), OpenDream corpus 308. The boot catalogue is
`docs/audit/TG-BOOT-CATALOGUE-2026-11-19.md`.

**Update 2026-11-19 (pure-function opcode batch, `fix/pure-opcodes`):** SpliceText, then Sign,
FloatMod, Sin2/Cos2/Tan2, Text2NumRadix, SpanText/SpanTextChar, Sha1, Rgba, RgbEx,
Gradient/GradientIndex and ValuesProduct/Dot/CutUnder/CutOver. Boot: MC at tick 132 (180 s),
**4,099 errors at 234 sites**; the remaining unimplemented opcodes are Flick 0x5C (1,688),
Index 0xB0 (140), Viewers 0xE5 (25), 0x105 (7), RefCount 0x178 (3), Shell 0x98 (1). Suite
(reused oracles) 899/924 with 0 failures and 25 N/A (the three known, plus 22 dd.exe runtime-
error cases that rustyond matches), OpenDream corpus 317 (from 308, no regressions). Two gaps
found on the way and left open: `text2file` doesn't add dd.exe's trailing CRLF, and
`json_encode` prints floats at full precision instead of 6 significant figures. Test oracles are now generated locally,
never committed (`AGENTS.md`). The old 344-check count included 24 duplicated `nullcall`
lines from a hand-made oracle. The two `textmath` "failures" came from an oracle recorded
under a Cyrillic Windows code page.

### Live client login (uncommitted, 2026-11-18)

Stock DreamSeeker now gets a real per-connection `/client` object from the unmodified
tgstation DMB. The runtime seeds only BYOND-supplied connection metadata (`key`, `ckey`,
`connection`, `address`, `computer_id`, `byond_version`, `byond_build`) and the built-in
empty `verbs`/`screen` lists, then runs the DMB's `/client/New`. TG's own procs create GLOB,
preferences, tgui and persistent-client state; no objects or fields are faked for them.

- `world.mob` is read from the DMB's mobtype index at `map_add_end` (`848` in this DMB),
  which maps to `/mob/dead/new_player`. `mobtypes[0]` is not the default login mob.
- Built-in `/client/New`/`/client/Login` behind `..()` create the mob, bind
  `client.mob`/`mob.client`, call `/mob/Login`, and are driven by the same suspension and
  `ResumeAction::PushSetFlag` machinery as DM procs.
- Opcode `0x118` (`winexists`) shares the `0x00a9` query path with `winget` (`0x10d`) and
  routes through the bound VM `/client` object, so pauses resume and answers are not
  broadcast to other connections.
- Live check: `/client/New` starts, the built-in creates `/mob/dead/new_player` (class
  `48710`) and calls its `Login`, `init_verbs()` no longer fails with `Cannot execute
  null.Copy()`, and the captured TG login fixtures still populate the lobby/chat UI.
  DreamSeeker keeps sending topic/input traffic after the winget/winexist pause.
- The full TG boot completes and `SSstatpanels.fire()` populates `global_data`. Captured
  client traffic now reaches the DMB's `/client/Topic` on the wire path: `statbrowser`
  and `browseroutput` messages arrive as real c2s `0x0081` topics, and the stock tgui
  procs emit `statbrowser:update` with `init_verbs`, `add_verb_list` and `update_stat`
  payloads. The old `ready`-topic output fixture is now opt-in via
  `RUSTYOND_TOPIC_FIXTURE` and is off by default.
- Faster verification DMB: `C:\SS13Dev\tgstation\tgstation.dmb`, rebuilt with the DM
  `ABSOLUTE_MINIMUM`/`LOWMEMORYMODE` build defines, boots straight to the network listener.
  Replaying the captured DreamSeeker login against it reached `/client/Topic` eight times
  (including `statbrowser`, `browseroutput`, `tgui_say` and a `src=[0x...]` topic) with no
  retries, and the stock tgui emitted `init_verbs`, `add_verb_list` and `update_stat` with
  `global_data` from the minimal runtime station.
- Network poll fix: frames buffered before a peer's EOF are now parsed and answered before
  the connection is removed, and queued replies are flushed on that final poll. Previously
  a client that timed out while the VM was busy had its handshake silently discarded.
- Live check: clicking **Fix chat** reaches the DMB's `/client/verb/fix_tgui_panel`, and
  `tg_alert` now opens the modal. The remaining `Cannot read null.client` in
  `/datum/browser/open` was caused by `IS_CLIENT_OR_MOCK(user)`: the compiler emits
  `IsType(user, val(tag=0x3B,data=0))`, the built-in `/client` type path, which the VM
  treated as a generic non-null check. `IsType`, `IsPath`, `IsSubPath`, built-in
  `istype`/`ispath` and value rendering now recognize tag `0x3B` and resolve it through
  the object's real class ancestry, so `/datum/browser/New` converts the client to its
  bound mob as in BYOND.
  The modal's browse/winget traffic is targeted at the owning client only.
- Login is generated from the DMB, RSC, skin and VM state; there is no captured-session
  replay. The `0x003b` config body, `0x00ef` skin id, `0x008d` `client.script` and the
  map/appearance/verb bursts are all derived at boot. `0x0011` frames are built from this
  DMB's verb metadata and dispatch by proc id, and the generated `0x0026` appearance
  records include those verb ids. `/client/verb/who` and `/client/verb/ooc` both dispatch
  from the stat panel with the bound `/client` as `src` and the spawned mob as `usr`.
- Generated clients use display key `Guest` and lowercase ckey `guest`; the lowercase ckey
  is required by TG's `is_banned_from()`/`warn_execute()` path. Without it, OOC opened an SQL
  error popup instead of posting chat.
- `world.timeofday` now returns real deciseconds since midnight. TG's `REALTIMEOFDAY` macro
  depends on it, so a constant zero left `retrieve_ban_cache()` spinning forever in its
  `stoplag(2)` wait loop; OOC reached line 30 and never produced output. With this fixed,
  `/client/verb/ooc` runs to line 99 and emits `chat/message` containing the typed text.
- `file2list` is deliberately **not** a runtime builtin: it is DMB proc 28
  (`/world/proc/file2list`), which uses `File2Text` plus `splittext`. TG's config loading was
  verified to populate `/datum/config_entry/flag/emojis` (`config_entry_value=1`) through
  that DMB proc.
- Dynamic `browse_rsc` now sends an incremental `0x000e` declaration before `0x00fe`
  (`src/net/server.rs`). Without it the Vote panel was a white rectangle; with it the
  Vote menu opens. Resource bundle offers match stock: name `"resources"`, params
  `"##action=load_rsc"`, kind `10`, trailing `[01 u8][compressed_size u32]`, with
  `RES_CHUNK = 512 * 1024`.
- `locate()` (opcode `0x5b`) now resolves tag-backed refs such as `[mob_2540]`, not just
  `[0x...]`. TG's `REF()` emits those tags because mobs set
  `tag = "mob_[next_mob_id++]"` with `DF_USE_TAG`. This fixed weakref resolution:
  `verb_callback/InvokeAsync` now reaches `on_act_message` → `SSvote.ui_act` →
  `initiate_vote` → `can_vote_start` instead of returning on a null weakref.
- Vote Restart's admin check now works. `vote.dm:430` tests
  `forced = !!GLOB.admin_datums[voter.ckey]`; `voter` is the player's mob. The runtime
  used to seed only `client.key`/`client.ckey` at connection, leaving `mob.ckey` null
  while the admin datum was correctly keyed by `guest`. `src/runtime/state.rs` now
  implements BYOND's linked identity vars: writing either `mob.key` or `mob.ckey`
  sets both (`ckey` is canonicalized with `ckey()`), non-text and empty values clear
  both, comparison is canonical, and a duplicate key clears the other mob's identity.
  The built-in login (`src/runtime/client.rs`) seeds the pair from the client, so
  `forced` is `1` and `initiate_vote` starts the Restart vote. Verified live: stat
  panel, `who`, OOC and Vote Restart all work. Oracle coverage:
  `tests/probes_diff/keyckey` (8/8 against dd.exe).
- The same linkage is now used for player transfers: writing `mob.client`,
  `client.mob`, or either identity var detaches and reattaches the whole link
  (clearing the old mob, running `Logout()`/`Login()`, reconnect lookup and the kick
  path). The earlier gap where only the written field changed is fixed, covering
  TG's `PossessByPlayer` / `new_mob.key = key` paths.
- `GLOB.vars` still diverges from dd.exe: `GLOB.vars["admin_datums"]` reads back empty
  and writes do not reach the live global, while dd.exe aliases `.vars` to the live
  storage. Normal `GLOB.admin_datums` field access is correct and is what the admin and
  vote code uses; this is tracked as a separate fidelity bug.
- Remaining Vote/round-end gap: after a successful Restart vote, TG sets
  `SSticker.force_ending` and eventually calls `/world/Reboot()`, which is still a
  stub, so the round-end/reboot path can leave the world in an ending state. Full DM
  ticks every 100 ms on this large DMB can also make verb responses take seconds.
- Interactive `input()`/`alert()` now park the calling proc instead of returning a
  default. VM opcode `0x018` handles `alert()`, `0x0c1`/`0x0c6` handle `input()`/
  `inputColor()`, and `0x0ba` raises DD's `empty prompt list` error for an empty
  `in` list sentinel (tag `0x22`). `PromptWait` stores the prompt id and the original
  DM list values; `PromptValue::{Text,Num,Null,ListIndex}` resumes the call chain.
  Layouts were derived from local Fugue (`model/prompt.{h,cpp}`, `net/input.cpp`)
  and this DMB's disassembly; no captured stock prompt frames were available.
- The wire layer sends s2c `0x0092` alerts (`[id u32][message\0][title\0][count u16]
  [button\0]*3`) and s2c `0x0062` inputs (`[title\0][default\0][message\0][mask u32]
  [filter u8][filterKind u8][id u32]`). It parses c2s `0x0092`/`0x0062` answers, plus
  the in-list expansion/resolution exchange `0x0064` → `0x003f` → `0x0063` →
  `0x0039` → `0x0062`. Stock choice text (`escapeChoiceText`, spaces to `-`, trailing
  space) is used to map the client's echoed choice back to the registered DM value;
  a resolved `(kind, value)` becomes `PromptValue::ListIndex`. The `0x0063` resolver
  must not re-escape the client's already-transformed `listPickText` (that returned
  a null value); it now compares the request directly against `input_choice_text`
  of each shown choice. Prompts are targeted at the owning `/client` connection and
  cleaned up when answered. Six prompt regression tests cover frame layouts,
  escaping, reply parsing and the already-escaped resolve invariant
  (`cargo test --release`: 41 passed).
- Verified live with a scripted stock-protocol client through the wire relay:
  "Set Admin Notice" (`0x0062` text answer) appended the notice in the admin log
  and showed `prompt-probe-notice` in chat; "Reboot World" completed the full
  `0x0064 → 0x003f → 0x0063 → 0x0039 → 0x0062` list exchange, resolved
  "Regular Restart" to DM kind `0x6` / value `0x352a`, and printed
  `Rebooting World in 1 second. Initiated by Guest.`
- Stock-DD packet comparison exposed why stock DreamSeeker never invoked these
  verbs: their `0x0011` definitions were byte-identical to stock, but the client
  appearance `0x0026` record only carried the 53 verbs from the DMB's static
  `/client` default list, missing proc ids `28744` (`Reboot World`) and `28756`
  (`Set Admin Notice`). The snapshot is built once at startup, so TG's runtime
  `add_verb(client, ...)` calls never reached it.
- Faithful dynamic verb support: TG's `add_verb`/`remove_verb` are DMB procs
  (`code/__HELPERS/verbs.dm`) that mutate `client.verbs` with `+=`/`-=`. The VM
  tracks each client's private `verbs` list id at creation
  (`init_client_builtin_fields`) and flags it dirty from `dm_add_inplace` /
  `dm_sub_inplace` (and `list.Add`/`Remove`). After login, verb/Topic dispatch and
  each tick, `flush_verb_updates` rebuilds the client appearance from the live
  `verbs` list, sends a fresh `0x0026` with a new appid and a `0x0038` clientbind
  to rebind the desktop — the same pair stock DD emits per verb mutation. Verb
  ids are deduplicated because TG re-adds verbs on reboot. The temporary 452-verb
  union fallback was removed: the initial appearance carries the 53 static verbs,
  then the runtime update raises it to 308 (309 after reboot), matching stock's
  permission-filtered behavior. Scripted prompt probe still passes end-to-end.

Review fixes after `254d193`, each checked against dd.exe in `tests/probes_diff/loginvm`:

- `findtext_char`/`findtextEx_char` honour a `/regex` needle again. The plain-text `_char`
  branch added with the login work ran first and returned 0 for every regex.
- `verbs` is per instance. The class default is one shared list, so `A.verbs += X` used to
  change every instance of the type; an atom now gets its own copy the first time its
  `verbs` is read (`ensure_overlay_list`).
- `locate("[tag]")` resolves the `tag` field ids once per call instead of once per object.
  With 20k objects and 300k strings one call took about 2.6 s; it is now a plain scan of
  the object table. It is still linear in objects, so a tag index is the next step if
  weakref resolution shows up in profiles.

Known and not fixed: negative `Start`/`End` and the `findlasttext` range rules are wrong in
both the byte and `_char` forms, `locate("tag")` without brackets returns null, and
`world.timeofday` only advances in whole seconds (dd.exe is finer than a decisecond).

Still pending: preference default writes, `getviewsize`, `/sound` construction, asset
cache and `0x7` in `/client/verb/wiki`. Movement remains deferred because TG uses a
custom input system.

Top error sites now (from `--error-sites`):

| Count | Site | Notes |
|---:|---|---|
| 3,397 | `Cannot read null.name`, `cmp.dm:34` `cmp_name_asc` | sort comparator gets a null; find who builds the list |
| 2,810 | `unimplemented opcode 0x15F` SpliceText | Fixed 2026-11-19 (0x15F and 0x160 `splicetext_char`, probe `splicetext`). The boot after it: 0 SpliceText, 0 `Invalid sprite_name ""`, `paintable_decals.dm:67` down from 418 to 126; 6,262 errors at 250 sites, from 11,828 at 271 |
| 1,626 | `unimplemented opcode 0x5C` Flick | `vent_pump.dm:213/222` |
| 617 | `unimplemented opcode 0x186` Sign | Fixed 2026-11-19 (probe `mathops`) |
| 473 | `list index out of bounds`, `_movespeed_modifier.dm:89` | compare with dd.exe |
| 471 | `Incorrect target type provided to /datum/point_of_interest/New` | |
| 406 | `[rustyond] unimplemented built-in proc /list/RemoveAll()` | Fixed; 0 after implementing DM `RemoveAll` semantics |
| 204 | `Cannot execute null.Translate()`, `light_overlay.dm:69` | `atom.transform` is null: no matrix support |
| 140+126 | `[rustyond] new on unsupported type value` `/savefile`, `/sound` | |

### Silent-fallback sweep (plan step 1, done)

Every case was checked against dd.exe; the probes are in `tests/probes_diff/{nullcall,
arith,fallbacks,assocpos}`.

- **Calls.** `a.f()` and implicit `f()` (compiled as `src.f()`) on null, a number or text
  raise `Cannot execute null.f().`. A name no class proc, verb or built-in answers raises
  `undefined proc or verb /type/f().
` (the newline is dd.exe's). `call(obj, "name")()`
  used to return null without calling anything; it now dispatches. Verbs (`/type/verb/x`)
  resolve as methods. `call("/proc/nosuch")()` raises `bad proc`.
- **`[rustyond]` diagnostics** (`Vm::diagnose`, `errors.rs`): reported and counted like
  runtime errors but don't unwind. They mark places where dd.exe does something rustyond
  doesn't: an unimplemented built-in proc (table in `dispatch.rs`, including behind
  `..()`), `new` of an unsupported type value, a call on a value kind rustyond can't
  dispatch on, an unresolved `call()` path.
- **Operators** (`src/runtime/arith.rs`): dd.exe's operand-type rules for `+ - * / % ** & | ^
  << >> < > <= >=` over {num, null, text, datum, list, type}, from a 504-cell probe. This
  covers `type mismatch`, `Undefined operation` and `Division by zero`, list `& | ^`
  (previously 0), text comparison (previously numeric), and `a < obj` returning `a`.
  `/matrix`, `/icon` and classes with `operator` procs are excluded.
- **Writes.** `null.x = v` raises `Cannot modify null.x.`. It used to **write src.x**.
- **Lists.** `Copy/Cut/Splice/Insert/Swap` bounds are dd.exe's; `Insert` returns the index
  after the inserted item. Positional edits work on lists whose keys came from `L[k] = v`.
  `for(k in L)` no longer repeats a key that is both an item and an assoc key.
- **Built-in values.** `world.params` is a list. `verbs` is a list like `overlays`. Indexing
  null or a number raises `cannot read from list`.
- **Procs.** `sqrt(-1)`, `pick(list())`, `new null`, `jointext(null)` and `json_decode`
  errors raise. `pick(x)` with one non-list argument returns `x` (it was `rand(1, x)`).
  `min/max` keep the value, compare text as text, and return null for none.
  `upper/lowertext` pass non-text through. `replacetext` on non-text is null.
  `ascii2text` (0xDC) is implemented.
- **Shadowed opcode arms.** The live `time2text` (0xC0) ignored its format; the
  format-aware arm was dead code. It now uses the 2000-01-01 epoch and local time, as
  dd.exe does. Dead duplicates of 0x35, 0x131 and 0xF8�0xFB were removed.

Found but not fixed:

- `/matrix` is a stub: `MatrixNew` ignores its arguments, `transform` is null and the
  matrix procs are missing (step 5).
- Vector procs, `generator()`, `/savefile`, `/sound` and `world.GetConfig` are
  unimplemented. The diagnostics name each one. `/list/RemoveAll` is now implemented
  with DM's flattening and removed-item count semantics.
- `world.realtime` isn't implemented (`time2text(0)` means "now", which hides it).
- dd.exe's `text2file` writes CRLF and appends a trailing newline; rustyond writes LF.
- Oracles are generated by the harnesses on every run (`tests/byond.ps1` checks the BYOND
  install); see `AGENTS.md`. The missing `check_byond_data.ps1` dependency is gone.

### Plan for the next session, in order of leverage

1. **Diff error sites against dd.exe on the same dmb.** dd.exe can boot tg. Capture its
   boot-time runtime errors (the runtime log, or `world.log`) and compare sites. A site that
   only rustyond hits is a rustyond bug by definition. Measure progress with MC init tick,
   subsystems initialized and fired, and distinct sites, not the raw error count, which
   rises whenever more code runs.
2. **Batch the missing opcodes** that the boot hits: Flick 0x5C, Index 0xB0, Viewers 0xE5,
   0x105, RefCount 0x178, Shell 0x98. `docs/audit/REFRESH-2026-11-17.md` lists every
   unimplemented opcode with tg usage counts. Then the `[rustyond]` diagnostics, most
   frequent first.
3. **Matrices**: `transform` defaults, `MatrixNew` arguments, matrix procs and operators.
4. **Use tg's own unit tests** (`UNIT_TESTS` build) as a second oracle once the boot is
   quieter.
5. **The OpenDream corpus backlog.** About 165 verified failures, grouped by payoff in
   `docs/audit/OPENDREAM-CORPUS-2026-11-17.md`: alist and list proc edges, `initial()`,
   text procs with negative indexes, vectors.

### Known open items

- **`plane`/`alpha` class overrides in large-ID dmbs are not located.** In tg's dmb they
  are in neither the override lists nor `var_list`. In a small world with a 178-entry var
  table, they sit in the override list under ids past the table: alpha 241, color 242,
  blend_mode 254, plane 269, pixel_z 218, pixel_w 279, filters 284, render_source 297,
  render_target 298, vis_flags 299, icon_w 353, icon_z 354. Whether those ids are offsets
  from the table size (alpha = +63) is unverified: check with a world that has a different
  table size. rustyond still drops them. Other built-ins (`pixel_x`, `layer`,
  `invisibility`, `appearance_flags`, `maptext_*`, ...) never appeared in the list at all. A large-ID probe needs header
  `rhs >= 516`; 70k strings plus `alist()` only gave `rhs=468`. Find what raises it, then
  diff one construct at a time as for dir/density.
- **`class_type_tag` still classifies by path prefix** (`/atom/movable` was patched in).
  It should come from the inheritance chain.
- **Turf/obj/mob `contents` is a snapshot**, so `+=`/`-=` through it don't move atoms. Area
  contents is live.
- **Obj refs print `[0x29…`**; dd.exe prints `[0x20…`.
- **`world.movement_mode`** reads null instead of 0. **`world.icon_size`** isn't read for
  slide results (32 is hard-coded).
- **Client/world built-ins behind `..()`**: `/client/New`/`/client/Login` → `mob.Login`
  are implemented and used by the live login path. `/client/Topic`, `/client/Move`,
  `/world/Reboot`, ... still return null. The login wire fixtures are retained until real
  `/client/Topic` dispatch replaces them.
- **`/exception`** has `name`, `file`, `line` and `desc`, but `caller`/`callee` aren't
  implemented.
- **`--disasm`** stops decoding a proc at its first `switch`, `for-in` or `in` operand.
- **Numeric HTML entities**: dd.exe decodes them through the Windows ANSI code page;
  rustyond assumes Windows-1252, so `textmath` differs on other code pages.
- **byondapi** (`byond:` call_ext) is not implemented; dreamluau has no 64-bit build.
- **Boot speed:** 197 s to the MC. Profile before it becomes the bottleneck.

### Environment

- /tg/station checkout: `C:\Users\viher\Documents\GitHub\SS13\tgstation`. Build with
  `dm.exe -DCBT tgstation.dme` (or `BUILD.cmd`). Always use `CBT`, or 144 `MAP_SWITCH` uses
  compile to map-editor values. `tgstation.dme` defines `DEBUG`, so the dmb has line info.
  The checkout has some modified `.dmi` files that predate this work; leave them alone.
- 64-bit rust_g: `rust_g64.dll` + `.pdb` (7.0.0) next to tgstation's `rust_g.dll`.
- OpenDream checkout (MIT, corpus source): `C:\Users\viher\Documents\GitHub\SS13\OpenDream`.
- Reverse-engineering workspace: `C:\Users\viher\Documents\GitHub\SS13\byond-re`
  (local-only; clean-room rules in its README: notes describe behaviour, never code).
  Decompilation is paused; resume from `ghidra/annotated/PROGRESS.md`.

### Commands

```
# boot test, from the tgstation folder (300 s wall limit, grouped error sites at the end)
..\rustyond\target\release\byond-dmb.exe tgstation.dmb --auto --boot --until-mc 3000 --quiet --boot-wall-limit 300 --error-sites

# differential suite, from rustyond (fresh dd.exe oracles; -ReuseOracle reuses this machine's last ones)
powershell -NoProfile -ExecutionPolicy Bypass -File tests/probes_diff/run_diff.ps1

# OpenDream corpus (~1 min); -k <substring> for a subset
python tests/opendream/run_od.py -j 8
```

- **`--error-sites`** prints `ERROR-SITE {json}` lines, most frequent first: message, file,
  line, count, first tick, a sample report in dd.exe's format, and the call chain with
  per-frame lines. They print at run end and also when a guard stops the run.
- **Runtime errors print in dd.exe's format** (`source file`, `usr`, `src`, `src.loc`,
  `call stack`). The full report prints once per site; repeats print two lines.
- **Debug environment variables:** `DM_DEBUG_PARENT=1` logs `..()` calls that find no DM
  parent and no built-in. `DM_DEBUG_CALLEXT=1` logs `call_ext` calls. `RUST_BACKTRACE=1`
  gives rust_g panic backtraces.
- **The diff suite's output is gitignored** (oracles, dd/compile logs, `ours_log.txt`,
  `results.tsv`), so a run leaves the working tree clean.

### Workflow that works

1. Pick a site from `--error-sites` and read its call chain and source line.
   Then read the DM reference entry for every built-in involved
   (`python tools/scripts/dmref.py /list/proc/Insert`). It documents most quirks, and it
   would have caught the `Insert` and `alist`-order bugs on sight. Other local sources
   (OpenDream, crate sources) are listed in `docs/MATERIALS.md`.
2. Reduce it to a probe and run it under both engines: `dd.exe <probe>.dmb -trusted`,
   grepping `world.log` lines, against `byond-dmb.exe <probe>.dmb --auto --boot --quiet`.
3. If the probe agrees but tg still fails, add temporary `world.log` lines to tg tagged
   `// RUSTYOND-DEBUG`, rebuild with `-DCBT`, boot, then remove them
   (`grep -rn RUSTYOND-DEBUG code` must be empty) and rebuild clean.
4. For dmb-format questions, diff two dmbs that differ in exactly one construct.
5. Fix, then rerun the probe, both suites and the boot. Record the result here and commit.

Line endings: `src/format/layout.rs` and `src/runtime/builtins.rs` are CRLF; the rest are
LF. Preserve them when scripting edits.

---

## History: 2026-11-17 → 2026-11-18

| Commit | Change | Boot result (300 s) |
|---|---|---|
| `ead96e3` | baseline after the split | 1,025 errors, no MC |
| `4651ba7` | real native libraries for `call_ext` (`src/runtime/native.rs`) | 785 |
| `10b63f3` | `world.system_type` | ~800 |
| `4afd7c1` | `istype(x, /list)` fix (rust_g GAGS panics) | 751 |
| `b4e861e` | real `try`/`catch`/`throw`; list index bounds; OpenDream harness; audit refresh | 742, stuck in `_GetInverseTypeList` |
| `c81d50b` | `T::parent_type` / `T::type` (`initial()` of built-in type vars) | **MC at tick 151**; 179k errors |
| `9522309` | built-in movement procs behind `..()` (`movement.rs`); `step()` calls `Move` | MC at tick 135; 178k |
| `6a2ccfe` | dd.exe-format error reports, file/line tracking, `--error-sites` (`errors.rs`) | 177k at 49 sites |
| `3ee95e3` | class `dir`/`density`/`opacity` read from the right entry bytes; `mutable_appearance` + `appearance` (`appearance.rs`) | 44 sites, MC at tick 151 |
| `a6eaed5` | `for(x in world)`; `/atom/movable` subtypes are objs; atom `contents`; `values_sum` | **whole map initializes**; MC at tick 112; 18,646 errors at 878 sites |
| (this commit) | silent-fallback sweep: call/operator/write/list errors as dd.exe raises them, `[rustyond]` diagnostics, `world.params`, `time2text` | MC at tick 127; 16,956 errors at 1,015 sites |

Error counts aren't comparable across rows: each step lets more code run.

## Post-split baseline (rustyond, 2026-11-17)

The runtime now lives in the `rustyond` repository with the crate at the root, and includes
the handoff's `src/net/` layer. Sections below this one describe the byond500 state at
`632bac7`, before the handoff, and their paths use the old `runtime-modular/` layout.

| Check | Result |
|---|---|
| `cargo build --release` | ok, 71 warnings |
| `cargo test --release` | 27 passed (all in `net/`) |
| Differential suite, handoff build (`3b722fe`) | **5 PASS / 232.** Regression: the handoff's `src/format/layout.rs` primary parser fails on small map-less worlds ("LAYOUT failed"). The fallback layout finds a truncated string table (438 vs 671 strings on `math`), so procs print as `#439` instead of `/proc/t1`, and the harness reports `OURS_NOPROC`. |
| Differential suite after the layout fix | **227 PASS**, 2 FAIL (`textmath html_cases`, `html_entity_limits`: numeric HTML entities decode to a different encoding than DD), 2 DRIVER, 1 ORACLE_ERR. This is identical to the pre-handoff archive binary. |
| /tg/station headless boot (`-DCBT` build of 516.1667, `--until-mc 3000`, 300 s wall limit) | MC not reached within 300 s; 1,025 runtime errors. Top: `null.appearance` 338, DMI metadata 223 (rust_g not loaded), `null.icon` 133, call depth exceeded 72 (`grant_language`), blank 72 (greyscale), instruction budget 46 (`_GetInverseTypeList`), `null.layer` 40. Unchanged by the layout fix. |
| Same suite, archive binary (`byond500/runtime-modular/target/release`, built before the handoff) | 227 PASS, 2 FAIL (`textmath html_cases`, `html_entity_limits`), 2 DRIVER (`controlflow TR1`, `TR3`), 1 ORACLE_ERR (`strings T17`). This shows the harness and oracle data moved intact. |
| Fixed during the split | `3b722fe`: panic at `main.rs:1167` when only the fallback layout parses (it crashed every probe with exit code 101). |

**Next:** load the real rust_g instead of the five hand-written `call_ext` functions, then
the /tg/station boot errors above (see the roadmap in the project notes).

---

Active runtime: `runtime-modular/` in this repo (`byond500`).
Runtime commit at time of writing: **`632bac7`** (docs commit follows it).
Binary: `runtime-modular/target/release/byond-dmb.exe`.

This file supersedes the Sol-era status entries in `docs/STATUS.md` for *current* state.
`docs/STATUS.md` remains the detailed history up to the handover.

## Verification snapshot

| Check | Result | Evidence |
|---|---|---|
| Differential suite | **232 checks — PASS=229, FAIL=0, N/A=3** | `audit/probes_diff/results.tsv` |
| Upstream tgstation boot (`C:\Users\moffer\Documents\tgstation-master\tgstation.dmb`) | **clean**: Genesis handled by global init, world loaded, `/world/New ok`, `Master.Initialize`, **0 runtime errors / 0 CRASH / 0 unimplemented opcodes** | `logs/upstream-boot14.*` (2-tick serve; 66,445 proc calls) |
| Voidcrew production (`G:\Voidcrew-mothgen\tgstation.dmb`) | **300 ticks completed**, 183.5 s, peak private **2,572 MiB**, memory guard not tripped | `logs/voidcrew-regress2.*` |
| Voidcrew known errors | 26,768 runtime errors; 31 CRASH; **458 unimplemented opcodes** (`0x15f` 308, `0xb0` 140, `0x178` 8, `0xb8` 2); icon pixel-data 16,087; `null.gases` 1,121; decal-incompat 3,655 (unchanged) | same log |
| Voidcrew logging categories | 0 category errors | same log |

## What was fixed in this phase (latest → oldest)

- **`632bac7` — BYOND list-add/null semantics** (general, not log-specific):
  `dm_add` rewritten to the DD oracle table (`null + list(x)` copies, `null + "x"`/`null + 5`
  pass through, `num/text + list` = null, `list + null` appends null, `+` creates a new list,
  `+=` mutates), and `Add` opcode routed through `dm_add` instead of its own inline list path.
  Also list interpolation renders `/list` (was `type40`).
  **This fixed the upstream log-category cascade: 63 → 0 errors.**
- **`ed96aa5` — stripped hot-path debug traces** (`std::env::var` per proc call was hurting serve).
- **`6565cec` — Genesis static-init guard + BYOND semantics:**
  - `genesis_seen` guard: the dmb's global initializer already calls `world/Genesis`
    (tg has `code/genesis_call.dme` static hook); do not call it again. Removed duplicate
    Tracy/Debugger init, missing config entries, logger cascade.
  - empty-text truthiness (`Vm::truthy`): `""` is false in BYOND.
  - `null.len` = 0, but other member reads on null are runtime errors.
  - assoc numeric indexing: literal `list("a"=3)` returns the **key** on `[1]`, `alist(...)`
    returns null; `length()`/`len` count assoc entries; `in` checks keys.
  - imported Claude archive material + networking symbol map (`audit/claude-archive/`).
- **`1a3c517` — earlier batch:**
  - rust-g `call_ext` file shim: `file_read/file_write/file_append/file_exists`, `fcopy/fdel/frename`,
    parent-dir creation, file-tag path handling.
  - `time2text`: BYOND epoch = deciseconds since 2000-01-01, tz in hours, `0` = now,
    formats `YYYY/YY/MM/DD/hh/mm/ss/Month/MMM/DDD`, default local format.
  - Batch-1 opcodes: `IsNaN`, `Rgb`, `RollStr` + numeric `Roll`, `NullAnimate`, `Num2TextSigFigs`.
  - `NewAlist` + assoc `len`/`length` fixes.
  - vector values (`NewVector`, `.x/.y/.z/.size`, arithmetic/indexing/istype/render/JSON).
  - `JsonEncodeFlags` (BYOND pretty format: tabs, `": "`, trailing space after commas).
  - `CallSelf` / `CallSelfArgs` (named-arg self recursion).

Earlier work (imported from the Sol handover + this repo's pre-existing commits): spatial
semantics, `locate` container scoping, `.vars` proxy lists, regex, icons/images batch,
map import, fire/scheduler fixes, etc. See `docs/STATUS.md`.

## Known gaps / open problems

1. **Batch-2 opcodes (biggest measurable error source):**
   `0x15f SpliceText` (308 in 300-tick Voidcrew run), `0xb0 Index` (140), `0x178 RefCount` (8),
   `0xb8 Params2List` (2). Plus `0x113 Rgba` if hit. These account for the entire remaining
   unimplemented-opcode count.
2. **Native extension coverage:** only a few `rust_g` functions are shimmed. `rustg_read_toml_file`
   still crashes (`gen_voice_packs` global init on Voidcrew); other `rustg_*`/`call_ext`
   functions may be missing. Generic native-extension ABI is deliberately deferred to Sol.
3. **Icon/GAGS/DMI gaps:** `/icon/New` "expected an icon with pixel data" ×16k on Voidcrew
   (greyscale `GetColoredIconByType`), DMI metadata read errors, GAGS config misses. Known
   image-appearance backlog; needs its own probe set.
4. **Voidcrew `Cannot read null.gases` ×1,121** (`/datum/gas_mixture/proc/has_gas`) — appeared
   after list-add fix (more subsystems now run); triage whether it is BYOND-correct unmasking or
   a remaining runtime bug.
5. **Upstream long-serve validation:** current clean result is a **2-tick** serve; `subsystem_Init=0`
   at tick 2 is a timing artifact (DD was still loading navmap at 150 s). Need a longer upstream
   run and DD phase comparison before claiming full subsystem init.
6. **Voidcrew ship placement blocker (parked):** `/obj/modular_map_root` markers never reach
   `Initialize`/`load_map`; `wait_for_upgrade_modules` waits until timeout. This is still the
   production-round blocker. See `docs/STATUS.md` history and TODO.
7. **Memory/performance:** 2.6 GiB peak for 300 ticks (64-bit allowed; growth is bounded but
   large per-z-plane). Deferred until behavior is clean.
8. **Networking:** not started. See `docs/NETWORKING.md`.

## Where the evidence lives

- Raw runs: `logs/` — latest `voidcrew-regress2.*`, `upstream-boot14.*`; older baselines
  `voidcrew-regress.*`, `upstream-boot5..13.*`, boot-progress/guard logs.
- Oracle probes: `probe/` (micro-probes) and `audit/probes_diff/` (suite packs + cached DD results).
- Claude archive map/symbols: `audit/claude-archive/INDEX.md`, `RUNTIME-NOTES.md`.
- Todo/next: `docs/TODO-BYOND500.md`.
