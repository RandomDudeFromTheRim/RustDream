# DM builtin proc coverage audit vs tgstation usage

**Scope:** `byond500/runtime-modular` (headless BYOND-compatible `.dmb` runtime). Read-only audit; no runtime source was edited and no `cargo build` was run.

**Companion report:** [`opcodes_missing.md`](opcodes_missing.md) (same directory) contains the opcode-by-opcode coverage audit with a full decode of `tgstation.dmb` (9,050,107 words, 89,050 procs) and the boot-path opcode analysis. This report is the *builtin-proc* layer on top of it: which DM builtins are implemented, which are missing, how often tgstation calls them, and which gaps block boot.

**Snapshot anchors (the runtime source is being edited concurrently by the Lead):**

| File | Lines | mtime | SHA-256 (head) |
|---|---:|---|---|
| `src/runtime/execute.rs` | 2079 | 2026-11-14 17:48 | `641C5B848C1DB006…` (opcode-arm inventory in this report) |
| `src/runtime/builtins.rs` | 598 | 2026-11-14 17:35 | `40B56B7AB5ACAC1E…` |
| `src/runtime/dispatch.rs` | 553 | 2026-11-14 17:48 | `9EC1034FBBAA62FE…` |
| `src/opcodes.rs` | 400 | 2026-11-12 | `8FF65812BB177811…` (387 BYOND opcodes + 2 auxtools words) |

`execute.rs` moved again at 19:18 while this report was being written (2262 lines). Re-anchor by opcode, not line. Builtin coverage conclusions below come from the 17:48 snapshot and the 17:49 snapshot in `opcodes_missing.md`; both agree on the opcode set.

**Canonical sources used**
- Installed BYOND 5.0.516.1667 DM Reference: `C:\Program Files (x86)\BYOND\help\ref\info.html` — 216 `<a name=/proc/...>` built-in procs, 10 `/list/proc/*` list procs (`Add Copy Cut Find Insert Join Remove RemoveAll Splice Swap`), with Format/Returns for each.
- `byond500/ref/dmasm/src/compiler/builtin_procs.rs` + `term.rs` + `statements.rs` + `versions.rs` — canonical DM-builtin → opcode mapping for BYOND 515/516 (516 switch: `sin→Sin2`, `cos→Cos2`, `tan→Tan2`).
- `G:\Voidcrew-mothgen\code` (tgstation, git `cf09b92ae71`, 6,897 `.dm` files / 42.9 MB): raw textual occurrence counts of `name(` (macro bodies included; method-style `L.Join(` included). Counts are a usage proxy, not execution counts; the execution-weighted numbers are the tgstation.dmb opcode counts in `opcodes_missing.md` and are cited where relevant.

---

## 1. What the runtime implements today

Builtin coverage has two layers. **Layer A is what actually runs for normally compiled DM**, because the BYOND compiler lowers builtin procs to *native opcodes*; `builtin_call` (Layer B) is only reached through dynamic dispatch (`call()`, untyped `x.Proc()`), so a `builtin_call` fallback does **not** rescue a compiled call.

### 1a. Compiled-native builtins — implemented opcodes (181 of 387 arms present)

**Math / numbers:** `Abs` `Sqrt` `Pow` `UnaryNeg` `Round` `RoundN` `Log10` `Log` `Tan` `ArcTan` `ArcTan2` `Turn`; `Band/Bor/Bxor/Bnot/LShift/RShift`; all comparison/test opcodes; `+ - * / %` (`Add/Sub/Mul/Div/Mod`), `AugAdd…AugRShift`, `Inc/Dec/Pre|PostInc/Pre|PostDec`; `Check2Numbers` `ForRange(Step)`; `Rand` `RandRange` `RandSeed` `Prob`.

**Text:** `Length` `LengthChar` `CopyText` `CopyTextChar` `FindText(Ex)` `FindLastText(Ex)` `ReplaceText(Ex)` `UpperText` `LowerText` `Text2Num` `Num2Text` `Num2TextRadix` `CmpText` `SortText(Ex)` `SplitText` `JoinText` `TrimText` `Format` `Text2Path` `Time2Text` `Time2TextTZ` `Md5`.
(Char-index variants marked `*Char` are implemented as separate opcodes; the plain forms are byte-indexed.)

