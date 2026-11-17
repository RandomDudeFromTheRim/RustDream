# Headless BYOND .dmb runtime — STATUS

## Production placement under a deliberate guard override (2026-11-16)

Production `tgstation.dmb` at `59d76c1` and the spawn-fix rerun both
used `--auto --boot --until-mc 300 --serve 26 --quiet --boot-audit
--boot-progress --boot-max-rss-mib 4096 --boot-wall-limit 600`.
The override is per process to allow the production run past z5.
Normal regression runs use the 2,048 MiB guard.

| Allocated z | Turfs per plane | Grid cells | Grid positions | First RSS MiB | Rerun RSS MiB |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 2 | 65,025 | 130,050 | 130,079 | 1,490 | 1,490 |
| 3 | 65,025 | 195,075 | 195,104 | 1,783 | 1,783 |
| 4 | 65,025 | 260,100 | 260,129 | 2,038 | 2,039 |
| 5 | 65,025 | 325,125 | 325,154 | 2,292 | 2,292 |
| 6 | 65,025 | 390,150 | 390,179 | 2,574 | 2,574 |

The grid and its position index each gained exactly 65,025 entries per
plane. RSS gained about 253–294 MiB per level, including the objects and
lists populated between checkpoints. It stayed bounded over the measured
window. After z6 the grid count held steady and RSS grew by about 11 MiB
through tick 300. The runs ended in 105.93 and 107.22 seconds respectively,
at roughly 2,585 MiB. Samples still occur after full-plane allocation.

The first run reserved 24×13 for the Kilo hull and reached its module
wait. The game uses negative-delay spawn to run each marker's async
body immediately until its first yield. A mapped DreamDaemon reduction
exposed the reversed parent and child destinations in the VM. The fix
reduced pending tasks at z6 from 222 to 3 and passed all three new
checks. The suite is 229/232, with zero failures and three N/A checks.

The production rerun still ended at the tick-300 driver limit with
Master suspended in `wait_for_upgrade_modules`. Three Kilo markers
returned from `New` with their turf locations intact. No marker
`load_map` entry or successful ship return was observed. The remaining
divergence is between marker construction and module callback entry;
a deferred deletion failure in that callback has yet to be observed.
The previously audited four markers belonged to the isolated NanoBead
load. No production docking coordinate was verified, so the paired
cadence and damage build and non-idle soak remain pending.

## Game map import audit (2026-11-16)

Map import and associative list checks added seven passes. The icon
batches added thirteen across Shift, Scale, Crop, Insert, and MapColors.
Insert covers state and frame placement, resizing existing states and
selecting the first source tile. Per-frame animation delays are still
open. Nine more checks cover positional and named image constructors,
defaults, the constructor's appearance fields, and unknown argument
names. Other fields on appearance donors still need coverage.

CKey, Ceil, Sin2, and HtmlDecode have live oracle checks. HtmlDecode
fixes the legacy strings mismatch. The differential suite is 226/229
with zero failures and three N/A checks. HTML high-byte outputs were
verified against DreamDaemon on this Windows host, which uses the system
ANSI code page. High-byte parity on Linux is unverified.

The same disposable game DMB ran the production parsed_map.load() on a
tiny map and the NanoBead file in both engines. It loads the maps on z2
without starting a round. Cache traces include the complete key list and
sample model member/attribute rows, including the model with the mobile
docking port. Tile rows capture type, area and baseturfs. Both calls
returned success, with no map-reader or preloader error in the audited
call chains.

| Map | Grid models / sets / cache | Matching tiles | Matching mobile port | DD / Rust objects |
| --- | --- | ---: | --- | --- |
| Tiny | 1 / 1 / 1 | 1 | (2,2,2), dir 4, override 9x7 | 2 / 2 |
| NanoBead | 118 / 23 / 118 | 437 | (46,32,2), dir 1, raw dimensions 0x0 | 533 / 537 |

Rust retained four ship-upgrade map roots after the isolated NanoBead
load. All other object type counts matched. The raw port dimensions
match because the audit stops at parsed map load, before shuttle setup.

The cache root causes were missing string indexing, CopyText's negative
end and Text2Path's atom type tags. The DM world preloader can now apply
the parsed attributes before constructor checks. Typed IterLoad can find
the resulting port through the turf index. Area contents uses a live
indexed view, so Add rehomes the turf without a second membership. The
baseturf blacklist and marker beacon palette exposed associative list
operands that subtraction and pick had ignored. The oracle covers both.

The map-import production run used the unchanged 2,048 MiB guard.
It stopped at the next full-plane sample after crossing that threshold.

| Allocated z | Grid cells | Grid position entries | Working set |
| ---: | ---: | ---: | ---: |
| 2 | 130,050 | 130,079 | 1,454 MiB |
| 3 | 195,075 | 195,104 | 1,745 MiB |
| 4 | 260,100 | 260,129 | 2,000 MiB |
| 5 | 325,125 | 325,154 | 2,253 MiB (exit 75) |

Each level added 65,025 cells and 65,025 position entries. The constant
29 additional position keys describe mapped areas. The growth samples
run after a plane is allocated, so the guard can overshoot by part of a
plane. The 32-bit DreamDaemon address-space budget is distinct from the
64-bit Rust working-set measurement. Neither the z2 isolated loader test
nor the 1,570 MiB historical Rust reference establishes a comparable
full-boot DD memory number. Production ship placement remains unverified.
The final Insert/MapColors build reproduced the same z5 guard exit
after 74.27 seconds at 2,292 MiB. The image-constructor build reproduced
it after 77.10 seconds at 2,291 MiB. The final text and math batch
reached z2/z3/z4/z5 at 1,490/1,783/2,039/2,293 MiB and exited with
code 75 after 75.08 seconds. Grid and position counts matched the
table throughout.

Between z4 and z5 the map-import run added 74,634 live objects,
91,208 lists and 743,314 list elements. Decoded icon bytes increased
by 8 KiB over the same interval. The working set grew by 253 MiB.
These counters attribute growth to map population and the work it
triggers. They count allocations and do not assign heap bytes to
individual object fields.

## Regex and ship template bounds (2026-11-16)

RegexNew, FindText and ReplaceText now support regex datums with the g/i/m
flags and fancy-regex. The live oracle covers the four production reader
patterns, capture slots, .index, .next, empty captures, repeat searches and
replacement quoting. DreamDaemon preserves the previous Find state after
a miss, clears .next, and preserves Find state during Replace. The tested
named-capture syntax is rejected by DD 516.1667, where .name exposes the
pattern. The size_regex case moved into the suite and reports 2x2.

