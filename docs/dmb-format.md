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

DD gates the optional class fields on a **class compat** version: RHS for files whose GEN is
494..514, LHS otherwise. An entry is, in DD's order (`parse_class` in `src/format/layout.rs`
reads every profile this way):

| field | type | notes |
|---|---|---|
| name, parent, objName, desc, icon, iconState | 6 ids | `icon` is a resource id, not a string id |
| dir | u8 | |
| dmSpecialType | u8 | GEN >= 307; `0x0F` is followed by a u32 |
| text | id | the compiler writes the first letter of the class name when it isn't set (`/obj` has `"o"`) |
| maptext, maptext_width, maptext_height | id, i16, i16 | compat >= 494 |
| maptext_x, maptext_y | i16, i16 | compat >= 508 |
| suffix | id | |
| flags | u32 (u8 before GEN 306) | the flags word below |
| flags high word | u32 | compat >= 514 |
| verbs, procs | ids | |
| initializer | id | generated proc; its code builds list-valued defaults and runs before `New()` |
| initialized vars (**overrides**) | id | list: vars-table index + value, repeated |
| var table (**var_list**) | id | list: pairs `(varsTableIndex, flag)` |
| (unknown) | id | compat >= 514 |
| layer | f32 | GEN >= 267 |
| transform | u8, then 6 f32 when non-zero | compat >= 500; `a..f` |
| colour matrix | u8, then 20 f32 when non-zero | compat >= 509; the `color` list in list order |
| overriding vars (**builtin_overrides**) | id | GEN >= 306; list: string id + value, repeated |

Every class entry carries the full inherited value of these fields (a child of a class with
a transform has its own transform block), so only the leaf's entry is read for them.
Older files follow the same order with the gates in the notes column. A GEN 515 world, or
a GEN 514 world with RHS 514, has the 516 entries; a GEN 514 world with RHS 468 has neither
maptext nor transform, colour, high flags or extra id. `tools/scripts/dmb_rewrite.py`
rewrites a world to any of these shapes and `tools/scripts/dmb_versions.py` runs the probe
suite on dd.exe and rustyond with them; `cargo test` walks every local `.dmb` (probe builds,
`../tgstation`, `.corpora` GEN 495 worlds) and checks the walk ends on the cache table.

At GEN 516 with class compat 514 an entry is **56 bytes** with small ids and **88 bytes**
with large ids, plus 4 when `dmSpecialType` is `0x0F`, 24 with a transform and 80 with a
colour matrix. Large-id offsets: dir `+0x18`, text `+0x1A`, maptext `+0x1E`, maptext sizes
`+0x22`, suffix `+0x2A`, flags `+0x2E`/`+0x32`, initializer `+0x3E`, overrides `+0x42`,
var_list `+0x46`, layer `+0x4E`, transform byte `+0x52` (all after `+0x19` move by 4 with the
`0x0F` special type). Small-id: dir `+0x0C`, text `+0x0E`, flags `+0x1C`/`+0x20`,
initializer `+0x28`, overrides `+0x2A`, var_list `+0x2C`, layer `+0x30`, transform byte
`+0x34`. Entry sizes on tgstation: 88 x 46,160, 112 x 78, 92 x 13, 168 x 1; the walk lands
exactly on the mobtype count.

### The flags word

Found by compiling one override at a time (`DM_DUMP_CLASS`, `docs/DEBUGGING.md`) and checked
against dd.exe in probe `compiledbuiltins`. Bits of the 64-bit word (low u32, then the high
u32):

| bits | var | encoding |
|---|---|---|
| 0 | opacity | |
| 1 | density | |
| 2 | (visible) | set while `invisibility` is 0; the value itself is in the overriding vars |
| 3-5 | (luminosity) | `min(luminosity, 7)`; the value itself is in the overriding vars |
| 6-7 | gender | 0 neuter, 1 male, 2 female, 3 plural |
| 8 | mouse_drop_zone | |
| 12-13 | mouse_opacity | `(value - 1) & 3` |
| 14-15 | animate_movement | `(value - 1) & 3`, so `-1` and `3` both read 3 and `4` reads 0 |
| 10 | | set with `animate_movement = 0` |
| 18 | (override) | set with `override = 1`; the value is in the overriding vars |
| 21- | appearance_flags | `appearance_flags << 21`, continuing into the high word |

