# Opcode coverage audit: `opcodes.rs` table vs `execute.rs` arms

**Scope:** `byond500/runtime-modular` (headless BYOND-compatible .dmb runtime, `byond-dmb`).

**Audited snapshot (source is being edited concurrently by the Lead):**
- `src/runtime/execute.rs` SHA-256 `dbfc588c1eebedb927db38ffb91bb37e87bc54530ffeb26c3f5aa40bee2ac977`, 2100 lines, mtime 2026-11-14 17:49:44.
- `src/opcodes.rs` SHA-256 `8FF65812BB1778119671CA21ECA81D10E98FEF84EAC2B751DE7C448535E9DFCB` (18,825 bytes, unchanged since 2026-11-12).
- Line numbers in this report refer to that execute.rs snapshot only; if the file keeps changing, re-anchor by opcode rather than line.
- This was a read-only audit: no runtime source was modified, no build was run.

**Method**
1. Enumerated every opcode in `src/opcodes.rs` (hex, name, declared `OpKind` operands).
2. Parsed the outer `match op` arms of `execute.rs` (arms at 16-space indent, one match + one catch-all) and associated each opcode with its arm line.
3. Classified each declared opcode: **IMPLEMENTED-CLEAN**, **SUSPECT** (arm exists but the body is a stub / ignores or mis-consumes declared operands / has a stack effect or flag effect that contradicts `ref/dmasm/DMASM Specification.md`), **MISSING** (no arm; `_ => return Err("unimplemented opcode ...")`).
4. Cross-checked stack effects against `byond500/ref/dmasm/DMASM Specification.md` (instruction tables, 0x00-0x18C) and `ref/dmasm/src/instructions.rs` (operand declarations).
5. Cross-checked against reality: parsed `G:\Voidcrew-mothgen\tgstation.dmb` (61,088,080 bytes, BYOND 516, `large=true`), decoded **all 89,050 procs / 9,050,107 bytecode words / 3,884,567 instructions with 0 decode failures**, and recorded which audited opcodes tgstation actually uses.

---

## 1. Counts

| Class | Count | Notes |
|---|---:|---|
| Opcodes declared in opcodes.rs | 389 | 387 BYOND opcodes (0x000-0x18C) + 2 auxtools extension words (0x1337/0x1338) |
| Arm present in execute.rs | 181 | 141 match arms cover 181 distinct opcodes (multi-opcode arms) + 1 catch-all `_ => Err(unimplemented)` |
| IMPLEMENTED-CLEAN | 144 | arm consumes declared operands, plausible stack effect |
| SUSPECT | 37 | arm exists but stub / operand or stack-effect mismatch |
| MISSING | 208 | no arm -> hard `unimplemented opcode` error |
| MISSING but USED by tgstation.dmb | 116 | 20005 dynamic occurrences |
| MISSING and unused by tgstation.dmb | 92 | includes both auxtools words |
| Distinct opcodes used by tgstation.dmb | 290 | of 3,884,567 instructions |

Classification rule used for SUSPECT: the arm must contradict the DMASM spec in operand consumption, stack effect, or a documented result (flag/value). Arms that are merely incomplete but stack-correct are listed as notes in section 4, not as SUSPECT.

---

## 2. MISSING opcodes (no arm -> `Err("unimplemented opcode")`)

`tg uses` = occurrences in tgstation.dmb (0 = never compiled into this build). All jump/operand shapes are from `opcodes.rs`.

