# Opcode semantics audit — `execute.rs` vs `DMASM Specification.md`

**Task:** task-3 "Audit opcode semantics: stack effects vs DMASM spec".
**Snapshot audited:** `src/runtime/execute.rs` SHA-256 `DBFC588C1EEBEDB927DB38FFB91BB37E87BC54530FFEB26C3F5AA40BEE2AC977`, 2100 lines, mtime 2026-11-14 17:49:44 (the file is being edited concurrently — line numbers are anchored to this hash).
**Reference:** `byond500/ref/dmasm/DMASM Specification.md` (row/line numbers below) and `ref/dmasm/src/instructions.rs`.
**Method:** read every executed arm, decoded the real `G:\Voidcrew-mothgen\tgstation.dmb` bytecode for `/datum/controller/master/Initialize`, `/proc/init_subsystem`, `/world/proc/Genesis`, `/world/New`, `/proc/init_subtypes`, `/datum/controller/subsystem/assets/Initialize`; scanned all 89,050 dmb procs (3.88M instructions, 0 decode failures) for opcode usage; cross-referenced teammate differential-oracle results in `byond500/docs/audit/diff_results.md`; ran the current release binary on tgstation.dmb (read-only, no build, no source edits).

**Boot-status note (important):** on the 17:48 release build the master stage loop **does execute** — stderr shows `[initsub] ss=...` for 123+ subsystems and the world log gets "Initialized X subsystem within 0 seconds!" lines; `ForRange pc=0x5c` and stage-loop `ForRange pc=0x4d8` both iterate. The previously reported "stage loop skipped" is therefore **not reproducible on this build**; the likely fix was the 0x29/0x2a result-push added at `execute.rs:654-658` (comment in source says Master.Initialize's ForRange underflowed without it). The boot did appear to spend >2 min in `/datum/controller/subsystem/assets/Initialize` (last `[initsub]` line) while burning CPU — treat that as a separate hang/perf issue, not a stack-semantics one.

Legend: **CONFIRMED-WRONG** = contradicts the spec and (where marked) the real-BYOND oracle; **LIKELY-WRONG** = contradicts the spec row but not yet oracle-verified; **MISSING** = no arm, falls to `execute.rs:2094` `Err("unimplemented opcode")`.

---

## 1. Requested opcodes — findings

### 1.1 `0x35 SetVarExpr` — **CONFIRMED-WRONG** (`execute.rs:733-737`, shared arm with 0x34)
- Spec line 271: `0x35 SetVarExpr(var) | 1 -> 1 | SetVar that leaves the value on the stack, for an assignment used as a value: b = (a = 7)`.
- Arm pops the value and pushes nothing (`let v = stack.pop(); set_var(f, var, v);`) — i.e. it is a `SetVar` (1→0). `0x34 SetVar` and `0x35 SetVarExpr` need separate arms.
- Real bytecode hit: `master.Initialize` line 430 (`subsystem.init_stage = INITSTAGE_MAX`) compiles to `PushInt 4; SetVarExpr field(7774); SetVar local(30)` — the following `SetVar local(30)` then pops the wrong value, so `subsystem_init_stage` becomes garbage and line 431 (`stage_sorted_subsystems[stage] += subsystem`) indexes under a null key. Also `world/on_tickrate_changed`; 897 procs / 1307 uses in tgstation.dmb.
- Probe:
```dm
/proc/t()
	var/a
	var/b = (a = 7) + 1
	return b          // BYOND 8; runtime: SetVarExpr drops 7 -> 1
```

### 1.2 `0x43 Round` — **CONFIRMED-WRONG** (`execute.rs:1772-1775`)
- Spec line 285: `0x43 Round | 1 -> 1 | One-argument round(x), which is floor(x)`; spec line 612 Operators confirms BYOND's own table. (The math probe `round(3.7)=3, round(2.5)=2` from real dd.exe agrees; that probe's *literals* were constant-folded so it passed trivially.)
- Arm uses `x.round()` = round-half-away-from-zero. `round(2.7)` → 3 (BYOND 2), `round(-1.5)` → -2 (BYOND -2 floor — same here), `round(2.5)` → 3 (BYOND 2).
- Real bytecode hit: `master.Initialize` line 428 stage validation `round(subsystem_init_stage) != subsystem_init_stage` (`Round` at word 0x45b). Harmless for integer stages, wrong for fractional/invalid ones (sends them to the 0x35 path above). 1113 procs / 1684 uses.
- Probe:
```dm
/proc/t(x)
	return round(x)   // t(2.7): BYOND 2, runtime 3
```

