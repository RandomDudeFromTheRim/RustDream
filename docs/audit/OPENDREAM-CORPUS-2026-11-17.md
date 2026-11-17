# OpenDream test corpus vs dd.exe — triage (2026-11-17)

Harness: [`tests/opendream/run_od.py`](../../tests/opendream/run_od.py). Each of OpenDream's
`Content.Tests/DMProject/Tests/**/*.dm` files (MIT) is wrapped in a small world that calls
`RunTest()` inside `try`/`catch` and records three things: the rendered return value, whether
an error was caught, and the caught exception's `name`. The world runs under `dd.exe` 516.1667
(the oracle) and under rustyond, and the records are compared. **What counts as correct is
dd.exe's output, never OpenDream's expectation flags.** Tests whose first line says
`COMPILE ERROR`, `IGNORE` or `NOBYOND` are skipped, and so are tests that `dm.exe` won't compile.

The test sources stay in the OpenDream checkout (`../OpenDream`). Per-test worlds go to
`tests/opendream/work/` (gitignored). The oracle's observations are cached in
`tests/opendream/oracle.tsv`, and per-test verdicts are in `tests/opendream/results.tsv`.

```
python tests/opendream/run_od.py            # full run (~1 min, 8 workers)
python tests/opendream/run_od.py -k Regex   # subset (does not rewrite results.tsv)
python tests/opendream/run_od.py --refresh  # re-run dd.exe instead of using oracle.tsv
```

## Totals

| Run | PASS | FAIL | Skipped (flag / compile) | N/A |
|---|---:|---:|---:|---:|
| Before the try/catch fix | 0 | 466 | 166 / 42 | 1 |
| After the try/catch and list-bounds fixes | **294** | 173 | 166 / 42 | 1 |

Failures after the fixes: 131 where rustyond errors and DD doesn't, 16 where DD errors and
rustyond doesn't, 24 where both error with different messages, and 1 with no output
(`Regex/regex_find_replace`).

## Fixed in this round

1. **`try`/`catch` was not implemented.** `Try` and `Catch` were no-ops, so the catch block
   always ran after a normal `try` body. `TryJmp` (0x12F) and `Throw` (0x12D) had no handler.
   A caught runtime error never reached the `catch` and was never unwound. Now each frame
   keeps a stack of open `try` blocks:
   - A runtime error unwinds to the nearest open `try`, in the same frame or any caller,
     including suspended callers in a resumed sleep chain. It isn't reported, and the frames
     in between don't continue.
   - `catch(e)` receives an `/exception` whose `name` is the error text, or the thrown value
     for `throw x`.
   - `Catch` and `TryJmp` close every `try` whose body doesn't contain the jump target, so
     `break`/`continue` out of a `try` work.
   - A spawned body starts with no open `try` blocks.

   The semantics were checked against dd.exe with a probe covering uncaught errors (only the
   erroring proc dies; its caller continues with `.`), cross-frame catch, nested catch with
   rethrow, `throw "x"`, and `continue` inside a `try` in a loop. /tg/station wraps subsystem
   init, `fire()` and many callbacks in `try`, so this probably changes boot behaviour.
2. **Out-of-bounds list access didn't error.** `L[i]` with `i` < 1 or `i` > `len` returned
   null on read and silently grew the list on write. Both now raise
   "list index out of bounds", as in dd.exe (`ListGet`, `ListSet` and the cached-index path).
   alists, `vars` proxies, and world and area contents views keep their own paths.

The differential suite is unchanged at 227 PASS / 2 FAIL (the known `textmath` HTML-entity cases).

## Still open, grouped (rough /tg/station payoff first)

The test paths are relative to `Content.Tests/DMProject/Tests`. Each line in `results.tsv`
has both engines' records.

### A. Matrix ops return null — high payoff (tg transforms everything)
`Builtins/Matrix/Matrix{Add,Multiply,New,Scale,Subtract,Translate,Turn,Invert,Undocumented}`:
the `/matrix` procs return null, and `MATRIX_COPY` gives the type instead of a copy.

### B. Lists — high payoff
- **alist semantics**: `Add` and `|` duplicate keys, `Find`, `Remove`, `RemoveAll`, `Join`, `Copy`,
  `len = n`, nested alists, and `~=` against a list. DD raises "insert not allowed for this list",
  "swap not allowed…", "special list may not be spliced" and "length of strict associative
  list can only be set to 0"; rustyond raises nothing (`List/alist/*`, 22 tests).
- **Plain lists**: `Find(x, start, end)`, `Join(sep, start)`, `Cut` on assoc,
  `Splice`, `Remove`/`RemoveAll` order (`Stdlib/List/remove*`), `L += L`, assoc `+`/combine,
  `list_set_pair_preservation`, `L.type == /list`, nested `list(…)` sizes and `new /list(n, m)`
  (`DimensionalListSizes`, `ListNullArg*`, `ListNullObj`, `ListNullProc`, `Stdlib/Array/multidim`),
  and `ForAssoc` (DD: "bad index").