| Hex | Name | Declared operands | tg uses | first use site (proc, pc) |
|---|---|---|---:|---|
| 0x005 | Stat | - |  |  |
| 0x007 | Link | - | 19 | `/datum/controller/subsystem/server_maint/Shutdown` @ 124 |
| 0x008 | OutputFtp | - | 8 | `/datum/controller/subsystem/job/proc/export_toml` @ 70 |
| 0x009 | OutputRun | - | 1 | `/client/proc/browseserverlogs` @ 170 |
| 0x00a | OutputKey | - |  |  |
| 0x00b | Missile | - |  |  |
| 0x013 | IsLoc | - | 258 | `/datum/controller/subsystem/parallax/fire` @ 176 |
| 0x014 | IsMob | - | 645 | `/datum/controller/subsystem/admin_verbs/proc/dynamic_invoke_verb` @ 36 |
| 0x015 | IsObj | - |  |  |
| 0x016 | IsArea | - | 804 | `/datum/controller/subsystem/ticker/proc/gather_roundend_feedback` @ 367 |
| 0x017 | IsTurf | - | 930 | `/datum/controller/subsystem/explosions/proc/explode` @ 271 |
| 0x018 | Alert | - | 24 | `/datum/admin_verb/cmd_del_all_hard/__avd_do_verb` @ 49 |
| 0x01b | View | - | 95 | `/datum/action/innate/dash/proc/teleport` @ 60 |
| 0x01c | OView | - | 35 | `/datum/action/innate/project_thought/Activate` @ 253 |
| 0x01d | ViewTarget | - |  |  |
| 0x01e | OViewTarget | - |  |  |
| 0x01f | Block | - | 21 | `/datum/controller/subsystem/overmap/proc/create_map` @ 62 |
| 0x020 | BlockTarget | - |  |  |
| 0x027 | BrowseRsc | - | 13 | `/datum/browser/modal/pref_like_picker/proc/show_choices` @ 58 |
| 0x028 | IsIcon | - | 18 | `/datum/record/crew/proc/make_photo` @ 10 |
| 0x02d | CallParentArgs | U32 | 163 | `/datum/controller/subsystem/ping/stat_entry` @ 15 |
| 0x02e | CallSelf | - | 2 | `/mob/proc/throw_alert` @ 203 |
| 0x02f | CallSelfArgs | U32 | 3 | `/datum/controller/subsystem/blackbox/proc/record_feedback_recurse_list` @ 173 |
| 0x056 | Num2TextSigFigs | - | 10 | `/datum/controller/subsystem/server_maint/fire` @ 473 |
| 0x057 | Roll | - |  |  |
| 0x058 | NewListTarget | U32 |  |  |
| 0x059 | Range | - | 61 | `/datum/action/innate/cult/blood_magic/Activate` @ 425 |
| 0x05a | LocatePos | - | 423 | `/datum/controller/subsystem/job/proc/get_last_resort_spawn_points` @ 182 |
| 0x05c | Flick | - | 193 | `/datum/action/cooldown/mob_cooldown/goose_vomit/Activate` @ 46 |
| 0x05d | Shutdown | - |  |  |
| 0x05e | Startup | U32 |  |  |
| 0x05f | RollStr | - | 8 | `/proc/_roll` @ 7 |
| 0x061 | NewImage | - | 41 | `/datum/action/cooldown/mob_cooldown/fire_breath/ice/New` @ 16 |
| 0x06c | AddText | U32 | 1 | `/datum/computer_file/program/budgetorders/ui_data` @ 196 |
| 0x079 | PickSwitch | Opaque | 891 | `/datum/controller/global_vars/proc/InitGlobalnt_fax_department` @ 4 |
| 0x090 | GetStep | - | 7577 | `/datum/controller/subsystem/ticker/proc/gather_roundend_feedback` @ 380 |
| 0x091 | GetStepTo | - | 5 | `/datum/move_loop/has_target/dist_bound/move_to/move` @ 40 |
| 0x092 | GetStepAway | - | 35 | `/datum/action/cooldown/mob_cooldown/hivelord_spawn/proc/on_attacked` @ 74 |
| 0x093 | GetStepTowards | - | 40 | `/datum/controller/subsystem/explosions/proc/propagate_blastwave` @ 1445 |
| 0x094 | GetStepRand | - | 6 | `/datum/move_loop/move_to_rand/move` @ 19 |
| 0x095 | GetDist | - | 1197 | `/datum/controller/subsystem/explosions/proc/shake_the_room` @ 310 |
| 0x096 | GetDir | - | 510 | `/datum/action/innate/path_debug/proc/render_path` @ 84 |
| 0x097 | LocateType | - | 1590 | `/datum/controller/subsystem/job/proc/get_last_resort_spawn_points` @ 84 |
| 0x098 | Shell | - | 2 | `/world/proc/shelleo` @ 252 |
| 0x099 | Text2File | - | 17 | `/world/proc/FinishTestRun` @ 99 |
| 0x0a4 | WaitforEnd | - |  |  |
| 0x0a8 | CKey | - | 149 | `/world/IsBanned` @ 157 |
| 0x0aa | Browse | - |  |  |
| 0x0ab | BrowseOpt | - | 46 | `/datum/controller/subsystem/tgui/proc/force_close_all_windows` @ 86 |
| 0x0ac | FList | - | 12 | `/datum/controller/subsystem/ticker/proc/choose_round_end_song` @ 12 |
| 0x0ad | ORange | - | 15 | `/datum/action/cooldown/mob_cooldown/lava_swoop/proc/swoop_attack` @ 894 |
| 0x0ae | CopyList | - | 76 | `/datum/action/innate/cult/blood_magic/Activate` @ 426 |
| 0x0af | Read | - | 18 | `/datum/json_savefile/proc/import_byond_savefile` @ 178 |
| 0x0b0 | Index | - | 25 | `/datum/pai_candidate/proc/savefile_save` @ 58 |
| 0x0b1 | PickProb | Opaque |  |  |
| 0x0b6 | ShutdownArgs | - |  |  |
| 0x0b7 | List2Params | - | 40 | `/world/proc/send_cross_comms` @ 138 |
| 0x0b8 | Params2List | - | 126 | `/world/Topic` @ 35 |
| 0x0b9 | CKeyEx | - | 2 | `/client/proc/enable_stealth_mode` @ 21 |
| 0x0ba | PromptCheck | - | 299 | `/datum/admin_verb/test_movable_UI/__avd_do_verb` @ 63 |
| 0x0bb | Rgb | - | 40 | `/datum/controller/subsystem/spatial_grid/proc/paint_grids` @ 90 |
| 0x0bc | HasCall | - | 16 | `/world/proc/SDQL_var` @ 632 |
| 0x0be | HtmlEncode | - | 117 | `/datum/controller/subsystem/ticker/proc/check_queue` @ 99 |
| 0x0bf | HtmlDecode | - | 44 | `/datum/controller/subsystem/ticker/proc/send_news_report` @ 17 |
| 0x0c1 | Input | U32, U32, U32 | 258 | `/datum/admin_verb/test_movable_UI/__avd_do_verb` @ 59 |
| 0x0c2 | Sin | - |  |  |
| 0x0c3 | Cos | - |  |  |
| 0x0c4 | ArcSin | - | 2 | `/proc/_arcsin` @ 7 |
| 0x0c5 | ArcCos | - | 19 | `/datum/action/cooldown/spell/pointed/ash_beams/proc/line_target` @ 115 |
| 0x0c6 | InputColor | U32, U32, U32 | 41 | `/datum/admin_verb/set_ooc_color/__avd_do_verb` @ 20 |
| 0x0c9 | CallParentArgList | - | 18 | `/datum/map_template/ruin/New` @ 44 |
| 0x0ca | CallSelfArgList | - |  |  |
| 0x0cc | CallNameArgList | - | 25 | `/world/proc/WrapAdminProcCall` @ 51 |
| 0x0d9 | ShellAllowed | - |  |  |
| 0x0db | Text2Ascii | - | 25 | `/datum/song/proc/compile_legacy` @ 289 |
| 0x0dc | Ascii2Text | - | 7 | `/datum/anonymous_theme/employees/anonymous_name` @ 87 |
| 0x0dd | IconStates | - | 17 | `/datum/asset/spritesheet_batched/achievements/create_spritesheets` @ 13 |
| 0x0de | IconNew | U32 | 2 | `/icon/New` @ 15 |
| 0x0df | TurnOrFlipIcon | U32, Variable | 3 | `/icon/proc/Turn` @ 9 |
| 0x0e0 | IconBlendSimple | Variable |  |  |
| 0x0e1 | IconIntensity | Variable | 1 | `/icon/proc/SetIntensity` @ 37 |
| 0x0e2 | IconSwapColor | Variable | 1 | `/icon/proc/SwapColor` @ 6 |
| 0x0e3 | ShiftIcon | Variable | 1 | `/icon/proc/Shift` @ 9 |
| 0x0e4 | IsFile | - | 23 | `/datum/controller/subsystem/sounds/proc/get_sound_length` @ 23 |
| 0x0e5 | Viewers | - | 65 | `/datum/reagents/proc/force_stop_reacting` @ 74 |
| 0x0e6 | OViewers | - | 4 | `/proc/_oviewers` @ 26 |
| 0x0e7 | Hearers | - | 11 | `/datum/ai_behavior/find_potential_targets/perform` @ 155 |
| 0x0e8 | OHearers | - | 1 | `/proc/_ohearers` @ 26 |
| 0x0e9 | DbNewConnection | - |  |  |
| 0x0ea | DbNewQuery | - |  |  |
| 0x0eb | DbConnect | - |  |  |
| 0x0ec | DbExecute | - |  |  |
| 0x0ed | DbNextRow | - |  |  |
| 0x0ee | DbErrorMsg | - |  |  |
| 0x0ef | DbClose | - |  |  |
| 0x0f0 | DbIsConnected | - |  |  |
| 0x0f1 | DbRowsAffected | - |  |  |
| 0x0f2 | DbRowCount | - |  |  |
| 0x0f3 | DbQuote | - |  |  |
| 0x0f4 | DbColumns | - |  |  |
| 0x100 | DmsNewKernel | - |  |  |
| 0x101 | DmsParse | - |  |  |
| 0x102 | DmsExportText | - |  |  |
| 0x103 | Eval | - |  |  |
| 0x104 | DmsPrepare | - |  |  |
| 0x105 | IconDrawBox | Variable | 1 | `/icon/proc/DrawBox` @ 15 |
| 0x106 | IconInsert | U32, Variable | 1 | `/icon/proc/Insert` @ 22 |
| 0x107 | UrlEncode | - |  |  |
| 0x108 | UrlDecode | - |  |  |
| 0x10b | WinOutput | - | 10 | `/datum/tgui_window/proc/send_message` @ 129 |
| 0x10c | WinSet | - | 58 | `/datum/controller/subsystem/server_maint/fire` @ 477 |
| 0x10d | WinGet | - | 6 | `/datum/browser/modal/open` @ 44 |
| 0x10e | WinClone | - | 1 | `/client/proc/create_popup` @ 40 |
| 0x10f | WinShow | - | 3 | `/datum/tooltip/proc/do_hide` @ 12 |
| 0x110 | IconMapColors | U32, Variable | 4 | `/icon/proc/MapColors` @ 66 |
| 0x111 | IconScale | Variable | 1 | `/icon/proc/Scale` @ 10 |
| 0x112 | IconCrop | Variable | 1 | `/icon/proc/Crop` @ 16 |
| 0x113 | Rgba | - | 10 | `/datum/component/ingredients_holder/proc/mix_color` @ 190 |
| 0x114 | IconStatesMode | - | 1 | `/icon/proc/IconStates` @ 19 |
| 0x115 | IconGetPixel | U32 | 1 | `/icon/proc/GetPixel` @ 22 |
| 0x117 | CallLibArgList | - |  |  |
| 0x118 | WinExists | - | 4 | `/datum/browser/proc/setup_onclose` @ 40 |
| 0x119 | IconBlend | Variable | 1 | `/icon/proc/Blend` @ 36 |
| 0x11a | IconSize | - | 2 | `/icon/proc/Width` @ 6 |
| 0x11b | Bounds | U32 |  |  |
| 0x11c | OBounds | U32 |  |  |
| 0x11d | BoundsDist | - | 1 | `/proc/get_pixel_distance` @ 54 |
| 0x11e | StepSpeed | - |  |  |
| 0x11f | StepToSpeed | - |  |  |
| 0x120 | StepAwaySpeed | - |  |  |
| 0x121 | StepTowardsSpeed | - |  |  |
| 0x122 | StepRandSpeed | - |  |  |
| 0x123 | WalkSpeed | - |  |  |
| 0x124 | WalkToSpeed | - |  |  |
| 0x125 | WalkAwaySpeed | - |  |  |
| 0x126 | WalkTowardsSpeed | - |  |  |
| 0x127 | WalkRandSpeed | - |  |  |
| 0x128 | Animate | - | 960 | `/datum/proc/transition_filter` @ 68 |
| 0x129 | NullAnimate | - | 25 | `/datum/action/cooldown/spell/greater_telekinesis/proc/forget_thing` @ 294 |
| 0x12b | Database | U32 | 15 | `/database/proc/Open` @ 7 |
| 0x12d | Throw | - | 3 | `/mob/living/proc/revive_from` @ 98 |
| 0x12f | TryJmp | Label | 2 | `/world/Error` @ 1476 |
| 0x134 | SpanText | - |  |  |
| 0x135 | NonSpanText | - |  |  |
| 0x149 | IsMovable | - | 219 | `/datum/controller/subsystem/spatial_grid/proc/paint_grids` @ 190 |
| 0x14a | Clamp | - | 833 | `/datum/controller/subsystem/economy/fire` @ 295 |
| 0x14b | Sha1 | - | 1 | `/datum/controller/subsystem/tts/proc/queue_tts_message` @ 185 |
| 0x14c | Text2AsciiChar | - |  |  |
| 0x14f | FindTextChar | - | 2 | `/client/verb/ooc` @ 577 |
| 0x150 | FindTextExChar | - |  |  |
| 0x151 | ReplaceTextChar | - | 4 | `/datum/aas_config_entry/proc/compile_announce` @ 160 |
| 0x152 | ReplaceTextExChar | - |  |  |
| 0x153 | FindLastTextChar | - |  |  |
| 0x154 | FindLastTextExChar | - |  |  |
| 0x155 | SpanTextChar | - | 1 | `/obj/machinery/requests_console/say_mod` @ 30 |
| 0x156 | NonSpanTextChar | - |  |  |
| 0x158 | Text2NumRadix | - | 42 | `/datum/paintable_decal_category/proc/get_decal_info` @ 96 |
| 0x15a | AssignInto | Variable |  |  |
| 0x15b | PushCacheKey | - |  |  |
| 0x15c | PopCacheKey | - |  |  |
| 0x15e | MakeGenerator | U32 | 1 | `/generator/New` @ 24 |
| 0x15f | SpliceText | - | 4 | `/datum/paintable_decal_category/proc/get_decal_info` @ 36 |
| 0x160 | SpliceTextChar | - |  |  |
| 0x161 | RgbEx | - | 10 | `/datum/antagonist/separatist/proc/setup_ui_color` @ 53 |
| 0x162 | Rgb2Num | - | 36 | `/datum/bodypart_overlay/mutant/pod_hair/color_image` @ 51 |
| 0x163 | GradientIndex | - |  |  |
| 0x164 | Gradient | - | 15 | `/datum/round_event/aurora_caelus/tick` @ 62 |
| 0x165 | LoadResource | U32 |  |  |
| 0x166 | IsPointer | - |  |  |
| 0x167 | JsonEncodeFlags | U32 | 9 | `/datum/admin_verb/count_instances/__avd_do_verb` @ 192 |
| 0x168 | JsonDecodeFlags | U32 |  |  |
| 0x169 | Ceil | - | 32 | `/datum/controller/subsystem/dynamic/proc/set_tier` @ 140 |
| 0x16a | Trunc | - |  |  |
| 0x16b | Fract | - | 2 | `/datum/controller/subsystem/weather/fire` @ 604 |
| 0x16c | IsNaN | - | 19 | `/datum/reagents/proc/add_reagent` @ 167 |
| 0x16d | IsInf | - | 16 | `/datum/reagents/proc/add_reagent` @ 159 |
| 0x16f | FTime | - |  |  |
| 0x170 | BlockXYZ | - | 115 | `/world/proc/increase_max_x` @ 208 |
| 0x171 | BlockXYZTarget | - |  |  |
| 0x172 | NoiseHash | U32 |  |  |
| 0x173 | PowSquare | - | 194 | `/datum/controller/subsystem/explosions/proc/propagate_blastwave` @ 1380 |
| 0x174 | PowNegativeOne | - | 1 | `/obj/structure/ore_vent/proc/ore_quantity_function` @ 24 |
| 0x175 | GetStepsTo | - |  |  |
| 0x176 | FloatMod | - |  |  |
| 0x177 | AugFloatMod | Variable |  |  |
| 0x178 | RefCount | - | 2 | `/datum/controller/subsystem/garbage/proc/HandleQueue` @ 274 |
| 0x179 | LoadExt | - |  |  |
| 0x17a | CallExtLoaded | Opaque, Opaque |  |  |
| 0x17b | CallExtLoadedArgList | - |  |  |
| 0x17c | NewAlist | U32 | 5 | `/datum/controller/global_vars/proc/InitGlobaladmin_states` @ 4 |
| 0x17d | Spaceship | - |  |  |
| 0x17e | KeyValueIter | Opaque, Opaque, Opaque |  |  |
| 0x17f | NewPixloc | U32 |  |  |
| 0x180 | NewVector | U32 |  |  |
| 0x181 | BoundPixloc | - |  |  |
| 0x182 | Sin2 | - | 54 | `/datum/action/cooldown/mob_cooldown/charge/hallucination_charge/proc/hallucination_charge` @ 185 |
| 0x183 | Cos2 | - | 48 | `/datum/action/cooldown/mob_cooldown/charge/hallucination_charge/proc/hallucination_charge` @ 174 |
| 0x184 | Tan2 | - | 1 | `/obj/item/circuit_component/trigonometry/input_received` @ 69 |
| 0x185 | AsType | - | 33 | `/datum/controller/subsystem/id_access/proc/__in_character_record_id_information` @ 177 |
| 0x186 | Sign | - |  |  |
| 0x187 | Lerp | - |  |  |
| 0x188 | ValuesSum | - |  |  |
| 0x189 | ValuesProduct | - |  |  |
| 0x18a | ValuesDot | - |  |  |
| 0x18b | ValuesCutUnder | - |  |  |
| 0x18c | ValuesCutOver | - |  |  |
| 0x1337 | AuxtoolsDebugBreak | - |  |  |
| 0x1338 | AuxtoolsDebugBreakNop | - |  |  |

