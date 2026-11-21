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

    /// Read a dd.exe savefile. An empty file is a new, empty tree.
    pub(crate) fn parse(bytes: &[u8]) -> Result<Tree, String> {
        let mut tree = Tree::new();
        if bytes.is_empty() {
            return Ok(tree);
        }
        let mut pos = 0usize;
        let mut first = true;
        // (file id, parent id, name, data), in file order.
        let mut records: Vec<(u32, u32, String, Vec<u8>)> = Vec::new();
        while pos < bytes.len() {
            if pos + 5 > bytes.len() {
                return Err("truncated block header".into());
            }
            let size = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
            let used = bytes[pos + 4];
            let start = pos + 5;
            let end = start.checked_add(size).filter(|&e| e <= bytes.len()).ok_or("block runs past the end")?;
            if used > 1 {
                return Err("corrupt block header".into());
            }
            pos = end;
            if used == 0 {
                continue;
            }
            let block = &bytes[start..end];
            if first {
                first = false;
                if size != 16 {
                    return Err("savefile version is too old".into());
                }
                let word = |i: usize| u32::from_le_bytes(block[i * 4..i * 4 + 4].try_into().unwrap());
                tree.read_version = word(1);
                tree.read_version2 = word(2);
                tree.compat = word(3);
                tree.header_written = true;
                continue;
            }
            if block.len() < 13 {
                return Err("corrupt node record".into());
            }
            let id = u32::from_le_bytes(block[0..4].try_into().unwrap());
            let parent = u32::from_le_bytes(block[4..8].try_into().unwrap());
            let name_len = block[8] as usize;
            let name_end = 9 + name_len;
            if block.len() < name_end + 4 {
                return Err("corrupt node record".into());
            }
            let mut name = block[9..name_end].to_vec();
            scramble(&mut name, NAME_SEED);
            let data_len = u32::from_le_bytes(block[name_end..name_end + 4].try_into().unwrap()) as usize;
            let data_start = name_end + 4;
            if block.len() < data_start + data_len {
                return Err("corrupt node record".into());
            }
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
        Ok(tree)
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
            let mut name = node.name.as_bytes()[..node.name.len().min(255)].to_vec();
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

/// Object directories (`.0`) are left out of `dir` (dd.exe).
pub(crate) fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// BYOND's file checksum (dd.exe `CalcFileCRC32`): a CRC-32 shifted MSB
/// first with polynomial `0xAF`, starting from `0xFFFFFFFF`, no final XOR.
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
    /// dd.exe's resource type byte (`FileNameToType`): 3 = .dmi, 6 = .png, ...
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
    /// A tag rustyond does not decode (appearances, pixlocs, vectors, dedup
    /// references). Reading stops at it.
    Unknown(u8),
}

/// Writes values into a buffer.
pub(crate) struct Encoder<'a> {
    pub(crate) out: &'a mut Vec<u8>,
    /// Strings of 65535 bytes or more keep their full length (`0xFFFF, u32
    /// length`). A savefile kept compatible with 514 (`byond_version`) cuts
    /// them to 65535 bytes instead (dd.exe).
    pub(crate) long_strings: bool,
    /// Set once a string needed the long form.
    pub(crate) used_long: bool,
}

