# Savefiles (`/savefile`)

How dd.exe 516.1667 stores savefiles, as rustyond implements it
(`src/runtime/savefile.rs` for the tree, the file and the text form;
`src/runtime/savefile_vm.rs` for the DM side). Everything here was read off
files dd.exe wrote (`tools/scripts/savdump.py FILE` decodes one) and is checked
by the `savefileread` and `savefileops` probes.

## File

A run of blocks, each `u32 size, u8 used`, then `size` bytes. dd.exe rewrites a
node by freeing its block (`used = 0`) and appending a new one, so a file has
holes and nodes in any order. rustyond writes a compact file (no holes, root
first) when an operation ends (see "Buffers and paths"); dd.exe reads it the
same.

The first used block is the 16-byte header:

| word | value |
|---|---|
| `u32` | 516 |
| `u32` | 295, or 515 when the file's first data already used the long string form |
| `u32` | 0, or 515 likewise |
| `u16, u16` | `byond_version`, `byond_build` of the handle that wrote the first data |

dd.exe writes the header with the file's first data and never again, so later
changes (a long string, a new `byond_version`) don't reach it. An empty
savefile is a 0-byte file: `new /savefile(path)` creates it (and its
directories) on open.

Every other used block is one node: `u32 id, u32 parent` (root: id 0, parent
`0xFFFFFFFF`), `u8 name length, name`, `u32 data length, data`. Name and data
are each XOR-scrambled: the key starts at `0x53` (name) or `0x3A` (data) and
grows by 9 per byte. A loaded node's children are listed by node id.

## Values in a buffer

A node's data is a sequence of values, each a tag byte and its payload:

| tag | value | payload |
|---|---|---|
| 0 | null | none |
| 1 | text | string |
| 2 | file | `u32 length, u32 crc, u8 type, string name`, the bytes |
| 3 | type or proc path | string (`/obj/item`) |
| 4 | number | `f32` |
| 0x0B | object | string: the object's directory, relative to this node (`.0`, `../../.1`) |
| 0x0C | a list written earlier in the same `<<` | string: the directory holding it, relative to this node (`""` for this one); `u32`: the offset of its tag in that buffer. `ExportText` shows `object("",6)` |
| 0x0D | `/list` | segments (below) |
| 0x0F | `/matrix` | 6 `f32` |
| 0x12 | `/alist` | `u32 count`, then key, value pairs |

A savefile stored in a savefile is a file of type 7 (`.sav`) holding its bytes;
reading it gives that file (a cache resource), which `new /savefile(x)` opens as
a temporary copy.

A string is `u16 length` and the bytes. 65535 bytes or more: `0xFFFF, u32
length`, unless the handle's `byond_version` is 1..514, which cuts the text to
65535 bytes. dd.exe reads every string as `u16 length` and the bytes up to the
first NUL, so the long form reads back as its first bytes (`\xFF\xFF`) or empty.
rustyond does the same.

The file type byte comes from the extension, as dd.exe wrote it for each one
(savefileedge T41): 1 mid/midi/mod/s3m/xm/it/oxm, 2 wav/ogg/raw/wma/aiff/mp3,
3 dmi, 5 bmp, 6 png, 9 zip, 10 rsc, 0x0B jpg/jpeg, 0x0D gif, 0x0E ttf/otf, and 0
for anything else (dmm, sav, txt, json, ...). A cache entry made at run time
has no name: an icon is 3 and another PNG 6. The crc is BYOND's: CRC-32
shifted MSB first, polynomial `0xAF`, starting at `0xFFFFFFFF`, no final XOR
(the same value keys the `.rsc`). dd.exe's cache is keyed by contents, so a
file whose bytes match a file in the world's `.rsc` takes that file's name (an
unchanged `icon('a.dmi')`, `fcopy_rsc` of one); any other `file("x")` is named
by its full Windows path (`C:\...\x`).

Within one `<<` (and the `Write()`s it causes) a list is written once; a later
reference to it, a list inside itself included, is a tag 0x0C entry, and
reading gives the same list back. Separate `<<`s write separate copies, and
alists are always copied (savefilecycle).