**Lists / types:** `NewList` `NewAssocList` `EmptyList` `ListGet` `ListSet` `Min` `Max` `MinList` `MaxList` `TypesOf` `IsIn` `IsList` `IsType` `IsPath` `IsSubPath` `IsNull` `IsNum` `IsText` `Ref`.

**Objects / objects graph:** `New` `Del`(no-op stub) `GetVar/SetVar/SetVarExpr` `GetFlag` `Call` `CallStatement` `CallPath` `CallParent` `CallSelf` `CallGlob` `CallName` `CallGlobalArgList` `CallPathArgList` `Spawn`(inverted-label stub) `Sleep` `Try/Catch`(label-skip stub).

**Files / data:** `File2Text` `FCopy` `FDel` `FExists` `JsonEncode` `JsonDecode` `Time2Text`; `PushVal/GetVar` initial-value reads (`initial()` works via `Var::Initial` in `state.rs`).

### 1b. Dynamic-dispatch builtins — `builtins.rs::builtin_call` + `list_method`

| Implemented name(s) | Notes |
|---|---|
| `length` | list = `pos + assoc`; text = bytes; all else 0 |
| `file` `file2text` `fexists` `text2file` `text2path` | path resolved against `--base_dir`; `text2file` appends, creates dirs |
| `ispath` `islist` `istype` `isnum` `istext` `isfile` `ismob` `isobj` `isturf` `isarea` `isdatum` | **only tag-level tests** (see §5) |
| `type2top` `type2top_quiet` | runtime-specific helpers (not canonical BYOND procs) |
| list procs `Add` `Remove` `Find` `Copy` `Cut` `Insert` `Join` `Swap` | reassigns `builtin_call` when target is a `list` |

### 1c. Handled at compile time / not needed by the VM
`list()` / `newlist()` (`NewList`), `arglist`, `initial`, `nameof`, `browse` / `browse_rsc` / `output` / `load_resource` (compiler emits push/pop, so a headless runtime can legitimately no-op), `set`, `for`, `while`, `do`, `if`, `switch`, `break`, `continue`, `return`, `goto`, `var`, `new`, `del`.

### 1d. Canonical builtins with **zero** runtime support (no arm, no fallback)
`alert` `animate` `block` `bounds` `bounds_dist` `bound_pixloc` `ceil` `ckey` `ckeyEx` `clamp` `flick` `flist` `ftime` `generator`(constructor only) `get_dir` `get_dist` `get_step*` (`get_step`, `get_step_away`, `get_step_rand`, `get_step_to`, `get_step_towards`, `get_steps_to`) `html_decode` `html_encode` `icon`(ops) `icon_states` `image` `input` `isarea` `isfile` `isicon` `isloc` `ismob` `ismovable` `isnan` `isinf` `isobj` `ispointer` `isturf` `list2params` `load_ext` `matrix` `missile` `noise_hash` `orange` `oview` `oviewers` `params2list` `pixloc` `range` `refcount` `regex` `roll` `rgb` `rgb2num` `rgba`/`rgbex` `sha1` `shell` `shutdown` `sign` `sin` `cos` `tan` `arcsin` `arccos` `span*` `splice*` `split*`(char) `stat` `statpanel` `startup` `text2ascii` `addtext` `turn`(matrix/vector forms) `url_decode` `url_encode` `vector` `view` `viewers` `walk*` `winget` `winset` `winshow` `winclone` `winexists` `filter` `fract` `trunc` `lerp` `clamp` `values_*` — plus list procs `RemoveAll`, `Splice`, and the 2-arg/clamp forms of `clamp`.

---

## 2. MISSING builtins ranked by tgstation source occurrences

Count = textual `name(` occurrences in `G:\Voidcrew-mothgen\code\**\*.dm`. Status: **M** = opcode missing (hard `unimplemented opcode` when reached); **S** = stub/partial (arm exists but incorrect or returns null); **M\*** = missing opcode but a dynamic `builtin_call` fallback exists (only helps `call()`-style dispatch); **P** = implemented.

