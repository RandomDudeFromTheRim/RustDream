//! `/savefile` in the VM: handles, the current directory and buffer cursor,
//! `<<`/`>>`, `F["path"]`, the `cd`/`dir`/`eof`/`name`/`byond_version` vars,
//! `ExportText`/`ImportText`/`Flush`/`Lock`/`Unlock`, and objects through
//! `Write()`/`Read()`. The tree and the file format are in `savefile.rs`.
//!
//! Every change is written through to disk, so a file is always what dd.exe
//! would read back; two handles on one path share the tree, as dd.exe shares
//! one open instance.

use super::savefile::{self as fmt, Resource, Tree, Value};
use super::state::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

/// One open file (or a temporary savefile, which has no path).
pub(crate) struct SaveFile {
    pub(crate) tree: Tree,
    path: Option<PathBuf>,
    /// Length and modification time of the file as last read or written, so a
    /// later `new /savefile` on the same path notices outside changes.
    stamp: Option<(u64, Option<std::time::SystemTime>)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Idle,
    Read,
    Write,
}

/// The current directory and where `<<`/`>>` are in its buffer.
#[derive(Clone, Debug)]
struct Cursor {
    cd: Vec<String>,
    pos: usize,
    mode: Mode,
}

impl Cursor {
    fn at(cd: Vec<String>) -> Self {
        Cursor { cd, pos: 0, mode: Mode::Idle }
    }
}

struct Handle {
    file: Rc<RefCell<SaveFile>>,
    cursor: Cursor,
    name: String,
    key: Option<String>,
    /// This handle's `byond_version | byond_build << 16`: the world default
    /// until the file is first used, then the file's header (dd.exe loads a
    /// savefile lazily, so reading the var first still shows the default).
    compat: u32,
    loaded: bool,
    /// The list `F.dir` returns (one per handle).
    dir_list: Option<u32>,
}

/// One top-level `<<` or `>>`: the objects it has written (by object id) or
/// read (by directory), so repeated references share one directory or object
/// and cycles end (DM reference, savefile `<<`).
#[derive(Default)]
struct Op {
    depth: u32,
    written: HashMap<u32, Vec<String>>,
    read: HashMap<Vec<String>, Val>,
}

/// A handle's `dir` list: it shows the children of the current directory, and
/// editing it edits the savefile (dd.exe's `dir` is live).
struct DirView {
    sf: u32,
    /// The directory and names the list showed when last refreshed.
    cd: Vec<String>,
    shown: Vec<String>,
}

#[derive(Default)]
pub(crate) struct SavefileStore {
    handles: HashMap<u32, Handle>,
    ops: HashMap<u32, Op>,
    /// `F.dir` lists: list id -> the view it shows.
    dir_lists: HashMap<u32, DirView>,
    /// The DMB's minimum-compatibility version (`min compatibility v514`).
    dmb_compat: u32,
}

impl SavefileStore {
    pub(crate) fn new(dmb_compat: u32) -> Self {
        SavefileStore { dmb_compat, ..Self::default() }
    }

    /// The savefile object was deleted.
    pub(crate) fn remove(&mut self, id: &u32) {
        self.handles.remove(id);
        self.ops.remove(id);
        self.dir_lists.retain(|_, view| view.sf != *id);
    }
}

/// Built-in vars that a default `Write()` never stores (tmp in BYOND).
const TMP_BUILTINS: &[&str] = &[
    "type", "parent_type", "vars", "verbs", "contents", "loc", "locs", "vis_locs", "appearance",
    "client", "group", "pixloc", "bounds", "ckey",
];
/// Built-in list vars dd.exe skips while empty.
const EMPTY_SKIPPED: &[&str] = &["overlays", "underlays", "filters", "vis_contents"];

fn disk_stamp(path: &std::path::Path) -> Option<(u64, Option<std::time::SystemTime>)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