The first guarded regex build still requested 0x0. The game bootstrap
stopped at NewImage at word 29,271 before assigning the four reader regex
globals at words 34,971-35,016. After implementing NewImage, two subsequent
bootstrap dependencies surfaced. Numeric RegexNew modes 1 and 2 quote
patterns and replacements, and native backslash-letter escapes use ASCII
letters. All are oracle-covered. The bootstrap now reaches NewAlist at
word 45,305. The live reader computes the NanoBead hull as 23x19 and passes
those dimensions to transit allocation.

The first opcode batch added Rgb2Num, IsInf, AsType and Text2Ascii and
cleared all matching missing-opcode audit events. The second added
CallParentArgList, IsIcon and the two-operand NewImage used by bootstrap.
The suite reached 187/191, with one known HTML-decode failure and three N/A
checks. The last completed guarded boot of this build reached Master at
tick 21, had 683 fire entries and recorded 19,573 errors across 298
fingerprints. Working set at readiness was 1,696 MiB. The previous
1,570 MiB remains the pre-regex memory reference.

The 23x19 reservation still returned null. The game's incrementMaxZ is a
DM world proc, and the actual call site uses dynamic dispatch on the cached
world receiver. The mint log showed world.maxz staying at 1. A two-tile
mapped oracle reproduced the missing dispatch. The receiver fix matches
DD, including constructor effects on the new plane.

With the world proc fix, the guarded boot grew through z6 and returned
a transit reservation object to the 19x11 Goon hull loader. Placement
then failed because the loader could not find its mobile docking port.
The ship chain reported 209 null attribute reads in preloader_setup and
209 null baseturf reads each in assemble_baseturfs and load_on_top.
No valid ship coordinate was available for the instrumented game fixture.

The latest boot finished through tick 47 with 155/156 initialized,
630 fire entries and zero invalid-reagent or duplicate-sign errors.
It reached Master at tick 21 in 199.791 s and used 2,854 MiB at readiness.
The run populated 651,110 live objects, versus 315,934 in the prior
completed boot with failed z-level growth. The 1,570 MiB pre-regex
reference remains recorded. The differential suite is 188/192.

## Boot stall diagnosis (2026-11-16)

All runs used the same tgstation.dmb from G:/Voidcrew-mothgen. The original
command was `tgstation.dmb --auto --boot --until-mc 300 --serve 26
--boot-audit --quiet`. The guarded replay added `--boot-progress
--boot-max-rss-mib 3072 --boot-wall-limit 330`. The next two controls used
the same diagnostic binary and added the ship-loader bypass or removed
`--boot-audit`.

| Run | Runtime revision | Result |
| --- | --- | --- |
| Completed boot before callback fix | 1936114 | Master tick 21, 154.216 s, 155/156 initialized, 674 fire entries through tick 47 |
| Callback fix, original flags | 59a5346 | Manually stopped at 486.3 s, 6.79 GiB working set, before Master readiness |
| HEAD behavior plus diagnostics | 0c4a1fd | RSS guard at 202.0 s, tick 20, 3,166 MiB |
| Ship loader bypass control | 0c4a1fd | Master tick 21, 153.686 s, 1,848 MiB at readiness |
| No-audit control | 0c4a1fd | RSS guard at 200.7 s, tick 20, 3,080 MiB |
| Corrected lookup, full ship loader | 5abdf22 | Master tick 21, 139.463 s, 1,570 MiB at readiness |

The HEAD growth curve started at 62 MiB after reading the DMB, 360 MiB at
map loading, 684 MiB before global initialization, 912 MiB at Genesis,
and 1,161 MiB during Atmos initialization. At tick 20/world.time 10 the
ship loader entered get_unused_overmap_square_in_green_zone. Over 77 s of
sampling at that one tick, retained list elements rose from 54.3M to 207.3M
and working set rose from 1,680 MiB to 3,166 MiB. Private memory rose from
1,883 MiB to 3,883 MiB. That was 63,715 new lists at exactly 2,401 elements
each, or 1.14 GiB of new element payload. Live objects, associative entries,
string bytes, 119.5 MiB of decoded icons, pending frames and audit row count
stayed flat during this phase. The no-audit control reproduced the exact
2,401-element slope. CPU time tracked wall time in the observed replay.

The game repeatedly picks from a 49 x 49 block and rejects occupied tiles.
Rust's LocateType searched all object slots for any non-list container, so
an overmap object elsewhere made every candidate appear occupied. The
infinite retry loop retained each temporary block list. The fix searches
the specified turf/container index, handles area contents and world
atom filtering, and returns null for a null container. A mapped DD oracle
and the normal suite verify the boundaries. The suite is 165/169 with the
known HTML-decode failure and three N/A checks.

The live world contents value is stable and length reads do not allocate a
list. Turf area transfers remove the old indexed membership before adding
the new one. Pending frame count stayed at 70 through the stall. The
measured growth is from list retention in the retry loop, so icon decoding
and audit storage were left alone. Audit and temporary-list lifetime remain
separate concerns.

The corrected boot returned normally through tick 47 with 155/156
subsystems initialized, 89 Initialize entries, 683 fire entries and
21,464 errors across 354 fingerprints. The scratch output
logs/boot-growth.tsv carries all four progress traces.

The ship-loader trace confirms the NanoBead hull typepath, an options
list and the load owner reached the callback. The call got past the spawn
search, then the game refused a 0x0 transit reservation and returned no
ship. The DMM reader reduction under audit/probes_mapping/size_regex
matches the game pattern and reports 2x2 under DD versus 0x0 under Rust.
No placement coordinate or live damage result was verified.

## Map area registration and live world contents (2026-11-16)

The Overmap reduction uses a map-loaded source area and nearstation area,
creates a third area, grows world.maxz, then moves one map-loaded turf and
one new-level turf into the destination. DreamDaemon called New for the
two mapped areas before world/New. Rust skipped both mapped constructors
while registering the dynamic and growth areas correctly. With mapped area
initialization and New enabled, the registry lookup, constructor order,
both moves, destination contents and null area loc match DreamDaemon.

| Rust boot through tick 47 | Overmap null destination | GUID | Events | Fingerprints |
| --- | ---: | ---: | ---: | ---: |
| Before mapped area constructors | 2,346 | 2 | 24,842 | 365 |
| With mapped area constructors | 0 | 2 | 23,054 | 363 |
| With live world.contents | 0 | 0 | 23,052 | 362 |

In the last completed row, Master reached tick 21 with 155/156 subsystems
initialized, 89 Initialize entries and 674 fire entries through tick 47.
Invalid-reagent and duplicate-sign events remained zero. The refreshed local
error-parity TSV lists 1,540 Rust-only rows and two DD-only records.

