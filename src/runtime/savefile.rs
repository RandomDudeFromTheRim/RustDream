//! BYOND savefiles (`/savefile`): the node tree, dd.exe's binary `.sav` layout,
//! the value encoding inside node buffers, and the `ExportText`/`ImportText`
//! text form. Nothing here touches the VM; `savefile_vm.rs` binds it to DM.
//!
//! The layout is documented in `docs/savefile-format.md` and was read off files
//! dd.exe 516.1667 writes (`tools/scripts/savdump.py` decodes one):
//!
//! * The file is a run of blocks: `u32 size, u8 used` then `size` bytes. Free
//!   blocks (`used == 0`) are holes left by rewrites and are skipped.
//! * The first used block is a 16-byte header: `u32 516`, then `u32 295, u32 0`
//!   (`515, 515` when the file's first write already needed the long string
//!   form), then `u16 byond_version, u16 byond_build` (the compatibility vars).
//! * Every other used block is one node: `u32 id, u32 parent id` (root: id 0,
//!   parent `0xFFFFFFFF`), `u8 name length, name`, `u32 data length, data`.
//!   Name and data are each XOR-scrambled with a key that starts at `0x53`
//!   (name) or `0x3A` (data) and grows by 9 per byte.
//! * A node's data is a sequence of tagged values (`Value`).

use std::fmt::Write as _;

const NAME_SEED: u8 = 0x53;
/// A removed child's slot in its parent's table.
const GONE: usize = usize::MAX;
const DATA_SEED: u8 = 0x3A;
/// dd.exe's header words when nothing newer than its base format is stored.
const HEADER_FORMAT: u32 = 516;
const BASE_READ_VERSION: u32 = 295;
fn scramble(bytes: &mut [u8], seed: u8) {
    let mut key = seed;
    for b in bytes {
        *b ^= key;
        key = key.wrapping_add(9);
    }
}

/// One directory of the tree: a name, a buffer of encoded values and children.
#[derive(Clone, Debug, Default)]
pub(crate) struct Node {
    pub(crate) name: String,
    pub(crate) data: Vec<u8>,
    pub(crate) parent: Option<usize>,
    pub(crate) children: Vec<usize>,
    pub(crate) live: bool,
    /// Written to disk. A directory reached only by `cd` (or a read) exists in
    /// memory, as dd.exe's `dir` shows, but is saved only once it or one of its
    /// children holds data (DM reference, savefile `cd`).
    pub(crate) persist: bool,
}

/// A savefile's directory tree. Node 0 is the root.
#[derive(Clone, Debug)]
pub(crate) struct Tree {
    pub(crate) nodes: Vec<Node>,
    pub(crate) read_version: u32,
    pub(crate) read_version2: u32,
    /// `byond_version | byond_build << 16` as stored in the header: the
    /// setting of the handle that wrote the file's first data.
    pub(crate) compat: u32,
    /// The header is on disk. dd.exe writes it with the file's first data and
    /// does not rewrite it later, so a later raise of the read versions stays
    /// in memory only.
    pub(crate) header_written: bool,
}

impl Default for Tree {
    fn default() -> Self {
        Tree::new()
    }
}

impl Tree {
    pub(crate) fn new() -> Self {
        Tree {
            nodes: vec![Node { live: true, ..Node::default() }],
            read_version: BASE_READ_VERSION,
            read_version2: 0,
            compat: 0,
            header_written: false,
        }
    }

    pub(crate) fn child(&self, node: usize, name: &str) -> Option<usize> {
        self.nodes[node].children.iter().copied().find(|&c| c != GONE && self.nodes[c].name == name)
    }

    /// The child called `name`, created if missing. A new child takes the
    /// first slot a removed one left in its parent, so it lists where that one
    /// did (dd.exe's child table reuses freed slots).
    pub(crate) fn ensure_child(&mut self, node: usize, name: &str) -> usize {
        if let Some(c) = self.child(node, name) {
            return c;
        }
        let id = self.nodes.len();
        self.nodes.push(Node { name: name.to_owned(), parent: Some(node), live: true, ..Node::default() });
        let children = &mut self.nodes[node].children;
        match children.iter().position(|&c| c == GONE) {
            Some(slot) => children[slot] = id,
            None => children.push(id),
        }
        id
    }

    pub(crate) fn lookup(&self, path: &[String]) -> Option<usize> {
        path.iter().try_fold(0, |node, name| self.child(node, name))
    }

    pub(crate) fn ensure(&mut self, path: &[String]) -> usize {
        path.iter().fold(0, |node, name| self.ensure_child(node, name))
    }

    /// Live children, in table order.
    pub(crate) fn children(&self, node: usize) -> Vec<usize> {
        self.nodes[node].children.iter().copied().filter(|&c| c != GONE).collect()
    }

    pub(crate) fn remove(&mut self, node: usize) {
        if node == 0 {
            return;
        }
        if let Some(parent) = self.nodes[node].parent {
            for c in &mut self.nodes[parent].children {
                if *c == node {
                    *c = GONE;
                }
            }
        }
        let mut stack = vec![node];
        while let Some(n) = stack.pop() {
            self.nodes[n].live = false;
            stack.extend(self.nodes[n].children.iter().copied().filter(|&c| c != GONE));
        }
    }

    /// Replace a node's buffer. Rewriting a buffer drops the object
    /// directories (`.0`, `.1`, ...) its old values pointed at (dd.exe).
    pub(crate) fn clear_data(&mut self, node: usize) {
        self.nodes[node].data.clear();
        for c in self.children(node) {
            if is_hidden(&self.nodes[c].name) {
                self.remove(c);
            }
        }
        self.nodes[node].persist = true;
    }

    /// The first `.N` name not used by a child of `node`.
    pub(crate) fn free_object_name(&self, node: usize) -> String {
        (0..)
            .map(|i| format!(".{i}"))
            .find(|name| self.child(node, name).is_none())
            .unwrap_or_default()
    }

