# Audit: OpenDream test corpus failures

Scope: every OpenDream DM test (`../OpenDream/Content.Tests/DMProject/Tests/`) that `tests/opendream/run_od.py`
reports as different from dd.exe 516.1667. The committed `results.tsv` was two days old (PASS=317), so each
failing test's existing `od.dmb` was re-run on the 2026-11-21 release binary. That gave PASS=327 of 509:
140 differ (119 FAIL_ERR, 18 FAIL_MSG, 2 FAIL_NO_OUTPUT, and `Database/open_and_open` with no oracle), 42
are rejected by dm.exe and 166 are skipped by OpenDream flags. That matches `docs/RUNTIME-STATUS.md`. For
each test, read the DM source, the oracle row, rustyond's output and log, and `byond-dmb --disasm` of the
procs involved. Correct behaviour came from the DM reference, `../byond-re/ghidra/annotated/interp/` and
OPCODES.md. Small scratch probes run under both dd.exe and rustyond (about 30 of them, about 500
observations) settled what those left open.

Every test's log also contains `unimplemented opcode 0x5d`: the harness wrapper's `shutdown()` (last row).

The `tests` column lists the failing tests the row explains. **alone** means fixing that row makes the
test pass. **needs** means the row is required, but so is another one.

## Gap table

| item | DD behaviour (own words) | rustyond now (file:line) | status | impact | size | tests |
|---|---|---|---|---|---|---|
| `~=` / `~!` on lists | Lists are equivalent when the lengths match, the items match in order (by equality, not recursively) and each associated value matches. A missing value equals null. An alist compares by its keys in tree order. `x ~= null` is 0 | `execute.rs:990` (0x140/0x141) calls only `val_eq`, which is identity for lists | wrong | TG | S | alone: List/AssocListCombine, ListAppendSelf, ListCut, ListMutation, ListSplice, alist/AListEquivalence, Stdlib/List/remove, removeall, Builtins/values_cut, Preprocessor/Variadic/variadic_macro_functor (10); needs: Builtins/params2list, Text/Splittext, and every matrix test below |
| `~=` on matrix, vector and datum | Matrices compare their six components. Vectors compare dimension and components (`vector(1,2) ~= vector(1,2,0)` is 0). A datum uses its `operator~=` overload (`~!` inverts it), otherwise identity | same `execute.rs:990`: no matrix, vector or overload case | wrong | SS13 | M | alone: MatrixNew, MatrixScale, MatrixTranslate, MatrixTurn, Operators/equivalence; needs: MatrixAdd, MatrixSubtract, MatrixMultiply, MatrixInvert, MatrixUndocumented |
| `initial()` on non-fields | `initial(x)` on an arg, local, global, `.`, `args` or list index gives the current value. `initial(o.vars["A"])` gives the class default of A | `state.rs:906-935` `get_var` handles only `Initial(Field)`; everything else reads null. `execute.rs:5010` `read_var` special-cases only type/parent_type | wrong | TG | S | alone: SpecialProcs/initial/initial_global_var, initial_list_idx, initial_proc_args, initial_procself, initial_vars_index, Builtins/initial_lvalue, Procs/Arglist/initial (7) |
| Compound assignment on matrix and vector | `M += N`, `M *= 2`, `M /= 2`, `A += B`, `A -= B`, `A *= B` and `A /= B` store the same result as the binary operator. A vector is a value, so an alias keeps the old one | aug-assign handler `execute.rs:3339-3460`: matrices skip `call_operator` (`arith.rs:128`) and fall into numeric code, which gives null and then `Cannot read null.a`. Vectors (tag 0x2b) turn into numbers | wrong | SS13 | S | alone: MatrixSubtract, VectorAdd, VectorSubtract; needs: MatrixAdd, MatrixMultiply, VectorMultiply, VectorDivide (7) |
| vector `*` and `/` vector | Piecewise, with dimension = max of both: `vector(1,1)*vector(12,124,91)` = `vector(12,124,0)`. A 0 numerator component gives 0 | `execute.rs:1436-1456` handles only vector±vector and vector*/number; vector*vector falls to numeric (0, NaN) | missing | SS13 | S | needs: Vector/VectorMultiply, VectorDivide |
| `vector.len` | The dimension, 2 or 3 | `state.rs:949-963` knows only x, y, z and size; len reads null | missing | rare | S | needs: Vector/Interpolate |
| /vector procs | `Dot`, `Cross`, `Interpolate(B,t)`, `Normalize()` (in place, in f32: the size afterwards is 0.99999994) and `Turn`. `size` is writable and rescales | none: `dispatch.rs:113` `unresolved_call` gives null and a diagnostic | missing | SS13 | M | Vector/Dot, Interpolate, Normalize (dd.exe itself fails Normalize at line 9) |
| Prototype `new /T{a=6}` | dm.exe pushes tag 0x29 holding a DMB instance-table index (a prototype with its own initializer). New makes an object of that instance's type and applies the overrides | `execute.rs:572-577` treats the index as a live object id (here the identity matrix): "new on unsupported type value" gives null. The loader keeps no non-map instances | missing | SS13 | M | Expression/ModifiedType/basic, multi, space_before_brace |
| json_encode of numbers | Same text as `"[x]"` (6 significant digits, `%g`): `1/3` gives `0.333333`, `123456789` gives `1.23457e+08` | `builtins.rs:1203-1212` `json_node` 0x2A uses Rust `{}` (`0.33333334`) | wrong | TG | S | needs: MatrixInvert, MatrixUndocumented (dd.exe fails both; the CRASH text must match) |
| json_encode of /matrix | An array of the six components: `[1,2,3,4,5,6]` | `builtins.rs:1243` renders `"/matrix"` | wrong | TG | S | needs: MatrixInvert, MatrixUndocumented |
| `matrix.Invert()` rounding | Multiplies each term by the reciprocal of the determinant: a = -1.6666667 (f32) | `builtins.rs:1514` `matrix_invert` divides by det (-1.6666666) | wrong | rare | S | needs: MatrixInvert, MatrixUndocumented |
| `matrix(M, MATRIX_COPY)` | Returns a new copy (`N != M`, `N ~= M`) | `builtins.rs:1358` `matrix_op` has no case for code 0 with zero operands, so "Wrong number of arguments in matrix operation" | wrong | rare | S | needs: MatrixUndocumented |
| `M.Multiply(null)` | Does nothing and returns src | `matrix_builtin` (`builtins.rs:1445`) strips the null, then `matrix_op` raises "Wrong number of arguments" | wrong | rare | S | needs: MatrixMultiply |
| `<` / `>` with a proc path, icon or file | Any reference operand on the right returns the left operand (`dt < /proc/P` is dt, `1 < /proc/P` is 1). A proc path on the left and a number on the right raises `type mismatch: cannot compare /proc/P (/proc/P) to 1` | `arith.rs:23` `kind()` has no case for tag 0x26, files or the icon tag, so the numeric compare gives 0 | wrong | rare | S | alone: Operators/comparison2 |
| `operator[]` / `operator[]=` overloads | `D[i]` on a datum calls `operator[]`. `D[i] = v` calls `operator[]=`. `D[i]++` reads, then writes | not implemented anywhere | missing | rare | M | Operators/Overloads/complex_numbers, list_ops |
| PUSH_EVAL (0x13f) | Pushes the value the preceding compound assignment just stored: `r = (a -= 8)` is 2 | `execute.rs:989` pushes null | wrong | SS13 | S | alone: Operators/Remove |
| Named and keyed arguments in `bind_arglist` | A text name that matches no parameter raises `bad arg name 'b'`. A key that is neither text nor a number (`f(/obj = 2)`) is passed positionally as the key itself and its value is ignored | `execute.rs:4788-4832` `bind_arglist` silently drops unknown names and drops path-keyed items | wrong | rare | S | alone: Operators/assign_in_proc_call_bad, Arg/ArgEquals, Procs/path_eq (3) |
| AssignInto `:=` (0x15a, a variable operand) | Pops B. If the variable holds a datum with `operator:=`, calls it and stores the return value (src when it returns null); otherwise a plain assignment | not decoded: "unimplemented opcode 0x15a" | missing | SS13 | S | alone: Operators/assign_into; needs: valid_and_null_assign, valid_and_null_assign_const |
| 24-bit bitwise operators | `~ & \| ^ << >>` and their assign forms truncate each operand to an integer, mask it to 0xFFFFFF, and mask the result too: `~1` = 16777214, `-1 >> 13` = 2047, `0xBEEF << 13` = 14540800, `1 << 24` = 0 | `execute.rs:2703-2748` and `3444-3448` use i32/i64 with no mask (`~1` = -2); `builtins.rs:536` `dm_band` | wrong | SS13 | S | alone: Operators/bitshift_large, valid_and_null; needs: valid_and_null_assign(_const) |
| List `&` is a multiset intersection; list `^=` | `L & M` keeps an item of L only while M has an unused matching copy: `list(7,1,7,9) & list(7,9)` = 7,9. `&=` works the same way in place. `L ^= M` is an in-place symmetric difference with one-for-one matching | `arith.rs:207` `list_bitwise` and `builtins.rs:529` keep every copy. Aug `^=` (0x4c) has no list case and turns the list into a number | wrong | SS13 | S | alone: Operators/list_set_pair_preservation |
| Field read on a null cache | dm.exe 516 compiles `x?.t \|\|= v` with no null check, so dd.exe raises `Cannot read null.t` | `execute.rs:4999-5005` `read_var` errors only for the `SetCache(base, member)` form. A plain field read on a null cache returns null, and `field_target` (`state.rs:469`) falls back to src | wrong | SS13 | M | Operators/logical_assign (dd.exe fails here; the error must match) |
| Trig in degrees | `tan` (0x144) takes degrees. `arctan` (0x145) and `arctan(x,y)` (0x146) return degrees, and `arctan(0,0)` is 0 | `execute.rs:1006-1018` uses radians (`arctan(1)` = 0.785398) | wrong | SS13 | S | alone: Expression/const_eval |
| Undeclared var on a datum | Reading raises `undefined variable /T/var/foo`; writing raises `Undefined variable ...` | no check: the read gives null and the write succeeds | missing | SS13 | M | Expression/Derefs/new_fuzzy_deref |
| Number to text (`"[x]"`) | Integers print in full only while abs(x) <= 2^24; anything larger uses 6-digit `%g` (`99999999` gives `1e+08`). `%g` picks fixed or exponent form after rounding (`999999.9` gives `1e+06`, `0.0001` stays `0.0001`) | `state.rs:1985` `format_val` threshold is 1e15. `execute.rs:5240` `format_sigfigs` takes the exponent before rounding (`0.0001` gives `1e-04`) | wrong | TG | S | alone: Math/Text; needs: MatrixInvert, MatrixUndocumented (messages) |
| `num2text` | The one-argument form is the same as `"[N]"`. `num2text(N, digits, radix)` zero-pads to `digits`, raises `bad radix` outside 2..36, and saturates to u32 | `execute.rs:2431` (0x77) prints integers in full and floats with Rust `{}`. `execute.rs:1058` (0x159) ignores `digits` and has no radix check | wrong | TG | S | alone: Text/num2text |
| `new /list(a, b, ...)` (also `var/L[a][b]`) | Builds nested lists. Each dimension is truncated; a negative or non-number dimension is 0 | `execute.rs:432` uses only the first argument | wrong | TG | S | alone: List/ListNullObj, ListNullProc, Stdlib/Array/multidim; needs: List/DimensionalListSizes |
| EmptyList (0x19) with a negative size | A size that truncates to a negative integer gives null (dd.exe fails DimensionalListSizes at line 32 because of this) | `execute.rs:1105` clamps the size to 0 | wrong | rare | S | needs: List/DimensionalListSizes |
| alist union: `+`, `+=`, `\|=`, `Add` | Inserts missing keys with the source's value, or null when there is none. A non-list operand is one key. An existing key keeps its value when the source is an alist; Add and `+=` from a plain list that has a value overwrite it | `builtins.rs:472` `dm_add_inplace` and `:1046` `Add` copy only values and drop keys that have none. `:542` `dm_bor` appends to the unused item vector | wrong | SS13 | S | alone: List/alist/AListAdd, AListAddOp, AListAppend, AListCombine |
| alist `&=` | Keeps only the keys present in the right operand | `builtins.rs:529` filters the unused item vector, so nothing changes | wrong | SS13 | S | alone: AListMask |
| alist `-=` / `Remove()` with itself | DD quirk: removes only the first key. A plain list empties | `builtins.rs:497` and `:1064` remove every key | wrong | rare | S | alone: AListRemoveOp (dd.exe fails its own assertion) |
| alist `Copy()` / `Cut()` with a range | Only the whole range is allowed; any other raises "list index out of bounds" | `builtins.rs:1117` ignores or slices the range | wrong | rare | S | alone: AListBadCopy |
| alist `Insert` / `Splice` / `Swap` | They raise "insert not allowed for this list", "special list may not be spliced" and "swap not allowed for this list" | `builtins.rs:1140`: Insert splices past the end of the empty vector and **panics the VM thread, killing the server**. Splice (`:1167`) does nothing, and also panics when Start > 1. Swap (`:1156`) gives the wrong message | wrong | rare | S | alone: AListInsert (FAIL_NO_OUTPUT), AListSplice, AListSwap |
| alist `.len = n` | 0 (or a non-number) empties the alist; any other value raises "length of strict associative list can only be set to 0" | `state.rs:1300` resizes the item vector instead | wrong | rare | S | alone: AListLen2, AListLen3, AListLen4 |
| alist `Find()` | 1 if the key exists, otherwise 0; Start and End are ignored | `builtins.rs:1100` gives the tree position and honours Start | wrong | rare | S | alone: AListFind |
| `list.Find(x, Start, End)` End | End is exclusive and 0 means len+1. End < 0 or End > len+1 raises "list index out of bounds" | `builtins.rs:1100` ignores End | wrong | TG | S | alone: List/ListFind |
| `list.Join` / `jointext` Start and End | An index <= 0 counts from len+1. Start > len gives "". End is clamped to len+1. A non-number takes the default | `builtins.rs:1030` ignores both. `execute.rs:3249` handles only positive indices | wrong | TG | S | alone: List/ListJoin, alist/AListJoin |
| `jointext()` on text and on an alist | Text comes back unchanged. An alist joins its keys. Anything else raises "bad text or out of bounds" | `execute.rs:3254` errors on text and reads `dmlists` directly, so an alist gives "" | wrong | SS13 | S | alone: Stdlib/jointext |
| `istype(x, /alist)` and `istype(alist, /list)` | /alist is pushed as tag 0x59 with its class index. `istype(AL, /alist)` is 1; `istype(alist(), /list)` is 0 (`islist` is 1) | `execute.rs:2655` reads every 0x59 type as /vector | wrong | SS13 | S | alone: AListCompoundedLists |
| `L.type` | `/list` (an alist gives `/alist`) | `state.rs:1051` knows only `len` | missing | rare | S | alone: Stdlib/List/type |
| `D.vars` identity | Every read returns the same list: `D.vars["vars"] == D.vars` | `state.rs:585` `make_vars_list_with` builds a new proxy on each read | wrong | rare | S | alone: List/vars_list |
| `L += null`, `L \|= null` | Appends null | `builtins.rs:485` and `:549` skip null | wrong | TG | S | alone: Statements/For/expr_init_decl |
| `params2list` with bare and repeated keys | A key without `=` gets `""`. A repeated key appears once, and its value becomes a list of every value in order | `execute.rs:4720` gives a bare key no value, repeats the key, and keeps the last value | wrong | TG (href_list) | S | needs (with `~=`): Builtins/params2list |
| `splittext` Start, End, include_delimiters, regex | Start and End limit only the delimiter search; the outside text stays attached to the first and last pieces. Argument 5 puts each delimiter in the list. A /regex delimiter splits on its matches | `execute.rs:3211` (0x136/0x157) splits the whole text and then slices the pieces. The include flag is dropped, and a regex delimiter is read as "" | wrong | SS13 | M | needs (with `~=`): Text/Splittext |
| `for (L[1], L[2] in X)` | Raises a runtime error ("bad index" in the test) | `execute.rs:1751` (0x17e) assigns only the key and raises nothing | wrong | rare | M | Loop/ForAssoc (dd.exe errors; only the error flag and text must match) |
| alist `\|` / `&` / `^` result type | The result is an alist | `arith.rs:227` always makes a /list | wrong | rare | S | none |
| `turn(dir, angle)` | A positive angle turns counter-clockwise (`turn(EAST,90)` = NORTH). Steps are angle/45 truncated toward zero. `turn(null, a)` is null | `execute.rs:2292` (0x6b) turns clockwise and rounds | wrong | TG | S | alone: Builtins/turn |
| Text macros `\th`, `\s`, `\roman`/`\Roman`, `\ref` | FText codes 0x05, 0x14, 0x2c/0x2d and 0x2a. `\th` takes the next value and adds an ordinal suffix (non-numbers give "0th"). `\s` adds "s" unless the last value was the number 1. Roman numerals truncate, 0 gives "", a negative gets "-" and repeated m's go past 3999. `\ref` gives the `ref()` text. Unknown codes are copied | `state.rs:1938` `dm_format_str`: code 5 writes a TAB and takes no argument. Codes 0x14, 0x2a, 0x2c and 0x2d are dropped, so `"\ref[x]"` is "" and every later `[]` takes the wrong value | wrong | TG (dozens of `\ref[`, `]\s`, `]\th`, `\Roman[` uses), client | S each (4 arms) | alone: Text/StringInterpolation4, StringInterpolation5; needs: StringInterpolation6 (with the articles row), Text/ref (with the ref-text row) |
| Articles `\a \A \the \The` on datums and text | Apply to any datum with a name and to text (`"\a ["apple"]"` = "an apple"). A number gives "". A plain datum's `gender` is ignored. A `\proper` name keeps its raw FF 15 bytes | `builtins.rs:160` `render_interpolation` applies articles only to atoms (0x08-0x0B) | wrong | TG (hundreds of `\a [`, `\the [` uses), client | S | needs: Text/StringInterpolation7 (dd.exe fails it at line 18), StringInterpolation6 line 7 |
| `regex.Replace` / `replacetext` with a proc as the replacement | Calls the proc once per match with (match, groups...) and inserts what it returns. If the proc sleeps, its `.` at that point is used | `regex.rs:223` `regex_replace` inserts the path text "/proc/bar" | missing | TG (`say.dm` emphasis on every message), client | M | Regex/regex_proc_replacement, regex_start, regex_defer |
| `regex.next` after a non-global Replace | Set to the position just after the inserted replacement, and `match` is cleared | `regex.rs:261` never changes state, so a `Find(next)`/`Replace` loop never advances | wrong | SS13 | S | alone: Regex/regex_find_replace (rustyond loops until the timeout); needs: regex_defer |
| `max()` / `min()` with null and mixed types | Null against a number counts as 0, and on a tie the number wins. Null against text: max returns the second value of the pair, min returns null. Text against a number raises `type mismatch: cannot compare 0 to "a"` | `execute.rs:4840` `extremum` compares as numbers, keeps the earlier value on a tie, and never raises | wrong | rare | S | alone: Builtins/Max (dd.exe fails at line 16) |
| `ckey()` / `ckeyEx()` keep `@` | Both keep '@' | `text.rs:2` `ckey` and `execute.rs:1660` (0xb9) drop it | wrong | SS13 | S | alone: Builtins/ckey |
| `splicetext()` on a non-text value | Null when Insert is empty, otherwise the Insert | `execute.rs:2372` gives "" | wrong | rare | S | alone: Builtins/splicetext |
| `text2num(T)` (0x76) | Parses a prefix like strtod: leading spaces, a "0x" prefix, trailing junk ignored (`"4 2"` gives 4). nan and inf give null | `execute.rs:2421` uses Rust `parse::<f64>`. The radix form already uses the correct `pure::text2num_radix` | wrong | TG | S | alone: Builtins/text2num |
| `text2path()` of a proc path (0x10a) | Resolves `/T/proc/x` and `/T/verb/x` paths to proc references. Inherited or wrong-kind paths give null | `execute.rs:760` searches only the class index | partial | TG | S | alone: Builtins/text2path |
| `findtext()` with a negative End | End counts back from the end (exclusive): `findtext("abcdefg","g",1,-1)` = 0 | `execute.rs:3479` treats every End <= 0 as "to the end" | wrong | SS13 | S | alone: Text/findtext |
| `findlasttext()` Start and End | Start is the rightmost position a match may begin and End the leftmost. Negatives count from the end. 0 or past the end means the end of the text. A match may run past Start | `execute.rs:3479` (0x132/0x133/0x153/0x154) searches the forward window and takes the last match | wrong | TG | S | alone: Text/findlasttext |
| `replacetext()` with an empty or null needle | Inserts before each character k where max(Start,2) <= k <= min(End,len), so never after the last character | `dispatch.rs:374` `replace_text_impl` is off by one | wrong | rare | S | alone: Builtins/Replacetext |
| `nonspantext()` / `nonspantext_char()` | Counts the characters from Start that are not in Needles | 0x135 and 0x156 are not implemented | missing | rare | S | alone: Builtins/Nonspantext |
| `text2ascii_char(T, pos)` (0x14c) | The code point of the character at pos. A negative pos counts from the end; out of range gives the first character; non-text gives 0 | not implemented | missing | SS13 | S | alone: Builtins/text2ascii2text |
| `log()` domain errors | `log(X)` with X <= 0, and `log(B,X)` with B <= 0, B == 1 or X <= 0, raise `log(X) is not computable` / `log(B,X) is not computable`. NaN passes through | `execute.rs:3707` (0x31/0x32) quietly returns -inf or NaN | wrong | SS13 | S | alone: Builtins/log_negative, log_one_base, log_zero, log_zero_base (4) |
| JSON with non-finite numbers | Encode writes `{"__number__":"NaN"}` (and the same for "Infinity" and "-Infinity"). Decode reverses that form and also accepts bare NaN/Infinity tokens and an overflowing `1e999` | encode at `builtins.rs:1203` writes null/inf. Decode at `execute.rs:944` uses strict serde_json | wrong | rare | M (encode half S) | Builtins/json_decode |
| `locate(text) in container` | Looks up the ref or tag, and returns the result only when it is in the container | `execute.rs:4747` `locate_type` returns null for any argument that is not a type | missing | TG (Topic handlers) | S | alone: Builtins/LocateIn |
| `world.GetConfig` / `SetConfig("env", ...)` | Reads and writes the real process environment. Without a name it gives null | `builtins.rs:774` treats "env" as an in-memory set | wrong | TG (rust_g / auxtools lookups) | S | alone: Builtins/world_config |
| Index write on text | `T[1] = x` raises `cannot write to indexed value in this type of list`; `T["1"] = x` raises `bad index` | `execute.rs:4876` `assign` and `:2511` (0x7c) do nothing | missing | rare | S | alone: Text/StringIndexWrite, StringIndexWriteBadIndex |
| `animate()` | Animates appearances. A target that is not an object raises `invalid object type <tag>:<data>` | `execute.rs:1535` (0x128) is a no-op | missing | TG, client | L | Builtins/animate_bad_obj (the message holds dd.exe's string id, so MSG may still differ) |
| `world.maxz` below 1 | On an empty map it is accepted (`maxz--` from 0 gives -1) | `spatial.rs:22` `resize_z` raises `invalid world.maxz` | wrong | rare | S | alone: Runtime/world_remove_zlevel |
| `issaved()` | 1 when the var's declaration flags have none of the tmp/const/global bits (flags & 7 == 0). Built-in vars use a fixed table. Locals and list indexes give 0 | `state.rs:451` decodes AM_IS_SAVED as `Var::Other` and reads null. `main.rs:1981-1995` drops the var-list flag word | missing | SS13 | M | SpecialProcs/issaved/issaved_list_idx, issaved_local, Tree/nested_var_blocks |
| `typesof()` | Follows inheritance: `typesof(/datum)` includes /atom and /obj, 19 types in an empty world. `typesof(null)` and `typesof(5)` give an empty list | `execute.rs:2810-2846` matches path-string prefixes, takes null as class 0, and gives every result the first argument's tag | wrong | TG (admin spawn lists) | S | alone: Tree/Global/StaticScope/static_proc, Procs/typesof_invalid |
| Which same-type proc definition wins | Among one type's same-name definitions (`/T/proc/f` and any number of `/T/f`), the last one in source is called, and its `..()` goes to the previous definition on that type | `dispatch.rs:82-89` `class_method` prefers `T/proc/f`. `main.rs:2817-2820` `previous_proc` links only identical path strings | wrong | SS13, TG | M | Procs/lateral_proc_override, Tree/Override/override_double |
| Subtype constant override against an inherited initializer | The subtype's compile-time value (here `type_list = null`) beats an ancestor initializer's runtime list | `dispatch.rs:428-453` `run_initializers` runs the ancestor initializers and never re-applies the subtype's constants | wrong | TG (a parent's `var/list/x = list()` set to null in a child) | M | Tree/Override/override_init_out_of_order |
| Recursion limit | About 199 nested frames (a probe reached depth 198 from `world/New`). The catchable error is `Maximum recursion level reached (perhaps there is an infinite loop)\nTo avoid this safety check, set world.loop_checks=0.` | `dispatch.rs:475` `call_as` stops at depth > 64 with `call depth exceeded` | wrong | TG (any recursion 65-198 deep fails) | S | alone: Call/StackOverflow, Const/Const2 |
| `ref()` text and `locate(ref)` | `[0x<type><id>]` with BYOND's type ids (datum 0x21, obj 0x02, list 0x0f, string 0x06, and so on) and ids that start at 0. `locate()` resolves lists and strings as well | `execute.rs:1029` writes the internal tag (0x29 for objects, 0x28 for lists) and ids from 1. `execute.rs:2153-2160` locates only tag 0x29 | wrong | TG (vv on lists), client | M | needs (with `\ref`): Text/ref |
| `global.vars` | A vars-style list of every global, built-in constants included (`global.vars["NORTH"] == 1`) | `state.rs:1112` reads a null slot. `VarProxy` (`state.rs:332`) has no global case | missing | SS13 | M | Tree/Global/Var/test_builtin_globals |
| `callee` / `caller` (516) | /callee datums for the current and calling frames: name, file, line, args (written through), proc, src, usr, caller | `bytecode.rs:26-27`, `state.rs:465`: read as null | missing | rare | L | Builtins/callee (dd.exe fails only because the harness renames the file to test.dm), Builtins/caller |
| Savefiles | A tree store backed by a file: `cd`, a live `dir` list, `eof`, `>>`/`<<` on the current dir, persisted on Flush/del, datums written through Write/Read into `.0` dirs (tmp/const vars skipped), `ExportText` | `savefile_vm.rs`: a file-backed tree in dd.exe's format with `cd`, `dir`, `eof`, `<<`/`>>`, objects through `Write()`/`Read()` (tmp, global and const vars skipped) and `ExportText`/`ImportText` | done (probes savefileread, savefileops, savefileedge, savefilecycle) | SS13 (player saves outside TG) | L | Savefile/BasicReadAndWrite, DatumSaving (dd.exe fails at line 48), ExportText, SaveAndLoad, SequenceRead (5) |
| `/database` (0x12b) | SQLite through /database and /database/query (Open, Execute, NextRow, GetRowData, GetColumn, Error/ErrorMsg, and so on). Execute or New with no database raises `Bad database` | `runtime/database.rs` (probe `dbsqlite`); all 6 tests match dd.exe | done | rare (TG uses rust_g) | L | Database/clear, error, new_empty, no_entries, read, too_many_or_few_params (6); open_and_open has no oracle (dd.exe crashes on its second close; `tests/dd_worlds/db_second_close.dme`) |
| `shutdown()` (0x5d) and `del world` | Schedules a deferred shutdown (idempotent) and continues; the deferred step runs `world/Del` and ends the server | `execute.rs:4236` catch-all error. `execute.rs:3766-3770` Del ignores the world value | missing | TG (unit-test runs end this way) | S | no verdicts change; it is in every OD log |