The live world.contents oracle covers list identity, aliasing after object
creation/deletion, membership, indexing and Copy. Automatic collection of
unreferenced off-map atoms remains separate. The alist oracle shows numeric
keys overriding positional indexing, key-based membership, numeric
key iteration in sorted order and independent Copy. NewAlist implementation
remains open.

The game could not supply a verified smoke coordinate because its initial
ship loader received an empty callback argument list. The focused oracle
showed the missing args accessor and lost variadic arguments. Both were
corrected and the callback now passes its template typepath, associative
options, theme and appended load owner in the probe. A game boot with the callback fix returned from Genesis and world/New. It
did not reach Master readiness. The run was stopped at 486 seconds with a
6.79 GiB working set after the last visible Overmap generation messages.
Ship placement is still unverified.

The disposable DME generator, per-world.time cadence hooks and damage
checker passed tooling preflight. There is no instrumented-game cadence
table or live damage result yet. The idle fire regression script can run
the game and validate the full audit window. Its checker rejected the historical
soak on its 363 sign warnings and accepted a synthetic success fixture.
A current-commit idle soak remains pending. The differential suite passed
163/167, with the known HTML-decode failure and three N/A checks.

## Fire continuity and post-init parity (2026-11-16)

The previous idle soak stalled after tick 1,220. At tick 1,221 Master still
processed runlevel 3. Of 121 candidates, 110 had null subsystem state, ten
had firing disabled, and the remaining census was scheduled for world.time
18,010. No subsystem fire continuation was pending. The live oracle showed
that a waitfor-disabled call runs inline to its first sleep and returns its
current result. The runtime had deferred the whole call and returned null,
which RunQueue stored as subsystem state. Correcting the call exposed a
second stall in the adjacent rebuild queue. An associative Cut(1,2) left its
first entry in place. The associative Cut probe now agrees with DreamDaemon.

| Audit window | Events | Fingerprints | Scope |
| --- | ---: | ---: | --- |
| Prior five-chain table, boot through tick 25 | 14,359 | 709 | Full audit |
| Prior greyscale follow-up, boot through tick 47 | 19,115 | 733 | Full audit |
| Prior stalled soak, setup and later | 186 setup + 3 later | | Round-only subset |
| Corrected idle soak, boot through tick 12,030 | 31,144 | 773 | Full audit |
| Corrected idle soak, setup and later | 129 setup + 546 later | 5 setup + 7 later | Round-only subset |
| Follow-up parity run, before hierarchy ordering, through tick 47 | 25,206 | 729 | Full audit |
| Latest parity run, boot through tick 47 | 24,842 | 365 | Full audit |

A fingerprint is a proc/message pair. A call-chain row includes the callers,
and a round row also includes the tick. The corrected soak reached playing
at tick 30 and exited normally at 12,030. It recorded 551,175 fire proc
entries across 12,011 ticks. On the final tick it recorded 25 ignite entries
and one normal RunQueue return with zero failed RunQueue returns. This was
an idle run.

The transfer and z-growth probes now match DreamDaemon. The follow-up parity
boot still recorded 2,346 Overmap null reads, so the game destination area
registration remains open. The ismovable and cached static list Copy probes
also match. The parity run recorded zero tile depth errors under
populate_rtd_datums, zero missing ismovable and zero invalid-reagent events.
HasCall cleared the observed 0xbc. GUID (two null len reads) and NewAlist
(one 0x17c) remained. The typesof hierarchy-order probe agrees with DD, and the latest boot
recorded zero duplicate sign warnings (previously 363). In that boot,
Genesis and /world/New returned, Master completed at tick 21, and 155
of 156 audited subsystems initialized. TTS was false. The audit recorded
89 Initialize entries and 732 fire entries. Invalid-reagent events stayed
at zero.

DreamDaemon ran the same DMB from the game directory with a copy of the
existing config and RESUME_AFTER_INITIALIZATIONS enabled. It reported Master
completion at world.time 174.5 and tick_lag 0.5. Its next census was at 190
and an asset-loading runtime record at 195.5 included fire and ignite in the
call stack. These establish post-init progress of 31 and 42 ticks,
respectively. The parity TSV compares through 187.5 (26 ticks). It has two
DD-only records, no matched full fingerprints and 1,543 runtime-only rows
covering 24,842 events. Differing log routing limits what can be inferred from
absent messages. The unchanged DMB did not emit a DD queue trace, so exact
queue and subsystem cadence comparisons remain open.

The largest current proc/message groups are language-holder access during
qdel (5,041 events), GetColoredIconByType (4,202), department sorting
(2,664), Rgb2Num (2,465), TrimText (2,392), and Overmap area transfer
(2,346). The TSV retains the chains for each group.

The differential suite has 159/163 passing, with the known HTML-decode
failure and three N/A checks. The explosion fixture has yet to produce a
live damage result.

## DreamDaemon parity and headless round driver (2026-11-15)

- DreamDaemon 516.1667 booted the same `G:/Voidcrew-mothgen/tgstation.dmb`
  from the game directory with its existing config, resources and extensions.
  It logged Master completion at `world.time = 174`, with `tick_lag = 0.5`
  and 48.0187 s in its initialization message. The capture continued for
  three wall seconds. The config leaves `RESUME_AFTER_INITIALIZATIONS` disabled
  and Master sets `world.sleep_offline`, so the last recorded DD clock was
  still 174. The capture establishes boot parity. The requested 26 DD ticks
  after completion remain unverified.
- The initial Rust parity invocation used `--boot --until-mc 300 --serve 26
  --boot-audit` and reached tick 48, with 14,360 events in 1,370 call-chain
  rows. `logs/error-parity-before.tsv` preserves the initial comparison.
  DD logged two runtime
  records, for a ship crew job type and a local TTS connection failure.
  The Rust and DD captures agree that TTS failed initialization. No full
  runtime fingerprint matched across the captures. An unobserved DD message
  stays a candidate runtime discrepancy because the game's log routing and
  post-init observation window differ.
- The fresh Rust parity capture reproduced `/proc/GUID` reading null
  `.len`, `InitGlobaladmin_states` hitting opcode `0x17c`, and
  `init_special_list_names` hitting `0xbc` at tick 0. DD did not log the
  duplicate sign-name messages in this capture.
- The post-fix parity table is `logs/error-parity.tsv`. The Rust run again
  reached tick 48 and recorded 19,115 events, 733 fingerprints and 1,932
  fingerprint/call-chain rows. It contained two GUID null-`len` entries,
  one `0x17c` entry, one `0xbc` entry and one new global-bootstrap `0x61`
  entry. The two original greyscale chains and invalid-reagent events were
  zero. The tile recursion, Overmap and sign counts in the table below were
  unchanged.

