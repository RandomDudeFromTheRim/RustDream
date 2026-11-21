# Audit: loaders and persistent formats

Scope: `.dmb` (header, grid, classes, mobtypes, strings, lists, procs, vars, sb7, instances,
map-additional, world block, cache-file table), `.rsc` / `.dyn.rsc`, `.dmi` metadata,
runtime `.dmm` loading, savefiles, `/database`, zip, `icon2base64`. Read: byond-re
`loaders/functions.c` (DMB_ReadHeaderVersions, DMB_ReadWorldHeader, LoadWorld,
LoadDMB_ReadStrings, LoadDMB_BuildTypeTree, DMB_ReadMapHeader/Cells,
DMB_ReadWorldSettingsBlock, Cache_ReadEntryHeader, CacheWriteEntryHeader, CacheEncryptCRC,
CacheCleanGarbageLifespan), `loaders/DMB.c` (ReadCacheFiles), `loaders/Cache.c`,
`loaders/WorldSettings.c`, `interp/functions.c` (Savefile_EncodeValue, SetSavefileEOF,
DM_ZipFile_*), DM ref-text index, OpenDream `DMIParser.cs`; rustyond `src/binary.rs`,
`src/format/*.rs`, `src/runtime/icons.rs`, `src/runtime/{builtins,execute,appearance,
dispatch,state}.rs`, `src/main.rs`. Headers of `../tgstation`, `../Monkestation2.0` and
`../Voidcrew` `tgstation.dmb` were read directly: all three are `world bin v516` /
`min compatibility v516 516`, flags `0x61E6050D`, so all take the large-516 profile.