| # | builtin | count | compiled opcode(s) | status | example |
|---:|---|---:|---|---|---|
| 1 | `pick` | 2449 | `Pick` (plain) / `PickSwitch`,`PickProb` (weighted statement) | P / **M** (weighted) | `code/__HELPERS/_string_lists.dm:1` |
| 2 | `locate` | 1670 | `LocateRef`(1-arg, partial) / `LocatePos`(x,y,z) / `LocateType`(type,container) | **S+P** | `code/__DEFINES/research.dm:93` |
| 3 | `animate` | 838 | `Animate` / `NullAnimate` | **M** | `code/datums/components/tug_towards.dm:43` |
| 4 | `isturf` | 673 | `IsTurf` | **M** | `code/__HELPERS/events.dm:40` |
| 5 | `text2num` | 642 | `Text2Num` / `Text2NumRadix` | P / **M** (radix form) | `code/__DEFINES/atmospherics/atmos_piping.dm:80` |
| 6 | `clamp` | 603 | `Clamp` | **M** | `code/__DEFINES/combat.dm:374` |
| 7 | `image` | 547 | `NewImage` / `NewImageArgs` / `NewImageArgList` | **S** (empty `/image`, no fields) | `code/__DEFINES/ai/ai.dm:87` |
| 8 | `ismob` | 489 | `IsMob` | **M** | `code/__HELPERS/duplicating.dm:73` |
| 9 | `get_step` | 475 | `GetStep` (+ `Step` for `step()`) | **M** / `Step` **S** | `code/__DEFINES/multiz.dm:4` |
| 10 | `get_dist` | 457 | `GetDist` | **M** | `code/__DEFINES/is_helpers.dm:3` |
| 11 | `get_dir` | 383 | `GetDir` | **M** | `code/__HELPERS/paths/path.dm:163` |
| 12 | `input` | 298 | `Input` | **M** | `code/__DEFINES/spaceman_dmm.dm:37` |
| 13 | `icon` | 280 | `New` (`/icon`) + `IconStates` etc. | P (ctor) / **M** (ops) | `code/__HELPERS/game.dm:46` |
| 14 | `replacetext` | 255 | `ReplaceText` | **S** (start/end ignored, case-insensitive form is case-sensitive) | `code/__HELPERS/shell.dm:29` |
| 15 | `range` | 249 | `Range` | **M** | `code/datums/brain_damage/special.dm:85` |
| 16 | `matrix` | 235 | `MatrixNew` | **S** (bare `/matrix`, no values) | `code/__DEFINES/matrices.dm:3` |
| 17 | `ismovable` | 205 | `IsMovable` | **M** | `code/controllers/subsystem/movement/movement_types.dm:42` |
| 18 | `view` | 204 | `View` | **M** | `code/__HELPERS/hallucinations.dm:85` |
| 19 | `flick` | 189 | `Flick` | **M** | `code/_onclick/hud/ghost.dm:7` |
| 20 | `rgb` | 170 | `Rgb`/`Rgba`/`RgbEx` (dynamic args; constant args may fold) | **M** | `code/__DEFINES/colors.dm:252` |
| 21 | `splittext` | 146 | `SplitText` | **S** (`include_delimiters` arg evaluated then ignored) | `code/__HELPERS/chat.dm:60` |
| 22 | `oview` | 139 | `OView` | **M** | `code/datums/actions/mobs/create_legion_turrets.dm:23` |
| 23 | `isobj` | 138 | `IsObj` | **M** | `code/datums/actions/mobs/assume_form.dm:40` |
| 24 | `ckey` | 99 | `CKey` | **M** | `code/controllers/subsystem/stickyban.dm:22` |
| 25 | `viewers` | 98 | `Viewers` | **M** | `code/__HELPERS/atoms.dm:59` |
| 26 | `html_encode` | 92 | `HtmlEncode` | **M** | `code/__DEFINES/chat_filter.dm:9` |
| 27 | `regex` | 91 | `RegexNew` | **S** (returns null; `regex()` unusable, all `.Replace`/`.Find` fail) | `code/__HELPERS/_string_lists.dm:16` |
| 28 | `params2list` | 90 | `Params2List` | **M** | `code/__HELPERS/mouse_control.dm:5` |
| 29 | `step` | 84 | `Step` (2->0 + flag) | **S** (arm pushes extra value, no flag → stack corruption) | `code/datums/ai/basic_mobs/basic_ai_behaviors/basic_attacking.dm:141` |
| 30 | `orange` | 81 | `ORange` | **M** | `code/__DEFINES/icon_smoothing.dm:63` |
| 31 | `num2text` | 70 | `Num2Text` | **S** (Rust shortest-float, not BYOND `%.*g`) | `code/__DEFINES/_helpers.dm:18` |
| 32 | `winset` | 59 | `WinSet` | **M** | `code/controllers/subsystem/server_maint.dm:81` |
| 33 | `time2text` | 49 | `Time2Text` | **S** (format argument popped and ignored) | `code/__DEFINES/time.dm:48` |
| 34 | `sin` | 43 | `Sin2` (BYOND 516) | **M** | `code/datums/status_effects/debuffs/dizziness.dm:59` |
| 35 | `list2params` | 40 | `List2Params` | **M** | `code/controllers/subsystem/dcs.dm:90` |
| 36 | `block` | 39 | `Block` / `BlockXYZ` | **M** | `code/__DEFINES/turfs.dm:19` |
| 37 | `html_decode` | 38 | `HtmlDecode` | **M** | — |
| 38 | `cos` | 38 | `Cos2` (BYOND 516) | **M** | `code/__HELPERS/matrices.dm:117` |
| 39 | `icon_states` | 36 | `IconStates` / `IconStatesMode` | **M** | `code/datums/screentips/screentips.dm:8` |
| 40 | `isarea` | 36 | `IsArea` | **M** | `code/__HELPERS/levels.dm:38` |
| 41 | `get_step_away` | 34 | `GetStepAway` | **M** | `code/datums/ai/basic_mobs/basic_subtrees/maintain_distance.dm:50` |
| 42 | `rgb2num` | 33 | `Rgb2Num` | **M** | `code/__DEFINES/lighting.dm:125` |
| 43 | `ceil` | 29 | `Ceil` | **M** | `code/controllers/subsystem/dynamic/_dynamic_ruleset.dm:205` |
| 44 | `url_encode` | 28 | `UrlEncode` | **M** | `code/__DEFINES/admin.dm:78` |
| 45 | `sorttext` | 27 | `SortText`/`SortTextEx` | **S** (equal elements ⇒ 0; BYOND: non-sorted) | `code/__HELPERS/cmp.dm:8` |
| 46 | `text2ascii` | 26 | `Text2Ascii` | **M** | `code/__HELPERS/clients.dm:9` |
| 47 | `get_step_towards` | 26 | `GetStepTowards` | **M** | `code/__HELPERS/atoms.dm:71` |
| 48 | `step_towards` | 26 | `StepTowards` | **S** (stack/framing wrong) | `code/game/objects/effects/anomalies/anomalies_gravity.dm:24` |
| 49 | `isfile` | 25 | `IsFile` | **M** | `code/controllers/subsystem/sounds.dm:208` |
| 50 | `alert` | 24 | `Alert` | **M** | `code/modules/tgui_input/alert.dm:33` |
| 51 | `fcopy_rsc` | 23 | `FCopyRsc` | **S** (identity stub, never caches the file) | `code/controllers/subsystem/processing/greyscale.dm:86` |
| 52 | `replacetextEx` | 22 | `ReplaceTextEx` | **S** (start/end ignored) | `code/controllers/subsystem/tgui.dm:33` |
| 53 | `isicon` | 20 | `IsIcon` | **M** | `code/datums/records/record.dm:230` |
| 54 | `text2file` | 19 | `Text2File` | **M\*** (opcode 0x99 missing; `builtin_call` fallback only for dynamic calls) | — |
| 55 | `hearers` | 19 | `Hearers` | **M** | `code/__HELPERS/honkerblast.dm:10` |
| 56 | `filter` | 16 | `FilterNewArgList` | **S** (returns null) | `code/datums/datum.dm:344` |
| 57 | `flist` | 14 | `FList` | **M** — direct boot blocker (§6) | `code/__HELPERS/files.dm:19` |
| 58 | `del` | 14 | `Del` | **S** (pops and ignores; never deletes) | `code/__DEFINES/_protect.dm:14` |
| 59 | `spawn` | 12 | `Spawn` | **S** (label placement inverted) | `code/__DEFINES/callbacks.dm:5` |
| 60 | `step_away` | 12 | `StepAway` | **S** | `code/modules/vehicles/mecha/equipment/tools/work_tools.dm:100` |
| 61 | `refcount` | 10 | `RefCount` | **M** | `code/modules/unit_tests/find_reference_sanity.dm:32` |
| 62 | `hascall` | 9 | `HasCall` | **M** | `code/_globalvars/admin.dm:25` |
| 63 | `roll` | 8 | `Roll`/`RollStr` | **M** | `code/game/objects/items/dice.dm:65` |
| 64 | `ascii2text` | 8 | `Ascii2Text` | **M** | — |
| 65 | `call_ext` | 7 | `CallExtLoaded`/`CallLib` | **S** (CallLib always returns null; any rustg/auxtools call is null) | `code/__DEFINES/rust_g.dm:45` |
| 66 | `oviewers` | 6 | `OViewers` | **M** | — |
| 67 | `get_step_rand` | 6 | `GetStepRand` | **M** | — |
| 68 | `alist` | 5 | `NewAlist` | **M** — affects `global_vars/Initialize` (§6) | `code/controllers/subsystem/networks/id_access.dm:535` |
| 69 | `arccos` | 5 | `ArcCos` | **M** | `code/modules/mob/living/living_fov.dm:44` |
| 70 | `url_decode` | 5 | `UrlDecode` | **M** | `code/modules/unit_tests/tgui_create_message.dm:21` |
| 71 | `winexists` | 5 | `WinExists` | **M** | `code/_js/byjax.dm:38` |
| 72 | `tan` | 3 | `Tan2` (BYOND 516) | **M** | — |
| 73 | `winshow` | 3 | `WinShow` | **M** | `code/_onclick/hud/map_popups.dm:85` |
| 74 | `stat` | 3 | `Stat` | **M** | — |
| 75 | `winget` | 3 | `WinGet` | **M** | `code/datums/browser.dm:253` |
| 76 | `shell` | 3 | `Shell` | **M** | `code/__HELPERS/shell.dm:29` |
| 77 | `walk` | 4 | `Walk` | **S** (under-pop) | `code/controllers/subsystem/movement/movement_types.dm:172` |
| 78 | `walk_to`/`walk_away`/`walk_towards`/`walk_rand` | 4/3/2/2 | `Walk*` | **S** (under-pop) | — |
| 79 | `ckeyEx` | 2 | `CKeyEx` | **M** | — |
| 80 | `arcsin` | 2 | `ArcSin` | **M** | — |
| 81 | `sha1` | 1 | `Sha1` | **M** | — |
| 82 | `addtext` | 1 | `AddText` | **M** | `code/modules/modular_computers/file_system/programs/budgetordering.dm:84` |
| 83 | `isinf`/`isnan` | 1/1 | `IsInf`/`IsNaN` | **M** | `code/__DEFINES/maths.dm:1` |
| — | `vector` `pixloc` `bound_pixloc` `bounds` `obounds` `get_steps_to` `load_ext` `startup` `shutdown` `noise_hash` `ftime` `missile` `spantext` `nonspantext` `splicetext` `values_*` `sign` `lerp` `fract` `trunc` `trimtext`(ok) `ispointer` `islist`(ok) | 0–4 each in source | missing / stub | low priority unless 516-idioms appear later |

