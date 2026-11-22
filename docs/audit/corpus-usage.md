# Corpus usage: which built-ins SS13 codebases use, and which of them rustyond lacks

Scope: every built-in proc, var, type, operator, constant and text macro in the DM reference
index (`../byond-re/docs/byond-516.1667/ref-text/INDEX.tsv`), plus syntax and engine features
(call_ext/byondapi, filter types, `::`, `?.`, `set waitfor`/`background`, operator overloads,
legacy `_dm_db_*`), counted in 11 codebases by `tools/scripts/dm_feature_scan.py`. The counts
were cross-checked against `src/` (opcode arms in `runtime/execute.rs`, `BUILTIN_PROCS` /
`NOOP_BUILTINS` in `runtime/dispatch.rs`, var names) and `docs/RUNTIME-STATUS.md` Known gaps.

## Corpus

Only the files each codebase's `.dme` includes were scanned, following includes recursively.
The other eight were shallow clones in `.corpora/` (gitignored) on 2026-11-21. All clones
succeeded.

| name | repo | rev | files | family |
|---|---|---|---|---|
| tg | ../tgstation | d00bafbf740 | 7522 | /tg/ |
| monke | ../Monkestation2.0 | e2c4eb658cf | 9133 | /tg/ fork |
| void | ../Voidcrew | d2323443b3c | 7795 | /tg/ fork |
| nova | NovaSector/NovaSector | d177b742 | 10410 | /tg/ fork |
| bee | BeeStation/BeeStation-Hornet | dd96a51 | 5301 | old /tg/ fork |
| goon | goonstation/goonstation | 085d1c7 | 3630 | Goon |
| paradise | ParadiseSS13/Paradise | 72f3f61 | 3858 | Paradise |
| cm | cmss13-devs/cmss13 | bd93b7e | 2826 | CM (Bay/tg mix) |
| bay | Baystation12/Baystation12 | 53760f9 | 3827 | Bay |
| vg | vgstation-coders/vgstation13 | 23f25f38 | 3200 | vg |
| aurora | Aurorastation/Aurora.3 | 1609c94 | 4679 | Bay fork |

To re-run it (it takes about 2.5 min cold; per-codebase results are cached in
`.corpora/.scan-cache`):

```
python -I tools/scripts/dm_feature_scan.py --rustyond src --rank 40 --baseline tg,monke,void,nova \
  -o scan.tsv tg=../tgstation monke=../Monkestation2.0 void=../Voidcrew goon=.corpora/goonstation \
  paradise=.corpora/Paradise cm=.corpora/cmss13 bay=.corpora/Baystation12 vg=.corpora/vgstation13 \
  bee=.corpora/BeeStation-Hornet nova=.corpora/NovaSector aurora=.corpora/Aurora.3
python -I tools/scripts/dm_feature_scan.py --natives <same roots>
```

The counts come from word matching, so read them as a ranking. `.Name(` methods are counted
for every type with that method name: `.Turn(` includes `matrix.Turn`, and `NextRow` and
`Execute` are mostly each codebase's own `/datum/db_query`. A codebase that `#define`s a name
or declares a global proc with it is listed in `defined_by`, and its count for that name is
not treated as a use of the built-in.

## Native libraries

