# Runtime status (START HERE)

## First measured Rust optimization pass, 2026-11-23

`c75be39` replaces boxed field iterators with a concrete borrowed iterator.
`3252f0f` pre-indexes immutable method paths, eliminating repeated path-string
allocation during named dispatch while preserving inheritance and namespace
precedence. The index borrows table strings and does not grow on misses.

Three alternating release runs: inherited named calls median 0.982553 s to
0.429364 s (2.29x); mixed-field heap walking 0.167584 s to 0.115405 s
(31.1% less time). These are targeted fixture gains, not a measured whole-game
speedup. No scheduling, refcount cache age or game subsystem work was changed.

Release regression: 237 Rust tests pass; differential checks=2306 PASS=2255
FAIL=0 N-A=51. Five new live-DD checks cover field references and named dispatch.
A watched full Voidcrew release boot reaches MC at tick 4809 in 69.798 s,
with two runtime-error lines. This single run is a regression check, not a
controlled station-wide speedup measurement. The server remains stopped.
[Measurements and implementation](audit/RUST-PERFORMANCE-CHANGES-2026-11-23.md)
records the runs; [remaining candidates](audit/RUST-PERFORMANCE-SCOUT-2026-11-23.md)
include lighting-list membership, repeated view construction and continuation
copies. Replaying the same full-station actions is required to measure the
round improvement.

## Game-over colour and default-turf context menus, 2026-11-23

`dfbb1e4` fixes the wire publisher ignoring explicit null colours and reviving
a parent's tint. FNF figure/button children clear a black fullscreen parent
with color=null; the saved capture confirms their creation and screen membership.
The expanded hidden-client fixture differed at 5,941 pixels before the fix,
then matched DD in all three 160,000-pixel images. Full FNF death replay remains
the check for any additional game-specific issue.

`dc57c7c` publishes the default turf's verbs instead of an empty list. A native
context-menu comparison initially omitted Floor under rustyond while DD listed
it; the fixed menus match pixel-for-pixel. The extra catcher entry reported in
TG was not reproduced in this focused fixture, so its complete game path is
not claimed verified. The reusable hidden-desktop check is
tests/live/check_context_menu.ps1 -Build release.

Release regression: 235 Rust tests pass; differential checks=2301 PASS=2250
FAIL=0 N-A=51. [Evidence and scope](audit/GAMEOVER-CONTEXT-2026-11-23.md)
separates the confirmed bugs from remaining full-game verification.

## Captured round stalls and lighting list cost, 2026-11-23

Merged more-parity `623bc8d` via `5a4ac73`: ordered HUD reconciliation now
advances its cursor over appended UI entries. This is separate from keyed
client.screen insertion (`66fabcc`); both fixes remain. The release hidden
visualgraph comparison matches DD in all three 160,000-pixel images.

The sampled profiler is implemented (`e71452f`); see [PROFILER.md](PROFILER.md).
Two flushed playtest captures measured VM drain slices up to 4.157 s / 1.460 s,
with networking poll gaps up to 4.166 s / 1.477 s. Lighting is prominent; the
second window also shows atmos and projectile work. Weird Route continued
from reservation into factory construction, with repeated resumes/yields; it
did not finish before shutdown. A lost continuation is not established.

The association-insertion experiment `f5f6c5e` was withdrawn in `e458783`: args
alias writes can invalidate its assumed tree/vector invariant. A fresh DD
check additionally exposes existing unsupported association indexing on args;
the failing reproducer is retained under tests/probes_pending/argsassoc.

The retained optimization batches large ordinary-list subtraction, matching
last-occurrence removal per RHS entry and preserving order, duplicates, aliases
and association cleanup. Five new checks match live DD. A 30,000-element
release benchmark median fell from 0.270674 s to 0.055453 s (4.9x for that
workload). Actual ship-lighting/FNF improvement needs replay; this is not a
measured whole-game speedup. Latest more-parity `495b3e0` is also merged; it
extends keyed client.screen membership to direct assignment.

Final release validation: 235 Rust tests pass; differential checks=2301
PASS=2250 FAIL=0 N-A=51. The incoming merge removes one obsolete unit test.
All three post-merge hidden-client visualgraph images match DD.
The watched full Voidcrew release boot reaches MC at tick 4558 in 86.150 s
(two runtime-error lines); this is a regression check, not a round speedup
measurement. The server is stopped and saved capture/log artifacts remain
local. [Evidence and remaining work](audit/LIVE-LIGHTING-2026-11-23.md) records
stage timing limits and the benchmark. Next: repeat ship-lighting/Weird Route
captures, attribute remaining lighting/atmos/GC costs, then diagnose FNF player
animation, death buttons and projectile wire timing separately.

## More-parity and live-round investigation, 2026-11-23

Merged experiments/more-parity through `c46cc3b`, including transform copying,
copy-on-read, client.vars and ordered HUD diffing. Fixed a further client.screen
insertion discrepancy: repeated +=/Add keeps one keyed screen entry in DD;
our old ordinary-list append left stale entries after removal. The expanded
visualgraph fixture now matches DD in three release client images, including
repeated adds and removal. Raw name captures match four cases. Also repaired
SQLite's raw marker-string round trip without aliasing real Unicode text.