    /// Read a dd.exe savefile. An empty file is a new, empty tree. A damaged
    /// file gives what could be read before the damage.
    pub(crate) fn parse(bytes: &[u8]) -> Result<Tree, Damaged> {
        let mut tree = Tree::new();
        if bytes.is_empty() {
            return Ok(tree);
        }
        let mut pos = 0usize;
        let mut first = true;
        let mut damage: Option<&'static str> = None;
        // (file id, parent id, name, data), in file order.
        let mut records: Vec<(u32, u32, String, Vec<u8>)> = Vec::new();
        while pos < bytes.len() {
            if pos + 5 > bytes.len() {
                damage = Some("truncated block header");
                break;
            }
            let size = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
            let used = bytes[pos + 4];
            let start = pos + 5;
            let Some(end) = start.checked_add(size).filter(|&e| e <= bytes.len()) else {
                damage = Some("block runs past the end");
                break;
            };
            if used > 1 {
                damage = Some("corrupt block header");
                break;
            }
            pos = end;
            if used == 0 {
                continue;
            }
            let block = &bytes[start..end];
            if first {
                if size != 16 {
                    damage = Some("savefile version is too old");
                    break;
                }
                first = false;
                let word = |i: usize| u32::from_le_bytes(block[i * 4..i * 4 + 4].try_into().unwrap());
                tree.read_version = word(1);
                tree.read_version2 = word(2);
                tree.compat = word(3);
                tree.header_written = true;
                continue;
            }
            let name_end = 9 + block.get(8).map_or(0, |&n| n as usize);
            let data_len = block
                .get(name_end..name_end + 4)
                .map_or(usize::MAX, |b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
            let data_start = name_end + 4;
            if block.len() < 13 || data_len == usize::MAX || block.len() - data_start < data_len {
                damage = Some("corrupt node record");
                break;
            }
            let id = u32::from_le_bytes(block[0..4].try_into().unwrap());
            let parent = u32::from_le_bytes(block[4..8].try_into().unwrap());
            let mut name = block[9..name_end].to_vec();
            scramble(&mut name, NAME_SEED);
            let mut data = block[data_start..data_start + data_len].to_vec();
            scramble(&mut data, DATA_SEED);
            records.push((id, parent, String::from_utf8_lossy(&name).into_owned(), data));
        }
        // dd.exe lists a loaded node's children by node id, whatever order the
        // blocks are in.
        records.sort_by_key(|r| r.0);
        // Map file ids to arena slots; the root keeps slot 0.
        let mut slot_of: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
        for (id, parent, name, data) in &records {
            if *id == 0 && *parent == u32::MAX {
                tree.nodes[0].data = data.clone();
                tree.nodes[0].persist = true;
                slot_of.insert(0, 0);
                continue;
            }
            if slot_of.contains_key(id) {
                continue; // "Duplicate file node": the first copy wins.
            }
            slot_of.insert(*id, tree.nodes.len());
            tree.nodes.push(Node { name: name.clone(), data: data.clone(), live: true, persist: true, ..Node::default() });
        }
        for (id, parent, _, _) in &records {
            if *id == 0 && *parent == u32::MAX {
                continue;
            }
            let Some(&slot) = slot_of.get(id) else { continue };
            if tree.nodes[slot].parent.is_some() || slot == 0 {
                continue;
            }
            // An unknown or circular parent is reattached to the root, as dd.exe
            // repairs it.
            let parent_slot = slot_of.get(parent).copied().filter(|&p| p != slot).unwrap_or(0);
            tree.nodes[slot].parent = Some(parent_slot);
            tree.nodes[parent_slot].children.push(slot);
        }
        match damage {
            None => Ok(tree),
            Some(why) => Err(Damaged { why, header_read: !first, recovered: tree }),
        }
    }

    /// The bytes dd.exe would read back as this tree. Nothing saved: an empty file.
    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        let mut keep = vec![false; self.nodes.len()];
        fn mark(tree: &Tree, n: usize, keep: &mut [bool]) -> bool {
            let mut any = tree.nodes[n].persist;
            for c in tree.children(n) {
                any |= mark(tree, c, keep);
            }
            keep[n] = any;
            any
        }
        if !mark(self, 0, &mut keep) {
            return Vec::new();
        }
        keep[0] = true;
        let mut out = Vec::new();
        let block = |payload: &[u8], out: &mut Vec<u8>| {
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.push(1);
            out.extend_from_slice(payload);
        };
        let mut header = Vec::with_capacity(16);
        for w in [HEADER_FORMAT, self.read_version, self.read_version2, self.compat] {
            header.extend_from_slice(&w.to_le_bytes());
        }
        block(&header, &mut out);
        // File ids: the root is 0, the rest numbered in tree order.
        let mut file_id = vec![u32::MAX; self.nodes.len()];
        let mut order = Vec::new();
        let mut stack = vec![0usize];
        while let Some(n) = stack.pop() {
            file_id[n] = order.len() as u32;
            order.push(n);
            for c in self.children(n).into_iter().rev() {
                if keep[c] {
                    stack.push(c);
                }
            }
        }
        for n in order {
            let node = &self.nodes[n];
            let mut payload = Vec::with_capacity(13 + node.name.len() + node.data.len());
            payload.extend_from_slice(&file_id[n].to_le_bytes());
            let parent = node.parent.map_or(u32::MAX, |p| file_id[p]);
            payload.extend_from_slice(&parent.to_le_bytes());
            let mut name = clip_name(&node.name).into_bytes();
            payload.push(name.len() as u8);
            scramble(&mut name, NAME_SEED);
            payload.extend_from_slice(&name);
            payload.extend_from_slice(&(node.data.len() as u32).to_le_bytes());
            let mut data = node.data.clone();
            scramble(&mut data, DATA_SEED);
            payload.extend_from_slice(&data);
            block(&payload, &mut out);
        }
        out
    }
}

/// A file that is not a whole savefile.
#[derive(Debug)]
pub(crate) struct Damaged {
    pub(crate) why: &'static str,
    /// The 16-byte header block was read; dd.exe then always recovers the file.
    pub(crate) header_read: bool,
    /// The nodes read before the damage.
    pub(crate) recovered: Tree,
}

/// Object directories (`.0`) are left out of `dir` (dd.exe).
pub(crate) fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// BYOND's file checksum as stored with a savefile's files: a CRC-32 shifted
/// MSB first with polynomial `0xAF`, starting from `0xFFFFFFFF`, no final XOR
/// (checked against dd.exe in `crc_matches_dd`).
pub(crate) fn byond_crc(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        std::array::from_fn(|i| {
            (0..8).fold((i as u32) << 24, |c, _| if c & 0x8000_0000 != 0 { c << 1 ^ 0xAF } else { c << 1 })
        })
    });
    data.iter().fold(u32::MAX, |c, &b| c << 8 ^ table[((c >> 24) as u8 ^ b) as usize])
}

/// A file stored in a savefile buffer (dd.exe tag 2): a cache resource.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Resource {
    pub(crate) name: String,
    /// dd.exe's resource type byte (`file_type_of`): 3 = .dmi, 6 = .png, ...
    pub(crate) kind: u8,
    pub(crate) data: Vec<u8>,
}

/// A decoded buffer value.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Null,
    Num(f32),
    Str(String),
    /// A type path (`/obj/item`) or proc path.
    Path(String),
    Res(Resource),
    /// A `/list`: items with their associated values.
    List(Vec<(Value, Option<Value>)>),
    Alist(Vec<(Value, Value)>),
    /// A reference to an object directory, relative to the node holding it.
    Obj(String),
    Matrix([f32; 6]),
    /// A list written earlier in the same `<<` (tag 0x0C): the directory that
    /// holds it, relative to this one, and the offset of its tag in that
    /// directory's buffer. dd.exe writes a list once per `<<` and refers back
    /// to it after that, so a list that contains itself ends
    /// (tests/probes_diff/savefilecycle).
    ListRef(String, u32),
    /// Writing: a list the encoder may be asked to refer back to (key: list
    /// id). Reading: a list decoded at this offset of its buffer.
    Tracked(u32, Box<Value>),
    /// Writing: a second reference to the `Tracked` list with this key in the
    /// same buffer.
    SameRef(u32),
    /// A tag rustyond does not decode (appearances, pixlocs, vectors).
    /// Reading stops at it.
    Unknown(u8),
}

/// How deep values nest before decoding gives up (a damaged or hostile file
/// must not exhaust the stack).
pub(crate) const MAX_NESTING: usize = 256;

/// Writes values into a buffer.
pub(crate) struct Encoder<'a> {
    pub(crate) out: &'a mut Vec<u8>,
    /// Strings of 65535 bytes or more keep their full length (`0xFFFF, u32
    /// length`). A savefile kept compatible with 514 (`byond_version`) cuts
    /// them to 65535 bytes instead (dd.exe).
    pub(crate) long_strings: bool,
    /// Set once a string needed the long form.
    pub(crate) used_long: bool,
    /// Where `out` starts in the buffer it will be appended to.
    pub(crate) base: usize,
    /// `Tracked` keys and the buffer offsets their lists were written at.
    pub(crate) marks: Vec<(u32, u32)>,
}

impl<'a> Encoder<'a> {
    pub(crate) fn new(out: &'a mut Vec<u8>, long_strings: bool, base: usize) -> Self {
        Encoder { out, long_strings, used_long: false, base, marks: Vec::new() }
    }
}

/// Append one value in dd.exe's buffer encoding (long strings allowed).
pub(crate) fn encode(v: &Value, out: &mut Vec<u8>) {
    Encoder::new(out, true, 0).value(v);
}