**Not builtins at all (do not chase as runtime gaps):** `get_turf` (3511), `get_area` (528), `isatom` (168), `can_see` (91), `get_line` (29), `type2top` (1), `type2parent` (6) are tgstation `/proc` definitions, not BYOND builtins. The runtime does not need to implement them; they will work once the opcodes they are built from work.

**Canonical 516-only builtins absent from the inventory (unused by tgstation source so far):** `values_sum`, `values_product`, `values_dot`, `values_cut_under`, `values_cut_over`, `sign`, `lerp`, `bound_pixloc`, `load_ext`, `vector`, `pixloc`, `astype`, `clamp`, `ceil/trunc/fract`, `isnan/isinf` — all are 516 additions (`dmasm/versions.rs::NEW_IN_516` plus math families). tgstation is built with 516.1667, so they can appear in future builds.

---

## 3. Suspicious / partial implementations (right arm exists, wrong builtin behaviour)

These are the ones most likely to bite after the "unimplemented opcode" walls are removed. Opcode references are from `opcodes_missing.md` §3.

1. **Trigonometry is BYOND-515 shaped, but tgstation is compiled by BYOND 516.** `sin/cos/tan` compile to `Sin2/Cos2/Tan2` (0x182–0x184, verified in `tgstation.dmb`: `/proc/color_matrix_rotate_hue` disassembles to `Sin2; Cos2`). The runtime has only `Tan/ArcTan/ArcTan2` (0x144–0x146) and no `Sin/Cos` (0x0c2/0x0c3) either, so **every** `sin()`, `cos()`, `tan()`, `arcsin()`, `arccos()` call dies. 124 dmb occurrences (Sin2 54 + Cos2 48 + ArcCos 19 + ArcSin 2 + Tan2 1).
2. **`builtin_call` fallbacks do not cover compiled calls.** `text2file` is a good example: `builtins.rs` implements it, but the compiler emits `Text2File` 0x99, which has no arm — 17 dmb uses fail. Same class: `length/file/file2text/fexists/text2path` fallbacks are only for dynamic dispatch; their opcodes happen to be implemented, so they work. **Do not treat `builtin_call` presence as coverage.**
3. **Type predicates are tag-only in `builtin_call`.** `ismob/isobj/isturf/isarea/isdatum` test `v.tag == 0x08/0x09/0x0A/0x0B/0x20`, i.e. *typepath constants only*. Object instances are tag `0x29` in this runtime, so `ismob(M)` on a live mob returns 0 even through dynamic dispatch. And the compiled opcodes (`IsMob` 0x14, `IsObj` 0x15, `IsArea` 0x16, `IsTurf` 0x17, `IsLoc` 0x13, `IsMovable` 0x149) are entirely missing. `istype()` is the only correct type test (0x7d + chain walk).
4. **`ispath` (dynamic) accepts any type tag** and ignores the second argument; canonical `ispath(x)` means "is a type path constant", and 2-arg form is `IsSubPath` (0xf6, implemented for compiled code).
5. **`locate()` is one-third implemented.** `LocateRef` (0x5b) only implements the type-path search — its arm returns null for ref-string/tag-string forms; `LocatePos` 0x5a (423 dmb uses) and `LocateType` 0x97 (1590 dmb uses) are missing, so `locate(x,y,z)` and `locate(/type, container)` always error.
6. **`pick()` weighted form missing.** Plain `pick(L)`/`Pick` (0xd2) works; weighted `pick(10; A, 90; B)` compiles to `PickSwitch` 0x79 (891 dmb uses) or `PickProb` 0xb1, neither implemented. First dmb use is in `global_vars` init (`InitGlobalnt_fax_department`), i.e. boot path.
7. **Step/walk family arms are stack-wrong.** `Step` (0x86) pushes a number where BYOND is 2→0 and writes the test flag; `StepTo`/`StepAway` pop one value too few; `Walk*` under-pop. So even the *implemented* step/walk builtins corrupt the operand stack. `GetStep*`/`GetDist`/`GetDir` (0x90–0x96) are missing outright.
8. **List procs: implemented names, wrong contracts** (BYOND DM Reference):
   - `Add`: docs `Add(Item1,Item2,...)` — only first item is appended; list argument is appended as one element instead of concatenated; no assoc form. (`L.Add(list2)` is common.)
   - `Remove`: docs returns `1` if anything removed, `0` otherwise — arm returns null. Only handles one item; assoc handling is heuristic.
   - `Find`: docs `Find(Elem, Start=1, End=0)` — arm ignores `Start/End` and never searches assoc **keys**; returns first positional match only.
   - `Copy`: docs returns a new list — arm copies only positional items and **drops the assoc keys/values** (`L.Copy()` is used to shallow-copy assoc lists everywhere in tgstation); `Start/End` clamp logic also differs at edges.
   - `Cut`: same assoc loss; docs `Cut(Start=1,End=0)`.
   - `Insert`: docs `Insert(Index,Item1,Item2...)` returns the index following inserted items — arm inserts one item and returns null.
   - `Join`: docs `Join(Glue,Start=1,End=0)` — arm ignores `Start/End`; non-text items are rendered via `render_val`, which may not match BYOND's `num2text` formatting.
   - `RemoveAll` and `Splice` (canonical 516 list procs) are missing entirely.