Release verification: 235 Rust tests pass; differential checks=2292 PASS=2241
FAIL=0 N-A=51. All testing/performance validation uses release from the user's
latest instruction onward. The imported live client.vars case matches DD.

[Round findings and diagnostic workflow](audit/MORE-PARITY-2026-11-23.md) records
the actual 2000-tick playing profile and its limits: weakref.resolve/locate is
the strongest measured engine-side lead, not a demonstrated diagnosis of FNF
input lag. A cache experiment measured within noise and was discarded. Live
command/stage timing is opt-in via RUSTYOND_SERVE_TIMING=1. A separate user-owned
chat is implementing a Spark-style profiler and game-flow diagnostics.

Player-only FNF animation, portrait motion, death buttons/black body, Weird
Route teleport, tile targeting and walls remain open pending focused replay.
Do not treat the log's absence of an FNF exception as proof those paths work.

## Live visual follow-up, 2026-11-22

Preserved the stopped session in `logs/voidcrew-live-2026-11-22-postmerge`.
Appearance names now preserve raw article bytes; interning no longer aliases
real Unicode replacement characters to malformed UTF-8 strings. Hidden DD and
Rust wire captures match all four name cases. Nullspace visual children are
published recursively, using screen/self identities and retaining shared
children. Explicit `icon = null` no longer resurrects a class icon in these
records. The visualgraph fixture matches DD in all three 160,000-pixel images,
including nested/shared parts, own mob in a screen holder, timed screen
creation, and card movement into a container. Rust tests: 234 passed.

Full game FNF/death-button behavior, titanium smoothing and input latency
remain unresolved. The simple card retraction passes; the reported PDA hand
visual still needs the actual game path checked. Native vcphys failed to load
in the retained session, which explicitly disabled limb physics. No claim of
full FNF or Weird Route parity follows from this fixture.

## Merged source review, 2026-11-22

Main `4f28f48` and experiments/new `1ef515d` are merged on mothgentake2;
runtime review baseline `6f52b51`. Two source readers inspected actual
byond-re engine functions against that baseline. Their
[review and evidence](audit/VOIDCREW-MERGED-REVIEW-2026-11-22.md) identifies
sound construction, animated-filter continuations, and screen-holder/self-mob
`vis_contents` publication. The sound fix `6e8d29e` executes the shipped
`/sound/New`, reuses file-cache identities, and declares mapped sound resources
before playback messages. Soundargs is 13/13 vs live DD. Direct assignment of
text to `.file` remains text, as in DD; it is not normalized during output.
Filter interpolation/continuations and screen publication remain open.
Historical FNF/Weird Route symptoms and actual audio need live game replay.

Fast/release builds pass; 231 Rust tests pass. Differential: 2,272 checks,
2,221 PASS, zero FAIL, 51 N/A. Hidden-client layers and runtimeicon fixtures
match DD for initial/moved/returned map images (six images, 160,000 pixels each).
Before the sound fix, the watched release boot reaches MC at tick 3,565 in
92.21 seconds. The layers fixture was also rerun after the sound fix and
still matches DD. These focused
fixtures do not establish whole-cutscene parity. The loopbudget T3 harness
now polls bounded completion before comparing the unchanged oracle result.

Post-fix watched release boot reaches MC at tick 4,487 in 82.079 seconds
(`logs/voidcrew-sound-fix-boot`, generated locally). The watcher reports two
runtime error lines; that is not the total of game `SERVE-ERR` reports. Timing
and tick differences between these two runs are not a performance benchmark.

## FNF and Overanimated review, 2026-11-22

Merged main through `968507d` (new notes and oracle probes). The
[FNF runtime audit](audit/VOIDCREW-FNF-2026-11-22.md) covers the 304 rendered
reports at 25 sites from the retained live stdout. Corrected matrix/list
arithmetic, null `list2params`, invalid movable locations, image identity
transforms and zero-sleep ordering with DD probes. The pose test includes a
three-segment update and matrix composition. These are semantic fixes; a full
live Overanimated/FNF movement replay remains required.

Final validation: differential checks=2,198 PASS=2,147 FAIL=0 N-A=51; 209 Rust
tests pass. The release reaches MC at tick 4,428 after 85.28 seconds. The boot
audit records 15 errors at ten distinct messages through MC plus four ticks,
including the known profiling, font, TTS, metadata and game-validation sites.
It contains no rig-chain matrix, signal-index, invalid-location Exit or pickup
transform failures. This window is shorter than the user's played session.

## Local login, Spawn and right-click verbs, 2026-11-22

Merged experiments/general `f3f086b` for popup-menu verb discovery and tagged
atom arguments. Rust tests pass 209/209. The differential suite reports 2,184
checks, 2,133 passes, zero failures and 51 N/A, including the new `pathlist`
oracle regression. Ordinary list instances were incorrectly accepted by IsPath,
causing Voidcrew's fancy type-list builder to wrap its complete list as one
type. Only the reserved `/list` type value now counts as a path. Direct execution
of the production helper yields 26,550 entries including `ITEM/fnf_microphone`
mapped to `/obj/item/fnf_microphone`. `--exec-list` records returned list keys,
values and their tags for this diagnostic.

