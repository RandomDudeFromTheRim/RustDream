# /tg/station boot catalogue — 2026-11-19

Runtime at `19f1abb`, tgstation `d00bafbf740` (`-DCBT`, MetaStation), both engines on the same
`tgstation.dmb`. Client side is out of scope here.

## Runs

| | RUSTyond | dd.exe 516.1667 (oracle) |
|---|---|---|
| Command | `byond-dmb.exe tgstation.dmb --auto --boot --until-mc 3000 --serve 600 --quiet --boot-wall-limit 1200 --error-sites` | `dd.exe tgstation.dmb -trusted -invisible`, killed after 420 s |
| Result | MC initialized at tick 142, 183 s wall; 600 serve ticks; exit 0 | **Crashed in `navmap_pathfinder.dll`** (unhandled `0xe06d7363`, `navmap_update_ffi`) right after `Ore Generation` init. Never reached MC completion |
| Runtime errors | **16,780 at 1,633 sites** (1,015 sites / 15,875 errors before MC completes) | **0** in `runtime.log` up to the crash |
| Native libs | `rust_g64.dll`; navmap via `byond:` is unsupported, so tg falls back to the DM baker | 32-bit `rust_g.dll`, `navmap_pathfinder.dll` |
| Mapping | Station 8 s, Lavaland 5 s, 22/43 lava ruins, 0/86 space ruins | Station 0.76 s, Lavaland 0.41 s, 22/43, 0/86 |
| Atoms init | (in the 183 s total) | 15.5 s |
| Peak RSS | ~5.0 GB | — |

The oracle covers subsystem init through Atoms, Persistence, Assets, Wardrobe, Traitor and Ore
Generation, which is where almost every RUSTyond site fires (`first_tick` 140). A dd.exe run that
gets past Navmap (disable the native navmap, or a 32-bit fix) is needed to cover later init and the
serve phase.

RUSTyond itself didn't panic. The only panics were 58 inside rust_g's iconforge (see A10).

Raw logs from this session (scratchpad, not durable): `rust_boot.out` (contains the `ERROR-SITE`
JSON), `rust_boot.err`, `dd_boot.err`; tg's own logs are in `tgstation/data/logs/2026/11/19/`
(`round-11.47.41` = RUSTyond, `round-13.51.14` = dd.exe; the names differ by the timezone bug, A7).

## A. Root-cause bugs (verified with probes against dd.exe unless marked)

Ordered by estimated blast radius. Probe sources are at the end.

### A1. Mob type paths in class var defaults, overrides and globals aren't remapped — wrong class — **FIXED**

**Fixed (uncommitted):** `remap_mob_type()` in `src/runtime/state.rs` is applied to the var table
(`main.rs`, defaults and globals), class overrides, and `switch` exact-case constants
(`execute.rs`, opcode `0x78` and the range-switch form). The probe is `tests/probes_diff/mobtype`:
3/3 pass, and all 3 fail on the old build. On the tg dmb, all 696 mob-type table entries resolve
to `/mob…` classes (`DM_DEBUG_LAYOUT=1` now prints this check). Suite 342/347 (2 known `textmath`
failures, 3 N/A).

Boot after the fix: MC at tick 133 (182 s); 14,797 errors at 1,628 sites, down from 16,780. Gone:
1,957 `cmp.dm:34`, 311 POI `Incorrect target type`, every wrong-class mob spawn (`undefined proc
.../reagents/death()` etc.), `Tried to insert organ into non-carbon`, `trap_path`, an instruction
budget hit in `space_transition.dm:93`, 2,322 errors in all. 143 new errors come from real humans
now running more code: `dna.dm:676` Text2NumRadix 104×, mutant bodypart overlays.

**Not downstream after all**, so these are still open as separate bugs:
- `grant_language` `call depth exceeded` (210 → 241).
- The 9 "signal overridden" warnings (2,072 → 2,058).

Separate gap found while probing: **var edits on compiled-map instances aren't applied at all**
(`/obj/holder{name = "edited"}` keeps its class defaults). tg loads maps at runtime, so it isn't
affected.

Original diagnosis:

Tag `0x08` (mob type) values carry an index into the DMB's **mob-type table**, not a class id.
Bytecode pushes (`0x60`, `execute.rs:1500`) and map instances (`layout.rs:572`) remap them through
`mob_classes`. The class-default builder (`main.rs:1217-1243`, duplicated at `:1701`) and the
global var table don't, so `var/x = /mob/living` resolves to an unrelated class.

Probe `s`/`r`: dd.exe `/mob/living` everywhere; RUSTyond `var=/datum/z1 init=/datum/z1 glob=/datum/z1`.
Only `/mob` and its subtypes break. Literals and default args are fine.