78 root causes (59 S, 15 M, 4 L) cover all 140 differing tests. Items probed and found to match dd.exe: about 77
(14 operator/matrix/vector, 22 list, 41 text/builtin), including matrix() undocumented forms, list `^`,
`?.` short-circuit, values_cut, `Remove`/`RemoveAll`, splittext with no range, num2text sigfigs, positive
findtext ranges, `log(base,1)`, turn with angles 0, 360, 1.5 and null, and `locate(/type) in list`.

## Quick fixes (every S row)

### Equivalence, numbers and operators
1. **`~=` on lists**: `execute.rs:990` (0x140/0x141). When both operands are tag 0x28 with different ids,
   compare `f.list_keys` element-wise with `val_eq`, then compare each key's associated value
   (missing = null). Probe: `list("a")~=list("a"=1)` is 0, `list("a"=1)~=list("a"=1)` is 1, a different
   order is 0, nested lists are 0, and `alist(a,b,c) ~= list(a,b,c)` is 1. This alone fixes 10 tests.
2. **Compound assignment on matrix and vector**: the aug handler `execute.rs` (around line 3371, after the
   datum `call_operator` block). If either operand is a matrix, assign `matrix_arith(f, sym, a, b)`. If
   either is `VEC_TAG`, factor out the vector arm of the binary 0x3e-0x41 ops and assign its result.
   Probe: `M += N` gives 22..42, `M *= 2` gives 2,0,0,0,2,0, and `vector(3,3) += vector(4,4,4)` gives
   (7,7,4) while an alias keeps the old value.
