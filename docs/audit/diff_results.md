# Differential results: real BYOND 516.1667 vs byond500 modular runtime

Snapshot captured **2026-11-14 17:58 (Europe/Moscow)**, clean compile+oracle+runtime run.

* Real BYOND compiler: `C:\Program Files (x86)\BYOND\bin\dm.exe` — DM compiler version **516.1667**
* Real BYOND server: `C:\Program Files (x86)\BYOND\bin\dd.exe` — **BYOND 5.0 Public Version 516.1667**, headless run with `-trusted`
* Modular runtime under test: `byond500\runtime-modular\target\release\byond-dmb.exe`
  * size 727040 bytes, SHA-256 `48cb25d51b3d977ef8291b975d01fbf5695b7193cfba0672221ecff21dcd9b49`
* Harness: [run_diff.ps1](probes_diff/run_diff.ps1) (Windows PowerShell 5.1 compatible)

> If the runtime binary is rebuilt, re-run the harness (`-ReuseOracle` is enough unless probes changed)
> and refresh this report; the numbers below are tied to the binary hash above.

## Methodology

Every probe pack lives in `byond500/docs/audit/probes_diff/<probe>/` and is self-contained:

* `<probe>.dme` defines `/proc/t1()` … `/proc/tN()` returning short labeled strings such as
  `"sum=15"` or `"len=5|vals=1,2,3,4,5"`, plus a `/world/New()` that writes
  `oracle_<probe>.txt` line by line with `text2file("T1=[t1()]\n", file)`.
* **Oracle**: the harness compiles with `dm.exe`, then starts `dd.exe "<probe>.dmb" -trusted`
  in the probe directory, waits for the probe's `world.log` DONE marker and for
  `oracle_<probe>.txt` to stop growing, then terminates the server (it also dies on its own).
  If a real-BYOND runtime error aborts a proc the oracle value is unobservable and is reported
  as `ORACLE_ERR` together with the BYOND error text.
* **Modular runtime**: the harness runs `byond-dmb.exe <probe>.dmb --auto` once to read the
  emitted `proc[i] path=/proc/tN` table, then runs each checked proc as
  `byond-dmb.exe <probe>.dmb --auto --quiet --exec <index>` and parses the
  `EXEC ok result=… (tag 0x..)` / `EXEC error: …` line.
  Scheduler checks that need a completed sleep are driven with `--exec-seq a,b` and the value
  of the last proc in the chain is compared (see `$seqSpecs` in the harness).
* Values are compared exactly; if only numeric spelling differs the harness canonicalizes
  numbers and reports `PASS_NUM`. Each probe directory keeps its compiled `.dmb`, the oracle
  output, `compile_stdout.txt`, `dd_stdout.txt`, `dd_stderr.txt` and `ours_log.txt`.
* Statuses: `PASS`, `PASS_NUM` (only float formatting differs), `FAIL`, `OURS_ERR`
  (runtime aborted the exec with an unimplemented opcode / error), `OURS_NOPROC`,
  `ORACLE_ERR` (real BYOND raised a runtime error, value not comparable),
  `DRIVER` (harness/driver limitation, see below), `ORACLE_MISSING`.

### Reproduce

```powershell
cd byond500\audit\probes_diff
powershell -NoProfile -ExecutionPolicy Bypass -File .\run_diff.ps1            # all probes (compiles + runs dd + ours)
powershell -NoProfile -ExecutionPolicy Bypass -File .\run_diff.ps1 -Probe lists
powershell -NoProfile -ExecutionPolicy Bypass -File .\run_diff.ps1 -ReuseOracle  # skip dd.exe, reuse oracle_*.txt
```

Machine-readable per-check results are written to `probes_diff/results.tsv`
(columns: `Probe, Check, Status, Oracle, Ours, Note`).

## Summary

| Probe | Focus | Checks | Pass | Fail | n/a |
|---|---|---|---|---|---|
| controlflow | for/while/switch/continue/break/recursion, sleep & spawn scheduler order | 15 | 13 | 0 | 2 (`DRIVER`) |
| lists | positional/assoc lists, `+=` `-=` `\|=` `&=`, len, Join/Find/Copy/Add/Remove/Cut/Insert/Swap/Splice, for-in, nested | 22 | 13 | 9 | 0 |
| math | precedence, `/` `%` `**`, bit ops, shifts, floor/ceil/round, inc/dec on vars/fields/list elems | 18 | 17 | 1 | 0 |
| objects | var defaults, inheritance + virtual dispatch, `..()`, `new()`/`New()`, list defaults, istype/ispath/typesof, `initial()`, `vars`, `parent_type` | 19 | 12 | 7 | 0 |
| strings | findtext/findlasttext/copytext, length, upper/lower, replacetext, splittext/jointext, text2path, html en/decode, num2text/text2num | 21 | 16 | 4 | 1 (`ORACLE_ERR`) |
| **TOTAL** | | **95** | **71** | **21** | **3** |