9. **String builtins with ignored arguments or wrong edge cases:**
   - `replacetext`: start/end ignored; BYOND's non-Ex form is case-insensitive, but both `ReplaceText` and `ReplaceTextEx` arms are the same case-sensitive byte replace.
   - `splittext`: `include_delimiters` popped and ignored; empty delimiter falls back to per-character split (BYOND returns the original string in a one-element list).
   - `sorttext`: equal adjacent elements mark "not sorted" (returns 0), BYOND returns 0 only for mixed order; our implementation returns 1/-1/0 correctly only for strictly monotone sequences.
   - `num2text`: Rust shortest-float instead of BYOND's `%.*g`-style 6-significant-digit formatting; affects `[x]` interpolation in `Format` too, which uses `render_val`.
   - `time2text`: format string ignored — always `HH:MM:SS`.
   - `copytext` / `findtext`: byte-indexed; canonical text indexing is character-indexed for UTF-8 (Char variants exist as separate opcodes but plain forms are used everywhere).
10. **Object/constructor stubs:** `image()` allocates an empty `/image` (0xd3/0xd4 ignore args; `NewImage` 0x61 missing) so every image is blank; `matrix()` builds an empty `/matrix` (0x12a); `icon()` constructor works (`New` on `/icon`) but every icon transform op (`IconStates`, `IconCrop`, `IconScale`, …) is missing; `fcopy_rsc` is identity; `regex` returns null; `filter` returns null; `call_ext`/`CallLib` always returns null (breaks all rustg/tgs calls); `del` is a no-op.
11. **Control-flow-adjacent builtin usage:** `for(x in view()/range()/oview()/block())` / `for(k,v in L)` produce **empty iterators** because `IterLoad` only supports kind 5 (`opcodes_missing.md` §3); that turns many builtin-heavy loops into no-ops without an error. `spawn()` label placement is inverted (child vs parent), `Try/Catch` is a no-op, `SetVarExpr` doesn't push, `EmptyList` doesn't pop its length — all can corrupt the stack inside otherwise-working builtins.