Local test configuration in `G:/Voidcrew-mothgen/config/config.txt` comments out
`GUEST_BAN`; `ENABLE_LOCALHOST_RANK` was already enabled. This external checkout
change is not part of the RustDream commit. A hidden stock DreamSeeker connects
as a Guest and shows the lobby with Admin, Debug and Mapping tabs. Authenticated
BYOND account identity remains future work. The runtime's guest ban gate continues
to obey the game's configuration.
The final release passed the watched Voidcrew boot, reaching MC at tick 4,877
in 78.57 seconds (about 1.92 GiB RSS, two structured runtime error sites).

## Voidcrew boot and movement fixes, 2026-11-22

The i686 Rust target is installed. The Byondapi fixture now builds both oracle
(32-bit DD) and runtime (64-bit Rustyond) DLLs and passes all 45 checks. Full
differential validation after the dispatch fix reports 2,183 checks, 2,132 passes,
zero failures, 51 N/A and no skipped fixtures. All 207 Rust tests pass.

Proc lookup now chooses the latest same-type definition across the `/proc/name`
and `/name` spellings and preserves its predecessor for `..()`. The new
`dispatchlatest` oracle probe returns `last:first` in both engines. This corrects
Voidcrew's overridden mapping path. The release reached MC at tick 3,760 in
87.35 seconds with about 1,911 MiB RSS and a 255x255x2 world. The diagnostic run
used `--until-mc 300000 --boot-wall-limit 300 --boot-max-rss-mib 4096`.
The initial tick budget also expired while waiting for native asynchronous TTS
HTTP completion. Native HTTP uses wall time, whereas this headless driver advances
simulated ticks as quickly as it can. The boot watcher now honors explicit tick
limits and fails a run that exits without MC completion.

Map snapshots use the live appearance encoder and deduplicate complete bodies.
The initial player burst retains the connection's live mob appearance. Movable
in-view records carry their pixel offsets, and blend modes include class defaults.
The hidden-client layer fixture includes multiply blending and viewport scrolling;
its map rectangle matches DD exactly at login, after moving six tiles right, and
after returning (160,000 pixels per image). Full Voidcrew lighting is still awaiting
an interactive comparison. MC completion does not imply error-free boot; the raw
boot logs retain 35 captured VM errors, with two structured error sites. These
include the absent TTS service, missing font asset, icon-preview errors, and
remaining runtime semantics requiring separate reductions.

## Integration on mothgentake2, 2026-11-22

Integrated main `3162af5` through experiments/general `d6b54f0` (87 main
commits and seven additional commits). The newer appearance and visibility
systems replace the earlier local implementations. Local regex, file-output,
transform-reset and visibility probes remain. Integration fixes preserve nested
file output, scalar/null transform reset, visibility through `.vars`, and null
aliases after deleting a visibility-list owner. Missing native-procedure errors
use Windows system text on Windows; numeric locale handling is unchanged.

Verification on this machine: fast and release builds pass, 207 Rust tests pass,
and the differential suite reports 2,138 checks, 2,086 passes, zero failures,
51 N/A and one skipped fixture. Byondapi is skipped because its oracle library
requires the missing `i686-pc-windows-msvc` Rust target. Prior branch results
below describe their original verification environments.

The integrated release's watched Voidcrew-Mothgen boot reached the 3,000-tick
limit before MC completed (about 21 seconds, 1,183 MiB RSS). It reported zero
error-site rows but captured 35 VM errors, including null icon-method calls.
This run does not establish successful Voidcrew boot parity.

The hidden `client_new.py --build fast --seq` validation could not establish
client connections. The test was stopped and its servers were closed. Live
client validation remains unresolved on this machine.

rustyond runs compiled BYOND 516 worlds (`.dmb` + `.rsc`) headless and serves them to stock
DreamSeeker. The target is /tg/station at parity with DreamDaemon (`dd.exe`). The runtime is
64-bit only. This file describes the current state; git log has the history.

- How to build, test and work here: `AGENTS.md`.
- Tools and debug switches: `docs/DEBUGGING.md`.
- Probe recipe, CLI flags and traps: `docs/TESTING.md`.
- Network layer: `docs/NETWORK-PROTOCOL.md` (wire grammar), `docs/NETWORK-TODO.md` (what is
  verified, open gaps).
- Reference sources on this machine: `docs/MATERIALS.md`.

## Verified results

Measured on 2026-11-22 at the commit that last rewrote this file. Re-measure, and update
this table, when a change moves any of them.

