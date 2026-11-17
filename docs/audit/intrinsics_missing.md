# Intrinsics / lists / typepaths / object creation — audit (task-4)

Scope: `byond500/runtime-modular` (read-only audit; runtime source NOT modified).
Ground truth: real BYOND 516.1667 (`dm.exe` compile + `dd.exe` oracle) vs
`runtime-modular/target/release/byond-dmb.exe`, plus static scans of real
`tgstation.dmb` files. Raw evidence lives under `audit/probes_intrinsics/`
(probe sources + `oracle.txt` + runtime logs) and `audit/probes_diff/` (peer
probe-differ suite).

Oracle probe dirs (all compiled with dm.exe 516.1667, run under dd.exe):
`p_lists`, `p_lists2`, `p_index`, `p_index2`, `p_intrinsics`, `p_create`,
`p_types`, `p_types2`, `p_kv`, `p_bis_a1..a5`, `p_smoke`.
Static scans: `tg_oculis_scan.txt` (97,523 procs / 9.26M code words, 0 decode
errors), `tg_g_boot_profile.txt` (per-proc AM/opcode profile of the G:
tgstation boot chain).

Legend: ✅ matches, ❌ gap, ⚠️ partial/unverified.

---

## 1. Access modifiers (`src/bytecode.rs`) vs `decode_var` (`src/runtime/state.rs`)

`bytecode.rs:5-27` defines 22 `AM_*` constants, range check `0xFFCD..=0xFFF1`
(`is_access_modifier`, line 29). `decode_var` (state.rs:104-160) handles 18 of
them; counts are real occurrences in the **newer tgstation.dmb** (OculisStation,
97,523 procs, whole-file scan):

| AM | value | decode_var result | tgstation uses | notes |
|---|---|---|---|---|
| `AM_USR` | 0xFFCD | `Var::Usr` | 4,779 | frame `usr` is always null (see §2) ⚠️ |
| `AM_SRC` | 0xFFCE | `Var::Src` | 255,335 | ✅ |
| `AM_ARGS` | 0xFFCF | **`Var::Other`** | **936** | ❌ `args` list unreadable: `GetVar args` → null (probe `p_intrinsics`: `ARGS3` oracle 3 vs ours 0) |
| `AM_DOT` | 0xFFD0 | `Var::Dot` | 32,508 | ✅ |
| `AM_PTR_DEREF` | 0xFFD5 | `Var::Other` (operand consumed) | 0 | ❌ pointer feature (516 `ref()`), not used by tg |
| `AM_CACHE` | 0xFFD8 | `Var::Cache` | 18,850 | ✅ |
| `AM_ARG` | 0xFFD9 | `Var::Arg` | 202,669 | ✅ |
| `AM_LOCAL` | 0xFFDA | `Var::Local` | 323,494 | ✅ |
| `AM_GLOBAL` | 0xFFDB | `Var::Global` | 33,078 | ✅ (but no startup global-initializer pass) |
| `AM_SET_CACHE` | 0xFFDC | `Var::SetCache` | 360,790 | ✅ read/set; ❌ **nested chains in call dispatch** (§6) |
| `AM_DYNAMIC_PROC` | 0xFFDD | `Var::DynamicProc` | 100,088 | ✅ dispatch, but unresolved name falls back to `call(0)` (§6) |
| `AM_DYNAMIC_VERB` | 0xFFDE | `Var::DynamicProc` | 52 | ✅ |
| `AM_STATIC_PROC` | 0xFFDF | `Var::StaticProc` | 38,435 | ✅ |
| `AM_STATIC_VERB` | 0xFFE0 | `Var::StaticProc` | 77 | ✅ |
| `AM_CACHE_KEY` | 0xFFE3 | `Var::CacheKey` | 4,081 | ✅ |
| `AM_CACHE_INDEX` | 0xFFE4 | `Var::CacheIndex` | 4,253 | ✅ recently implemented (integer index / assoc key) |
| `AM_WORLD` | 0xFFE5 | `Var::World` → **always null**, writes dropped | **4,231** | ❌ §2 |
| `AM_NULL` | 0xFFE6 | `Var::Null` | 14,080 | ✅ |
| `AM_INITIAL` | 0xFFE7 | `Var::Initial` | 4,808 | ⚠️ only `initial(obj.field)`/`initial(typepath.field)` via class defaults; inherited/per-class override wrong on narrow dmbs (§4) |
| `AM_IS_SAVED` | 0xFFE8 | **`Var::Other`** | 1 | ❌ `issaved()` |
| `AM_PTR_REF` | 0xFFEF | `Var::Other` | 0 | ❌ `ref()` |
| `AM_CALLER` | 0xFFF0 | **`Var::Other`** | **2** | ❌ `/world/Error`, `/proc/dump_stack` |
| `AM_CALLEE` | 0xFFF1 | **`Var::Other`** | **1** | ❌ `/obj/machinery/ore_silo/proc/attempt_ban_toggle` |