| Candidate runtime-only call chain in the parity capture | Events |
|---|---:|
| Tile asset creation → recursive Copy and signal calls | 4,275 |
| Overmap → turf update_light → missing ismovable predicate (`0x149`) | 2,448 |
| Overmap → area transfer → null destination | 2,346 |
| Greyscale → blend-mode lookup | 1,046 |
| Greyscale → JSON key validation | 1,046 |
| Genesis → duplicate sign names | 363 |

- The mapped area oracle reproduces two VM divergences in isolation. A newly
  constructed area registers successfully in both runtimes. Moving a turf
  via `area.contents += turf` and creating a z-level via `world.maxz = 2`
  work in DD. The VM keeps the old turf's area and cannot locate the new level.
- The game's stack tile initializer compiles its chained `Copy()` to a static
  proc operand whose DD path metadata names `/obj/item/seeds/proc/Copy`.
  The smaller chained-list and signal callback probe passes with dynamic
  dispatch. The static-receiver case and its full-game depth-guard cascade
  need further reduction. A candidate receiver change was withdrawn after
  its full-game run failed to get past subsystem initialization in the
  observation window.
- Greyscale probes now match DD for static blend tables and removal of the
  JSON `type` key. The VM reads the world global-initializer proc from the
  DMB's standard object block and runs it before startup. Associative
  subtraction removes the matching key. Both targeted greyscale groups fell
  to zero in the subsequent full-game audit. The startup initializer itself
  eventually reaches missing `NewImage` (`0x61`), which remains open.
- The opt-in `--headless-round <setup-tick-limit> --round-sim <ticks>`
  driver uses the game's existing ticker and its debug prestart flag.
  It waits for the playing state and `setup_done`, then drains simulation
  ticks and logs per-tick error fingerprints. A small compiled fixture
  reached playing and simulated five ticks. The first game attempt found a
  same-path ticker override whose parent call skipped the earlier ticker
  implementation. The corresponding live oracle now passes. The full game
  reached playing and `setup_done` at tick 30 without clients and completed
  20 additional ticks. All 186 round-window error events were at tick 30
  during setup. The test-build explosion scenario and its damage/result checker
  still need a compiled game test build and a verified ship turf.
- A separate idle soak completed 12,000 ticks after playing, ending at tick
  12,030 and ten simulated minutes later. It hit three additional runtime
  errors, two at tick 56 (`Rgb2Num 0x162` and `Text2Ascii 0xdb`) and an empty
  chrome spritesheet at tick 60. The Master queue was still checked at the
  last tick, but the last subsystem fire entry was tick 1,220. This is an
  idle scheduler result. Scripted gameplay and a steady-state performance
  target remain open. Per-tick errors are in `logs/round-idle-errors.tsv`.
- Current differential suite **151/155** with the known HTML-decode failure
  and three N/A checks.

## Boot lifecycle, data paths and resources (2026-11-15)

- The lifecycle audit records the Master wrapper, resolved Initialize paths,
  normal returns, contained failures and the final DM `initialized` flag per
  instance. The first reconciled run had 156 wrapper entries and 156 wrapper
  returns. All 71 instances with no Initialize entry had `SS_NO_INIT` set and
  entered the wrapper uninitialized. The other 85 instances accounted for 89
  Initialize entries (including four entries of the base Initialize), 88 returns
  and one contained failure in Lag Switch. The game wrapper sets the ready flag
  on its skip path or after the child returns anything other than
  `SS_INIT_FAILURE`. It marked 155 instances initialized. TTS stayed false.
- The original two fire entries were at tick 20, before Master completed. No
  queue or subsystem fire ran at ticks 21–26. The game logged a Master restart
  with a NaN runlevel, and its watchdog could not locate its live canary by
  reference. The oracle exposed reversed operands for `log(base, x)` and missing
  bracketed object-reference lookup. Fixing these restored the queue loop.
- The extended diagnostic run drained tick 26. Master checked and ran its queue
  once each at ticks 22, 24 and 26. It slept through 21, 23 and 25, using
  0.85, 0.745 and 0.6715 deciseconds with a 0.5-decisecond tick lag.
  Subsystems are eligible according to the active runlevel, state and next-fire
  deadline. Parent proc calls can add fire entries within one dispatch.

| Tick | Queue dispatches (`ignite`) | `fire` entries | Subsystem path suffixes |
|---|---:|---:|---|
| 21 | 0 | 0 | — |
| 22 | 2 | 4 | movement/cliff_falling, movement/conveyors, movement (×2) |
| 23 | 0 | 0 | — |
| 24 | 4 | 5 | dbcore, explosions, icon_smooth, movement, movement/hyperspace_drift |
| 25 | 0 | 0 | — |
| 26 | 3 | 4 | lighting, mouse_entered, verb_manager, verb_manager/input |

- Oracle probes cover turf replacement preserving area, coordinates, contents
  and cell identity, method `arglist` forwarding, named constructor arguments,
  material lookup by associative list position, and ascending sort ranges.
  `istype` now rejects typepaths as subjects, while `ispath` still accepts them.
  TimSort uses an empty range when its sorted run already reaches the upper
  bound. The VM had been iterating downward and visiting a missing pivot.
- The live icon pack covers DMI state catalogs, direction and frame selection,
  the seven blend modes with translucent inputs, placement and clipping. The
  resource pack checks names, raw and disk file access, RSC copies, MD5, and
  JSON loading via rust-g. Its live run uses a supplied RustG DLL, while the Rust
  VM implements the matching `file_read` and MD5 `hash_file` call_ext shims.
- Greyscale JSON fields now survive `list.Copy()`, and `text2num()` preserves
  values that were already numeric. Sprite validation also reads the UTF-8
  byte length of dynamically constructed names. The live probe distinguishes
  byte length from character length.
- The differential suite is **147/151**, with the existing HTML-decode failure
  and three N/A checks. Probe source and oracle results are tracked, while new
  build and runtime logs are ignored.

The latest boot audit retains zero invalid-reagent errors. At tick 20 the
registry contained 903 entries and the equal key was present. The original
`0x2d`, `0xcc` and `0xb7` error groups remained at zero.

| Boot call chain | Before (events) | Current events | Current fingerprints |
|---|---:|---:|---:|
| Overmap → turf replacement → missing lighting area | 2,601 | 0 | 0 |
| Overmap → space ChangeTurf → set_turf_to_area → missing destination | — | 2,346 | 1 |
| Venue-price → base element Attach → null target | 2,562 | 0 | 0 |
| Assets → circuit ports → TimSort comparator | 1,189 | 0 | 0 |
| Assets → tile materials → sound and texture getters | 1,080 | 0 | 0 |
| Assets → tile creation → recursive Copy / signal calls | — | 4,275 | 20 |
| Early assets → asset cache registration | 558 | 0 | 0 |
| Greyscale Refresh → missing configured state list | 298 | 0 | 0 |
| Greyscale layer validation → missing fields or state | 3,112 after JSON loading | 0 | 0 |
| Greyscale layer validation → blend-mode reader | — | 1,046 | 4 |
| Greyscale layer validation → JSON key validation | — | 1,046 | 2 |
| Genesis → stack-recipe constructor | 407 | 0 | 0 |
| Genesis → editable sign types | — | 363 | 363 |

