# BYOND .dmb format — recovered notes (v516)

> **READ THE UPDATE AT THE BOTTOM FIRST** - `# UPDATE 2026-11-12` summarizes current two class profiles, value tags, `set waitfor`,
> and the known gaps. This log is chronological; early sections are historical.

Ground truth priority:
1. BYOND 500.1205 `libbyond.so` symbols + disassembly (local).
2. Controlled compiles with `dm.exe` 516.1688 (local).
3. Community doc `20kdc/byond-data-docs` (`formats/DMB.md`, `formats/DMB.TypeValue.md`,
   `algorithms/XORJUMP9.md`, `algorithms/NQCRC.md`) — used as a structural map,
   re-verified against (1) and (2).

## Header

Unix newlines. Optional `#`-comment/shebang lines first. Then:

```
world bin v516
min compatibility v514 468
```

- `base pointer` = file offset of the `w` in `world bin` (0 for plain files).
- GEN version = the number on line 1.
- LHS version, RHS version = the two numbers on line 2 (order still being
  confirmed; the second value 468 looks like a min-compat floor).

Binary body begins right after the second `\n` (0x2a in the files examined).

Loader normalizes CR-LF to LF through a temp file (`TmpFile()`), so CR-bearing
files shift offsets.

## Integer primitives (libbyond.so)

Little-endian:

| symbol | addr | meaning |
|---|---|---|
| `Fread2cF` | 0x3258d0 | u16 = b0 \| b1<<8 |
| `Fread4cF` | 0x325830 | u32 = b0 \| b1<<8 \| b2<<16 \| b3<<24 |
| `Fread4fF` | 0x3257d0 | f32 |
| `Fread1cBuf` | 0x325770 | raw N bytes |
| `Fread1cBufMask` | 0x325590 | raw N bytes XOR mask |
| `Fwrite*` | 0x325630-0x325730 | mirrors |

## Body

### flags (u32)
Bit 30 = LARGE OBJECT IDs (ObjectIDs become u32 instead of u16).
Bit 31 = another u32 follows.
All probes/files here: flags = 0x340 (`40 03 00 00`); 0x100 in critscene/water.

### grid (Sub-Block 0)
`u16 width, u16 height, u16 zlevels` — verified by compiling probes with
maxx/maxy/maxz = 7/11/3, 13/17/2 and 300/2/1 (`2c 01` proves u16 LE).

Then RLE cells until `width*height*zlevels` covered. Each run:
`nullable TurfInstanceID, nullable AreaInstanceID, nullable ListID extra, u8 count`.

Probe a.dmb: one run `(4, 5, 0xFFFF, 231)` = 7*11*3.

### total string bytes
`u32` = declared total size of all strings. **Unverified**: a.dmb says 5913 but
the decoded table sums to 2210; meaning still open.

### Classes (Sub-Block 1)
`ObjectID count`, then per class (field list per community doc):
name, parent, objName, description, icon, iconState, direction(u8),
dmInterface(u8; if 0x0F a u32 replaces it), text, suffix, flags(u32 when GEN>=306),
verbList, procList, initializer, initializedVars, definingVars, layer(f32),
overridingVars; plus conditional maptext (RHS>=494), maptextX/Y (RHS>=508),
hasTransform+6*f32 (RHS>=500), hasColourMatrix+20*f32 (RHS>=509).

That documented prefix = 38 bytes. **GEN 516 classes are longer** (~86 bytes avg),
and the block is not fixed-size: in probe a.dmb it occupies 0x41..0x859
(2072 bytes for 24 classes), so V516 adds undocumented fields. This is the
current blocker for strictly sequential parsing.

Verified prefix values for class 0: name=133, parent=4, objName=81,
flags=0x00200020, initializer=0xFFFF, initializedVars=4.

### Mob types (Sub-Block 2)
`ObjectID count`, then per entry: ClassID, nullable ObjectID key, u8 sightFlags;
if sightFlags >= 0x80 also u32 sightFlagsEx + u8 seeInDark + u8 seeInvisible.

### String table (Sub-Block 3) — WORKING
`ObjectID count`, then entries. Per entry:

- encrypted length: repeated `u16` at position `lp`.
  `L = enc ^ ((lp - base) & 0xFFFF)`.
  If `L == 0xFFFF`, add 0xFFFF and read the next length field.
- data at the position after the length field(s), length exactly `L`,
  **no null terminator stored**.
- data decrypted with XORJUMP9 using key `(data_pos - base) & 0xFF`.

XORJUMP9: `out[i] = in[i] ^ k; k = (k + 9) & 0xFF`.

Footer for GEN >= 468: `u32` NQCRC over the strings.

NQCRC: MSB-first CRC-32, poly 0xAF:
`hash = (hash << 8) ^ table[(hash >>> 24) ^ byte]`,
`table[i]: v = i<<24; 8x v = (v<<1) ^ (v<0 ? 0xAF : 0)`.

Verified anchors (probe a.dmb): table at **0x859**, count **283**, ends **0x1333**;
first strings `script, view, password, overlays`; `turf`, `area`, `mob` present;
the literal `PROBE_A ...` decrypts at data offset 0x165c with interpolation
markers (`0xFF 0x01`) standing in for `[expr]`.

### Reference implementation found: `after.io` (Eden)

`20kdc/byond-data-docs` ships a Java DMB reader/writer under
`after/src/main/java/after/io/`. Files that matter:

| file | role |
|---|---|
| `DMB.java` | root: exact sub-block order (authoritative) |
| `DMBHeader.java` / `DMBGrid.java` | header + grid |
| `DMBClassTable.java` | **exact class entry read/write** |
| `DMBMobTypeTable`, `DMBStringTable`, `DMBListTable` | next blocks |
| `DMBProcTable`, `DMBVarTable`, `DMBSubblock7`, `DMBInstanceTable` | code/vars |
| `DMBMapAdditionalData`, `DMBStandardObjectIDs`, `DMBCacheFileTable` | tail |
| `framework/DMBReadContext` | `id()` width rule (16 vs 32-bit) |

Root order (`DMB.read`):
`header → grid → totalSizeOfAllStrings → classes → mobTypes → strings →
lists → procs → vars → sb7 → instances → mapAdditionalData →
standardObjectIDs → cacheFiles`, then any leftover bytes are ignored.

Class entry (GEN, RHS gates) per `DMBClassTable.Entry.read`:

```
id name, id parent, id objName, id description, id icon, id iconState
u8 direction
if GEN>=307: u8 dmSpecialType (if 0x0F, u32 replaces it)
id text
if RHS>=494: id maptext, i16 maptextWidth, i16 maptextHeight
if RHS>=508: i16 maptextX, i16 maptextY
id suffix
if GEN>=306: i32 flags else u8 flags
id verbTable, id procTable, id initializer, id initializedVarsTable, id varTable
if GEN>=267: f32 layer
if RHS>=500: u8 hasTransform; if nonzero: 6 f32
if RHS>=509: u8 hasColourMatrix; if nonzero: 20 f32
if GEN>=306: id overridingVarList
```

Eden's writer also exposes `objName`, `description`, `icon`, `iconState` as
nullable string/cache IDs and `verbTable`/`procTable` as lists of ProcIDs.

There is a Java build: `after/pom.xml` (Maven). Its `DMBMapping.java`
demonstrates DMB read + reserialize, so the reader can be run directly if
needed.

### Known delta for v516

With RHS>=509 the Eden class entry computes to:

```
12 (6 ids) +1 dir +1 dmSpecialType +2 text +6 maptext +4 maptextXY
+2 suffix +4 flags +10 (5 ids) +4 layer +1 hasTransform +1 hasColourMatrix
+2 overridingVarList = 50 bytes
```

Observed minimal user class is **56 bytes**, so GEN 516 adds **6 undocumented
bytes** (the doc is "complete up to V512"). First next probe: place the six
bytes and re-check whether class 0 at 0x41 then reads a valid slash-path name.

Observed also: class count 24 at 0x3f and `24 * 56 = 0x540` exactly reaches
0x581, where a count of 32 follows — consistent with classes-then-mobTypes,
but class 0's `name` does not currently resolve to `/datum`, so the six-byte
placement (or the class start offset) is still open.

### Class entry size — RESOLVED: 38 bytes (RHS=468)

The reference implementation was built and run locally:

- sources: `ref/byond-data-docs/after/src/main/java` (cloned)
- compiled with the Ghidra JDK (`javac`, 53 files, exit 0)
- driver: `ref/Probe.java` → prints section offsets with `DMBReadContext(data, true)`

Eden's own debug output on our probes:

```
c0.dmb          : version 516 514 468 | large=false | base=0
                  grid @0x2e | totalSizeOfAllStrings @0x3b = 5888
                  classes @0x3f = 24 | mobTypes @0x3d1 = 246 | strings @0xab7
worldsize.dmb   : version 516 515 468
                  grid @0x2e | totalSizeOfAllStrings @0x34 = 6105
                  classes @0x38 = 24 | mobTypes @0x3ca = 246 | strings @0xaec
```

So `24 classes × 38 bytes = 912 = 0x390`, putting the mobtype count at `0x3d1`.
That is exactly Eden's class layout with **RHS = 468** (no maptext, no
transform, no colour matrix):

```
6 ids (12) + dir(1) + dmSpecialType(1) + text(2) + suffix(2) + flags(4)
+ 5 ids (10) + layer(4) + overridingVarList(2) = 38 bytes
```

