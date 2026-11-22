# Audit: global built-in procs for text, numbers, lists and data

Scope: the text, number, list, JSON, regex, colour and random built-ins (opcode handlers in
`src/runtime/execute.rs`, helpers in `builtins.rs`, `dispatch.rs` (`replace_text_impl`),
`text.rs`, `regex.rs`, `pure.rs`, `colors.rs`, `lists.rs`). Read: DM reference entries
(`tools/scripts/dmref.py`) for every proc below, byond-re `interp/OPCODES.md` (opcode
semantics; the helper bodies themselves are not in the annotated set), byond-re `notes/`
(text-span, text2num-radix, values-procs, math-sign-fmod-trig-sha1, color-gradient-rgb), the
probes under `tests/probes_diff/` with their last `results.tsv` (all PASS apart from
ORACLE_ERR/DRIVER rows), and /tg/station usage counts (regex scan of `../tgstation/code`).
Line numbers are at `41eaf7d`.

## Gap table

| item | DD behaviour (own words, short) | rustyond now (file:line) | status | impact | size |
|---|---|---|---|---|---|
| `arctan(x)` (0x145) | Result in degrees; a vector argument gives the angle of the vector in degrees (0 when both parts are below 1e-10); any other type is 0 | `x.atan()` in radians (execute.rs:1010) | wrong | TG (`get_angle`, `get_pixel_angle`, beams, matrix decompose: 13 uses) | S |
| `arctan(x, y)` (0x146) | atan2 of the pair in degrees, 0 when both are below 1e-10 in magnitude | `y.atan2(x)` in radians (execute.rs:1014) | wrong | TG (`matrices.dm:35`) | S |
| legacy `tan()` (0x144) | x converted to radians, then tan | `x.tan()` on the raw degrees (execute.rs:1006); 516 code uses 0x184, which is right | wrong | rare (pre-516 DMBs) | S |
| `text2num(T)` (0x76) | C `strtod` on the leading part: `"12abc"` is 12, `" 5"` is 5, trailing text ignored | whole string after `trim()` must parse as f64, else null (execute.rs:2421) | wrong | TG (hundreds of uses: params, config, screen_loc pieces) | S |
| `num2text(N)` (0x77) | 6 significant digits, `%g` style (`num2text(1234567)` is `1.23457e+06`, 1/3 is `0.333333`) | Rust `{}` shortest round-trip, integers printed in full below 1e15 (execute.rs:2431) | wrong | TG (75 uses) | S |
| `num2text(N, Digits, Radix)` (0x159) | Digits is a minimum width, left-padded with zeroes; integer part only, 32-bit range | Digits ignored (`let _ = digits`) (execute.rs:1058) | wrong | TG (`icon_ref_map.dm:14` builds `[0xc%06x]` refs) | S |
| `log(x)` (0x31) | x <= 0 is the runtime error `log(%g) is not computable` | returns `ln(x)` (-inf / NaN), no error (execute.rs:3707) | wrong | SS13 | S |
| `log(base, x)` (0x32) | x <= 0, base <= 0 or base == 1 is the error `log(%g,%g) is not computable` | x <= 0 not checked; bad base gives NaN, no error (execute.rs:3713) | wrong | SS13 | S |
| `round(A, 0)` (0x44) | B == 0 is `Division by zero` | returns A unchanged; also returns A for an infinite B (execute.rs:3333) | wrong | rare | S |
| `round`/`floor`/`ceil`/`trunc`/`fract` on vector or pixloc | Applied per component, giving a new value of the same type (round(A,B) takes a vector B too) | numbers only (execute.rs:3326, 1551, 2257) | missing | rare | M |
| `clamp(List, lo, hi)` | Clamps every element of the list in place and returns the list; also takes text, pixloc and vector | numbers only; a list is read as 0 (execute.rs:1540) | missing | SS13 | S (list) / M (vector) |
| `lerp(A, B, f)` | Numbers, vectors, pixlocs/turfs and matrices (matrix uses the Interpolate rules) | numbers only (execute.rs:2264) | partial | rare (TG's one use is numeric) | M |
| `splittext` Start/End | Byte positions in the text where splitting looks (negative counts from the end; they do not trim) | treated as indices into the list of parts (execute.rs:3229) | wrong | TG (29 calls pass Start/End) | M |
| `splittext(..., include_delimiters)` | Delimiters (or, with a regex, the whole match then its groups) are kept as items | argument popped and ignored (execute.rs:3212) | missing | TG (`mob_helpers.dm:571` indexes `[3]` of an include_delimiters split) | M |
| `splittext(T, regex)` | Splits on regex matches; capture groups go into the list, unmatched groups as null | a regex delimiter is read as "" and the text is split into characters (execute.rs:3218) | wrong | SS13 | M |
| `splittext_char` | Start/End in characters | same handler as bytes; Start/End not used as positions at all (execute.rs:3211) | wrong | TG (3 uses, defaults only) | M |
| `nonspantext` / `nonspantext_char` (0x135/0x156) | Count of leading characters from Start that are not in Needles; Start rules as spantext | no handler: `unimplemented opcode` runtime error (execute.rs:4236) | missing | rare | S |
| `text2ascii_char` (0x14c) | Code point at a character position | no handler: `unimplemented opcode` (execute.rs:4236) | missing | rare | S |
| `length_char(x)` on non-text (0x14d) | Non-strings go through the generic length (a list gives its len) | reads `string_of(v.data)` for any value (execute.rs:1033) | wrong | rare | S |
| `copytext_char` on non-text (0x14e) | Value converted to a string reference first | `string_of(tv.data)` on the raw data word (execute.rs:1042) | unverified | rare | S |
| findtext family negative Start/End | Negative counts back from the end (`findtext("Banana","na",-3)` searches "ana") | `<= 1` means 1 and `<= 0` means the end (execute.rs:3509, 3550); already in Known gaps | wrong | TG (`twohanded.dm:320`) | S |
| `list.Find(Elem, Start, End)` | Searches Start up to End (0 = end of list) | End ignored (builtins.rs:1100) | partial | SS13 | S |
| `list.Join(Glue, Start, End)` | Same as `jointext(L, Glue, Start, End)` | Start/End ignored; a non-text Glue is read as a raw string id (builtins.rs:1030) | partial | SS13 | S |
| `jointext` on an alist | Joins the keys | reads `f.dmlists` directly instead of `lists.rs` (execute.rs:3258) | unverified | rare | S |
| weighted `pick(P; a, ...)` (PickProb 0xb1) | Each value weighted by P relative to 100 | no handler: `unimplemented opcode 0xb1` | missing | TG (12 weighted picks, e.g. `effects_explosion.dm:20`, `fantasy/_fantasy.dm:64`) | M |
| `rand(H)` one argument (0x22) | int(rand * (H+1)): 0 through H | `1 + int(r * H)`: 1 through H; 0 for H <= 0 (execute.rs:3459) | wrong | TG (14 uses, e.g. `rand(100)`, `rand(10)`) | S |
| `rand(L, H)` with H < L (0x23) | L + int(rand * (H+1-L)), so the range is (H..L] | range clamped to 1, always L (execute.rs:1136) | wrong | rare | S |
| `rand()` on a generator (0x22) | A /generator (or datum) argument generates from that object | `generator_rand` draws from a generator value or a /generator datum's `_binobj` (probe `generator` T28) | done | rare | - |
| RNG / `rand_seed` | Mersenne Twister (`MTRand`) seeded by rand_seed | xorshift64 plus an LCG for PickSwitch (builtins.rs:452, execute.rs:705, 1515); same seed gives different sequences | wrong | rare | M |
| `json_encode` NaN / infinity | `{"__number__":"NaN"}` / `"Infinity"` / `"-Infinity"` objects | NaN is `null`, infinity prints `inf` (invalid JSON) (builtins.rs:1205) | wrong | SS13 | S |
| `json_encode` float precision | 6 significant figures (Known gaps) | shortest round-trip `{}` (builtins.rs:1210) | wrong | TG | S once pinned (probe) |
| `json_encode` self-reference | A list that contains itself prints `null` at the nested point | recursion stops only at depth 64 (builtins.rs:1214) | wrong | rare | S |
| `json_encode(matrix)` | A JSON array of the matrix numbers | the datum's text | missing | rare | S |
| `json_encode(v, flags)` (0x167) | JSON_PRETTY_PRINT is a bit flag | pretty only when flags is exactly 1 or 3 (execute.rs:3898) | partial | TG (9 uses with a flag) | S |
| `json_decode` leniency | Comments allowed by default; NaN/Infinity, unquoted keys and non-string keys accepted; a number key becomes text; `{"__number__":...}` decoded | strict `serde_json` (execute.rs:946) | partial | SS13 | M |
| `json_decode(text, flags)` (0x168) | JSON_STRICT / JSON_ALLOW_COMMENTS | no handler: `unimplemented opcode` | missing | rare | M |
| `json_decode` on non-text | Value converted to a string first | raw data word read as a string id (execute.rs:946) | unverified | rare | S |
| regex replacement proc | `R.Replace(T, /proc/p)` / `replacetext(T, R, /proc/p)` call the proc with the match and groups and use its return value | the proc is rendered to its path text and inserted (regex.rs:233) | missing | TG (`say.dm:299` emphasis on every say, `chat_filter.dm:91`, exodrone, wiremod format) | M |
| regex replacement `$&`, `` $` ``, `$'` | Whole match, text before, text after | only `$0`-`$9` and `$$` (regex.rs:324) | partial | rare | S |
| `/regex` vars `text`, `flags` | `text` holds the searched text (or the result of a non-global Replace); `flags` the flags | never set (regex.rs:21) | missing | rare | S |
| regex Replace state | Non-global Replace sets `index`/`next`; global Replace starts at `next` | state untouched (regex.rs:261 comment says checked; reference disagrees) | unverified | rare | S |
| regex dialect | BYOND's own engine | `fancy-regex` with `\l`/`\L` translated (regex.rs:268); other escapes and edge syntax unchecked | unverified | TG | L |
| `html_encode` | Escapes `<`, `>`, `&`, quotes; leaves `&` inside URLs alone; strips `\red`-style macros | escapes everywhere, URLs included; macros kept (execute.rs:1675) | partial | TG (chat with links) | M |
| `uppertext`/`lowertext` beyond ASCII | helper not decompiled; behaviour on non-ASCII unknown | Rust Unicode case mapping (`ß` becomes `SS`) (execute.rs:2406, 2417) | unverified | TG | S once pinned |
| `cmptext`/`sorttext` case folding | case-insensitive compare helper, ASCII or not unknown | Unicode `to_lowercase` (execute.rs:3672, 3683) | unverified | TG (27 sorttext uses) | S once pinned |
| `trimtext` | Trims all Unicode whitespace | `str::trim` (White_Space property) (execute.rs:1102) | unverified | TG (4 uses) | - |
| `ckey(x)`/`ckeyEx(x)` on non-text | Value converted to a string reference first | null (execute.rs:1651, 1660) | unverified | rare | S |
| bitwise `~x` (0x81) | Result masked to 24 bits (`~0` is 16777215) | full 32-bit `!a` (`~0` is -1) (execute.rs:2718) | wrong | rare (only visible when printed/compared) | S |
| bitwise `<<` (0x82) | Result masked to 24 bits | 32-bit (execute.rs:2733) | wrong | rare | S |
| bitwise `>>` (0x83) | Unsigned 32-bit shift, no mask | signed `i32 >>` (execute.rs:2748) | wrong | rare | S |
| `&`, `|`, `^` on large numbers | float to unsigned int | float to `i32` (saturates above 2^31) (execute.rs:2703) | wrong | rare | S |
| `a <=> b` (0x17d) | -1/0/1; null is 0; numbers by sign of a-b; text compared; overloads honoured; else `type mismatch: cannot compare` | no handler | missing | rare | M |
| `noise_hash()` (0x172), `ispointer()` (0x166) | hash of the arguments; tag test | no handlers | missing | rare | M / S |
| one-argument `ispath(x)` (0xf5) | true for ten path tags, including the /list, built-in-type and vector type paths | `/list` path (tag 0x28 here), built-in type paths (0x24) and the vector path excluded (execute.rs:3124) | partial | rare | M (rustyond shares tag 0x28 between list values and the /list path) |
| `arcsin`/`arccos` out of range | libm asin/acos (NaN outside -1..1), times 57.29578 | 0 outside the domain; exact `to_degrees` (execute.rs:2249) | unverified | TG (7 uses) | S once pinned |
| `values_sum` | Same walk as values_product | reads `f.assoc` directly, unlike 0x189 which uses `pure::values_fold` (execute.rs:2602) | unverified | TG (`values_` 35 uses) | S |
| `format_sigfigs` carry | `%g`: 999999.7 at 6 digits is `1e+06` | exponent taken before rounding, so it prints `1000000` (execute.rs:5259) | wrong | rare | S |
| `num2text(N, d, radix)` negatives | unspecified (32-bit integer) | `-` prefix | unverified | rare | - |
| `roll("d6")`, spaces, `D` | parser FUN_1015b280 not decompiled | empty count is 0 dice (sum 0) (execute.rs:5158) | unverified | TG (`dice.dm`) | S once pinned |
| `min`/`max` mixed types | comparator helpers not decompiled | text vs number compared through `as_f32` (execute.rs:4847) | unverified | TG | - |
| `typesof("text path")` | not pinned | only `"/x/proc"` / `"/x/verb"` text is handled; other text gives nothing (execute.rs:2821) | unverified | rare | - |
| Known gap "numeric HTML entities decode as Windows-1252" | ANSI code page of the machine | `text.rs:200` now converts through code page 0 (system ANSI) | stale entry in RUNTIME-STATUS | - | - |

Checked OK (verified by passing probes or matching the reference/OPCODES exactly): 46 —
findtext/findtextEx/findlasttext/findtext_char basics and regex needles, replacetext/Ex/_char
(including negative bounds and empty needle), splicetext/_char, spantext/_char, copytext and
negative copytext bounds, length (text, number, file), text2num with radix, num2text sigfigs,
html_decode named/numeric entities, url_encode both formats, url_decode, list2params, md5, sha1,
ckey, ckeyEx, ascii2text, text2ascii, uppertext/lowertext on non-text, text2path, istext, isnum,
isnull, islist, isfile, isinf, isnan, sign, abs, sqrt (negative error text), sin/cos/tan (0x182-
0x184), floor, ceil, round(x)/round(x,n), %% (float mod), values_product/dot/cut_*, rgb (all
forms), rgb2num, gradient, list Add/Remove/RemoveAll/Copy/Cut/Insert/Swap/Splice bounds and
errors, pick(L) and its empty-list error, min/max of lists and empty args, jointext null error,
typesof, list()/alist() constructors, json_encode list/assoc shapes, json_decode error prefix,
regex Find/group/next.

## Quick fixes (S rows)

1. `execute.rs` op 0x145 — push `x.atan().to_degrees()` for a number; for `VEC_TAG` push
   `atan2(y, x)` in degrees (0 when both |x|,|y| < 1e-10); any other tag 0. Evidence:
   OPCODES.md 0x145 (high).
2. `execute.rs` op 0x146 — push `y.atan2(x).to_degrees()`, or 0 when |x| and |y| are both
   < 1e-10. Evidence: OPCODES.md 0x146 (high); stack order already right.
3. `execute.rs` op 0x144 — `(f64::from(x).to_radians().tan()) as f32`. Evidence: OPCODES.md
   0x144 (high).
4. `execute.rs` op 0x76 — replace the `trim().parse::<f64>()` arm with
   `super::pure::text2num_radix(&self.string_of(v.data), 10).map_or_else(Val::null, Val::num)`.
   Evidence: DM ref text2num ("non-numeric text following the initial portion will be
   ignored"); OPCODES 0x76 (base-10 helper); pure.rs already mirrors strtod.
5. `execute.rs` op 0x77 — use `format_sigfigs(n, 6.0)` for numbers (keep 0x56's non-number
   rule). Evidence: OPCODES 0x77 "6 significant digits (FUN_10181d80 with digits=6)" — the
   same helper as 0x56.
6. `execute.rs` op 0x159 — after building the digit string, left-pad the digits (after any
   sign) with `'0'` to `digits` characters. Evidence: DM ref num2text ("Digits represents the
   minimum number of digits ... left-padded with zeroes"); TG `icon_ref_map.dm:14`.
7. `execute.rs` op 0x31 — `if !(x > 0.0) { return Err(format!("log({}) is not computable",
   format_sigfigs(x, 6.0))) }`. Evidence: OPCODES 0x31 (high). The `%g` rendering of the
   number in the message wants one probe line.
8. `execute.rs` op 0x32 — error `log({base},{x}) is not computable` when `x <= 0`,
   `base <= 0` or `base == 1`. Evidence: OPCODES 0x32 (high).
9. `execute.rs` op 0x44 — `if n == 0.0 { return Err("Division by zero".into()) }`; drop the
   `!n.is_finite()` shortcut (let the formula run). Evidence: OPCODES 0x44.
10. `execute.rs` op 0x14a — if `val.tag == 0x28`, walk `f.lists().items(id)`, replace each
    element with the clamped number (`as_f32` as now), and push the same list. Evidence:
    DM ref clamp list form; OPCODES 0x14a ("every element is clamped in place and the list
    stays on the stack").
11. `execute.rs` new arm `0x135 | 0x156` — same stack shape as 0x134/0x155; add
    `pure::nonspantext`/`nonspantext_char` that reuse `span_start` and count characters not
    in Needles (same byte/char rules as spantext, `notes/text-span.md`). Evidence: OPCODES
    0x135 ("same shape as SPAN_TEXT"); DM ref nonspantext example (`"apples, oranges", ", "`
    is 6).
12. `execute.rs` new arm `0x14c` — like 0xdb but the position counts characters
    (`text.chars().nth(...)`, negative from the end). Evidence: OPCODES 0x14c; DM ref
    text2ascii.
13. `execute.rs` op 0x14d — for a non-text value fall through to the 0x6d length logic
    (list len, file size, else 0). Evidence: OPCODES 0x14d ("non-strings go through the
    generic length helper").
14. `execute.rs` op 0x14e — read the text as `if tv.tag == 0x06 { string_of } else {
    String::new() }` (matching the verified 0x6e fallback `copytext_num` = ""). Evidence:
    fallbacks probe for 0x6e; OPCODES 0x14e.
15. `execute.rs` op 0x6f..0x154 (findtext family) — resolve Start/End like
    `replace_text_impl::position`: negative is `len + 1 + p`, clamped to `1..=len+1`; keep
    End 0 (and findlasttext's End 1 default) as "end of text". Evidence: DM ref findtext
    ("findtext("Banana", "na", -3) ... only searches the final "ana""); Known gaps.
16. `builtins.rs` `list_method` "Find" — honour `argv[2]` as an exclusive End (0 = len+1).
    Evidence: DM ref /list/proc/Find.
17. `builtins.rs` `list_method` "Join" — share the 0x137 path: glue text only when tag 0x06
    else "", Start/End from `argv[1..]`. Evidence: DM ref Join ("exactly the same as calling
    jointext(List,Glue,Start,End)").
18. `execute.rs` op 0x137 — take items from `f.lists().items(list.data)` (keys of an alist)
    instead of `f.dmlists`. Evidence: AGENTS.md (`lists.rs` owns list storage).
19. `execute.rs` op 0x22 — numeric n: `(r * (hi + 1) as f32) as i64` with no `1 +` and no
    `hi <= 0` shortcut. Evidence: OPCODES 0x22 ("int(rand*(n+1)) for numeric n", medium);
    confirm with a probe (`rand(0)` always 0, `rand(1)` hits 0) before landing.
20. `execute.rs` op 0x23 — `lo + (r * (hi + 1 - lo) as f32) as i64`, no `max(1)`. Evidence:
    OPCODES 0x23 (medium).
21. `builtins.rs` `json_node` 0x2A — NaN `{"__number__":"NaN"}`, +inf
    `{"__number__":"Infinity"}`, -inf `{"__number__":"-Infinity"}`. Evidence: DM ref
    json_encode ("encoded as object literals in a form like {"__number__":"NaN"}"). Exact
    spelling of the infinity strings wants one probe line.
22. `builtins.rs` `json_node` — keep a stack of list ids being encoded; a list already on it
    encodes as `null`. Evidence: DM ref json_encode ("a reference to itself will cause the
    nested version to print a null value").
23. `builtins.rs` `json_node` — `if let Some(m) = self.matrix_components(f, *v)` emit a JSON
    array of the six numbers (DD order a,b,c,d,e,f wants a probe line). Evidence: DM ref
    json_encode ("a simple list or a matrix ... formatted as a JSON array").
24. `execute.rs` op 0x167 — pretty when `(flags as u32) & 1 != 0`. Evidence: DM ref
    JSON_PRETTY_PRINT is a flag; OPCODES 0x167.
25. `execute.rs` op 0x139 — read the text through `render_val` (string conversion) instead
    of `string_of(v.data)`. Evidence: OPCODES 0x139 ("converts the top value to a string").
26. `regex.rs` `expand` — add `$&` (whole match), `` $` `` (text before the match) and `$'`
    (text after); needs the haystack passed in. Evidence: DM ref /regex/proc/Replace table.
27. `regex.rs` `regex_find` / `regex_new` — set `text` to the searched text after a global
    Find and `flags` to the flags text at creation (add both to `RegexStore::fields`).
    Evidence: DM ref /regex/var/text, /regex/var/flags.
28. `execute.rs` op 0x81 — push `((!a) & 0xFF_FFFF) as f32`. Evidence: OPCODES 0x81 (masked
    with the 24-bit constant).
29. `execute.rs` op 0x82 — push `((a << (b & 31)) & 0xFF_FFFF) as f32`. Evidence: OPCODES
    0x82 (high).
30. `execute.rs` op 0x83 — `((a as u32) >> (b & 31)) as f32` with `a` taken as
    `av.as_f32() as i64 as u32`. Evidence: OPCODES 0x83 (high, "(uint)a >> (b&31) with no
    24-bit mask"). Apply the same to the AugRShift arm (execute.rs:3448) and the 24-bit
    mask to AugLShift (3447).
31. `execute.rs` op 0x7e/0x7f/0x80 — convert with `as_f32() as i64 as u32` before the
    operation. Evidence: OPCODES 0x7e-0x80 ("float->uint").
32. `execute.rs` op 0x188 — replace the hand loop with
    `super::pure::values_fold(&f.lists(), list, false)`, as 0x189 does. Evidence: OPCODES
    0x188/0x189 use one walk with different folds; AGENTS.md list-storage rule.
33. `execute.rs` `format_sigfigs` — format with `{:.*e}` first and take the exponent from
    that string (after rounding) to choose fixed vs exponent notation. Evidence: `%g` rule
    (C standard), used by FUN_10181d80 per OPCODES 0x56/0x77.
34. `docs/RUNTIME-STATUS.md` — drop or reword the "Numeric HTML entities decode as
    Windows-1252" Known gap: `text.rs:200` already uses the system ANSI code page. Evidence:
    `ansi_character` calls `MultiByteToWideChar(0, ...)`.

## Open questions (need a dd.exe probe)

- How dm.exe compiles weighted `pick(P; v, ...)`: PickProb (0xb1) pops the weights, but the
  jump that selects the value is not in its handler. A probe that disassembles a weighted
  pick (and its result distribution with a fixed `rand_seed`) settles the implementation.
- `rand(H)` single-argument range (0..H vs 1..H) and `rand(5, 1)`.
- `uppertext`/`lowertext`/`cmptext`/`sorttext` on non-ASCII text (`"ß"`, Cyrillic, `"é"`).
- `arcsin(2)` / `arccos(-2)`: NaN or 0.
- `json_encode` of 1234567, 0.1, 1/3, 1e20, -0 (the precision rule), of NaN/inf, and of a
  matrix; `json_decode` of `{a:1}`, `{1:2}`, `[NaN]`, `// comment`, `{"__number__":"NaN"}`.
- `html_encode("a&b http://x.com/?a=1&b=2 'q' \"d\"")` (URL skipping, quote escapes).
- `num2text(-255, 4, 16)` and `num2text(2**33, 1, 16)`.
- `splittext("a,b,c", ",", 3)`, `splittext("a,b", ",", 1, 0, TRUE)`, `splittext("a1b2c", regex("(\\d)"))`.
- `R.Replace("ab", ...)` on a non-global regex: `index`, `next`, `text` afterwards.
- `roll("d6")`, `roll("2D6")`, `roll(" 2d6 ")`.
- `ckey(5)`, `ckey(null)`, `json_decode(5)`.
- `min("a", 5)`, `max(null, -1)`, `min(1, "x", 0)`.
- `typesof("/obj/item")` with a text path.
- `log(0)` message text (`%g` of the number).
