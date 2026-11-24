# Bytecode opcodes

Scope: all 397 opcodes in `../byond-re/ghidra/annotated/interp/OPCODES.md` (handler semantics,
stack effects, error texts, version gates) against `src/opcodes.rs` (decode table) and
`src/runtime/execute.rs` `exec_body` (plus `arith.rs`, `pure.rs`, `dispatch.rs`, `scheduler.rs`,
`spatial.rs::delete_object`), with the DM reference for `rand`/`text2num`. TG usage counts come
from a full walk of `../tgstation/tgstation.dmb` (80,336 procs, every proc decoded end to end)
with the new read-only tool `tools/scripts/dmb_opcodes.py` (`--only 0x..` lists the procs using
an opcode, `--missing` lists used opcodes without an `exec_body` arm). "TG n" below means n
static uses in tgstation.dmb. Rows that overlap `lifecycle.md` (sleep, spawn, del, shutdown,
loop checks) are kept short here.

Every opcode without a match arm falls to `_ => Err("unimplemented opcode 0x..")`
(`execute.rs:4236`), a runtime error in the calling proc. Ten opcodes are also absent from the
decode table (`opcodes.rs`): 0x006, 0x026, 0x04f, 0x09c, 0x09d, 0x0bd, 0x0ce, 0x0d5, 0x0d6, 0x0d8.

## Gap table

### Not implemented (runtime error "unimplemented opcode", or a no-op where noted)