Unused-in-tgstation modifier slots in the range: `0xFFD1..0xFFD4`, `0xFFD6`,
`0xFFD7`, `0xFFE1`, `0xFFE2`, `0xFFE9..0xFFEE` (all decode to `Var::Other`;
`decode_var` consumes 0 operands for them, which would desync PC if one ever
appeared — nothing in tgstation bytecode does, and none in the probe dmbs).
Note `is_access_modifier` accepts up to 0xFFF1 while the dmasm spec documents
only 0xFFCD..0xFFEF; 516 added caller/callee, so the wider range is right, but
caller/callee are unimplemented.

Other decoded-but-wrong vars:
- `Var::StaticProc/DynamicProc` `get_var` → null (only valid as a call target, OK).
- `Var::World` needs to become a real object/pseudo-object with writable fields.

---

## 2. Special variables — oracle vs ours

Probe `p_intrinsics` (oracle file vs `OUTPUT` of `--exec`):

| expression | oracle | ours | verdict |
|---|---|---|---|
| `initial(F.x)` (own class default) | 7 | 7 | ✅ |
| `length(initial(F.L))` (list var default) | 0 | 0 | ✅ (both return empty) |
| `F.type` (`/datum/foo`) | `/datum/foo` | `/datum/foo` | ✅ |
| `(new /obj).type` | `/obj` | `/obj` | ✅ |
| `istype(F, F.type)` / `ispath(F.type)` | 1 / 1 | 1 / 1 | ✅ |
| `world.name` after `world.name="PROBE"` | `PROBE` | `null` | ❌ set dropped |
| `world.maxx` | 0 | null | ❌ |
| `isnum(world.time)` | 1 | 0 | ❌ |
| `world.fps` | 10 | null | ❌ |
| `world.tick_lag` | 1 | null | ❌ |
| `isnull(usr)` in direct call | 1 | 1 | ✅ (but `usr` never propagates, see below) |
| `length(args)` in 3-arg proc (`arg3(1,2,3)`) | 3 | 0 | ❌ AM_ARGS |
| `var/global` read/write | 41 / 42 | 41 / 42 | ✅ |
| `var/static` in proc | 9 | 9 | ✅ (compiles to AM_GLOBAL) |

Missing / unverified specials:
- **`parent_type`** — no builtin var. Peer probe (`probes_diff/objects`,
  T12/T19): oracle `parent=/datum/base` vs ours `parent=null`. tgstation uses
  `parent_type` in type-walk procs (e.g. its `type2top`/`type2parent` helpers);
  also needed by `..()`-based class introspection.
- **`.vars`** — not implemented at all. Peer probe T17: oracle `varsx=21` vs
  ours null (`.vars[name]` = 21). tgstation's `global_vars/New` and admin/VV
  code use it.
- **`world` object** — read null / writes dropped (state.rs:231, `set_var`
  `_ => {}`). Boot impact: `master/Initialize` uses `world` 14×,
  `SetupLogs` 3×, `world/New` 1×, `Genesis` 1× (G: tgstation profile below).
- **`usr` propagation** — `Frame::usr` is initialised to null in `Vm::call`
  (dispatch.rs:461); real BYOND keeps the caller's `usr` through the call
  stack. 4,779 `AM_USR` sites in tgstation (e.g. `/world/Topic`,
  `WrapAdminProcCall`); unverified whether boot path depends on it, but the
  value is always null today.