| Check | Result |
|---|---|
| `cargo build --release` | 0 warnings |
| `cargo test --release` | 216 passed (fix/runtime-icons, 2026-11-22) |
| Differential suite (`run_diff.ps1`) | `checks=2252 PASS=2200 FAIL=1 N-A=51` (fresh oracles, 2026-11-22, integrate/visuals). The FAIL is the pre-existing `worldstate sleep_order`. N/A is 49 rows where dd.exe and rustyond both raise a runtime error, plus the two `controlflow` DRIVER rows |
| OpenDream corpus (`run_od.py`) | `PASS=441` of 509 tests run (25 differ, 42 that dm.exe rejects, 1 with no oracle); another 166 are skipped by their OpenDream flags |
| /tg/station headless boot (`watch_boot.py`, release) | MC initialized at tick 596 after 102 s on a shared machine; 0 runtime error lines; RSS about 3.1 GiB at MC init. The tick count follows wall time: TG's `CHECK_TICK` sleeps once `world.tick_usage` (wall time since the tick began) passes its limit, so a slower or busier run uses more ticks |
| Live client (`tests/live`) | 2026-11-22, after merging the VM and network halves. Stock DreamSeeker on rustyond shows what it shows on dd.exe: map, player placement, boxes, arrow-key movement, the `Where` verb (screenshots identical to dd.exe's). Two clients on one server, the second through `tests/live/key_relay.py` so it has its own guest key (every local DreamSeeker sends the same machine digest, and a second connection with one key ends the first, as on dd.exe): each sees the other and its movement. `client_new.py` and `client_new.py --seq` match dd.exe. Served TG with two clients (second through the relay): lobby, HUD buttons, Status tab (map, shift time, manifest), tgui chat with ping, on both; 0 runtime error lines. `check_layers.ps1` (planes, offsets, opacity, a journaled filter, a screen object moved after login) and `check_layers.ps1 -Fixture runtimeicon` (TG-style `ICON_MULTIPLY` leg overlays from boot and from login, objs given a blended icon after login directly and through `vars`) match dd.exe at every map pixel (integrate/visuals) |

## What works

- **VM.** The bytecode interpreter covers the opcodes /tg/station's boot reaches; runtime
  errors are reported in dd.exe's format, with call stacks. `[rustyond]` diagnostics mark
  places where rustyond knows it differs from dd.exe (an unimplemented built-in, `new` of
  an unsupported type value). They are counted like errors but don't unwind.
- **Built-ins** checked against dd.exe by the suite: lists and alists, text and regex,
  math, `matrix()` and the matrix procs, `filter()` objects, savefiles on disk in
  dd.exe's `.sav` format (files either engine writes load in the other; `cd`, `dir`,
  `eof`, `<<`/`>>`, objects through `Write()`/`Read()`, `ExportText`/`ImportText`;
  `docs/savefile-format.md`), `/sound` datums, `refcount()`, `shell()` (gated by
  `-trusted`/`-safe`/`-ultrasafe`, default safe as in dd.exe), `text2file`/`file2text`
  with dd.exe's CRLF translation, `world.realtime`/`timeofday`, `step*()` through `Move()`,
  `locate()` by ref and by tag, `initial()`, engine built-in var defaults, `/database`
  and `/database/query` (SQLite; probe `dbsqlite`, OpenDream `Database/*`).
- **Native libraries.** `call_ext` loads real 64-bit libraries (`rust_g64.dll` for TG;
  `src/runtime/native.rs`). Byondapi (`call_ext(lib, "byond:fn")`, `"byond,await:fn"`)
  passes values, and all 54 `Byond_*`/`ByondValue_*` exports of 516.1667 are served from
  a generated `byondcore.dll` (`src/runtime/byondapi.rs`), with dd.exe's error texts,
  temporary/persistent references, other-thread calls and `Byond_ThreadSync`, checked
  against dd.exe with one test library built for both (`tests/probes_diff/byondapi`).