impl Encoder<'_> {
    fn str(&mut self, s: &str) {
        let mut b = s.as_bytes();
        if b.len() >= 0xFFFF && self.long_strings {
            self.used_long = true;
            self.out.extend_from_slice(&[0xFF, 0xFF]);
            self.out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        } else {
            b = &b[..b.len().min(0xFFFF)];
            self.out.extend_from_slice(&(b.len() as u16).to_le_bytes());
        }
        self.out.extend_from_slice(b);
    }

    fn f32(&mut self, v: f32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }

    pub(crate) fn value(&mut self, v: &Value) {
        match v {
            Value::Null | Value::Unknown(_) => self.out.push(0),
            Value::Str(s) => {
                self.out.push(1);
                self.str(s);
            }
            Value::Res(r) => {
                self.out.push(2);
                self.out.extend_from_slice(&(r.data.len() as u32).to_le_bytes());
                self.out.extend_from_slice(&byond_crc(&r.data).to_le_bytes());
                self.out.push(r.kind);
                self.str(&r.name);
                self.out.extend_from_slice(&r.data);
            }
            Value::Path(p) => {
                self.out.push(3);
                self.str(p);
            }
            Value::Num(n) => {
                self.out.push(4);
                self.f32(*n);
            }
            Value::Obj(p) => {
                self.out.push(0x0B);
                self.str(p);
            }
            Value::Matrix(m) => {
                self.out.push(0x0F);
                for c in m {
                    self.f32(*c);
                }
            }
            Value::List(items) => {
                self.out.push(0x0D);
                self.list(items);
            }
            Value::Alist(items) => {
                self.out.push(0x12);
                self.out.extend_from_slice(&(items.len() as u32).to_le_bytes());
                for (k, v) in items {
                    self.value(k);
                    self.value(v);
                }
            }
            Value::ListRef(path, offset) => {
                self.out.push(0x0C);
                self.str(path);
                self.out.extend_from_slice(&offset.to_le_bytes());
            }
            Value::Tracked(key, inner) => {
                let at = (self.base + self.out.len()) as u32;
                self.marks.push((*key, at));
                self.value(inner);
            }
            Value::SameRef(key) => {
                let at = self.marks.iter().find(|(k, _)| k == key).map_or(0, |(_, at)| *at);
                self.value(&Value::ListRef(String::new(), at));
            }
        }
    }

    /// A `/list` is a run of alternating segments: items without a value,
    /// then items with one, and so on, starting with a (possibly empty) plain
    /// segment. Each segment is headed by `u32 count, u8 more`: `count` is the
    /// segment's length plus one when another segment follows, and `more` says
    /// whether one does. The item that opens a segment is written just before
    /// that segment's header, so a plain segment ends with the first key of the
    /// following segment, and a valued segment starts with the value of that
    /// already-written key.
    fn list(&mut self, items: &[(Value, Option<Value>)]) {
        let mut runs: Vec<&[(Value, Option<Value>)]> = Vec::new();
        let mut start = 0;
        let mut valued = false;
        for (i, (_, v)) in items.iter().enumerate() {
            if v.is_some() != valued {
                runs.push(&items[start..i]);
                start = i;
                valued = !valued;
            }
        }
        runs.push(&items[start..]);
        for (r, run) in runs.iter().enumerate() {
            let more = r + 1 < runs.len();
            self.out.extend_from_slice(&((run.len() + usize::from(more)) as u32).to_le_bytes());
            self.out.push(u8::from(more));
            let valued = r % 2 == 1;
            for (i, (key, value)) in run.iter().enumerate() {
                if valued {
                    if i > 0 {
                        self.value(key);
                    }
                    self.value(value.as_ref().unwrap_or(&Value::Null));
                } else if r == 0 || i > 0 {
                    self.value(key);
                }
            }
            if more {
                self.value(&runs[r + 1][0].0);
            }
        }
    }
}

fn take<'a>(buf: &'a [u8], pos: &mut usize, n: usize) -> Option<&'a [u8]> {
    let end = pos.checked_add(n).filter(|&e| e <= buf.len())?;
    let out = &buf[*pos..end];
    *pos = end;
    Some(out)
}