### 1.3 `0x44 RoundN` — **CONFIRMED-WRONG** (`execute.rs:1776-1781`)
- Spec line 286: `0x44 RoundN | 2 -> 1 | round(a, b): floor(a / b + 0.5) * b` (b is a *unit*, not decimal places).
- Arm treats the 2nd arg as a digit count: `m = 10^b; (a*m).round()/m`. So `round(7, 3)` → 7 (BYOND 6); `round(12, 5)` → 12 (BYOND 10); `round(0.123, 0.01)` → 0.123 (BYOND 0.12).
- Real bytecode hit: `/proc/init_subsystem` line 508 `var/seconds = round(time / 1000, 0.01)` — impl gives the un-rounded value (harmless text only here). 493 procs / 803 uses.
- Probe:
```dm
/proc/t(x)
	return round(x, 3)   // t(7): BYOND 6, runtime 7
```

### 1.4 `0x52 IterLoad` — **CONFIRMED-WRONG** (`execute.rs:791-820`)
- Spec lines 299, 185-195, 652-681. Three defects:
  1. **Assoc lists are not iterated.** `for(var/k in L)` over `list("a"=1,"b"=2)` must yield the keys; the arm copies only `dmlists[id]` (positional vector), so an assoc-only list yields **0 iterations**. Oracle proof: `diff_results.md` *lists T18* FAIL — real BYOND `sum=6|n=3`, runtime `sum=0|n=0`. This is the confirmed root of "for-in over dict does nothing".
  2. **Iterator kinds other than 5/20 are not handled.** Spec: kind 5 = list (takes 1), 6 = block (takes 2), 7 view / 8 oview / 13 range / 14 orange / 15-18 (take 2), 19 = 6-arg block (takes 6), 20 = `for(k,v in L)` (takes 1, `IterNext` pushes 2). The arm pops exactly **one** value for every kind and only fills items when `kind == 5`; for kind 6/7/8/13/14/15-18 it leaves operands on the stack (corruption) and runs the body zero times; kind 20 runs zero times. (tgstation: `range()`/`view()` loops are everywhere after boot; `for(var/k,v in L)` is ubiquitous.)
  3. **Type-filter operand is read but ignored** (`let _filter`), so `for(var/mob/M in L)` / `as` filters are not applied by `IterNext` as the spec requires (516 also emits an explicit `IsType` guard in some cases, but not all).
- Probe:
```dm
/proc/t()
	var/list/L = list("a" = 1, "b" = 2)
	var/n = 0
	for(var/k in L)
		n++
	return n        // BYOND 2; runtime 0 (oracle FAIL)
/proc/t2()
	var/n = 0
	for(var/turf/T in range(1, locate(1,1,1)))
		n++
	return n        // BYOND >0; runtime 0 + stack corruption (kind 13 pops 1 of 2)
```

### 1.5 `0x53 IterNext` — **CONFIRMED-WRONG for kind 20 / filter, otherwise OK** (`execute.rs:822-845`)
- Spec line 300: `IterNext | 0 -> 1, flag | ... Skips elements the type filter rejects. Kind 20 pushes two Values, the key then the value`. Arm pushes one value, never applies the filter, and never pushes a pair for kind 20 (so `KeyValueIter 0x17e` has nothing to take; 0x17e has no arm either).
- The null-at-end + flag + pop-iterator part is correct (top-level loop relies on it; verified against decoded loop shape at `master.Initialize` words 0x85/0x12c etc.).