The remaining Overmap transfer error received an `/area/space` source and a null
destination. The original mapped replacement probe validates the source area
and live turf identity. The destination comes from the game's
`GLOB.areas_by_type[/area/space/nearstation]` lookup. Genesis returned with 368
fingerprints, including the 363 sign-name warnings. The `LateInitialize`
“has nothing on it” and incompatible element groups are both at zero.

Three sequential runs of the same game DMB and release build used
`--auto --boot --until-mc 300 --serve 4 --boot-audit --quiet`.

| Run | Whole process (s) | Master complete (s) | Master tick |
|---|---:|---:|---:|
| 1 | 108.389 | 105.541 | 21 |
| 2 | 109.445 | 106.588 | 21 |
| 3 | 110.476 | 107.680 | 21 |

The median whole-process time is **109.445 s**. Every run recorded 2,268,427 DM
proc entries, 89 subsystem Initialize entries, 34 subsystem fire entries
(25 before Master completed, nine after), and 155/156 ready instances. The
error tally was 14,359 across 709 fingerprints and 1,369 fingerprint/call-chain
rows in each run. The four serve ticks drain through tick 25 and finish at
the tick-26 boundary. A separate five-serve-tick diagnostic drains tick 26.

## Handover update (2026-11-15)

- Imported the oracle-verified `.vars` delta from byond500. The modular differential
  suite reports 125 passes, one existing HTML-decode failure and three N/A checks.
- The modular runtime reads the sibling RSC through the DMB resource cache and
  constructs pixel-backed icons from PNG or a selected DMI state/direction/frame.
  The live DreamDaemon probe in `audit/probes_icon/run_icon.ps1` matches all three
  cases, covering overlay placement, default coordinates, state selection,
  dimensions, clipping and translucent pixels.
- `IconBlend 0x119` currently supports `ICON_OVERLAY`. The icon value holds one
  raster. DMI results that need multiple directions or animation frames, other
  blend modes and the remaining asset/icon operations are still open.
- Full-game audit with `--auto --boot --until-mc 300 --serve 4 --boot-audit --quiet`
  finished at tick 26 in 214.55 s wall time. The holographic-window initializer
  returned at tick 0. Genesis and `/world/New` returned, and Master initialized
  at tick 21 (209.315 s). The audit recorded 156 subsystem instances, 155 marked
  initialized (TTS false), 88 subsystem Initialize calls and two fire calls.
- At the first reaction validation (tick 20), the registry held 903 entries and
  the equal typepath key was present. Zero invalid-reagent errors were recorded.
  The audit contains 19,124 events across 3,315 fingerprints. This includes 298
  missing-icon-state events, 558 asset-cache events, 226 unsupported blend-mode
  events and 407 invalid-stack-recipe messages. Procedure containment allows
  Genesis to return despite other errors on its call chain.

### Follow-up boot-path opcodes

The live oracle verifies two explicit parent-argument checks (`0x2d`), three
dynamic argument-list checks (`0xcc`), and three URL parameter checks (`0xb7`).
The full suite now reports **133/137** (one existing HTML-decode failure, three N/A).

With those opcodes implemented, the same audit finished at tick 26 in 227.06 s.
Master initialized at tick 21 (221.724 s). It recorded 89 subsystem Initialize
calls, two fire calls and 155/156 subsystem instances marked initialized.
The 903-entry reagent registry still contained the equal typepath key at tick 20,
and there were zero invalid-reagent errors. The three opcode error groups fell
from 4,228 events to zero. Total events rose from 19,124 to 19,968 (3,385
fingerprints) as execution reached additional code.

| Null read | Events | First observed path |
|---|---:|---|
| `area_has_base_lighting` | 2,601 | Overmap map creation → turf replacement → turf Initialize |
| `_listen_lookup` | 2,562 | Global reagent construction → venue-price element Attach → base Attach |
| `order` | 1,189 | Circuit asset generation → port sort comparator |
| `item_sound_override` | 540 | Tile spritesheet generation → item material effects |
| `texture_layer_icon_state` | 540 | Tile spritesheet generation → atom material effects |

The audit has 7,487 null reads in total. The asset-cache and greyscale counts
are unchanged from the icon-only audit. The greyscale failure occurs after
reading configuration JSON through `rustg_file_read`, before the configuration
has populated its icon state list. That path needs a separate probe.

Last updated: round 60.

## What this project is
A headless, 64-bit, BYOND-compatible **runtime only**: load a `.dmb`, reconstruct the
object tree, initialize the world, execute DM procs. **No client protocol, no rendering.**
Ground truth for format/VM semantics: `byond/bin/libbyond.so` (BYOND 500.1205 Linux build,
symbol-rich), the real `.dmb` files, and a local `dd.exe` + `dm.exe` (BYOND 516) oracle.
OpenDream is only a semantic reference where symbols/bytecode are insufficient.

## Current state (verified)
- Binary: `runtime/target/release/byond-dmb.exe` (Rust, ~5k lines: `runtime/src/main.rs`).
- Loads the real 61 MB `tgstation.dmb` (world bin v516), parses classes/strings/lists/procs/
  vars/instances, builds the map (255x255, 65k turfs, ~137k objects), executes DM procs.
- **Probe suite: 16/16 green** (`run_probes.cmd`).
- Boot sequence:
  - `Genesis` starts, config files load **including `$include` directives** (was broken).
  - `BOOT /world/Genesis error: CRASH: Multiple instances of global variable controller created`
    — current top blocker (see TODO).
  - `BOOT /world/New ok` (runs to completion).
  - Scheduler: `master_Init=1`, `sub_any≈181` subsystem-path procs, `subsystem_Init=0`,
    `subsystem_fire=0`, `pending` tasks drain; no infinite spin (90M→~6k proc calls after fix).
- `set waitfor` is implemented faithfully: async procs spawn independent scheduled tasks and
  the caller returns immediately (flag bit verified from dmb bytes; see FACTS below).

## Verified facts (do not re-derive)
- `.dmb` 516 layout: classes 48,783 @0x7C24; mobtypes 870 @0x420600; strings 385,867
  @0x4238FE (XORJUMP9, sum(len+1)=12,751,262); lists 179,782 @0x10AADEF; procs 89,050
  @0x36CE66B; vars 60,632 @0x39705F8; sb7 15 @0x39F5998; instances end 0x3A30F89.
