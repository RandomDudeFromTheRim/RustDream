# .dmb binary layout - field reference (compact)

A BYOND compiled world file. All integers are **little-endian**. This is the condensed
field reference; full derivation/gaps are in `dmb-format.md`.
Unknown/uncertain items are marked `?`. `id` below means a table index whose width is
`u16` (narrow) or `u32` (wide), selected by the header `large` flag.

```
.dmb := header grid_classes mobtypes strings lists procs vars sb7 instances map_additional
```

## 1. Header (ASCII lines + binary tail)

```
[ '#'-prefixed comment lines ] *        (optional, parser skips any line starting '#')
"world bin v<GEN>\n"                    e.g. "world bin v516"
"min compatibility v<LHS>[ <RHS>]\n"    e.g. "min compatibility v514 468"
u32 flags                               immediately after that line's '\n'
```

Flags seen: `0x00000340` (real tgstation.dmb), `0x00000040`-ish for probe dmbs.
- bit 30 (`0x40000000`) = **large ids** (u32 table indices); otherwise u16
- bit 31 (`0x80000000`) = grid sub-block has one extra u32 after the flags

Header parser returns the file offset of the `world bin v` line as `base`; string
decoding and XORJUMP9 keys are relative to it.

## 2. Grid sub-block

```
u32 flags2      (grid-local flags; parser ignores)
[u32 extra]     only if header flags bit31 set
u16 width
u16 height
u16 z-levels
repeat until sum(dup) == width*height*z:
    id turf
    id area
    id extra          (0 / null = none)
    u8 dup            (run length in cells, >=1)
u32 totalSizeOfAllStrings   (validates the string table byte size: sum(len+1))
```

## 3. Classes

```
id class_count
class_count  x  class entry
```

### 3a. Large / 516 profile (`large && vgen>=516 && rhs>=516`, real tgstation.dmb)

Fixed **88 bytes**, `+4` if `dmSpecialType == 0x0F`, `+24` if transform-flag byte at
`+0x52+shift` != 0, `+80` if colour-flag byte at `+0x53+shift` != 0.

```
+0x00 u32 name          (string id)
+0x04 u32 parent        (class id, 0xFFFF/0xFFFFFFFF = none)
+0x08 u32 objName       (string id, 0xFFFF = default)
+0x0C u32 desc          (string id)
+0x10 u32 icon          (string id)
+0x14 u32 iconState     (string id)
+0x18 u8  direction
+0x19 u8  dmSpecialType  (0x0F => +4 byte payload follows)
+0x1A u32 text          (string id)
       [if rhs>=494: u32 maptext; u16; u16]
       [if rhs>=508: u16; u16]
       u32 suffix        (string id)
       u32 flags
       u32 verb_table    (list id; 0xFFFF = none)
       u32 proc_table    (list id)
       u32 initializer   (list id)
       u32 initialized_vars
       u32 var_table     (list id)
       f32 layer
       [if rhs>=500: u8 has, if has: 6 x f32]
       [if rhs>=509: u8 has, if has: 20 x f32]
       u32 overriding_vars (list id)
+0x42+shift u32 overrides   (list id; 0xFFFF = none) -- read directly at this offset
+0x46+shift u32 var_list    (list id; 0xFFFF = none) -- read directly at this offset
```

- `var_list` list: pairs `(varsTableIndex, 0)`; default value comes from the vars table /
  globals. Applied root->leaf.
- `overrides` list: `u32 varId` followed by DM Value words (see section 12); applied
  root->leaf, child wins. Example:
  `[51369, 0x20, 2113,  2540, 0x3E, 9491,  6690, 0x2A, 0x3F80, 0]`
  = `abstract_type = /datum/config_entry/keyed_list`, `cooldown = 1.0`, ...
- Instance fields at object creation = merge of class defaults along the chain.

### 3b. Narrow / RHS=468 probe profile (small dmbs from dm.exe 516)

Fixed **56 bytes**, plus four when `dmSpecialType == 0x0F` (`shift = 4`). The
first 38 bytes follow the older Eden-shaped profile; the 516 tail is the part
that matters for defaults:

```
6 x id    (name, parent, objName, desc, icon, iconState)        12 bytes
u8 dir                                                            1
u8 dmSpecialType                                                  1
id text                                                           2
id suffix                                                         2
u32 flags                                                         4
5 x id    (verbTable, procTable, ?, initializedVars, ?)          10
f32 layer                                                         4
id tail0       (+0x24+shift) var table / usually 0xFFFF             2
id tail1       (+0x26+shift) initialized-vars list                 2
id tail2       (+0x28+shift) generated initializer proc id         2
id tail3       (+0x2A+shift) per-type overrides list               2
id tail4       (+0x2C+shift) own-variable default pairs            2
id tail5       (+0x2E+shift) unused, usually 0xFFFF                2
```

`tail2` is a proc id whose generated code lives in the list table; it must run
before `New()` to create list-valued defaults. Reading `tail2` as a direct-name
var table makes `dmb_defaults` decode opcodes as field names. `tail3` and
`tail4` are the narrow-profile equivalents of the large profile's `+0x42`
overrides and `+0x46` var list.