3. **vector `*` and `/`**: `execute.rs:1446-1456`. Add the vector-vector case for 0x40 and 0x41:
   piecewise, dimension = max, and a 0 numerator gives 0. Probe: `vector(1,1)*vector(12,124,91)` =
   `vector(12,124,0)`.
4. **`vector.len`**: `state.rs:949-963`. If the field is `len_id`, return `vec.dim`. Probe: 2 and 3.
5. **json_encode numbers**: `builtins.rs` `json_node`, arm 0x2A. Use `format_val` (after fix 21); NaN
   stays null until fix 50. Probe: `json_encode(1/3)` = `0.333333`, `json_encode(123456789)` =
   `1.23457e+08`.
6. **json_encode matrix**: same function, before `_ =>`. If `matrix_components` is Some, emit an array
   of the six numbers. Probe: `[1,2,3,4,5,6]`, and nested `[[1,2,3,4,5,6]]`.
7. **`matrix_invert`**: `builtins.rs:1514`. Compute `inv = 1.0/det` once and multiply each term by it
   (f32). Probe: a = -1.66666674614, and the oracle message gives the difference `1.19209e-07`.
8. **MATRIX_COPY**: `builtins.rs` `matrix_op`. Add the arm `(0, 0) => m`. Probe: `matrix(M,0)` gives
   `N == M` 0 and `N ~= M` 1.