TG consequences seen in the boot:
- `/datum/point_of_interest/mob_poi.poi_type = /mob` reads as `/datum/action/innate/deploy_shell`:
  **311×** `Incorrect target type provided to /datum/point_of_interest/New`, and the POI with a null
  target then gives **1,957×** `Cannot read null.name` in `cmp_name_asc` (`cmp.dm:34`), the top site.
- `new mob_type` in mob spawners builds the wrong class: a corpse "Nameless Intern" is a
  `/datum/controller/subsystem/processing/reagents`, giving 35× `undefined proc or verb
  .../reagents/death()`, `cure_husk()`, `equip_to_slot_or_del()` (`mob_spawn.dm`, `outfit.dm`).
- Probably downstream (re-check after the fix): 210× `call depth exceeded` in `grant_language`
  (`atoms_movable.dm:1631/1643/1683`), and 9 signals × 142× `... overridden. Use override = TRUE`
  (`addtrait/removetrait no_mirror_reflection`, `parent_qdeleting`, `atom_updated_icon`, ...), all
  on the human dummy.

### A2. `json_encode` renders type paths as null

Probe `s`: `json_encode(list(/mob/living = 1, /obj = 2))` gives dd.exe `{"/mob/living":1,"/obj":2}`
and RUSTyond `{"0":2}` (both keys collapse). `json_encode(list(/obj, /turf))` gives `[null,null]`.
TG json-encodes type lists widely (tgui data, GAGS, assets, persistence). No boot site names it
directly, so the damage is silent.

### A3. `list.Insert(i, list(...))` doesn't splice

dd.exe inserts the argument's *elements*; RUSTyond inserts the list itself (probe `u`). `L += list(x)`
is correct. This breaks every `BINARY_INSERT_DEFINE` / `BINARY_INSERT` user:
- **SSmovement**: `sorted_buckets` gets `list(list(time, bucket))`, so `fire()` errors on every
  tick with `type mismatch: cannot compare /list (/list) to <world.time>` (`movement.dm:45/107`,
  ~600 errors). **No movement loop runs** (thrown items, conveyor/pathing, mob AI movement).
- `_movespeed_modifier.dm:89` `list index out of bounds` (326×), so movespeed modifiers are lost.
- Likely `sort_instance.dm:106/159` and `_lists.dm:595` OOB (112+) and the POI binary insert.

### A4. `Insert` after an assoc set on the same list goes out of bounds

Probe `w`: `L.Insert(length(L), o); L[o] = n` in a loop. dd.exe gives 3 entries; RUSTyond raises `list
index out of bounds` on the third insert (positional length and assoc storage disagree).
TG: `ore_generation.dm:49`, so **SSore_generation initializes "with errors"** (RUSTyond only).

### A5. Class-default list overrides read back as unrelated type paths (large dmb only)

Not reproduced in a 30-class probe (`t`), so this is scale- or layout-dependent. In tg, list overrides
like `/obj/item/gun.attack_verb_continuous = list("strikes", ...)` arrive as type paths:
- `string_list()` 464×: `[rustyond] call to Join() on unsupported value /obj/item/clothing/suit/hooded/explorer`
  (`items.dm:246-250`). The two values are exactly the keys of a `pick_weight(list(explorer = 18,
  goliath = 2))` in `mining_corpses.dm:199`, so a list slot or list id is being aliased.
- Vending: `products`/`product_records` arrive as `/area/shuttle/escape/brig`, `/datum/component/pinata`
  (Cut/Copy 156×, `inventory.dm:21/72/100/101`), so **vendors are empty**.
- Energy guns: `ammo_type = list(...)` gives `null.fire_sound`/`null.e_cost` (49×, `energy.dm`).
- `food_reagents.dm:132` Copy on `/datum/design/...` (25×), `sleepers.dm:73`.

Next step: dump one affected class's `var_list`/`overrides` entries and the initializer proc for
`/obj/item/gun`. Check the `!= 0xFFFF` sentinels in `main.rs:1217/1231` too, which are 16-bit
sentinels applied to 32-bit large-mode ids.

### A6. `/world/Error` is never called for runtime errors

tg's `runtime.log` from the RUSTyond run holds none of the 16,780 errors. dd.exe routes runtime errors
through `/world/Error` (tg's error handler, which also does dedup/throttling and `stack_trace`
bookkeeping). Unverified by probe, but evident from the log.

### A7. `world.timeofday` / `time2text` use UTC instead of local time