- **`.type` on a typepath value** (e.g. `/obj/foo.type`) — `field_target`
  only accepts object tag 0x29 (state.rs:162), so typepath/`src`-typed field
  reads through `SetCache` return null. Not probed; presumed ❌.
- **`loc` chain / `x`,`y`,`z`** on movables — no spatial model in this VM;
  only map turfs get `loc`; `loc` chain traversal on instances is missing.
  (Spatial audit is out of this task's probes; flagged for the lead.)
- `.len` on a *string*: real BYOND 516 supports `t.len`; ours only lists.
- `.type` injection itself works (`.type` var-id from string table is stored on
  `New`); typepath tags 0x08/09/0A/0B/0x20 match the oracle-observed
  `istype`/`ispath` behaviour for objects ✅.

---

## 3. List model — the largest gap: BYOND stores assoc values attached to items

BYOND's list is an array of **items**; an "associative" entry is an item that
carries an attached value keyed by that item. The VM models it as two
independent stores (`Frame.dmlists: Vec<Vec<Val>>` + `Frame.assoc: Vec<Assoc>`
in state.rs:93-96, 16-28), which breaks every operation that mixes the two.

Oracle evidence (`p_lists`, `p_lists2`, `p_index2`, peer `probes_diff/lists`):

| case | oracle | ours | verdict |
|---|---|---|---|
| `list(1,2,3).len` | 3 | 3 | ✅ |
| `L=list(); L["a"]=5; L["b"]=6; L.len` | 2 | **0** | ❌ `.len` read ignores assoc (state.rs:236-252) |
| `list(9)` + `L["a"]=5`: `.len` | 2 | **1** | ❌ |
| `list(1,2,"a"=3).len` | 3 | **0** | ❌ ctor compiles to `NewAssocList` with numeric keys; `.len` read empty |
| `list("a"=5,"b"=6)[1]` / `[2]` / `.len` | `a` / `b` / 2 | null / null | ❌ numeric index on assoc list returns the **key**, not a value |
| `list("a"=5)[1]` | `a` | null | ❌ same |
| `list(1,2); L["k"]=3; L[3]` | non-null (`k`) | null | ❌ assoc key items are addressable by position |
| `L=list(1,2,3); L[5]=9` | runtime error *list index out of bounds* | silently resizes to 5 | ❌ write beyond len must error (state.rs:1094-1104 `v.resize`) |
| `L[9]` read on len-3 list | runtime error | null | ❌ out-of-range read must error (ListGet 0x7B) |
| `list(1,2,3).len=1` | 1 / `1` | 1 / `1` | ✅ shrink |
| `list(1).len=3` | 3 nulls, Join `1,,` | 3 nulls, Join `1,null,null` | ⚠️ resize ✅, null→text rendering ❌ |
| `list("a"=1,"b"=2).len=1` | len 1, Join `a` | len 1, Join `null` | ⚠️ assoc truncation not applied; Join wrong |
| `for(var/k in list("a"=1,"b"=2))` | `a,b,` | *(empty)* | ❌ IterLoad 0x52 kind 5 clones positional only (execute.rs:813-820) |
| `for(var/k in list(7)+["z"]=9)` | `7,z,` | `7,` | ❌ assoc items not iterated |
| `for(var/k, v in L)` (spec kind 20) | KV_ASSOC `a=5,b=6,`; KV_POS `10:,20:,30:`; KV_MIX `7:,z:9,`; count 4 | **`EXEC error: unimplemented opcode 0x17e`** | ❌ `KeyValueIter` 0x17E not implemented; `IterNext` must push key then value for kind 20; **223 sites in tgstation, incl. `/datum/crafting_recipe/New`** (Genesis crash context) |
| `x in L` (IsIn 0xA9) | `in` on list works | peer T20: `has2=0|haskey=0`; `p_types2`: `IN_TS_PATH` oracle 1 vs ours 0 | ❌ opcode dispatches on wrong kind values — dmasm spec says `IsInParams`: `0x0B`=Range, `0x05`=Value(∈list), `0x06`/`0x13`=block; execute.rs:1293-1336 checks kind `0`/`1` |
| `L += 5` when `L` is null | number `5` (isnum=1, istext=0) | string `"5"` (isnum=0, istext=1) | ❌ `dm_add` treats null as text; BYOND treats null as 0 for `+` with numbers |
| `list(1,2,1,3) -= 1` | `1,2,3` (removes **one**, the last match) | `2,3` (removes **all**) | ❌ `dm_sub_inplace`/`Remove` use `retain` = remove-all; oracle removes exactly one occurrence (probe REM_DUP; SUB_ORDER `3,1,2 -= 1` → `3,2`) |
| `list(1,1,2) -= 1` / `.Remove(1)` | `1,2` | `2` | ❌ same |
| `L |= x` / `L |= list` | union, dedup, insertion order (`1,2,3,4`) | `1,2,3,4` | ✅ |
| `L &= list(...)` | intersection (`2,3`) | **`EXEC error: call depth exceeded`** (numeric fallback turns list into `0`, then `.Join` misses → dispatch fallback calls proc 0 recursively) | ❌ 0x4A AugBand has no list path |
| `L ^= list(...)` | symmetric difference (`1,2,4`) | same crash path as `&=` | ❌ 0x4C AugXor has no list path |
| `L.Join(",")` positional | `1,2,3` | `1,2,3` | ✅ |
| `L.Join(",")` assoc / mixed | keys: `a,b` / `1,2,k` | `""` / `1,2` | ❌ Join must emit positional items **and assoc keys** (builtins.rs:407-422 uses positional only) |
| `L.Copy()` assoc | copies items **and** attached values (`a,b/2`) | `/0` | ❌ Copy positional-only |
| `L.Copy(2,3)` | `2` (1 item; end-exclusive) | `2/1` | ✅ |
| `L.Find(6)` on `list("a"=5,"b"=6)` | 0 | 0 | ✅ (value lookup only positional) |
| `L.Find(item, start)` | start respected (peer T10 `from3=4`) | start ignored | ❌ |
| `L.Remove("a")` on `list("a"=5,"b"=6)` | removes item+value → len 1, Join `b` | same result | ✅ here (coincidence; our key/value double check) |
| `.Add`/`.Cut`/`.Insert`/`.Swap` | `1,2,3,4` / `1,3,4`(Cut(2,3) end-exclusive) / `1,2,3` / `2,1` | all match | ✅ |
| `list(1,2,"a"=3)[1]`, `["a"]`, `length` | 1 / 3 / 3 | 1 / 3 / 3 | ✅ (via assoc map) |

Additional list/native gaps found while probing:
- `Text2File` opcode 0x99 is unimplemented — any DM code calling `text2file()`
  dies with `unimplemented opcode 0x99` (hit by our note() probe; also a
  logging/admin-code path in tgstation).
- `length()` on **runtime-created strings** returns 0: Length 0x6D uses
  `string_raw` (dmb table) only (execute.rs:958-963); dynamic strings allocated
  by `alloc_string` are missing from `string_raw`. Evidence: ours
  `istext(L)=1` for a generated string but `length(L)=0`.
- `Splice`/`splicetext`: opcode 0x15F/0x160 unimplemented (7+1 sites in
  tgstation); DM 516 also exposes `splicetext()` as a text native. Whether
  `list.Splice` exists is unverified (probe compile of `L.Splice` was not run).
- `NewList` 0x1A / `NewAssocList` 0xC8 are implemented; `NewAlist` 0x17C (101
  sites), `CopyList` 0xAE (90 sites) are NOT implemented in execute.rs.
- 0x17E/0x17C/0x79 etc are owned by the opcode audit; listed here because list
  semantics depend on them.

**Fix direction:** replace the split `Vec + Assoc` with a single item vector
plus `Vec<Option<Val>>` attached-value array (or item struct), i.e. one list
store where assoc entries are items with an attached value. That fixes
`.len`, numeric indexing, iteration, `in`, Join/Copy/Find, `-=`/Remove and len
resize in one place. `.len` read/write and ListGet/ListSet (`state.rs:181-206,
233-263, 296-343`, `execute.rs:1039-1106`) then operate on that model.

---

## 4. Object creation

Verified against oracle (`p_create`, peer `probes_diff/objects`):

| case | oracle | ours | verdict |
|---|---|---|---|
| own var default `var/vx=5` | 5 | 5 | ✅ |
| own list default `var/list/L=list(1,2)` len | 2 | 2 | ✅ |
| inherited vars across 2-3 classes | 1/2/`sub` | 1/2/`base` | ❌ per-type overrides |
| child override `x=7`, grandchild `x=9` | 7 / 9 / `sub` | 5 / 5 / `foo` | ❌ per-type overrides |
| `initial(P.vx)` on child instance | 7 (child default) | 5 | ❌ same root cause |
| per-instance list isolation (`A.L += 3; len(B.L)`) | 3/2 | 3/2 | ✅ (initializer procs run) |
| `new /obj/foo(42)` New args | 42 | 42 | ✅ |
| inherited `New()` when child defines none | 8 | 8 | ✅ |
| bare `new()` | `/datum` | `/datum` | ✅ |
| `.type` on instance | `/obj/foo/sub` | `/obj/foo/sub` | ✅ |
| `istype` object vs class chain | 1/1/0 | 1/1/0 | ✅ |
| `..()` parent call (peer T14) | `grand` | `grand` | ✅ |
| virtual call through `..()`/override (peer T3/T4) | `child`/`AB` | `base`/`B` (peer) | ⚠️ inherited New/proc edge cases |

**Root cause for narrow-dmb overrides** (`vgen>=516`, `large=false`, e.g. every
probe compiled by local `dm.exe`: header `world bin v516 min compatibility
v514 468`): `src/format/layout.rs` decodes the 56/60-byte class entry, computes
`overrides = tail_ids[3]` and `var_list = tail_ids[4]` (lines 262-265), but the
`ClassInfo` push in that branch **hardcodes `overrides: 0xFFFF`** (line 303-305)
— the computed value is discarded. Byte-level proof from `p_create/p.dmb`
class entries (`tail_ids[]` read at entry +0x24):

```
/obj/foo/sub/sub2  tail=[FFFF,FFFF,FFFF,0,   FFFF,FFFF]   overrides list 0 -> [67,0x2A,0x40E0,0x0]      = vx=9.0
/obj/foo/sub       tail=[FFFF,FFFF,FFFF,1,   FFFF,FFFF]   overrides list 1 -> [67,0x2A,0x40E0,0x0, 69,0x06,441] = vx=7.0, name2="sub"
/obj/foo           tail=[FFFF,6,   70,  FFFF,5,   FFFF]  tail[2]=70 initializer proc, tail[4]=5 var_list
```

So: `tail_ids[2]` = initializer **proc id** (verified: `+0x3E` in the 516
large profile holds a proc id whose code list starts `DbgLine/DbgFile/NewList/
SetVar…`), `tail_ids[3]` = **overrides** (var index + DM Value words),
`tail_ids[4]` = **var_list** pairs `(varsTableIndex, 0)`). Fix = keep the
computed `overrides` in the push (one-line class of fix), and apply overrides
**after** parent initializer procs (oracle shows child overrides win over
parent initializer-set scalars — so creation order must be
defaults→initializers→per-class overrides, verify with this probe).