9. **`Multiply(null)`**: `matrix_op`. Add the arm `(1, 0) => m`, a no-op.
10. **Compare with a proc path, icon or file**: `arith.rs:23` `kind()`. Map tag 0x26, the resource/file
    tags (0x0c/0x27) and `icons::PIXELS` to `Kind::Obj`. In `operand_text`, render 0x26 as
    `"{path} ({path})"`. Probe: `dt < /proc/P` is dt; `/proc/P < 1` gives the type mismatch text above.
11. **PUSH_EVAL**: `execute.rs:989`. Remember the `Var` decoded by the last compound assignment (0x45-0x4e,
    0x177 and the `||=`/`&&=` path) and have 0x13f push `read_var` of it. Probe: `r = (a -= 8)` gives 2,
    `(dt.foo += 5)` gives 7.
12. **`bind_arglist`**: `execute.rs:4788-4832`. (a) A text key that matches no parameter returns
    `Err("bad arg name '<name>'")` (the function returns a Result, and callers use `?`). (b) A key that is
    neither text nor a number stays in the positional list as the key itself; its value is ignored and
    the order is kept. Probe: `a3(/obj=2, 6)` gives v1=/obj and v2=6.
13. **AssignInto 0x15a**: new arm in `execute.rs`. Decode the var operand and pop B. If the current value
    is a live datum whose class has `operator:=`, call it with `[B]` and assign the result (src when it
    returns null); otherwise `assign(var, B)`. Pushes nothing. Probe: `c := 7` gives 7.