**Correction to earlier notes:** the 56-byte figure and the "0x581 = 24*56"
fit were both wrong — `0x581` is inside the 246-entry mobtype block, and the
class count at `0x3f` is followed by 38-byte entries. The 56-byte delta
measured across c0..c6 was real but reflected the *user class plus its effects
on the mobtype block*, not a single class entry.

Mobtype entries are Eden's layout (`id clazz, id key, u8 sightFlags`,
plus `i32 + u8 + u8` when `sightFlags >= 0x80`); 246 entries occupy
`0x3d3..0xab7` in c0 (1764 bytes, ~7.17 average).

### String table — still unresolved for v516

Eden fails immediately at `strings @0xab7` with `BufferUnderflowException` in
`DMBStringTable.readEntry`: the bytes there are already encrypted string data,
not a count. So either the v516 mobtype block is a few bytes longer than Eden's
model, or the v516 string table header differs. A scan for a start whose
`sum(len+1)` equals `totalSizeOfAllStrings` (5888) over `0x300..0x1200` found no
candidate, so the total-size invariant also needs re-checking.

Next probe: read `DMBStringTable.readEntry` and compare its length/index key
against the v516 `StringTableEntry::Read`/`LoadRec` disassembly, and try the
byte immediately before the encrypted region (`0xaae`–`0xab7`) as the count.

### String data: at least two regions

Verified contents:

| region | count | sum(len+1) | contains |
|---|---|---|---|
| main table @ `0x859` | 283 | 2486 | DM var names (`script`, `view`, `password`, `overlays`, …) **and** class paths (`/obj`, `/mob`, `/turf`, `/area`, `/atom`, `/client`, `/image`, `/icon`, `/sound`, `/matrix`, …) |
| proc-path region @ ~`0x19e3` | ≥25 (partial) | — | public-symbol proc paths (`/matrix/proc/Turn`, `/database/proc/ErrorMsg`, `/database/query/proc/Execute`, `/generator/proc/operator…`) |

The main table does **not** contain proc paths, and the second region does not
contain the var names — so they are distinct data.

`totalSizeOfAllStrings` (5888 for c0) does **not** equal the main table's
`sum(len+1)` (2486). It plausibly covers both regions
(5888 − 2486 = 3402 bytes remaining), which matches the size of the
proc-path region roughly. So the field is file-wide, not string-table-local.

Consequence: a runtime can ignore the proc-path/public-symbol region (debug
info) and use the main table for var/class names.

### Open inconsistency

Eden reports `mobTypes @ 0x3d1 = 246`, but 246 minimum-size entries (5 bytes)
would end at `0x8a1`, past the main table's count at `0x859` (1156 bytes
available → 4.7 bytes/entry). Either the mobtype count at `0x3d1` is not a
count, the mobtype entry is smaller than Eden's model in v516, or the class
size is not exactly 38. This is the next thing to settle dynamically.

### Plan: dynamic confirmation

`frida-tools` is now installed (pip). Next step is to instrument
`dreamdaemon.exe` loading a probe `.dmb`, hooking `fread`/`fseek`, and logging
the exact read sequence and sizes. That gives the true section order and sizes
without further static guessing, and validates the string-table key derivation
against the live loader.

### Real-world target: `G:\Voidcrew-mothgen\tgstation.dmb`

This is the concrete x64 test target (BYOND 516.1667). Read-only facts:

```
size            61,088,080 bytes (58.3 MB)
header          world bin v516
                min compatibility v516 516        <- vLHS = vRHS = 516
flags @0x2a     0x61E6050D  (bit30 = LARGE OBJECT IDs -> all IDs are u32)
grid            255 x 255 x 1  (65,025 cells, RLE)
grid ends       0x7C1C
totalSizeOfAllStrings @0x7C1C = 12,751,262
classes @0x7C20 = 48,783
```

**This profile differs from the odtests probes** (which are `516 514 468`): here
`vRHS = 516`, so the full class layout applies (maptext, transform, colour
matrix), and IDs are 32-bit. Any parser must be exercised on this file, not
just the small probes.

Eden on this file:

```
header @0x0  version 516 516 516  large object IDs = true  base = 0
grid @0x2e
totalSizeOfAllStrings @0x7c1c = 12751262
classes @0x7c20 = 48783
mobTypes @0x605e5c
FAILED position=0x3a42150  (BufferUnderflow in id())
```

So Eden consumes the class table and then reads a garbage mobtype count that
runs to EOF. Class table spans `0x7c24..0x605e5c` = 6,284,856 bytes for 48,783
classes (avg 128.8, consistent with a ~80-byte base plus optional transform /
colour-matrix floats), yet the mobtype count at that boundary is not valid.

Open: the v516 class entry is longer than Eden's V512 model by some fixed
amount, or a sub-block sits between classes and mobTypes in this profile.
Candidate approach that failed: assuming a uniform +0..16 bytes/class and
reading a u32 at each resulting boundary — all produced garbage counts.

Next anchor idea: the string table is `~12.75 MB` of content; locating its first
entry by a printable-after-XORJUMP9 scan (several "script" decryptions were found
at 0x423bb1, 0x49d983, 0x87f407, 0xb0816a, …) should pin the start of the
string section, and therefore the true end of mobTypes and classes.

### Boot sequence: Genesis → world/New (round 38)

The game documents its own startup order in `code/game/world.dm`:

```
BYOND => (secret init native) =>
  - world.Genesis() => init_byond_tracy, init_debugger,
        Master => config (unloaded), subsystem PreInit(), GLOB => make_datum_reference_lists()
  - (static variable inits, reverse declaration order)
- (all pre-mapped atoms) /atom/New()
- world.New() => config.Load(), InitTgs(), ConfigLoaded(), Master.Initialize(), ...
```

BYOND itself calls `/world/Genesis()` before `/world/New()`, and `Genesis` is what
creates `Master`; `Master/New` is the only writer of the `config` global
(`if(!config) config = new`). The runtime now has a `--boot` mode that runs
`/world/Genesis()` then `/world/New()` on one VM.

Status with `--boot` on tgstation:

```
BOOT /world/Genesis ok
World loaded at 00:00:00!
Loading config file config.txt...
Loading config file game_options.txt...
Loading config file dbconfig.txt...
Loading config file comms.txt...
Loading config file maps.txt...
Loading config file word_filter.toml...
BOOT /world/New error: CRASH: Logging with a non-text message ... [in /proc/_stack_trace]
```

So the full startup chain (Master, config, GLOB controller, subsystem PreInit,
all config files) executes. Current stop is a logging assertion inside
`SetupLogs`.

#### Named-argument calls — the assoc-list ordering bug

`#define addtimer(args...) _addtimer(args, file = __FILE__, line = __LINE__)`
compiles to `NewAssocList` + `CallGlobalArgList`. The arglist is an **ordered**
assoc list: numeric keys are positional arguments and string keys are named
arguments. A `HashMap` lost that order and made `_addtimer` receive zero
arguments (`addtimer called without a callback`).

Fix: assoc-list contents are now `Vec<((u8,u32), Val)>` in insertion order
(which equals the compiled argument order), `CallGlobalArgList` emits
numeric-key entries sorted by index first, then named ones.

`New` with tag `0x27` is a **file**, not a class — `world.log = file(...)` in
SetupLogs used to instantiate class 0 (`/datum/controller/global_vars`) and
crash with "Multiple instances of global variable controller created".

### Startup global initializers (round 37, in progress)

BYOND initialises global variables **before** `/world/New`, via compiler-generated
initializer procs. Evidence:

- a **vars-table trailer u32** follows the vars entries (tg: `179546` at
  `0x39f5994`) — it is a list id
- that list is pairs `(globalVarIndex, mode)` — tg: 3364 entries with mode 1 and
  75 with mode 3, covering every global var (e.g. `(49486,1)` = `config`)
- the **`sb7` section** (`0x39f5998`, 64 bytes) is `count=15` followed by 15 proc
  ids; those procs have **null path ids** (`#65535`) and hold constant
  initialisers (list literals, `view(...)`, etc.)
- the dmb also contains 14,190 procs with null path ids overall

`world/New` in tg calls `config.Load(...)` on global `config`
(`/datum/controller/master/New` is the only writer of that global:
`if(!config) config = new`). Running `/world/New` directly therefore enters
`configuration/proc/Load` with `src == null` and fails at
`Missing config entry for /datum/config_entry/str_list/motd` — so the runtime must
execute the startup initializer sequence before `/world/New`, exactly like
libbyond does.

Next probe: find in `LoadWorld` where the vars-table trailer list is consumed and
which proc ids it runs, then mirror that ordering.

Two other runtime bugs fixed while chasing this:

- `Call` on a static proc without an explicit receiver used the *cache* as `src`;
  it must default to `Frame.src` (this is how implicit `Proc()` calls pass `src`)
- `CallParent` (0x2C) implemented properly: resolve the current proc's class from
  a precomputed `proc_class`/`proc_suffix` table, walk to the parent class, and
  call `parent/suffix` with the same args and `src`

### 516 per-type var defaults and overrides (round 36)

With the 516 class layout known, the remaining piece for real code was per-type
variable values. Two structures are involved, both referenced from the class
entry:

**1. Own-variable defaults** — u32 list id at class `+0x46` (+shift). The list
holds pairs `(varsTableIndex, 0)`; the vars-table entry at that index is the
normal `{u32 type, u32 value, u32 nameId}` record (u32 fields in 516, still
`{u8,u32,u16}` in the probe profile).

**2. Per-type overrides** — u32 list id at class `+0x42` (+shift). Found only on
6 classes in tg, e.g. list 44409 for `/datum/config_entry/keyed_list`:

```
[51369, 0x20, 2113,   2540, 0x3E, 9491,   6690, 0x2A, 0x3F80, 0,   6689, 0x2A, 0, 0, ...]
   ^var   ^value words ^var          ^var   ^number hi/lo = 1.0
```

Format: `u32 varId` followed by **standard DM Value words** (2 words for
typepath, 3 for number, ...). So `abstract_type = /datum/config_entry/keyed_list`
is `(51369, 0x20, 2113)`.

Resolution order when building an object's field map: walk the class chain
root→leaf; per class apply `+0x46` pairs, then `+0x42` overrides (child wins).

`abstract_type` matters because tg's `InitEntries` skips types whose
`initial(V.abstract_type) == V`, which required implementing the `initial()`
accessor (returns the class-default, not the instance value, resolving the
subject through the cache).

Other runtime pieces added for this:

- `new` now **runs the object's `New()` proc**, searching up the class chain
  (`<class>/New`, `<class>/proc/New`) — config entries register themselves there
- shared `class_defaults` (Rc) on the VM and per-frame
- list literals with typepaths (`list(T1, T2)`) create a typed *empty* list
- `split`/`join`/`trim`/`upper`/`lower`/`text2num`/`num2text`/bitwise ops
- `IsPath` (0xF5) with class-hierarchy walking

### Running the real game's world/New (round 35)

With the 516 layout in place, `/world/New` (proc 59) actually executes:

```
World loaded at 00:00:00!
Loading config file maps.txt...
EXEC error: CRASH: Missing config entry for /datum/config_entry/str_list/motd!
```

That is real game code running (its own log line, then its config loader). Getting
there added:

| opcode | meaning | implementation |
|---|---|---|
| 0x02 | `Format(pattern, argc)` | builds a string via interpolation, dynamic string id |
| 0x03 | `Output` | prints the value (`target << value`) |
| 0x29/0x2A | `Call` / `CallStatement` | shared `invoke()`; statement form drops the result |
| 0x84/0x85 | `DbgFile`/`DbgLine` | no-ops (game compiled with debug info) |
| 0x9A | `File2Text` | reads file relative to the game directory |
| 0xA0 | `IsText` | tag == 0x06 |
| 0xA7 | `TypesOf(n)` | subclass list via class paths |
| 0xC0/0x15D | `Time2Text`/`Time2TextTZ` | formatted time string (dynamic strings) |
| 0xC7 | `Crash` | surfaces the message as an execution error |
| 0xF7 | `FExists` | filesystem check relative to the game dir |
| 0x136/0x137 | `SplitText`/`JoinText` | DM split/join semantics |
| 0x16E | `TrimText` | trim whitespace |

Supporting changes: a **dynamic string registry** (runtime-created strings get ids
past the table), and `render_val` which resolves typepath values
(tags 0x08/0x09/0x0A/0x0B/0x20) to class paths instead of printing `type32`.

`New`/`LocateRef` now accept the `/datum` typepath tag 0x20 too.

The remaining blocker for `world/New` is per-class **var defaults for 516**: the
config system reads `key`/`value` vars off `/datum/config_entry` instances, and
without defaults they are null. That needs the `var_list` field offset inside the
88-byte 516 class base (probe profile keeps it at +0x2C of its 56-byte base).

### 516 profile SOLVED — the real game loads (round 35)

`tgstation.dmb` (58 MB, GEN/LHS/RHS 516, large IDs) now parses structurally end
to end, no heuristics:

```
gen=516 lhs=516 rhs=516 flags=0x61e6050d large=true
grid=255x255x1 total_str=12751262
LAYOUT classes@0x7c20/48783
  mobtypes@0x420600/870
  strings@0x4238fe/385867
  lists@0x10aadef
  procs@0x36ce66b
  vars@0x39705f8
  sb7@0x3995998
  instances@0x39f59d8 end=0x3a30f89
```

Independent validation: parsing the 385,867 strings gives
`sum(len+1) = 12,751,262`, **exactly** `totalSizeOfAllStrings` (diff 0).

#### Class entry (516, large IDs)

```
base 88 bytes
+ u32 name, u32 parent, u32 objName, u32 desc, u32 icon, u32 iconState   (+0x00..0x14)
+ u8 direction (+0x18), u8 dmSpecialType (+0x19)
+ ... rest of base
+ 4 bytes  if dmSpecialType == 0x0F       (inserted before the flag bytes)
+ 24 bytes if transform flag  != 0        (byte at +0x52 + shift)
+ 80 bytes if colour matrix flag != 0     (byte at +0x53 + shift)
where shift = 4 when dmSpecialType == 0x0F, else 0
```

Entry-size histogram across all 48,783 classes: `88 × 48684`, `112 × 84`,
`92 × 13`, `168 × 2` — and the walk lands exactly on the mobtype count (870) at
`0x420600` with zero invalid names. Null ids are `0x0000FFFF`.

Note the string **count is u32** for large-ID files, so entries start at
`strings_offset + 4` (that off-by-two cost an earlier 21k-string shortfall).

#### What now works on the real game

- names resolve: `proc[1] path=/world/proc/TgsNew name="TgsNew"`,
  `proc[2] path=/world/proc/TgsInitializationComplete`
- map reconstructed: `MAP 255x255x1 cells=65025 turfs=65025 areas=65025
  extras=7308 objects=137358`, with a real turf histogram
  (`/turf/open/space/basic` 59,117; `/turf/open/floor/iron` 1,685; …)
- 89,050 procs, 60,632 vars, 179,782 lists all parsed
- real game procs **execute**: `--exec 1` (`/world/proc/TgsNew`) and
  `--exec 2` (`TgsInitializationComplete`) return cleanly
- debug opcodes `DbgFile` (0x84) / `DbgLine` (0x85) implemented as no-ops
  (the game is compiled with debug info)

Still to do for the 516 profile: field offsets inside the 88-byte class base
(class `var_list` for per-type defaults), and VM opcode breadth as real code
exercises it.

### Object var defaults — SOLVED (round 34)

The association between classes and their initial variable values is a
**list of vars-table indices** stored in the class entry's GEN-516 tail:

- class entry, six ids at `+0x24..+0x2F`; the **5th (`+0x2C`)** is a list id
  (`0xFFFF` = class declares no vars of its own)
- that list contains **pairs `(varsTableIndex, 0)`**, e.g.
  - `/obj/a`   → list `[67, 0]`
  - `/obj/five` → list `[67,0, 68,0, 69,0, 70,0, 71,0]`
- the vars table entry at that index is the normal
  `{ u8 type, u32 value, u16 nameId }` record

Verified against the vars table:

```
var[67] type=0x2a value=0x41300000 name='va'   (11.0)
var[68] type=0x2a value=0x41B00000 name='vb'   (22.0)
var[67..71] = a1..a5 with values 1.0 .. 5.0
```

Runtime: for each class, walk the parent chain collecting `(fieldId, value)`
pairs from every ancestor's var list; those become the object's initial field
map, used both for map objects and for `New` (0x01).

Verified:

| probe | expression | expected | got |
|---|---|---|---|
| default map turf | `locate(/turf).getmarker()` | 5 | **5** |
| `new /obj/a` | `A.va` | 11 | **11** |

So object state now includes the type's declared defaults, and the object tree
is reconstructed with correct initial variable values.

### loc, object identity, and call dispatch (round 33)

Three fixes that made map objects usable from DM code:

1. **Type-aware equality.** `Teq`/`Tne` compared `as_f32()`, so all objects/strings
   were equal (both 0). Now null==null, numbers compare by value, and
   strings/objects compare by (tag,data). `Tle/Tge` stay numeric.

2. **`loc` on map objects.** `loc` is field id 50 (the string table's `loc`).
   At map build: every turf gets `loc = itself`; every object placed via
   `mapAdditionalData` gets `loc = the turf object of its cell`.

3. **Call operand semantics.** `t.proc()` compiles as
   `Call set_cache(local, static_proc[id]), argc` or `dynamic_proc[nameId]`.
   The `SetCache` in the operand must be **evaluated** to set the frame cache
   (the call receiver), and `static_proc[id]` is a **direct proc-table id**,
   not a name. Previously both collapsed to `Other` and fell back to proc 0.
   `Var` now has `StaticProc(id)` / `DynamicProc(nameId)` variants; `Call`
   evaluates `SetCache(lhs,rhs)` → cache = lhs, then dispatches on rhs:
   static → call proc id with `src = receiver`; dynamic → resolve
   `<class_path>/proc/<name>`.

Verified:

| probe | expression | result |
|---|---|---|
| 3×3 default map | `locate(/turf).selfloc() == T` | **1** |
| real Voidcrew map | `locate(/obj/structure/chair)` found, `.loc` non-null | **200** |
| real Voidcrew map | `chair.loc.loc == chair.loc` | **1** |

### Object var defaults: still open

`/turf/var/marker = 5` reads back as 0. The value **is** present in the vars
table (`var[67] type=0x2A value=0x40A00000 name="marker"` — exactly 5.0), but the
class→variable association used at object creation is not yet decoded:

- class `varTable` field reads 0 (null) for all probed classes
- class `initializedVarsTable` points at bytecode-like lists (getters)
- class `initializer` is 0xFFFF (null)
- two classes with different vars (`va=11`, `vb=22`) have identical table ids,
  so the association is elsewhere

Likely the loader (`ProtoObjInit`/`ProtoClassLoad` in libbyond) builds each
class's default-var list; that needs disassembly or a targeted differential probe
with more classes/vars.

### Real-map validation (round 32)

Took an actual Voidcrew map
(`G:\Voidcrew-mothgen\_maps\voidcrew\ships\ship_test_modular.dmm`, 1.3 KB),
parsed its dictionary, auto-generated stub type definitions (`/turf/open/floor/iron`,
`/area/...`, `/obj/...`, plus `var/key` where the map sets it), included the map
and compiled it with `dm.exe`. Result: `map.dmb` with an 8×9×1 map.

Ground truth computed from the `.dmm` text:

```
72 cells
turfs: /turf/open/floor/iron 45, /turf/closed/wall/mineral/titanium 25, /turf/open/floor/plating 2
areas: /area/shuttle/voidcrew/test_modular 72
extra objects: 9
```

Our reconstruction:

```
MAP turf types: [("/turf/open/floor/iron", 45),
                 ("/turf/closed/wall/mineral/titanium", 25),
                 ("/turf/open/floor/plating", 2)]
MAP extras at cells [4, 18, 36, 37, 39, 47, 50, 55, 68]
   first=/obj/effect/spawner/structure/window/reinforced/shuttle
MAP 8x9x1 cells=72 turfs=72 areas=72 extras=9 objects=153
```

Exact match on cell count, turf histogram, area count, extra-object count and
class identity.

### mapAdditionalData layout

Placed objects are **not** in the grid run's third id (that is always `0xFFFF`
for this map). They live in the block after the instance table:

```
mapAdditionalData := u32 count
                     { u16 deltaOffset, id instanceId } * count
```

`deltaOffset` is a **delta between sorted cell indices** (cumulative sum gives
the cell). Cell index is `(x-1) + (y-1)*w + (z-1)*w*h` (y grows upward). For the
test map the cumulative offsets are exactly the nine expected object cells, and
the instance ids give each object's class.

### Map object tree reconstruction (round 30)

Grid ids are **indices into the instance table**, not class ids:

```
grid run: turf=4 area=5 extra=null
instance[4] = (tag 0x0A TURF_TYPEPATH, value 0)   -> class 0 = /turf
instance[5] = (tag 0x0B AREA_TYPEPATH, value 1)   -> class 1 = /area
```

Instance entry = `{ u8 typeTag, u32 value, id initializer }`, where the type tag is a
`DMBValue` kind (0x08 mob, 0x09 obj, 0x0A turf, 0x0B area, 0x3F image, …) and
`value` is the **class id** for typepath kinds.

Reconstruction: for every grid cell (runs are RLE with `dup`), create one object
of the turf instance's class and one of the area instance's class; `extra` (when
not `0xFFFF`) adds another object. `mapAdditionalData` (u32 count of
`{u16 offset, id instance}`) supplies extra map objects.

Verified on `c0.dmb` (1×1×1):

```
MAP 1x1x1 cells=1 turfs=1(/turf) areas=1(/area) extras=0 objects=2
```

So the runtime now builds the world's map objects with correct class identities.

### Builtins: rand / randrange / prob (round 29)

Opcode semantics (dmasm spec) and implementation:

| opcode | effect |
|---|---|
| `Prob` 0x21 | 1→1; `prob(p)` pushes 1/0 |
| `Rand` 0x22 | 1→1; `rand()` (compiler pushes null) → float in [0,1); `rand(n)` → int 1..n |
| `RandRange` 0x23 | 2→1; `rand(lo, hi)` → int in [lo, hi] |
| `Tl` 0x39 / `Tg` 0x3A | 2→1; `<` and `>` |
| `JmpOr` 0xB2 / `JmpAnd` 0xB3 | short-circuit `\|\|` / `&&`: keep the value and jump if it decides the result, else pop and fall through |

The VM uses a deterministic xorshift64 RNG so runs are reproducible.

**Important semantic discovery:** comparisons (`Teq/Tne/Tl/Tg/Tle/Tge`) must set the
**test flag** in addition to pushing a 0/1 Number. The compiler emits:

```
001f: Teq
0020: Pop
0021: Jz ->28
```

A `Pop` discards the pushed Number, and `Jz` consumes the flag — which only works
if the comparison itself wrote the flag. The dmasm stack column ("2 -> 1") does
not mention this, but the compiler's own code generation proves it. Before this
fix, `if(rand(1,6) == 6)` was always taken (stale flag), giving 600/600 hits.

Verified:

| test | expected | got |
|---|---|---|
| `rand(1,6)` invariants + `rand()` + `prob(50)` over 20 iterations | 1 | **1** |
| 600 × `rand(1,6) == 6` | ~100 | **103** |
| mean of `rand()` over 1000 | ~0.5 | **0.4995** |
| full regression suite (9 checks) | all pass | **all pass** |

### Lists and `for ... in` iteration (round 27-28)

Bytecode for `L = list(10,20,30); L[2]=99; return L[2]+L[1]`:

```
PushInt 10 ; PushInt 20 ; PushInt 30 ; NewList 3 ; SetVar local(0)
PushInt 99 ; GetVar local(0) ; PushInt 2 ; ListSet
GetVar local(0) ; PushInt 2 ; ListGet ...
```

Opcodes: `EmptyList` 0x19, `NewList(u32)` 0x1A, `ListGet` 0x7B, `ListSet` 0x7C.
DM lists are 1-based; a list value is tag `0x28` (LIST_TYPEPATH) carrying an id.
The runtime keeps `dmlists: Vec<Vec<Val>>` per VM.

`for(var/x in L)` compiles to `GetVar list; IterLoad(kind, TypeFilter)` then a
loop around `IterNext`:

| op | effect |
|---|---|
| `IterLoad(kind, filter)` | 1→0; kind 5 = list (copied at load, per spec), 20 = key/value, 6+ = view/range family (2 args) |
| `IterNext` | 0→1 + flag; pushes next element (or null when exhausted) |
| `IterPush` / `IterPop` | save/restore the active iterator around nested loops |
| `Length` 0x6D | 1→1; list length or string length in bytes |

The `TypeFilter` operand is a u32 bitflags (MOB 0x1, OBJ 0x2, TEXT 0x4, NUM 0x8,
…, ANYTHING 0x1000) per `dmasm/src/list_operands.rs`.

Verified:

| test | expected | got |
|---|---|---|
| `L[2]=99; L[2]+L[1]` | 109 | **109** |
| `for(var/x in list(1,2,3,4)) s+=x` | 10 | **10** |
| nested loops `A×B` sum | 90 | **90** |
| `length(list(1,2,3,4))` | 4 | **4** |
| `length("hello")+length("ab")` | 7 | **7** |

### Scheduler: sleep / spawn (round 26)

Probe:

```dm
/var/order = 0
/proc/a()
	order = order * 10 + 1
	sleep(0)
	order = order * 10 + 2
/proc/b()
	order = order * 10 + 3
/proc/start()
	a()
	b()
/proc/getorder()
	return order
```

Compiled bytecode shows `Sleep` with no operands (delay is on the stack) and
`Spawn(destination: Label)`:

```
/proc/a:  ... SetVar global[10] ; PushInt 0 ; Sleep ; GetVar global[10] ...
```

Runtime: a task queue of suspended continuations.

- `TaskState { words, pc, stack, frame, wake }`, drained in wake-time order
- `Sleep` (0x24): pop delay (deciseconds), push the continuation with
  `wake = now + delay`, yield to the caller (the caller does **not** block,
  matching DM semantics)
- `Spawn` (0x25): enqueue a continuation starting at the label with a copy of the
  current frame
- `Vm::drain()` runs pending tasks until the queue empties

Verified: `start(); getorder()` gives **132**, i.e. the sequence

```
a: order=1 → sleep → b: order=13 → (drain) a resumes: order=132
```

Three outcomes are distinguishable and we hit the right one:
- `132` = sleep really yields and the continuation resumes (BYOND behavior)
- `13` = sleep never resumes
- `123` = sleep did not yield

### Output (`<<`) and DM string interpolation (round 25)

Probe:

```dm
/proc/greet(name)
	world.log << "hello [name], 2+2=[2+2]"
	return 1

/world/New()
	greet("world")
```

Compiles to:

```
/proc/greet:
  0000: GetVar set_cache(world, field[78])   // world.log
  0004: GetVar arg(0)                        // name
  0007: PushInt 4                            // 2+2 folded by the compiler
  0009: OutputFormat str[437], 2
```

`OutputFormat(pattern: DMString, arg_count: u32)` pops the arguments, pops the
target, and formats. The pattern's interpolations are stored as **`0xFF` marker
bytes inside the string data** (`0xFF` + `0x01..0x04` = "[]", `0xFF`+5 = "[]\th",
`0xFF`+6 = "\a"), not as literal `[]` text.

Important implementation detail: the string table must be kept as **raw bytes**.
Decoding to `String` with lossy UTF-8 turns `0xFF` into U+FFFD and destroys the
markers. The runtime now keeps `string_raw: Vec<Vec<u8>>` alongside the display
strings.

Verified output from our runtime executing `/world/New()`:

```
hello world, 2+2=4
```

which exercises interpolation of a string argument and of a folded numeric
expression, plus the `world.log` target.

### Map grid decode (round 25, partial)

Grid runs decode as `{ id turf, id area, id extra, u8 dup }`. For `c0.dmb`
(1×1×1):

```
run turf=4 area=5 extra=0xFFFF(null) dup=1
```

The turf/area ids do **not** line up with class-table indices (`class[4]` is
`/atom`, `class[5]` is `/mob`), so the grid ids reference a different table
(probably the instance/map-type table). Reconstructing cells into real turf/area
objects still needs that mapping resolved.

### Object model: instances, fields, method calls (round 24)

Compiler output for object code:

```dm
/obj/thing
	var/value = 0
	proc/get_value()
		return value
/proc/test()
	var/obj/thing/t = new()
	t.value = 9
	return t.get_value()
```

```
proc[1] /proc/test:
  0000: PushVal val(tag=0x09,data=0)        // typepath /obj/thing
  0003: New 0                                // new() with 0 args
  0005: SetVar local(0)
  0008: PushInt 9
  000a: SetVar set_cache(local(0), field[437])   // t.value = 9
  000f: Call dynamic_proc[439], 0            // t.get_value()
  0013: Ret
```

Runtime model added:

- `ObjSlot { class_id, fields: HashMap<u32, Val> }`; `Val` with tag `0x29`
  (INSTANCE_TYPEPATH) carries the object id.
- `New` (0x01) pops the typepath value, allocates a slot, pushes the instance.
- `SetCache(lhs, rhs)` evaluates `lhs` into the frame's `cache`, then applies
  `rhs` **relative to that cache** — which is exactly how `t.value` is encoded.
  `field[id]` reads/writes the cache (or `src`) object's field map.
- `Call` (0x29) decodes the target `Variable`; for `dynamic_proc[name_id]` it
  resolves the name, builds `<class_path>/proc/<name>` from the object's class
  and dispatches to that proc with `src` = the object.

Verified:

| probe | expression | result |
|---|---|---|
| single object | `t.value = 7; return t.value` | **7** |
| two objects | `a.value=1; b.value=2; return a.value*10+b.value` | **12** |
| method call | `t.value = 9; return t.get_value()` | **9** |
| regression | `world/New` then getters | **1, 105** |

So objects are real: distinct instances, per-object fields, and method dispatch
on them.

### world/New() execution (round 23)

Probe `probe/worldinit/w.dme`:

```dm
/var/started = 0
/var/counter = 100
/world/New()
	started = 1
	counter = counter + 5
/proc/getstarted()
	return started
/proc/getcounter()
	return counter
```

Structural layout, then a sequence of frames sharing one globals store
(`--exec-seq 0,1,2`):

```
SEQ proc[0] -> 0 (tag 0x00)     // /world/New
SEQ proc[1] -> 1 (tag 0x2a)     // getstarted() == 1
SEQ proc[2] -> 105 (tag 0x2a)   // getcounter() == 105
```

So the runtime: loads the dmb, initializes globals from the vars table, executes
the world's `New()` proc, and later procs observe the state it set — the
"initialize world" half of the objective, end to end.

### Class entries are 56 bytes for GEN 516 (round 21)

Eden's 38-byte class model is **wrong for the 516 compiler**. Proof: type-path
name ids appear at `0x41, 0x79, 0xB1, 0xE9, 0x121, 0x159, 0x191, 0x1C9, 0x205,
0x241, 0x279, …` — gaps of `0x38` (56) with two gaps of `0x3C` (60), i.e. a
56-byte base entry plus a variable part.

With 56-byte stride and the correct string table (start `0x5AE`, 592 entries),
the first classes decode into a coherent hierarchy:

```
[0] /turf          parent=/atom          objName=turf
[1] /area          parent=/atom          objName=area
[2] /datum         parent=NULL           objName=datum
[3] /atom/movable  parent=/atom          objName=movable
[4] /atom          parent=/datum         objName=atom
[5] /mob           parent=/atom/movable  objName=mob
[6] /obj           parent=/atom/movable  objName=obj
[7] /image         parent=/datum         objName=#65535
```

That hierarchy is self-consistent (`/turf→/atom→/datum`, `/mob`/`/obj`→
`/atom/movable`→`/atom`), which confirms both the 56-byte stride and that
`0x5AE` is the canonical string table (the tables found at `0x64D`/`0x700` are
interior alignments; they resolve class names to nonsense).

Partial field map of the 56-byte entry (GEN 516 / RHS 468 / small ids):

```
+0x00 u16 name          +0x02 u16 parent        +0x04 u16 objName
+0x06 u16 desc          +0x08 u16 icon          +0x0A u16 iconState
+0x0C u8  direction     +0x0D u8  dmSpecialType +0x0E u16 text
+0x10 u16 suffix        +0x12 u32 flags
+0x16 u16 verbTable     +0x18 u16 procTable     +0x1A u16 initializer
+0x1C u16 initializedVarsTable                  +0x1E u16 varTable
+0x20 u32 ?             +0x24 6×u16 (0xFFFF)    +0x30 f32 layer
+0x34 u16 ?             +0x36 u16 ?
```

`+0x30` holds the layer (`/turf`=2.0, `/area`=1.0, `/datum`=0.0), which pins the
field order. The remaining unknowns (`+0x20`, `+0x34`, `+0x36`) still need the
loader's `ProtoClassLoad` to name.

Layout with the corrected sizes:

```
classes   0x41 .. 0x581   (24 entries × 56, plus variable parts)
mobtypes  0x581 .. ?      (count reads 32 here)
strings   0x5AE .. 0x1F00 (592 entries)
lists     0x1F02 ..
```

Note this contradicts the earlier note that classes end at `0x3D1` (that was the
38-byte assumption) and re-opens the mobtype extent, which now starts at `0x581`.

### Vars table layout fixed + globals in the VM (round 20)

**Correction to Eden:** the extra u32 in the vars table is a **trailer after the
entries**, not a prefix before them. Eden reads it before the entries (their
size accounting still adds up, which is why it went unnoticed), but decoding
from that position yields garbage while the entries decode perfectly:

```
vars := id count
        { u8 valueType, u32 valueBits, id name } * count
        u32 trailer            (GEN>=512 && LHS>=512)
```

Verified with `probe/glob/glob.dme`:

```dm
/var/foo = 42
/var/bar = "hello"
/proc/getfoo()
	return foo
/proc/bump()
	foo = foo + 1
	return foo
```

Vars decoded exactly:

```
var[10] type=0x2a value=1109917696 name="foo"   (1109917696 = 0x42280000 = 42.0f)
var[11] type=0x06 value=382        name="bar"   (string id 382 = "hello")
```

And the compiler emits the global as a vars-table **index**:

```
proc[0] /proc/getfoo:  GetVar global[10]  Ret  End
```

The VM now carries a globals vector initialized from this table; `AM_GLOBAL`
decodes to `Var::Global(index)` and reads/writes it.

Execution evidence:

| call | expected | got |
|---|---|---|
| `getfoo()` | 42 | **42** |
| `bump()` (42+1, stored back) | 43 | **43** |

So the runtime now reconstructs global state from the dmb and mutates it.

### Class table confirmed; mobtype layout inconsistent (round 19)

Class entries for the probe profile (GEN 516 / RHS 468 / small ids) are exactly
**38 bytes**, matching Eden's field order:

```
id name, id parent, id objName, id description, id icon, id iconState,
u8 direction, u8 dmSpecialType (0x0F => +u32), id text, id suffix,
u32 flags (GEN>=306), id verbTable, id procTable, id initializer,
id initializedVarsTable, id varTable, f32 layer (GEN>=267),
u8 hasTransform (RHS>=500, +24 if set), u8 hasColourMatrix (RHS>=509, +80 if set),
id overridingVarList (GEN>=306)
```

`0x41 + 24*38 = 0x3D1`, and parsing 24 classes lands exactly there, so the class
table is confirmed.

**Inconsistency:** reading the mobtype count at `0x3D1` gives 246, but Eden's
mobtype entries are 5 or 11 bytes, and the gap to the (now proven) string table
at `0x700` is only 815 bytes — 246 entries cannot fit. Parsing 246 Eden-style
entries overruns to `0xAB7`, which is a valid *interior* string boundary (parsing
from `0xAB7` yields 439 entries ending at the same `0x1F00`, i.e. 106 fewer than
the 545 from `0x700`).

So either the u16 at `0x3D1` is not the mobtype count, or GEN 516 changed the
mobtype entry layout. The runtime does not depend on it (section offsets are
discovered), but a general parser will.

### Name resolution works

`--auto` now locates the string table and resolves proc names:

```
proc[0] path=/proc/add2 name="add2"
proc[1] path=/proc/fact name="fact"
```

(`c0.dmb`: `proc[0] path=/sound/New name="New"`).

The vars table block size is consistent (178 entries × 7 bytes for the math
probe, ending exactly at the discovered boundary), but the entry field order
does not yet decode to sensible names/values — sequential-looking values suggest
a different layout or an extra prefix, so it needs the loader's `ProtoVarLoad`
disassembly rather than more guessing.

### Executing real DM procs (round 18)

Probe `probe/math/math.dme` compiled by dm.exe 516.1667:

```dm
/proc/add2(a, b)
	return a + b

/proc/fact(n)
	if(n <= 1)
		return 1
	return n * fact(n - 1)

/proc/looptest(n)
	var/s = 0
	for(var/i = 1, i <= n, i++)
		s += i
	return s
```

Disassembly of the compiled `math.dmb` (auto-discovered, no offsets given):

```
proc[0] add2:  GetVar arg(0)  GetVar arg(1)  Add  Ret  End
proc[1] fact:  GetVar arg(0)  PushInt 1  Tle  Test  Jz ->c
               PushInt 1  Ret
               GetVar arg(0)  GetVar arg(0)  PushInt 1  Sub
               CallGlob 1, proc[1]  Mul  Ret  End
proc[2] looptest: PushInt 0  SetVar local(0)  PushVal null  SetVar local(1)
                  PushInt 1  SetVar local(1) ...
```

Execution results from our VM:

| call | expected | got |
|---|---|---|
| `add2(2, 3)` | 5 | **5** |
| `fact(5)` | 120 | **120** |
| `looptest(10)` | 55 | **55** |
| `looptest(100)` | 5050 | **5050** |