Large tgstation profile (`large && vgen>=516 && rhs>=516`, both real
tgstation.dmb files) uses the other branch (`overrides = +0x42`,
`var_list = +0x46`, `initializer = +0x3E`) and is structurally correct:
- OculisStation tgstation: 66,274 classes, 18,620 with initializer proc,
  7,226 with var_list, 54,388 with overrides.
- `run_initializers` treats `class_inits[c]` as a proc index and calls it with
  `src=obj` — verified correct (`+0x3E` values are proc ids of generated procs
  with null path ids, e.g. 82787 → code list 190304 starting
  `DbgLine 7 / DbgFile / NewList 0 / SetVar set_cache(src, field…)`).
- Missing: startup **global** variable initializers (vars-table trailer list
  pairs `(globalIdx, mode)` + sb7 has 15 null-path procs on the G: file) are
  never executed before `/world/New` (known from docs; not re-probed here).

---

## 5. Typepath builtins

Oracle vs ours (`p_types`, `p_types2`; `subtypesof`/`type2parent`/`type2top`
do not compile in bare DM → they are tg-defined procs, **not natives**):

| call | oracle | ours | verdict |
|---|---|---|---|
| `istype(obj, ancestor/self/descendant)` | 1/1/0 | 1/1/0 | ✅ |
| `istype(5, /datum)` / `istype(null, …)` / `istype("x", …)` | 0 | 0 | ✅ |
| `istype(/datum/p1/c1, /datum/p1)` (typepath as subject) | **0** | **1** | ❌ IsType 0x7D & builtin treat typepath as instance (execute.rs:1107-1137; builtins.rs:324-374) |
| `istype(tp_var, …)` typepath in var | 0 | 1 | ❌ same |
| `ispath(/datum/p1)` | 1 | 1 | ✅ |
| `ispath(new /datum/p1)` / `ispath("x")` / `ispath(null)` | 0 | 0 | ✅ |
| `ispath(/proc/probe)` | **0** | **1** | ❌ IsPath 0xF5 accepts tag 0x26 (execute.rs:1550) |
| `length(typesof(/datum/p1))` | 3 | 3 | ✅ |
| `typesof(...)[1]` (order, includes self) | `/datum/p1` | `/datum/p1/c1/g1` (reverse/dmb order) | ❌ ordering differs |
| `(/datum/p1 in typesof(/datum/p1))` | 1 | 0 | ❌ IsIn kind mapping (§3) |
| `text2path("/datum/p1/c1")` | typepath, `ispath`=1 | same | ✅ |
| `text2path("/nope")` / `text2path("datum/p1/c1")` | null | null | ✅ |
| `text2path("/proc/probe")` | `/proc/probe` (proc ref) | **null** | ❌ opcode 0x10A handles classes only; proc fallback exists only in `builtin_call("text2path")` which native calls never reach |
| `type2top` / `type2parent` | undefined in bare DM (tg procs) | dead `builtin_call` shim for type2top exists (can only shadow a *dynamic* name call) | ⚠️ remove/ignore; ensure tg's own procs resolve via `/proc/<name>` |
| `initial(obj.field)` | class default of the instance's class (child override wins) | parent default (narrow override bug §4) | ❌ |