| codebase | required at runtime | optional / gated | interface | blocker on rustyond |
|---|---|---|---|---|
| tg | rust_g (`RUSTG_CALL` = call_ext) | dreamluau (admin Lua), navmap_pathfinder (native pathfinder; falls back to DM when its version check throws), byond-tracy (`prof.dll`, define), auxtools debugger (env var) | rust_g: C ABI. dreamluau and navmap: **byondapi** (`"byond:..."`). tracy and auxtools: **hook BYOND internals** | byondapi is implemented, but tg ships 32-bit builds of dreamluau and the native pathfinder; with 64-bit builds (`*64.dll`) they load. Otherwise TG falls back to DM pathfinding. |
| monke | rust_g | dreamluau, **byond-memorystats** (`memorystats.dll`), tracy, auxtools debugger | memorystats calls functions exported from byondcore.dll, as its own comment says, so it **needs BYOND internals** | memorystats can't work. It is optional: SSmemory_stats is config-gated and goes no-fire when the DLL is missing, but on rustyond the DLL is present and its call would fail. |
| void | rust_g | dreamluau, tracy, auxtools debugger | as tg | as tg |
| nova | rust_g | dreamluau, navmap_pathfinder, tracy, auxtools debugger | as tg | as tg |
| bee | rust_g | auxtools debugger (`AUXTOOLS_CHECK` macros, unused by gameplay), tracy | C ABI, plus internals hooks for the optional ones | none required |
| goon | rust_g (`call()` and call_ext) | tracy (`TRACY_DLL_PATH`), auxtools debugger | C ABI | none required |
| paradise | **rustlibs** (MILLA atmos, DB, HTTP, redis, logging) | tracy (`ENABLE_BYOND_TRACY`) | **byondapi only**: `RUSTLIB_CALL` is `call_ext(RUSTLIB, "byond:[func]_ffi")` | byondapi is implemented (needs a 64-bit rustlibs build); not yet run against rustlibs. |
| cm | rust_g | tracy, auxtools debugger | C ABI | none required |
| bay | byhttp (`call()`, webhooks), libmysql through the legacy `_dm_db_*` built-ins | tracy (`tracy.dll`), auxtools debugger | byhttp: C ABI. MySQL: the BYOND Db opcodes (0xe9-0xf4) | The legacy DB opcodes are unhandled, so the database layer fails. byhttp works. |
| vg | rust_g | tracy (`lib_path` init), auxtools debugger | C ABI | none required |
| aurora | rust_g (through `dll_call` -> `call_ext(dll, func)(arglist(...))`), **bapi** (`read_dmm_file` in the map reader), libmysql through `_dm_db_*` | tracy-disk, auxtools debugger | bapi: **byondapi**. rust_g through `dll_call` probably compiles to `CallLibArgList` (0x117), which is unhandled. MySQL: Db opcodes. | **Hard blocker.** The DB is legacy Db and `dll_call` needs 0x117. bapi (byondapi) is implemented but not yet run (needs a 64-bit build). |

The TGS DMAPI is pure DM in every codebase (world.Topic and world.Export), not a DLL. Nothing
in this corpus loads auxmos, extools, auxlua, auxcleanup or dmjit at runtime. The `auxlua.dll`
strings in the /tg/ family are dead references next to dreamluau. **Auxtools and byond-tracy
patch byondcore.dll in memory and can never work on rustyond.** Every codebase uses them only
for its optional debugger or profiler, and each one checks the library loaded (or a define) first.

Skin controls found in `.dmf` files: MAIN, CHILD, BROWSER, MAP, OUTPUT, INPUT, LABEL and
BUTTON everywhere. goon also uses GRID and INFO, and bay and vg use INFO (the legacy stat panel).

## Gap table

Total = uses summed over all 11 codebases. "cb" = how many of the 11 use it.