---

## 4. Top 15 gaps for booting tgstation subsystem `Initialize`

Two kinds of evidence are combined: (a) the static decode of the six subsystem `Initialize` procs that contain missing opcodes (from `opcodes_missing.md` §6.3), mapped back to the builtin proc names; (b) the opcodes/builtins used in the wider boot chain (`/world/New` → `Genesis` → `Master/New` → `global_vars` init → `Master/Initialize` → `init_subsystem`).

| # | Gap (builtin / opcode) | Why it blocks or breaks Initialize | Evidence |
|---:|---|---|---|
| 1 | `flist()` → `FList` 0x0ac | Directly present in two subsystem `Initialize` procs; reaching either aborts that subsystem | `/datum/controller/subsystem/ticker/Initialize`, `/datum/controller/subsystem/title/Initialize` |
| 2 | `isturf()` → `IsTurf` 0x17 | Present in `icon_smooth/Initialize`; also 930 dmb uses in early atom init | `/datum/controller/subsystem/icon_smooth/Initialize` |
| 3 | `locate()` type form → `LocateType` 0x97 / `LocatePos` 0x5a | `radioactive_nebula/Initialize`; 1590 + 423 dmb uses — job spawnpoint/turf selection is locate-heavy | `/datum/controller/subsystem/radioactive_nebula/Initialize` |
| 4 | `get_step()` → `GetStep` 0x90 | `spatial_grid/Initialize`; 7,577 dmb uses (the single most-used missing opcode) | `/datum/controller/subsystem/spatial_grid/Initialize` |
| 5 | `ckey()` → `CKey` 0xa8 | `stickyban/Initialize`; 149 dmb uses; also `/world/IsBanned` | `/datum/controller/subsystem/stickyban/Initialize` |
| 6 | `params2list()` → `Params2List` 0xb8 | `stickyban/Initialize`; 126 dmb uses; `/world/Topic` depends on it | `/datum/controller/subsystem/stickyban/Initialize` |
| 7 | `alist()` → `NewAlist` 0x17c | Consumed by `global_vars` global-init procs (`InitGlobaladmin_states` etc.); global_vars runs before Master.Initialize; 5 dmb uses | `opcodes_missing.md` §2 first-use site |
| 8 | weighted `pick()` → `PickSwitch` 0x79 | 891 dmb uses; first use is a `global_vars` init proc (`InitGlobalnt_fax_department`); plain pick already works | first-use site |
| 9 | `step()` statement → `Step*` 0x86–0x8f stack bugs | Any `step()`/`walk()` on the boot path corrupts the operand stack even though the arm "exists"; fix stack effects (2→0/3→0 + flag) | `opcodes_missing.md` §3 |
| 10 | `ismob()`/`isarea()`/`isloc()`/`ismovable()` → 0x14/0x16/0x13/0x149 | 645 / 804 / 258 / 219 dmb uses; pervasive in subsystem helpers called from Initialize/fire | top missing-opcode table |
| 11 | `view()`/`oview()`/`range()`/`orange()` in `for` loops → `IterLoad` kinds 7/8/13/14 + `View`/`Range` opcodes | Iterators currently empty → initialization loops silently do nothing (worse than erroring); opcodes 0x1b/0x1c/0x59/0xad missing | `opcodes_missing.md` §3 |
| 12 | `get_dist()`/`get_dir()` → 0x95/0x96 | 1,197 / 510 dmb uses; geometry helpers called by nearly every spatial subsystem during init/fire | top missing-opcode table |
| 13 | `clamp()` → 0x14a | 833 dmb uses; used by economy/explosions/etc.; one-line implementation, cheap unblock | top missing-opcode table |
| 14 | `text2file()`/`file` logging → `Text2File` 0x99 | 17 dmb uses; world init/log flushing (`world/New` log setup paths) currently error where a dynamic fallback exists but compiled code doesn't reach it | §2 row 54 |
| 15 | `call_ext()` / `CallLib` 0x116 stub | 191 dmb uses; TGS/rustg/auxtools extend calls return null during init/reporting. Implement `CallExtLoaded`/`LoadExt` (0x179/0x17a) or make `CallLib` fail loudly | `opcodes_missing.md` §3 |