---

## 6. Cross-cutting dispatch bug found via list/object probes (affects all intrinsics)

`src/runtime/dispatch.rs:79-84` unwraps **one** `Var::SetCache` level in
`invoke()`. 516 compiles chained calls as nested set-cache, e.g. from
`p_create/p.dmb` disassembly:

```
Call set_cache(local(1), set_cache(field[438], dynamic_proc[272])), 1
```

The second `SetCache` falls into `match var { _ => {} }`, `dispatched=false`,
and `dyn_name` is `None`, so dispatch executes
`r = self.call(0, argv, depth+1, target)` (dispatch.rs:296) — **it calls proc
table index 0 (an arbitrary proc; in `p_create` that is `/obj/foo/New`) instead
of the callee**. Oracle `F.L.Join(",")` = `1,2`; ours returns the result of
running `/obj/foo/New` (`2/null`). Every `a.b.method()` (2+ dot levels) in
tgstation hits this: `master/Initialize` alone has 61 `set_cache` and 8
`dynamic_proc` uses. `get_var` handles nesting recursively, so only calls are
affected. Secondary issue: **any unresolved dynamic proc name** (missing
bitin/native) silently calls `proc[0]`; it should be an "undefined proc"
error/null. This may be the single most boot-damaging item in this report and
explains e.g. the `&=` probe's `call depth exceeded` (list∩ → number → `.Join`
unresolved → call(0) recursion).