14. **24-bit bitwise**: `execute.rs` 0x7e-0x83 (lines 2703-2748), the aug forms 0x4a-0x4e (3444-3448) and
    `builtins.rs:536`. Convert each operand with `(x as i64 as u32) & 0xFFFFFF` and mask the result the
    same way. Probe: `~1` = 16777214, `~-1` = 16777215, `-1 >> 13` = 2047, `0xBEEF << 13` = 14540800,
    `16777217 & 16777217` = 0.
15. **List `&` multiset and list `^=`**: `arith.rs:207` and `builtins.rs:529`. For each left item, use up
    one matching copy from a scratch copy of the right items, and keep the item only when a copy was
    found. Add a list case for aug 0x4c that replaces L's contents with `list_bitwise("^")` in place.
    Probe: `list(7,1,7,9) & list(7,9)` = 7,9, `list(1,1,1) & list(1,1)` = 1,1, `list(7,1,7) ^= 7` = 1,7.
16. **Degrees**: `execute.rs:1006-1018`. 0x144 is `x.to_radians().tan()`. 0x145 is
    `x.atan().to_degrees()` (for a vector, the atan2 of its components). 0x146 gives 0 when both inputs are
    below 1e-10, otherwise `y.atan2(x).to_degrees()`. Probe: `arctan(1,1)` = 45.