- Class entry: 88 bytes (+4 if dmSpecialType==0x0F); dir +0x18; var_list=u32 at +0x46;
  overrides=u32 at +0x42. Var defaults/overrides resolved to class defaults.
- **Type-value tags**: mob 0x08, obj 0x09, turf 0x0A, area 0x0B, datum 0x20. In dmb var
  default values, tag **0x3E = typepath carrying a u32 class id** (normalized via class path).
  `GetTypePathStr(Value)` @0x17F190 in libbyond switches on 8/9/0xA/0xB only.
- **Intrinsic `.type`**: string id 37 ("type"). Objects must expose it; absence broke
  `config_entry/New` naming (`type2top(type)`) and caused 397/399 config entries to be
  deduplicated away. It is now stored on object creation.
- **`type2top` is NOT a BYOND native** — it is a tg-defined proc (`undefined proc` in bare DM).
  Our builtin fallback is dead code and may be removed.
- **`set waitfor`**: compiler-emitted proc-table flag byte, **bit 0x04** (set = waiting
  default; clear = `set waitfor = 0`). Verified by diffing two dmbs differing only in that
  directive (single byte diff in proc table: 0x00 vs 0x04).
- **Bare `new`** = `/datum` (verified against real BYOND via dd.exe probe; our VM matches).
- String equality is by interned id: `alloc_string` interns all runtime strings into the table
  id space; equal text ⇒ equal id (fixes DM `==` on strings, assoc keys, config `$include`).
- `FindText` family is **4→1** (`findtext(haystack, needle, start, end)`); `CopyText` 3→1;
  `JoinText` 4→1; `SplitText` 5→1.
- `subtypesof(T)` compiles as `TypesOf(T)` followed by `Sub` (list minus value); therefore
  list arithmetic (`+`/`-`) must be implemented for lists, not just numbers.
- `sorttext` returns 1 ascending / -1 descending / 0 otherwise (case-insensitive).
- Sleep natives: per-proc countdown ticks; `GetProcSleepTicks` reads field +0x88 and returns
  value+1 clamped by +0x2D0; `GetSleepTicks` returns -1 sentinel when nothing sleeping;
  `SleepThread` is a **no-op stub** (no OS thread per sleeping proc; single scheduler).

## Tooling / harness
- `run_server.cmd [dmb] [ticks]` — headless "server": boot + `--serve N` scheduler ticks;
  logs `logs/server.out.log`, `logs/server.err.log`; prints BOOT/SERVE lines.
- `run_probes.cmd` / `run_probes.ps1` — 16-probe regression suite (PASS/FAIL).
- `--serve N` — mass error capture: per-proc errors logged, unique errors printed
  (`SERVE: n errors captured`, `SERVE-ERR:`), bounded 5000.
- `--boot`, `--disasm N`, `--exec N --args`, `--exec-seq`, `--lenient`, `--quiet`.
- `dd.exe` (console DreamDaemon) + `dm.exe` used as oracle; native inspection via
  Python + capstone on `byond/bin/libbyond.so` (ELF32; parse symtab directly, no objdump).
- Probe sources under `probe/` (math, lists, range, split, spatial, realmap, varinit,
  worldinit, builtin, waitfor, natives, barenew, ...).

## Round log (most recent first)
- R60: `[gvnewop]` diagnostic — GLOB `New` opcode traced at call-stack depth 5 then 11 with
  impossible chains (`disease/Copy`, `parallax/...`). Conclusion: call-stack accounting is
  broken (frames accumulate); the double GLOB is a symptom, not a DM-logic bug. Top next
  action: audit push/pop balance + implement whole-chain `sleep` suspension.
- R59: `set waitfor` implemented faithfully (flags bit 0x04 from dmb diff; async procs spawn
  independent tasks; deferred-call tasks + resume slot in `drain`). `master_Init` now 1 via
  the scheduler (previously inline), `pending` tasks drain.
- R58: located waitfor flag by compiling two dmbs differing only by `set waitfor = 0`
  (single-byte diff at proc flags: 0x00 vs 0x04). Found `Genesis` is
  `/world/proc/Genesis(tracy_initialized = FALSE)` at `code/game/world.dm:65`.
- R57: discovered `Master.Initialize` uses `set waitfor = 0` and starts with `sleep(10)`;
  the single boot yield was there. Explained all prior corruption.
- R55/56: bare `new` verified `/datum` against real BYOND; `GLOB` declares as
  `var/global/datum/controller/global_vars/GLOB`; only one creation site (`master.dm:130`).
- R50/51: fixed type-value decoding (tag 0x3E = typepath class id in var defaults) which
  cleared the `typecacheof` CRASH; implemented `IsSubPath` 0xF6. `world/New` reaches ok.
- R47: list arithmetic (`+`/`-`) — required because `subtypesof` = `TypesOf` + `Sub`.
- R41-43: recovered from an opcode-arm deletion incident; `git` introduced as mandatory.
  `.type` intrinsic fix made config `$include` + 399-entry registry work; boot to `world/New`.

## Repo hygiene (MANDATORY)
- `byond500` is a git repo. Commit at least once per round; never leave the working tree
  dirty across a structural edit.
- `runtime/src/main.rs.bak` is a historical backup; do not rely on it as current.
- `tools/_patch_*.py`, `tools/_recover_arms*.py`, `tools/_dedupe*.py` are historical
  recovery scripts. **Do not bulk-replay or region-replace** — that caused the worst
  incident in this project (deleted ~50 opcode arms). Use focused, brace-matched edits.

## Round update 2026-11-14 (evening) - SUBSYSTEM INITIALIZATION ACHIEVED

From `runtime-modular` (this is the active tree; `runtime/` is the old single-file reference):