**Caveats on the boot picture**
- Per `opcodes_missing.md` §6.1, the *first* boot blocker is **not** opcode/builtin coverage: `/world/Genesis` currently fails with a DM-level `CRASH: Invalid stack recipe ...` (`code/datums/components/crafting/_recipes.dm:94`) before the Master subsystem loop.
- Once that is fixed, the observed "no subsystem `Initialize` called" (`proc_calls=16082 master_Init=1 sub_any=598 subsystem_Init=0`) is a **dispatch.rs** problem: dynamic `dynamic_proc("Initialize")` and `dynamic_proc("init subsystem")` calls fall back to `/world/proc/_` (proc 0) instead of resolving the subsystem proc (`opcodes_missing.md` §6.2). That must be fixed before any of the 15 gaps above can even be reached (gaps 1–6 are exactly the six `Initialize` procs whose first executed line trips a missing opcode).
- `browse`/`browse_rsc`/`output` are compile-time push/pop in 516, so their missing opcodes are not boot blockers for a headless runtime; no need to implement them for Initialize.

---

## 5. Quick-win ordering (suggested)

1. **Stack/flag correctness first** (no new semantics): `SetVarExpr` push, `EmptyList` pop, `Step/Walk*` stack effects, `CmpText` flag, `PushCache/PopCache` index-0 semantics, `Spawn` label placement. These silently corrupt everything else.
2. **One-line opcodes that unblock subsystem Inits:** `FList`, `IsTurf`, `IsMob`, `IsObj`, `IsArea`, `IsLoc`, `IsMovable`, `CKey`, `Params2List`, `List2Params`, `Clamp`, `GetDist`, `GetDir`, `GetStep*`, `LocatePos`, `LocateType`.
3. **516 math/phi:** `Sin2`, `Cos2`, `Tan2`, `ArcSin`, `ArcCos`, `Ceil`, `Trunc`, `Fract`, `IsNaN`, `IsInf`, `Sign`, `Lerp`, `AsType`, `NewAlist`; these are mechanical.
4. **Semantics of existing arms:** `replacetext` (case/start/end), `splittext` include_delimiters, `sorttext`, `num2text`, `time2text` format, `del`, `regex`, `filter`, `matrix`, `image` field population, list procs (`Copy/Cut` assoc preservation is the big one).
5. **Then** the heavier subsystems: `view/range/orange/viewers/hearers` + `IterLoad` kinds, `Animate`, `rgb`, `icon` ops, and `call_ext`.

---

*Audit produced read-only against the snapshot above; only this file was written. Companion opcode-level evidence and the pre-existing probe harness live in `opcodes_missing.md`, `diff_results.md`, `probes_diff/`, `probes_intrinsics/`.*