DD facts that need no row: DD has no built-in `.dmm` loader (no `load_map` in the 516
reference; TG's maploader is DM code over `file2text`/regex). `icon2base64` is TG DM code
over `/savefile.ExportText`. The zip built-in (`DM_ZipFile_*`) is an undocumented library
object not in the DM reference.

## Gap table

| item | DD behaviour (own words, short) | rustyond now (file:line) | status | impact | size |
|---|---|---|---|---|---|
| Savefile on disk | `new /savefile(path)` opens or creates a node-tree file and loads it, so data survives reboots | `savefile_vm.rs` opens and creates the file (with directories); handles on one path share one tree; the file is written when the outermost operation ends, through a temporary file renamed over it; `fdel` of an open file deletes its savefiles as dd.exe does, which bounds TG's `icon2base64`; a damaged file is recovered (`_bad_NNN` backup) or read-only as dd.exe decides on first use | done (savefileread, savefileops, savefileedge T19-T23, T43) | TG (persistent scars `data/player_saves/*/scars.sav`, pAI `pai.sav`) | L |
| Savefile binary format interop | Servers moving from DD already have `.sav` files in DD's binary format | `savefile.rs` reads and writes dd.exe's block/node layout and value encoding (`docs/savefile-format.md`); flat files are byte-identical, and each engine reads the other's fixture | done (savefileread, savefileops T8) | TG/SS13 | L |
| Savefile `cd` (relative, absolute, `..`) | settable path. Reads and writes resolve against it | `cd` set/read with dd.exe's dot rule; nodes made by `cd` are saved only once they hold data | done (savefileops T1) | TG (`json_savefile.dm:75`, `sql_message_system.dm:730`) | M |
| Savefile `dir` | list of child node names. Removing an entry deletes the node | one live list per handle that follows `cd`, in string-id order, object directories hidden; `Add`/`+=`/`Remove`/`-=`/`Cut`/`dir[i] = x` edit the file. Order of a file loaded from disk can differ | done (savefileops T2, T12) | TG (legacy prefs import) | M |
| Savefile `eof` | read: whether the node buffer is exhausted. Write 1 seeks to the end, -1 clears the buffer (SetSavefileEOF) | as dd.exe | done (savefileops T1) | TG (`json_savefile.dm:80`) | M |
| Savefile `name`, `byond_version`, `byond_build` | file name. Per-file version vars (TG sets `/savefile/byond_version`) | `name` is the given path (a random hex name for a temporary file); the version vars start at the world default (514 for a pre-515 DMB), take the header on first use, and decide the long-string form | done (savefileops T7, T9) | TG (write only) | S |
| Savefile value encoding | strings, numbers, typepaths (code 3 for tags 08..0B, 20, 26, 3F), images, lists/assoc, objects via `Write()`/`Read()` with a `type` entry. Unknown ref types print "Attempted to write ref type" and store null (Savefile_EncodeValue) | null, text, files, type/proc paths, numbers, lists, alists, matrices, objects, icons and savefiles as dd.exe writes them; images, appearances, clients, pixlocs, vectors and turf reads are diagnosed and null | partial (those types) | TG/SS13 | L |
| `ExportText` | full text format: nested nodes, lists, objects, escaping, base64 file data | `savefile.rs export_text`: dd.exe's escapes, `%.32g` numbers, `filedata(...)` with BYOND's crc and the rsc name of an unchanged file | done (savefileops T3, T10) | TG (`icon2base64`) | M |
| `ImportText` | parses the text form into nodes with DM syntax: paths, `{ }` and indentation blocks, comments; values kept up to an error; returns 1 or 0 | `savefile.rs import_text`: the same grammar, partial values kept on error, `file()` sources | done (savefileedge T1-T15, T26-T40; `import_matches_dd`) | rare | M |
| `Lock`/`Unlock`/`Flush` | real file lock with a success result. Flush writes pending data | `Lock`/`Unlock` return 1 (dd.exe with no competitor, temporary files too), `Flush` writes and returns null (savefileedge T18). No lock between processes | partial (cross-process lock) | rare | M |
| Object dedup and cycles in savefiles | refcounted dedup while writing objects and lists | objects written once per `<<` and referenced by relative path; lists written once per `<<` and referenced as tag 0x0C (directory, offset), cycles included; alists copied as dd.exe does; nesting past 256 is cut with a diagnostic | done (savefilecycle) | rare | L |
| `/database`, `/database/query` | built-in SQLite (open, Execute, NextRow, GetColumn, GetRowData, Columns, RowsAffected, ErrorMsg) | names only (`dispatch.rs:37-41`), type tag 0x24 (`appearance.rs:300-309`). No sqlite dependency | missing | rare (no use in TG, Monkestation or Voidcrew) | L |
| Zip library object | `DM_ZipFile_Open/Close/Extract/Import/Remove/ClearContents` | absent | missing | rare | M |
| DMB header robustness | rejects GEN < 222 and LHS > 516, accepts CRLF-converted files, `#!` line | `expect`/`assert` panics on bad input or `\r` (`binary.rs:66-91`) | missing | rare | S |
| Leading `#` lines vs grid | header skip and grid start agree | `parse_grid`/`parse_grid_runs` skip two lines from byte 0, not `h.base` (`binary.rs:95-97`, `:163-167`) | wrong | rare | S |
| Gating version for classes | ProtoObjLoad uses compat = RHS when 494 <= GEN <= 514, else LHS | gates on `rhs` (`layout.rs:180-214`) | partial | rare | S |
| GEN 514/515 class entries | extra u32 after flags and extra id after var_table when compat >= 0x202 | not read (`layout.rs:497-506`), so later fields desync. 514/515 worlds don't load | wrong | SS13 (worlds built with older dm.exe) | S |
| View and icon_size for GEN < 516 | WorldSettings::Read parses them whenever version > 0xE7 | scans only when `vgen >= 516` (`layout.rs:760`). Older files get 15x15 and 32x32 | wrong | SS13 (old builds) | S |
| View stored as radius | a u16 view below 0x100 is a radius (square of 2r+1). Otherwise high byte = width, low byte = height | heuristic scan for `00 00 H W FF FF` (`layout.rs:14`) misses the radius form | partial | rare | S |
| World block read heuristically | fixed field order after map-additional data (see Quick fixes) | view, icon_size, map_format and client script are found by byte scanning | partial | TG (works on the current build only by heuristic) | M |
| Client script id, small ids | at `7 ids + [id if GEN<368] + 4 + 2*idw + 4 + 5` | offset `4 + 4*idw + 1`, read as u32 (`layout.rs:267-281`) | wrong (unverified) | rare | S |
| `tick_millis == 0` | becomes 1 ms (tick_lag 0.01) | mapped to tick_lag 1.0 (`main.rs:2694-2695`) | wrong | rare | S |
| View shrink to map | flag 0x200 with maxx and maxy both < 22 sets the view to the map size | missing | missing | rare | S |
| Extended mobtype sight | the u32 is the real `sight` (above bit 7: SEE_PIXELS, SEE_THRU, SEE_BLACKNESS) | uses `sf & 0x7f` and drops the u32 (`layout.rs:589-602`) | wrong | SS13/client | S |
| Non-extended mobtype vision | defaults see_in_dark 2. see_invisible from bit 1 | not stored | unverified | rare | M |
| String length caps | no cap | 0x40000 per string in discovery (`binary.rs:143,151`), 1<<22 in layout (`layout.rs:340`). Longer strings silently cut the table | wrong | rare | S |
| Truncated grid | errors on overflow or EOF | `while got < total` spins forever on dup 0 past EOF (`binary.rs:107-113`) | wrong | rare | S |
| String CRC and ANSI conversion | checks NQCRC at GEN >= 468. Converts non-UTF-8 strings from ANSI to UTF-8 | neither (raw bytes) | missing | SS13 (non-ASCII literals) | M |
| Class fields dropped | desc, text, maptext id, suffix, verb and proc arrays, flags_hi, id at +0x4A | read and discarded (`layout.rs:381` and nearby) | missing | SS13/client | M |
| Class transform and colour matrix | 6 f32 and 20 f32 per class when the flag bytes are set | sizes skipped, values dropped (`layout.rs:393-399`) | missing | client | M |
| Large-id built-in overrides (plane, alpha, color, ...) | DD has no fixed class fields for these. They are in override or var lists, flags_hi, or the matrix blocks | overrides are applied generically (`main.rs:2000-2017`). Transform, colour and flags_hi are lost. The RUNTIME-STATUS item is out of date | unverified | client | M |
| `+0x54` class list | var_overrides id array | read as var_table and used only by the wire defaults (`main.rs:2262`) | partial | client | M |
| Grid third id | an underlay id array baked into the turf appearance | ignored | missing | rare | M |
| Map-additional checks | bounds-checks the cell cursor and instance id. Slot 0xFFFF is a dummy when count > 0xFFFF | no checks | partial | rare | M |
| World settings fields | client type, image type, cache_lifespan (default 30), hub, hub_password, status, version, visibility and similar | not read | missing | SS13 (`world.hub`, `world.status` reads) | L |
| icon_size and map_format version gates | the icon_size pair needs LHS >= 0x1C7. Otherwise 32x32 with map_format 0x8000 | always assumed present. The default map_format is 0 | partial | rare | M |
| Header flag bits | bits 1, 16, 17, 29 and 0x40/0x100/0x200 have meanings | only bits 30 and 31 are used | partial | rare | M |
| Proc flag bits 3 and 4 | feed a third field (verb src or access) when the byte is < 0x80 | only 0x04 (waitfor) is used | partial | SS13 (verbs) | M |
| DMB cache-file table | read sequentially after the world block. Count 0 is legal. Missing entries are logged as "Missing or invalid %s file (n/m resource files found)" and loading goes on | scanned back from EOF. Every key must be in the RSC, else the whole `Resources::open` fails. An empty table always fails (`resources.rs:64-87`) | wrong | SS13 (stale or partial `.rsc`) | S |
| RSC encrypted entries | cache flag 0x800 plus kind bit 7: CRC and data run through Scrypt (seed 0x45DD0BA6) | read raw (`resources.rs:38-41`, `net/resource.rs:186`) | missing | rare | M |
| `.dyn.rsc` lifecycle | opened next to the dmb (temporary when cache_lifespan is 0). Runtime resources are appended. Garbage is purged by lifespan with size clamps (CacheCleanGarbageLifespan). A temporary `.flash.rsc` too | read-only as extra net records (`main.rs:70-85`). Runtime resources stay in memory (`icons.rs` `DYNAMIC_RESOURCE`) and are lost at reboot | partial | rare (affects only re-download after reboot) | M |
| Corrupt RSC | copied to `buggy.rsc`, cache truncated and reloaded | "invalid RSC entry" error, resources unavailable | missing | rare | M |
| DMI uncompressed `tEXt` Description | OpenDream accepts tEXt as well as zTXt. DD unverified | only `compressed_latin1_text` (`icons.rs:476`) | unverified | rare | S once confirmed |
| Non-PNG icon files (BMP, JPG, GIF incl. animated) | usable as icons | PNG only (`icons.rs:468`) | missing | rare | M |
| DMI parse leniency | dirs other than 1/4/8, sheet not divisible, bad numbers | each is a hard error that loses the icon (`icons.rs:458-505`) | unverified | rare | M |
| DMI state names with `"` or `\` | escaped in metadata | not unescaped on read or escaped on write (`icons.rs:189, 421-425`) | unverified | rare | S once pinned |
| DMI writer sheet layout | DD's atlas column count | smallest square grid (`icons.rs:216`). md5 and base64 of exported icons may differ | unverified | TG (`icon2base64` asset hashes) | M |

Checked OK: 32. DMB: header text, `#` skipping in `parse_header`, LHS/RHS defaulting, bit 30
large ids, bit 31 extra u32, grid run shape, total_string_bytes, the 88-byte large class entry
with its +4/+24/+80 growth, the 56-byte narrow entry, mobtype framing, string length chain and
XORJUMP9 keyed from `base`, the GEN >= 468 hash skip, lists, procs (including the GEN >= 224 id
and the flags >= 0x80 tail), vars, the GEN >= 512 vars trailer, sb7, instances,
map-additional framing, world block id order, tick to tick_lag, packed view decode, section
order. RSC: allocation-block framing and free-chunk skip, entry header (kind, crc, three u32,
NUL name), cache-table key order. DMI: zTXt `Description` with `# BEGIN DMI`; width and
height; state, dirs, frames, movement and delay; other keys (`loop`, `rewind`, `hotspot`) kept
verbatim; PNG without metadata as one state; tRNS and grey expansion. Savefile: `istype` and
typing, and the icon `ExportText` shape TG's `icon2base64` splits.

## Quick fixes

- `src/binary.rs:parse_grid` and `parse_grid_runs`: set `r.p = h.base`, then skip two `\n`
  lines, instead of searching from byte 0. Evidence: DMB_ReadWorldHeader skips `#` lines before
  `world bin`.
- `src/binary.rs:parse_header`: return `Result` instead of panicking. If the byte after the GEN
  digits is `\r`, rebuild the buffer with `\r\n` turned into `\n` before parsing. Reject GEN <
  222 and LHS > 516 with a message. Evidence: DMB_ReadWorldHeader and DMB_ReadHeaderVersions.
- `src/format/layout.rs:parse_classes`: compute `compat = if (494..=514).contains(&vgen) { rhs }
  else { lhs }` and gate the optional maptext, transform and colour fields on it, not on
  `rhs`. Evidence: ProtoObjLoad (LoadDMB_BuildTypeTree).
- `src/format/layout.rs:parse_classes` (generic branch, about lines 497-506): when `compat >=
  0x202`, read one extra u32 after the flags word and one extra id after `var_table`.
  Evidence: ProtoObjLoad. This lets 514/515-built worlds load.
- `src/format/layout.rs:compute_layout` world block: parse in DD's fixed order instead of
  scanning. After `map_add_end`: 7 ids, one more id if GEN < 368, u32 tick, client-type id,
  image-type id, two u16 if LHS >= 0x203, u8, u8, u16 if GEN > 0x19E, u8, id (client script),
  u16 n then n ids, u16 view, then the trailing ids, icon size (u16 w, u16 h, if LHS >= 0x1C7,
  else 32x32 with map_format 0x8000) and u16 map_format. Apply it for every GEN > 0xE7, not
  just 516. Evidence: WorldSettings::Read and DMB_ReadWorldSettingsBlock. Covers four rows:
  GEN < 516, the radius form, the small-id script offset and the map_format default.
- View decode in the same place: if `view < 0x100`, width = height = 2*view+1. Otherwise width
  = `view >> 8` and height = `view & 0xFF`. Evidence: WorldSettings::Read.
- `src/format/layout.rs:compute_layout`: after the view, if header flags & 0x200 and the grid
  width and height are both < 22, set the view to the map size. Evidence:
  DMB_ReadWorldSettingsBlock.
- `src/main.rs:2694`: `tick_lag = max(tick_millis, 1) as f32 / 100.0` (0 gives 0.01, not 1.0).
  Evidence: DMB_ReadWorldSettingsBlock clamps 0 to 1.
- `src/format/layout.rs` mobtype loop (lines 589-602): for an extended entry take `sight =
  sight_flags_ex` (the u32) with bit 7 meaningless, and widen `MobVision.sight` to u32, so
  SEE_PIXELS, SEE_THRU and SEE_BLACKNESS survive. Evidence: mobtype read in
  LoadDMB_BuildTypeTree. Needs a byte-diff probe with `sight = SEE_PIXELS` to pin.
- `src/binary.rs:143,151` and `src/format/layout.rs:340`: remove the per-string caps (0x40000
  and 1<<22), or raise them to the section size, so a long string doesn't silently truncate the
  table. Evidence: ProtoStrLoad (LoadDMB_ReadStrings) has no cap.
- `src/binary.rs:107-113` and the matching loop in `parse_grid_runs`: stop and fail when
  `r.p >= data.len()`, or when a run has dup 0 and nothing else is left. Evidence: DMB_ReadMapCells
  errors on overflow or EOF.
- `src/format/resources.rs:Resources::open`: accept an empty table (the last `id_size` bytes
  are 0 and count is 0). When no candidate has every key in the RSC, take the count whose
  table ends exactly at EOF, map missing keys to "no resource", and print DD's
  "Missing or invalid %s file (%u/%u resource files found)" warning instead of failing all
  resources. Evidence: DMB::ReadCacheFiles.

## Open questions

- Does dd.exe read a `tEXt` (uncompressed) DMI `Description`, and does it unescape `\"` in
  state names? Probe: a hand-made PNG, then `icon_states()`.
- DD's DMI writer atlas width (`fcopy(icon)` of a 5-state icon, then compare bytes).
- What `Lock()` returns with a competing lock (another process). Without one it is 1.
- Whether the large-516 `flags_hi`, transform and colour blocks carry `plane`, `alpha`,
  `color` and `blend_mode` class defaults. Probe: a large-id DMB (TG-sized, or flags bit 30)
  with one class setting each, read back with `initial()`.
- A dm.exe 515 compile to confirm the compat >= 0x202 class fields.