- **/tg/station.** The unmodified DMB boots to MC init with every subsystem initialized.
- **Network.** Login, the world/map/appearance bursts, verbs, topics, mouse input
  (including hover), `input()`/`alert()` prompts, `browse`/`browse_rsc`, winset/winget and
  resource bundles are generated from the DMB, RSC, skin and VM state; nothing is replayed
  from a captured session except a few constants (`docs/NETWORK-TODO.md`). The scene is
  long-lived and patched from the VM's map journal, which is on only while serving. A
  client logs in as `Guest-<computer id>` (`client.key`; the computer id comes from the
  login body's machine digest, as on dd.exe, and there is no hub for member keys), and a
  fresh `world.mob` is named after the key. Every client is caught up
  on runtime resources (`browse_rsc`) it has not been sent, including ones created for
  another client. Served TG shows the lobby, HUD, the Status tab and fancy tgui chat to
  every client; the stat panel's `who`, OOC and starting a Restart vote work.

## Known gaps

VM:

- `shell()` runs synchronously and blocks the whole VM.
- `walk()`, `walk_to()`, `walk_towards()`, `walk_away()` and `walk_rand()` are accepted
  and do nothing.
- `del()` of a list does nothing.
- `refcount()` doesn't count references held on outer frames' operand stacks. On worlds
  with 200k+ objects and lists it reuses a reachability snapshot until the snapshot is 20
  walk-times old, so it can be stale.
- `/world/Reboot()` has no built-in behind `..()` (it prints a `[rustyond]` line), so a
  passed TG restart vote leaves the world in its ending state instead of rebooting.
- A `world/Del` run by `del world`/`shutdown()` that sleeps is not waited for (dd.exe
  waits up to 30 s); `startup()` child worlds are not supported.
- `world.Export`/`Import` are unimplemented.
- `json_decode` is strict JSON: dd.exe also accepts comments, NaN/Infinity, unquoted and
  number keys and the `{"__number__":...}` form, decodes trailing text ("[1,2] x") as
  null, and words its parse errors differently ("Unknown value at x (character 1)").
  Only the empty-input error matches. The `json_decode(text, flags)` flags are ignored.
- view()/viewers() (`src/runtime/vision.rs`) match dd.exe on every probe layout
  (`viewrules`, `viewrules2`, `visibility`, `lighting`, `lightwalls`). Not probed: light
  around walls when the viewer has `see_in_dark`, a wall lit by its area beside an unlit
  one, BLIND together with SEE_MOBS|SEE_OBJS|SEE_TURFS, and SEE_MOBS/OBJS/TURFS viewers()
  in the dark. Light sources farther away than the brightest one near the view are not
  counted.
- Client vision: the `0x0007` vision fields (sight, see_in_dark, see_invisible,
  client.pixel_*) follow `client.mob` live, and the map cache follows the eye
  (`0x0014`), both matched byte for byte with dd.exe by `tests/live/check_vision.py`.
  Not done: client.eye on another atom (eye kind 0), perspective, lazy_eye, and DD's
  smaller movable window. TG lighting on a joined human is not yet compared with
  dd.exe (the 0x0007 vision fields don't gate it: see_invisible 25 still shows
  INVISIBILITY_LIGHTING 20 objects).
- A probe that includes a `.dmm` must not set `world.maxx`/`maxy`/`maxz`: dd.exe then
  starts with a blank map of default turfs and areas (rustyond too).
- A colour matrix assigned at run time (`A.color = list(...)`) is kept as given; dd.exe
  reads it back as a 20-number list it refuses writes into ("cannot write to indexed value
  in this type of list"). rustyond returns a copy on every read.
- `bound_width`/`bound_height` read 32 whatever `world.icon_size` is (bounds() uses the
  icon size).
- A turf's `contents` and `for (x in turf)` list atoms in arrival order; dd.exe lists
  objs before mobs (view()/range() already do).
- Pointers (`&x`, `*p`) are not implemented, so `ispointer()` is always 0.
- `del(null)` compiles to an assignment to `null`, which dd.exe rejects with
  "writing to read-only variable"; rustyond accepts it.
- `class_type_tag` (`src/runtime/state.rs`) classifies types by their root path segment
  (`/mob`, `/obj`, ...), not by inheritance, so `parent_type = /obj` on a `/datum/x`
  leaves it a datum.
- Reading `contents` of a mob, obj or turf gives a snapshot. `+=`, `-=` and `=` move atoms
  as in dd.exe, and `contents.Add()`/`Remove()` don't. dd.exe's list is live (a saved
  `L = A.contents` follows later moves). Area contents is live.
- Text refs (`src/runtime/textref.rs`, probes `locateref`, `reftags`; live
  `tests/live/topic_ref.py`) use dd.exe's type ids (turf 0x01 ... client 0x05, image
  0x0d, datum and `/icon` 0x21, list 0x0f, alist 0x55, filter 0x53) and its reader:
  `locate()` and a Topic href's hsrc resolve any live typed ref and give null for a
  dead one. The ids are rustyond's own: one object table for every kind (dd.exe has
  one per kind).
- Ref ids past 0xFFFFFF: the engine's ref format has a 24-bit id field. It prints
  `[0x` + hex of the 32-bit `type << 24 | id` + `]` (StringEditor::AddRef), so past
  0xFFFFFF the OR spills into the type byte, and rustyond does exactly the same. dd.exe
  reuses freed ids and stays below the limit; this VM never frees list or object slots,
  so a long round can pass it, and then refs name the wrong type (TG's `REF()`,
  `IS_NORMAL_LIST`, `GET_TYPEID`, `locate()`). Refs for 64-bit ids need their own design
  pass covering both rustyond's ref format and the DM-side code that parses refs (TG's
  `REF()`, `IS_NORMAL_LIST`, `GET_TYPEID`, `locate()` callers), which may itself change;
  not started.
- `json_decode(T, flags)` ignores the flags.
- `vis_contents`/`vis_locs` (`src/runtime/vis.rs`, probes `viscontents`, `vislists`): a
  kept reference to a deleted atom's vis list dies with it (`lists.rs` `kill`): a var
  holding it reads null, as in dd.exe; a copy held inside another list is empty and
  its procs fail as on null. `L.type` on any list reads as empty text (dd.exe: `/list`).
