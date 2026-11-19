# Network protocol reference — Fugue

`toomykins/fugue` (Unlicense, https://github.com/toomykins/fugue) is a native BYOND
client with one decoder per s2c message under `proto/`. It is the best available
behavioural reference for the desktop wire; check its layouts against a real
dd.exe capture before relying on a field.

This note records only the message grammar Rustyond needs, so the code has a
cited source rather than guesses. It is a behaviour summary, not copied code.

## Framing and ordering

- s2c: `[type u16 BE][len u16 BE][body]`.
- 0x0007 and 0x0008 share **one** object-update grammar, `proto/g3_inview.cpp`.
  Counts are **u8**, not u16/u32.
- `0x0061` (map refresh) arms a footprint; the following `0x0020` consumes it.
- Appearances (`0x0026`) must be published before anything references their ids.

## 0x0008 / 0x0007 object arrays

Ten counted arrays, in this order; every record starts `[id u32][key u16]`:

| # | Array | Payload after the record header |
|---|---|---|
| 1 | `new` | none (bare records) |
| 2 | `pos` | `x u16, y u16, z u16` |
| 3 | `bind` | `other u32` |
| 4 | `dir` | `dir u8` |
| 5 | `appearance` | `appid u32` |
| 6 | `pixel` | four `s16` |
| 7 | `bounds` | four `s16` |
| 8 | `step` | `s16, s16, u32` |
| 9 | `visContents` | `u16` count, then `[type u8][value u32]` |
| 10 | `particles` | `u32 particleID`; if not `0xffff`, `u16` len + block, then generators |

Arrays 6–10 are present only while bytes remain; a body may stop after array 5.
`0x0007` prefixes this with `[flags u8]` and optional eye/vision fields.

`id` is a record identity that later arrays reuse; `key` is the generation.
Using `0` for every object makes DreamSeeker treat them as one atom.

## 0x003e bounds

Twelve u16: `maxX, maxY, winW, winH, ?, ?, viewW, viewH, …`. `winW/winH` are the
map window in tiles and drive the refresh footprint; do not substitute the view.

## 0x0061 / 0x0020 refresh pair

- `0x0061`: `[originX u16][originY u16][z u16]` then wide RLE cells of turf
  appearance ids. Full refresh every time.
- `0x0020`: wide RLE of **area indices** (not appearance ids) for the footprint
  armed by the refresh, then `[count u16]` × `[index u32][appid u32]` binds.

Both use `lastID = 0xffff` and a run marker `0xffffffff`; the first cell of a run
is emitted only when the value changes.

## 0x0009 / 0x0024 / 0x0038

- `0x0009`: `[ref u32][appid u32][pad]` binds a **mob** record (the self/player).
- `0x0024`: same shape, binds an **obj** record.
- `0x0038`: `[appid u32]` + 1–4 `u16`; rebinds the client flyweight.

## 0x0026 appearance

`[appid u32][name cstr][suffix cstr][icon_res u32][icon_state cstr][text cstr]`
`[maptext cstr][w u16][h u16][x s16][y s16][dir u8][appearance_flags u32]`
three `[tag u8 (+ id u32 iff tag==2)]`, `[icon_ref u32]`,
`[nverbs u16][u16…]`, `[noverlays u16][u32…]`, `[nunderlays u16][u32…]`,
`[layer f32][screen_loc cstr][vars_mask]` then per-bit payloads.

The captured `world.rs` templates are a subset of this; they remain the
byte-exact fixtures for the minimal world.
