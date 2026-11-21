//! DM writes to built-in vars with their own rules (`Vm::assign` calls these
//! before the plain store). Every rule is checked against dd.exe in
//! `tests/probes_diff/builtinwrites` and `tests/probes_diff/atomlists`:
//!
//! - Read-only vars raise `Cannot write to <kind>.<var>.` (`readonly_write_error`),
//!   whether written directly or through `vars[...]`.
//! - An appearance value is static: any write raises
//!   `Static appearances are not modifiable. (Attempted to assign appearance.<var>.)`.
//! - `L.len` on an alist only accepts 0; `V.len` on a vector only 2 or 3.
//! - An atom's `gender` takes only "neuter", "male", "female" or "plural".
//! - A turf, obj or mob's `contents` is a special list: `contents += A` moves A in,
//!   `contents -= A` moves A to null, `contents = L` makes L the contents. A
//!   non-movable value is "cannot append to list". No Enter/Entered runs.
//! - `vis_contents` keeps its own list of atoms and images, once each; anything
//!   else is dropped silently, and `vis_contents = L` copies L.
//! - `vis_locs = null` takes the atom out of every `vis_contents`.

use super::appearance::APPEARANCE;
use super::state::*;

/// Every var name some rule below (or `readonly_write_error`) applies to.
fn is_rule_var(name: &str) -> bool {
    matches!(
        name,
        "contents" | "domain" | "cpu" | "turf" | "area" | "realtime" | "loop_checks" | "port"
            | "executor" | "byond_version" | "system_type" | "timeofday" | "internet_address"
            | "host" | "icon_size" | "map_format" | "reachable" | "byond_build" | "timezone"
            | "movement_mode" | "tick_usage" | "map_cpu" | "type" | "verbs" | "address" | "gender"
            | "vars" | "script" | "inactivity" | "authenticate" | "parent_type" | "virtual_eye"
            | "computer_id" | "connection" | "loc" | "x" | "y" | "z" | "screen_loc" | "locs"
            | "group" | "vis_contents" | "vis_locs"
    )
}