- **Dynamic proc dispatch fixed**: dmb stores display names with spaces ("init subsystem") while proc paths use underscores; `dispatch.rs` now normalizes spaces->underscores for class/global path resolution, and `SetCache` is unwrapped recursively (nested receiver chains like `a.b.method()` no longer fall through to proc 0).
- **Class initializer procs implemented**: each class carries a generated initializer proc (profile516: u32 at entry+0x3E; narrow vgen>=516: tail_ids[2]). `run_initializers` walks the class chain parent->child and calls it at object creation, before `New()`. This fixes list/complex var defaults (`dependencies`, `dependents`, ...).
- **Narrow-profile class overrides fixed**: `overrides` = tail_ids[3] is now propagated (was hardcoded 0xFFFF), so child classes get their `var` overrides.
- **Opcode/stack fixes**: `CallStatement` (0x2a) now leaves its result (compiler emits `Pop` after); duplicate standalone 0x29 arm removed so virtual dispatch is single-sourced; `cache_index` (0xFFE4) implemented (`L[i] +=/-=/++/--`); `PushCache/PopCache` save/restore at stack index 0; `SetVarExpr` (0x35) leaves the value; `IsIn` (0xA9) implementations for Value(5)/Range(11) set the test flag; `IterLoad` kind 20 and assoc-key iteration; `KeyValueIter` (0x17E); `Text2File` (0x99); `ReplaceText` bounds; `OutputFormat` target pop; `EmptyList` sizes list; `Round`=floor; `RoundN`; `PowSquare`; `Clamp`; type predicates 0x13-0x17 (IsLoc/IsMob/IsObj/IsArea/IsTurf) set flag.
- **List model fixes**: `+=` in-place (aliases see appends), `|=` union, `&=` intersection, `-=`/Remove remove ONE (last) occurrence, `Add(a,b,...)` positional, `Find(item,start)`, `Splice(start,end,...)`; null renders as "" in text contexts.
- **parent_type** implemented for objects/typepaths (Frame carries class parents/tags).
- **Boot result**: `/world/Genesis` + `/world/New` ok, config loads with **0 unknown settings**, and `Master.Initialize` now executes the stage loop and calls `subsystem.Initialize()` - dozens of subsystems initialize (previously 0). A long boot measurement run is still being collected for final counts.
- **Differential harness** (`audit/probes_diff/run_diff.ps1`): **90/95 PASS** (controlflow 13/13, lists 22/22, math 18/18, objects 18/19 - only `.vars` alias view missing, strings 19/20).

Audit reports produced this round (see `audit/`):
`opcodes_missing.md` (389 declared opcodes; 208 no-arm, 116 used by tgstation), `semantics_suspects.md`, `intrinsics_missing.md` (list model analysis, AM_* coverage, world vars, nested SetCache), `builtins_missing.md` (216 canonical builtins ranked by source usage), `diff_results.md`.

Remaining known gaps are tracked in `docs/TODO.md` "Next" section.

## Round update 2026-11-14 (late) - SPATIAL MODEL (#1) IMPLEMENTED

Priority #1 from the plan is in: the runtime now has a real spatial model.

- **Data model**: turf grid `(x,y,z) -> turf object` loaded from the map RLE (`cell_turf`), reverse `turf -> (x,y,z)` map, world dims, and `loc`-chain based atom coordinates. Atom `x/y/z` are intrinsic reads (atoms only; `/datum` var named `x` still resolves to its own var), following `loc` up to the containing turf; non-turf / no-loc atoms read 0 like BYOND.
- **Opcode family implemented**: `GetStep 0x90`, `GetStepTo 0x91`, `GetStepAway 0x92`, `GetStepTowards 0x93`, `GetStepRand 0x94`, `GetDist 0x95` (max(dx,dy), ignores z, -1 same object, Infinity off-turf), `GetDir 0x96`, `Step 0x86` (flag result + moves loc), `LocatePos 0x5A` (null on bad/out-of-range coords), `Range 0x59`.
- **Spatial iteration** in `IterLoad 0x52`: kinds `6` (block corners), `7/8` (view/oview treated as range for now), `13` (range), `14` (orange), `19` (block 6-arg). `KeyValueIter 0x17E` and assoc kinds keep working.
- **Evidence**: `/world/Genesis` no longer dies at `GetStep 0x90` (now only the separate crafting-recipe CRASH remains); tg boot `subsystem_Init` went **41 -> 88** with `subsystem_fire=2`; initialized systems 79; differential harness unchanged at **90/95**.
- **Known limitation**: `range/block/view` currently scan every object and filter by coordinates (O(n) per call). Boot went from ~55k to ~6M proc-calls for the same 12 ticks, so a **spatial bucket index** (turf -> objects list, or a coarse grid) is required before this is playable/perf-sane.

Next after this (still `docs/TODO.md`): (2) reagent/list-object crash root cause + assoc list model; then FList 0xAC / remaining boot opcodes, crafting recipe CRASH, world vars, args, perf/spatial index.

## Mapped spatial probes and contents index

The BYOND 516.1667 mapped pack under `audit/probes_diff/spatial` passes 17/17
against a live DreamDaemon run. The expanded differential suite passes 107/112,
including the original 90/95. A 5×5×2 map exercises shared areas, nested and
off-map movables, coordinate and step functions, block traversal, range ordering,
and an opaque wall. The mob detour assertion accepts both equally short first
steps observed across live runs.

Direct contents are indexed by their location. The VM updates the index on
construction, `loc` assignment, stepping, and movable deletion. Spatial queries
use the turf grid and visit only relevant cells and contents. A synthetic run of
8,000 ranges and 8,000 views with 12,000 unrelated datums took 70.18 seconds with
the scan and 0.18 seconds with the index, returning 296,000 in both cases.

`tgstation.dmb --auto --boot --serve 12 --quiet` recorded 6,011,604 DM proc calls
with either implementation. The sequential scan and indexed runs took 116.84
and 140.12 seconds respectively. An earlier indexed run took 114.68 seconds.
The 12-tick benchmark showed no repeatable speedup. Both builds reached
`subsystem_Init=88`, `subsystem_fire=2`,
79 initialized subsystems and 4,682 captured errors. The printed distinct errors
include 78 reagent errors and two FList opcode sites. Genesis still reports
the crafting-recipe crash, and `/world/New` completes.

Further oracle coverage is needed for pathfinding costs and tie-breaking,
multi-obstacle visibility, movement callbacks, and replacement or stacked turfs.

## Boot triage and world state (2026-11-15)

- The original reagent trace showed a valid soymilk typepath (tag 0x20, class
  12972), a null registry and null lookup result. The inferred
  `istype(reagent)` check correctly rejected null. Proc-group `typesof` now
  returns callable proc references and the reduced registry probe passes.
  Global named calls also bind names through DMB parameter descriptors.
- The game passes the former crafting-recipe crash and now stops in Genesis
  at `IconBlend` (0x119, word 36). `/world/New` completes.
- FList passes five Windows BYOND checks. The world pack verifies the DMB
  name and map dimensions, tick lag and FPS, and a world-time delta of 3
  after `sleep(3)` at unit tick lag. Headless port is 0 and host is empty.
- The release suite passed 118/123, including all 17 spatial checks. The two
  existing failures are the `.vars` alias and HTML decode checks. Three
  baseline cases are excluded by the harness.
- The final 12-tick smoke reached 4,365 proc calls and no subsystem Initialize
  or fire calls. It recorded zero scheduler errors before initialization and
  still hit the Genesis error above. This run cannot establish reagent error
  clearance or a performance delta. The earlier named-call boot reached
  88 Initialize calls and two fire calls and capped the error log at 5,000,
  including reagent failures.