- `/exception` has `name`, `desc`, `file` and `line`, not `caller`/`callee`.
- Byondapi (`src/runtime/byondapi.rs`) runs on 64-bit Windows only (no `libbyond.so`
  exports on Linux; there a `byond:` call gives null with a one-time warning). A runtime
  error in a Byondapi call with no `try` open kills the calling proc in dd.exe at once,
  unwinding through the library; rustyond can't unwind through foreign frames, so the
  library function runs on to its return (its later Byondapi calls fail without effect,
  but its own side effects still happen), its result is dropped and the error is raised
  at the `call_ext()` site. `Byond_CRASH()` works the same deferred way. DM pointers
  don't exist, so `Byond_ReadPointer`/`WritePointer` always fail. Byondapi references
  only feed `Byond_Refcount` (rustyond has no refcount garbage collection). The `/list`
  type path shares rustyond's list tag, so a library sees it as a list (0x0F, dd.exe
  0x28). `Byond_WriteList` on an atom's `verbs` list takes any value (dd.exe: "wrong type
  of value for list"), and `Byond_XYZ` fails on a forged obj reference (dd.exe reads an
  unused slot and succeeds).
- Await (`byond,await:`): after the resume, dd.exe 516.1667's first proc return returns
  one level too many (the returning proc's caller ends with its own `.`); rustyond does
  the same (probe `byondapi` t37-t40, t44). When the resumed chain sleeps again before any
  proc returns, rustyond drops that extra return and prints a `[rustyond]` diagnostic;
  dd.exe's behaviour there isn't measured. A `Byond_Return()` made during the call takes
  effect at the next scheduler drain.
- /tg/station ships 32-bit `dreamluau.dll` and `navmap_pathfinder.dll`; rustyond needs
  their 64-bit builds (`dreamluau64.dll`, `navmap_pathfinder64.dll`) next to the DMB.
  Without them dreamluau calls give null (a shimmed library) and navmap's version check
  raises the load error, which TG catches to use its DM pathfinder.
- `vis_locs` is computed by scanning every atom's `vis_contents`, and deleting an atom
  doesn't take it out of other atoms' `vis_contents`.
- Reading `world.cache_lifespan` should raise "Cannot read from world.cache_lifespan."; it
  reads null.
- Writing `type` through a plain datum's `vars` raises a different error in dd.exe
  ("Undefined variable /T/var/type"); rustyond allows it.
- `locate("[tag]")` and `locate("tag")` scan every object; there is no tag index.
- Matrix `Interpolate` on sheared or flipped matrices differs from dd.exe.
- A verbs list iterates oldest-first; dd.exe's iterates newest-first. A class's `verbs`
  default lacks the entries dd.exe lists for verb overrides (`/mob/sub/x()` overriding
  `/mob/verb/x`); verb dispatch matches an override to its base verb (`verbaccess` probe).
- `world.cpu`/`world.map_cpu` are the last tick period's measured share; dd.exe's
  averaging is not pinned. `world.Profile()` returns null.
- A background proc's first loop park in a tick resumes in that tick and later ones wait
  for the next tick. dd.exe parks a background loop once its 50 ms slice is used up, so
  events already due (a `spawn(0)`) run while it spins (`loopbudget` t5); when the parked
  proc resumes, and whether `world.time` moves meanwhile, is not pinned (a timed check
  gave different answers from run to run on dd.exe).
- Verb dispatch: a `set src =` verb with several qualifying srcs takes the first (dd.exe
  picks at random); an argument with no `as` type takes any value; `in list(...)`
  argument pools and file/icon/sound arguments are not checked or are refused; a
  client's command backlog is capped at 64 (dd.exe's limit is not pinned). The refusal
  logic has unit tests but no dd.exe comparison (no headless probe can send a command).
- Still open in the tick package: `world.tick_usage` keeps growing while input runs
  between ticks, `world.Profile()`, `sleep(0)`/`sleep(-1)`, and the recursion limit.
- Savefiles: a second handle on an open file doesn't copy dd.exe's first-path quirk;
  turfs, appearances, images and clients are not stored (diagnosed); no locking between
  processes; `dir` order of a file loaded from disk can differ; whether a damaged file is
  recovered or read-only follows the first use, and dd.exe sometimes also depends on
  state rustyond can't see (`docs/savefile-format.md`, "Damaged files", "Not matched yet").
- `generator()`: arithmetic and `turn()` on a generator (`/generator/proc/operator+`
  etc.) are not implemented. Seeded generator values are not compared with dd.exe value for
  value; the probe `generator` checks dd.exe's formulas and draw order.
- `icon.Turn()` at angles other than multiples of 90 is not dd.exe's pixel sampling: about
  4% of pixels differ in the `tests/probes_icon/turnmap` measurements (more at 30 and 45
  degrees), and each such call prints a `[rustyond]` diagnostic. Right angles, odd sizes
  included, are exact, and `Turn(angle, 1)` gives the same pixels as `Turn(angle)` in both.
- A run-time `/icon` an appearance uses (`atom.icon = I`, an image's icon, `overlays += I`)
  becomes a cache file, and the clients get it as a rendered DMI (resource kind 3) declared
  with an incremental `0x000e` before the appearance. The engine sends a short DDMI
  operation string instead when the icon's operations fit (IconMath::SaveIcon,
  IconOpString::Write) and the client replays it; rustyond does not build those strings,
  and `length()`/`md5()` of such a cache file use the one-state reference form
  `fcopy_rsc` already had, not the engine's operation string. What is drawn is the same.