| item | DD behaviour (own words, short) | rustyond now (file:line) | status | impact | size |
|---|---|---|---|---|---|
| 0x005 Stat | `stat(name, value)`: sets a stat-panel line for usr's client | `Vm::op_stat` (`runtime/statpanel.rs`): stack effect and "bad usr" checked by probe `statpanels`; panel semantics read from the decompilation, no oracle check (needs a client) | partial | SS13 | M |
| 0x006 OutputSoundOld | legacy `target << sound(file, repeat)` at volume 100 | not decoded, no arm | missing | rare | S |
| 0x007 Link | `target << link(url)` sends a link (open URL / connect) to the client | no arm. TG 17: wiki/forum/rules/github/reportissue verbs, `/proc/_link`, `server_hop`, `tgui_window/on_message` | missing | TG, client | M |
| 0x008 OutputFtp | `target << ftp(file, name)` sends a file download | no arm. TG 10: `browseserverlogs`, `browse_files`, outfit/map/json export, `vv_do_topic` | missing | TG, client | M |
| 0x009 OutputRun | `target << run(file)` | no arm. TG 1 | missing | TG, client | M |
| 0x00a OutputKey | `target << key(file)` | no arm | missing | rare | M |
| 0x00b Missile | `missile(type, start, end)`: projectile effect to clients | no arm | missing | SS13, client | M |
| 0x026 SpawnProcCall | legacy spawn of a proc value with delay and args | not decoded, no arm | missing | rare | S |
| 0x04f NotFlag | flips the test flag | not decoded, no arm | missing | rare | S |
| 0x058 NewListTarget | builds the shared scratch list from n stack values (no copy) | no arm | missing | rare | S |
| 0x05d Shutdown | `shutdown()`: ShutdownWorld | no arm. TG 1 (`run_performance_tests`); see lifecycle.md | missing | TG | M |
| 0x05e Startup | `startup(...)`: start a server, park the proc | no arm | missing | rare | L |
| 0x09c NOP | does nothing | not decoded, no arm | missing | rare | S |
| 0x09d InputMode0 | `input()` mode 0, parks for the answer | not decoded, no arm | missing | rare | M |
| 0x0a4 WaitforEnd | decrements the legacy waitfor counter | no arm | missing | rare | S |
| 0x0b1 PickProb | weighted pick: pops count weights, jumps | no arm | missing | rare | M |
| 0x0b6 ShutdownArgs | `shutdown(addr, natural)` | no arm; see lifecycle.md | missing | SS13 | M |
| 0x0bd ToNull | replaces top with null | not decoded, no arm | missing | rare | S |
| 0x0ca CallSelfArgList | `.(arglist(L))`: re-call this proc with L as arguments | no arm (0x2f covers `argc == 0xFFFF` only) | missing | rare | S |
| 0x0ce SpawnArgList | legacy deferred call with an arglist | not decoded, no arm | missing | rare | S |
| 0x0d5 SoundSendLegacy | legacy `target << sound(file,repeat,wait,channel,volume)` | not decoded, no arm | missing | rare | S |
| 0x0d6 SoundDatumSendLegacy | legacy `target << /sound` datum | not decoded, no arm | missing | rare | S |
| 0x0d8 BadInstruction | raises `BYOND Error: bad instruction: %hu` and skips | not decoded; rustyond's text is `unimplemented opcode 0x.. at word ..` | missing | rare | S |
| 0x0df TurnOrFlipIcon | `icon.Turn()/Flip()` body opcode (mode 5 turn, 9 antialiased turn, 6 flip) | arm in `execute.rs`; the native icon value path is `icon_method_call` (probe `iconproc` T32); mode 9 gives the same pixels as mode 5 in dd.exe | done | rare | - |
| 0x0e0 IconBlendSimple | `icon.Blend(icon, fn)` at 1,1 | handled (`execute.rs`, `icon_blend` at 1,1; probe `iconblend`) | done | TG | S |
| 0x0e1 IconIntensity | `icon.SetIntensity(r,g,b)` | no arm. TG 1 (stub only) | missing | rare | S |
| 0x0e2 IconSwapColor | `icon.SwapColor(old,new)` | arm in `execute.rs` (probe `iconops` T32) | done | rare | - |
| 0x0e9..0x0f4 DB* (12 opcodes: DbNewConnection, DbNewQuery, DbConnect, DbExecute, DbNextRow, DbErrorMsg, DbClose, DbIsConnected, DbRowsAffected, DbRowCount, DbQuote, DbColumns) | legacy `_dm_db_*` MySQL built-ins: dd.exe loads `libmariadb.dll` or `libmysql.dll` at run time and resolves 19 C API functions (0x102bbd10 in byond-re's function metadata) | no arms; not investigated to completion. What is known and what an implementation needs is in the `runtime/database.rs` module notes (handlers FUN_10134ee0/FUN_10134f80/FUN_10135010 and the DMDB helpers are not annotated; probing needs a MySQL or MariaDB server) | missing | SS13 (old codebases' dbcore) | L |
| 0x100 DmsNewKernel | DM Script kernel object | no arm | missing | rare | L |
| 0x101 DmsParse | DM Script parse | no arm | missing | rare | L |
| 0x102 DmsExportText | DM Script export | no arm | missing | rare | L |
| 0x103 Eval | run DM Script text | no arm | missing | rare | L |
| 0x104 DmsPrepare | DM Script compile | no arm | missing | rare | L |
| 0x105 IconDrawBox | `icon.DrawBox(...)` | no arm. TG 1 (stub only); known in RUNTIME-STATUS | missing | rare | S |
| 0x117 CallLibArgList | `call_ext(lib, fn)(arglist(L))` | no arm | missing | SS13 | S |
| 0x12b Database | `/database` and `/database/query` procs (SQLite) | `execute.rs` arm calls `runtime/database.rs` (probe `dbsqlite`); see loaders.md for the remaining SQLite-version differences | partial | SS13 | S |
| 0x135 NonSpanText | `nonspantext(T, chars, start)` (bytes) | no arm | missing | SS13 | S |
| 0x14c Text2AsciiChar | `text2ascii_char(T, pos)` | no arm | missing | SS13 | S |
| 0x156 NonSpanTextChar | `nonspantext_char` | no arm | missing | rare | S |
| 0x15a AssignInto | `:=` operator (operator:= overload; vector/pixloc built-ins) | no arm | missing | rare | M |
| 0x15b PushCacheKey | saves the cache_key register on the operand stack | no arm. TG 1: `/obj/item/seeds/replicapod/harvest` errors when run | missing | TG | S |
| 0x15c PopCacheKey | restores cache_key | no arm. TG 1 (same proc) | missing | TG | S |
| 0x15e MakeGenerator | `MakeGenerator(type, rand, A, B)` from `/generator/New`: a native generator value kept in `_binobj` | arm in `execute.rs`, `runtime/generator.rs`; `generator()` (compiled as `new "/generator"`) now runs `/generator/New`, and `Rand` (0x022) draws from the value (probe `generator`) | done | rare | - |
| 0x165 LoadResource | `load_resource(target, files...)`: client preload | no arm | missing | SS13, client | M |
| 0x166 IsPointer | `ispointer(x)` (tag 0x3C) | no arm | missing | rare | S |
| 0x168 JsonDecodeFlags | `json_decode(T, flags)` (default flags 2 when absent) | no arm | missing | SS13 | S |
| 0x16f FTime | `ftime(file, is_creation)` | no arm | missing | SS13 | S |
| 0x172 NoiseHash | `noise_hash(...)` | no arm | missing | rare | M |
| 0x175 GetStepsTo | `get_steps_to(ref, trg, min)`: path list | no arm | missing | SS13 | M |
| 0x179 LoadExt | `load_ext(lib, fn)` handle | no arm | missing | rare | M |
| 0x17a CallExtLoaded | call a loaded-ext handle with n args. Decode table gives it two opaque words; RE says one arg count | no arm | missing | rare | M |
| 0x17b CallExtLoadedArgList | same with an arglist | no arm | missing | rare | M |
| 0x17d Spaceship | `a <=> b`: overload, else -1/0/1 (null as 0, strings by text order), else `type mismatch: cannot compare` | no arm | missing | rare | S |
| 0x17f NewPixloc | `pixloc(...)` | no arm | missing | rare | M |
| 0x181 BoundPixloc | `bound_pixloc(atom, dir)` | no arm | missing | rare | M |
| 0x128 Animate | runs `animate()` from its assoc argument list; pushes null | `runtime/animate.rs` (`animate` probe); `ANIMATION_SLICE` writes no vars, as dd.exe (probe T40/T41), but its slice node is not kept or sent (diagnosed). TG 933 | partial | TG, client | S |
| 0x08b Walk | `walk(ref, dir, lag)` starts walking | pops args, does nothing (`execute.rs:1969`); known in RUNTIME-STATUS. TG 1 each for 0x8b..0x8f | missing | SS13 | M |
| 0x08c WalkTo | `walk_to` | no-op (same arm) | missing | SS13 | M |
| 0x08d WalkAway | `walk_away` (max 0 means world default) | no-op | missing | SS13 | M |
| 0x08e WalkTowards | `walk_towards` | no-op | missing | SS13 | M |
| 0x08f WalkRand | `walk_rand` | no-op | missing | SS13 | M |
| 0x123..0x127 Walk*Speed (5 opcodes) | the walk family with a speed argument | no-op (same arm) | missing | SS13 | M |
| 0x10e WinClone | `winclone(player, a, b)`; `bad client` when it fails | pops 3, nothing sent (`execute.rs:3995`). TG 1 | missing | TG, client | M |