---

## 7. Top 10 priorities for tgstation boot (G: tgstation.dmb, 516/516/516)

Per-proc AM usage in the G: file boot chain (`tg_g_boot_profile.txt`):
`/world/proc/Genesis` (proc 31): world=1, New=4, NewAssocList=2, **IsIn=1**,
FExists, FDel, OutputFormat, Format; `/world/New`: world=1, static_proc,
dynamic_proc=4; `/datum/controller/master/Initialize`: **world=14**, local=165,
set_cache=61, arg=4, static_proc=3, cache_key/cache/cache_index=2,
IterLoad=13, Length=6, ListGet=10, ListSet=3; `/datum/controller/master/New`:
global=14, usr=1, New=3, IterLoad=2, ListGet=3, TypesOf=1; `/world/proc/SetupLogs`:
world=3, global=28; `/world/Reboot`: world=2, arg=6, usr=3.

1. **Nested-SetCache call dispatch (§6)** — wrong proc invoked for every
   chained call; fix dispatch unwrap + replace `call(0)` fallback with error/null.
2. **World intrinsics (§2)** — `Var::World` is null; `world.time`,
   `world.tick_lag`, `world.name`, `world.log`, `world.maxx` used 14× in
   `master/Initialize`, 3× `SetupLogs`, 1× `Genesis`, 1× `world/New`. A
   pseudo-/world instance with fields (or special-cased get/set) is needed.