Bits 11 and 20 are set on tgstation's `/atom` and haven't been tied to a var. Files before
GEN 318 have one bit (0x400) where later ones store 0xC000; the loader widens it. The net layer
sends the low word as the appearance flags.

### Resolving a class's initial variables

Walk the class chain root to leaf; for each class apply its `var_list` pairs, then its
`overrides`, then its overriding vars, so a child wins:

- `var_list`: pairs `(varsTableIndex, flag)` with flag 0 or 1; the value comes from the vars
  table entry (`/obj/five` in a probe has `[67,0, 68,0, 69,0, 70,0, 71,0]`; tgstation's
  `/datum/controller/subsystem/ticker` has `[1429,0, 1430,0, ...]`).
- `overrides`: `u32 varId` followed by DM value words (see Value words), repeated:
  `[51369, 0x20, 2113,  2540, 0x3E, 9491,  6690, 0x2A, 0x3F80, 0]` is
  `abstract_type = /datum/config_entry/keyed_list`, `x = <typepath>`, `cooldown = 1.0`.
  Most tgstation classes have one (37,283 of 46,252).
- overriding vars: the same shape keyed by the **string id** of a built-in var's name. The
  compiler puts every compiled built-in var without an entry field here: `luminosity`,
  `invisibility`, `infra_luminosity`, `plane`, `alpha`, `color` (text), `blend_mode`,
  `pixel_x/y/z/w`, `render_source`, `render_target`, `vis_flags`, `icon_w`, `icon_z`,
  `glide_size`, `step_size`, `step_x/y`, `bound_x/y/width/height`, `pixel_step_size`,
  `screen_loc`, `mouse_over/drag/drop_pointer`, `override`, `filters`, `particles`.
  tgstation's `/obj/effect/landmark` has `plane = -4, glide_size = 8, invisibility = 101`.

Then the leaf entry's fields: `name` (objName), `desc`, `text`, `suffix`, `maptext` and its
sizes, `dir` (0 means SOUTH), `layer`, `icon`, `icon_state`, transform, colour matrix and the
flags-word vars. A mob class's `sight`, `see_infrared`, `see_in_dark` and `see_invisible`
come from the mob type table.

dd.exe's `initial()` differs from an instance read for three vars: `initial(animate_movement)`
and `initial(override)` are null, and a mob's `initial(sight)` is the whole sight word
(`see_infrared` at bit 16 included: 65540 for `sight = 4, see_infrared = 1`).

## Mob types

```
id count
count * { id class, id key, u8 sight_flags
           [if sight_flags & 0x80: u32 sight_word, u8 see_in_dark, u8 see_invisible] }
```

Every mob class has an entry. For an extended entry the sight word is `sight_word & ~0x80`:
the u32 repeats the marker byte and carries the bits above it. `sight` is its low 16 bits and
`see_infrared` is bit 16. Without the `0x80` marker the word is the byte, see_in_dark is 2 and
see_invisible is bit 1 of the byte (dd.exe: `sight = 2` reads `see_invisible` 1). see_in_dark
is a byte (`see_in_dark = 300` reads 44). BYOND keeps these vars here rather than in any
class var list.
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
                     bit 0x01 = hidden, 0x02 = `set src = ...`, 0x20 = `set category = null`,
                     0x40 = `set popup_menu = 0` (`popup_menu = 1` sets no bit)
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
- Bits 0x20 and 0x40 were pinned the same way (verbs and `/client/proc`s with one `set` line
  each): a `/client/proc` with `set popup_menu = TRUE` has flags `0x04`, like a plain one.
  The client hides a 0x20 verb's category and leaves a 0x40 verb out of right-click menus.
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