impl Vm<'_> {
    pub(crate) fn is_savefile(&self, v: Val) -> bool {
        v.tag == 0x29 && self.builtin_types.borrow().get(&v.data).is_some_and(|t| t.path == "/savefile")
    }

    // -- opening ----------------------------------------------------------

    /// `new /savefile(name, timeout)`: open or create the file, or a
    /// temporary savefile when the name is empty.
    pub(crate) fn savefile_open(&self, f: &Frame, sf: u32, argv: &[Val]) {
        let arg = argv.first().copied().unwrap_or_else(Val::null);
        let mut temp_data: Option<Vec<u8>> = None;
        let name = match arg.tag {
            0x00 => String::new(),
            0x0c => {
                // A cache entry is copied into a temporary file (DM reference).
                temp_data = self.icon_store.resource(arg.data).map(|b| b.into_owned());
                String::new()
            }
            _ => self.render_val(&arg),
        };
        if name.is_empty() {
            let tree = temp_data
                .as_deref()
                .and_then(|b| Tree::parse(b).ok())
                .unwrap_or_default();
            let seed = self.rng.get() ^ (u64::from(sf) << 17) ^ 0x9E37_79B9_7F4A_7C15;
            let tmp = format!("{:08X}", (seed.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32);
            let file = Rc::new(RefCell::new(SaveFile { tree, path: None, stamp: None }));
            let compat = self.default_savefile_compat();
            self.savefiles.borrow_mut().handles.insert(sf, Handle { file, cursor: Cursor::at(Vec::new()), name: tmp, key: None, compat, loaded: false, dir_list: None });
            return;
        }
        let path = self.resolve_path(&name);
        let key = path.to_string_lossy().to_lowercase().replace('\\', "/");
        let stamp = disk_stamp(&path);
        let shared = {
            let store = self.savefiles.borrow();
            store
                .handles
                .values()
                .find(|h| h.key.as_deref() == Some(key.as_str()) && h.file.borrow().stamp == stamp && stamp.is_some())
                .map(|h| h.file.clone())
        };
        let file = match shared {
            Some(file) => file,
            None => {
                let tree = match std::fs::read(&path) {
                    Ok(bytes) => Tree::parse(&bytes).unwrap_or_else(|why| {
                        eprintln!("Ccorrupt or invalid savefile '{name}'");
                        self.diagnose(f, format!("savefile '{name}' could not be read: {why}"));
                        Tree::new()
                    }),
                    Err(_) => {
                        // dd.exe creates the file (and its directories) on open.
                        if let Some(parent) = path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        if std::fs::write(&path, []).is_err() {
                            eprintln!("BYOND Error: failed to open file {name}");
                        }
                        Tree::new()
                    }
                };
                Rc::new(RefCell::new(SaveFile { tree, stamp: disk_stamp(&path), path: Some(path) }))
            }
        };
        let compat = self.default_savefile_compat();
        self.savefiles
            .borrow_mut()
            .handles
            .insert(sf, Handle { file, cursor: Cursor::at(Vec::new()), name, key: Some(key), compat, loaded: false, dir_list: None });
    }

    /// A new file's `byond_version` and `byond_build`: what the world sets at
    /// compile time (TG: `/savefile/byond_version = MIN_COMPILER_VERSION`),
    /// else 514 for a world whose DMB is compatible with versions before 515
    /// and 0 otherwise (DM reference; dd.exe writes 514 into the header of a
    /// file made by a `min compatibility v514` world).
    fn default_savefile_compat(&self) -> u32 {
        let fallback = if self.savefiles.borrow().dmb_compat < 515 { 514 } else { 0 };
        let Some(class) = self.class_paths.iter().position(|p| p == "/savefile") else { return fallback };
        let read = |name: &str| {
            self.string_ids_of(name)
                .into_iter()
                .find_map(|id| class_default_value(&self.class_defaults, &self.class_tags_rc, class as u32, id))
                .map(|v| v.as_f32() as u32 & 0xFFFF)
        };
        read("byond_version").unwrap_or(fallback) | read("byond_build").unwrap_or(0) << 16
    }

    fn string_ids_of(&self, name: &str) -> Vec<u32> {
        let mut ids: Vec<u32> = self
            .strings
            .iter()
            .enumerate()
            .filter(|(_, s)| s.as_str() == name)
            .map(|(i, _)| i as u32)
            .collect();
        if ids.is_empty() {
            ids.push(self.alloc_string(name.to_owned()));
        }
        ids
    }

    fn save_savefile(&self, sf: u32) {
        let file = match self.savefiles.borrow().handles.get(&sf) {
            Some(h) => h.file.clone(),
            None => return,
        };
        let mut file = file.borrow_mut();
        let Some(path) = file.path.clone() else { return };
        let bytes = file.tree.to_bytes();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let wrote_data = !bytes.is_empty();
        if std::fs::write(&path, bytes).is_ok() {
            file.stamp = disk_stamp(&path);
            file.tree.header_written |= wrote_data;
        }
    }

    /// The world's `.rsc` file with exactly these contents, as (cache id,
    /// name). dd.exe keys its resource cache by content, so a stored icon that
    /// is an unchanged `.dmi` from the rsc carries that file's name.
    fn rsc_file(&self, data: &[u8]) -> Option<(u32, String)> {
        let crc = fmt::byond_crc(data);
        let resources = self.icon_store.resources().ok()?;
        let id = resources
            .cache_entries()
            .iter()
            .enumerate()
            .filter(|(_, key)| key.0 == crc)
            .map(|(i, _)| i as u32)
            .find(|&i| resources.get(i) == Some(data))?;
        Some((id, resources.name(id)?.to_owned()))
    }

    /// The first use of a handle loads the file, taking its header's
    /// compatibility version.
    fn savefile_load(&self, sf: u32) {
        let dir_list = self.savefiles.borrow().handles.get(&sf).and_then(|h| h.dir_list);
        if let Some(list) = dir_list {
            self.savefile_dir_changed(list);
        }
        let mut store = self.savefiles.borrow_mut();
        let Some(h) = store.handles.get_mut(&sf) else { return };
        if h.loaded {
            return;
        }
        h.loaded = true;
        let (written, compat) = {
            let file = h.file.borrow();
            (file.tree.header_written, file.tree.compat)
        };
        if written {
            h.compat = compat;
        }
    }

    fn handle_compat(&self, sf: u32) -> u32 {
        self.savefiles.borrow().handles.get(&sf).map_or(0, |h| h.compat)
    }

    /// The `.sav` bytes of a savefile, for `fcopy(F, dst)`.
    pub(crate) fn savefile_bytes(&self, sf: u32) -> Option<Vec<u8>> {
        self.savefile_load(sf);
        Some(self.handle_file(sf)?.borrow().tree.to_bytes())
    }

    fn handle_file(&self, sf: u32) -> Option<Rc<RefCell<SaveFile>>> {
        self.savefiles.borrow().handles.get(&sf).map(|h| h.file.clone())
    }

    fn cursor(&self, sf: u32) -> Option<Cursor> {
        self.savefiles.borrow().handles.get(&sf).map(|h| h.cursor.clone())
    }

    fn set_cursor(&self, sf: u32, cursor: Cursor) {
        if let Some(h) = self.savefiles.borrow_mut().handles.get_mut(&sf) {
            h.cursor = cursor;
        }
    }

    /// Run `body` with the current directory moved to `path` (relative to the
    /// current one), then put the directory and buffer position back, as
    /// dd.exe does around `F["path"]` and object directories.
    fn at_path<T>(&self, sf: u32, path: &[String], body: impl FnOnce() -> T) -> T {
        let saved = self.cursor(sf);
        if let Some(file) = self.handle_file(sf) {
            file.borrow_mut().tree.ensure(path);
        }
        self.set_cursor(sf, Cursor::at(path.to_vec()));
        let out = body();
        if let Some(saved) = saved {
            self.set_cursor(sf, saved);
        }
        out
    }

    fn op_enter(&self, sf: u32) {
        self.savefiles.borrow_mut().ops.entry(sf).or_default().depth += 1;
    }

    fn op_leave(&self, sf: u32) {
        let mut store = self.savefiles.borrow_mut();
        if let Some(op) = store.ops.get_mut(&sf) {
            op.depth -= 1;
            if op.depth == 0 {
                store.ops.remove(&sf);
            }
        }
    }

    // -- writing ----------------------------------------------------------

    /// `F << value`: write at the current position of the current buffer.
    /// The first write after `cd` (or after reading) replaces the buffer.
    pub(crate) fn savefile_output(&self, f: &Frame, sf: u32, value: Val, depth: usize) -> Result<(), String> {
        self.savefile_load(sf);
        let Some(file) = self.handle_file(sf) else { return Ok(()) };
        let Some(mut cursor) = self.cursor(sf) else { return Ok(()) };
        let compat = self.handle_compat(sf);
        self.op_enter(sf);
        {
            let mut file = file.borrow_mut();
            let node = file.tree.ensure(&cursor.cd);
            if cursor.mode != Mode::Write {
                file.tree.clear_data(node);
                cursor.pos = 0;
                cursor.mode = Mode::Write;
            }
            file.tree.nodes[node].persist = true;
        }
        let mut deferred = Vec::new();
        let encoded = self.to_value(f, sf, &cursor.cd, value, &mut deferred);
        let mut bytes = Vec::new();
        {
            let mut file = file.borrow_mut();
            let version = compat & 0xFFFF;
            if !file.tree.header_written {
                file.tree.compat = compat;
            }
            let mut enc = fmt::Encoder { out: &mut bytes, long_strings: version == 0 || version >= 515, used_long: false };
            enc.value(&encoded);
            // The long string form raises the header's read versions, which
            // reach the disk only with the file's first data (dd.exe).
            if enc.used_long && !file.tree.header_written {
                file.tree.read_version = 515;
                file.tree.read_version2 = 515;
            }
            let node = file.tree.ensure(&cursor.cd);
            let data = &mut file.tree.nodes[node].data;
            data.truncate(cursor.pos);
            data.extend_from_slice(&bytes);
            cursor.pos = data.len();
        }
        self.set_cursor(sf, cursor);
        let mut result = Ok(());
        for (obj, dir) in deferred {
            result = self.write_object(f, sf, obj, dir, depth);
            if result.is_err() {
                break;
            }
        }
        self.op_leave(sf);
        self.save_savefile(sf);
        self.refresh_dir(sf);
        result
    }

    /// `F["path"] << value` and `F["path"] = value`: replace that buffer.
    pub(crate) fn savefile_write(&self, f: &Frame, sf: u32, key: &str, value: Val, depth: usize) -> Result<(), String> {
        self.savefile_load(sf);
        let Some(cursor) = self.cursor(sf) else { return Ok(()) };
        let path = fmt::resolve_path(&cursor.cd, key);
        self.at_path(sf, &path, || self.savefile_output(f, sf, value, depth))
    }

    /// The buffer encoding of `v`, written in directory `node`. Objects get a
    /// `.N` directory there, filled once the value itself is written.
    fn to_value(&self, f: &Frame, sf: u32, node: &[String], v: Val, deferred: &mut Vec<(Val, Vec<String>)>) -> Value {
        match v.tag {
            0x00 => Value::Null,
            0x2A => Value::Num(v.as_f32()),
            0x06 => Value::Str(self.string_of(v.data)),
            0x08..=0x0B | 0x20 | 0x3F => self
                .class_paths
                .get(v.data as usize)
                .map_or(Value::Null, |p| Value::Path(p.clone())),
            0x26 => self.proc_paths.get(v.data as usize).map_or(Value::Null, |p| Value::Path(p.clone())),
            0x24 => builtin_type_path(v.data).map_or(Value::Null, |p| Value::Path(p.to_owned())),
            0x28 => {
                let lists = f.lists();
                let alist = lists.is_alist(v.data);
                if alist {
                    let pairs = lists.values_of(v.data);
                    drop(lists);
                    Value::Alist(
                        pairs
                            .into_iter()
                            .map(|(k, val)| (self.to_value(f, sf, node, k, deferred), self.to_value(f, sf, node, val, deferred)))
                            .collect(),
                    )
                } else {
                    let items = lists.items(v.data);
                    let values: Vec<Option<Val>> = items
                        .iter()
                        .map(|k| if k.tag == 0x2A { None } else { lists.get(v.data, *k) })
                        .collect();
                    drop(lists);
                    Value::List(
                        items
                            .into_iter()
                            .zip(values)
                            .map(|(k, val)| {
                                let key = self.to_value(f, sf, node, k, deferred);
                                (key, val.map(|val| self.to_value(f, sf, node, val, deferred)))
                            })
                            .collect(),
                    )
                }
            }
            0x0c => {
                let name = self.icon_store.resource_name(v.data).unwrap_or_default();
                match self.icon_store.resource(v.data) {
                    Some(data) => {
                        let data = data.into_owned();
                        let kind = if name.is_empty() && data.starts_with(b"\x89PNG") { 3 } else { fmt::file_type_of(&name) };
                        Value::Res(Resource { name, kind, data })
                    }
                    None => Value::Null,
                }
            }
            0x27 => {
                let name = self.string_of(v.data);
                match std::fs::read(self.resolve_path(&name)) {
                    Ok(data) => Value::Res(Resource { kind: fmt::file_type_of(&name), name, data }),
                    Err(_) => Value::Null,
                }
            }
            super::icons::PIXELS => self.icon_object_value(sf, node, v),
            0x29 => self.object_value(f, sf, node, v, deferred),
            _ => {
                self.diagnose(f, format!("savefile cannot store {}", self.describe_arg(f, v)));
                Value::Null
            }
        }
    }

    fn object_value(&self, f: &Frame, sf: u32, node: &[String], v: Val, deferred: &mut Vec<(Val, Vec<String>)>) -> Value {
        let builtin = self.builtin_types.borrow().get(&v.data).map(|t| t.path.clone());
        match builtin.as_deref() {
            Some("/matrix") => {
                return self.matrix_components(f, v).map_or(Value::Null, Value::Matrix);
            }
            // A savefile inside a savefile is stored as its file (type 7, .sav)
            // and reads back as a cache file (DM reference, savefile `>>`).
            Some("/savefile") => {
                if v.data == sf {
                    return Value::Null;
                }
                let name = self.savefiles.borrow().handles.get(&v.data).map(|h| h.name.clone()).unwrap_or_default();
                return match self.savefile_bytes(v.data) {
                    Some(data) => Value::Res(Resource { name, kind: 7, data }),
                    None => Value::Null,
                };
            }
            _ => {}
        }
        let class = f.objects.borrow().get(v.data as usize).map(|o| o.class_id);
        let Some(class) = class.filter(|&c| c != DELETED_CLASS) else { return Value::Null };
        let path = builtin.or_else(|| self.class_paths.get(class as usize).cloned()).unwrap_or_default();
        if path == "/icon" {
            return self.icon_object_value(sf, node, v);
        }
        if path == "/client" || class == BUILTIN_CLIENT_CLASS || path == "/image" || path.starts_with("/image/")
            || path == "/mutable_appearance" || path.starts_with("/mutable_appearance/")
        {
            self.diagnose(f, format!("savefile cannot store {path} values yet"));
            return Value::Null;
        }
        let known = self.savefiles.borrow().ops.get(&sf).and_then(|op| op.written.get(&v.data).cloned());
        if let Some(dir) = known {
            return Value::Obj(fmt::relative_path(node, &dir));
        }
        let Some(file) = self.handle_file(sf) else { return Value::Null };
        let name = {
            let mut file = file.borrow_mut();
            let at = file.tree.ensure(node);
            let name = file.tree.free_object_name(at);
            let dir = file.tree.ensure_child(at, &name);
            file.tree.nodes[dir].persist = true;
            name
        };
        let mut dir = node.to_vec();
        dir.push(name.clone());
        if let Some(op) = self.savefiles.borrow_mut().ops.get_mut(&sf) {
            op.written.insert(v.data, dir.clone());
        }
        deferred.push((v, dir));
        Value::Obj(name)
    }

    /// An icon is stored as an `/icon` object directory whose `icon` buffer
    /// holds the DMI file (dd.exe).
    fn icon_object_value(&self, sf: u32, node: &[String], v: Val) -> Value {
        let Some(data) = self.icon_file_bytes(v) else { return Value::Null };
        let Some(file) = self.handle_file(sf) else { return Value::Null };
        let mut file = file.borrow_mut();
        let at = file.tree.ensure(node);
        let name = file.tree.free_object_name(at);
        let dir = file.tree.ensure_child(at, &name);
        file.tree.nodes[dir].persist = true;
        let ty = file.tree.ensure_child(dir, "type");
        file.tree.clear_data(ty);
        fmt::encode(&Value::Path("/icon".into()), &mut file.tree.nodes[ty].data);
        let icon = file.tree.ensure_child(dir, "icon");
        file.tree.clear_data(icon);
        let file_name = self.rsc_file(&data).map(|(_, n)| n).unwrap_or_default();
        fmt::encode(&Value::Res(Resource { name: file_name, kind: 3, data }), &mut file.tree.nodes[icon].data);
        Value::Obj(name)
    }

    /// Fill an object's directory: its `type`, then its `Write()`.
    fn write_object(&self, f: &Frame, sf: u32, obj: Val, dir: Vec<String>, depth: usize) -> Result<(), String> {
        let class = f.objects.borrow().get(obj.data as usize).map(|o| o.class_id);
        let Some(class) = class else { return Ok(()) };
        let path = self
            .builtin_types
            .borrow()
            .get(&obj.data)
            .map(|t| t.path.clone())
            .or_else(|| self.class_paths.get(class as usize).cloned())
            .unwrap_or_default();
        self.at_path(sf, &dir, || {
            if let Some(file) = self.handle_file(sf) {
                let mut file = file.borrow_mut();
                let at = file.tree.ensure(&dir);
                let node = file.tree.ensure_child(at, "type");
                file.tree.clear_data(node);
                fmt::encode(&Value::Path(path.clone()), &mut file.tree.nodes[node].data);
            }
            let sf_val = Val::object(sf);
            match self.class_method(class as usize, "Write") {
                Some(proc) => {
                    self.call_frame(proc, vec![sf_val], depth + 1, obj, f)?;
                    self.suspended.set(false);
                }
                None => self.default_write(f, sf, obj, depth)?,
            }
            Ok(())
        })
    }

    /// The vars a default `Write()`/`Read()` covers, as (field id, name).
    fn saved_vars(&self, class: u32) -> Vec<(u32, String)> {
        let mut out: Vec<(u32, String)> = Vec::new();
        if let Some(declared) = self.class_saved_vars.get(class as usize) {
            for &id in declared {
                out.push((id, self.string_of(id)));
            }
        }
        let tag = self.class_tags_rc.get(class as usize).copied().unwrap_or(0x20);
        if let Some(builtins) = self.builtin_var_ids.get(&tag) {
            for &id in builtins {
                let name = self.string_of(id);
                let tmp = TMP_BUILTINS.contains(&name.as_str())
                    || (tag != 0x0A && matches!(name.as_str(), "x" | "y" | "z"));
                if !tmp && !out.iter().any(|(_, n)| *n == name) {
                    out.push((id, name));
                }
            }
        }
        out
    }

    fn same_value(&self, a: Val, b: Val) -> bool {
        if a.tag == 0x06 && b.tag == 0x06 {
            return a.data == b.data || self.string_of(a.data) == self.string_of(b.data);
        }
        val_eq(&a, &b)
    }

    /// BYOND's default `datum/Write()`: every saved var that differs from its
    /// initial value, each into the directory of the same name.
    fn default_write(&self, f: &Frame, sf: u32, obj: Val, depth: usize) -> Result<(), String> {
        let class = match f.objects.borrow().get(obj.data as usize) {
            Some(o) => o.class_id,
            None => return Ok(()),
        };
        for (id, name) in self.saved_vars(class) {
            let own = f.objects.borrow().get(obj.data as usize).and_then(|o| o.fields.get(&id).copied());
            let Some(value) = own else { continue };
            let initial = class_default_value(&self.class_defaults, &self.class_tags_rc, class, id).unwrap_or_else(Val::null);
            if self.same_value(value, initial) {
                continue;
            }
            if value.tag == 0x28 && EMPTY_SKIPPED.contains(&name.as_str()) && f.lists().len(value.data) == 0 {
                continue;
            }
            self.savefile_write(f, sf, &name, value, depth)?;
        }
        Ok(())
    }

    // -- reading ----------------------------------------------------------

    /// `F >> var`: the next value in the current buffer, or null at its end.
    pub(crate) fn savefile_input(&self, f: &Frame, sf: u32, depth: usize) -> Result<Val, String> {
        self.savefile_load(sf);
        let Some(file) = self.handle_file(sf) else { return Ok(Val::null()) };
        let Some(mut cursor) = self.cursor(sf) else { return Ok(Val::null()) };
        let value = {
            let mut file = file.borrow_mut();
            let node = file.tree.ensure(&cursor.cd);
            if cursor.mode != Mode::Read {
                cursor.pos = 0;
                cursor.mode = Mode::Read;
            }
            let data = &file.tree.nodes[node].data;
            let mut pos = cursor.pos;
            let v = fmt::decode(data, &mut pos);
            cursor.pos = pos;
            v
        };
        let node_path = cursor.cd.clone();
        self.set_cursor(sf, cursor);
        let Some(value) = value else { return Ok(Val::null()) };
        self.op_enter(sf);
        let out = self.from_value(f, sf, &node_path, &value, depth);
        self.op_leave(sf);
        out
    }

    /// `F["path"] >> var` and `var = F["path"]`: the first value at that path.
    pub(crate) fn savefile_read(&self, f: &Frame, sf: u32, key: &str, depth: usize) -> Result<Val, String> {
        self.savefile_load(sf);
        let Some(cursor) = self.cursor(sf) else { return Ok(Val::null()) };
        let path = fmt::resolve_path(&cursor.cd, key);
        self.at_path(sf, &path, || self.savefile_input(f, sf, depth))
    }

    fn from_value(&self, f: &Frame, sf: u32, node: &[String], v: &Value, depth: usize) -> Result<Val, String> {
        Ok(match v {
            Value::Null => Val::null(),
            Value::Num(n) => Val::num(*n),
            Value::Str(s) => Val { tag: 0x06, data: self.alloc_string(s.clone()) },
            Value::Path(p) => match self.path_value(p) {
                Some(v) => v,
                None => {
                    eprintln!("Warning: type read from file ({p}) is not defined");
                    Val::null()
                }
            },
            Value::Res(r) => match self.rsc_file(&r.data) {
                Some((id, _)) => Val { tag: 0x0c, data: id },
                None => self.icon_store.cache_resource(r.name.clone(), r.data.clone()),
            },
            Value::Matrix(m) => self.new_matrix(f, *m).unwrap_or_else(Val::null),
            Value::List(items) => {
                let mut keys = Vec::with_capacity(items.len());
                let mut pairs = Vec::new();
                for (k, val) in items {
                    let key = self.from_value(f, sf, node, k, depth)?;
                    keys.push(key);
                    if let Some(val) = val {
                        pairs.push((key, self.from_value(f, sf, node, val, depth)?));
                    }
                }
                let id = f.push_list(Vec::new());
                f.lists().append(id, &keys, &pairs);
                Val { tag: 0x28, data: id }
            }
            Value::Alist(items) => {
                let id = f.lists().create(Vec::new(), true);
                for (k, val) in items {
                    let key = self.from_value(f, sf, node, k, depth)?;
                    let value = self.from_value(f, sf, node, val, depth)?;
                    f.lists().set(id, key, value);
                }
                Val { tag: 0x28, data: id }
            }
            Value::Obj(rel) => {
                let dir = fmt::resolve_path(node, rel);
                self.read_object(f, sf, dir, depth)?
            }
            Value::Unknown(tag) => {
                self.diagnose(f, format!("savefile value tag 0x{tag:02x} is not supported yet"));
                Val::null()
            }
        })
    }

    /// A type or proc path from its text, as `text2path` resolves it.
    fn path_value(&self, text: &str) -> Option<Val> {
        let found = {
            let mut index = self.class_index.borrow_mut();
            if index.is_empty() {
                for (i, path) in self.class_paths.iter().enumerate() {
                    index.entry(path.clone()).or_insert(i);
                }
            }
            index.get(text).copied()
        };
        if let Some(i) = found {
            return Some(Val { tag: class_type_tag(&self.class_paths[i]), data: i as u32 });
        }
        if let Some(&i) = self.proc_index.get(text) {
            return Some(Val { tag: 0x26, data: i as u32 });
        }
        (0..64).find(|&id| builtin_type_path(id) == Some(text)).map(|id| Val { tag: 0x24, data: id })
    }

    /// Recreate the object stored in directory `dir`: `new` of its `type`, then
    /// its `Read()` with that directory current.
    fn read_object(&self, f: &Frame, sf: u32, dir: Vec<String>, depth: usize) -> Result<Val, String> {
        let known = self.savefiles.borrow().ops.get(&sf).and_then(|op| op.read.get(&dir).copied());
        if let Some(v) = known {
            return Ok(v);
        }
        let Some(file) = self.handle_file(sf) else { return Ok(Val::null()) };
        let first = |name: &str| -> Option<Value> {
            let file = file.borrow();
            let mut p = dir.clone();
            p.push(name.to_owned());
            let node = file.tree.lookup(&p)?;
            fmt::decode(&file.tree.nodes[node].data, &mut 0)
        };
        let ty = match first("type") {
            Some(Value::Path(p) | Value::Str(p)) => p,
            _ => return Ok(Val::null()),
        };
        if ty == "/icon" {
            let Some(Value::Res(r)) = first("icon") else { return Ok(Val::null()) };
            let res = match self.rsc_file(&r.data) {
                Some((id, _)) => Val { tag: 0x0c, data: id },
                None => self.icon_store.cache_resource(r.name, r.data),
            };
            return Ok(self.icon_new(&[res]).unwrap_or_else(|_| Val::null()));
        }
        let class = match self.path_value(&ty) {
            Some(v) if matches!(v.tag, 0x08 | 0x09 | 0x0B | 0x20) => v.data,
            Some(v) if v.tag == 0x0A => {
                self.diagnose(f, format!("reading a saved turf ({ty}) is not supported yet"));
                return Ok(Val::null());
            }
            _ => {
                eprintln!("Warning: type read from file ({ty}) is not defined");
                return Ok(Val::null());
            }
        };
        let obj = self.savefile_new_object(f, class, depth)?;
        if let Some(op) = self.savefiles.borrow_mut().ops.get_mut(&sf) {
            op.read.insert(dir.clone(), obj);
        }
        self.at_path(sf, &dir, || -> Result<(), String> {
            match self.class_method(class as usize, "Read") {
                Some(proc) => {
                    self.call_frame(proc, vec![Val::object(sf)], depth + 1, obj, f)?;
                    self.suspended.set(false);
                }
                None => self.default_read(f, sf, obj, depth)?,
            }
            Ok(())
        })?;
        Ok(obj)
    }

    /// `new` of a class as a savefile read does it: `New()` gets one null
    /// argument (dd.exe).
    fn savefile_new_object(&self, f: &Frame, class_id: u32, depth: usize) -> Result<Val, String> {
        let tag = class_type_tag(&self.class_paths[class_id as usize]);
        let mut fields: HashMap<u32, Val> = HashMap::new();
        fields.insert(self.type_field, Val { tag, data: class_id });
        let id = {
            let mut objs = f.objects.borrow_mut();
            objs.push(ObjSlot { class_id, fields: fields.into(), created: alloc_creation_seq(&f.world) });
            (objs.len() - 1) as u32
        };
        let obj = Val::object(id);
        if matches!(tag, 0x08 | 0x09 | 0x0B) {
            f.world.note_mutation(MapMutation::Created(id));
        }
        if matches!(tag, 0x08 | 0x09) {
            set_loc(f, id, Val::null());
        }
        self.run_initializers(class_id, obj, depth)?;
        if let Some(proc) = self.find_new_proc(class_id) {
            self.call_frame(proc, vec![Val::null()], depth + 1, obj, f)?;
            self.suspended.set(false);
        }
        Ok(obj)
    }

    /// BYOND's default `datum/Read()`: each saved var that has a directory.
    fn default_read(&self, f: &Frame, sf: u32, obj: Val, depth: usize) -> Result<(), String> {
        let class = match f.objects.borrow().get(obj.data as usize) {
            Some(o) => o.class_id,
            None => return Ok(()),
        };
        let Some(cursor) = self.cursor(sf) else { return Ok(()) };
        let Some(file) = self.handle_file(sf) else { return Ok(()) };
        for (_, name) in self.saved_vars(class) {
            let mut p = cursor.cd.clone();
            p.push(name.clone());
            if file.borrow().tree.lookup(&p).is_none() {
                continue;
            }
            let value = self.savefile_read(f, sf, &name, depth)?;
            self.set_field_by_name(obj, &name, value);
        }
        Ok(())
    }

    /// `..()` into BYOND's `datum/Read()`/`Write()`, or a direct call of one
    /// with no DM override.
    pub(crate) fn savefile_datum_builtin(&self, name: &str, src: Val, argv: &[Val], f: &Frame, depth: usize) -> Option<Result<Val, String>> {
        if !matches!(name, "Read" | "Write") || src.tag != 0x29 {
            return None;
        }
        let sf = argv.first().copied().filter(|v| self.is_savefile(*v))?;
        let result = if name == "Write" {
            self.default_write(f, sf.data, src, depth)
        } else {
            self.default_read(f, sf.data, src, depth)
        };
        Some(result.map(|()| Val::null()))
    }

    // -- vars ---------------------------------------------------------------

    /// Reading `cd`, `dir`, `eof`, `name`, `byond_version` or `byond_build`.
    pub(crate) fn savefile_var(&self, f: &Frame, sf: u32, field: u32) -> Option<Val> {
        let name = self.string_of(field);
        if !matches!(name.as_str(), "cd" | "dir" | "eof" | "name" | "byond_version" | "byond_build") {
            return None;
        }
        if matches!(name.as_str(), "dir" | "eof") {
            self.savefile_load(sf);
        }
        let file = self.handle_file(sf)?;
        let cursor = self.cursor(sf)?;
        Some(match name.as_str() {
            "cd" => {
                let text = format!("/{}", cursor.cd.join("/"));
                Val { tag: 0x06, data: self.alloc_string(text) }
            }
            "name" => {
                let n = self.savefiles.borrow().handles.get(&sf).map(|h| h.name.clone()).unwrap_or_default();
                Val { tag: 0x06, data: self.alloc_string(n) }
            }
            "eof" => {
                let file = file.borrow();
                let len = file.tree.lookup(&cursor.cd).map_or(0, |n| file.tree.nodes[n].data.len());
                let pos = if cursor.mode == Mode::Idle { 0 } else { cursor.pos };
                Val::num(if pos >= len { 1.0 } else { 0.0 })
            }
            "dir" => {
                file.borrow_mut().tree.ensure(&cursor.cd);
                let existing = self.savefiles.borrow().handles.get(&sf).and_then(|h| h.dir_list);
                let id = existing.unwrap_or_else(|| {
                    let id = f.push_list(Vec::new());
                    let mut store = self.savefiles.borrow_mut();
                    if let Some(h) = store.handles.get_mut(&sf) {
                        h.dir_list = Some(id);
                    }
                    store.dir_lists.insert(id, DirView { sf, cd: Vec::new(), shown: Vec::new() });
                    id
                });
                self.refresh_dir(sf);
                Val { tag: 0x28, data: id }
            }
            "byond_version" => Val::num((self.handle_compat(sf) & 0xFFFF) as f32),
            _ => Val::num((self.handle_compat(sf) >> 16) as f32),
        })
    }

    /// Writing `cd`, `eof`, `byond_version` or `byond_build`. False for any
    /// other var, which the caller stores as usual.
    pub(crate) fn savefile_set_var(&self, sf: u32, field: u32, value: Val) -> bool {
        let name = self.string_of(field);
        if matches!(name.as_str(), "cd" | "eof") {
            self.savefile_load(sf);
        }
        let (Some(file), Some(mut cursor)) = (self.handle_file(sf), self.cursor(sf)) else { return false };
        match name.as_str() {
            "cd" => {
                let path = fmt::resolve_path(&cursor.cd, &self.render_val(&value));
                file.borrow_mut().tree.ensure(&path);
                self.set_cursor(sf, Cursor::at(path));
                self.refresh_dir(sf);
            }
            "eof" => {
                let n = value.as_f32();
                {
                    let mut file = file.borrow_mut();
                    let node = file.tree.ensure(&cursor.cd);
                    if n < 0.0 {
                        file.tree.clear_data(node);
                        cursor.pos = 0;
                        cursor.mode = Mode::Idle;
                    } else if n > 0.0 {
                        if cursor.mode == Mode::Idle {
                            cursor.mode = Mode::Read;
                        }
                        cursor.pos = file.tree.nodes[node].data.len();
                    } else {
                        cursor.pos = 0;
                    }
                }
                self.set_cursor(sf, cursor);
                if n < 0.0 {
                    self.save_savefile(sf);
                }
                self.refresh_dir(sf);
            }
            "byond_version" | "byond_build" => {
                // A new value is taken only when it is 0 or not below the current
                // one (dd.exe).
                let v = (value.as_f32().max(0.0) as u32).min(0xFFFF);
                let shift = if name == "byond_version" { 0 } else { 16 };
                if let Some(h) = self.savefiles.borrow_mut().handles.get_mut(&sf) {
                    let current = (h.compat >> shift) & 0xFFFF;
                    if v == 0 || v >= current {
                        h.compat = (h.compat & !(0xFFFF << shift)) | v << shift;
                    }
                }
            }
            "name" | "dir" => {}
            _ => return false,
        }
        true
    }

    /// Make a handle's `dir` list show the current directory's children.
    fn refresh_dir(&self, sf: u32) {
        let Some(list) = self.savefiles.borrow().handles.get(&sf).and_then(|h| h.dir_list) else { return };
        let (Some(file), Some(cursor)) = (self.handle_file(sf), self.cursor(sf)) else { return };
        let names: Vec<String> = {
            let file = file.borrow();
            file.tree.lookup(&cursor.cd).map_or_else(Vec::new, |node| {
                file.tree
                    .children(node)
                    .into_iter()
                    .map(|c| file.tree.nodes[c].name.clone())
                    .filter(|n| !fmt::is_hidden(n))
                    .collect()
            })
        };
        // dd.exe lists children by the id of their name in its string table:
        // names the DMB has come first, in its order, then names made at run
        // time. rustyond interns the same table, so its ids order the same way.
        let mut items: Vec<(u32, String)> = names.into_iter().map(|n| (self.alloc_string(n.clone()), n)).collect();
        items.sort_by_key(|(id, _)| *id);
        let names: Vec<String> = items.iter().map(|(_, n)| n.clone()).collect();
        let items: Vec<Val> = items.into_iter().map(|(id, _)| Val { tag: 0x06, data: id }).collect();
        self.lists().replace_items(list, items);
        if let Some(view) = self.savefiles.borrow_mut().dir_lists.get_mut(&list) {
            view.cd = cursor.cd;
            view.shown = names;
        }
    }

    /// A `dir` list was edited (`Add`, `Remove`, `+=`, `-=`, `dir[i] = name`):
    /// make the same change to the directory it shows. An added name may be a
    /// path (`"a/b"`); a name replaced in place renames that directory.
    pub(crate) fn savefile_dir_changed(&self, list: u32) {
        let (sf, cd, shown) = match self.savefiles.borrow().dir_lists.get(&list) {
            Some(view) => (view.sf, view.cd.clone(), view.shown.clone()),
            None => return,
        };
        let now: Vec<String> = self.lists().items(list).iter().map(|v| self.render_val(v)).collect();
        if now == shown {
            return;
        }
        let Some(file) = self.handle_file(sf) else { return };
        {
            let mut file = file.borrow_mut();
            let tree = &mut file.tree;
            let node = tree.ensure(&cd);
            let renames: Vec<(String, String)> = if now.len() == shown.len() {
                shown
                    .iter()
                    .zip(&now)
                    .filter(|(old, new)| old != new && !now.contains(old) && !shown.contains(new))
                    .map(|(old, new)| (old.clone(), new.clone()))
                    .collect()
            } else {
                Vec::new()
            };
            if !renames.is_empty() && renames.len() == shown.iter().zip(&now).filter(|(a, b)| a != b).count() {
                for (old, new) in renames {
                    if let Some(c) = tree.child(node, &old) {
                        tree.nodes[c].name = new;
                        tree.nodes[c].persist = true;
                    }
                }
            } else {
                for old in shown.iter().filter(|n| !now.contains(n)) {
                    if let Some(c) = tree.child(node, old) {
                        tree.remove(c);
                    }
                }
                for new in now.iter().filter(|n| !shown.contains(n)) {
                    let at = tree.ensure(&fmt::resolve_path(&cd, new));
                    tree.nodes[at].persist = true;
                }
            }
        }
        self.save_savefile(sf);
        self.refresh_dir(sf);
    }

    // -- procs --------------------------------------------------------------

    pub(crate) fn savefile_method(&self, sf: u32, name: &str, argv: &[Val]) -> Option<Result<Val, String>> {
        self.savefile_load(sf);
        let file = self.handle_file(sf)?;
        let cursor = self.cursor(sf)?;
        Some(Ok(match name {
            "ExportText" => {
                let path = argv.first().filter(|v| v.tag != 0).map(|v| self.render_val(v)).unwrap_or_default();
                let abs = fmt::resolve_path(&cursor.cd, &path);
                let file = file.borrow();
                let text = file.tree.lookup(&abs).map(|n| fmt::export_text(&file.tree, n, &|r| self.rsc_file(&r.data).map(|(_, name)| name))).unwrap_or_default();
                Val { tag: 0x06, data: self.alloc_string(text) }
            }
            "ImportText" => {
                let path = argv.first().filter(|v| v.tag != 0).map(|v| self.render_val(v)).unwrap_or_default();
                let source = argv.get(1).copied().unwrap_or_else(Val::null);
                let text = match source.tag {
                    0x27 => std::fs::read(self.resolve_path(&self.string_of(source.data)))
                        .map(|b| String::from_utf8_lossy(&b).into_owned())
                        .unwrap_or_default(),
                    _ => self.render_val(&source),
                };
                let abs = fmt::resolve_path(&cursor.cd, &path);
                let result = {
                    let mut file = file.borrow_mut();
                    let base = file.tree.ensure(&abs);
                    file.tree.nodes[base].persist = true;
                    fmt::import_text(&mut file.tree, base, &text)
                };
                self.save_savefile(sf);
                self.refresh_dir(sf);
                match result {
                    Ok(()) => Val::num(1.0),
                    Err(why) => {
                        eprintln!("BYOND Error: failed to parse savefile text at {why}");
                        Val::num(0.0)
                    }
                }
            }
            "Flush" => {
                self.save_savefile(sf);
                Val::null()
            }
            // One process holds every handle, so the lock is always ours.
            "Lock" | "Unlock" => Val::num(1.0),
            _ => return None,
        }))
    }
}