### Top MISSING opcodes by tgstation.dmb frequency

| Hex | Name | Declared operands | tg uses | procs | examples |
|---|---|---|---:|---:|---|
| 0x090 | GetStep | - | 7577 | 8 | `/datum/controller/subsystem/ticker/proc/gather_roundend_feedback`@380; `/datum/controller/subsystem/ticker/proc/gather_roundend_feedback`@432 |
| 0x097 | LocateType | - | 1590 | 8 | `/datum/controller/subsystem/job/proc/get_last_resort_spawn_points`@84; `/datum/controller/subsystem/job/proc/get_last_resort_spawn_points`@173 |
| 0x095 | GetDist | - | 1197 | 8 | `/datum/controller/subsystem/explosions/proc/shake_the_room`@310; `/datum/controller/subsystem/tts/proc/play_tts`@300 |
| 0x128 | Animate | - | 960 | 8 | `/datum/proc/transition_filter`@68; `/datum/proc/transition_filter_chain`@96 |
| 0x017 | IsTurf | - | 930 | 8 | `/datum/controller/subsystem/explosions/proc/explode`@271; `/datum/controller/subsystem/explosions/proc/explode`@411 |
| 0x079 | PickSwitch | Opaque | 891 | 8 | `/datum/controller/global_vars/proc/InitGlobalnt_fax_department`@4; `/datum/controller/subsystem/dynamic/proc/get_advisory_report`@54 |
| 0x14a | Clamp | - | 833 | 8 | `/datum/controller/subsystem/economy/fire`@295; `/datum/controller/subsystem/explosions/proc/shake_the_room`@437 |
| 0x016 | IsArea | - | 804 | 8 | `/datum/controller/subsystem/ticker/proc/gather_roundend_feedback`@367; `/datum/controller/subsystem/ticker/proc/gather_roundend_feedback`@419 |
| 0x014 | IsMob | - | 645 | 8 | `/datum/controller/subsystem/admin_verbs/proc/dynamic_invoke_verb`@36; `/datum/controller/subsystem/chat/proc/queue`@49 |
| 0x096 | GetDir | - | 510 | 8 | `/datum/action/innate/path_debug/proc/render_path`@84; `/datum/action/innate/path_debug/sssp/build_visuals`@536 |
| 0x05a | LocatePos | - | 423 | 8 | `/datum/controller/subsystem/job/proc/get_last_resort_spawn_points`@182; `/datum/controller/subsystem/mapping/proc/setup_map_transitions`@1138 |
| 0x0ba | PromptCheck | - | 299 | 8 | `/datum/admin_verb/test_movable_UI/__avd_do_verb`@63; `/datum/admin_verb/test_snap_ui/__avd_do_verb`@63 |
| 0x013 | IsLoc | - | 258 | 8 | `/datum/controller/subsystem/parallax/fire`@176; `/datum/controller/subsystem/polling/proc/poll_candidates`@251 |
| 0x0c1 | Input | U32, U32, U32 | 258 | 8 | `/datum/admin_verb/test_movable_UI/__avd_do_verb`@59; `/datum/admin_verb/test_snap_ui/__avd_do_verb`@59 |
| 0x149 | IsMovable | - | 219 | 8 | `/datum/controller/subsystem/spatial_grid/proc/paint_grids`@190; `/datum/controller/subsystem/instance_census/proc/take_census`@150 |
| 0x173 | PowSquare | - | 194 | 8 | `/datum/controller/subsystem/explosions/proc/propagate_blastwave`@1380; `/datum/controller/subsystem/explosions/proc/propagate_blastwave`@1388 |
| 0x05c | Flick | - | 193 | 8 | `/datum/action/cooldown/mob_cooldown/goose_vomit/Activate`@46; `/datum/action/cooldown/spell/aoe/revenant/overload/proc/overload_shock`@15 |
| 0x02d | CallParentArgs | U32 | 163 | 8 | `/datum/controller/subsystem/ping/stat_entry`@15; `/datum/controller/subsystem/ship_repairs/stat_entry`@16 |
| 0x0a8 | CKey | - | 149 | 8 | `/world/IsBanned`@157; `/world/IsBanned`@1067 |
| 0x0b8 | Params2List | - | 126 | 8 | `/world/Topic`@35; `/datum/controller/subsystem/air/proc/parse_gas_string`@130 |