### Boot clock and Master completion

The fixed `--serve 12` run exits normally at tick 12. It reports
`world.time=6`, `tick_lag=0.5`, and the next scheduled wake at tick 20.
The Master initializer entered its initial `sleep(10)` before tick 0 was
drained. The old scheduler counted the delay as ticks, which explains why
earlier 12-tick runs reached subsystem initialization.

`--boot --until-mc 300 --serve 4` runs until Master.Initialize returns
normally or the 300-tick deadline is reached. It reports the completion
tick and wall time, and runs four more ticks after successful completion.

The milestone run reported Master completion at tick 21 (190.128 seconds),
despite the Genesis IconBlend error. `/world/New` completed. After the
four follow-up ticks, the run reported 7,594,536 proc calls,
`subsystem_Init=88`, `subsystem_fire=2`, and 80 subsystem completion
messages. The error buffer reached its 5,000-entry cap and its printed
summary contained 79 distinct reagent errors before truncation. This
single run is a boot milestone check. The earlier 12-tick wall times
cover a different amount of simulated time.

### Reagent registry trace

With `--boot-audit`, the first reagent rejection emits one
`AUDIT-REAGENT` snapshot with ordered initializer entries and ticks.
The tick-20 snapshot showed slot 653 (`chemical_reagents_list`) was null
and slot 650 (`chemical_reactions_list`) already held one entry. The
lookup key had tag 0x20 and class ID 12972. The chain was
Master.Initialize → init_subsystem → reagents.Initialize →
build_chemical_reactions_lists → _stack_trace.

The tick-0 managed initializer sequence ended at
`InitGlobalicon_holographic_window`, where Genesis returned the 0x119
error. Neither `InitGlobalchemical_reagents_list` nor its builder ran
before the rejection. This establishes skipped initialization as the
first failure, with no populated registry to test key equality against.
Preserve initializer order while implementing the icon path.

Object interpolation passed all three added BYOND 516 oracle checks,
including nameless datums, mutable atom names, and articles. The expanded
differential suite passed 121/126, preserving the 118 prior passes.

The tick-0–25 audit still captured 7,909 errors, including 2,225 reagent
errors. Exact-text fingerprints rose from 2,144 to 3,705 as object
rendering exposed distinct reaction types and port names. Grouping
by subsystem call prefix and the direct `_stack_trace` caller yields
20 clusters before and after. Genesis still returns the IconBlend error.

### Runtime error containment

BYOND 516 returned the failing proc's current `.` on a null member read.
Callers continued after both a null read and an explicit CRASH, including
inside a proc-group initializer loop. The runtime now logs the failing
frame and resumes its caller with that frame's implicit return value.
The same boundary applies to a frame that fails after resuming from sleep.
An interpreter error such as an unimplemented opcode is still logged
when contained. Boot entry points receive the world object as `src`.

The live oracle probe matched all three return values and all six error
messages in order. The differential suite passed 124/129, preserving all
121 previous pass cases.

The 26-tick game run reported Genesis and World/New returning, with 88
subsystem Initialize calls and two fires. The audit now includes errors
before the scheduler starts. It captured 12,387 errors across 3,703
fingerprints and 28 call-chain clusters. The reagent cluster still has
2,225 errors and 2,225 fingerprints.

At tick 0, `/datum/controller/global_vars/Initialize` failed with
`Cannot read null.len` before any managed initializer was entered. The
initializer calculates its expected proc count from `vars.len` and the
derived controller variable list before the loop. The runtime still lacks
the BYOND `.vars` intrinsic. The managed holographic and reagent
initializers therefore have no entry or return events in this run.
At tick 20 the first reaction lookup saw slot 653 null, length zero, and
no equal key. This run still provides no populated registry to test
associative key behavior against.


## Round update 2026-11-15 (byond500) - BYOND `.vars` + imported Sol runtime

This round imported Sol's handover runtime (handover repo commit `edce3f9`, adding
containment, mapped spatial suite, world state, FList, named-argument calls, contents
index, boot audit) into `byond500/runtime-modular`, then implemented the next blocker
from the handover TODO: the BYOND **`.vars`** intrinsic.

### `.vars` intrinsic (oracle-verified)
- `.vars` returns a live associative list: DM-declared vars in declaration order, then
  the class's built-in vars (datum order `tag,type,parent_type,vars`; obj 72 builtins,
  mob 80, turf 57, area 50, world 37 - exact order captured from dd.exe 516.1667).
- It is a proxy list: reads/writes alias the object's real vars; writing to a previously
  fetched list still writes through; writes to undeclared names raise BYOND's
  `Undefined variable /path/var/name` runtime error; `world.vars` supported.
- Evidence: `probe/varsprobe` (realmap-backed, 21 fields incl. nested/live writes,
  world/turf/area/obj/mob keys, unknown-name behavior). Output is identical to real
  BYOND except a trailing blank line; see `oracle_vars_dd.txt` / `ours_vars.txt`.
- Also fixed: `text2file` with a relative dmb path resolved to `/file` (base_dir now
  falls back to cwd), and atom default `dir = SOUTH (2)`.

### Differential suite
`audit/probes_diff/run_diff.ps1 -ReuseOracle`: **125/129 PASS** (imported baseline was
124; the previously failing `.vars` alias check now passes). The remaining failure is
the pre-existing HTML-decode case; 3 cases are excluded baselines.

### tgstation boot audit (real dmb, `--boot --until-mc 300 --serve 4 --boot-audit`, 250.5 s)
- Managed global initializers now RUN (`.vars.len` no longer null): the tick-20
  `AUDIT-REAGENT` snapshot shows `chemical_reagents_list` len/assoc_count **903**,
  `equal_key=true`, reactions list populated - the reagent cluster is **0 errors**
  (previously 2,225).
- 156/156 subsystems audited: **155 initialized=true**, only `tts` false.
- `/world/Genesis` still crashes (IconBlend 0x119); `/world/New`/Master complete.
- New boot-path error classes (ranked): `Cannot read null.<var>` 6,092 (mostly
  `area_has_base_lighting` 2401, `_listen_lookup` 2384, `order` 1183 - lighting/DCS/
  element systems downstream of missing init), unimplemented opcodes `0x2d` 2,401
  (`/turf/open/AfterChange`), `0xcc` 1,068 (`_SendSignal`), `0xb7` 771
  (`GetIdFromArguments`), element/asset/sign/greyscale warnings. These are the next
  targets; icon/resource system remains the Genesis blocker.

### Repo state
`byond500` is the working tree; the `byond500-handover` folder is Sol's copy and was
not modified. Changes are in commits after `f94f827`.