`n/a` breakdown: 2 × `DRIVER` (controlflow `TR1`/`TR3`), 1 × `ORACLE_ERR` (strings `T17`;
real BYOND raises `type mismatch: "n=" + 5`, so there is no oracle value).

## Detailed results

### Probe: controlflow - 13 pass / 0 fail / 2 n-a

| Check | Status | Real BYOND (oracle) | Modular runtime (ours) |
|---|---|---|---|
| T1 | PASS | `sum=15` | `sum=15` |
| T2 | PASS | `sum=9` | `sum=9` |
| T3 | PASS | `sum=60\|n=3` | `sum=60\|n=3` |
| T4 | PASS | `sum=20` | `sum=20` |
| T5 | PASS | `num=two\|str=beta` | `num=two\|str=beta` |
| T6 | PASS | `fact=720` | `fact=720` |
| T7 | PASS | `sum=6` | `sum=6` |
| T8 | PASS | `sum=60` | `sum=60` |
| T9 | PASS | `sum=25` | `sum=25` |
| T10 | PASS | `s=4321` | `s=4321` |
| T11 | PASS | `s=3` | `s=3` |
| TR1 | DRIVER | `123` | `0` |
| TR3 | DRIVER | `13` | `0` |
| TR2 | PASS | `123` | `123` |
| TR4 | PASS | `132` | `132` |

### Probe: lists - 13 pass / 9 fail / 0 n-a

| Check | Status | Real BYOND (oracle) | Modular runtime (ours) |
|---|---|---|---|
| T1 | PASS | `a=10\|b=20\|c=30\|len=3` | `a=10\|b=20\|c=30\|len=3` |
| T2 | PASS | `a=1\|b=2\|c=3\|len=3` | `a=1\|b=2\|c=3\|len=3` |
| T3 | PASS | `len=5\|vals=1,2,3,4,5` | `len=5\|vals=1,2,3,4,5` |
| T4 | FAIL | `len=4\|vals=1,2,3,4` | `len=3\|vals=1,3,4` |
| T5 | PASS | `len=4\|vals=1,2,3,4` | `len=4\|vals=1,2,3,4` |
| T6 | FAIL | `len=2\|vals=2,4` | `len=0\|vals=a=10\|b=20\|c=30\|len=3` |
| T7 | PASS | `len=2\|vals=1,2` | `len=2\|vals=1,2` |
| T8 | PASS | `after=4\|cut=3` | `after=4\|cut=3` |
| T9 | PASS | `joined=1-2-3` | `joined=1-2-3` |
| T10 | FAIL | `first=2\|missing=0\|from3=4` | `first=2\|missing=0\|from3=2` |
| T11 | PASS | `alen=4\|blen=4\|avals=1,2,3,9\|bvals=1,2,3,4` | `alen=4\|blen=4\|avals=1,2,3,9\|bvals=1,2,3,4` |
| T12 | FAIL | `len=4\|1=5\|2=7\|3=k\|4=9\|key=` | `len=3\|1=5\|2=7\|3=k\|4=null\|key=null` |
| T13 | FAIL | `len=4\|vals=1,2,3,4` | `len=3\|vals=1,3,4` |
| T14 | PASS | `len=3\|vals=1,4,5` | `len=3\|vals=1,4,5` |
| T15 | PASS | `len=4\|vals=1,99,2,3` | `len=4\|vals=1,99,2,3` |
| T16 | PASS | `vals=3,2,1` | `vals=3,2,1` |
| T17 | FAIL | `len=5\|vals=1,7,8,4,5` | `len=5\|vals=1,2,3,4,5` |
| T18 | FAIL | `sum=6\|n=3` | `sum=0\|n=0` |
| T19 | PASS | `a=3\|b=2` | `a=3\|b=2` |
| T20 | FAIL | `has2=1\|has5=0\|haskey=1` | `has2=0\|has5=0\|haskey=0` |
| T21 | PASS | `isnull=1\|islist=0` | `isnull=1\|islist=0` |
| T22 | FAIL | `len=2\|b=2\|a=` | `len=2\|b=2\|a=null` |

### Probe: math - 17 pass / 1 fail / 0 n-a