---

## 3. SUSPECT opcodes (arm exists but is a stub / operand or stack-effect mismatch)

Line = current `execute.rs` arm line. `tg uses` = occurrences in tgstation.dmb.

| Hex | Name | Declared operands | arm line | issue | tg uses |
|---|---|---|---:|---|---:|
| 0x00c | Del | - | 2065 | **no-op**: arm pops the value and does nothing; `del` never erases the datum or closes it (acceptable only for a GC-less runtime, but object identity/leak semantics differ) | 18 |
| 0x019 | EmptyList | - | 556 | **stack**: EmptyList pushes an empty list but never pops the length value (BYOND 0x19 is 1->1, emitted for `var/list/L[n]` / `new(N)` list allocations). Every use leaves one extra Value on the stack | 24 |
| 0x025 | Spawn | Label | 623 | **stack/semantics**: Spawn label placement is inverted: BYOND copies the frame with pc on the body (after the label operand) and the PARENT continues at the label; this arm makes the child start at the label and the parent fall into the body | 2174 |
| 0x031 | Log10 | - | 2001 | **semantics**: BYOND 0x31 Log10 is the one-argument natural log `log(x)` (misnamed); this arm computes log10 | 14 |
| 0x035 | SetVarExpr | Variable | 733 | **stack**: SetVarExpr must leave the assigned value on the stack (BYOND 1->1, for `b = (a = 7)`); arm is grouped with SetVar and pushes nothing -> under-push whenever used as an expression | 1307 |
| 0x043 | Round | - | 1772 | **semantics**: BYOND one-argument round(x) is floor-based; arm uses Rust f32::round (half away from zero) | 1684 |
| 0x044 | RoundN | - | 1776 | **semantics**: RoundN treats the 2nd argument as a number of decimal digits; BYOND round(a,b) rounds to the nearest multiple of b | 803 |
| 0x052 | IterLoad | U32, Opaque | 791 | **operands/semantics**: Reads kind+TypeFilter but only kind==5 (plain list) is materialised; kind 20 (`for(k,v in L)`), kind 6/19 (`block`), 7/8 (view/oview), 13 (range), 14 (orange), 15-18 (the rest of that family) silently produce an EMPTY iterator, so those loops run zero times | 15804 |
| 0x053 | IterNext | - | 822 | **semantics**: No kind awareness: kind 20 must push TWO Values (key then value) and skip elements rejected by the type filter; arm pushes one and ignores both | 15804 |
| 0x05b | LocateRef | - | 857 | **partial**: LocateRef is all one-argument `locate(X)`: `[0x...]` ref string, atom tag string, or type path. Arm only implements the type-path search; ref/tag-string forms always return null | 141 |
| 0x071 | CmpText | - | 1962 | **flag**: CmpText must write the test flag (compiler chains `CmpText / Jz`); arm pushes a Number but never sets f.flag | 1 |
| 0x072 | SortText | U32 | 1962 | **semantics**: SortText: BYOND returns 1 ascending / -1 descending / 0 otherwise; arm treats equal adjacent elements as unsorted | 30 |
| 0x077 | Num2Text | - | 1012 | **format**: Num2Text should be `sprintf('%.*g', 6, x)` (6 significant digits); arm uses Rust's shortest float formatting | 64 |
| 0x086 | Step | - | 1192 | **stack**: BYOND Step is 2->0 and writes the test flag; arm pops 2 and PUSHES the Number 0.0 (extra Value) | 85 |
| 0x087 | StepTo | - | 1192 | **stack**: BYOND StepTo is 3->0 flag; arm pops only 2 and pushes a Number | 6 |
| 0x088 | StepAway | - | 1192 | **stack**: BYOND StepAway is 3->0 flag; arm pops only 2 and pushes a Number | 13 |
| 0x089 | StepTowards | - | 1192 | **stack**: BYOND StepTowards is 2->0 flag; arm pops 2 and pushes a Number (extra Value) | 40 |
| 0x08a | StepRand | - | 1197 | **stack**: BYOND StepRand is 1->0 flag; arm pops 1 and pushes a Number (extra Value) | 5 |
| 0x08b | Walk | - | 1201 | **stack**: BYOND Walk is 3->0; arm pops only 2 (under-pop) | 1 |
| 0x08c | WalkTo | - | 1201 | **stack**: BYOND WalkTo is 4->0; arm pops only 2 (under-pop) | 1 |
| 0x08d | WalkAway | - | 1201 | **stack**: BYOND WalkAway is 4->0; arm pops only 2 (under-pop) | 1 |
| 0x08e | WalkTowards | - | 1201 | **stack**: BYOND WalkTowards is 3->0; arm pops only 2 (under-pop) | 1 |
| 0x08f | WalkRand | - | 1205 | **stack**: BYOND WalkRand is 2->0; arm pops only 1 (under-pop) | 1 |
| 0x0a1 | StatPanel | - | 1236 | **stack**: BYOND StatPanel is 3->0 (panel, name, value); arm pops only 2 | 0 |
| 0x0a2 | StatPanelCheck | - | 1240 | **stack/flag**: BYOND StatPanelCheck is 1->0 + test flag; arm pops 1 and pushes a Number (extra Value, no flag) | 0 |
| 0x0a3 | WaitforBegin | - | 1244 | **operands**: WaitforBegin has NO operands (spec table + instructions.rs) and is 0->0; arm does pc += 1, skipping one word -> desyncs the whole proc | 0 |
| 0x0a9 | IsIn | Opaque | 1310 | **operands/stack**: IsIn block forms: BlockCorners pops 3 and BlockCoords pops 7 (compiler pads nulls); arm pops 2 for every non-Range/non-Value kind (under-pop) | 3495 |
| 0x0d3 | NewImageArgList | - | 1533 | **stub**: NewImageArgList ignores the argument list and allocates an empty /image (no icon/loc/etc) | 463 |
| 0x0d4 | NewImageArgs | U32 | 1547 | **stub**: NewImageArgs pops argc args but builds an empty /image (all image fields default) | 90 |
| 0x0d7 | FCopyRsc | - | 1565 | **stub**: FCopyRsc is the identity: pops one value and pushes it back; `fcopy_rsc(path)` never copies the resource | 24 |
| 0x116 | CallLib | U32 | 355 | **stub**: CallLib pops argc+lib+func correctly but always pushes null: any call_ext()/rustg call returns null | 191 |
| 0x12a | MatrixNew | U32 | 366 | **stub**: MatrixNew pops args but builds a bare /matrix object with no fields (all matrix values null/0) | 307 |
| 0x13a | RegexNew | U32 | 431 | **stack**: RegexNew(arg_count) must pop arg_count Values (BYOND n->1); arm reads the flags word and pops exactly ONE Value, so argc>1 leaves extra Values | 106 |
| 0x13b | FilterNewArgList | - | 437 | **stub**: FilterNewArgList pops the list and pushes null: filter(...) always returns null | 12 |
| 0x13f | PushEval | - | 458 | **stub**: PushEval must push the result of the preceding compound assignment (spec: re-reads previous instruction's Variable); arm pushes null | 55 |
| 0x142 | PushCache | - | 467 | **semantics**: PushCache must save cache at operand-stack index 0 (below all live operands, per spec); arm pushes a copy on TOP, so the following PopCache pops the wrong Value | 16826 |
| 0x143 | PopCache | - | 468 | **semantics**: PopCache must take index 0 back into cache; arm pops the top Value (with 0x142 this swaps the last computed result with the saved cache) | 16826 |

### Highest-impact SUSPECT opcodes in tgstation.dmb

| Hex | Name | tg uses | why it matters |
|---|---|---:|---|
| 0x142 | PushCache | 16826 | PushCache must save cache at operand-stack index 0 (below all live operands, per spec); arm pushes a copy on TOP, so the following PopCache pops the wrong Value |
| 0x143 | PopCache | 16826 | PopCache must take index 0 back into cache; arm pops the top Value (with 0x142 this swaps the last computed result with the saved cache) |
| 0x052 | IterLoad | 15804 | Reads kind+TypeFilter but only kind==5 (plain list) is materialised; kind 20 (`for(k,v in L)`), kind 6/19 (`block`), 7/8 (view/oview), 13 (range), 14 (orange), 15-18 (the rest of that family) silently produce an EMPTY iterator, so those loops run zero times |
| 0x053 | IterNext | 15804 | No kind awareness: kind 20 must push TWO Values (key then value) and skip elements rejected by the type filter; arm pushes one and ignores both |
| 0x0a9 | IsIn | 3495 | IsIn block forms: BlockCorners pops 3 and BlockCoords pops 7 (compiler pads nulls); arm pops 2 for every non-Range/non-Value kind (under-pop) |
| 0x025 | Spawn | 2174 | Spawn label placement is inverted: BYOND copies the frame with pc on the body (after the label operand) and the PARENT continues at the label; this arm makes the child start at the label and the parent fall into the body |
| 0x043 | Round | 1684 | BYOND one-argument round(x) is floor-based; arm uses Rust f32::round (half away from zero) |
| 0x035 | SetVarExpr | 1307 | SetVarExpr must leave the assigned value on the stack (BYOND 1->1, for `b = (a = 7)`); arm is grouped with SetVar and pushes nothing -> under-push whenever used as an expression |
| 0x044 | RoundN | 803 | RoundN treats the 2nd argument as a number of decimal digits; BYOND round(a,b) rounds to the nearest multiple of b |
| 0x0d3 | NewImageArgList | 463 | NewImageArgList ignores the argument list and allocates an empty /image (no icon/loc/etc) |
| 0x12a | MatrixNew | 307 | MatrixNew pops args but builds a bare /matrix object with no fields (all matrix values null/0) |
| 0x116 | CallLib | 191 | CallLib pops argc+lib+func correctly but always pushes null: any call_ext()/rustg call returns null |
| 0x05b | LocateRef | 141 | LocateRef is all one-argument `locate(X)`: `[0x...]` ref string, atom tag string, or type path. Arm only implements the type-path search; ref/tag-string forms always return null |
| 0x13a | RegexNew | 106 | RegexNew(arg_count) must pop arg_count Values (BYOND n->1); arm reads the flags word and pops exactly ONE Value, so argc>1 leaves extra Values |
| 0x0d4 | NewImageArgs | 90 | NewImageArgs pops argc args but builds an empty /image (all image fields default) |

---

## 4. Cross-check notes and declaration discrepancies

### 4.1 opcodes.rs declarations that disagree with `ref/dmasm/src/instructions.rs`

| Op | opcodes.rs says | instructions.rs / DMASM spec says | Impact |
|---|---|---|---|
| 0x17a CallExtLoaded | `[Opaque, Opaque]` | `(arg_count: u32)` = ONE word, then `handle` is on the stack | Table defect only: the opcode is MISSING from execute.rs, so nothing decodes it at runtime. `ref/dmasm/src/disasm` would desync if this table were used. |
| 0x17e KeyValueIter | `[Opaque, Opaque, Opaque]` | `(var: Variable)` = one Variable operand (1-2 words), spec stack 1->0 | Same: MISSING at runtime, but the declared shape is wrong in opcodes.rs. |
| 0x52 IterLoad | `[U32, Opaque]` | `(arg_count: u32, types: TypeFilter)`; TypeFilter is 1 word | Consistent (Opaque used for the 1-word TypeFilter) - not a defect. |

Empirical check: a disassembler built from `instructions.rs` operand shapes decoded **all 9,050,107 words of tgstation.dmb with 0 failures**, so the spec shapes are the ones the 516 compiler actually emitted.

### 4.2 Arms that are stack-correct but semantically incomplete (not counted as SUSPECT)

- `0x02 Format` / `0x03 Output` / `0x04 OutputFormat`: implemented headlessly (stdout/print), so `to_chat`/`world.log` output is approximated but stack effects are right.
- `0x12c Try` / `0x12e Catch`: arm only skips the label (`pc += 1`), i.e. try/catch is a no-op; not stack-unsafe but exceptions can never be caught. `0x12d Throw` and `0x12f TryJmp` are MISSING, so `try/throw` code fails hard when reached.
- `0x0c Del`: pops and ignores (see SUSPECT table).
- `0x60 PushVal`, `0x62`-`0x67`, `0x33`, `0x34`, `0x6a`, `0x6d`: matched the spec stack effects during spot checks (these were explicitly requested by the task).
- `0x45`-`0x4e` Aug*: read the Variable, pop one value, store back - matches spec; list-in-place forms for 0x45/0x46/0x4b are implemented in builtins.rs (`dm_add_inplace`/`dm_sub_inplace`/`dm_bor`).

### 4.3 Iteration / loop opcodes (0x45-0x4e, 0x50-0x55, 0x7b-0x8f)

- `0x50 PushInt`, `0x51 Pop`, `0x54 IterPush`, `0x55 IterPop`, `0x7b ListGet`, `0x7c ListSet`, `0xfc Check2Numbers`, `0xfd ForRange`, `0xfe Check3Numbers`, `0xff ForRangeStep`, `0xf8`/`0xf9`/`0xfa` Jmp*Loop, `0xfb PopN`: stack effects match the spec (`ForRange`/`ForRangeStep` keep counter/bound/step on the stack, `PopN` removes them).
- `0x52`/`0x53` are the weak points: only iteration kind 5 is supported (SUSPECT table). This matters for `for(var/x in view()/range()/block())` and `for(k,v in L)`, not for plain `for(var/x in list)`.
- `0x90`-`0x96` (GetStep/GetStepTo/GetStepAway/GetStepTowards/GetStepRand/GetDist/GetDir) are entirely MISSING - see boot section.

---

## 5. tgstation.dmb empirical cross-check

Decoded with an independent Python disassembler (`instructions.rs` operand shapes, verified by full-proc consumption):

- File: `G:\Voidcrew-mothgen\tgstation.dmb`, 61,088,080 bytes, BYOND 516, 89,050 procs, 179,782 code lists, 385,867 strings.
- Bytecode: 9,050,107 words / 3,884,567 instructions; **0 procs failed to decode**.
- 290 distinct opcodes are used. **116 of the 208 MISSING opcodes are actually present**, totalling 20,005 occurrences, so any code path that reaches one dies with `unimplemented opcode 0x...`.
- Most-used MISSING opcodes: 0x090 GetStep (7577), 0x097 LocateType (1590), 0x095 GetDist (1197), 0x128 Animate (960), 0x017 IsTurf (930), 0x079 PickSwitch (891), 0x14a Clamp (833), 0x016 IsArea (804), 0x014 IsMob (645), 0x096 GetDir (510), 0x05a LocatePos (423).

---

## 6. Most likely to affect tgstation.dmb boot

Context being debugged: `/datum/controller/master/Initialize` appears never to call any subsystem `Initialize()`.

### 6.1 Static opcode audit of the boot path says: opcode coverage is NOT the immediate blocker

These procs were decoded from tgstation.dmb and contain **no MISSING opcode at all**:

| Proc | proc idx | words | instrs | MISSING ops | SUSPECT ops present |
|---|---:|---:|---:|---|---|
| /world/New | 59 | 100 | 40 | none | see below |
| /datum/controller/master/New | 2974 | 295 | 131 | none | see below |
| /datum/controller/master/Initialize | 2995 | 1711 | 713 | none | see below |
| /datum/controller/master/proc/init_subsystem | 2983 | 476 | 191 | none | see below |
| /datum/controller/global_vars/New | 1320 | 143 | 59 | none | see below |
| /datum/controller/global_vars/Initialize | 1325 | 255 | 104 | none | see below |
| /datum/controller/master/proc/StartProcessing | 2985 | 178 | 80 | none | see below |
| /datum/controller/master/proc/Loop | 2986 | 1588 | 690 | none | see below |
| /datum/controller/failsafe/Initialize | 2968 | 188 | 89 | none | see below |

`/world/Genesis` is not in the proc table under that path (it is `/world/proc/Genesis`, proc 4 area) and is currently failing with a DM-level `CRASH: Invalid stack recipe ...` from `code/datums/components/crafting/_recipes.dm:94` (see `byond500/norm_boot_out.txt`), before the Master subsystem loop.

The relevant SUSPECT opcodes on the boot path are:

- **master/Initialize**: `0x52 IterLoad` x13, `0x53 IterNext` x13 (all of them kind 5 / TypeFilter 0x1000 = plain list), `0xa9 IsIn` x1, `0x43 Round` x1, `0x35 SetVarExpr` x1.
  - The `0x35 SetVarExpr` is at word **1151** and the `0x43 Round` at **1115**, both inside the invalid-`init_stage` error path (`if (!isnum(subsystem_init_stage) || ... || round(...) != ...)`: `_stack_trace` call at 1143, then `subsystem_init_stage = subsystem.init_stage = INITSTAGE_MAX` at 1149-1153). They only execute if a subsystem's `init_stage` is null/invalid. If that path does run, the missing SetVarExpr push corrupts the operand stack immediately before the stage-fill sequence at 1158-1171 (`GetVar subsystem; GetVar stage_sorted_subsystems; GetVar init_stage; SetVar cache_key; SetVar cache; AugAdd cache[cache_key]`), which is exactly the code that populates `stage_sorted_subsystems` - a plausible corruption route for the subsystem-init loop.
  - `IterLoad`/`IterNext` are not the blocker here: the Lead's own trace (`byond500/micall_err.txt`) shows `[iload] pc=1259 kind=5 coll=0x28/... len=Some(3/11/139)`, i.e. the three non-empty init-stage lists are found and iterated.
- **master/proc/init_subsystem** (the proc that actually calls `subsystem.Initialize()`, at its word 63: `Call set_cache(arg(0), dynamic_proc("Initialize")), 0`): `0x116 CallLib` x2 (both always return null - only the rustg timing values used for log text), `0x44 RoundN` x1 (`seconds = round(time/1000, 0.01)` - wrong result, affects only the log message), `0xa9 IsIn` x1 (kind 1, list membership, implemented). No stack-breaking suspect in the normal path.

### 6.2 What the runtime logs actually show (evidence)

From `byond500/micall_out.txt` / `stage3_out.txt` (same run):

```
ACTIVITY: proc_calls=16082 master_Init=1 sub_any=598 subsystem_Init=0 subsystem_fire=0 now=25 pending=4
```

So `master/Initialize` runs (master_Init=1, reaches its final `Sleep(1 TICK)` at word 1640 and `End` at 1710) but no subsystem `Initialize` proc is invoked, matching the reported symptom. Useful facts from the same trace files (`byond500/micall_err.txt`):

- `[micall]` trace: **77 of the 81 calls logged from master/Initialize went to `/world/proc/_`** (proc index 0), i.e. they took the `dispatch.rs` `if !dispatched { self.call(0, ...) }` fallback; only `sortTim`, `to_chat`, `SetRunLevel`, `StartProcessing` resolved normally. `/world/proc/_` is a 5-word stub. This is a dynamic-proc dispatch problem, not an opcode-table problem.
- `[mifr] pc=1240 label=1391` (5x) and `[iload] pc=1259 ... len=Some(3/11/139)` show the outer and inner subsystem-init loops are entered and the stage lists are populated.
- `[mifr pc]` + `[minit-args] n=3 [10, 0, 1]` confirm the entry point is `/world/New` -> `Master.Initialize(10, FALSE, TRUE)` (`code/game/world.dm:146`), so `init_subtypes` is skipped and the subsystem list comes from `master/New`.

Conclusion: on the current source snapshot the observable 'no subsystem Initialize' failure is caused by the `CallStatement set_cache(src, dynamic_proc("init subsystem"))` at master/Initialize word **1298** (and the `Call set_cache(arg(0), dynamic_proc("Initialize"))` at init_subsystem word 63) failing to dispatch and silently falling back to proc 0 - a `dispatch.rs`/`invoke()` resolution problem. The opcode table is not the direct blocker for this symptom, but it is the next wall.

### 6.3 The opcode work that will block subsystem initialization as soon as dispatch is fixed

Six subsystem `Initialize` procs in this exact build contain MISSING opcodes; reaching any of them aborts that subsystem's Initialize with `unimplemented opcode` (in serve mode the error is swallowed into `err_log`, so it looks like 'Initialize was never called'):

| Subsystem Initialize | Missing opcode(s) |
|---|---|
| `/datum/controller/subsystem/ticker/Initialize` | `0xac FList` |
| `/datum/controller/subsystem/title/Initialize` | `0xac FList` |
| `/datum/controller/subsystem/icon_smooth/Initialize` | `0x17 IsTurf` |
| `/datum/controller/subsystem/radioactive_nebula/Initialize` | `0x97 LocateType` |
| `/datum/controller/subsystem/spatial_grid/Initialize` | `0x90 GetStep` |
| `/datum/controller/subsystem/stickyban/Initialize` | `0xa8 CKey`, `0xb8 Params2List` |

Recommended opcode priorities, in order: (1) `0x90`-`0x97` step/dist/locate family (10,000+ dynamic uses), (2) `0x52`/`0x53` iteration kinds 20/6/7/8/13/14/15-19, (3) `0x0x17`/`0x0x16`/`0x0x14` is* predicates and `0xac`/`0xa8`/`0xb8` (they are one-liners and unblock subsystem Inits), (4) call variants `0xc9 CallParentArgList`, `0xcc CallNameArgList`, `0x2d`/`0x2e`/`0x2f` (used 163+25+5 times), (5) `0x35 SetVarExpr` and `0x19 EmptyList` (stack corruption fixes), (6) `0x79 PickSwitch` and `0x17c NewAlist` (compiler output the runtime currently rejects).

---

*Audit produced read-only against the snapshot above; no runtime-modular source files were changed.*