### 1.6 `0x54 IterPush` / `0x55 IterPop` — **CLEAN** (`execute.rs:846-856`)
- Spec lines 301-302: push saves the active iterator before a nested loop; pop frees the active one and restores the saved one. Arm moves `iters` ⇄ `saved_iters`; for well-nested loops (exactly how the compiler emits it: `IterPush` before nested `IterLoad`, `IterPop` right after the nested loop's `Jz`) this is equivalent. Verified against decoded `master.Initialize` words 0xbd (`IterPush`) / 0x108 (`IterPop`) and 0x131/0x1bc. No change needed.

### 1.7 `0x0A9 IsIn` — **CONFIRMED-WRONG** (`execute.rs:1310-1359`)
- Spec line 384 + IsInParams line 89: operand is one of **0x0B Range, 0x05 Value, 0x06 BlockCorners, 0x13 BlockCoords**. Stack effects 2/3/7 -> 0 + flag.
- Arm matches `kind` against **0 and 1** instead. Every real instruction has 0x05/0x0B/0x06/0x13, so:
  - `x in L` (kind 5) hits the `_` arm, which pops 2 (`container, x` — count accidentally right) but **never sets `found` ⇒ `in` is always false**.
  - `x in lo to hi` (kind 0x0B) hits `_`, pops 2 of 3 ⇒ **stack corruption**.
  - Block forms (0x06/0x13) pop 2 of 3/7 ⇒ corruption.
- Oracle proof: `diff_results.md` *lists T20* FAIL — real BYOND `has2=1|has5=0|haskey=1`, runtime `has2=0|has5=0|haskey=0`.
- Real bytecode/boot proof: `Genesis` word 0x30 `IsIn 5`; `master.Initialize` word 0x325/0x1053 `IsIn 5`; `init_subsystem` words 0x94 and 0x325 `IsIn 5`. The runtime log itself shows the consequence: every subsystem prints `## WARNING: Persistence subsystem initialized, returning invalid result 2. This is a bug.` — that warning is line 514 `if(result && !(result in valid_results))` and `in` always returns 0, even for the valid `SS_INIT_SUCCESS=2`.
- Probe:
```dm
/proc/t()
	var/list/L = list(1,2,3)
	return "[2 in L]|[5 in L]"   // BYOND "1|0"; runtime "0|0"
/proc/t2()
	return "[2 in 1 to 3]"       // BYOND 1; runtime 0 + 1 operand leaked
```

### 1.8 `0x142 PushCache` / `0x143 PopCache` — **CONFIRMED-WRONG** (`execute.rs:467-471`)
- Spec lines 532-533: *"Saves `cache` into the operand stack at index 0, under every live operand. The stack size grows by one"* / *"Takes index 0 back into `cache`…"*. There is no cache stack; the saved value must be inserted **at the bottom** so the live operands keep their depth.
- Arm does `stack.push(f.cache.get())` (top) and `f.cache.set(stack.pop())` (top). Whenever there are live operands — the entire reason the sequence exists (`X?.Y` / `SetCacheJmpIfNull` + indexing) — the cache gets pushed above them and `PopCache` then pops a user operand into `cache` (and leaves the saved cache stranded below).
- Real bytecode hit: `/proc/init_subsystem` line 524 `SEND_SIGNAL(...)` emits `GetVar field; SetCacheJmpIfNull; PushCache; GetVar cache; PushVal "..." ; ListGet; PopCache` (words 0xdf-0xea); 9520 procs / 16826 pushes in tgstation.dmb.
- Note the adjacent **0x13D SetCacheJmpIfNull is also wrong**: spec line 527 says the non-null path **pops** the receiver; `execute.rs:445-457` peeks (`*stack.last()`) and never pops, so even before `PushCache` the stack already has an extra value. 11731 procs / 21137 uses. Fix both together.
- Probe:
```dm
/datum/foo
	var/x = 5
/proc/t(datum/foo/F)
	var/a = F?.x
	return a + 1     // BYOND 6; runtime: extra receiver left on stack -> 1
```

### 1.9 `0x25 Spawn` — **CONFIRMED-WRONG (inverted parent/child)** (`execute.rs:623-639`)
- Spec line 256: *"The label is where the **parent** continues, not where the child starts: the frame is copied with its position already on the body, then the parent jumps to the label."*
- Arm does the reverse: the queued child task starts at `pc = l` (the label) and the parent falls through into the body (`pc += 1`). So the spawned body runs **inline in the parent** and the queued task re-runs the code after the spawn block. 964 procs / 2174 uses in tgstation.dmb.
- Probe:
```dm
/proc/t()
	var/n = 0
	spawn(0)
		n = 1
	n += 10
	return n         // BYOND 10 (body deferred to child); runtime 11 (+ child re-runs continuation later)
```

### 1.10 `0x29 Call` / `0x2A CallStatement` — **result push is CORRECT; missing 65535 arglist marker (CONFIRMED-WRONG)** (`execute.rs:640-659`)
- Spec lines 259-260: both push one result (statement calls get an explicit `Pop`) — arm now matches; do not revert the fix at lines 654-658.
- Spec lines 168-176: *"On `Call`, `CallStatement` and `CallParentArgs` the value **65535 is not a count**. It means one Value is on the stack and it is a list to spread over the callee's parameters."* Arm reads `argc` verbatim, so `argc = 0xFFFF` → pops 65535 stack entries (draining real operands, filling nulls) and passes 65535 dummy args (callee's `resize(nargs)` keeps the nulls).
- Real bytecode hit in boot: `/world/proc/Genesis` line 88 `Profile(PROFILE_RESTART, type = "sendmaps")` compiles to `...; NewAssocList 2; CallStatement set_cache(src, dynamic_proc("Profile")) 65535` (words 0x9e-0xa8); also the self-recursion `Genesis(tracy_initialized = TRUE)` at line 72 (words 0x7e-0x85). Any named-argument or `arglist()` object-method call in the init path is affected.
- Probe:
```dm
/datum/foo
	proc/f(a, b)
		return "[a]-[b]"
/proc/t(datum/foo/o)
	return o.f(b = 2, a = 1)   // BYOND "1-2"; runtime: Call argc=65535 -> both args null
```
- Related: `0x2D CallParentArgs`, `0x2E CallSelf`, `0x2F CallSelfArgs`, `0xC9 CallParentArgList`, `0xCA CallSelfArgList`, `0xCC CallNameArgList`, `0x117 CallLibArgList` are all **MISSING** (see §3).

### 1.11 `0x2C CallParent` — **CONFIRMED-WRONG** (`execute.rs:688-710`)
- Spec line 262: `CallParent | 0 -> 1 | ..() with no arguments written: forwards the proc's own arguments. With no DM parent it calls BYOND's builtin of the same name`.
- Defect 1 (oracle-confirmed): the parent proc is looked up as `class_paths[parent] + proc_suffix`. Override procs in a .dmb are named `"/datum/base/child/f"` (no `/proc/`), while the inherited base proc is `"/datum/base/proc/f"`; suffix is `/f`, so `want = "/datum/base/f"` — never found. Result: `..()` returns null instead of the parent's value. Oracle proof: `diff_results.md` *objects T4* FAIL — `virt2`: BYOND `AB`, runtime `B` (child `..() + "B"`, parent returned null).
- Defect 2: when no parent proc exists, spec says call the BYOND builtin of the same name; arm pushes null (and only sets `f.flag` when the parent was found).
- 24987 procs / 25644 uses in tgstation.dmb; many subsystem `New`/`Initialize` overrides call `..()`.
- Probe:
```dm
/datum/base
	proc/f()
		return "A"
/datum/base/child
	proc/f()
		return ..() + "B"
/proc/t()
	var/datum/base/child/c = new
	return c.f()      // BYOND "AB"; runtime "B"
```

### 1.12 `0x19 EmptyList` — **CONFIRMED-WRONG** (`execute.rs:556-559`)
- Spec line 244: `EmptyList | 1 -> 1 | Despite the name it takes a length and pushes a new list of that many nulls. Emitted for var/list/L[n]`.
- Arm is `0 -> 1` and always builds an empty list: it neither pops the length nor sizes the list. Stack effect is off by one for every emission.
- Probe:
```dm
/proc/t()
	var/list/L[3]
	L[1] = 1
	return "[length(L)]"   // BYOND 3; runtime 0 (+ one extra operand left on stack)
```

### 1.13 `0x13 IsLoc` / `0x14 IsMob` / `0x15 IsObj` / `0x16 IsArea` / `0x17 IsTurf` — **MISSING (no arms)**
- Spec lines 238-242, all **`1 -> 0, flag`**: they consume one value, set the test flag, and push **nothing** (the compiler follows with `GetFlag` when the answer is wanted as a value). Treating them as value-pushing is exactly the class of bug the spec's "test flag vs a Number on the stack" warning (spec lines 60-64) describes.
- There are no arms at all: execution falls to `execute.rs:2094` `_ => Err("unimplemented opcode 0x{op:x}")`. In serve mode `dispatch.rs::call` swallows that error, logs it and returns null — so the *whole proc* aborts at the predicate, not just the branch.
- tgstation.dmb usage (dynamic occurrences / procs): IsLoc 258/233, IsMob 645/564, IsArea 804/688, IsTurf 930/819; `IsObj` 0 in this build but same fix. Not present in `master.Initialize`/`Genesis`/`world.New`, but very common in subsystem `Initialize`/`fire` bodies (e.g. `explosions/proc/explode` uses IsTurf, `parallax/fire` uses IsLoc).
- Probe:
```dm
/proc/t(mob/M)
	if(ismob(M))
		return 1
	return 0          // runtime: "unimplemented opcode 0x14" -> proc aborts
```

---

## 2. Top 10 likely to break `master.Initialize` / topological sort / stage init

Ranked by (a) proven deviation, (b) actual presence in the decoded boot bytecode.

1. **`0x0A9 IsIn` (execute.rs:1310)** — confirmed by in-boot warnings (`returning invalid result 2`); `in` is always false, breaks every `result in valid_results` / `x in L` guard, and block/range forms corrupt the stack. Present in `Genesis`, `master.Initialize` (circular-dependency path), `init_subsystem`.
2. **`0x35 SetVarExpr` (execute.rs:733)** — `master.Initialize` line 430 invalid-init_stage path (word 0x47f) relies on the value staying on the stack; without it stage indexing goes null. Any subsystem with a bad `init_stage` is silently dropped from the stage lists.
3. **65535 arglist marker on `0x29/0x2A` (execute.rs:640-648)** — `Genesis` line 88 named-arg `Profile(...)` (and line 72 self-recursion) use `CallStatement ... 65535` during boot; args are lost and 65k junk pops occur. Every `o.f(a = 1)` / `o.f(arglist(L))` in init code is affected.
4. **`0x13D SetCacheJmpIfNull` (execute.rs:445) + `0x142/0x143 PushCache/PopCache` (execute.rs:467)** — the `a?.b` sequence is emitted in `init_subsystem` line 524 (`SEND_SIGNAL`, words 0xdf-0xea) and 11.7k procs overall; missing pop + top-positioned cache corrupt the operand stack so a later `ForRange` can see the wrong depth (this is exactly the "ForRange underflowed" class of failure noted in the 0x29/0x2a comment).
5. **`0x52 IterLoad` / `0x53 IterNext` assoc + kind handling (execute.rs:791/822)** — `for(var/k in assoc_list)` yields 0 iterations (oracle FAIL); `for (x in view/range/block)` either 0 iterations or stack corruption. Every `for(k in dict)` in the dependency/topological-sort helpers is silently skipped.
6. **`0x2C CallParent` (execute.rs:688)** — oracle-confirmed (`objects T4`); every overridden proc calling `..()` in a subsystem `Initialize`/`New` chain gets null instead of the parent result.
7. **`0x43 Round` / `0x44 RoundN` (execute.rs:1772/1776)** — spec/oacle semantics floor and unit-based rounding; `master.Initialize` line 428 uses `round(init_stage)`, `init_subsystem` line 508 uses `round(ms/1000, 0.01)`; fractional values are mishandled.
8. **`0x25 Spawn` inverted (execute.rs:623)** — spawned bodies run inline in the parent and the continuation is double-run; any `spawn()` in `world/New`, config load or subsystem init changes ordering/state.
9. **`0x13-0x17 IsMob/IsTurf/IsLoc...` missing (execute.rs:2094 catch-all)** — any subsystem `Initialize`/`fire` that tests type flags aborts mid-proc (serve logs the error, call returns null), silently disabling that subsystem's work.
10. **`0x04 OutputFormat` never pops its target (execute.rs:1948)** — spec line 224 `n+1 -> 0`; arm pops only `argc` embed values and leaves the target on the stack. Hit in boot: `Genesis` line 80 `SEND_TEXT(world.log, ...)` (words 0x55-0x5c) and any `world << "..."`; the stranded operand pollutes the rest of the proc and will misalign a later stack-based `ForRange`.
    Extra: **`0x79 PickSwitch` missing** (659 procs / 891 uses of `pick(a,b,c)`; `diff_results.md` math T17 shows the same class of problem with `0x173 PowSquare`, which is the `x*x` peephole), and **`0x130 ReplaceText` ignores start/end** (oracle strings T8 FAIL; `execute.rs:387-399/400-412`).

---

## 3. Higher-severity extras found while decoding the boot path (not in the requested list)

| Opcode | execute.rs | Verdict | Note |
|---|---|---|---|
| `0x2D CallParentArgs` / `0x2E CallSelf` / `0x2F CallSelfArgs` | — (2094 catch-all) | **MISSING** | 159 / 1 / 3 procs use them; `..(x)` aborts the proc. |
| `0xC9 CallParentArgList` / `0xCA CallSelfArgList` / `0xCC CallNameArgList` / `0x117 CallLibArgList` | — | **MISSING** | 18 / 0 / 23 / 0 procs. |
| `0x173 PowSquare` / `0x174 PowNegativeOne` | — | **MISSING** | 90 / 1 procs; `x*x` and `x**2` are compiled to 0x173 (oracle math T17 OURS_ERR). |
| `0x79 PickSwitch` | — | **MISSING** | 659 procs; literal `pick(...)` aborts. |
| `0x04 OutputFormat` | 1948 | **CONFIRMED-WRONG** | Target not popped (see top-10 #10). |
| `0x130/0x131 ReplaceText(Ex)` | 387 / 400 | **CONFIRMED-WRONG** | start/end ignored (`h.replace` over whole string); oracle strings T8 `abcX` vs `XX`. |
| `0x45/0x46` `AugAdd/AugSub` via `builtins.rs:90/115` | 1782 | **CONFIRMED-WRONG** | `dm_add` turns `null + value` into a **string** (`var/x; x += 5` → "5"); `dm_sub_inplace` list branch remove **all** occurrences while real BYOND removes one (oracle lists T4/T13: `len=4` vs `len=3`). |
| `0x4B AugBor` via `builtins.rs:136` | 1782 | **LIKELY-WRONG** | `null |= 5.7` → list `[5.7]`; spec line 615-618 says `null | x` is `x`. (List-append path itself is correct and is what the topological sort uses.) |
| `0x4A AugBand` / `0x4C AugXor` | 1782-1812 | **LIKELY-WRONG** | spec lines 292-294: list forms must be in-place; arm does numeric only (plain `0x7E/0x80` list forms missing too; oracle lists T6 `L &= list(...)` FAIL). |
| `0x0D Test` / `Val::truthy` (`state.rs:44`) | 278 | **CONFIRMED-WRONG** | spec line 232: `""` is false; `truthy()` returns true for any non-null tag ⇒ empty string is true. |
| `0x31 Log10` | 2001-2017 | **CONFIRMED-WRONG** | spec line 267: one-arg `log(x)` is the **natural** log; arm uses `log10`. |
| `0x71 CmpText` | 1962-1968 | **CONFIRMED-WRONG** | spec line 330: writes the test flag and leaves one compared value; arm leaves a Number and never writes `f.flag`, so the emitted `CmpText; Jz` chain reads a stale flag. |
| `0x72/0x73 SortText(Ex)` | 1962-2000 | **CONFIRMED-WRONG** | spec lines 331-332: returns the sorted concatenation; arm returns ordering -1/0/1. |
| `0x86-0x89 Step*`, `0x8A StepRand`, `0x8B-0x8E Walk*`, `0x8F WalkRand` | 1192-1211 | **CONFIRMED-WRONG** | spec lines 351-360: Step 2→0 flag, StepTo 3→0 flag, Walk 3→0, WalkTo 4→0…; arms pop/push wrong counts (2→1, 1→1, 2→0, 1→0) — stack desync. |
| `0xA1 StatPanel` / `0xA2 StatPanelCheck` | 1236 / 1240 | **CONFIRMED-WRONG** | spec lines 376-377: 3→0 and 1→0+flag; arm pops 2 / pushes a Number. |
| `0xA3 WaitforBegin` | 1244 | **LIKELY-WRONG** | spec line 378: no operands; arm `pc += 1` desyncs if ever emitted (none in tgstation.dmb). |
| `0xF5 IsPath` | 1569 | **CONFIRMED-WRONG** | spec line 455: "A proc path is not one of them"; arm also accepts tag 0x26. |
| `0x5B LocateRef` | 857 | **LIKELY-WRONG** | spec line 308: also handles `"[0x…]"` refs, atom tags, `/area` creation; arm only scans type paths (and returns first instance for `/datum/*`, which must always be null). |
| `0x13F PushEval` | 458 | **LIKELY-WRONG** | spec line 529: pushes the compound-assignment result (re-reads the previous Variable); arm pushes `null`. `(x += 1)` used as a value yields null (41 procs). |
| `0x0CD CallGlobalArgList` / `0xCF NewArgList` | 1830 / 133 | **LIKELY-WRONG** | named-argument lists are keyed by parameter **name**; arm appends non-int values in insertion order and never maps them to parameter positions, so `f(b=2, a=1)` mis-binds (positional-int keys are handled). |
| `0x116 CallLib` / stubs | 355 | **LIKELY-WRONG** | always pushes null; every `rustg_*`/`call_ext` in boot returns null. 0x117/0x17A/0x17B missing entirely. |
| `0x12C Try` / `0x12E Catch` | 384 | **CONFIRMED-WRONG** | spec lines 510-512: `Catch` is a **jump** to the label + frame cleanup; arm just does `pc += 1` ⇒ normal try completion falls through into the catch body. `Throw`/`TryJmp` are missing. |
| `0x81 Bnot` / `0x82 LShift` / `0x83 RShift` | 1157-1166 | **LIKELY-WRONG** | spec lines 346-348: 24-bit integers; arm uses i32 (e.g. `~0` = -1 vs 16777215). Also `0x4A/0x4D/0x4E` use i64. |
| `0x40/0x41/0x42` | 739-781 | **LIKELY-WRONG** | spec lines 280-284: `/` by zero raises, `%` truncates both sides to integers; arm yields inf/NaN resp. float remainder. |
| `0x60 PushVal` tag `0x3E` remap | 880 | **UNSPEC'D** | spec Value tags (lines 108-120) do not include 0x3E; arm reinterprets it as a class id. If the layout parser is emitting 0x3E for type-path Values, the *parser* may be the real issue — worth a `--disasm` on a probe with a type constant. |
| `0x02 Format` / `0x04 OutputFormat` pattern id | 1927 / 1948 | **LIKELY-WRONG** | DMString operand ids in `0xFFCD..=0xFFEF` carry bit `0x1000_0000` (spec line 84); arm indexes `string_raw[pid]` unmasked → empty pattern / wrong text. Also null renders as "null" where BYOND prints "" (oracle strings T24 `a=` vs `a=null`). |
| `0x6D Length` | 936 | **LIKELY-WRONG** | for `list` sums positional + assoc; BYOND `length()` counts keys (one per entry) — equivalent for common cases but not for lists mixing positional and assoc writes. |
| missing predicates `0x90 GetStep` etc. | — | **MISSING** | Out of boot scope, but 5192 procs use GetStep, 1027 GetDist, 1224 LocateType, 615 Clamp (`0x14A`), 212 IsMovable (`0x149`); any post-boot movement/combat proc aborts. Full inventory: `byond500/docs/audit/opcodes_missing.md`. |

---

## 4. Minimal probe pack (text only) for the confirmed items

```dm
/datum/foo
	var/x = 5
	proc/f(a, b)
		return "[a]-[b]"

/datum/base
	proc/virt()
		return "A"
/datum/base/child
	proc/virt()
		return ..() + "B"

/proc/t_setvarexpr()
	var/a
	var/b = (a = 7) + 1
	return b                                    // BYOND 8

/proc/t_round(x)
	return "[round(x)]|[round(x, 3)]"           // t(2.7) BYOND "2|..."; t(7) roundN 6

/proc/t_assoc_iter()
	var/list/L = list("a" = 1, "b" = 2)
	var/n = 0
	for(var/k in L)
		n++
	return n                                    // BYOND 2

/proc/t_isin()
	var/list/L = list(1,2,3)
	return "[2 in L]|[5 in L]"                  // BYOND "1|0"

/proc/t_spawn()
	var/n = 0
	spawn(0)
		n = 1
	n += 10
	return n                                    // BYOND 10

/proc/t_callparent()
	var/datum/base/child/c = new
	return c.virt()                             // BYOND "AB"

/proc/t_arglist_65535(datum/foo/o)
	return o.f(b = 2, a = 1)                    // BYOND "1-2"

/proc/t_cache_null(datum/foo/F)
	var/a = F?.x
	return a + 1                                // BYOND 6

/proc/t_emptylist()
	var/list/L[3]
	L[1] = 1
	return length(L)                            // BYOND 3

/proc/t_predicates(mob/M, turf/T)
	return "[ismob(M)]|[isturf(T)]"             // runtime: unimplemented 0x14/0x17
```

Test harness already exists: `byond500/docs/audit/probes_diff/run_diff.ps1` (real `dm.exe` + `dd.exe` oracle vs `byond-dmb.exe --exec`). The lists probe already covers T18 (`for(k in assoc)`) and T20 (`in`) and both FAIL for the reasons above.

---

## 5. Verified-clean arms on the boot path (do not churn)

`0x00 End`, `0x01 New` (incl. list/file/`new Null` guards), `0x0D/0x0E Test/Not` stack effect (truthiness rule itself is wrong, see table), `0x0F/0x10/0x11` jumps, `0x12 Ret`, `0x29/0x2A` stack effect (only 65535 missing), `0x30 CallGlob` (count-before-proc order correct), `0x33/0x34` GetVar/SetVar, `0x36 GetFlag`, `0x37-0x3C` comparisons (they also set `f.flag`, which the emitted `Teq; Pop; Jz` sequences rely on — spec row is silent, do not "fix" it), `0x3E Add` numeric/string, `0x50/0x51`, `0x54/0x55` iter stack, `0x60 PushVal` decode (except tag 0x3E), `0x62-0x67` inc/dec, `0x6D` list/string length, `0x6F/0x70/0x132/0x133` findtext plumbing, `0x78 Switch`, `0x7A SwitchRange`, `0x7B/0x7C ListGet/ListSet` stack order and numeric-key path, `0x7D IsType` (stack), `0x84/0x85` debug metadata, `0x9E-0xA0`, `0xA5-A7`, `0xB2/B3` JmpOr/JmpAnd, `0xB5 CallName` stack, `0xC7 Crash`, `0xC8 NewAssocList`, `0xCB CallPathArgList`, `0xD0-D2`, `0xF8-FA` loop jumps (no infinite-loop budget, but semantics fine), `0xFC-0xFF` `for(x in a to b [step c])`: `Check3Numbers`/`ForRangeStep` match the spec exactly; **`ForRange 0xFD` needs one fix**: arm reformulates `(counter,bound)` as `(counter, remaining)` and derives direction from the sign of `remaining`, so `for(var/i in 3 to 1)` iterates 3,2,1 (BYOND: 0 iterations) and fractional bounds (`1 to 2.5`) oscillate/infinite-loop (spec lines 462-463: "If the counter is past the bound, jumps to exit"), while inverted ranges must not descend. This was not in the requested list but is the highest-remaining `ForRange` risk.

---

## 6. Repro/log evidence used

- Current release binary run (17:58, `--auto --quiet --boot --serve 60`, `DM_DEBUG_MI=1`, cwd outside repo): stderr contains `[act] Master.Initialize called`, `[mIsleep] pc=18`, `[minit-done] now=0`, `[mifr] pc=92 label=109 stack=2 now=10` (stage-list prefill loop), `[mifr] pc=1240 label=1391 stack=2 now=10` (stage loop), 123 `[initsub]` lines, 0 `[ssinit]` counter lines; stdout has repeated `## WARNING: ... returning invalid result 2. This is a bug.` (IsIn) and `Initialized ... subsystem within 0 seconds!`. Last `[initsub]` observed: `/datum/controller/subsystem/assets`; process kept burning CPU — separate issue.
- Decoded `master.Initialize` mapping used for top-10: line 428 `Round` @ word 0x45b; line 430 `SetVarExpr` @ 0x47f; line 431 `AugAdd cache_index` @ 0x493; line 437 stage `ForRange` @ 0x4d8/0x4e4-0x4f2; line 443 `CallStatement init_subsystem` @ 0x512; `init_subsystem` `IsIn` @ words 0x94/0x325; `SEND_SIGNAL` `SetCacheJmpIfNull/PushCache/PopCache` @ 0xdf-0xea; `Genesis` `IsIn` @ 0x30 and `CallStatement ... 0xFFFF` @ 0x85/0xa8.
- Full-dmb opcode census (89,050 procs, 0 decode failures) was used for every "N procs / M uses" number above; missing-arm inventory is kept separately in `byond500/docs/audit/opcodes_missing.md` (same execute.rs hash).