- `vars_list` (`varlist["vars"] == varlist`) and `global.vars["UNIX"]`.

### C. `initial()` / `issaved()` — medium-high
`SpecialProcs/initial/*` (7 tests: global var, list index, `parent_type`, proc args, `.`,
`type`, `vars["A"]`), `Builtins/initial_lvalue`, `Procs/Arglist/initial`,
`Dereference/implied_initial`, and `SpecialProcs/issaved/*` and `Tree/nested_var_blocks`.

### D. Text builtins — medium-high
Negative or zero `end` arguments: `findtext`, `findlasttext`, `copytext` (`lenb == -1`),
`replacetext(…, -5)`. Also `splittext`, `jointext` on non-lists, `num2text(x, 4, 10)`, `ckey`
punctuation, 3-argument `cmptext`, `"[99999999]"` → `1e+08` (number formatting), `\th`
and `\s` macros (`StringInterpolation4/5`), `\roman`, and `\a` with proper nouns.
`text2path("/datum/proc/foo")`, `params2list("a;b;c")`, `ref` round-trip (`Text/ref`).
String index writes must error (DD: "cannot write to indexed value in this type of list"
and "bad index"); rustyond silently returns the string.

### E. Missing errors that DD raises — medium
`log(0)`, `log(-1)`, `log(1,8)`, `log(0,8)` → "… is not computable" (rustyond returns
nan/-inf). `pick()` on an empty list, constant division by zero, `animate()` on a bad
object, and a bad named argument in a call (`bad arg name 'b'`).

### F. Unimplemented opcodes hit by the corpus
| Opcode | Name | Tests |
|---|---|---|
| 0x05D | Shutdown | every test (after the result is written; harmless here, real gap) |
| 0x12B | Database | `Database/*` (7) |
| 0x164 | Gradient | `Builtins/gradient*`, `misc_pass` |
| 0x0B0 | Index (savefile path) | `Savefile/DatumSaving`, `SequenceRead` |
| 0x134 / 0x135 | SpanText / NonSpanText | `Spantext`, `Nonspantext` |
| 0x14C | Text2AsciiChar | `text2ascii2text` |
| 0x158 | Text2NumRadix | `text2num` |
| 0x15A | AssignInto | `Operators/assign_into` |
| 0x15F | SpliceText | `splicetext` |
| 0x16A / 0x16B | Trunc / Fract | `Math/trunc`, `Math/fract` |
| 0x183 | Cos2 | `Expression/const_eval` |
| 0x186 / 0x187 | Sign / Lerp | `sign`, `lerp` |
| 0x188–0x18C | ValuesSum/Product/Dot/CutUnder/CutOver | `values_*`, `AListProcInteractions` |
| 0x06C | AddText | `Stdlib/addtext2` |

### G. Vectors
`Vector/{Dot,Interpolate,VectorAdd,VectorDivide,VectorMultiply,VectorSubtract,Normalize}`:
arithmetic results are null or wrong, and `size` after `Normalize`.

### H. Procs, calls, types
- `call(target, "name")()` by proc name (`Call/CallProcName`).
- `caller` and `callee` are null (`Builtins/caller`, `callee`).
- `lateral_proc_override`, `override_double`, `override_init_out_of_order`, `static_proc`
  (static var scope), `typesof` with an invalid path, and `ispath(x, /obj)` on a proc-path
  argument (`ArgEquals`, `path_eq`).
- The modified-type expression `/datum{a=1}` (`Expression/ModifiedType/*`) reads null.
- Operator overloads: `complex_numbers`, `list_ops`.
- Recursion limit message: DD says "Maximum recursion level reached (perhaps there is an
  infinite loop)…"; rustyond says "call depth exceeded".
- `?.`, `||=` and `&&=` (`Operators/logical_assign`, `valid_and_null*`), and `null < "abc"`
  (`edge_comparison`). `<<` on large values (`bitshift_large`), `~=` on lists (`equivalence`),
  and `-` on a list (`Operators/Remove`).

### I. Regex, savefile, misc
`regex.Replace(text, /proc/x)`, `regex_defer`, `regex_start`, and `regex_find_replace` (no
output: rustyond hangs or crashes). Savefile read/write (`S["ABC"]`) and `ExportText`.
`generator.Rand()`, `json_decode` of NaN, `turn(EAST, 90)`, `locate() in`,
`world.maxz` decrease, `world_config`, and icons compared with `==` (`comparison2`).

## Notes for the next round

- Errors that rustyond raises inside the wrapper's `try` aren't printed to stderr. Use
  the `ours_msg` column of `results.tsv`, or run the test's world in
  `tests/opendream/work/<name>/` by hand.
- A fix to any bucket should rerun the full corpus, plus `tests/probes_diff/run_diff.ps1`,
  and then the /tg/station boot.
- `/exception` objects only carry `name`. `file`, `line` and `desc` are not set yet. DD fills
  `file`/`line` only when compiled with `DEBUG`.