### Implemented but different

| item | DD behaviour (own words, short) | rustyond now (file:line) | status | impact | size |
|---|---|---|---|---|---|
| 0x022 Rand | `rand(H)` is `int(r*(H+1))`, so 0..H inclusive (DM ref: L defaults to 0); also works for a negative H; a `/generator` argument draws from the generator | `1 + int(r*H)`, so 1..H; H <= 0 gives 0 (`execute.rs:3453`). A generator value or /generator datum (subtypes too) draws from the generator (probe `generator` T28). TG 78 (e.g. `rot_react`'s `rand(4*strength*...)`) | wrong | TG | S |
| 0x145 ArcTan | `arctan(x)` in degrees; a vector argument gives atan2 of its components in degrees (0 below 1e-10); non-number 0 | returns radians, no vector case (`execute.rs:1010`). TG 10 (`get_angle_raw`, `delta_to_angle`, beams, holopads) | wrong | TG | S |
| 0x146 ArcTan2 | `arctan(x, y)` in degrees; 0 when both are below 1e-10 | radians (`execute.rs:1014`). TG 2 (`/matrix/proc/decompose`) | wrong | TG | S |
| 0x144 Tan | old-compiler `tan(x)`, degrees | `x.tan()` in radians (`execute.rs:1006`). 516 emits 0x184 instead | wrong | rare | S |
| 0x13f PushEval | re-evaluates the previous instruction's variable operand (the compound assignment target) and pushes it: `y = max(x += 5, 0)` | pushes null (`execute.rs:989`). TG 60 (darkness_adapted eyes, changeling eyes, json_database, many `ui_data`) | wrong | TG | S |
| 0x052 IterLoad kinds 15..18 | `for(x in viewers/oviewers/hearers/ohearers(d, c))` pop two args and iterate that set | no case: default arm pops only one value (leaks one) and iterates nothing (`execute.rs:2068`). TG 58 loops | wrong | TG | S |
| 0x0a9 IsIn (kind 5) | `x in container`: lists by membership; an atom container checks its contents (turf/area/movable loc tests) | only lists are searched; `x in atom` is always false (`execute.rs:2886`). Kind 6 and 19 (`in block(...)`) always false (`execute.rs:2868`). TG 2766 kind-5 sites | wrong | TG | S |
| 0x140 TestEquiv / 0x141 TestNotEquiv | `~=`/`~!`: lists compared by contents, matrices by components, pixloc/vector compares, then `operator~=` overloads; 0x141 sets the flag only on the overload path | plain `val_eq` identity (`execute.rs:990`); 0x141 always sets the flag. TG 11 (`diff_appearances`, techweb, light cutoff, can_pass_info) | wrong | TG | M |
| 0x076 Text2Num | base-10 prefix parse: leading number kept, trailing text ignored (`"12abc"` is 12), no number is null | Rust `trim().parse::<f64>()`: `"12abc"` is null, `"inf"`/`"NaN"` parse (`execute.rs:2421`). `pure::text2num_radix(t,10)` already does the strtod prefix. TG 704 | wrong | TG | S |
| 0x077 Num2Text | 6 significant digits (`%g`-like), as string interpolation | non-integers with Rust `{}` shortest round trip (1/3 is `0.33333334`) (`execute.rs:2431`) | wrong | TG | S |
| 0x081 Bnot | `~x` on an int, masked to 24 bits (`~0` is 16777215); matrix/overload paths | `(!a) as f32`, so `~0` is -1 (`execute.rs:2711`). TG 110 | wrong | TG | S |
| 0x082 LShift / 0x04d AugLShift | result masked to 24 bits | no mask (`execute.rs:2733`, `3447`) | wrong | rare | S |
| 0x083 RShift / 0x04e AugRShift | unsigned shift of the int-truncated left operand | arithmetic `i32`/`i64` shift (`execute.rs:2748`, `3448`) | wrong | rare | S |
| 0x013 IsLoc | true only for an existing mob/obj/turf/area | true for any live object id, including datums and clients (`execute.rs:1489`). TG 276 | wrong | TG | S |
| 0x024 Sleep | n >= 0 reschedules n ticks later (0 runs again this tick after others); -5 < n < 0 continues unless DD's first eligible ordinary timer is >500 ms overdue, then zero-wakes; n <= -5 continues | `execute.rs:1564-1585` parks negative sleeps on a tick-deadline proxy, not `world.tick_usage`; a backlogged negative sleep, `sleep(0)` and a NaN delay all use a zero wake (`lifecycle2` T8). TG 2 (`world.dm:331`) | partial | SS13 | M |
| 0x0f8 JmpLoop / 0x0f9 / 0x0fa / 0x12f TryJmp | loop budget: with `loop_checks` on, "Infinite loop suspected--switching proc to background..." then background; TG sets `loop_checks = FALSE`, so no limit | per-frame budget in `runtime/ticker.rs` `loop_back_jump` (0x100000, unlimited with the loop_checks=0 header bit), the warning, the background switch and a park (first park in a tick resumes that tick, a second one next tick); no instruction cap (`loopbudget` probe) | done | TG | M |
| 0x0a2 StatPanelCheck | `statpanel(name)`: pops 1, sets the **test flag** (current panel), pushes nothing | sets the flag from `Vm::op_statpanel_check`, pushes nothing; stack effect checked by probe `statpanels`, panel semantics not yet | partial | SS13 | S |
| 0x0a1 StatPanel | `statpanel(panel, name, value)`: pops 3, sends to usr's client | pops 3, `Vm::op_statpanel`; stack effect checked by probe `statpanels`, panel semantics not yet | partial | SS13 | S |
| 0x0a3 WaitforBegin | no operand; increments the waitfor counter | skips one extra word (`execute.rs:2796`); the decode table also lists no operand | wrong | rare | S |
| 0x031 Log10 (1-arg `log`) | natural log; `log(%g) is not computable` for x <= 0 | ln without the error (-inf/NaN) (`execute.rs:3707`). TG 14 | wrong | TG | S |
| 0x032 Log | `log(base, x)`; error `log(%g,%g) is not computable` for x or base <= 0 or base 1 | NaN, no error; x <= 0 not checked (`execute.rs:3712`). TG 23 | wrong | TG | S |
| 0x044 RoundN | `round(a, 0)` crashes `Division by zero` | returns `a` (`execute.rs:3333`). TG 926 | wrong | TG | S |
| 0x048 AugDiv | `x /= 0` crashes `Division by zero`; non-number `Undefined operation` | no rule check: `x / 0` gives inf (`execute.rs:3436`); binary `/` does check (`arith.rs:77`). TG 140 | wrong | TG | S |
| 0x04c AugXor | a list target is changed in place (symmetric difference) | numeric fallback: a list becomes a number (`execute.rs:3446`). TG 79 | wrong | TG | S |
| 0x06a Pow | negative base with non-integer exponent raises `illegal: pow(%f,%f)`; overload `operator**` | NaN, no error (`arith.rs:89`, `execute.rs:1477`) | wrong | rare | S |
| 0x0f5 IsPath (1 arg) | true for path tags 0x08-0x0B, 0x20, 0x24, 0x28 (list type), 0x3B, 0x3F, 0x59 | misses built-in paths (0x24 `/sound` etc.), `/image` paths (0x3F) and `/vector` (0x59); also accepts proc paths (0x26) (`execute.rs:3124`). TG 562 | wrong | TG | S |
| 0x10a Text2Path | a string resolves through TextToType (classes and proc paths); any non-string is null | reads `string_of(v.data)` for every tag, so a number or null can resolve string 0 or garbage; proc paths never resolve (`execute.rs:760`). TG 194 | wrong | TG | S |
| text opcodes on non-text | 0x06e CopyText, 0x14e CopyTextChar, 0x14d LengthChar, 0x16e TrimText, 0x071 CmpText, 0x072/0x073 SortText, the 0x06f find family: a non-string reads as empty (LengthChar falls back to the generic `length`) | call `string_of(v.data)` without a tag check, so a number/null/list reads an arbitrary string-table entry (`execute.rs:1033,1038,1099,2357,3496,3539,3672,3681`) | wrong | TG | S |
| 0x148 Ref | `ref(x)` / `\ref`: `[0x<BYOND type id><index>]` (mob 0x03, obj 0x02, turf 0x01, area 0x04, list 0x0F, datum 0x21, ...) | `[0x` + rustyond's internal tag `<< 24` (`0x29` for every object) (`execute.rs:1029`); known in RUNTIME-STATUS. Visible in hrefs, logs and `REF()` | wrong | TG, client | M |
| 0x05b LocateRef | resolves any ref text (lists, clients, images, appearances), tags, and type-path text | only `[0x29xxxxxx]` objects and tags (`execute.rs:2148`); `locate(ref(list))` is null | partial | SS13 | M |
| 0x00c Del | per type: turf replaced by `world.turf`; area/obj/mob/datum `Del()`; client disconnected; world shut down; list and savefile freed; anything else `bad del` | only tag 0x29 objects; turfs and areas skipped without `Del()`, clients ignored (`spatial.rs:281-287`), lists/world/others ignored (`execute.rs:3766`). TG 18 (qdel hard-delete, admin `del-all`, TGS `TerminateWorld` uses `del(world)`) | partial | TG | M |
| 0x0e5..0x0e8 Viewers / OViewers / Hearers / OHearers | mobs that can see (or hear, ignoring light) the centre, using their own sight | mobs inside the centre's visible range; hearers uses the same visibility (`execute.rs:1790`). TG 93 | partial | TG | M |
| 0x06b Turn | icons and `/icon` objects through the icon turn helpers; datums with turn flags; numbers in 45-degree steps; vectors (`bad angle`, `rotation must be around a vector`); others overload then `bad turn` | numbers and matrices only; icons, vectors and errors missing (`execute.rs:2292`). TG 170 | partial | TG | M |
| 0x14a Clamp | a list argument is clamped element-wise in place | number only (`execute.rs:1540`). TG 750 | partial | SS13 | S |
| 0x021 Prob / 0x0da RandSeed | MT19937 (`MTRand`) for dmb >= 500; legacy RNG below | xorshift / LCG (`builtins.rs:452`, `execute.rs:705`): same distribution, but a seeded sequence differs from DD | wrong | rare | M |
| 0x023 RandRange | `low + int(r*(high+1-low))`, so reversed bounds still produce values; bounds are not truncated first | bounds truncated, span clamped to >= 1, so `rand(5,1)` is always 5 (`execute.rs:1133`) | partial | rare | S |
| 0x052 IterLoad (kind 20 on non-lists) / 0x17e KeyValueIter | KeyValueIter pops a value only when the iterator kind is 20, else stores null | always pops (`execute.rs:1751`); with a non-list source the key gets null and the value gets the item | wrong | rare | S |
| 0x055 IterPop | with no saved iterator: zeroes and raises `bad loop operation` | silently pops (`execute.rs:2142`) | wrong | rare | S |
| 0x0fc Check2Numbers / 0x0fe Check3Numbers | `bad number` unless the top values are numbers | converts with `as_f32` (`execute.rs:3143,3149`) | wrong | rare | S |
| 0x167 JsonEncodeFlags | arg count 0 pushes null; count 1 means flags 0 | ignores the count and always pops two (`execute.rs:3892`) | wrong | rare | S |
| 0x139 JsonDecode | flags 2 (comments allowed); DD's own parser and error texts | `serde_json` (no comments), error `json_decode error: <serde text>` (`execute.rs:944`). TG 100 | partial | TG | M |
| 0x159 Num2TextRadix | `num2text(n, digits, radix)` with padding to `digits` and fraction digits | `digits` ignored, fraction truncated (`execute.rs:1058`). TG 40 | partial | TG | S |
| 0x0dd/0x114 IconStates(Mode) | mode 1/2 filter movement/non-movement states | mode popped and ignored (`execute.rs:1815`) | partial | rare | S |
| 0x0a7 TypesOf | each result keeps its own path tag | every result gets the first argument's tag (`execute.rs:2818`); `typesof(/obj, /mob)` tags mobs as objs | partial | SS13 | S |
| 0x116 CallLib | non-string lib: `call_ext() must have a library name` unless a proc (`byond:` await path); load failures are runtime errors | byondapi (`byond:`, `byond,await:`) implemented, its load failures are runtime errors; non-string lib check missing; string-interface failure returns null (`execute.rs:785`) | partial | SS13 | M |
| 0x02b CallPath / 0x0cb | text path through TextToType; external handle raises `call_ext() must be used for external calls` | only `/`-prefixed proc paths; no external check (`execute.rs:1223`, `3017`) | partial | rare | S |
| 0x039..0x03c Tl/Tg/Tle/Tge | `operator<` etc. overloads (with mirrored fallbacks and `<=>`) before the built-in rules | no overload lookup; an object on the left is `type mismatch` (`arith.rs:245`) | partial | rare | M |
| 0x03d UnaryNeg | `operator-` overload; `bad object` | numeric/vector only (`execute.rs:3318`) | partial | rare | S |
| 0x062..0x067 inc/dec | non-numbers try `operator++`/`operator--` (mode 2 or 6) | always numeric `as_f32() ± 1` (`execute.rs:2218`) | partial | rare | S |
| 0x043/0x169/0x16a/0x16b Round/Ceil/Trunc/Fract, 0x173/0x174 | component-wise on pixloc and vector; overloads for the pow forms | numbers only (`execute.rs:3326,1551,2257,1547,2271`) | partial | rare | S |
| 0x185 AsType | `astype(v, T)` uses the same type test as `istype`, so `/list` etc. work | objects only (`execute.rs:2622`). TG 149 | partial | rare | S |
| 0x033/0x034 GetVar/SetVar operands | `&x` (0xFFEF), `*p` (0xFFD5), `issaved`, `caller`/`callee` (0xFFF0/0xFFF1) | decoded to `Var::Other` (`state.rs:452-456`) | partial | rare | M |
| 0x037 Teq | flag only; the left operand stays on the stack | pushes 1/0 (`execute.rs:3315`). TG always emits `Teq Pop GetFlag`, so no observed effect | unverified | rare | S |
| 0x079 PickSwitch | 16-bit draw; first label whose threshold is not below it | `roll < thr` on an LCG draw (`execute.rs:1520`): boundary off by one draw value | unverified | rare | S |
| 0x07e..0x080 Band/Bor/Bxor | float to unsigned int, so negative operands wrap | `i32` (`execute.rs:2703`) | unverified | rare | S |
| 0x10c WinSet | raises `bad client` when the target has no client | silently ignored (`execute.rs:3980`) | unverified | TG | S |
| 0x018 Alert / 0x0c1 Input / 0x10d WinGet / 0x118 WinExists without a client | DD's result when the target has no connection is not pinned down | first button / default / `""` (`execute.rs:4139,4202,4058,4097`) | unverified | TG | S |

Counts, with families expanded to single opcodes: **missing 77** (66 with no arm, 11 no-op
arms), **wrong 56**, **partial 38**, **unverified 10**, **checked as matching 216** of 397 (no
difference found at opcode level). The matching set covers End, New (class/list/verb/builtin
paths), Format, Output, OutputFormat, Test, Not, Jmp/Jnz/Jz, Ret, IsMob/IsObj/IsArea/IsTurf,
EmptyList, NewList, View/OView/Range/ORange and their Target forms, Block/BlockTarget/
BlockXYZ(Target), Spawn, BrowseRsc, IsIcon, Call/CallStatement, CallParent(Args, ArgList),
CallSelf(Args), CallGlob, CallGlobalArgList, SetVarExpr, GetFlag, Tne, Add/Sub/Mul/Div/Mod
(probe-tabulated in `arith.rs`), AugAdd/AugSub/AugMul/AugMod/AugBand/AugBor/AugFloatMod,
PushInt, Pop, IterNext, IterPush, Num2TextSigFigs, Roll/RollStr, LocatePos, Flick, PushVal,
NewImage(Args/ArgList), Abs, Sqrt, AddText, Length, Upper/LowerText, Switch/SwitchRange,
ListGet/ListSet, IsType, DbgFile/DbgLine, the Step family and its Speed forms, the GetStep family,
GetDist/GetDir, LocateType, Shell/ShellAllowed, Text2File/File2Text/FCopy/FDel/FExists/FList/
FCopyRsc, IsNull/IsNum/IsText/IsFile/IsList/IsMovable/IsNaN/IsInf, Min/Max(List), CKey/CKeyEx,
Browse(Opt), CopyList, Read/Index (savefile), JmpOr/JmpAnd, CallName(ArgList), List2Params/
Params2List, PromptCheck, Rgb/Rgba/RgbEx/Rgb2Num, HasCall, HtmlEncode/Decode, Time2Text(TZ),
Sin/Cos/Sin2/Cos2/Tan2/ArcSin/ArcCos, Crash, NewAssocList, NewArgList, Pick, Text2Ascii/
Ascii2Text, IconNew, ShiftIcon, IconInsert/MapColors/Scale/Crop/Blend/Size/GetPixel, IsSubPath,
PopN, ForRange(Step), UrlEncode/Decode, Md5/Sha1, WinOutput/WinShow, Bounds/OBounds/BoundsDist,
MatrixNew, Try/Throw/Catch, ReplaceText(Ex/Char), Span/SplitText(Char), JoinText, JsonEncode,
RegexNew, FilterNewArgList, PushTop, SetCache(Pop)JmpIfNull, PushCache/PopCache, Text2NumRadix,
SpliceText(Char), Gradient(Index), FloatMod, RefCount, NewAlist, NewVector, Sign, Lerp and the
Values* family.

## Quick fixes (every S row)

All in `src/runtime/execute.rs`, `Vm::exec_body`, unless named.

1. **0x022 Rand**: for a numeric `n`, push `(r * (n + 1.0)).trunc()` (0..n, negative `n` too)
   instead of `1 + int(r*n)` / 0. Evidence: OPCODES.md 0x022 "int(rand*(n+1))"; dmref
   `/proc/rand` "rand(L=0,H) ... between L and H inclusive"; TG `rot_react` uses `rand(N)`.
2. **0x145 ArcTan**: number -> `x.atan().to_degrees()`; vector (`VEC_TAG`) -> `y.atan2(x)` in
   degrees, 0 when both |x|,|y| < 1e-10; any other tag 0. Evidence OPCODES.md 0x145.
3. **0x146 ArcTan2**: `y.atan2(x).to_degrees()` (top is y, below is x, as popped now), 0 when both
   are below 1e-10. Evidence OPCODES.md 0x146.
4. **0x144 Tan**: use `super::pure::tan_degrees(value)` (same as 0x184). Evidence OPCODES.md 0x144.
5. **0x13f PushEval**: keep the last compound-assignment target (`Var`) decoded by the 0x45..0x4e /
   0x177 arm in a local (`last_aug_var`), and here push `self.read_var(f, &var)?`. Evidence
   OPCODES.md 0x13f; TG sequences `PushInt AugAdd PushEval PushInt Max SetVar` (dmb_opcodes walk).
6. **0x052 IterLoad kinds 15..18**: add `15..=18 =>` that pops the second argument and builds the
   item list with the 0xe5..0xe8 code (15 viewers, 16 oviewers, 17 hearers, 18 ohearers; argument
   order as there: centre on top). Factor that arm into a helper. Evidence OPCODES.md 0x052
   ("0xf-0x12 the rest of the view/range family"); TG has 58 such loops.
7. **0x0a9 IsIn kind 5**: when `cont.tag == 0x29`, test `f.contained_atoms(cont.data)` (what
   IterLoad uses for atom sources; areas through `area_contents`), and `cont == WORLD` against
   world contents. Evidence OPCODES.md 0x0a9 (turf/area loc tests in the kind-5 switch).
8. **0x076 Text2Num**: replace the `parse::<f64>()` branch with
   `super::pure::text2num_radix(&text, 10).map_or_else(Val::null, Val::num)`. Evidence dmref
   `/proc/text2num` ("Any non-numeric text following the initial portion will be ignored").
9. **0x077 Num2Text**: push `format_val(&Val::num(n), self.strings)` (integers as now,
   otherwise `format_sigfigs(n, 6.0)`). Evidence OPCODES.md 0x077 "6 significant digits".
10. **0x081 Bnot**: push `((!a) & 0xFF_FFFF) as f32`. Evidence OPCODES.md 0x081 (24-bit mask).
11. **0x082 / 0x04d**: mask the shifted result with `0xFF_FFFF`. Evidence OPCODES.md 0x082, 0x04d.
12. **0x083 / 0x04e**: shift `(a as u32) >> (b & 31)`. Evidence OPCODES.md 0x083.
13. **0x013 IsLoc**: `0x13 => matches!(kind, 0x08..=0x0B)`. Evidence OPCODES.md 0x013 + dmref
    `isloc` (mob, obj, turf or area).
14. **0x0a2 StatPanelCheck**: stack effect done; panel semantics need an oracle check with a client (`runtime/statpanel.rs`).
15. **0x0a1 StatPanel**: stack effect done; panel semantics need an oracle check with a client (`runtime/statpanel.rs`).
16. **0x0a3 / 0x0a4**: drop the `pc += 1` in 0x0a3; add `0xa4 => {}`. Evidence OPCODES.md
    0x0a3/0x0a4 (no operand) and `opcodes.rs` (no operand listed).
17. **0x031/0x032 Log**: return `Err(format!("log({}) is not computable", g(x)))` for x <= 0 and
    `Err(format!("log({},{}) is not computable", ...))` when x <= 0, base <= 0 or base == 1, with
    `g` = `format_sigfigs(_, 6.0)` (C `%g`). Evidence OPCODES.md 0x031/0x032.
18. **0x044 RoundN**: `n == 0.0` -> `Err("Division by zero")`. Evidence OPCODES.md 0x044.
19. **0x048 AugDiv**: before computing, run `self.arith_rule("/", a, b)` / `arith_error(f, "/=",
    ...)` like the 0x049 branch does. Evidence OPCODES.md 0x048 ('Division by zero').
20. **0x04c AugXor**: when `a.tag == 0x28`, replace the list contents in place with
    `list_bitwise(f, "^", a, b)`'s items (as `dm_band`/`dm_bor` do for `&=`/`|=`). Evidence
    OPCODES.md 0x04c ("list target changed in place").
21. **0x06a Pow** (`arith.rs::rule` Num,Num or the 0x3e arm): `a < 0` and `b.fract() != 0` ->
    `Err(format!("illegal: pow({a:.6},{b:.6})"))`. Evidence OPCODES.md 0x06a.
22. **0x0f5 IsPath**: accept tags `0x08..=0x0B | 0x20 | 0x24 | 0x3B | 0x3F | 0x59` (keep the 0x3B
    data-0 rule; see open question on 0x26). Evidence OPCODES.md 0x0f5 tag list.
23. **0x10a Text2Path**: non-0x06 -> null; after the class index miss, try
    `self.proc_index.get(&text)` -> `Val { tag: 0x26, data }`. Evidence OPCODES.md 0x10a.
24. **non-text reads** (0x06e, 0x14e, 0x16e, 0x071..0x073, 0x06f family): read text only when
    `tag == 0x06`, else `""`; 0x14d non-string -> reuse the 0x06d length logic. Evidence
    OPCODES.md 0x06e/0x14d (Value2Ref type 6; "non-strings go through the generic length
    helper").
25. **0x14a Clamp**: list argument -> clamp each numeric item in place and leave the list on the
    stack. Evidence OPCODES.md 0x14a.
26. **0x023 RandRange**: compute `lo + (r * (hi + 1.0 - lo)).trunc()` on the untruncated floats.
    Evidence OPCODES.md 0x023.
27. **0x17e KeyValueIter**: pop only when `f.iters.last()` has `kind == 20`, else assign null.
    Evidence OPCODES.md 0x17e.
28. **0x055 IterPop**: with `saved_iters` empty, clear `iters` and `Err("bad loop operation")`.
    Evidence OPCODES.md 0x055.
29. **0x0fc / 0x0fe**: if any of the top 2/3 values is not tag 0x2A, `Err("bad number")`; do not
    rewrite the stack. Evidence OPCODES.md 0x0fc/0x0fe.
30. **0x167 JsonEncodeFlags**: honour the count: 0 -> push null; 1 -> flags 0, pop only the value.
    Evidence OPCODES.md 0x167.
31. **0x168 JsonDecodeFlags**: new arm: count 0 -> null; pop flags when count 2 (default 2), then
    run the 0x139 body. Evidence OPCODES.md 0x168.
32. **0x135 / 0x156 NonSpanText(Char)**: mirror the 0x134/0x155 arm with "characters not in the
    set" (add `pure::nonspantext[_char]`). Evidence OPCODES.md 0x135/0x156.
33. **0x14c Text2AsciiChar**: like 0xdb but the position counts characters. Evidence OPCODES.md
    0x14c.
34. **0x16f FTime**: pop is_creation (truthy), push the file's creation or modification time in
    BYOND time units (`world.realtime` scale) or null. Evidence OPCODES.md 0x16f.
35. **0x166 IsPointer**: push 1 for a pointer value (when pointers exist), else 0 (currently every
    value: 0). Evidence OPCODES.md 0x166.
36. **0x15b/0x15c PushCacheKey/PopCacheKey**: same as 0x142/0x143 on a `cache_key` cell in
    `Frame`. Evidence OPCODES.md 0x15b/0x15c; TG `replicapod/harvest`.
37. **0x17d Spaceship**: pop b; `operator<=>` overload via `call_operator(f, a, "<=>", b)`;
    else null as 0, numbers `sign(a-b)`, texts by `cmp`, otherwise `compare_error`. Evidence
    OPCODES.md 0x17d.
38. **0x0ca CallSelfArgList**: pop the list, `bind_arglist(cur_proc, list)`, call like 0x2f.
    Evidence OPCODES.md 0x0ca.
39. **0x117 CallLibArgList**: pop list and function, then the 0x116 path with the list items as
    arguments. Evidence OPCODES.md 0x117.
40. **Legacy trivial opcodes**: add `0x9c => {}` (NOP), `0xbd` (top := null), `0x4f`
    (flip flag), `0x58` (NewListTarget = NewList), and decode-table entries for 0x006, 0x026,
    0x04f, 0x09c, 0x09d, 0x0bd, 0x0ce, 0x0d5, 0x0d6, 0x0d8 in `opcodes.rs` (generated file: fix
    `tools/scripts/gen_opcodes.py`'s source). Evidence OPCODES.md rows.
41. **0x0d8 BadInstruction**: error text `BYOND Error: bad instruction: <op>` for unknown words.
    Evidence OPCODES.md 0x0d8.
42. **0x0dd/0x114**: apply the mode filter (1 movement states only, 2 non-movement only) to the
    states list. Evidence OPCODES.md 0x114 (IconMath::IconStates(icon, mode)).
43. **0x0a7 TypesOf**: tag each result with `self.class_tags_rc[i]` instead of the first argument's
    tag. Evidence OPCODES.md 0x0a7 / DD path tags.
44. **0x159 Num2TextRadix**: zero-pad the digits to `digits` and keep the fraction in that radix.
    Evidence OPCODES.md 0x159 (FUN_10181d80 with digits).
45. **0x185 AsType**: use the 0x7d istype test (`ok`) instead of objects-only. Evidence
    OPCODES.md 0x185 (FUN_10164ac0 = IsType's helper).
46. **0x03d / 0x062..0x067 / 0x043 / 0x169..0x16b / 0x173 / 0x174**: for an object operand call
    `call_operator` with the overload symbol before the numeric path; component-wise for vectors
    via `vector_of`/`push_vector`. Evidence OPCODES.md rows.
47. **0x02b/0x0cb CallPath**: on a string, resolve through the same text-to-type lookup as
    `text2path` (fix 23); keep `bad proc`. Evidence OPCODES.md 0x02b.
48. **0x10c WinSet / 0x10e WinClone**: `Err("bad client")` when `wire_targets` finds no client
    (only after the open question below is settled). Evidence OPCODES.md 0x10c/0x10e.
49. **0x0e0..0x0e2 / 0x0df / 0x105 icon stub opcodes**: route to the existing native icon
    helpers (`icon_blend`, `shift_icon`, ...) via the variable operand, as 0xe3/0x119 do.
    Evidence OPCODES.md 0x0df-0x0e2, 0x105.
50. **0x006 / 0x0d5 / 0x0d6 legacy sound sends**: build a `/sound` from the operands and reuse the
    0x03 sound path. Evidence OPCODES.md rows.

## Open questions (need a dd.exe probe)

- `rand(5, 1)` (reversed bounds) and `rand(-3)`: confirm DD's formula gives 3..5 and -2..0.
- `ispath(/proc/foo)` and `ispath(/list)`: DD's tag list has no 0x26 but has 0x28; check both.
- `sleep(0)` ordering: does the sleeper run again in the same tick before or after
  procs already queued for that tick?
- `0x141 TestNotEquiv`: which value does `a ~! b` leave in the flag on the built-in path?
- `num2text(1e7)` and `"[1e7]"`: rustyond prints `10000000` for integers below 1e15; confirm DD
  516 does the same (it prints `1e+07` in older versions).
- `winset`/`winclone`/`alert`/`input`/`winget` with a mob that has no client: error, null, or
  default?
- PickSwitch: is the jump taken when the draw equals the threshold?
- The `for(var/mob/M in L)` filter on plain lists: is it applied by IterLoad's mask or only by
  the compiler's emitted istype? (rustyond applies the mask only to atom/range sources.)
- `in` against an atom container: confirm DD checks `contents` (expected) and whether
  `x in turf` also matches the turf's area-less loc chain.