| item | DD behaviour | rustyond now | status | impact | size |
|---|---|---|---|---|---|
| `animate()` (6933 uses, 11 cb; ANIMATION_PARALLEL 839, ANIMATION_RELATIVE 526) | Queues an appearance animation that is sent to clients | `runtime/animate.rs`: end state, chaining, flags, tags; frames for held map objs/mobs, the own mob and screen atoms, not turfs, areas, images, client.color or filters | partial | TG, client | M |
| `generator()` and `/generator` (711 calls + 650 type refs, 11 cb) | Makes a generator datum for particles and `Rand()` | Implemented (`runtime/generator.rs`, probe `generator`); generator arithmetic remains | partial | TG | S |
| `particles` var and `/particles` (1609 + 1046 uses, 11 cb) | Particle sets drawn by the client | NETWORK-PROTOCOL.md says rustyond sends zero particle counts | missing | TG, client | L |
| `vis_contents` (1665 uses, 1313 `+=`; vis_flags 573) | Sent to clients as visual children | Special lists in `src/runtime/vis.rs`; `0x00d8` for entries the client holds; nullspace entries not sent yet (`docs/NETWORK-TODO.md`) | partial | TG, client | M |
| `filters` (622; most-used filter types alpha 82, color 48, rays 43, drop_shadow 36, layer 32, outline 31) | Filter list sent on the appearance | `runtime/filters.rs` builds filter values. Nothing under `src/net` mentions filters | missing (wire) | TG, client | M |
| `/icon.Turn()` / `.Flip()` (676 / 45 `.Turn(`, includes matrix.Turn) | Rotates or flips icon pixels | Implemented (probe `iconproc`); non-right angles are not dd.exe's sampling (about 4% of pixels differ) | partial | TG | M |
| `icon.Blend()` with a simple operand (1596 `.Blend(`) | Blends with a colour or icon | `IconBlendSimple` (0x0e0) and `IconBlend` (0x119) both handled; icon operands pair states, grow dirs and frames and round as the engine (FUN_10095880), colour operands follow addIconCol and friends (probes `iconblend`, `iconops`, `iconproc`) | done | TG | M |
| `icon.DrawBox()` (180, 11 cb; vg 70) | Draws a rectangle | `IconDrawBox` (0x105) unhandled (also in Known gaps) | missing | TG | S |
| `icon.SwapColor()` (55), `icon.SetIntensity()` (29) | Pixel ops | SwapColor implemented (probe `iconops`); `IconIntensity` (0x0e1) unhandled | partial | TG | S |
| `stat()` (261: vg 99, bay 81, goon 67, aurora 10, cm 4); `client/Stat()` and `atom/Stat()` overrides (62); `statpanel()` (59: vg 34, bay 21, goon 4) | The legacy stat panel: DD calls `client.Stat()` every 8th tick and `stat()` fills the panel | Implemented from the decompiled server (`runtime/statpanel.rs`), no oracle check yet; atoms off the client's map are sent as null | partial | SS13, client | S |
| `link()` (172, 11 cb) | Opens a URL in the client's browser | `Link` (0x007) unhandled | missing | TG, client | S |
| `text2ascii()` with a char position (301 calls) | Returns a code point | `Text2AsciiChar` (0x14c) unhandled. `Text2Ascii` (0x0db) handled | partial | TG | S |
| `newlist()` (174: vg 133, paradise 31) | Builds a list of new objects | `NewListTarget` (0x058) unhandled. The plain form is handled | partial | SS13 | S |
| `/database` (native SQLite: 60 type refs; vg 32, aurora 15, cm 5) | SQLite database | `Database` (0x12b) in `runtime/database.rs`; the `Db*` opcodes (0xe9-0xf4) are the MySQL ones below | done | SS13 | L |
| Legacy `_dm_db_*` MySQL built-ins (bay, aurora: whole DB layer) | Dantom.DB MySQL through libmysql | The same Db opcodes, unhandled | missing | SS13 | L |
| `call_ext(lib, fn)(arglist(L))` (aurora's `dll_call` wrapper for rust_g) | Calls the native function with list args | `CallLibArgList` (0x117) unhandled | missing | SS13 | S |
| byondapi `call_ext(lib, "byond:fn")` (tg 12, nova 12, monke 2, void 2, paradise 2 macro sites, aurora 1 macro) | byondapi call | `runtime/byondapi.rs` (probe `byondapi`); Known gaps list the differences | done | TG (optional), SS13 (paradise and aurora hard) | L |
| `client.MouseDrop/MouseDrag/MouseWheel` default through `..()` (219 / 28 / 16) | Passes the event on to the atom procs | In `BUILTIN_PROCS` but not `NOOP_BUILTINS`, and no other code in `src/` names them, so the call is diagnosed "unimplemented built-in" | missing | TG | S |
| `client.Export()/Import()` (client-side savefiles; `Export(` 193 includes world.Export; Import vg 31) | Stores a savefile on the client | Diagnosed "unimplemented built-in" | missing | SS13 | M |
| `world.Export()` (57 calls, 11 cb; TGS bridge, HTTP GETs) | HTTP or byond:// request | Diagnosed "unimplemented built-in" | missing | TG | M |
| `world.Reboot()` default (58) | Reboots the world | Diagnosed (Known gaps) | missing | TG | M |
| `world.OpenPort()` (60, TGS DMAPI), `world.IsBanned()` default (25), `world.IsSubscribed()` (5) | Engine defaults | Diagnosed | missing | TG | S |
| `world.GetScores/SetScores` (goon 5) | Hub scores | Diagnosed | missing | SS13 | S |
| `client.SoundQuery()` (15), `client.AllowUpload` default (10), `client.RenderIcon` (cm 4), `client.Center` (4) | Engine defaults | Diagnosed | missing | SS13 | S-M |
| `datum.Write()` default (9; savefile `<<` of datums: goon 692, aurora 271, vg 76 savefile I/O sites) | Writes the object's saved vars | `savefile_vm.rs default_write`/`default_read`, also behind `..()` | done | SS13 | M |
| `savefile.ExportText()` (32; goon 19) / `ImportText()` (16; goon 12, vg 4) | Savefile as text | proc calls on the savefile, handled (`savefile_vm.rs savefile_method`). Opcodes 0x101/0x102 are DM Script, not savefiles | done | SS13 | M |
| Client vars with no engine effect: `perspective` (317), `mouse_pointer_icon` (149), `inactivity` (85), `show_popup_menus` (39), `control_freak` (29), `preload_rsc` (27), `authenticate` (21), `show_map` (16), `virtual_eye` (11), `command_text` (6), `lazy_eye` (goon 4) | Change what the client sees or does, or report idle time | None of these names appears in `src/`, so they are plain vars | missing | TG, client | S-M each |
| `world.map_cpu` (34) | Map-send CPU share | Name absent from `src/` | missing | TG | S |
| `set background = 1` (61: goon 16, bay 21, vg 13, cm 11) | Proc sleeps on its own in long loops | `background` is never read in `src/` | unverified | SS13 | S |
| `pixloc()` / `bound_pixloc()` / `/pixloc` (goon 2+2, vg 2+2) | 516 pixel locations | `NewPixloc` (0x17f) and `BoundPixloc` (0x181) unhandled | missing | SS13 | M |
| `load_resource()` (goon 2) | Preloads a resource on the client | `LoadResource` (0x165) unhandled | missing | SS13 | S |
| `get_steps_to()` (vg 1) | Path as a list of directions | `GetStepsTo` (0x175) unhandled | missing | rare | M |
| `shutdown()` (5: tg, goon, cm, vg, nova) | Stops the server | `Shutdown` (0x05d) and `ShutdownArgs` (0x0b6) unhandled | missing | TG | S |
| `walk*()` (walk 193, walk_to 111; goon 75+31, vg 45, cm 19+28) | Repeated stepping | Accepted and does nothing (Known gaps) | missing | SS13 | M |
| `new` on a verb typepath (all non-tg codebases use `set name/category` verbs heavily: `set name` 5218 uses, tg 8) | Adds a verb | Unsupported (Known gaps, network) | missing | SS13 | M |

Not flagged by the cross-check (an opcode arm exists; this is not a proof of parity): 161 of the global procs the corpus uses,
including `alist` (927 uses), `astype` (510), `nameof` (531), `ref` (359), `refcount` (63),
`regex`, `json_*`, `rgb2num`, `gradient`, `values_*`, `vector` (73), `trimtext`, `splicetext`,
`flick`, `winset` and `winget`, `shell` (blocking: Known gaps), `call_ext` for the C ABI, and
the `::`, `?.`, `?[`, `**`, `||=`, `~=` and `~!` syntax. Nothing in the corpus uses
`noise_hash`, `ftime`, `missile`, `ispointer`, `nonspantext`, `load_ext`, `startup`, `<=>` or
`:=`, all of which are unhandled opcodes.

### Used outside the /tg/ family only (coverage risk)

These are the features tg, monke, void and nova never use, so a /tg/ boot exercises none of them:

| feature | uses (codebases) | rustyond |
|---|---|---|
| `stat()` / `client.Stat()` / `statpanel()` legacy panels | 261 / 62 / 59 (goon, bay, vg, cm, aurora) | missing (see above) |
| `text()` (deprecated formatter; tg bans it) | 1110 (vg 758, cm 247, goon 81, monke 62) | handled, but nothing tests it beyond the probes |
| `ASSERT()` built-in (tg redefines it) | 355 (vg 209, paradise 64, bay 59, goon 23) | compiles to plain DM; no gap known |
| `EXCEPTION()` | 97 (goon 45, paradise 24, bay 22) | `/exception` lacks caller/callee (Known gaps) |
| `newlist()` | 170 (vg 133, paradise 31) | partial |
| `set background` | 61 | unverified |
| `isobj()` built-in (tg macros it) | 131 (cm 53, vg 78) | handled |
| legacy `_dm_db_*` and `/database` | bay, aurora, vg, cm | `/database` handled, `_dm_db_*` missing |
| `md5`, `file2text`, `text2file`, `url_encode` built-ins (tg routes them to rust_g) | 50 / 43 / 13 / 21 (paradise, bay) | handled |
| filter types `displace` (goon 17), `ripple`, `radial_blur`, `motion_blur`, `bloom` | 24 / 7 / 4 / 2 / 16 | not sent on the wire |
| `goto` | 17 (goon, bay, vg) | handled |
| operator overloads `operator[]`, `+`, `-`, `+=`, `-=`, `\|=` | goon, cm, bay, vg, bee | handled through DM procs; unverified |
| `savefile.ImportText`, `Lock`, `Flush`; `client.Import` | goon, vg | savefile procs handled; `client.Import` missing |
| `client.North..Southwest/Center` overrides | cm, bay, vg, aurora | the default `Center` is diagnosed |
| `pixloc`, `bound_pixloc`, `obounds` | goon, vg | pixloc missing |
| `virtual_eye`, `show_map`, `lazy_eye`, `command_text` client vars | goon, cm, bay, vg, paradise, aurora | no effect |
| `/dm_filter` type paths | goon, bay, aurora | unverified |

## Quick fixes

- **`link()` (0x007):** add an arm in `runtime/execute.rs` that pops the URL and target and
  queues the same browse-to-URL output `output(url, "browser")` uses. dd.exe opens the URL
  in the client's browser (reference: `proc_link.txt`). Check the opcode's stack effect in
  `../byond-re/ghidra/annotated/interp/OPCODES.md` first.
- **`text2ascii(T, pos)` (0x14c `Text2AsciiChar`):** the same as the `Text2Ascii` arm, with
  the character position taken from the stack.
- **`newlist()` target form (0x058 `NewListTarget`):** the same as the `NewList` arm,
  instantiating each path. Check the stack effect in OPCODES.md.
- **`call_ext(...)(arglist(L))` (0x117 `CallLibArgList`):** reuse `CallLib` (0x116)'s
  native.rs path with the list expanded into arguments. Aurora's `dll_call` needs it on boot.
- **Client hook defaults through `..()`:** add `MouseDrag`, `MouseDrop` and `MouseWheel` for
  `/client` in `dispatch.rs`. Each default calls the matching proc on the atom (the
  `/client/proc/MouseDrop` reference entry says the default calls `src_object.MouseDrop`). Do
  the same for `IsBanned`/`IsSubscribed` on `/world`, which return null when there is no hub.
- **`icon.DrawBox()` (0x105), `SetIntensity()` (0x0e1):** per-pixel loops next to the
  existing icon ops in `runtime/icons.rs`. Their behaviour is in `icon_proc_DrawBox.txt`
  and `icon_proc_SetIntensity.txt`.
- **`shutdown()` (0x05d/0x0b6):** exit the server process. With an argument it ends a child
  started by `startup`, which nothing in the corpus does.

## Open questions

- Does `call_ext(lib, fn)(arglist(L))` really compile to `CallLibArgList` (0x117) in 516, and
  what does `call(lib, fn)(arglist(L))` compile to? A probe disassembly would settle it.
- Which `icon.Blend` operand forms compile to `IconBlendSimple` (0x0e0)? `icon + rgb()`
  arithmetic, a numeric blend mode, or both? A probe would settle it.
- How much of `animate()` must the VM model itself (the appearance end state, `ANIMATION_END_NOW`,
  `animate(src)` cancel) rather than only send it to clients? That needs a dd.exe probe and a
  live capture.
- Does a DD client read `client.perspective`, `mouse_pointer_icon` or `show_popup_menus` from
  the server only at login, or every time they change? That needs a live capture.
- Does the `set background` auto-sleep change TG-family timing anywhere? It is used only
  outside /tg/.