/// Append one value in dd.exe's buffer encoding (long strings allowed).
pub(crate) fn encode(v: &Value, out: &mut Vec<u8>) {
    Encoder { out, long_strings: true, used_long: false }.value(v);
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
    let tag = *buf.get(*pos)?;
    *pos += 1;
    let out = (|| {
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
            0x0D => Value::List(decode_list(buf, pos)?),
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
                    let k = decode(buf, pos)?;
                    let v = decode(buf, pos)?;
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

fn decode_list(buf: &[u8], pos: &mut usize) -> Option<Vec<(Value, Option<Value>)>> {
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
            let value = decode(buf, pos)?;
            if let Some(last) = items.last_mut() {
                last.1 = Some(value);
            }
            for _ in 0..rest {
                let k = decode(buf, pos)?;
                let v = decode(buf, pos)?;
                items.push((k, Some(v)));
            }
        } else {
            for _ in 0..rest {
                items.push((decode(buf, pos)?, None));
            }
        }
        if !more {
            return Some(items);
        }
        items.push((decode(buf, pos)?, None));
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

/// The file type byte for a file name (dd.exe `FileNameToType`).
pub(crate) fn file_type_of(name: &str) -> u8 {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "dmi" => 3,
        "bmp" => 5,
        "png" => 6,
        "gif" => 0x0D,
        "jpg" | "jpeg" => 0x0B,
        "ddmi" => 0x0C,
        "mid" | "midi" | "mod" | "s3m" | "xm" | "it" | "oxm" => 1,
        "wav" | "ogg" | "raw" | "wma" | "aiff" | "mp3" => 2,
        "zip" => 9,
        "rsc" => 10,
        "ttf" | "otf" => 0x0E,
        _ => 0,
    }
}

/// The extension for a resource type byte (dd.exe `FileTypeToExt`).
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

/// `ImportText`: parse the text form into nodes under `base`.
pub(crate) fn import_text(tree: &mut Tree, base: usize, text: &str) -> Result<(), String> {
    let mut p = TextParser { s: text.as_bytes(), i: 0, line: 1 };
    // The node at each depth; depth 0 is `base`.
    let mut stack: Vec<usize> = vec![base];
    loop {
        // Line start: count tabs, skip blank lines.
        let mut tabs = 0;
        while p.peek() == Some(b'\t') {
            tabs += 1;
            p.i += 1;
        }
        match p.peek() {
            None => return Ok(()),
            Some(b'\r') | Some(b'\n') => {
                p.newline();
                continue;
            }
            _ => {}
        }
        let name = p.name()?;
        let depth = tabs + 1;
        if depth > stack.len() {
            return Err(p.error("unexpected indentation"));
        }
        stack.truncate(depth);
        let parent = stack[depth - 1];
        let node = if name == "." { parent } else { tree.ensure_child(parent, &name) };
        tree.nodes[node].persist = true;
        p.spaces();
        if p.peek() == Some(b'=') {
            p.i += 1;
            p.spaces();
            tree.clear_data(node);
            loop {
                let v = p.value()?;
                encode(&v, &mut tree.nodes[node].data);
                p.spaces();
                if p.peek() == Some(b',') {
                    p.i += 1;
                    p.spaces();
                    continue;
                }
                break;
            }
        }
        p.spaces();
        match p.peek() {
            None => {}
            Some(b'\r') | Some(b'\n') => p.newline(),
            Some(_) => return Err(p.error("expected end of line")),
        }
        if name != "." {
            stack.push(node);
        }
    }
}

struct TextParser<'a> {
    s: &'a [u8],
    i: usize,
    line: usize,
}

impl TextParser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn error(&self, what: &str) -> String {
        format!("line {}: {what}", self.line)
    }

    fn newline(&mut self) {
        if self.peek() == Some(b'\r') {
            self.i += 1;
        }
        if self.peek() == Some(b'\n') {
            self.i += 1;
        }
        self.line += 1;
    }

    fn spaces(&mut self) {
        while self.peek() == Some(b' ') {
            self.i += 1;
        }
    }

    fn name(&mut self) -> Result<String, String> {
        let mut out = Vec::new();
        while let Some(c) = self.peek() {
            match c {
                b'\\' => {
                    self.i += 1;
                    if let Some(next) = self.peek() {
                        out.push(next);
                        self.i += 1;
                    }
                }
                b' ' | b'=' | b'\r' | b'\n' | b'\t' => break,
                _ => {
                    out.push(c);
                    self.i += 1;
                }
            }
        }
        if out.is_empty() {
            return Err(self.error("expected a name"));
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    fn eat(&mut self, word: &str) -> bool {
        if self.s[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: u8) -> Result<(), String> {
        self.spaces();
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(self.error(&format!("expected '{}'", c as char)))
        }
    }

    fn string(&mut self) -> Result<String, String> {
        // `{"..."}` is a raw block that may span lines; `"..."` takes escapes.
        if self.eat("{\"") {
            let start = self.i;
            while self.i < self.s.len() && !self.s[self.i..].starts_with(b"\"}") {
                if self.s[self.i] == b'\n' {
                    self.line += 1;
                }
                self.i += 1;
            }
            let body = String::from_utf8_lossy(&self.s[start..self.i]).into_owned();
            if !self.eat("\"}") {
                return Err(self.error("unterminated text block"));
            }
            return Ok(body);
        }
        self.expect(b'"')?;
        let mut out = Vec::new();
        loop {
            match self.peek() {
                None => return Err(self.error("unterminated string")),
                Some(b'"') => {
                    self.i += 1;
                    break;
                }
                Some(b'\\') => {
                    self.i += 1;
                    match self.peek() {
                        Some(b'n') => out.push(b'\n'),
                        Some(b't') => out.push(b'\t'),
                        Some(c) => out.push(c),
                        None => return Err(self.error("unterminated string")),
                    }
                    self.i += 1;
                }
                Some(c) => {
                    if c == b'\n' {
                        self.line += 1;
                    }
                    out.push(c);
                    self.i += 1;
                }
            }
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    fn number(&mut self) -> Result<f32, String> {
        let start = self.i;
        if matches!(self.peek(), Some(b'-' | b'+')) {
            self.i += 1;
        }
        while let Some(c) = self.peek() {
            let exp_sign = matches!(c, b'+' | b'-') && matches!(self.s.get(self.i - 1), Some(b'e' | b'E'));
            if c.is_ascii_digit() || c == b'.' || c == b'e' || c == b'E' || exp_sign {
                self.i += 1;
            } else {
                break;
            }
        }
        let text = std::str::from_utf8(&self.s[start..self.i]).unwrap_or("");
        text.parse::<f64>().map(|v| v as f32).map_err(|_| self.error(&format!("bad number '{text}'")))
    }

    fn items(&mut self) -> Result<Vec<(Value, Option<Value>)>, String> {
        self.expect(b'(')?;
        let mut items = Vec::new();
        self.spaces();
        if self.peek() == Some(b')') {
            self.i += 1;
            return Ok(items);
        }
        loop {
            self.spaces();
            let key = self.value()?;
            self.spaces();
            let value = if self.peek() == Some(b'=') {
                self.i += 1;
                self.spaces();
                Some(self.value()?)
            } else {
                None
            };
            items.push((key, value));
            self.spaces();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b')') => {
                    self.i += 1;
                    return Ok(items);
                }
                _ => return Err(self.error("expected ',' or ')'")),
            }
        }
    }

    fn value(&mut self) -> Result<Value, String> {
        self.spaces();
        match self.peek() {
            Some(b'"') | Some(b'{') => Ok(Value::Str(self.string()?)),
            Some(b'/') => {
                let start = self.i;
                while let Some(c) = self.peek() {
                    if c.is_ascii_alphanumeric() || c == b'_' || c == b'/' {
                        self.i += 1;
                    } else {
                        break;
                    }
                }
                Ok(Value::Path(String::from_utf8_lossy(&self.s[start..self.i]).into_owned()))
            }
            Some(c) if c.is_ascii_digit() || c == b'-' || c == b'+' || c == b'.' => Ok(Value::Num(self.number()?)),
            _ => {
                if self.eat("null") {
                    Ok(Value::Null)
                } else if self.eat("alist") {
                    let items = self.items()?;
                    Ok(Value::Alist(items.into_iter().map(|(k, v)| (k, v.unwrap_or(Value::Null))).collect()))
                } else if self.eat("list") {
                    Ok(Value::List(self.items()?))
                } else if self.eat("object") {
                    self.expect(b'(')?;
                    self.spaces();
                    let path = self.string()?;
                    self.expect(b')')?;
                    Ok(Value::Obj(path))
                } else if self.eat("matrix") {
                    let items = self.items()?;
                    let mut m = [0f32; 6];
                    for (slot, (v, _)) in m.iter_mut().zip(items) {
                        if let Value::Num(n) = v {
                            *slot = n;
                        }
                    }
                    Ok(Value::Matrix(m))
                } else if self.eat("filedata") {
                    self.expect(b'(')?;
                    self.spaces();
                    let params = self.string()?;
                    self.expect(b',')?;
                    self.spaces();
                    let body = self.string()?;
                    self.expect(b')')?;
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
                    Ok(Value::Res(Resource { name, kind, data: base64_decode(&body) }))
                } else {
                    Err(self.error("expected a value"))
                }
            }
        }
    }
}

/// Split a savefile path into components relative to `cd` (absolute
/// components). `/` starts at the root; a segment of dots goes up one level
/// per dot after the first, so `.` stays and `..` is the parent (dd.exe
/// `SavefilePath::SetPath`).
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
            out.push(seg.chars().take(255).collect());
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
        let base = tree.ensure(&["imp".to_string()]);
        import_text(&mut tree, base, text).unwrap();
        let out = export_text(&tree, base, &|_| None);
        assert_eq!(out, "\na = 1\nb = \"x\\ny\"\nc\n\td = list(1,\"q\" = 2)\ne = 15000000512\nf = /datum/w\n");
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