impl Vm<'_> {
    /// Apply a built-in write rule to `var`. `Ok(true)` means the write is done;
    /// `Ok(false)` leaves it to the ordinary store.
    pub(crate) fn builtin_assign(&self, f: &Frame, var: &Var, value: Val) -> Result<bool, String> {
        let (owner, id) = match *var {
            Var::Field(id) => {
                let cache = f.cache.get();
                let owner = if cache == WORLD || matches!(cache.tag, 0x29 | 0x28 | VEC_TAG | APPEARANCE) {
                    cache
                } else if let Some(object) = field_target(f) {
                    Val::object(object as u32)
                } else {
                    return Ok(false);
                };
                (owner, id)
            }
            Var::CacheIndex => {
                let list = f.cache.get();
                let key = f.cache_key.get();
                if list.tag != 0x28 || key.tag != 0x06 {
                    return Ok(false);
                }
                match f.vars_proxies.borrow().get(&list.data).copied() {
                    Some(VarProxy::World) => (WORLD, key.data),
                    Some(VarProxy::Obj(object)) => (Val::object(object), key.data),
                    None => return Ok(false),
                }
            }
            _ => return Ok(false),
        };
        self.builtin_write(f, owner, id, value)
    }

    /// `D.vars[name] = value` (ListSet on a `vars` list): the same rules.
    pub(crate) fn builtin_vars_write(&self, f: &Frame, proxy: VarProxy, id: u32, value: Val) -> Result<bool, String> {
        let owner = match proxy {
            VarProxy::World => WORLD,
            VarProxy::Obj(object) => Val::object(object),
        };
        self.builtin_write(f, owner, id, value)
    }

    fn builtin_write(&self, f: &Frame, owner: Val, id: u32, value: Val) -> Result<bool, String> {
        let Some(name) = self.strings.get(id as usize).map(String::as_str) else { return Ok(false) };
        match owner.tag {
            APPEARANCE => {
                return Err(format!("Static appearances are not modifiable. (Attempted to assign appearance.{name}.)"));
            }
            0x28 if owner != WORLD_CONTENTS && id == f.len_id && f.lists().is_alist(owner.data) => {
                if value.as_f32() != 0.0 {
                    return Err("length of strict associative list can only be set to 0".into());
                }
                f.lists().clear(owner.data);
                return Ok(true);
            }
            VEC_TAG if id == f.len_id => {
                let n = value.as_f32();
                if value.tag != 0x2A || (n != 2.0 && n != 3.0) {
                    return Err("bad vector size".into());
                }
                return Ok(false);
            }
            0x28 | VEC_TAG => return Ok(false),
            _ => {}
        }
        // Most writes name an ordinary var; skip the lookups below for them.
        if !is_rule_var(name) {
            return Ok(false);
        }
        let class = (owner.tag == 0x29).then(|| f.objects.borrow().get(owner.data as usize).map(|slot| slot.class_id)).flatten();
        let is_client = class.is_some_and(|class| self.class_is_client(class));
        if let Some(error) = readonly_write_error(f, owner, name, is_client) {
            // `verbs += x` changes the list in place and then stores it again.
            let unchanged = value.tag == 0x28 && owner.tag == 0x29 && f.objects.borrow().get(owner.data as usize)
                .and_then(|slot| object_field(f, slot, id)) == Some(value);
            if !unchanged {
                return Err(error);
            }
        }
        if owner.tag != 0x29 {
            return Ok(false);
        }
        let tag = object_tag(f, owner.data);
        match name {
            "gender" if matches!(tag, 0x08..=0x0B) => {
                let text = (value.tag == 0x06).then(|| self.string_of(value.data));
                if !matches!(text.as_deref(), Some("neuter" | "male" | "female" | "plural")) {
                    return Err("bad gender".into());
                }
                Ok(false)
            }
            "contents" if matches!(tag, 0x08..=0x0A) => {
                self.replace_contents(f, owner.data, value)?;
                Ok(true)
            }
            "vis_contents" if tag != 0x0B && self.has_appearance_var(f, owner) => {
                self.assign_vis_contents(f, owner.data, id, value);
                Ok(true)
            }
            "vis_locs" if self.has_appearance_var(f, owner) => {
                if value.tag == 0x00 {
                    self.clear_vis_locs(f, owner.data);
                } else {
                    self.diagnose(f, "vis_locs can only be set to null".into());
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// `A.contents = value`: everything in value moves into A, everything else in
    /// A moves to null.
    fn replace_contents(&self, f: &Frame, owner: u32, value: Val) -> Result<(), String> {
        let wanted: Vec<Val> = match value.tag {
            0x28 => f.list_items(value.data),
            0x00 => Vec::new(),
            _ => vec![value],
        };
        if wanted.iter().any(|v| v.tag != 0x29 || !matches!(object_tag(f, v.data), 0x08 | 0x09)) {
            return Err("cannot append to list".into());
        }
        let current: Vec<u32> = f.contents.borrow().get(owner).to_vec();
        for id in current {
            if !wanted.contains(&Val::object(id)) {
                set_loc(f, id, Val::null());
            }
        }
        for v in wanted {
            if object_loc(f, v.data) != Some(owner) {
                set_loc(f, v.data, Val::object(owner));
            }
        }
        Ok(())
    }

    /// `A.vis_contents = value` (also the store after `vis_contents += x`).
    fn assign_vis_contents(&self, f: &Frame, owner: u32, id: u32, value: Val) {
        let own = f.objects.borrow().get(owner as usize)
            .and_then(|slot| slot.fields.get(&id).copied())
            .filter(|v| v.tag == 0x28);
        let own = own.unwrap_or_else(|| {
            let list = Val { tag: 0x28, data: f.push_list(Vec::new()) };
            if let Some(slot) = f.objects.borrow_mut().get_mut(owner as usize) {
                slot.fields.insert(id, list);
            }
            list
        });
        let items = match value.tag {
            0x28 => f.list_items(value.data),
            0x00 => Vec::new(),
            _ => vec![value],
        };
        let items = self.vis_contents_items(f, items);
        self.register_vis_list(owner, own.data, &items);
        f.lists().replace_items(own.data, items);
        f.world.note_mutation(MapMutation::Visual(owner));
    }
}