17. **`"[x]"` formatting**: `state.rs:1985` `format_val` uses the integer form only while
    `abs <= 16777216`. In `execute.rs:5240` `format_sigfigs`, format with `{:.*e}` first, take the exponent
    from that rounded text, then choose fixed form for `-4 <= exp < p`, as C `%g` does. Probe:
    `99999999` gives `1e+08`, `16777218` gives `1.67772e+07`, `999999.9` gives `1e+06`, `0.0001` stays
    `0.0001`, `1e-5` gives `1e-05`.
18. **`num2text`**: 0x77 (`execute.rs:2431`) goes through `format_sigfigs(n, 6)`. 0x159
    (`execute.rs:1058`) raises `bad radix` unless the radix is 2..=36, truncates the magnitude and
    saturates it to u32, then left-pads with '0' to `digits` after the sign. Probe: (999.23,4,10) = "0999",
    (-20,5,16) = "-00014", (1e10,0,16) = "ffffffff", and radix 1 or 37 raises.

### Lists and alists
19. **Multi-dimensional `new /list`**: `execute.rs:432`. With more than one argument, build nested lists
    recursively. Each dimension is `(as_f32 as i64).max(0)`; a non-number counts as 0. Keep the 1M cap.
    Probe: `(2,-1)` gives `L(L(),L())` and `(1.5,2.5)` gives `L(L(null,null))`.
20. **EmptyList with a negative size**: `execute.rs:1105`. Truncate the size, then push null when it is
    below 0. Probe: -1, -1.5 and -2 give null; -0.5 gives `L()`.
21. **alist union**: add a helper in `lists.rs`, `alist_merge(id, src, overwrite_plain_values)`. For an
    alist source, set only the keys that are absent. For a plain list source, an item with a value is
    set when `overwrite` is true; otherwise the key is inserted with null if absent. A non-list operand is
    one key. Call it from `dm_add_inplace` (`builtins.rs:472`) and `Add` (`:1046`) with overwrite set, and
    from `dm_bor` (`:542`) with overwrite clear. Probe: `AL.Add("c","d")` and `AL.Add(list("x"=5,"a"=7))`
    sets a=7.
22. **alist `&=`**: `builtins.rs:529`. For an alist, remove every key that is not among the right
    operand's keys (or not equal to its single value).
23. **alist `-=` itself**: `builtins.rs:497` and `:1064`. When the operand is the same alist, remove only
    its first key.
24. **alist Copy/Cut range**: `builtins.rs:1117`. For an alist, raise `list index out of bounds` unless
    start is 1 and end is 0.