`fact(5) = 120` exercises recursion, comparison, branching (`Tle`/`Test`/`Jz`),
`Sub`, `CallGlob`, and `Mul`. `looptest` exercises locals, augmented assignment
(`AugAdd` 0x45), loop jumps (`JmpLoop`/`JzLoop` 0xF8/0xFA) and `Inc`.

Opcode coverage now: `End, Ret, Jmp/Jz/Jnz, JmpLoop/JzLoop, PushInt, PushVal,
GetVar, SetVar, Test, GetFlag, Not, IsNull, IsType, Add/Sub/Mul/Div/Mod/Pow,
Teq/Tne/Tle/Tge, Pop/PopN, Inc/Dec, AugAdd..AugXor, CallParent, CallGlob,
FCopyRsc`.

Frame: `args`, `locals`, `src`, `usr`, `dot`, `cache`, `cache_key`, `flag`.
`Vm::call` sets up frames from the proc table's arg/local lists, and `CallGlob`
recurses with a depth limit.

### Real file (`tgstation.dmb`, v516/516/516, large IDs): sections parse

Automatic discovery now works on the 58 MB game file (0.4 s):

```
DISCOVER lists@0x10aadef lists=179782 procs=89050 vars=60632 instances=27013
          end=0x3a30f89 rem=70087
```

Chain validation: every proc's `code`/`locals`/`args` is a valid list index, and
the tail after instances is 70 KB (mapAdditionalData + standardObjectIDs +
cacheFiles). Sample proc 0 (a real game proc):

```
proc[0] path=194791 code=33598 locals=2 args=2 len=5
0000: DbgFile str[194790]
0002: DbgLine 52
0004: End
```

### Real file strings: scheme confirmed, alignment open

The probe XORJUMP9 scheme **does** apply: with correct entry alignment the real
table decrypts to genuine game strings, including
`cached_length`, `location_string`, `lizard_markings_list`,
`roundstart_ruleset_count`, `available_station_software`, `chat_channels`,
`Code Grey`, `Ordnance Storage`, `available_antag_software`, `modpc_logs`.

Known facts:

- the table ends at `0x10aadeb` (lists start at `0x10aadef`, i.e. +4)
- the declared `totalSizeOfAllStrings = 12,751,262` (12.75 MB) matches the
  distance from a start near `0x420000` to that end
- a u32 value `385352` (0x5E108) appears at `0x41f3c8`, just before the region;
  string ids in the proc table reach at least 194,791, so the table must hold
  ~200K–385K entries (plain u16 count cannot express that, consistent with a
  large-ID u32 count)
- decrypting from `0x41f3cc` yields valid strings early, so the count may be
  followed directly by entries; `0x423902` produces a clean `"", Exit, Enter,
  New, Del, Login, Logout, Stat, Move…` run but stops after ~511 entries, so it
  is a coincidental alignment rather than the true start

Remaining work: determine the exact start (count-prefixed vs aligned) and the
correct stop rule, then index all strings so proc/var names resolve.

### Automatic section discovery (round 16)

`--auto` no longer needs hardcoded offsets. Two strategies:

1. `discover_by_strings`: cheaply find a string-entry boundary (a position whose
   bytes decode as printable text under XORJUMP9 with the position-derived key),
   walk strings forward to the table end, then probe `end..end+64` for the list
   table by validating the full chain **lists → procs → vars → sb7 → instances**
   with the constraint that every proc's `code`/`locals`/`args` id is a valid
   list index. The first candidate whose remainder (tail blocks) is small wins.
2. `discover`: brute scan of list-table offsets with the same chain validation
   (kept for small files only; O(n) with per-candidate parsing is far too slow
   for the 58 MB real file — 10 min without finishing).

Verified on `c0.dmb`:

```
DISCOVER lists@0x1f02 lists=116 procs=67 vars=177 instances=8 end=0x3ab8 rem=69
```

No hardcoded offsets.

### Real file anomaly: string encoding differs

On `tgstation.dmb` (vGEN/LHS/RHS = 516/516/516, large IDs, flags 0x61E6050D):

- header and grid parse fine (255×255×1, total_str = 12,751,262)
- **no file region decodes as printable text** under the probe's XORJUMP9 scheme
  (position-derived key, jump 9): a block scan found max 0.56 printable, and a
  brute force over constant XOR keys and jump-9 start keys on a sample block
  peaked at 0.44.
- no plaintext either (`tgstation`, `Voidcrew`, `/obj`, `proc`, `name` absent).
- block entropy scan: most low-entropy blocks are ~2.0 (ID tables), not the
  ~4.5 expected of XORJUMP9'd text; one region near `0x43d000` is high entropy
  (7.92).

So the 516/516/large-ID profile stores strings differently (compression or a
version-dependent key/scheme). The probe profile (514/468, small IDs) is fully
understood and working; the real-game profile needs its string path identified.

Practical next step: reproduce the 516/516/large-ID profile locally by compiling
a probe that triggers max compatibility, then diff its string region against the
known-good scheme — or disassemble the Linux loader's string path gated on
`dmb_flags`/`fourbyte`.

### Rust interpreter (round 15)

`runtime/src/main.rs` now has a working execution core:

- `Val { tag: u8, data: u32 }`; numbers use tag `0x2A` with `f32::to_bits`.
- truthiness matches the spec: Null/0 false, NaN true, strings/lists/objects true.
- `Frame { args, locals, src, usr, dot, cache, cache_key }`.
- variable decoding to `Var` (Arg/Local/Src/Usr/Dot/Cache/CacheKey/World/Field/SetCache).
- implemented opcodes: `End 0x00`, `Ret 0x12`, `Jmp 0x0F`, `Jnz 0x10`, `Jz 0x11`,
  `PushInt 0x50`, `PushVal 0x60`, `GetVar 0x33`, `SetVar 0x34`, `Test 0x0D`,
  `IsNull 0x9E`, `IsType 0x7D`, `CallParent 0x2C`, `FCopyRsc 0xD7`.

Verification (run `--exec 0` on `c0.dmb`): proc 0's bytecode is
`GetVar arg(4); IsNull; Test; Jz; PushInt 100; SetVar arg(4); ...`.
After execution, `args[4]` is `tag=0x2A data=1120403456` = `f32 100.0` — the
interpreter performed the store the bytecode specifies, and the proc returned
via `End` with `dot = null`.

This is the first DM bytecode actually executed by our own runtime.

Next: arithmetic/compare ops, `Call`/`CallGlob`/arglists, vars/instances/classes
loading, then `world/New()`.

### Rust disassembler (round 14)

- `runtime/src/opcodes.rs` is **generated** by `tools/gen_opcodes.py` from
  `dmasm/src/instructions.rs`: 389 opcodes, each with its operand kind list
  (`U32, I32, F32, Label, Proc, DmString, Value, Variable, Opaque`).
- `runtime/src/main.rs` implements operand decoding:
  - `Value`: 2 words `(tag_word, data_word)`; `data = ((tag&0xFF00)<<8)|w1`;
    tag `0x2A` = float with a third word (`hi16<<16 | lo16`).
  - `DMString`/`Proc`/`Label`/`u32`/`i32`: 1 word.
  - `Variable`: peek; if not in `0xFFCD..=0xFFF1` it is a field (string id,
    mask `0x10000000`). Otherwise modifier, with Arg/Local/Global taking an
    extra word, SetCache/Initial/IsSaved/PtrRef/PtrDeref recursive, and
    Dynamic/StaticProc/Verb taking one id.
- Verified: disassembling `proc[0]` consumes the list exactly and ends with
  `Ret` + `End` at the last word (len 58). Real output:

```
0000: GetVar arg(4)     0003: IsNull          0004: Test
0005: Jz ->c            0007: PushInt 100     0009: SetVar arg(4)
000c: GetVar arg(0)     000f: PushVal val(tag=0x28,data=0)
0012: IsType            0013: Test            0014: Jz ->1b
0016: GetVar arg(0)     0019: Jmp ->1f         001b: GetVar arg(0)
001e: FCopyRsc          001f: SetVar set_cache(src, field[65])
0023: GetVar arg(1)     0026: SetVar field[156]
...
0055: CallParent        0056: Ret             0057: End
```

Jump targets are absolute word offsets inside the proc (`->c`, `->1f`), matching
the dmasm spec.

### Rust runtime crate (`runtime/`)

Rust 1.99.1 (MSVC) is installed; crate `byond-dmb` builds and runs.

Implemented so far:

- header parse: `world bin v%d`, `min compatibility v%d %d`, flags, LARGE OBJECT IDs
- grid: dims + RLE runs with 16/32-bit ids
- `totalSizeOfAllStrings`
- XORJUMP9 string decode with position-derived length key and section bound
- list table (count + per-list id arrays)
- proc table (path/name/desc/verbcat/src bytes/flags/code/locals/args)
- bytecode extraction via `proc.code -> lists[code]`

Validated against the Java reference and Python on `c0.dmb`:

```
gen=516 lhs=514 rhs=468 flags=0x00000340 large=false base=0
grid=1x1x1 total_str=5888
strings=545 (from 0x700, end bound 0x1f02)   [0]"opacity" [1]"density" [2]"verbs"
lists=116 lists_end=0x312a
procs=67
proc[0] path=500 name=3 code=37 locals=1 args=38 len=58
        words=[33 ffd9 4 9e d 11 c 50 64 34 ffd9 4 33 ffd9 0 60]
```

Every count and offset matches Eden/Python — the Rust path is the runtime
foundation.