- A Blend that grows a 1-frame state to the other icon's frame count takes one state flag
  bit from the other icon in the engine (FUN_10095880; not identified); rustyond copies
  frame delays cyclically and leaves the flags alone.
- Generator values, like lists, objects and vectors, are never freed. An object nothing
  refers to is not collected either: dd.exe deletes a new mob with no loc and no
  reference (`tests/live/client_new.py` case d), rustyond keeps it.
- `"[M]"` for a `/mutable_appearance` with no name prints its type; dd.exe prints "".
- `animate()`: `ANIMATION_SLICE` writes no vars, as dd.exe does, but keeps no slice node
  and sends nothing for it (diagnosed); a relative `color` with a list of color strings
  diagnoses and uses the new color; filter steps set the filter's vars and the owner's
  appearance reaches clients at its end state, with no interpolated step.
  The step-list bookkeeping is approximate: finished sequences are dropped by end time plus
  DD's 3.5-tick grace, and superseded ones once their successor has started, rather than
  by DD's per-step finish test (which also merges appearances); `ANIMATION_END_NOW` clears
  the earlier steps where DD skips them to their end; the list is always re-sent whole
  (`fresh` 1). None of this is compared with a DD capture yet.
- `flick()` is outside the animate work: with an icon value (not a state name) it diagnoses
  and sends nothing, and only screen atoms and held obj/mob records get the state frames.
- Older items, not re-checked against current code: glide results assume a 32-pixel
  `icon_size`; `GLOB.vars["x"]` doesn't alias the live global as dd.exe's does.
- Bits 11 and 20 of the class flags word (set on tgstation's `/atom`) aren't tied to a
  var (`docs/dmb-format.md`). The large-id class layout is checked on `tgstation.dmb` and
  by a unit test, not by a dd.exe probe (no probe compiles to large ids).
- Worlds built by older compilers load through DD's version gates (classes, strings,
  vars, world block), checked on rewritten 514/515-layout probe worlds and on real GEN 495
  files, but DD's GEN-gated appearance quirks (var 0xEB as 0xBD above GEN 489) and the
  root-type pass above GEN 515 aren't modelled.
- A DMB whose line ends were converted to CRLF is refused with a message; dd.exe converts
  it and loads. An even square compile-time view (`"14x14"`) reads back as a number, while
  dd.exe's loader sets `"WxH"` text for it (from the decompiled loader, not probed).
- Numeric HTML entities decode as Windows-1252; dd.exe uses the machine's ANSI code page,
  so on a non-1252 machine the two `textmath` HTML checks fail.
- `/database` (`src/runtime/database.rs`) links a current SQLite; dd.exe embeds 3.7.12.1.
  Error messages changed since 2012 differ, so code matching `ErrorMsg()` text sees
  other words: a UNIQUE violation is "UNIQUE constraint failed: u.v" here and "column v
  is not unique" on dd.exe, an unfinished statement is "incomplete input" here.
  `SELECT 1` on a file that is not a database fails here and runs on dd.exe; newer SQL
  features work here only. A `file` passed to `/database/query` `Add()` becomes `NULL`
  with a diagnostic (dd.exe writes a blob of its resource reference). A second close of
  a used database crashes dd.exe (`tests/dd_worlds/db_second_close.dme`); rustyond
  reports it and carries on. Text from SQLite that dd.exe keeps raw but a Rust string
  cannot hold (a lone 0xFF, a surrogate, a code point past U+10FFFF) reads as U+FFFD,
  with a diagnostic.
- The legacy MySQL built-ins (`_dm_db_*`, opcodes 0xe9-0xf4; Bay, Aurora) are not
  implemented and not investigated to completion. byond-re's function metadata shows
  dd.exe loading `libmariadb.dll` or `libmysql.dll` at run time and resolving 19
  functions of the C API; the handlers themselves are not annotated. The database.rs
  module notes list what is known and what an implementation needs.
- Numbers of 2^31 and more that are whole print as integers here (`"[5e9]"` is
  `5000000000`); dd.exe prints them with 6 significant digits (`5e+09`, `4.29497e+09`).

Network (details and priorities in `docs/NETWORK-TODO.md`):

- `new` on a verb typepath is unsupported, so TG's Preferences menu verbs never register.
- `0x00f0` (animate) is sent for map objs and mobs a client holds, its own mob and its
  screen atoms, and again when one comes into view; turfs, areas, images, `client.color`
  and filters get no frame (`[rustyond] animate(): no 0x00f0 frame ...`, once). The frame
  is not yet compared with a DD capture or checked on a live client.
- DD's mob ref numbering and some appearance flag bits differ on the wire (nothing visible).
- `0x0026` records carry every var-tail field DD sends except mouse pointers. Every
  atom kind's flags word starts from its compiled class word (a turf compiled opaque
  blocks sight). The `filters` chain is built from live filter objects for all 14 types:
  slot sets, defaults, tags and name ids follow the engine (unit tests, `filterdefaults`
  probe), not yet compared with a dd.exe byte capture. Boot map records are the full
  live record; the default turf, default area and client appearance still send the
  template var tail.