25. **alist Insert/Splice/Swap**: `builtins.rs:1140/1167/1156`. When the list is an alist, return the
    three texts in the gap table first. Also clamp Insert's index to the vector length, so no list kind
    can panic the VM.
26. **alist `.len =`**: the assign path in `execute.rs` near the WORLD_CONTENTS len check (about line
    4891). For an alist cache with `Field(len_id)`: n = 0 (or a non-number) clears the alist; anything else
    raises `length of strict associative list can only be set to 0`.
27. **alist Find**: `builtins.rs:1100`. Return `contains(id, x)` as 1 or 0 and ignore Start and End.
28. **`list.Find` End**: same arm. End defaults to len+1, and 0 means len+1. End < 0 or > len+1 raises
    `list index out of bounds`. Start < 1 or a non-number means 1. Search [Start, End). Probe:
    `("b",1,2)` gives 0 and `("b",1,3)` gives 2.
29. **Join and jointext range**: `builtins.rs:1030` and `execute.rs:3249` share a single rule. A non-number
    takes the default (Start 1, End 0). `i <= 0` becomes `len+1+i`. Clamp to `1..=len+1`. Join [Start, End).
    Probe: `Join(";",0)` = "", `(";",-3)` = "3;4;5", `(";",-4,-2)` = "2;3".
30. **jointext on text and alists**: `execute.rs:3254`. Text is pushed back unchanged; read items through
    `f.list_keys`.
31. **istype with /alist**: `execute.rs:2655`. For tag 0x59, resolve `class_paths[data]`: "/alist" means
    an alist value and "/vector" keeps the VEC_TAG check. For `ty.tag == 0x28`, also require that the
    value is not an alist.
32. **`L.type`**: `state.rs:1051`. For the `type` field on tag 0x28, return the /list type value, or the
    /alist 0x59 value for an alist.
33. **`vars` identity**: `state.rs:585`. Memoize the proxy list id for each `VarProxy` and return it on
    every later read.
34. **`+= null` and `|= null`**: `builtins.rs:485` and `:549`. Drop the `b.tag != 0x00` guards for plain
    lists.
35. **params2list**: `execute.rs:4720`. A bare key gets `""`. A repeated key is pushed once and its value
    becomes a list of every value in order (bare occurrences add `""`). Probe: `x=1;y;x=2;x=3` gives
    `{"x":["1","2","3"],"y":""}`.
36. **`list_bitwise` result type**: `arith.rs:227`. Create an alist when the left operand is an alist.

### Text and built-ins
37. **turn**: `execute.rs:2292`. Use `steps = (angle/45).trunc()` and
    `ORDER[(pos - steps).rem_euclid(8)]` (counter-clockwise); null in gives null out. Probe:
    `turn(EAST,90)` = 1, `turn(NORTH,90)` = 8, `turn(WEST,44)` = 8, `turn(WEST,45)` = 10.
38. **`\th`** (code 5): `state.rs:1938` `dm_format_str`. Take the next argument, render it with integer
    formatting, then add st/nd/rd/th from the truncated number (11-13 get th, negatives get th, a
    non-number renders as "0th"). Remove the TAB.
39. **`\s`** (code 0x14): add "s" unless the last value inserted was the number 1 (text "1" and null still
    get "s"). `dm_format_str` must keep that last Val.
40. **`\roman` / `\Roman`** (0x2c/0x2d): take the next argument. A non-number gives "" and NaN gives "-".
    Otherwise truncate (saturating to i32): a negative gives "-" plus the numeral of the absolute value,
    0 gives "", and thousands repeat "m". 0x2d is upper case.
41. **`\ref`** (0x2a): take the next argument and append the same text opcode 0x148 (`ref()`) produces,
    for example by passing code 0x2a through to `render_interpolation`.
42. **Articles**: `builtins.rs:160` `render_interpolation`. For codes 6-9, apply the article logic to any
    object that has a `name`, and to text (the text is the name). A number gives "". Ignore `gender` for
    plain datums.
43. **`regex.next` after Replace**: `regex.rs` `regex_replace`. When a non-global regex matched, set `next`
    to the output position just past the replacement, plus 1, and clear `match`. Probe: `"foo foo"`
    Replace "bar" from 2 gives next 8.
44. **max/min**: `execute.rs:4840` `extremum` returns a Result. Text against a number raises
    `type mismatch: cannot compare <best> to <candidate>` (text quoted). For text against null, max takes
    the candidate and min takes null. For null against a number, null counts as 0 and the number wins a
    tie.
45. **ckey**: `text.rs:2` and `execute.rs:1660` keep `@`. Probe: `ckey("A b@C.d")` = "ab@cd".
46. **splicetext**: `execute.rs:2372`. When Text is not text, push null if Insert is null or empty,
    otherwise push Insert.
47. **text2num**: `execute.rs:2421`. Replace the `parse::<f64>` arm with
    `pure::text2num_radix(text, 10)`, mapping None to null.
48. **text2path procs**: `execute.rs:760`. When the class lookup misses, try `proc_index` and push tag 0x26
    (the same fallback as `builtins.rs:671`).
49. **findtext with a negative End**: `execute.rs:3479`. An End < 0 means the exclusive bound
    `len+1+End`.
50. **findlasttext**: same handler (0x132/0x133/0x153/0x154). Compute
    `hi = Start==0 ? len : (Start<0 ? len+1+Start : min(Start,len))` and
    `lo = End==0 ? 1 : (End<0 ? len+1+End : End)`. Return 0 if `hi < 1` or `lo > hi`; otherwise the
    rightmost p in [lo, hi] where the needle matches. Probe: `("Banana","na",4)` = 3,
    `("Banana","na",50)` = 5, `("abcdefg","f",0,-2)` = 6.
51. **replacetext with an empty needle**: `dispatch.rs:374`, in the `needle.is_empty()` branch. Insert the
    replacement before each unit k with `max(lo,2) <= k <= min(hi,n)`. Probe: `("ABCDEF",null,"G",1,2)` =
    "AGBCDEF".
52. **nonspantext**: add `nonspantext`/`nonspantext_char` to `pure.rs` (spantext with the test inverted) and
    wire 0x135/0x156 the way 0x134/0x155 are wired at `execute.rs:1605`. Probe:
    `("Hello, World!", ", ")` = 5, `(…, -1)` = 1, and Start 0 gives 0.