A `/list` is alternating segments, starting with a plain one (possibly empty):
items without a value, items with one, and so on. A segment is `u32 count, u8
more`, where `count` is its length plus one when another segment follows. The
item that opens a segment is written just before that segment's header, so a
plain segment ends with the first key of the next one and a valued segment
starts with the value of that key. `list(7, "a" = 1, "b" = 2, 8, 9)`:

```
0d | 02 00 00 00 01 | 7 "a" | 03 00 00 00 01 | 1 "b" 2 8 | 02 00 00 00 00 | 9
```

## Objects

Writing an object makes a directory `.N` (the first free number) under the
node being written and stores `object(".N")`. The directory gets `type`, then
the object's `Write()` runs with `cd` there. The default `Write()` writes every
var that differs from its compile-time value into a directory of its name:
declared vars first (not tmp, global, static or const: the DMB var_list flag is
0), then built-in vars, skipping `type`, `vars`, `verbs`, `contents`, `loc`,
`x/y/z` (except on turfs), `appearance` and empty `overlays`-style lists.
Within one `<<` (and every `Write()` it causes) an object already written is
stored as a path to its first directory, which also ends cycles. Rewriting a
buffer drops its old `.N` directories. `.N` directories are left out of `dir`.

Reading creates the object of `type` with `New()` called with one null
argument, then runs `Read()` with `cd` in its directory; the default reads each
saved var that has a directory. An undefined type prints `Warning: type read
from file (/x) is not defined` and reads null. An icon is an `/icon` object
whose `icon` buffer is the DMI file.

## Buffers and paths

- `cd` is the current directory; setting it creates the node in memory (it
  shows in `dir` and `ExportText`) but it reaches the disk only once it or a
  child holds data. In a path, `/` starts at the root, `.` stays and each
  further dot of a segment goes up one level (`..`, `...`).
- `F << v` writes at the buffer position; the first write after `cd`, a read
  or `eof = 1` from reading replaces the buffer. `F >> v` reads the next
  value; at the end it gives null. `eof` is 1 at the end (or with no buffer);
  setting it 1 seeks to the end, 0 rewinds, -1 empties the buffer.
- `F["path"] << v` / `>> v` (and `F["path"] = v`, `v = F["path"]`) work on
  that buffer from its start and leave `cd` and the position alone.