- Verbs: the server accepts any proc in src's `verbs` (`verbs += /client/proc/x`
  included), as the engine does, but a client can only send a verb it has a `0x0011`
  definition for. rustyond sends definitions at login for `/verb/` procs, procs with a
  category or proc flag 0x20, and procs in compiled class `verbs` lists. The engine
  sends them lazily for any proc in a sent appearance's verbs, so a plain `/client/proc`
  with no category, added at runtime, can't be invoked here (TG's admin verbs all set
  a category, so they work).
- Overlay and underlay bodies carry fewer vars than atom records: no maptext,
  luminosity, glide_size, filters or icon_w/icon_z (`wire.rs` `appearance_value_body`
  has its own filler). Overlay ids are never recycled (appearance values are never
  freed).
- vis_contents reaches clients only for entries the client already holds a record for
  (map objs and mobs in its view) and turfs inside its map cache; images, nullspace or
  off-view atoms and remote turfs are not sent yet (`docs/NETWORK-TODO.md`).
- Keys are not authenticated. A machine gets one stable guest key from its computer id,
  as on dd.exe, and when a second connection uses a ckey rustyond ends the one with the
  older input with `0x0000` reason 3 as dd.exe does ("Another connection has been made
  using your login key"), so two DreamSeekers on one machine cannot both stay connected
  (the live kit gives each client its own key); the initial input tick of a link is
  unverified.
- `world/Reboot()`'s built-in (s2c `0x001e`, recycled links, an in-process DMB reload)
  and `world.Export` are missing; inbound world Topic (`0x0083`) answers number and text
  results only, and what dd.exe sends for other results is not known.
- `client.images` changes are replayed as dd.exe sends them (`0x0033`-`0x0035`) but not yet
  checked on a live client; the remaining differences are listed in `docs/NETWORK-TODO.md`.
- TG's verb panel asks for `spawn_menu_atom_data.json` before its asset mapping arrives
  and gets a 404; not yet compared with dd.exe.
- Legacy stat panels (`client/Stat`, `stat()`, `statpanel()`, `runtime/statpanel.rs`) follow
  the decompiled server but no oracle compares them (PLAUSIBLE). The `statpanels` probe
  checks only stack effects and "bad usr". These `0x006a` values are sent as null: atoms
  off the connection's map (inventory), areas, icons and resources. An atom row is not
  re-sent when only its appearance changes. Link indexes, which stagger the cadence, are
  the lowest free index. dd.exe's link numbering and its per-link tick divisor (taken as 1)
  are unverified.
- TG's first chat message per ckey has an empty `sequence` and fails to parse in the
  page. That is TG's (`SSchat` starts the counter at null), so dd.exe does the same.
- `client.MeasureText()` is estimated server-side; DD sends s2c 0x00fc and sleeps the
  proc until the client's c2s 0x00fc answer. `client.SoundQuery()` (s2c 0x00fd) and the
  verb-argument resolve messages (c2s 0x0039 / 0x003f) are not implemented.
- A `/sound` whose `file` is a path or string (not a cached resource) is not sent: DD
  copies it into the cache first, rustyond prints a `[rustyond]` line instead.
- `ftp()`, `run()` and `target << file` push the file as an uncompressed whole-file
  0x009f offer (DD's FileSender layout); not yet checked against a stock DreamSeeker, and
  icon or savefile values (DD accepts both) print a `[rustyond]` line and send nothing.

Performance: memory keeps growing after MC init (persistent subsystem work), so a long-
running served TG round hasn't been tried. Profile with `watch_boot.py --profile` and
`RUSTYOND_MEM_LOG` before changing that.

## Running a boot by hand

`watch_boot.py` is the normal way (it watches progress and stops on a stall). By hand,
from the tgstation folder:

```
..\rustyond\target\release\byond-dmb.exe tgstation.dmb --auto --boot --until-mc 3000 --quiet --boot-wall-limit 300 --error-sites
```

`--error-sites` prints `ERROR-SITE {json}` lines, most frequent first: message, file, line,
count, first tick, a sample report and the call chain. Build TG with `dm.exe -DCBT
tgstation.dme`; without `CBT`, `MAP_SWITCH` compiles to map-editor values.
`tools/fullserver/` compares the same DMB headless under dd.exe and rustyond, error site by
error site. dd.exe has crashed in `navmap_pathfinder.dll` before MC init there, which
limits the oracle to subsystem init.

## Environment

- /tg/station checkout next to this repository (`..\tgstation`), with the 64-bit
  `rust_g64.dll` next to its `rust_g.dll`.
- OpenDream checkout (`..\OpenDream`) for the corpus.
- `..\byond-re`: local-only decompilation notes (clean-room rules in its README).

## Voidcrew work on mothgentake2

The [Voidcrew audit](audit/VOIDCREW-MOTHGEN-2026-11-21.md) tracks the live
runtime sites. The hidden layer fixture matches stock DreamSeeker on the
full map region, including the player plane and movable pixel offsets.
Direct file output creates missing parent directories as DreamDaemon does.