53. **text2ascii_char**: add 0x14c next to 0xdb (`execute.rs:2628`). Non-text gives 0. The index is
    `pos<0 ? n+pos : pos-1`, and out of range uses index 0. Probe: `("abcdéfg",5)` = 233,
    `(…,99)` = 97.
54. **log errors**: `execute.rs:3707`. With one argument, `!(x > 0)` and not NaN raises
    `log(<x>) is not computable`. With two, `b <= 0 || b == 1 || x <= 0` raises
    `log(<b>,<x>) is not computable`. Numbers use the `"[N]"` text, and null counts as 0. X is popped
    first.
55. **json_encode of non-finite numbers** (the encode half): `builtins.rs:1203`. NaN, inf and -inf become
    `{"__number__":"NaN"}`, `"Infinity"` and `"-Infinity"`.
56. **`locate(text) in container`**: `execute.rs:4747` `locate_type`. A tag 0x06 argument is resolved as
    0x5b (LocateRef) does, then returned only when it is in the container.
57. **GetConfig/SetConfig "env"**: `builtins.rs:774`. GetConfig with no name gives null. With a name it
    gives `std::env::var` or null. SetConfig with a text value calls `set_var`; any other value calls
    `remove_var`.
58. **Index write on text**: `execute.rs:4876` `assign` (CacheIndex with a text cache) and `:2511` (0x7c).
    A number index raises `cannot write to indexed value in this type of list`; any other raises
    `bad index`.
59. **`world.maxz` below 1**: `spatial.rs:22` `resize_z`. Do not raise on an empty map; store the value.

### Procs, types and the VM
60. **`initial()` on non-fields**: `execute.rs` `read_var`, before the check at :5010. For
    `Initial(CacheIndex)` on a vars proxy with a string key, read the class default as `get_var`'s
    `Initial(Field)` does (state.rs:906), or the world var's default. For any other non-field var, return
    `read_var(inner)`. Fixes 7 tests.
61. **`typesof()`**: `execute.rs:2810`. Skip arguments that are not type paths (null and numbers add
    nothing). Include class i when the argument is i or one of its ancestors (walk `class_parents`). Push
    each item with `class_tags[i]`. Probe: `typesof(/datum)` has 19 entries and `typesof(null)` 0.
62. **Recursion limit**: `dispatch.rs:475` `call_as`. Change `depth > 64` to dd.exe's limit (the probe got
    198 frames below `world/New`), and change the message to
    `Maximum recursion level reached (perhaps there is an infinite loop)\nTo avoid this safety check, set world.loop_checks=0.`
    Check that about 200 nested `run_proc` frames fit in the 128 MiB VM stack (`main.rs:1424`) in the fast
    build.
63. **`shutdown()` and `del world`**: add an arm for 0x5d that sets an idempotent shutdown-requested flag and
    continues; the scheduler then runs `/world/Del` once and stops. Opcode 0x0c on the world value does the
    same (`execute.rs:3766`). This removes the error from every OD log.

## Notes on the oracle and tests

- No oracle looks wrong. dd.exe really fails these tests: MatrixInvert, MatrixUndocumented (float rounding),
  Vector/Normalize (the size is 0.99999994), Operators/logical_assign (`?.` with `||=` has no null check),
  List/alist/AListRemoveOp (`AL -= AL` removes only the first key), List/DimensionalListSizes
  (`var/L[-1]` is null), Loop/ForAssoc ("bad index"), Builtins/Max (`max("",null)` is null),
  Text/StringInterpolation6 (`\roman` of inf is about 2.1 million m's), StringInterpolation7 (`\proper`
  bytes are kept and `gender` is ignored on datums), and Savefile/DatumSaving (line 48). A row passes only
  when rustyond fails the same way.
- Builtins/callee fails under dd.exe only because the harness copies every test to `test.dm`, and the
  test checks for `callee.dm`. Builtins/animate_bad_obj's expected message contains dd.exe's
  string-table id.
- Database/open_and_open has no oracle because dd.exe hangs inside SQLite after a second `Open` (it never
  writes `od_out.txt`, not even from the watchdog). Leave it as NA.
- 42 tests are rejected by dm.exe (SKIP_COMPILE) and were not examined.
- The committed `results.tsv` is stale (2026-11-19, PASS=317). Ten tests listed there as failing now pass
  (Copytext, cmptext, lerp, implied_initial, typepath_undefined_var, ListNullArg1, fract, trunc,
  addtext2, generator_rand). Re-run `run_od.py` before trusting it.
- **Crash:** `alist.Insert()` panics the VM thread and takes the server down (quick fix 25).

## Open questions

- Does `M += N` change the matrix in place, so that aliases see it? (Vectors are values; that was probed.)
- vector `/` with a zero denominator and a nonzero numerator: inf, 0, or an error?
- Does dd.exe start each frame with the cache set to src? That decides how safe it is to make a null-cache
  field read an error, given `field_target`'s fallback to src.
- `AL |= list("k"=v)`: overwrite or keep an existing key's value? Not probed.
- What does `list.Find(x, Start)` do with a negative Start? (`Find(2,-2)` gave 0.) Does list `~=` use
  ValuesEquiv (is `list(null) ~= list(0)` true?)?
- Exact error text and opcode for `for (L[1], L[2] in X)`: "bad index" in the test, "cannot write to
  indexed value" in a try.
- `turn()` on numbers that are not directions (`turn(0,90)` = 6, `turn(3,90)` = 2, `turn(16,90)` = 1):
  needs a full table probe.
- regex: does a global Replace set `next`?
- issaved: which var-list flag bits mean tmp, const and global?
- Initializer order: does dd.exe re-apply a subtype's constant overrides after each ancestor initializer,
  or skip ancestor writes to overridden vars?
- The exact recursion depth, and whether a spawned or resumed proc counts from a fresh base.
  `world.loop_checks = x` raises `Cannot write to world.loop_checks.` in dd.exe, but rustyond accepts it.
- Noticed outside the tests: `Replace(text, datum, proc)` gives "foo" in dd.exe and "f/datum/datum" in
  rustyond.