| Check | Status | Real BYOND (oracle) | Modular runtime (ours) |
|---|---|---|---|
| T1 | PASS | `prec=13\|paren=20` | `prec=13\|paren=20` |
| T2 | PASS | `div=3.5\|mod=1\|mod2=0` | `div=3.5\|mod=1\|mod2=0` |
| T3 | PASS | `pow=1024\|pow0=1` | `pow=1024\|pow0=1` |
| T4 | PASS | `band=8\|bor=14\|bxor=6` | `band=8\|bor=14\|bxor=6` |
| T5 | PASS | `shl=16\|shr=32` | `shl=16\|shr=32` |
| T6 | PASS | `negband=255\|big=4096` | `negband=255\|big=4096` |
| T7 | PASS | `abs=5\|sqrt=4\|round=3\|round2=2` | `abs=5\|sqrt=4\|round=3\|round2=2` |
| T8 | PASS | `floor=3\|ceil=4\|min=3\|max=9` | `floor=3\|ceil=4\|min=3\|max=9` |
| T9 | PASS | `i=5\|a=6` | `i=5\|a=6` |
| T10 | PASS | `n=16` | `n=16` |
| T11 | PASS | `v=13` | `v=13` |
| T12 | PASS | `x=6` | `x=6` |
| T13 | PASS | `neg=-7\|negmod=-1\|negdiv=-3.5` | `neg=-7\|negmod=-1\|negdiv=-3.5` |
| T14 | PASS | `lt=0\|gt=1\|ge=0\|eq=1\|ne=0` | `lt=0\|gt=1\|ge=0\|eq=1\|ne=0` |
| T15 | PASS | `and=0\|or=1\|not0=1\|not5=0` | `and=0\|or=1\|not0=1\|not5=0` |
| T16 | PASS | `a=2\|b=1` | `a=2\|b=1` |
| T17 | OURS_ERR | `sum=30` | `*(empty)*` |
| T18 | PASS | `fadd=3.75\|fsub=0.25\|fmul=1.5` | `fadd=3.75\|fsub=0.25\|fmul=1.5` |

### Probe: objects - 12 pass / 7 fail / 0 n-a

| Check | Status | Real BYOND (oracle) | Modular runtime (ours) |
|---|---|---|---|
| T1 | PASS | `x=5\|label=base\|kind=0` | `x=5\|label=base\|kind=0` |
| T2 | FAIL | `x=7\|label=child\|kind=9` | `x=5\|label=base\|kind=0` |
| T3 | FAIL | `virt=child\|label=child` | `virt=child\|label=base` |
| T4 | FAIL | `virt2=AB` | `virt2=B` |
| T5 | PASS | `b_tags=0\|a_items=3\|b_items=2` | `b_tags=0\|a_items=3\|b_items=2` |
| T6 | PASS | `v=42` | `v=42` |
| T7 | FAIL | `base_init=5\|child_init=7` | `base_init=5\|child_init=5` |
| T8 | PASS | `is1=1\|is2=0` | `is1=1\|is2=0` |
| T9 | PASS | `p1=1\|p2=0` | `p1=1\|p2=0` |
| T10 | PASS | `n=4\|hasgc=1` | `n=4\|hasgc=1` |
| T11 | PASS | `is_self=1\|is_gc=0` | `is_self=1\|is_gc=0` |
| T12 | FAIL | `type=/datum/base/child\|parent=/datum/base` | `type=/datum/base/child\|parent=null` |
| T13 | PASS | `nulltype=0\|numpath=0` | `nulltype=0\|numpath=0` |
| T14 | PASS | `virt=grand` | `virt=grand` |
| T15 | PASS | `inst=33\|initial=5` | `inst=33\|initial=5` |
| T16 | PASS | `childitems=3\|baseitems=2` | `childitems=3\|baseitems=2` |
| T17 | FAIL | `varsx=21\|x=21` | `varsx=null\|x=5` |
| T18 | PASS | `d=7\|e=0` | `d=7\|e=0` |
| T19 | FAIL | `type=/datum/base/child\|grandparent=/datum/base` | `type=/datum/base/child\|grandparent=null` |

### Probe: strings - 16 pass / 4 fail / 1 n-a