dd.exe logs `World loaded at 13:51:14!` (local, UTC+2) and names the round folder `round-13.51.14`.
RUSTyond logs `World loaded at 11:47:41!` and uses `round-11.47.41`. Timings also have whole-second
resolution (`Loaded Station in 8s!` vs `0.75625s!`), a known item.

### A8. `area.z` is 0 for some mapped areas

266× `## WARNING: No z found for <area>` (`areas.dm:395`, `reg_in_areas_in_z`) on Lavaland and
ruin areas. dd.exe gives 0. Not yet probed.

### A9. `locate("tag")` without brackets returns null (known)

`get_armor_by_type()` does `locate(replacetext("[type]", "/", "-"))`, giving **312×** `Attempted to get
an armor type that did not exist!` (`_armor.dm:21`). Every atom whose armor is looked up gets none.

### A10. Empty GAGS colour strings reach rust_g, which then panics

58× `Panic during function execution: called Option::unwrap() on a None value` (iconforge
`gags.rs:390`), caught by rust_g and CRASHed at `greyscale.dm:79`. The input is
`GetColoredIconByType(/datum/greyscale_config/stationary_canister_overlays, "")`: `greyscale_colors`
is empty on canisters/tanks. This is RUSTyond-side, likely downstream of A5 or a colour-list Join.

## B. Unimplemented opcodes (all RUSTyond-only)

| Opcode | Name | Errors | Sites (tg) |
|---|---|---:|---|
| `0x15F` | SpliceText | 2,813 | `_design.dm:93`, `research_designs.dm:67`, `paintable_decals.dm:150`; downstream 1,251× `Invalid sprite_name ""` and 418× `paintable_decals.dm:67 cannot read from list`; design/decal/vending spritesheets empty |
| `0x5C` | Flick | 1,705 | `vent_pump.dm:213/216/222`, `effects_sparks.dm:39`, `mess.dm:397` |
| `0x186` | Sign | 660 | `maths.dm:59` (`get_line`), `cmp.dm:127`, `raptor_color.dm:45` |
| `0x18B` | ValuesCutUnder | 489 | `gas_mixture.dm:79` (atmos garbage collection) |
| `0xE5` | Viewers | 201 | `reactions.dm:242`, `carbon_defense.dm:128` (fires every tick post-MC) |
| `0x18A` | ValuesDot | 180 | `gas_mixture.dm:86/95` (heat capacity) |
| `0xB0` | Index | 140 | `icons.dm:878` (+140× `new` on `type36` at `icons.dm:862`) |
| `0x158` | Text2NumRadix | 110 | `paintable_decals.dm:158` |
| `0x161` | RgbEx | 76 | `_eyes.dm:384/474` |
| `0x151` | ReplaceTextChar | 75 | `time.dm:5` (post-MC) |
| `0x164` | Gradient | 54 | `icons.dm:312` |
| `0x14B` | Sha1 | 19 | `say.dm:147` |
| `0x178` | RefCount | 19 | `garbage.dm:185` (GC hard-delete checks) |
| `0x176` | FloatMod | 9 | `living_update_icons.dm:52`, `shuttle_move.dm:47` |
| `0x183` | Cos2 | 2 | `beam.dm:243` |
| `0x155` | SpanTextChar | 1 | `requests_console.dm:435` |
| `0x098` | Shell | 1 | `shell.dm:31` |

## C. Unimplemented built-in types and procs

| Gap | Errors | Effect |
|---|---:|---|
| `/sound` (`new /sound`) | ~470 | `sound.dm:37/193`, `_looping_sound.dm:205` (+120× `null.channel`), `sound_token.dm` (+18× `null.repeat`), achievements: no sounds play |
| `/matrix` (transform is null) | 594 | `null.Translate()` 449× (`light_overlay.dm:69`, `crowbar.dm:375`), `null.Scale()` 144×, `null.Turn()` |
| `/generator` | 23 | particles in `smoke.dm`, `fire.dm` |
| `atom.filters` | 115 | `datum.dm:487` `filters[name]`: cannot read from list |
| `/world/Profile()` behind `..()` | 10 | `world.dm:524` |
| `world.GetConfig`/`SetConfig` | 4 | `admin_ranks.dm:268`, `stickyban.dm:406`, `debugger.dm:21`, `lua.dm:41` |
| byondapi (`byond:` call_ext) | — | navmap native disabled; tg falls back to the DM baker (`Navmap bake cache rejected ... invalid manifest`) |
| `/icon` from generated spritesheet files | ~12 | post-MC `cannot read icon resource data/spritesheets/*.png`, `Failed to strip ...` (asset pipeline; partly downstream of SpliceText) |

## D. Smaller or unsorted (RUSTyond-only, not yet root-caused)

