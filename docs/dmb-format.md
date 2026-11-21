# The 516 .dmb format

What a compiled BYOND world file (`.dmb`) contains and how rustyond reads it. The parser is
`src/binary.rs` (header, grid, string primitives), `src/format/layout.rs` (classes, section
walk, world block) and `src/format/tables.rs` (section discovery for files whose early
tables can't be walked). Bytecode is described in `dmasm-spec.md`.

Evidence: controlled compiles with `dm.exe` 516, byte-diffs of two dmbs that differ by one DM
construct, the real `tgstation.dmb`, and the community docs at `20kdc/byond-data-docs`
(structure only; every offset below was re-checked against real files). Two file shapes
matter and are called **profiles** here:

| profile | where it comes from | header | ids |
|---|---|---|---|
| large 516 | `tgstation.dmb`-sized games | `516 516 516`, flags bit 30 set | u32 |
| narrow 516 | small worlds compiled by `dm.exe` 516 | `516 514 468`, flags `0x340` | u16 |

All integers are little-endian. An **id** is a table index: u16 when the header's large flag
is clear, u32 when set. The null id is `0xFFFF` (`0xFFFF` also in large files; the parser
treats both `0xFFFF` and `0xFFFFFFFF` as none where it matters).

```
.dmb := header grid total_string_bytes classes mobtypes strings string_hash
        lists procs vars sb7 instances map_additional world_block cache_files
```

Parsing is strictly sequential: each section's end is the next one's start; the cache-file
table ends at EOF.

## Header

```
[ '#'-prefixed lines ]*             optional; the header parser skips them
"world bin v<GEN>\n"                e.g. "world bin v516"
"min compatibility v<LHS>[ <RHS>]\n"   RHS defaults to LHS when absent
u32 flags
```

- `base` = file offset of the `w` in `world bin` (0 for plain files). String decryption keys
  are relative to it.
- flags bit 30 (`0x40000000`): large ids. Bit 31 (`0x80000000`): one extra u32 follows the
  flags. Bit `0x200` is set when the world never sets `view` (see World block).
  `tgstation.dmb` has `0x61E6050D`; small probes `0x340` (`0x140` when `view` is set).
- DD refuses GEN < 222 ("world out of date") and LHS > 516 ("server is out of date"). A file
  whose line ends were turned into CRLF (`\r` after the GEN digits) is converted by DD;
  rustyond reports it instead (`try_parse_header`).
- The grid starts two lines after `base`, so leading `#` lines are skipped there too.

## Grid

Right after the flags (and the optional extra u32):

```
u16 width, u16 height, u16 z_levels
runs, until the dup counts sum to width*height*z_levels:
    id turf_instance, id area_instance, id extra, u8 dup
u32 total_string_bytes
```

- Cells are ordered x fastest, then y, then z (index `(x-1) + (y-1)*w + (z-1)*w*h`); runs
  cover consecutive cells.
- `turf_instance` / `area_instance` are **instance-table indices**, not class ids (see
  Instances). `extra` is `0xFFFF` in files seen so far; extra objects are in the
  map-additional block.
- `total_string_bytes` equals `sum(len + 1)` over the string table (tgstation: 11,637,348).
  The discovery code uses it to validate a candidate string table.
- A run with dup 0 covers no cells. A run that overflows the map, or reaching EOF before the
  map is covered, is "corrupt map data in world file" in DD; rustyond's grid walk then fails.

## Classes

```
id class_count
class_count * class entry
```

The entry shape depends on the profile. Both give the parser the same fields: name, parent,
objName, icon, iconState, dir, atom flags word, layer, and the list ids for the class's var
table, initialized vars, initializer, overrides and own-variable defaults.

DD gates the optional class fields on a **class compat** version: RHS for files whose GEN is
494..514, LHS otherwise. In DD's order an entry is: ids name, parent, objName, desc, icon,
iconState; u8 dir; u8 special type (GEN >= 307; `0x0F` then a u32); id text; compat >= 494:
id maptext and two u16, plus two more u16 at compat >= 508; id suffix; flags (u32 at
GEN >= 306, else u8) and a second u32 at compat >= 514; ids verbs, procs, initializer,
initialized vars, var table, and one more id at compat >= 514; f32 layer (GEN >= 267);
compat >= 500: u8 flag, then 6 f32 when set (transform); compat >= 509: u8 flag, then 20 f32
when set (colour matrix); id var overrides (GEN >= 306). rustyond reads every file this way
(`parse_class_generic` in `src/format/layout.rs`); the two 516 profiles below are the byte
maps that order gives at compat >= 514. A GEN 515 world, or a GEN 514 world with RHS 514,
has the same entries; a GEN 514 world with RHS 468 has neither maptext nor transform,
colour, high flags or extra id. `tools/scripts/dmb_rewrite.py` rewrites a world to any of
these shapes and `tools/scripts/dmb_versions.py` runs the probe suite on dd.exe and
rustyond with them.

### Large 516 profile

A large-id file with class compat >= 514. A fixed **88-byte** entry
(`0x58`), longer by:

- `+4` when `dmSpecialType` (byte `+0x19`) is `0x0F` (call that `shift`; every offset from
  `+0x1A` on moves by `shift`),
- `+24` when the transform flag byte at `+0x52+shift` is non-zero (six floats follow it),
- `+80` when the colour-matrix flag byte is non-zero. That byte follows the transform floats,
  so it is at `+0x53+shift` only without a transform.

Entry sizes on tgstation: 88 x 46,160, 112 x 78, 92 x 13, 168 x 1; the walk lands exactly on
the mobtype count. Fields the parser reads:

| offset (add `shift` from `+0x1A` on) | type | field |
|---|---|---|
| `+0x00` | u32 | name (string id) |
| `+0x04` | u32 | parent (class id) |
| `+0x08` | u32 | objName (string id) |
| `+0x0C` | u32 | description |
| `+0x10` | u32 | icon (a resource id; it does not index the string table, so don't decode it as a string) |
| `+0x14` | u32 | iconState (string id) |
| `+0x18` | u8 | dir |
| `+0x19` | u8 | dmSpecialType (`0x0F` inserts 4 bytes) |
| `+0x2E` | u32 | appearance word (high bits `appearance_flags`, low bits animation/mouse); its low byte is the atom flags: `0x01` opacity, `0x02` density |
| `+0x3E` | u32 | generated initializer proc id |
| `+0x42` | u32 | **overrides** list id |
| `+0x46` | u32 | **var_list** (own-variable defaults) list id |
| `+0x4E` | f32 | layer |
| `+0x52` / `+0x53` | u8 / u8 | transform / colour-matrix present flags (without a transform) |
| last 4 bytes (`+0x54` without either block) | u32 | var overrides, read as the class-local var table (usually `0xFFFF` on tgstation) |

(`initialized_vars` is read from the same `+0x42` word as `overrides`.)

### Narrow 516 profile

A narrow file with class compat >= 514. A
**56-byte** entry, plus 4 when `dmSpecialType == 0x0F` (again `shift`), 24 when the transform
byte at `+0x34+shift` is set and 80 when the colour-matrix byte after it is set:

| offset | type | field |
|---|---|---|
| `+0x00`, `+0x02`, `+0x04` | u16 | name, parent, objName |
| `+0x06` | u16 | description |
| `+0x08`, `+0x0A` | u16 | icon (resource id), iconState (string id) |
| `+0x0C` | u8 | dir |
| `+0x0D` | u8 | dmSpecialType |
| `+0x1C+shift` | u32 | atom flags word (`& 0xFF`: opacity/density) |
| `+0x24+shift` | u16 | verbs id array (not read) |
| `+0x26+shift` | u16 | procs id array (not read) |
| `+0x28+shift` | u16 | **initializer**: a generated proc id, not a var table. Its code builds list-valued defaults and must run before `New()` |
| `+0x2A+shift` | u16 | **overrides** list id |
| `+0x2C+shift` | u16 | **var_list** (own-variable defaults) list id |
| `+0x30+shift` | f32 | layer (`/turf` 2.0, `/area` 1.0, `/datum` 0.0) |
| `+0x34+shift` / `+0x35+shift` | u8 / u8 | transform / colour-matrix flags (the second follows the transform floats) |
| last 2 bytes (`+0x36+shift` without either block) | u16 | wire_defaults (DD's var overrides): a second defaults list (e.g. `glide_size`) that the network layer sends but object initialisation must not apply |

`+0x0E` is text and `+0x1A` suffix (applied like the name); maptext (`+0x10..+0x19`), the
high flags word (`+0x20`) and the extra id (`+0x2E`) are read past. Narrow records keep
`var_table` at 0xFFFF and `initialized_vars` equal to `overrides`.

### Resolving a class's initial variables

Walk the class chain root to leaf; for each class apply its `var_list` pairs, then its
`overrides`, so a child wins:

- `var_list`: pairs `(varsTableIndex, flag)` with flag 0 or 1; the value comes from the vars
  table entry (`/obj/five` in a probe has `[67,0, 68,0, 69,0, 70,0, 71,0]`; tgstation's
  `/datum/controller/subsystem/ticker` has `[1429,0, 1430,0, ...]`).
- `overrides`: `u32 varId` followed by DM value words (see Value words), repeated:
  `[51369, 0x20, 2113,  2540, 0x3E, 9491,  6690, 0x2A, 0x3F80, 0]` is
  `abstract_type = /datum/config_entry/keyed_list`, `x = <typepath>`, `cooldown = 1.0`.
  Most tgstation classes have one (37,283 of 46,252).

## Mob types

```
id count
count * { id class, id key, u8 sight_flags
           [if sight_flags & 0x80: u32 sight_flags_ex, u8 see_in_dark, u8 see_invisible] }
```

For an extended entry the effective `sight` is `sight_flags_ex & ~0x80`: the u32 repeats the
marker byte (`0xBC` there is stock's `0x3C`) and carries the bits above it (`SEE_PIXELS`
makes `0x184` with `SEE_MOBS`). The `0x80` bit only marks that the extra fields are present.
Without it DD uses see_in_dark 2 and bit 1 of the byte as see_invisible (rustyond keeps no
vision for those). BYOND keeps `sight`, `see_in_dark` and `see_invisible` here rather than in
any class var list.
tgstation has 696 entries. A mob instance's `value` (see Instances) indexes this table.

## Strings

```
id string_count
string_count * entry
[u32 string_hash]      GEN >= 468: NQCRC over the strings, skipped by the parser
```

Entry:

```
u16 raw_len        len = raw_len ^ ((position_of_raw_len - base) & 0xFFFF)
                   len == 0xFFFF: add 0xFFFF and read another u16 (rare)
bytes[len]         no terminator; byte i is  b ^ key_i, key_0 = (data_pos - base) & 0xFF,
                   key_{i+1} = key_i + 9 (mod 256)   ("XORJUMP9")
```

- The count is an id, so it is u32 in large files and entries start 4 bytes after the
  section start.
- A string id indexes this table everywhere. Interpolated text (`"a [x]"`) stores `0xFF`
  marker bytes in the data (`0xFF 0x01..0x04` is `[]`), so keep strings as raw bytes, not
  UTF-8.
- NQCRC is MSB-first CRC-32 with polynomial `0xAF`:
  `hash = (hash << 8) ^ table[(hash >> 24) ^ byte]`.
- Checks: `sum(len + 1) == total_string_bytes`. tgstation: 351,695 strings, 11,637,348
  bytes.

## Lists

```
id list_count
list_count * { u16 length, length * id }
```

The one list container. It holds proc bytecode (u32 words, or ids widened to the id width),
proc arg and local lists, verb and proc tables, initializer lists, override and var lists.
Every proc's `code`, `locals` and `args` must be a valid list index (or `0xFFFF`); the
discovery code uses that as a check.

## Procs

```
id proc_count
proc_count * entry
```

```
[id unused]          present when GEN >= 224 or large
id name              string id of the full path, e.g. "/obj/foo/proc/bar"
id desc
id verb_category
u8 a, u8 b
u8 flags             bit 0x04 = waitfor (set: caller waits; cleared by `set waitfor = 0`)
[u32, u8]            only when flags >= 0x80
id code              list id: bytecode words
id locals            list id
id args              list id
```

- A proc whose `name` id is null (`0xFFFF`) is a compiler-generated initialiser; tgstation
  has 14,099 of them.
- `set waitfor = 0` was pinned by diffing two dmbs that differ only by that line: the flags
  byte changes from `0x04` to `0x00`. The runtime then schedules the proc as an independent
  task and returns to the caller at once.
- Bytecode is an array of u32 words; jump targets are absolute word offsets inside the proc.
  Variable and value operand encodings are in `dmasm-spec.md`.

## Vars

```
id var_count
var_count * { u8 type, u32 value, id name }
[u32 trailer]        when GEN >= 512 and LHS >= 512
```

- `type` is a value tag (below); `value` is its payload (f32 bits for numbers, string id for
  strings, class id for typepaths); `name` is a string id.
- A global is addressed by its vars-table index (`GetVar global[10]`).
- The trailer is a list id of pairs `(globalVarIndex, mode)` naming the global initialisers
  to run at boot (tgstation: a list of 3,239 pairs, 3,164 of mode 1 and 75 of mode 3).
- Classes refer to this table through `var_list` pairs.

## sb7

```
id count
count * id           proc ids
```

1 entry on tgstation. They are procs with null names holding constant initialisers
(list literals, `view(...)`), run during global initialisation.

## Instances

```
id instance_count
instance_count * { u8 type_tag, u32 value, id initializer }
```

The type tag is a value tag (`0x08` mob, `0x09` obj, `0x0A` turf, `0x0B` area, `0x3F` image,
...). `value` is the class id for typepath tags, except `0x08` where it indexes the mobtype
table. Grid turf/area ids are indices into this table.

## Map additional data

```
u32 count            (u32 whatever the id width)
count * { u16 delta, id instance }
```

`delta` is the distance from the previous entry's cell index (a running sum gives the cell
index, same ordering as the grid). The instance id names the extra object (an obj or mob
placed on that cell). tgstation: 7,364 entries.

## World block

Follows the map-additional data. DD reads it in a fixed order (`read_world_settings`); ids
have the file's id width, and small files gate fields on GEN:

```
id world.mob, id world.turf, id world.area, id world proc list,
id global initializer proc, id world.domain, id world.name
[id                          narrow, GEN < 368]
u32 tick_millis              0 is treated as 1 (tick_lag 0.01)
id client type
[id image type               narrow: GEN >= 308]
[u16, u16                    LHS >= 515]
u8, u8
[u16                         narrow: GEN > 414]
u8
id client.script             narrow: GEN > 229; 0xFFFF is none
u16 n, n * id                (GEN < 507: a single id)
u16 view                     GEN > 231
...ids and words             narrow: gated on GEN; large: 4 u32, u16, 5 u32
u16 icon width, u16 icon height, u16 map_format     LHS >= 455
```

- **view**: below `0x100` a radius (a square of `2r+1`), otherwise `width << 8 | height`
  (`"19x13"` is `0x130D`). Without the field the view is 11x11. When header flag `0x200` is set
  (the world never sets `view`) and the map is smaller than 22 on both axes, the view becomes
  the map size: a 10x4 map reads back `world.view == "10x4"`, a world with no map `0`.
- **icon size and map format**: absent for LHS < 455, which means 32x32 and `0x8000`. Bit 15 of
  `map_format` means non-native (tiled) icons; `0x8000` is how `TILED_ICON_MAP` appears.

On tgstation the block is 101 bytes (`0x33E2904..0x33E2969`).

## Cache-file table

```
id count             0 is legal
count * { u32 resource id, u8 kind }
```

It ends at EOF and orders the `.rsc` resources the DMB refers to. `Resources::open` scans back
from EOF for it; it accepts an empty table, and when exactly one candidate table names files
the `.rsc` lacks it prints DD's "Missing or invalid ... file (found/total resource files
found)" and those ids resolve to no resource. tgstation: 5,356 entries.

## Value words

Constants in override lists and proc bytecode are DM values:

```
0x00 null                   1 word
0x06 string                 tag, string id
0x2A number                 tag, hi16, lo16     (f32 bits = hi << 16 | lo; 1.0 is 0x3F80, 0)
0x08/0x09/0x0A/0x0B/0x20    mob/obj/turf/area/datum typepath: tag, class id
0x28 list                   tag, list id
0x27 file / resource        tag, string id
0x29 instance               runtime object reference
0x3E typepath with a u32 class id (class var defaults): tag, class id; the category comes
                            from the class path
0x3F image typepath
```

In the 2-word proc-bytecode form, word 0 holds the tag in bits 0..7 and data bits 16..23 in
bits 8..15; word 1 holds data bits 0..15. `GetTypePathStr` in BYOND switches only on
`0x08..0x0B`, which is why the other tags need class-path lookup.

The built-in `.type` is string id 37 and every object must expose it.

## How sections are located

`compute_layout` walks the sections from the end of the grid: classes, mobtypes, strings,
lists, procs, vars, sb7, instances, map-additional, world block. Where that can't be done
(narrow files whose mobtype entries aren't fully understood), `tables.rs` finds the
sections from the other end: it locates the string table by trial decryption (six
consecutive plausible entries, `sum(len + 1)` within 20% of `total_string_bytes`), then
searches the next 64 bytes for a list table whose chain lists, procs, vars, sb7, instances
validates (every proc list id in range, a small remainder). The `DM_DEBUG_LAYOUT=1` switch
prints every boundary found.

## Reference: tgstation.dmb

A 54,432,265-byte build: `world bin v516`, `min compatibility v516 516`, flags
`0x61E6050D`. Counts change with every tgstation revision; the structure doesn't.

```
grid           255 x 255 x 1 (65,025 cells)
total_string_bytes @0x7CC5 = 11,637,348
classes         46,252 @ 0x7CC9 (entries end 0x3E9FC1)
mobtypes           696 @ 0x3E9FC1
strings        351,695 @ 0x3EC88D (entries from 0x3EC891, NQCRC at 0xF5B8C4)
lists          163,936 @ 0xF5B8C8
procs           80,336 @ 0x30C37AC
vars            55,731 @ 0x33237EF
sb7                  1 @ 0x339DF42
instances       26,314 @ 0x339DF4A, ending 0x33D7C68
map additional   7,364 entries; the built map has 72,418 objects
world           mob index 678 (/mob/dead/new_player), tick_millis 50, view 15x15, icon size 32x32, map_format 2
cache files      5,356 @ 0x33E2969
```

## Checking this document

`python tools/scripts/dmb_check.py <game.dmb> [--exe target/release/byond-dmb.exe] [--class /obj/x]`
walks a large-id file with its own decoder (not the Rust parser), asserts the section
boundaries, string total, proc list ids, class fields and that the cache-file table ends at
EOF, and prints the numbers quoted in the reference section, the world block's included. Run it against a new tgstation build when changing
this document.

## Reproducing a finding

Compile two dmbs from the same `.dme` with one DM construct changed (`dm.exe`), XOR them,
and read the differing bytes against this layout; that is how the `waitfor` bit and the
narrow-profile override and var-list slots were pinned. Run probes under the console
`dd.exe -trusted -verbose` from the probe directory.
