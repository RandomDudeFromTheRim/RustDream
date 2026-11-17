# Boot audit

The run processed scheduler ticks 0–25. Fingerprints are exact emitting proc and error text. The Genesis error is logged separately before the scheduler starts.

BOOT /world/Genesis error: unimplemented opcode 0x119 at word 36
BOOT /world/New ok result=0 (tag 0x00)
ACTIVITY: proc_calls=7594536 master_Init=1 sub_any=4087956 subsystem_Init=88 subsystem_fire=2 now=26 pending=3
CLOCK world_time=13 tick_lag=0.5 next_wake=Some(40)
AUDIT total=7909 distinct=2144
AUDIT-FIRE {"/datum/controller/subsystem/lighting/fire", "/datum/controller/subsystem/machines/fire"}

## Top 20 fingerprints

1. **2401 occurrences.** First tick 20, proc `/turf/open/AfterChange`.
   unimplemented opcode 0x2d at word 58
   Args: ['tag=0x00 data=0 value="" class=None', 'tag=0x0a data=23405 value="/turf/open/space/basic" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/overmap/Initialize → /datum/controller/subsystem/overmap/proc/create_map → /turf/open/space/ChangeTurf → /turf/open/ChangeTurf → /turf/ChangeTurf

2. **567 occurrences.** First tick 20, proc `/datum/asset_cache_item/New`.
   CRASH: invalid asset sent to asset cache
   Args: ['tag=0x06 data=394425 value="icon_ref_map.json" class=None', 'tag=0x06 data=394423 value="data/icon_ref_map.json" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/early_assets/Initialize → /proc/load_asset_datum → /datum/asset/New → /datum/asset/json/register → /datum/asset_transport/proc/register_asset

3. **339 occurrences.** First tick 20, proc `/proc/_stack_trace`.
   CRASH: type41 port attempted to be set to an incompatible datatype! (target datatype to set: any)%//%["code/modules/wiremod/core/port.dm",96]%//%
   Args: ['tag=0x06 data=404533 value="type41 port attempted to be set to an incompatible datatype! (target datatype to set: any)" class=None', 'tag=0x06 data=81856 value="code/modules/wiremod/core/port.dm" class=None', 'tag=0x2a data=1119879168 value="96" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/assets/Initialize → /proc/load_asset_datum → /datum/asset/New → /datum/asset/json/register → /datum/asset/json/circuit_components/generate → /atom/New → /datum/controller/subsystem/atoms/proc/InitAtom → /obj/item/circuit_component/Initialize → /obj/item/circuit_component/firealarm/populate_ports → /obj/item/circuit_component/proc/add_output_port → /datum/port/New → /datum/port/proc/set_datatype

4. **298 occurrences.** First tick 20, proc `/proc/_stack_trace`.
   CRASH: All greyscale json configuration files should be located within 'code/datums/greyscale/json_configs/'%//%["code/datums/greyscale/_greyscale_config.dm",64]%//%
   Args: ['tag=0x06 data=42792 value="All greyscale json configuration files should be located within \'code/datums/greyscale/json_configs/\'" class=None', 'tag=0x06 data=42788 value="code/datums/greyscale/_greyscale_config.dm" class=None', 'tag=0x2a data=1115684864 value="64" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/processing/greyscale/Initialize → /datum/greyscale_config/New

5. **210 occurrences.** First tick 20, proc `/icon/proc/Blend`.
   unimplemented opcode 0x119 at word 36
   Args: ['tag=0x06 data=2110 value="#FFFFFF" class=None', 'tag=0x2a data=1065353216 value="1" class=None', 'tag=0x2a data=1065353216 value="1" class=None', 'tag=0x2a data=1065353216 value="1" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/processing/fishing/Initialize

6. **140 occurrences.** First tick 20, proc `/proc/icon2base64`.
   unimplemented opcode 0x28 at word 7
   Args: ['tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/processing/fishing/Initialize

7. **103 occurrences.** First tick 20, proc `/proc/_stack_trace`.
   CRASH: Invalid reagent found in type41 required_reagents: /datum/reagent/water%//%["code/_globalvars/lists/reagents.dm",148]%//%
   Args: ['tag=0x06 data=391975 value="Invalid reagent found in type41 required_reagents: /datum/reagent/water" class=None', 'tag=0x06 data=3241 value="code/_globalvars/lists/reagents.dm" class=None', 'tag=0x2a data=1125384192 value="148" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/processing/reagents/Initialize → /proc/build_chemical_reactions_lists

8. **66 occurrences.** First tick 20, proc `/datum/controller/subsystem/processing/dcs/proc/GetIdFromArguments`.
   unimplemented opcode 0xb7 at word 236
   Args: ['tag=0x28 data=86677 value="type40" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/wardrobe/Initialize → /datum/controller/subsystem/wardrobe/proc/load_storage_contents → /atom/New → /datum/controller/subsystem/atoms/proc/InitAtom → /obj/item/storage/belt/Initialize → /obj/item/storage/Initialize → /obj/item/storage/belt/utility/chief/full/PopulateContents → /datum/controller/subsystem/wardrobe/proc/provide_type → /atom/New → /datum/controller/subsystem/atoms/proc/InitAtom → /obj/item/screwdriver/power/Initialize → /obj/item/screwdriver/Initialize → /datum/proc/_AddElement → /datum/controller/subsystem/processing/dcs/proc/GetElement

9. **59 occurrences.** First tick 20, proc `/proc/_stack_trace`.
   CRASH: Incompatible /datum/component/connect_loc_behalf assigned to a /datum/component/edible! args: [null,null]%//%["code/datums/components/_component.dm",50]%//%
   Args: ['tag=0x06 data=404962 value="Incompatible /datum/component/connect_loc_behalf assigned to a /datum/component/edible! args: [null,null]" class=None', 'tag=0x06 data=15112 value="code/datums/components/_component.dm" class=None', 'tag=0x2a data=1112014848 value="50" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/processing/fishing/Initialize → /atom/New → /datum/controller/subsystem/atoms/proc/InitAtom → /obj/item/fish/Initialize → /obj/item/fish/proc/update_size_and_weight → /obj/item/fish/proc/make_edible → /datum/proc/_AddComponent → /datum/component/New → /datum/component/proc/_JoinParent → /datum/component/edible/RegisterWithParent → /datum/proc/_AddComponent → /datum/component/New

10. **56 occurrences.** First tick 20, proc `/proc/_stack_trace`.
   CRASH: type41 (/datum/controller/subsystem/atoms) called LateInitialize but has nothing on it!%//%["code/game/atom/atoms_initializing_EXPENSIVE.dm",170]%//%
   Args: ['tag=0x06 data=408286 value="type41 (/datum/controller/subsystem/atoms) called LateInitialize but has nothing on it!" class=None', 'tag=0x06 data=91326 value="code/game/atom/atoms_initializing_EXPENSIVE.dm" class=None', 'tag=0x2a data=1126825984 value="170" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /atom/proc/LateInitialize

11. **53 occurrences.** First tick 20, proc `/datum/component/infective/Initialize`.
   unimplemented opcode 0x149 at word 36
   Args: ['tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x2a data=0 value="0" class=None', 'tag=0x2a data=1092616192 value="10" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/processing/fishing/Initialize → /atom/New → /datum/controller/subsystem/atoms/proc/InitAtom → /obj/item/fish/Initialize → /obj/item/fish/proc/update_size_and_weight → /obj/item/fish/proc/make_edible → /datum/proc/_AddComponent → /datum/component/New

12. **53 occurrences.** First tick 20, proc `/proc/_stack_trace`.
   CRASH: Incompatible /datum/component/connect_loc_behalf assigned to a /datum/component/infective! args: [null,null]%//%["code/datums/components/_component.dm",50]%//%
   Args: ['tag=0x06 data=404958 value="Incompatible /datum/component/connect_loc_behalf assigned to a /datum/component/infective! args: [null,null]" class=None', 'tag=0x06 data=15112 value="code/datums/components/_component.dm" class=None', 'tag=0x2a data=1112014848 value="50" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/processing/fishing/Initialize → /atom/New → /datum/controller/subsystem/atoms/proc/InitAtom → /obj/item/fish/Initialize → /obj/item/fish/proc/update_size_and_weight → /obj/item/fish/proc/make_edible → /datum/proc/_AddComponent → /datum/component/New → /datum/component/proc/_JoinParent → /datum/component/infective/RegisterWithParent → /datum/proc/_AddComponent → /datum/component/New

13. **47 occurrences.** First tick 20, proc `/datum/asset/spritesheet_batched/proc/insert_icon`.
   CRASH: Invalid sprite_name "" given to insert_icon()! Providing non-strings will break icon generation.
   Args: ['tag=0x06 data=0 value="" class=None', 'tag=0x29 data=87216 value="type41" class=Some("/datum/universal_icon")', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/assets/Initialize → /proc/load_asset_datum → /datum/asset/New → /datum/asset/spritesheet_batched/register → /datum/asset/spritesheet_batched/fish/create_spritesheets

14. **39 occurrences.** First tick 20, proc `/proc/_stack_trace`.
   CRASH: Invalid reagent found in type41 required_reagents: /datum/reagent/consumable/sugar%//%["code/_globalvars/lists/reagents.dm",148]%//%
   Args: ['tag=0x06 data=391939 value="Invalid reagent found in type41 required_reagents: /datum/reagent/consumable/sugar" class=None', 'tag=0x06 data=3241 value="code/_globalvars/lists/reagents.dm" class=None', 'tag=0x2a data=1125384192 value="148" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/processing/reagents/Initialize → /proc/build_chemical_reactions_lists

15. **35 occurrences.** First tick 20, proc `/proc/_stack_trace`.
   CRASH: Invalid reagent found in type41 required_reagents: /datum/reagent/consumable/cream%//%["code/_globalvars/lists/reagents.dm",148]%//%
   Args: ['tag=0x06 data=391926 value="Invalid reagent found in type41 required_reagents: /datum/reagent/consumable/cream" class=None', 'tag=0x06 data=3241 value="code/_globalvars/lists/reagents.dm" class=None', 'tag=0x2a data=1125384192 value="148" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/processing/reagents/Initialize → /proc/build_chemical_reactions_lists

16. **35 occurrences.** First tick 20, proc `/proc/_stack_trace`.
   CRASH: Invalid reagent found in type41 required_reagents: /datum/reagent/toxin/plasma%//%["code/_globalvars/lists/reagents.dm",148]%//%
   Args: ['tag=0x06 data=392352 value="Invalid reagent found in type41 required_reagents: /datum/reagent/toxin/plasma" class=None', 'tag=0x06 data=3241 value="code/_globalvars/lists/reagents.dm" class=None', 'tag=0x2a data=1125384192 value="148" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/processing/reagents/Initialize → /proc/build_chemical_reactions_lists

17. **28 occurrences.** First tick 20, proc `/proc/_stack_trace`.
   CRASH: Invalid reagent found in type41 required_reagents: /datum/reagent/blood%//%["code/_globalvars/lists/reagents.dm",148]%//%
   Args: ['tag=0x06 data=391971 value="Invalid reagent found in type41 required_reagents: /datum/reagent/blood" class=None', 'tag=0x06 data=3241 value="code/_globalvars/lists/reagents.dm" class=None', 'tag=0x2a data=1125384192 value="148" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/processing/reagents/Initialize → /proc/build_chemical_reactions_lists

18. **28 occurrences.** First tick 20, proc `/proc/_stack_trace`.
   CRASH: Invalid reagent found in type41 required_reagents: /datum/reagent/oxygen%//%["code/_globalvars/lists/reagents.dm",148]%//%
   Args: ['tag=0x06 data=392980 value="Invalid reagent found in type41 required_reagents: /datum/reagent/oxygen" class=None', 'tag=0x06 data=3241 value="code/_globalvars/lists/reagents.dm" class=None', 'tag=0x2a data=1125384192 value="148" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/processing/reagents/Initialize → /proc/build_chemical_reactions_lists

19. **26 occurrences.** First tick 20, proc `/proc/_stack_trace`.
   CRASH: Invalid reagent found in type41 required_reagents: /datum/reagent/consumable/ice%//%["code/_globalvars/lists/reagents.dm",148]%//%
   Args: ['tag=0x06 data=392174 value="Invalid reagent found in type41 required_reagents: /datum/reagent/consumable/ice" class=None', 'tag=0x06 data=3241 value="code/_globalvars/lists/reagents.dm" class=None', 'tag=0x2a data=1125384192 value="148" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/processing/reagents/Initialize → /proc/build_chemical_reactions_lists

20. **25 occurrences.** First tick 20, proc `/proc/_stack_trace`.
   CRASH: Invalid reagent found in type41 required_reagents: /datum/reagent/consumable/milk%//%["code/_globalvars/lists/reagents.dm",148]%//%
   Args: ['tag=0x06 data=391945 value="Invalid reagent found in type41 required_reagents: /datum/reagent/consumable/milk" class=None', 'tag=0x06 data=3241 value="code/_globalvars/lists/reagents.dm" class=None', 'tag=0x2a data=1125384192 value="148" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None', 'tag=0x00 data=0 value="" class=None']
   Callers: /datum/controller/master/Initialize → /datum/controller/master/proc/init_subsystem → /datum/controller/subsystem/processing/reagents/Initialize → /proc/build_chemical_reactions_lists

## Reagent messages

841 distinct proc/message pairs, 2225 observations. 78 match the pre-fix printed log verbatim, and 79 match the previous milestone run. Both older logs truncate their printed errors.

- Tick 20 · CRASH: Invalid reagent found in type41 required_reagents: /datum/reagent/consumable/soymilk%//%["code/_globalvars/lists/reagents.dm",148]%//%
- Tick 20 · CRASH: Invalid reagent found in type41 required_reagents: /datum/reagent/consumable/nutriment/fat/oil%//%["code/_globalvars/lists/reagents.dm",148]%//%
- Tick 20 · CRASH: Invalid reagent found in type41 required_reagents: /datum/reagent/consumable/cream%//%["code/_globalvars/lists/reagents.dm",148]%//%
- Tick 20 · CRASH: Invalid reagent found in type41 required_reagents: /datum/reagent/consumable/coco%//%["code/_globalvars/lists/reagents.dm",148]%//%
- Tick 20 · CRASH: Invalid reagent found in type41 required_reagents: /datum/reagent/consumable/eggyolk%//%["code/_globalvars/lists/reagents.dm",148]%//%

## Subsystem instance state

156 distinct objects passed to init_subsystem.

- /datum/controller/subsystem/tts id=72952 initialized=false

## DreamDaemon comparison

BYOND 516.1667 emitted its MC initialization marker 34.97 seconds after launch, roughly 0.059375 seconds according to the game’s internal stage timer. The executable ran a SHA-256-identical copy of tgstation.dmb and its resource archive in an isolated directory with -safe -invisible. Native extensions were blocked and external strings/configuration were absent, so this timing cannot establish relative speed for equivalent boots. The DMB did not emit world.time at either completion point. The World/New entry message appeared after the Genesis stack traces.

See the full log for the initialized instances and every fingerprint.