## 4. Mob types

```
id mobtype_count
mobtype_count x id        (each entry is a single class/type id)
```

## 5. Strings

```
id string_count
string_count x string_entry
```

`string_entry` (XORJUMP9, key base = `base` from the header):

```
u16 raw_len
len = raw_len XOR ((entry_pos - base) & 0xFFFF) as u16
if len == 0xFFFF: read another u16 and recompute (chained length; rare)
bytes[len] each byte B decoded as: B XOR key, key = ((data_pos - base) & 0xFF),
                                  key increments by 9 after every byte
```

Validation: `totalSizeOfAllStrings == sum(len + 1)` over all entries.
For tgstation.dmb: count 385,867, data starts 0x423902, sum(len+1) = 12,751,262.
Strings are referenced by their index (id) everywhere.

## 6. Lists

```
id list_count
list_count x list_entry
list_entry := u16 length, then length x id
```

List elements are raw `id`s (u32 when `large`). Used for: class var/override tables,
proc code (`u32` wordcode), proc args/locals, verb tables, init lists, etc.
Wordcode = flat u32 array of bytecode words (`0x34` = opcode etc.).

## 7. Procs

```
id proc_count
proc_count x proc_entry
```

`proc_entry` (variable size):

```
[id extra]                  only if vgen>=224 or large (unused by parser)
id name                     (string id, full path text e.g. "/obj/foo/proc/bar")
id desc
id verbCategory
u8 a
u8 b
u8 flags                    -> bit 0x04 = waitfor (1 = caller waits; 0 = async)
if flags >= 0x80:
    u32 extra
    u8 extra2
id code                     (list id: bytecode words)
id locals                   (list id)
id args                     (list id)
```

`args`/`locals` lists are type-id lists; each entry declares a parameter/local.
`waitfor` semantics: `set waitfor = 0` compiles to flags bit 0x04 cleared; calling such
a proc schedules it as an independent task and returns immediately.

## 8. Vars table (global variable definitions)

```
id var_count
var_count x { u8 type; u32 value; id nameId }
[u32 trailer]               only if vgen>=512 && lhs>=512
```

- `type` = tag of the default value (0x2A number, 0x06 string, typepath tags, 0x00 null)
- `value` = payload (f32 bits for numbers, string id for strings, class id for typepaths)
- `nameId` = string id of the variable name
- Trailer (tg = 179546) is a list id: pairs `(globalVarIndex, mode)` reference the
  per-global initializer map used at boot.

Object classes reference this table for their own-var defaults (section 3a
`var_list` pairs `(varIndex, 0)`).

## 9. sb7

```
id sb7_count
sb7_count x id            (proc ids; 15 entries on tgstation.dmb)
```

## 10. Instances (pre-mapped object tree / static instances)

```
id instance_count
instance_count x { u8 type; u32 value; id reference }
```

## 11. mapAdditionalData (per-cell extras)

Pairs added after the map grid:
`(u16 cell_index, u32 value)` repeated; count is derived from remaining bytes /
`u32` pair count in practice. Used for objects occupying extra cells.

## 12. DM Value words (used in overrides / constants)

`tag` word first, then payload words depending on tag:

```
0x00 null                    (1 word)
0x06 string                  (2: tag, string id)
0x2A number                  (3: tag, hi16, lo16   -> f32 = hi<<16 | lo; 0x3F80,0 = 1.0)
0x3E typepath-with-u32-id    (2: tag, class id)   (seen in class var defaults)
0x08 mob typepath            (2: tag, class id)
0x09 obj typepath            (2: tag, class id)
0x0A turf typepath           (2: tag, class id)
0x0B area typepath           (2: tag, class id)
0x20 datum typepath          (2: tag, class id)
0x28 list                    (2: tag, list id)
0x27 file / resource         (2: tag, string id)
```

Typepath tags must match the class path category; tag `0x3E` is resolved by looking up
the class id and deriving the category from the class path.

## Known validations that pin the true offsets

- `sum(len+1) == totalSizeOfAllStrings` (grid) must equal the string table size.
- Chained tables must satisfy: `list_count >= proc_count`, `proc_count>0`,
  `var_count>0`, `instance_count>0`, and after `instances` the remainder is small
  (< 64 KiB) tail data. That is what `discover()` uses to locate the list table.
- Class table parse must consume exactly to the mobtype count position.

## Example: tgstation.dmb (61,088,080 bytes, world bin v516, large profile)

```
classes      48,783 @ 0x7C24
mobtypes        870 @ 0x420600
strings     385,867 @ 0x4238FE (entries @ 0x423902, sum(len+1)=12,751,262)
lists       179,782 @ 0x10AADEF
procs        89,050 @ 0x36CE66B
vars         60,632 @ 0x39705F8
sb7              15 @ 0x39F5998
instances    end    @ 0x3A30F89
map          255 x 255 x 1, 65,025 cells, 7,308 extras, 137,358 objects
```