3. **AM_ARGS (`args` list)** — 936 sites; implement as a list of frame args
   (`Var::Args` → materialized positional list).
4. **KeyValueIter 0x17E + IterNext kind 20** (`for(k,v in L)`) — 223 sites in
   tgstation, incl. `/datum/crafting_recipe/New` (Genesis crash context); must
   push key then value, and `KeyValueIter` stores value, following SetVar gets
   key.
5. **Assoc list model (§3)** — assoc attached-value model fixes `.len`, numeric
   indexing, `for-in`, `in`, Join/Copy/Find, -=/Remove; subsystem dependency
   lists (`dependencies`/`dependents`) depend on it.
6. **List `&=`/`^=`** (intersection/symmetric difference) — 900 + 82 sites;
   currently corrupt the list to a number and can recurse into proc 0.
7. **`in` operator (IsIn 0xA9) kind mapping** — `0x0B` Range, `0x05` Value,
   `0x06`/`0x13` block; currently always false for `x in list` (3,334 sites;
   Genesis itself has one).
8. **`parent_type`** — peer-probed missing; tg's type-walk procs (type2top,
   config-entry abstract_type handling, typecache) rely on it.
9. **Narrow-dmb per-type overrides (`layout.rs:303` hardcoded `0xFFFF`)** —
   makes every dm.exe-compiled probe differ from the oracle and understates
   class defaults; fix before trusting further probe parity (real tgstation
   profile is unaffected structurally).
10. **`.vars`** — missing; `global_vars`/VV code; peer-probed null vs 21
    entries. (Also: `initial()` order/defaults, `usr` propagation and
    `Text2File` 0x99 are next-tier.)

Other high-frequency unhandled natives/opcodes observed on the boot path and
overlapping with this scope: `NewAlist 0x17C` (101 sites), `CopyList 0xAE` (90),
`Ref 0x148` (130), `AsType 0x185` (144 — `as` / typed loops), `SpliceText
0x15F/0x160` (8). `IterLoad` kinds for typed `for(var/mob/M in …)` and
`view/range/block` are unimplemented (only kind 5 list; kind 20 k,v).

---

## 8. Probe inventory / reproduction

- `audit/probes_intrinsics/run_probe.ps1 -Probe <dir>` — compile with
  `dm.exe`, run oracle `dd.exe -trusted` (writes `oracle.txt` via
  `text2file`), run `byond-dmb.exe --auto --quiet --exec <idx>` and print the
  `EXEC` result.
- `scan_tg.py <dmb> <opcodes.rs> <out>` — full-proc bytecode scanner
  (AM and opcode counts; 0 decode errors on both tgstation files).
- `boot_profile.py` — per-proc AM/opcode profile of the boot chain.
- Probe dirs: p_smoke, p_lists, p_lists2, p_index, p_index2, p_intrinsics,
  p_create, p_types, p_types2, p_kv, p_bis_a1..a5.
- Oracle outputs are the `oracle.txt` / `dd.err.log` files in each probe dir;
  oracle runtime errors appear only in `dd.err.log`.