- `get_accessories() not overriden on /datum/bodypart_overlay/simple/body_marking/moth` 28×; `null.icon`/`null.color_src`/`get_image() without sprite_datum` on mutant bodypart overlays: probably sprite accessory lists (A1/A5).
- `Incompatible element /datum/element/decal/blood` on organs 53×: `blood.dm:35` `null.Scale()` (matrix) first.
- `Cannot add wildcards ... to the simple bot ID card` 25×: access lists.
- `Cannot execute null.Find()` `blackbox.dm:274` 31×; `null.datatype_ui_data()` `port.dm:116` 14×; `null.is_centcom` 4×; `Wire holder is not of the expected type!` 3×; `Division by zero` `legacy_spritesheet.dm:202` 2×.
- `addMachineryMember: Nonexistent ... gasmix` 17×; `components_base.dm:221` OOB 17×.
- `atom_materials.dm:483` / `generic.dm:125` `generate_new_with_multipliers()` on null 74×; `atom_materials.dm:205` OOB 31×.

## E. Tooling and performance notes

- `--error-sites` keys sites on the full message, so messages that embed values (`cannot compare
  /list to 100.5`) produce one "site" per tick. About 600 of the 618 post-MC sites are A3. Normalise
  numbers in the key, or key on file:line plus message template.
- Speed: map load is ~10× slower than dd.exe (8 s vs 0.76 s station) and MC init takes 183 s.
  Memory peaks at ~5 GB RSS by Navmap init (12 z-levels at ~240 MB each).
- dd.exe opens a network port even with `-invisible`. For oracle runs, pass a fixed local port and
  firewall it, or add `-close`/a reboot hook.

## Suggested order

1. A1 (mob type remap): one fix, removes the top two sites and probably the recursion and signal spam.
2. A3 + A4 (list Insert semantics), which restores SSmovement, movespeed and ore generation.
3. A5 (list overrides in the large dmb), which restores vendors, guns and item verbs.
4. A2, A6, A7, A8, A9: each small, all silent-correctness issues.
5. Opcode batch B (SpliceText, Flick, Sign, ValuesCutUnder/ValuesDot, Viewers first), then `/matrix`, `/sound`.
6. Re-run both engines. Get dd.exe past Navmap so the serve phase has an oracle.

## Probe sources

All compiled with `dm.exe` and run under both engines (`dd.exe X.dmb -trusted`, `byond-dmb.exe
X.dmb --auto --boot --quiet`).

```dm
// s: mob type paths in defaults/globals, json_encode of types   (A1, A2)
/datum/z1
/datum/z2
/mob/living
/datum/a
	var/m = /mob/living
	var/list/l = list(/mob/living)
var/global/g = /mob/living
/proc/f(x = /mob/living)
	return x
/world/New()
	var/datum/a/x = new
	world.log << "S var=[x.m] init=[initial(x.m)] list=[x.l[1]] glob=[g] arg=[f()] lit=[/mob/living]"
	world.log << "S json=[json_encode(list(/mob/living = 1, /obj = 2))] json2=[json_encode(list(/obj, /turf))]"
	del src
// dd:  S var=/mob/living init=/mob/living list=/mob/living glob=/mob/living arg=/mob/living lit=/mob/living
//      S json={"/mob/living":1,"/obj":2} json2=["/obj","/turf"]
// ry:  S var=/datum/z1 init=/datum/z1 list=/mob/living glob=/datum/z1 arg=/mob/living lit=/mob/living
//      S json={"0":2} json2=[null,null]
```

```dm
// u: Insert with a list argument   (A3)
/world/New()
	var/list/B = list(list(1, "a"))
	B.Insert(1, list(list(0, "z")))
	world.log << "U ins len=[B.len] first=[islist(B[1]) ? B[1][1] : "-"] inner=[islist(B[1]) && islist(B[1][1]) ? "nested" : "flat"]"
	del src
// dd:  U ins len=2 first=0 inner=flat
// ry:  U ins len=2 first=/list inner=nested
```

```dm
// w: Insert after assoc set   (A4)
/obj/v
/world/New()
	var/list/L = list()
	for(var/i in 1 to 3)
		var/obj/v/o = new
		L.Insert(length(L), o)
		L[o] = i * 10
		world.log << "W [i] len=[L.len]"
	del src
// dd:  W 1..3 len=1..3
// ry:  W 1 len=1, W 2 len=2, runtime error: list index out of bounds
```

Probe `t` (subtype `var/list` overrides with `list("strikes", "hits")` on `/obj/item/gun`) agrees
on both engines, which is why A5 is marked scale-dependent.