Next: generate the opcode table from `dmasm/src/instructions.rs`
(`0xNNN = Name(operands...)`), implement Value/Variable decoding, then the
executor.

### COMPLETE SECTION MAP (probe c0.dmb, GEN 516 / LHS 514 / RHS 468, small IDs)

Found by anchoring on the string table and chaining Eden's block readers.
The chain consumes the file to **exactly EOF**:

| section | start | end | count |
|---|---|---|---|
| header + flags + grid | 0x00 | 0x3B | 24 cells → wait, 1x1x1 |
| totalSizeOfAllStrings | 0x3B | 0x3F | 5888 |
| classes | 0x3F | 0x3D1 | 24 (38 bytes each) |
| mobTypes | 0x3D1 | 0x859 | 246-ish (variable entries; open) |
| strings | 0x859 | **0x1F02** | ~497 decoded |
| lists | **0x1F02** | 0x312A | 116 |
| procs | 0x312A | 0x359F | 67 |
| vars | 0x359F | 0x3A7C | 177 |
| sb7 | 0x3A7C | 0x3A7E | — |
| instances | 0x3A7E | 0x3AB8 | 8 |
| mapAdditionalData | **0x3AB8** | 0x3ABC | — |
| standardObjectIDs | 0x3ABC | 0x3AFB | — |
| cacheFiles | 0x3AFB | 0x3AFD | 0 |

`mapAdditionalData @ 0x3AB8` is **exactly** the tail the live loader re-read
under Frida — independent confirmation of the map.

Note: the string region parses continuously as 497 entries from 0x85B to 0x1F00
(sum(len+1) = 5298), and some proc fields reference IDs above 497 (e.g. name=502),
so the exact entry count / first-entry offset is still being reconciled (there
may be a small count/lookup prefix before 0x85B).

### Bytecode extraction — WORKS

`proc[N].code` is a ListID into the list table; the list contents are the
32-bit-word bytecode. Example from `c0.dmb`:

```
proc[0] code#37 len=58 : 33 ffd9 4 9e d 11 c 50 64 34 ffd9 4 ...
proc[1] code#39 len=93 : 33 ffce 34 ffd0 33 ffd9 0 60 20 e 7d d 11 48 ...
proc[2] code#0  len=6  : 33 ffdc ffce 41 12 0
proc[3] code#44 len=22 : 33 ffd9 0 33 ffd9 1 33 ffd9 2 33 ffd9 3 33 ffd9 4 de 5 34 ffdc ffce 2b 0
```

Decoding against dmasm: `0x33` = GetVar, `0xFFD9` = arg(n), `0xFFCE` = src,
`0xFFD0` = dot, `0x50` = Pushi, `0x34` = SetVar, `0x60` = PushVal,
`0x0` = End. So `33 ffd9 4` = `GetVar arg[4]`, `50 64` = `Pushi 100`.

This is the first end-to-end proof that the container parse yields executable
DM bytecode.

### Dynamic loader trace (DreamDaemon under Frida)

With permission, `dreamdaemon.exe` (516.1667) was spawned under Frida on
`c0.dmb` with `CreateFileW` / `ReadFile` hooks. Result: the world opens and the
loader's file access is:

```
CreateFileW  ...\c0.dmb  (read)
ReadFile     4096 @ 0            (whole file read sequentially)
ReadFile     4096 @ 4096
ReadFile     4096 @ 8192
ReadFile     2813 @ 12288        (EOF)
ReadFile     512  @ 52   (0x34)  <- grid, re-read
ReadFile     69   @ 15032 (0x3AB8) <- standardObjectIDs tail, re-read
```

So the loader streams the whole file in 4 KiB chunks and then does exactly two
random-access re-reads: the grid at `0x34` and the 69-byte tail at `0x3AB8`
(which decodes as `standardObjectIDs`: a run of u16 IDs and small values).

This confirms the sub-block order is sequential (as documented) and that the
tail block is `standardObjectIDs`.

### Multiple string regions confirmed

Parsing with Eden from the anchored table at `0x859` yields 283 strings ending
at `0x132C`. But the bytes at `0x132C` are *still XORJUMP9-encrypted printable
text*, and further proc-path strings appear at `0x165C` and `0x19E3`. So the
file contains **several string regions**, not one table:

- var-name + type-path region from `0x859`
- proc-path region(s) later (public symbols / proc names)

This explains why `totalSizeOfAllStrings` (5888) exceeds the first region's
`sum(len+1)` (2486) and why Eden's single-table model desyncs right after
`0x132C`: the next block is more string data, not the list table.

Open: the per-region counts/headers. The loader reads them sequentially, so the
region boundaries are encoded in-file; the next probe is to parse forward from
`0x132C` treating it as a continuation and find the region terminator.

### Class entry size (empirically measured)

Compiled a 7-point series adding one trivial `/obj/x` class at a time with
identical world settings. The string table (located by decrypting its first
string `"script"`) advanced by **exactly 56 bytes every time**, so a minimal
user class entry is **56 bytes** for GEN 516.

The built-in class block in the 1x1x1 probe spans `0x41..0x581`, which is
exactly `24 * 56`. The region `0x581..0x859` (726 bytes) is the next sub-block
(count 32), not classes.

`ProtoObjSave` (0x32a1d0) is the exact per-class serializer. Field order it
writes (struct offsets on the ProtoObj):

```
u32 0x00,0x04,0x08,0x0c,0x10,0x14,0x18
u16 fields (several)
u32 0x40,0x44
u32 0x50,0x54,0x58,0x5c,0x60
f32 0x4c                     (layer)
u16 fields
u32 (word at 0x4a)
u16 fields
u32 0x1c
f32 0x28,0x2c,0x30,0x34,0x38,0x3c   <- 6-float transform matrix
```

The trailing 6 floats confirm data-dependent class sizing (56 base, longer when
the transform/colour-matrix flags are set) — matching the observed 56/60/76
spread in built-ins.

### String table contents (verified)

283 strings for the minimal probe; includes DM var names (`script`, `view`,
`password`, `overlays`, `maptext`, `transform`, …) and slash-prefixed class
paths: `/obj`, `/mob`, `/turf`, `/area`, `/atom`, `/atom/movable`, `/sound`,
`/image`, `/client`, `/icon`, `/matrix`, `/regex`, `/mutable_appearance`,
`/generator`, `/particles`, `/pixloc`, `/vector`, `/callee`, `/alist`,
`/exception`. Note `/datum` is absent from the string table.

### Class-table location: open

The class count (24) at 0x3f and the 24*56 span both fit, but scanning the
region for StringIDs that decode to `/`-prefixed names finds only `/client` at
0x245 and `/obj` at 0x599. Class `name` may therefore be an index into a
separate path table, or built-ins may omit the name. Slash-path references also
cluster at 0x2cd0 and 0x30ae, so the true class table may not be at 0x41.
Resolve before trusting sequential parsing.

### Remaining sub-blocks (structure from community doc, not yet verified here)

### Bytecode — FULL INSTRUCTION SET ACQUIRED

`auxtools/dmasm` (saved as `docs/dmasm-spec.md`) documents all opcodes for
BYOND 516 and states that the 500.1205 Linux `libbyond.so` — the exact build in
this workspace — holds the DM compiler and interpreter *with C++ symbols*.

Key encoding facts:
- Bytecode is an array of **32-bit words**; offsets count words.
- Instruction = one opcode word + operands. Opcodes `0x000..=0x18C`.
- Jump targets are absolute word offsets in the same proc.
- `Value` (2 words): word0 = tag in bits 0..7 and data bits 16..23 in bits
  8..15; word1 = data bits 0..15. Number = 3 words: `0x2A`, hi16, lo16 of f32.
- `Variable` (1+ words): a word outside `0xFFCD..=0xFFEF` is a StringID field
  access; inside that range it is an access modifier
  (`usr 0xFFCD`, `src 0xFFCE`, `args 0xFFCF`, `dot 0xFFD0`, `cache 0xFFD8`,
  `arg(n) 0xFFD9`, `local(n) 0xFFDA`, `global 0xFFDB`, `dynamic_proc 0xFFDD`,
  `static_proc 0xFFDF`, `world 0xFFE5`, `initial() 0xFFE7`, `&var 0xFFEF`, ...).
- `Call` arg_count `65535` means "one Value on the stack is a list to spread".

Opcode groups recovered: control flow (`End/Ret/Jmp/Jz/Jnz` + `*Loop` variants),
calls (`Call/CallGlob/CallParent/CallPath/CallSelf/CallLib` + ArgList forms),
variable ops (`GetVar/SetVar/Aug*`), stack (`PushInt/PushVal/Pop/PopN/PushTop`),
comparisons, arithmetic, text builtins, list builtins, iteration
(`IterLoad/IterNext/IterPush/IterPop`), `try/catch`, icon ops, DB ops, and
BYOND 516 additions up to `0x18C`.

`src/instructions.rs` (upstream) is authoritative over the prose; the prose is
accurate as of 516.1687.

### Remaining sub-blocks (structure from community doc, not yet verified here)
- Sub-Block 4 List table: count, then per list `u16 subCount` + array of nullable ObjectIDs.
- Sub-Block 5 Proc table: count; per proc path/name/desc/category StringIDs,
  verbSrc bytes, flags, `ListID code` (bytecode), locals list, args list.