| Check | Status | Real BYOND (oracle) | Modular runtime (ours) |
|---|---|---|---|
| T1 | PASS | `find=5` | `find=5` |
| T2 | PASS | `findlast=7` | `findlast=7` |
| T3 | PASS | `from2=4` | `from2=4` |
| T4 | PASS | `copy=bc` | `copy=bc` |
| T5 | PASS | `len3=3\|len0=0` | `len3=3\|len0=0` |
| T6 | PASS | `upper=ABC-1\|lower=abc-1` | `upper=ABC-1\|lower=abc-1` |
| T7 | PASS | `repl=a+b+c` | `repl=a+b+c` |
| T8 | FAIL | `replstart=abcX` | `replstart=XX` |
| T9 | PASS | `n=3\|join=a-b-c` | `n=3\|join=a-b-c` |
| T11 | PASS | `ispath=1\|path=/datum/foo\|missing=1` | `ispath=1\|path=/datum/foo\|missing=1` |
| T12 | FAIL | `type=/datum/foo/bar\|parent=/datum/foo` | `type=/datum/foo/bar\|parent=null` |
| T13 | OURS_ERR | `enc=&lt;b&gt;&amp;\|dec=<b>&` | `*(empty)*` |
| T14 | PASS | `num2text=3.5\|t2n42=42\|t2n35=3.5` | `num2text=3.5\|t2n42=42\|t2n35=3.5` |
| T15 | PASS | `findcase=1\|findex=0` | `findcase=1\|findex=0` |
| T16 | PASS | `nl=3\|tab=3` | `nl=3\|tab=3` |
| T17 | ORACLE_ERR | `*(empty)*` | `cat=abcd\|mix=n=5` |
| T18 | PASS | `tail=bc\|bounds=bc` | `tail=bc\|bounds=bc` |
| T20 | PASS | `nonnum=1` | `nonnum=1` |
| T22 | PASS_NUM | `half=2.5\|third=0.333333` | `half=2.5\|third=0.33333334` |
| T23 | PASS | `missing=0` | `missing=0` |
| T24 | FAIL | `null=\|isnull=1\|empty=0` | `null=null\|isnull=1\|empty=0` |

## Top divergences (ranked by likely impact)

### 1. Subtype variables keep the parent class defaults (objects T2, T3, T7)
`new /datum/base/child()` gets `x=5|label=base|kind=0` instead of `x=7|label=child|kind=9`;
`initial(x)` inside `/datum/base/child/initval()` also returns the parent's `5`.
Virtual dispatch is fine (`virt()` returns `child`), so the instance class is correct but the
per-class variable default table is not applied on top of the parent's.
**Impact: high** — any datum/obj that overrides `var` defaults silently sees parent values.

### 2. Parent-proc call `..()` is broken (objects T4)
Real: `/datum/base/child2/virt2()` = `..() + "B"` → `AB`. Ours returns `B`.
**Impact: high** — `..()`/parent calls are pervasive in BYOND code (constructors, `New()`,
`Destroy()`, overridden helpers).

### 3. `parent_type` is unimplemented (objects T12, T19; strings T12)
Real `d.parent_type` renders `/datum/base`; ours renders `null` (while `d.type` is correct).
**Impact: medium** — type walking / path comparisons in game code.

### 4. `obj.vars` associative list is unimplemented (objects T17)
Real: `d.vars["x"] = 21` then `d.vars["x"]` and `d.x` both read `21` (live view).
Ours: `d.vars["x"]` is `null` and `d.x` stays `5`.
**Impact: medium** — reflection-style code (SS13 config vars, VV, serializers).

### 5. `for(var/k in assoc_list)` iterates nothing (lists T18)
Real `for(var/k in list("a"=1,"b"=2,"c"=3))` yields 3 keys and `sum=6`; ours iterates 0 times
(`sum=0|n=0`).
**Impact: high** — assoc-list iteration is very common.

### 6. `in` operator always evaluates false (lists T20)
`2 in list(1,2,3)` → real `1`, ours `0`; `"x" in assoc` → real `1`, ours `0`.
**Impact: high** — membership tests.

### 7. List removal removes all occurrences instead of one (lists T4, T13)
Real: `list(1,2,3,2,4) -= 2` / `.Remove(2)` leaves `len=4, 1,2,3,4` (a single occurrence,
observed: the later one). Ours leaves `len=3, 1,3,4` (all occurrences).
**Impact: high** — `-=` on lists is idiomatic for removing one item.

### 8. `&=` (list intersection) returns corrupted state (lists T6)
Real `list(1,2,3) & list(2,3,4)`-style `L &= list(2,4,5)` → `len=2, 2,4`.
Ours returns `len=0|vals=a=10|b=20|c=30|len=3`, i.e. a stale string from an earlier proc —
suspected list/string state corruption, not just a missing feature.
**Impact: high** (memory-safety smell); needs a minimal reproducer outside the harness.