fn take_u32(buf: &[u8], pos: &mut usize) -> Option<u32> {
    take(buf, pos, 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
}

fn take_f32(buf: &[u8], pos: &mut usize) -> Option<f32> {
    take_u32(buf, pos).map(f32::from_bits)
}

/// A string: `u16` length, then the bytes. dd.exe 516 reads the long form's
/// `0xFFFF` as a plain length too: it takes the next 65535 bytes (the `u32`
/// length first) and the text stops at the first NUL, so a long string reads
/// back cut or empty.
fn take_str(buf: &[u8], pos: &mut usize) -> Option<String> {
    let len = take(buf, pos, 2).map(|b| u16::from_le_bytes([b[0], b[1]]))?;
    let bytes = take(buf, pos, len as usize)?;
    let text = bytes.iter().position(|&b| b == 0).map_or(bytes, |nul| &bytes[..nul]);
    Some(String::from_utf8_lossy(text).into_owned())
}

/// Decode the value at `pos`, advancing past it. `None` at the end of the
/// buffer or on a truncated value.
pub(crate) fn decode(buf: &[u8], pos: &mut usize) -> Option<Value> {
    decode_at(buf, pos, false, 0)
}

/// `decode`, with every list wrapped in `Value::Tracked(offset of its tag)`
/// so a later `ListRef` can find it.
pub(crate) fn decode_tracked(buf: &[u8], pos: &mut usize) -> Option<Value> {
    decode_at(buf, pos, true, 0)
}

fn decode_at(buf: &[u8], pos: &mut usize, track: bool, depth: usize) -> Option<Value> {
    let start = *pos;
    let tag = *buf.get(*pos)?;
    *pos += 1;
    let out = (|| {
        if depth > MAX_NESTING {
            return None;
        }
        let sub = |pos: &mut usize| decode_at(buf, pos, track, depth + 1);
        Some(match tag {
            0 => Value::Null,
            1 => Value::Str(take_str(buf, pos)?),
            2 => {
                let len = take_u32(buf, pos)? as usize;
                let _crc = take_u32(buf, pos)?;
                let kind = *take(buf, pos, 1)?.first()?;
                let name = take_str(buf, pos)?;
                let data = take(buf, pos, len)?.to_vec();
                Value::Res(Resource { name, kind, data })
            }
            3 => Value::Path(take_str(buf, pos)?),
            4 => Value::Num(take_f32(buf, pos)?),
            0x0B => Value::Obj(take_str(buf, pos)?),
            0x0C => {
                let path = take_str(buf, pos)?;
                Value::ListRef(path, take_u32(buf, pos)?)
            }
            0x0D => {
                let list = Value::List(decode_list(buf, pos, &sub)?);
                if track { Value::Tracked(start as u32, Box::new(list)) } else { list }
            }
            0x0F => {
                let mut m = [0f32; 6];
                for c in &mut m {
                    *c = take_f32(buf, pos)?;
                }
                Value::Matrix(m)
            }
            0x12 => {
                let n = take_u32(buf, pos)?;
                let mut items = Vec::new();
                for _ in 0..n {
                    let k = sub(pos)?;
                    let v = sub(pos)?;
                    items.push((k, v));
                }
                Value::Alist(items)
            }
            other => {
                *pos = buf.len();
                Value::Unknown(other)
            }
        })
    })();
    if out.is_none() {
        *pos = buf.len();
    }
    out
}

fn decode_list(buf: &[u8], pos: &mut usize, decode: &dyn Fn(&mut usize) -> Option<Value>) -> Option<Vec<(Value, Option<Value>)>> {
    let mut items: Vec<(Value, Option<Value>)> = Vec::new();
    let mut run = 0usize;
    loop {
        let count = take_u32(buf, pos)? as usize;
        let more = *take(buf, pos, 1)?.first()? != 0;
        let valued = run % 2 == 1;
        // The segment's first item was written before its header (except the
        // very first segment's).
        let opened = run > 0;
        let rest = count.saturating_sub(usize::from(more)).saturating_sub(usize::from(opened));
        if valued {
            let value = decode(pos)?;
            if let Some(last) = items.last_mut() {
                last.1 = Some(value);
            }
            for _ in 0..rest {
                let k = decode(pos)?;
                let v = decode(pos)?;
                items.push((k, Some(v)));
            }
        } else {
            for _ in 0..rest {
                items.push((decode(pos)?, None));
            }
        }
        if !more {
            return Some(items);
        }
        items.push((decode(pos)?, None));
        run += 1;
    }
}

/// Every value in a buffer, in order.
pub(crate) fn decode_all(buf: &[u8]) -> Vec<Value> {
    let mut pos = 0;
    let mut out = Vec::new();
    while let Some(v) = decode(buf, &mut pos) {
        let stop = matches!(v, Value::Unknown(_));
        out.push(v);
        if stop {
            break;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Text form (ExportText / ImportText)

/// A number as dd.exe's savefile text writes it: C's `%.32g` of the float.
pub(crate) fn format_number(v: f32) -> String {
    let d = f64::from(v);
    if d.is_nan() {
        return if d.is_sign_negative() { "-nan".into() } else { "nan".into() };
    }
    if d.is_infinite() {
        return if d < 0.0 { "-inf".into() } else { "inf".into() };
    }
    if d == 0.0 {
        return if d.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    const P: i32 = 32;
    let sci = format!("{:.*e}", (P - 1) as usize, d);
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if (-4..P).contains(&exp) {
        let decimals = (P - 1 - exp).max(0) as usize;
        let fixed = format!("{d:.decimals$}");
        trim_fraction(&fixed).to_owned()
    } else {
        let m = trim_fraction(mantissa);
        format!("{m}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
    }
}

fn trim_fraction(s: &str) -> &str {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { s }
}

/// A string literal: `"`, `\`, newline, `[` and `]` take a backslash (dd.exe).
pub(crate) fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '[' => out.push_str("\\["),
            ']' => out.push_str("\\]"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A directory name. dd.exe puts a backslash before a space, tab, `=`, `"`,
/// `,` and `\`; other characters (digits first, `.`) are written as is.
pub(crate) fn escape_name(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, ' ' | '\t' | '=' | '"' | ',' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The file type byte dd.exe stores for a file, by its extension. Every entry
/// was read off files dd.exe 516.1667 wrote (`F["f"] << file("x.ext")` for
/// each extension, tests/probes_diff/savefileedge); anything else (`.dmm`,
/// `.sav`, `.txt`, `.json`, ...) is 0. dd.exe converts a `.ddmi` file on
/// load, which rustyond does not do, so it is not listed.
pub(crate) fn file_type_of(name: &str) -> u8 {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "dmi" => 3,
        "bmp" => 5,
        "png" => 6,
        "gif" => 0x0D,
        "jpg" | "jpeg" => 0x0B,
        "mid" | "midi" | "mod" | "s3m" | "xm" | "it" | "oxm" => 1,
        "wav" | "ogg" | "raw" | "wma" | "aiff" | "mp3" => 2,
        "zip" => 9,
        "rsc" => 10,
        "ttf" | "otf" => 0x0E,
        _ => 0,
    }
}

/// The extension dd.exe's `ExportText` names (`ext=`) for a resource type
/// byte when the file's own name has none.
pub(crate) fn file_type_ext(kind: u8) -> Option<&'static str> {
    Some(match kind & 0x7F {
        1 => ".midi",
        2 => ".wav",
        3 => ".dmi",
        4 => ".dmm",
        5 => ".bmp",
        6 => ".png",
        7 => ".sav",
        9 => ".zip",
        10 => ".rsc",
        0x0B => ".jpg",
        0x0C => ".ddmi",
        0x0D => ".gif",
        0x0E => ".ttf",
        _ => return None,
    })
}

/// Names a stored file whose own name is empty: dd.exe prints the name of the
/// world's cached file with the same contents.
pub(crate) type FileNamer<'a> = &'a dyn Fn(&Resource) -> Option<String>;

pub(crate) fn value_text(v: &Value, namer: FileNamer) -> String {
    match v {
        Value::Null | Value::Unknown(_) => "null".into(),
        Value::Num(n) => format_number(*n),
        Value::Str(s) => quote(s),
        Value::Path(p) => p.clone(),
        Value::Obj(p) => format!("object({})", quote(p)),
        Value::ListRef(p, offset) => format!("object({},{offset})", quote(p)),
        Value::Tracked(_, inner) => value_text(inner, namer),
        Value::SameRef(_) => "null".into(),
        Value::Matrix(m) => format!("matrix({})", m.iter().map(|c| format_number(*c)).collect::<Vec<_>>().join(",")),
        Value::List(items) => {
            let parts: Vec<String> = items
                .iter()
                .map(|(k, v)| match v {
                    Some(v) => format!("{} = {}", value_text(k, namer), value_text(v, namer)),
                    None => value_text(k, namer),
                })
                .collect();
            format!("list({})", parts.join(","))
        }
        Value::Alist(items) => {
            let parts: Vec<String> = items.iter().map(|(k, v)| format!("{} = {}", value_text(k, namer), value_text(v, namer))).collect();
            format!("alist({})", parts.join(","))
        }
        Value::Res(r) => {
            let name = if r.name.is_empty() { namer(r).unwrap_or_default() } else { r.name.clone() };
            let mut params = format!("name={}", url_escape(&name));
            // `ext=` names the type when the name itself has no extension (dd.exe).
            if !name.rsplit(['/', '\\']).next().unwrap_or("").contains('.')
                && let Some(ext) = file_type_ext(r.kind)
            {
                let _ = write!(params, ";ext={ext}");
            }
            let _ = write!(params, ";length={};crc32=0x{:08x};encoding=base64", r.data.len(), byond_crc(&r.data));
            format!("filedata({},{{\"\n{}\"}})", quote(&params), base64_lines(&r.data))
        }
    }
}

/// A file name in `filedata()` parameters: dd.exe writes `:` and a backslash as
/// `%3a` and `%5c` and leaves letters, digits and `.` alone.
fn url_escape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') || !c.is_ascii() {
            out.push(c);
        } else {
            let _ = write!(out, "%{:02x}", c as u32);
        }
    }
    out
}

fn url_unescape(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn base64_lines(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for (i, chunk) in bytes.chunks(3).enumerate() {
        let n = u32::from(chunk[0]) << 16
            | u32::from(chunk.get(1).copied().unwrap_or(0)) << 8
            | u32::from(chunk.get(2).copied().unwrap_or(0));
        for j in 0..4 {
            if j > chunk.len() {
                out.push('=');
            } else {
                out.push(ALPHABET[(n >> (18 - 6 * j) & 63) as usize] as char);
            }
        }
        if (i + 1) % 19 == 0 {
            out.push('\n');
        }
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn base64_decode(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = acc << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

/// `ExportText` of one node and everything under it.
pub(crate) fn export_text(tree: &Tree, node: usize, namer: FileNamer) -> String {
    let mut out = String::new();
    export_node(tree, node, 0, namer, &mut out);
    out
}

fn export_node(tree: &Tree, node: usize, depth: usize, namer: FileNamer, out: &mut String) {
    let n = &tree.nodes[node];
    let mut named = false;
    if depth > 0 && !n.name.is_empty() {
        out.push_str(&"\t".repeat(depth - 1));
        out.push_str(&escape_name(&n.name));
        named = true;
    }
    if !n.data.is_empty() {
        if !named {
            if depth > 0 {
                out.push_str(&"\t".repeat(depth - 1));
            }
            out.push('.');
        }
        out.push_str(" = ");
        let values: Vec<String> = decode_all(&n.data).iter().map(|v| value_text(v, namer)).collect();
        out.push_str(&values.join(","));
    }
    out.push('\n');
    for c in tree.children(node) {
        export_node(tree, c, depth + 1, namer, out);
    }
}

/// `ImportText`: read the text form into the tree, starting in directory
/// `base`. The syntax is DM's: a node is `path = value, value {block}`, ended
/// by a newline or `;`; deeper indentation or `{ }` holds child nodes; `//` and
/// `/* */` are comments (tests/probes_diff/savefileedge).
///
/// Each value is stored as soon as it is read, so on an error everything read
/// before it stays in the tree, including a list or string cut short by the
/// error (dd.exe). The error is returned for the caller to print.
pub(crate) fn import_text(tree: &mut Tree, base: &[String], text: &str) -> Result<(), String> {
    let mut p = Importer { lex: Lexer::new(text), tree, peeked: None };
    let base = p.walk(base);
    let result = p.block(base, Closer::End);
    match (result, p.lex.indent_error) {
        (Err(e), _) => Err(e),
        (Ok(()), true) => Err(format!("line {}: inconsistent indentation", p.lex.line)),
        (Ok(()), false) => Ok(()),
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    /// A run of name characters (`a/b`, `1.5e+10`, `/datum`, `list`), with
    /// backslash escapes resolved.
    Word(String),
    /// A string literal and whether it was closed.
    Str(String, bool),
    Punct(u8),
    /// The start or end of a block made by indentation.
    Open,
    Close,
    Newline,
    Eof,
}

impl Tok {
    fn describe(&self) -> String {
        match self {
            Tok::Word(w) => w.clone(),
            Tok::Str(s, _) => format!("\"{s}\""),
            Tok::Punct(c) => (*c as char).to_string(),
            Tok::Open => "{".into(),
            Tok::Close => "}".into(),
            Tok::Newline => "end of line".into(),
            Tok::Eof => "end of file".into(),
        }
    }
}

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
    line: usize,
    /// Explicit `{` and `(` still open: inside them indentation means nothing,
    /// and inside parentheses neither do line ends.
    braces: usize,
    parens: usize,
    /// Indentation widths of the open indentation blocks, outermost first.
    indents: Vec<usize>,
    /// Tokens owed before the next one is read (block ends after a newline).
    queue: std::collections::VecDeque<Tok>,
    /// A line was indented to no open level. dd.exe reads on and fails at the end.
    indent_error: bool,
    at_end: bool,
}

fn is_word_char(c: u8) -> bool {
    !matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b'=' | b',' | b';' | b'(' | b')' | b'{' | b'}' | b'"')
}

impl<'a> Lexer<'a> {
    fn new(text: &'a str) -> Self {
        let mut lex = Lexer {
            s: text.as_bytes(),
            i: 0,
            line: 1,
            braces: 0,
            parens: 0,
            indents: Vec::new(),
            queue: Default::default(),
            indent_error: false,
            at_end: false,
        };
        let first = lex.next_line_indent().unwrap_or(0);
        lex.indents.push(first);
        lex
    }

    fn peek_byte(&self, at: usize) -> Option<u8> {
        self.s.get(at).copied()
    }

    /// Skip spaces, tabs and comments on the current line.
    fn skip_inline(&mut self) {
        loop {
            match self.peek_byte(self.i) {
                Some(b' ' | b'\t' | b'\r') => self.i += 1,
                Some(b'/') if self.peek_byte(self.i + 1) == Some(b'/') => {
                    while !matches!(self.peek_byte(self.i), None | Some(b'\n')) {
                        self.i += 1;
                    }
                }
                Some(b'/') if self.peek_byte(self.i + 1) == Some(b'*') => {
                    self.i += 2;
                    while self.i < self.s.len() && !self.s[self.i..].starts_with(b"*/") {
                        if self.s[self.i] == b'\n' {
                            self.line += 1;
                        }
                        self.i += 1;
                    }
                    self.i = (self.i + 2).min(self.s.len());
                }
                _ => return,
            }
        }
    }

    /// Move to the next line that holds a token and return its indentation,
    /// or None at the end of the text. `self.i` is left on that line's first
    /// token.
    fn next_line_indent(&mut self) -> Option<usize> {
        loop {
            let start = self.i;
            let mut width = 0;
            while let Some(b' ' | b'\t') = self.peek_byte(self.i) {
                width += 1;
                self.i += 1;
            }
            self.skip_inline();
            match self.peek_byte(self.i) {
                None => return None,
                Some(b'\n') => {
                    self.i += 1;
                    self.line += 1;
                }
                Some(_) if self.i > start || width == 0 => return Some(width),
                Some(_) => return Some(width),
            }
        }
    }

    fn next(&mut self) -> Tok {
        if let Some(t) = self.queue.pop_front() {
            return t;
        }
        if self.at_end {
            return Tok::Eof;
        }
        self.skip_inline();
        let Some(c) = self.peek_byte(self.i) else {
            // The text ends: close the line and every open indentation block.
            self.at_end = true;
            for _ in 1..self.indents.len() {
                self.queue.push_back(Tok::Close);
            }
            self.indents.truncate(1);
            self.queue.push_back(Tok::Eof);
            return Tok::Newline;
        };
        match c {
            b'\n' => {
                self.i += 1;
                self.line += 1;
                if self.parens > 0 {
                    return self.next();
                }
                let Some(width) = self.next_line_indent() else { return self.next() };
                if self.braces > 0 {
                    return Tok::Newline;
                }
                let top = *self.indents.last().unwrap_or(&0);
                if width > top {
                    self.indents.push(width);
                    return Tok::Open;
                }
                while self.indents.len() > 1 && *self.indents.last().unwrap() > width {
                    self.indents.pop();
                    self.queue.push_back(Tok::Close);
                }
                if *self.indents.last().unwrap_or(&0) != width {
                    self.indent_error = true;
                }
                Tok::Newline
            }
            b'"' => self.string(),
            b'{' if self.peek_byte(self.i + 1) == Some(b'"') => self.raw_string(),
            b'=' | b',' | b';' => {
                self.i += 1;
                Tok::Punct(c)
            }
            b'(' => {
                self.i += 1;
                self.parens += 1;
                Tok::Punct(c)
            }
            b')' => {
                self.i += 1;
                self.parens = self.parens.saturating_sub(1);
                Tok::Punct(c)
            }
            b'{' => {
                self.i += 1;
                self.braces += 1;
                Tok::Punct(c)
            }
            b'}' => {
                self.i += 1;
                self.braces = self.braces.saturating_sub(1);
                Tok::Punct(c)
            }
            _ => {
                let mut out = Vec::new();
                while let Some(c) = self.peek_byte(self.i) {
                    if c == b'\\' {
                        if let Some(next) = self.peek_byte(self.i + 1) {
                            out.push(next);
                            self.i += 2;
                            continue;
                        }
                        self.i += 1;
                        continue;
                    }
                    if !is_word_char(c) {
                        break;
                    }
                    out.push(c);
                    self.i += 1;
                }
                Tok::Word(String::from_utf8_lossy(&out).into_owned())
            }
        }
    }

    /// `"..."`: `\n` and `\t` are a newline and a tab; any other escaped
    /// character stands for itself. A string still open at the end of its
    /// line is cut there.
    fn string(&mut self) -> Tok {
        self.i += 1;
        let mut out = Vec::new();
        loop {
            match self.peek_byte(self.i) {
                None | Some(b'\n') => return Tok::Str(String::from_utf8_lossy(&out).into_owned(), false),
                Some(b'"') => {
                    self.i += 1;
                    return Tok::Str(String::from_utf8_lossy(&out).into_owned(), true);
                }
                Some(b'\\') => {
                    match self.peek_byte(self.i + 1) {
                        Some(b'n') => out.push(b'\n'),
                        Some(b't') => out.push(b'\t'),
                        Some(b'\n') | None => {
                            self.i += 1;
                            continue;
                        }
                        Some(c) => out.push(c),
                    }
                    self.i += 2;
                }
                Some(c) => {
                    out.push(c);
                    self.i += 1;
                }
            }
        }
    }

    /// `{"..."}`: taken as written, line ends included.
    fn raw_string(&mut self) -> Tok {
        self.i += 2;
        let start = self.i;
        while self.i < self.s.len() && !self.s[self.i..].starts_with(b"\"}") {
            if self.s[self.i] == b'\n' {
                self.line += 1;
            }
            self.i += 1;
        }
        let body = String::from_utf8_lossy(&self.s[start..self.i]).into_owned();
        if self.i >= self.s.len() {
            return Tok::Str(body, false);
        }
        self.i += 2;
        Tok::Str(body, true)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Closer {
    End,
    Brace,
    Indent,
}

/// A value read only in part before an error (a list missing its `)`, an
/// unclosed string): dd.exe stores the part.
struct Failed {
    partial: Option<Value>,
    why: String,
}

struct Importer<'a, 'b> {
    lex: Lexer<'a>,
    tree: &'b mut Tree,
    peeked: Option<Tok>,
}

impl Importer<'_, '_> {
    fn next(&mut self) -> Tok {
        self.peeked.take().unwrap_or_else(|| self.lex.next())
    }

    fn push_back(&mut self, t: Tok) {
        self.peeked = Some(t);
    }

    fn error(&self, t: &Tok, what: &str) -> String {
        let reading = t.describe();
        if what.is_empty() {
            format!("line {} (reading '{reading}')", self.lex.line)
        } else {
            format!("line {} (reading '{reading}'): {what}", self.lex.line)
        }
    }

    /// The node at `path` from the root, created (and saved) as needed.
    fn walk(&mut self, path: &[String]) -> usize {
        let mut node = 0;
        for name in path {
            node = self.tree.ensure_child(node, name);
            self.tree.nodes[node].persist = true;
        }
        node
    }

    /// Follow a node path from `dir`, creating each named node on the way:
    /// `/` starts at the root and a run of dots goes up one level per dot
    /// after the first.
    fn walk_from(&mut self, dir: usize, path: &str) -> usize {
        let mut node = if path.starts_with('/') { 0 } else { dir };
        for seg in path.split('/') {
            if seg.is_empty() {
                continue;
            }
            if seg.bytes().all(|b| b == b'.') {
                for _ in 1..seg.len() {
                    node = self.tree.nodes[node].parent.unwrap_or(0);
                }
                continue;
            }
            node = self.tree.ensure_child(node, &clip_name(seg));
            self.tree.nodes[node].persist = true;
        }
        node
    }

    fn block(&mut self, dir: usize, closer: Closer) -> Result<(), String> {
        loop {
            let t = self.next();
            match t {
                Tok::Newline | Tok::Punct(b';') => continue,
                Tok::Eof if closer == Closer::End => return Ok(()),
                Tok::Punct(b'}') if closer == Closer::Brace => return Ok(()),
                Tok::Close if closer == Closer::Indent => return Ok(()),
                Tok::Eof => return Err(self.error(&t, "expecting }")),
                Tok::Punct(b'}') | Tok::Close => return Err(self.error(&t, "")),
                t => self.node(dir, t)?,
            }
        }
    }

    fn node(&mut self, dir: usize, first: Tok) -> Result<(), String> {
        let (node, mut t) = match first {
            Tok::Word(path) => (self.walk_from(dir, &path), self.next()),
            t @ (Tok::Punct(b'=' | b'{') | Tok::Open) => (dir, t),
            t => return Err(self.error(&t, "")),
        };
        if t == Tok::Punct(b'=') {
            self.tree.clear_data(node);
            loop {
                let v = self.next();
                match self.value(v) {
                    Ok(v) => encode(&v, &mut self.tree.nodes[node].data),
                    Err(failed) => {
                        if let Some(v) = failed.partial {
                            encode(&v, &mut self.tree.nodes[node].data);
                        }
                        return Err(failed.why);
                    }
                }
                t = self.next();
                if t != Tok::Punct(b',') {
                    break;
                }
            }
        }
        match t {
            Tok::Punct(b'{') => {
                self.block(node, Closer::Brace)?;
                t = self.next();
            }
            Tok::Open => {
                self.block(node, Closer::Indent)?;
                // The block's end stood in for the line end.
                return Ok(());
            }
            _ => {}
        }
        match t {
            Tok::Newline | Tok::Punct(b';') => Ok(()),
            Tok::Eof | Tok::Punct(b'}') | Tok::Close => {
                self.push_back(t);
                Ok(())
            }
            t => Err(self.error(&t, "expecting ;")),
        }
    }

    fn fail(&self, t: &Tok, what: &str) -> Failed {
        Failed { partial: None, why: self.error(t, what) }
    }

    fn value(&mut self, t: Tok) -> Result<Value, Failed> {
        let word = match t {
            Tok::Str(s, true) => return Ok(Value::Str(s)),
            Tok::Str(s, false) => {
                return Err(Failed { partial: Some(Value::Str(s)), why: format!("line {}: unterminated text", self.lex.line) })
            }
            Tok::Word(w) => w,
            t => return Err(self.fail(&t, "")),
        };
        if word.starts_with('/') {
            return Ok(Value::Path(word));
        }
        match word.as_str() {
            // dd.exe reads `nan` back as null, not as a number.
            "null" | "nan" => return Ok(Value::Null),
            "inf" => return Ok(Value::Num(f32::INFINITY)),
            "list" => return self.list().map(Value::List),
            "alist" => {
                return self
                    .list()
                    .map(|items| Value::Alist(items.into_iter().map(|(k, v)| (k, v.unwrap_or(Value::Null))).collect()))
            }
            "matrix" => {
                let items = self.list()?;
                let mut m = [0f32; 6];
                for (slot, (v, _)) in m.iter_mut().zip(items) {
                    if let Value::Num(n) = v {
                        *slot = n;
                    }
                }
                return Ok(Value::Matrix(m));
            }
            "object" => {
                let items = self.list()?;
                let mut it = items.into_iter().map(|(k, _)| k);
                return Ok(match (it.next(), it.next()) {
                    (Some(Value::Str(p)), None) => Value::Obj(p),
                    (Some(Value::Str(p)), Some(Value::Num(n))) => Value::ListRef(p, n as u32),
                    _ => Value::Null,
                });
            }
            "filedata" => {
                let items = self.list()?;
                let mut it = items.into_iter().map(|(k, _)| k);
                let (Some(Value::Str(params)), Some(Value::Str(body))) = (it.next(), it.next()) else {
                    return Ok(Value::Null);
                };
                return Ok(filedata_value(&params, &body));
            }
            _ => {}
        }
        match number_prefix(&word) {
            Some((n, used)) if used == word.len() => Ok(Value::Num(n)),
            Some((n, used)) => Err(Failed {
                partial: Some(Value::Num(n)),
                why: format!("line {} (reading '{}'): expecting ;", self.lex.line, &word[used..]),
            }),
            None => Err(self.fail(&Tok::Word(word), "expecting ;")),
        }
    }

    /// `( item, key = value, ... )`. On an error the items read so far are
    /// kept as a partial list.
    fn list(&mut self) -> Result<Vec<(Value, Option<Value>)>, Failed> {
        let t = self.next();
        if t != Tok::Punct(b'(') {
            return Err(self.fail(&t, "expecting ("));
        }
        let mut items: Vec<(Value, Option<Value>)> = Vec::new();
        let cut = |items: Vec<(Value, Option<Value>)>, why: String| Failed { partial: Some(Value::List(items)), why };
        let mut t = self.next();
        if t == Tok::Punct(b')') {
            return Ok(items);
        }
        loop {
            let key = match self.value(t) {
                Ok(v) => v,
                Err(f) => return Err(cut(items, f.why)),
            };
            t = self.next();
            let value = if t == Tok::Punct(b'=') {
                let v = self.next();
                let v = match self.value(v) {
                    Ok(v) => v,
                    Err(f) => return Err(cut(items, f.why)),
                };
                t = self.next();
                Some(v)
            } else {
                None
            };
            items.push((key, value));
            match t {
                Tok::Punct(b',') => t = self.next(),
                Tok::Punct(b')') => return Ok(items),
                t => {
                    let why = self.error(&t, "expecting )");
                    return Err(cut(items, why));
                }
            }
        }
    }
}

/// `filedata("name=...;ext=...;length=...", {"base64"})`.
fn filedata_value(params: &str, body: &str) -> Value {
    let mut name = String::new();
    let mut ext = String::new();
    for part in params.split(';') {
        if let Some(v) = part.strip_prefix("name=") {
            name = url_unescape(v);
        } else if let Some(v) = part.strip_prefix("ext=") {
            ext = v.to_owned();
        }
    }
    let kind = file_type_of(if name.is_empty() { &ext } else { &name });
    Value::Res(Resource { name, kind, data: base64_decode(body) })
}

/// The number a word starts with, as DM reads a numeric literal, and how
/// many bytes it took: an optional `-` right before a digit, then `0x` and
/// hex digits, or digits with an optional fraction and exponent; `1.#INF` is
/// infinity. A word that starts any other way (`.5`, `+3`, `-inf`) is no
/// number (tests/probes_diff/savefileedge).
fn number_prefix(word: &str) -> Option<(f32, usize)> {
    let b = word.as_bytes();
    let mut i = 0;
    if b.first() == Some(&b'-') {
        i = 1;
    }
    if !b.get(i).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let negative = i == 1;
    if b[i] == b'0' && b.get(i + 1) == Some(&b'x') && b.get(i + 2).is_some_and(u8::is_ascii_hexdigit) {
        let start = i + 2;
        let mut end = start;
        while b.get(end).is_some_and(u8::is_ascii_hexdigit) {
            end += 1;
        }
        let v = u64::from_str_radix(&word[start..end], 16).map_or(f64::INFINITY, |v| v as f64);
        return Some(((if negative { -v } else { v }) as f32, end));
    }
    while b.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    if b.get(i) == Some(&b'.') {
        if word[i + 1..].starts_with("#INF") {
            let v = if negative { f32::NEG_INFINITY } else { f32::INFINITY };
            return Some((v, i + 5));
        }
        i += 1;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(b.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        if b.get(j).is_some_and(u8::is_ascii_digit) {
            while b.get(j).is_some_and(u8::is_ascii_digit) {
                j += 1;
            }
            i = j;
        }
    }
    let text = word[..i].trim_end_matches('.');
    text.parse::<f64>().ok().map(|v| (v as f32, i))
}

/// A node name as stored: at most 255 bytes, cut on a character boundary.
pub(crate) fn clip_name(name: &str) -> String {
    if name.len() <= 255 {
        return name.to_owned();
    }
    let mut end = 255;
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name[..end].to_owned()
}

/// Split a savefile path into components relative to `cd` (absolute
/// components). `/` starts at the root; a segment of dots goes up one level
/// per dot after the first, so `.` stays and `..` is the parent (dd.exe,
/// tests/probes_diff/savefileops).
pub(crate) fn resolve_path(cd: &[String], path: &str) -> Vec<String> {
    let mut out: Vec<String> = if path.starts_with('/') { Vec::new() } else { cd.to_vec() };
    for seg in path.split('/') {
        if seg.is_empty() {
            continue;
        }
        if seg.bytes().all(|b| b == b'.') {
            for _ in 1..seg.len() {
                out.pop();
            }
        } else {
            out.push(clip_name(seg));
        }
    }
    out
}

/// The path from directory `from` to directory `to`, as dd.exe writes object
/// references: `..` per level up, then the names down.
pub(crate) fn relative_path(from: &[String], to: &[String]) -> String {
    let common = from.iter().zip(to).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<&str> = vec![".."; from.len() - common];
    parts.extend(to[common..].iter().map(String::as_str));
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    /// dd.exe 516.1667: `F["x"] << 1` into a new file.
    const ONE_NUMBER: &str = "10 00 00 00 01 04 02 00 00 27 01 00 00 00 00 00 00 00 00 00 00 \
        0d 00 00 00 01 00 00 00 00 ff ff ff ff 00 00 00 00 00 \
        13 00 00 00 01 01 00 00 00 00 00 00 00 01 2b 05 00 00 00 3e 43 4c d5 61";

    #[test]
    fn reads_dd_file() {
        let tree = Tree::parse(&hex(ONE_NUMBER)).unwrap();
        let x = tree.lookup(&["x".to_string()]).unwrap();
        assert_eq!(decode_all(&tree.nodes[x].data), vec![Value::Num(1.0)]);
        assert_eq!(tree.read_version, 295);
    }

    #[test]
    fn writes_dd_bytes() {
        let mut tree = Tree::new();
        let x = tree.ensure(&["x".to_string()]);
        tree.clear_data(x);
        encode(&Value::Num(1.0), &mut tree.nodes[x].data);
        assert_eq!(tree.to_bytes(), hex(ONE_NUMBER));
    }

    #[test]
    fn empty_tree_is_empty_file() {
        let mut tree = Tree::new();
        tree.ensure(&["cd_only".to_string()]);
        assert!(tree.to_bytes().is_empty());
    }

    fn list_bytes(items: Vec<(Value, Option<Value>)>) -> Vec<u8> {
        let mut out = Vec::new();
        encode(&Value::List(items.clone()), &mut out);
        let mut pos = 0;
        assert_eq!(decode(&out, &mut pos), Some(Value::List(items)));
        out
    }

    fn s(x: &str) -> Value {
        Value::Str(x.into())
    }

    #[test]
    fn list_encoding_matches_dd() {
        // list(5, "a" = 1, 6)
        let out = list_bytes(vec![(Value::Num(5.0), None), (s("a"), Some(Value::Num(1.0))), (Value::Num(6.0), None)]);
        assert_eq!(out, hex("0d 02 00 00 00 01 04 00 00 a0 40 01 01 00 61 02 00 00 00 01 04 00 00 80 3f 04 00 00 c0 40 01 00 00 00 00"));
        // list("a" = 1, "b" = 2, "c" = 3)
        let out = list_bytes(vec![(s("a"), Some(Value::Num(1.0))), (s("b"), Some(Value::Num(2.0))), (s("c"), Some(Value::Num(3.0)))]);
        assert_eq!(out, hex("0d 01 00 00 00 01 01 01 00 61 03 00 00 00 00 04 00 00 80 3f 01 01 00 62 04 00 00 00 40 01 01 00 63 04 00 00 40 40"));
        // list(7, "a" = 1, "b" = 2, 8, 9)
        let out = list_bytes(vec![
            (Value::Num(7.0), None),
            (s("a"), Some(Value::Num(1.0))),
            (s("b"), Some(Value::Num(2.0))),
            (Value::Num(8.0), None),
            (Value::Num(9.0), None),
        ]);
        assert_eq!(out, hex("0d 02 00 00 00 01 04 00 00 e0 40 01 01 00 61 03 00 00 00 01 04 00 00 80 3f 01 01 00 62 04 00 00 00 40 04 00 00 00 41 02 00 00 00 00 04 00 00 10 41"));
        // list() and list(list(1))
        assert_eq!(list_bytes(vec![]), hex("0d 00 00 00 00 00"));
        let inner = Value::List(vec![(Value::Num(1.0), None)]);
        assert_eq!(list_bytes(vec![(inner, None)]), hex("0d 01 00 00 00 00 0d 01 00 00 00 00 04 00 00 80 3f"));
    }

    #[test]
    fn crc_matches_dd() {
        // dd.exe stored 0xb9a6603e for tests/probes_diff/iconfile/blank.dmi.
        let blank = std::fs::read("tests/probes_diff/iconfile/blank.dmi").unwrap();
        assert_eq!(byond_crc(&blank), 0xb9a6_603e);
    }

    #[test]
    fn numbers_print_like_dd() {
        assert_eq!(format_number(1e7), "10000000");
        assert_eq!(format_number(1.0 / 3.0), "0.3333333432674407958984375");
        assert_eq!(format_number(-0.5), "-0.5");
        assert_eq!(format_number(123456789.0), "123456792");
        assert_eq!(format_number(1e-5), "9.9999997473787516355514526367188e-06");
        assert_eq!(format_number(1.5e10), "15000000512");
    }

    #[test]
    fn export_import_round_trip() {
        let text = "a = 1\nb = \"x\\ny\"\nc\n\td = list(1,\"q\" = 2)\ne = 1.5e+010\nf = /datum/w\n";
        let mut tree = Tree::new();
        let base = vec!["imp".to_string()];
        import_text(&mut tree, &base, text).unwrap();
        let out = export_text(&tree, tree.lookup(&base).unwrap(), &|_| None);
        assert_eq!(out, "\na = 1\nb = \"x\\ny\"\nc\n\td = list(1,\"q\" = 2)\ne = 15000000512\nf = /datum/w\n");
    }

    /// ImportText into an empty tree: the result, then the exported tree.
    /// Each case's expected text is what dd.exe 516.1667 gave
    /// (tests/probes_diff/savefileedge).
    fn imported(text: &str) -> (bool, String) {
        let mut tree = Tree::new();
        let ok = import_text(&mut tree, &[], text).is_ok();
        (ok, export_text(&tree, 0, &|_| None).replace('\n', "~").replace('\t', ">"))
    }

    #[test]
    fn import_matches_dd() {
        let cases: &[(&str, bool, &str)] = &[
            ("a/b = 1\nc = 2\n", true, "~a~>b = 1~c = 2~"),
            ("n = -3\ne = 1.5e+10\nf = 1e-5\ng = .25\nh = -0\n", false, "~n = -3~e = 15000000512~f = 9.9999997473787516355514526367188e-06~g~"),
            ("i = inf\nj = -inf\nk = 1\n", false, "~i = inf~j~"),
            ("x = 1+2\ny = 3\n", false, "~x = 1~"),
            ("a\n{\n\tb = 1\n}\n", true, "~a~b = 1~"),
            ("a { b = 1; c = 2 }\n", true, "~a~>b = 1~>c = 2~"),
            ("good = 1\nbad = list(\n", false, "~good = 1~bad = list()~"),
            ("a = \n", false, "~a~"),
            ("= 5\n", true, ". = 5~"),
            ("s = \"unterminated\n", false, "~s = \"unterminated\"~"),
            ("a = 1, 2, \"x\"\nb = list(1, \"k\" = 2)\n", true, "~a = 1,2,\"x\"~b = list(1,\"k\" = 2)~"),
            ("a = 3.\nb = 1e5\nc = 0x10\n", true, "~a = 3~b = 100000~c = 16~"),
            ("a = list(inf, 1)\nb = 1.#INF\n", true, "~a = list(inf,1)~b = inf~"),
            ("a = 1 // note\nb = 2\n", true, "~a = 1~b = 2~"),
            ("a = 1 junk\nb = 2\n", false, "~a = 1~"),
            ("a\n\tb\n\t\tc = 1\n\td = 2\ne = 3\n", true, "~a~>b~>>c = 1~>d = 2~e = 3~"),
            ("a\n\t\tb = 1\n\tc = 2\nd = 3\n", false, "~a~>b = 1~c = 2~d = 3~"),
            ("we\\ ird = 1\n\"quoted\" = 2\n", false, "~we\\ ird = 1~"),
            ("a = 1\n  b = 2\n", true, "~a = 1~>b = 2~"),
            ("a/../b = 1\n./c = 2\n", true, "~a~b = 1~c = 2~"),
            ("a = foo\nb = 2\n", false, "~a~"),
            ("a = list(foo, 1)\nb = 2\n", false, "~a = list()~"),
            ("1abc = 1\n", true, "~1abc = 1~"),
            ("a = 1,\nb = 2\n", false, "~a = 1~"),
            ("a = 1\r\nb = 2\r\n", true, "~a = 1~b = 2~"),
            ("a = list()\nb = list(,)\n", false, "~a = list()~b = list()~"),
            ("a = 1e40\nb = 1e-50\n", true, "~a = inf~b = 0~"),
            ("a = 0XfF\n", false, "~a = 0~"),
            ("}\na = 1\n", false, "~"),
            ("x = list(list(5),object(\"\",6))\n", true, "~x = list(list(5),object(\"\",6))~"),
        ];
        for (text, ok, want) in cases {
            assert_eq!(imported(text), (*ok, want.to_string()), "ImportText of {text:?}");
        }
    }

    #[test]
    fn list_refs_encode_like_dd() {
        // dd.exe: F["x"] << list(S, S) with S = list(5).
        let inner = Value::List(vec![(Value::Num(5.0), None)]);
        let v = Value::List(vec![(Value::Tracked(1, Box::new(inner)), None), (Value::SameRef(1), None)]);
        let mut out = Vec::new();
        encode(&v, &mut out);
        assert_eq!(out, hex("0d 02 00 00 00 00 0d 01 00 00 00 00 04 00 00 a0 40 0c 00 00 06 00 00 00"));
        let back = decode_tracked(&out, &mut 0).unwrap();
        let Value::Tracked(0, outer) = back else { panic!("{back:?}") };
        let Value::List(items) = *outer else { panic!() };
        assert_eq!(items[1].0, Value::ListRef(String::new(), 6));
    }

    #[test]
    fn damaged_files_keep_what_was_read() {
        let whole = hex(ONE_NUMBER);
        let cut = Tree::parse(&whole[..whole.len() - 3]).unwrap_err();
        assert!(cut.header_read);
        assert_eq!(cut.recovered.children(0).len(), 0);
        let garbage = Tree::parse(b"this is not a savefile").unwrap_err();
        assert!(!garbage.header_read);
    }

    #[test]
    fn names_clip_on_a_char_boundary() {
        let long = "\u{e9}".repeat(130);
        let clipped = clip_name(&long);
        assert_eq!(clipped.len(), 254);
        assert_eq!(resolve_path(&[], &long), vec![clipped]);
    }

    /// The committed fixtures stay readable, and the rustyond-written one is
    /// exactly what this writer produces for the same tree, so a change to the
    /// writer shows up here (the dd.exe-written one has free blocks and its
    /// own node order, so it is compared by content).
    #[test]
    fn fixtures_round_trip() {
        let ours = std::fs::read("tests/probes_diff/savefileread/ours_made.sav").unwrap();
        let dd = std::fs::read("tests/probes_diff/savefileread/dd_made.sav").unwrap();
        let ours_tree = Tree::parse(&ours).unwrap();
        let dd_tree = Tree::parse(&dd).unwrap();
        assert_eq!(ours_tree.to_bytes(), ours);
        let text = |t: &Tree| export_text(t, 0, &|_| None);
        let (a, b) = (text(&ours_tree), text(&dd_tree));
        let sorted = |s: &str| {
            let mut lines: Vec<&str> = s.lines().collect();
            lines.sort_unstable();
            lines.join("\n")
        };
        assert_eq!(sorted(&a), sorted(&b));
    }

    #[test]
    fn names_and_strings_escape_like_dd() {
        assert_eq!(escape_name("we ird"), "we\\ ird");
        assert_eq!(escape_name("a=b"), "a\\=b");
        assert_eq!(escape_name("1abc"), "1abc");
        assert_eq!(quote("q\"b\\s\nnl\ttab{x}[y]"), "\"q\\\"b\\\\s\\nnl\ttab{x}\\[y\\]\"");
    }

    #[test]
    fn paths_resolve_like_dd() {
        let cd = vec!["a".to_string(), "b".to_string()];
        assert_eq!(resolve_path(&cd, ".."), vec!["a".to_string()]);
        assert_eq!(resolve_path(&cd, "../.."), Vec::<String>::new());
        assert_eq!(resolve_path(&cd, "."), cd);
        assert_eq!(resolve_path(&cd, "/x/y"), vec!["x".to_string(), "y".to_string()]);
        assert_eq!(relative_path(&["p".into(), ".1".into(), "back".into()], &["p".into(), ".0".into()]), "../../.0");
    }
}