- Sub-Block 6 Var table: count; per var `u8 type, u32 value, StringID name`.
- Sub-Block 7: count + array of ProcIDs.
- Sub-Block 8 Instance table: count; per instance `u8 type, u32 value, nullable ProcID initializer`.
- Sub-Block 9 Map additional data: `u32 total`, then `(u16 offset, nullable InstanceID)`.
- Sub-Block 10 Standard Object IDs: mob, turf, area, world procs list,
  global var initializer, domain, name, tick_lag ms, client class, image class,
  client fields, hub/game version, icon size, map format...
- Sub-Block 11 Cache files: count; `(u32 uniqueID, u8 type)`.

## Type/Value pairs (values in var/instance tables)

| type | meaning |
|---|---|
| 0 | null |
| 6 | string (StringID) |
| 8 | /mob (MobTypeID) |
| 9 | /atom/movable (ClassID) |
| 10 | /atom (ClassID) |
| 11 | /area (ClassID) |
| 32 | /datum (ClassID) |
| 36 | /savefile |
| 40 | /list |
| 42 | float (u32 bits) |
| 59 | /client (ClassID) |
| 63 | /image (ClassID) |

## Bytecode
Community doc defers to extools; only a few opcodes are documented:
PUSHI 0x50, PUSHVAL 0x60 (TypeValue; floats use hi-word then lo-word),
SETVAR 0x34, END 0x00. Instance initializer procs are `PUSH*` + `SETVAR` + `END`.
Other known ids from extools errata: 0x18 (<<-like), 0x2A CALLNR, 0xC8, 0xDB
text2ascii, 0xDC ascii2text, type 0x29 INSTANCE_TYPEPATH, type 0x3F IMAGE_TYPEPATH.
This remains the largest unknown for the VM.

## Load pipeline (`LoadWorld` 0x27b320)
```
fopen; parse header; CR->LF normalize via TmpFile
stageA 0x279b20 : WorldSettings::Read + WorldIntegrityCheck + version gate
check  0x27aa20 : ferror/feof
stageB 0x27a870 : grid dims -> InitMapHashes -> ProtoCellLoad loop
check  0x27aa20
stageC 0x27aad0 : Fread4cF -> malloc -> fourbyte_dmb branch -> Fread2cF -> malloc
check  0x27aa20
ftell; fseek(global 0x52875c); loop maxidx -> ProtoCellLoad
sGetMapPop -> Value2Ref -> sGetProtoObj -> MakeProtoObjAppearance -> InitObjectVars -> ExecProc
```

Key symbols: `ExecProc` 0x2b0d30, `ProtoCellLoad` 0x328e00, `ProtoObjLoad` 0x3292b0,
`InitObjectVars` 0x24f760, `StringTableEntry::Read` 0x352190,
`ProtoStrLoad/Save` 0x3291d0 / 0x32a0b0, `WorldSettings::Read/Write` 0x328840 / 0x329810.

## Tooling (in this workspace)
- `tools/elf_syms.py` — ELF32 symbol dump
- `tools/disasm.py` — capstone x86-32 + ELF relocation resolution
- `tools/dmb_inspect.py` — header/hexdump/ascii scanner
- `tools/dmb_read.py` — header/flags/grid/classes/strings reader
- `tools/dmb_align.py`, `tools/strings_try.py` — alignment/decryption probes
- `probe/*.dme` — controlled compile fixtures (dims, string variants)


---

# UPDATE 2026-11-12 (rounds 41-60) - CURRENT STATE

This log is chronological; the sections above are the historical derivation.
**This section is the current summary.** Companion docs: `docs/STATUS.md`
(state + round log), `docs/TODO.md`, `docs/FAITHFULNESS.md` (evidence rules).

## Two class-entry profiles (earlier notes mixed them)

`compute_layout` selects:

```rust
let profile516 = h.large && h.vgen >= 516 && h.rhs >= 516;
```

1) Large / 516 profile (true for the real `tgstation.dmb`):
   - fixed **88-byte** class entries (+4 if `dmSpecialType == 0x0F`), then the parser
     jumps to the computed size and reads two list ids straight from the bytes:
     `overrides` = u32 at `entry + 0x42 (+shift)`, `var_list` = u32 at
     `entry + 0x46 (+shift)`; `+24` if transform flag (`+0x52+shift`), `+80` if
     colour flag (`+0x53+shift`).
   - override list = `u32 varId` + DM Value words (2 words typepath, 3 number);
     applied root->leaf, child wins.
   - `var_list` = pairs `(varsTableIndex, 0)`; defaults from vars table / globals.
   - Verified: real game loads (48783 classes @0x7C24), map builds, config registry
     399/399, `world/New` ok.

2) RHS = 468 probe profile (small dmbs made by local `dm.exe` 516; header like
   `version 516 514 468 | large=false`):
   - class entries are **56 bytes**, plus four when `dmSpecialType == 0x0F`.
     The old 38-byte Eden shape is only the front half; the live 516 tail is six
     u16 ids at `+0x24 (+shift)`:
     `var_table, initialized_vars, initializer, overrides, var_list, unused`.
   - `+0x28` is the **generated initializer proc id**, not a direct-name var
     table. Its code list creates list-valued defaults, so it must run before
     `New()`. Treating it as a var table makes `dmb_defaults` decode opcodes as
     field names.
   - `+0x2A` is the per-type override list and `+0x2C` is the own-variable
     default list: the narrow equivalents of the large profile's `+0x42` and
     `+0x46`. Reading overrides from the old +0x36 slot lost subclass
     assignments such as `x = 7`.
   - `parse_class_small_516()` is the live path for these files and now fills
     all four fields; the generic Eden-shaped branch is not used for this
     profile.

## Value tags in dmb constants / var defaults

- typepath value tags: mob 0x08, obj 0x09, turf 0x0A, area 0x0B, datum 0x20
  (`GetTypePathStr` @0x17F190 in libbyond switches on 8/9/0xA/0xB only).
- **tag 0x3E in class var defaults = typepath carrying a u32 class id**
  (e.g. data=8 -> `/datum/controller/subsystem/air`); resolve via class path.
  (`ProcCode::PushConstVal` @0x15AEC0 has a special `cmp al,0x3e` branch for it.)
- intrinsic **`.type`** = string id 37; every object must expose it. Missing it broke
  `config_entry/New` naming via `type2top(type)`, silently deduplicating the config
  registry (397/399 entries lost). `type2top` is a **tg DM proc, not a native**.

## Proc table flags and `set waitfor`

- Proc entry as parsed: `[optional id if vgen>=224 or large] name desc verbCategory
  u8 u8 flags [if flags>=0x80: u32,u8] code locals args`.
- **flags bit 0x04 = waitfor** (set = caller waits; cleared = `set waitfor = 0`,
  i.e. callee becomes an independent scheduled task and caller returns immediately).
  Found by compiling two dmbs differing only by `set waitfor = 0` and binary-diffing:
  proc-table flags byte 0x00 vs 0x04 (single meaningful byte diff).
- `Master.Initialize` uses `set waitfor = 0` + `sleep(10)`, so synchronous execution
  corrupted the boot call stack before this was implemented.

## Bytecode / VM facts added this period

- **`subtypesof(T)` compiles as `TypesOf(T)` + `Sub`** (list minus value), so DM
  arithmetic must support lists for `+`/`-` (append / remove-equal). This is why
  `Master/New` built an empty subsystem list before the fix.
- `FindText` family is **4->1** `findtext(haystack, needle, start, end)` (folded case
  for non-Ex); `CopyText` 3->1; `JoinText` 4->1; `SplitText` 5->1.
- `sorttext` = 1 ascending / -1 descending / 0 otherwise (case-insensitive).
- bare `new` = `/datum` (verified against real BYOND; our VM matches).
- String equality needs **interning**: runtime strings share the dmb string id space
  so equal text => equal id (fixes `==`, assoc keys, `$include` config parsing).
- Sleep model (natives): per-proc tick countdown; `GetProcSleepTicks` reads field
  `+0x88`, returns value+1 clamped by global `+0x2D0`; `GetSleepTicks` returns -1 as
  the "not sleeping" sentinel; `SleepThread` @0x3329C0 is a **no-op stub** (single
  scheduler, no OS thread per sleeping proc).

## Current runtime status against this format

- Loads `G:\Voidcrew-mothgen\tgstation.dmb` (61 MB, world bin v516, large/516
  profile): map 255x255 -> 65,025 turfs, 7,308 extras, 137,358 objects.
- Boot: config files load **with `$include` expansion**; `Genesis` currently errors
  with `CRASH: Multiple instances of global variable controller created`;
  `world/New` ok; `Master.Initialize` now runs as an async task (`master_Init=1`);
  subsystem objects exist (`sub_any` approx 181) but `subsystem_Init/fire = 0`.
- Probe suite (`run_probes.cmd`): **16/16**.
  `probe/typekey` oracle probe still shows the `initial()` override gap above.

## Repro tips

- Two-dmb diff: compile the same `.dme` twice with one DM construct changed
  (`dm.exe`), XOR the binaries, interpret differing bytes against this layout doc.
  That is how the waitfor flag bit was pinned.
- Native inspection: parse ELF32 `.symtab/.dynsym` of `byond/bin/libbyond.so` in
  Python, disassemble with **capstone** (`CS_ARCH_X86`, `CS_MODE_32`); map
  vaddr->file offset via SHT_PROGBITS section headers. Useful symbols:
  `GetTypePathStr` 0x17F190, `ProcCode::PushConstVal` 0x15AEC0,
  `GetProcSleepTicks` 0x27D0E0, `GetSleepTicks` 0x278280, `SleepThread` 0x3329C0.
- Oracle: compile probes with `dm.exe`, run under console `dd.exe -trusted -verbose`
  from the probe directory, capture stdio, kill after ~5 s.