- `dir` is one live list per handle: it shows the current directory's
  children (following `cd`), ordered by the id of each name in the string
  table (the DMB's strings first, in DMB order, then names made at run time).
  `Add()`, `+=` (a path such as `"a/b"` makes both levels), `Remove()`, `-=`,
  `Cut()` and `dir[i] = "new"` (a rename) edit the file. `for (d in F.dir)`
  walks a copy. `ExportText` lists children in creation order instead, and a
  new child takes the slot of a removed one there.
- `byond_version`/`byond_build` start at the world's `/savefile` default, else
  514 for a DMB with `min compatibility` below 515, else 0. A new value is
  taken when it is 0 or not below the current one. On first use of a handle the
  file's header replaces them.
- `Lock()` and `Unlock()` return 1 (a temporary savefile too), `Flush()` null.
- Setting `cd` to anything but text (null, a number, a list) leaves it.
- `fdel` of a file that is open deletes every savefile object open on it (the
  vars holding them read null); a `new /savefile` afterwards starts a new file.
  This is what bounds /tg/station's `icon2base64`, which reopens ten rotating
  dummy files.
- dd.exe writes to disk lazily (on `Flush`, or when another savefile is used);
  rustyond writes when the outermost `<<`, `ImportText`, `dir` edit or
  `eof = -1` ends, through a temporary file renamed over the old one, so the
  disk is never behind dd.exe's.

## Damaged files

A file that is not a whole savefile is reported (`BUG: Ccorrupt or invalid
savefile 'name'`) on its first use (savefileedge T19-T21):

- If its 16-byte header block was read (a file cut short, say), or the first
  use is a write and the file at least starts with a block header, dd.exe
  recovers it: the file is renamed `<name>_bad_NNN.sav` (the first free
  number), the text of what could be read is written to `<name>_bad_NNN.txt`
  (CRLF), and the handle goes on with that, on a new empty file.
- Otherwise (garbage read first, a file of one or two bytes) the file is
  read-only: reads give null, `<<` and `dir` edits raise `savefile is
  read-only` and the file is kept. `ImportText` and `eof = -1` still write it.

A `cd` alone is not a first use. dd.exe's choice between the two also depends
on state rustyond can't see: inside one long-running proc that had used other
savefiles, it once recovered a garbage file whose first use was a read.

## Text form

`ExportText(path)` prints the node and everything under it, one node per line:
tabs for depth below the exported node, the escaped name (a backslash before
space, tab, `=`, `"`, `,` and `\`), then ` = ` and the values joined by `,`
when the buffer is not empty. The exported node itself prints `.` for its name,
or only the newline when it has no data. Values: numbers as C `%.32g` of the
float (`0.3333333432674407958984375`), strings quoted with `\"`, `\\`, `\n`,
`\[`, `\]` escaped, paths bare, `null`, `list(...)`/`alist(...)` with `k = v`,
`object("path")`, `matrix(a,b,c,d,e,f)`, and files as
`filedata("name=a.dmi;length=N;crc32=0x...;encoding=base64",{"\n<base64, 76 per line>\n"})`.
In the name, characters other than letters, digits, `.`, `-` and `_` are `%xx`
(`:` is `%3a`); `ext=.dmi;` follows when the name has no extension (or is
empty).

`ImportText(path, text)` (text, or a `file()` to read) parses that form with
DM's syntax, starting in `path` (savefileedge, `import_matches_dd`):

- A node is `name = value, value, ...`, ended by a line end or `;`. The name
  is a path (`a/b`, `/abs/x`, `..`, `.`; each named step is created); a line
  starting with `=` sets the current node. Deeper indentation (tabs or
  spaces) or `{ }` holds the children; inside `{ }` indentation means nothing,
  so a `{` on its own line opens a block of the current node.
- Values: numbers (`-3`, `1.5e+10`, `3.`, `0x10`, `1.#INF`, `inf`; not `.5`,
  `+3` or `-inf`), `null` (also `nan`), strings `"..."` and `{"..."}`, paths,
  `list(...)`, `alist(...)`, `object("p")`, `object("p",N)`, `matrix(...)`,
  `filedata(...)`. `//` and `/* */` are comments.
- It returns 1, or 0 on an error (`BYOND Error: failed to parse savefile text
  at ...` on stderr). Every value read before the error stays and is saved,
  including a list or string cut short (`bad = list(` stores `list()`), and
  parsing stops there.

## Not matched yet

- `dir` order for a file loaded from disk: dd.exe interns the names as it
  reads the blocks, rustyond when it first lists them, so runtime-made names
  can order differently.
- A temporary savefile's own path: dd.exe puts it in the BYOND cache folder
  (a savefile stored in a savefile shows that path as its name), rustyond keeps
  it in memory under an 8-digit hex name.
- A second handle opened on a file another live handle has open shares the
  tree, but dd.exe's first `F["path"]` on such a handle resolves the first
  component to the root; rustyond frees a handle only on `del` or `fdel` (dd.exe
  also when nothing refers to it), so it can't tell when dd.exe would have
  closed the first one, and doesn't copy that.
- Text with bytes that are not UTF-8 (the long-string read gives `\xFF\xFF`)
  becomes U+FFFD in rustyond.
- Turfs read from a savefile, appearances, images, clients, pixlocs and
  vectors report a `[rustyond]` diagnostic and store or read null. A value
  nested more than 256 deep (an alist inside itself) is cut there with a
  `[rustyond]` diagnostic.
- Node names longer than 255 bytes: rustyond cuts them to 255 bytes on a
  character boundary; dd.exe's handling was not pinned down.
- A `.ddmi` file is converted on load by dd.exe (type 3), stored as is by
  rustyond. Two runtime files with the same bytes share the first one's name in
  dd.exe's cache; rustyond names each by its own path.
- Real file locking between processes (`Lock()` always succeeds).
- What else raises the header's read versions (an `alist` does not by
  itself), and whether `byond_version` below 516.1660 turns `alist`s into lists.