### 9. `Splice()` is a no-op (lists T17)
Real `list(1,2,3,4,5).Splice(2,4,list(7,8))` → `len=5, 1,7,8,4,5`; ours returns the list unchanged.
**Impact: medium.**

### 10. `Find(item, start)` ignores the start index (lists T10)
`list(10,20,30,20).Find(20, 3)` → real `4`, ours `2`.
**Impact: medium.**

### 11. `Add()` with two arguments drops the second one (lists T12)
Real `L.Add("k", 9)` appends two positional entries (`len=4`, `L[3]="k"`, `L[4]=9`); ours
`len=3` (second arg ignored). Note real BYOND 516 does **not** create an assoc entry here —
`L["k"]` stays null.
**Impact: medium.** (Related: `list += list(...)` and `|=` match correctly.)

### 12. `null` renders as the text `null` instead of the empty string (strings T24, lists T22)
`"[null]"` → real `""`, ours `"null"`. Same root cause makes lists T22 fail (`a=` vs `a=null`).
**Impact: high (cosmetic but everywhere)** — all string interpolation of null values.

### 13. `html_encode()` / `html_decode()` unimplemented (strings T13)
Ours aborts with `unimplemented opcode 0xbe`; real returns `&lt;b&gt;&amp;` / `<b>&`.
**Impact: low-medium.**

### 14. `replacetext()` start argument handled incorrectly (strings T8)
`replacetext("abcabc", "abc", "X", 2)` → real `abcX` (only matches from position 2), ours `XX`.
**Impact: medium.**

### 15. `PowSquare` opcode 0x173 unimplemented (math T17)
`i * i` is compiled by dm.exe 516 to `PowSquare`; ours aborts the proc
(`EXEC error: unimplemented opcode 0x173`). Interestingly `2 ** 10` works.
**Impact: high** — `x * x` strength-reduced by the compiler is common.

### 16. Type strictness differs: string + number succeeds in ours (strings T17, `ORACLE_ERR`)
Real BYOND raises `runtime error: type mismatch: "n=" + 5`; ours returns `n=5`.
**Impact: medium** — silently different behavior where real BYOND errors.

### Non-failures worth knowing
* `DRIVER` (controlflow `TR1`, `TR3`): real BYOND's `/world/New` sees the return value of a proc
  that slept (`TR1=123`, `TR3=13`); our runtime's `--exec` driver prints the pre-drain value (`0`).
  The post-sleep scheduler state checks match exactly (`TR2=123`, `TR4=132`), so this is a
  harness/driver limitation, not (by itself) a scheduler divergence.
* `PASS_NUM` (strings T22): `1/3` prints `0.333333` in real BYOND and `0.33333334` in ours —
  the same number, only float formatting differs.
* DM 516 does not provide `subtypesof()`, `type2top()` or `type2parent()` (verified by compile
  errors), so the parent-type checks use the `type`/`parent_type` object vars instead.
* BYOND 516 `text2file()` takes exactly 2 arguments (no append flag); it appends if the file
  exists, and the harness deletes the oracle file before each run.

## Areas that already match (spot-checked by the same probes)

* Control flow: `for` range/`step`, `for-in` over positional lists, `while`, `continue`/`break`,
  nested loops, `switch` on numbers and strings, recursion — **all 11 checks pass**.
* Scheduler end-state: call-then-`sleep(0)` ordering (`TR2=123`) and `spawn(0)` + `sleep(0)`
  ordering (`TR4=132`) match real BYOND exactly.
* Lists: literals, positional and assoc indexing, `+=`, `|=`, `.len` read/write/resize,
  `Join`, `Find` (without start), `Copy`, `Cut`, `Insert`, `Swap`, nested lists,
  `isnull`/`islist`, copy semantics.
* Strings: `findtext`/`findlasttext` start positions, `copytext`, `length`,
  `uppertext`/`lowertext`, `splittext`/`jointext`, `num2text`/`text2num`,
  `text2path`, `findtext` vs `findtextEx` case behavior, `\n`/`\t` escapes.
* Objects: base var defaults, list-default isolation per instance, `new()` with args /
  `New(n)`, `istype`/`ispath`/`typesof`, multi-level virtual dispatch, runtime field writes.
* Math/bit ops: precedence, true division, `%`, `**`, `&`/`|`/`^`/`<<`/`>>`,
  `abs`/`sqrt`/`round` (banker's rounding)/`floor`/`ceil`/`min`/`max`, comparisons,
  `&&`/`||`/`!`, `++`/`--` on locals, object fields and list elements, numeric formatting.
