//! BYOND's built-in `/client` lifecycle.
//!
//! TG defines `/client/New(TopicData)` but not `/client/New`'s built-in parent,
//! and it does not define `/client/Login` at all. In dd.exe those built-ins create
//! the client's mob from `world.mob`, bind `mob.client`, and call the mob's
//! `Login()`. Doing that here lets the unmodified DMB own all of TG's GLOB,
//! preferences, tgui and persistent-client bookkeeping.

use super::state::*;
use std::collections::HashMap;

fn wire_log() -> bool {
    std::env::var_os("RUSTYOND_WIRE_LOG").is_some()
}

impl<'a> Vm<'a> {
    /// Read a field by its DM name, including DMBs that intern the same name more
    /// than once. Returns the first populated binding.
    pub(crate) fn field_by_name(&self, object: Val, name: &str) -> Option<Val> {
        if object.tag != 0x29 {
            return None;
        }
        let ids = self.string_ids(name);
        let objects = self.objects.borrow();
        let slot = objects.get(object.data as usize)?;
        ids.into_iter().find_map(|id| slot.fields.get(&id).copied())
    }

    /// The live object whose `tag` var is `tag`, or null. The name is resolved to
    /// its field ids once, so the scan costs one field lookup per object; resolving
    /// it per object made each call scan the whole string table that many times.
    pub(crate) fn locate_by_tag(&self, f: &Frame, tag: &str) -> Val {
        let ids = self.string_ids("tag");
        let objects = f.objects.borrow();
        for (id, slot) in objects.iter().enumerate() {
            if f.class_tags.get(slot.class_id as usize).is_none_or(|&class_tag| class_tag == 0) {
                continue;
            }
            // As `field_by_name`: the first populated binding is the object's tag.
            let value = ids.iter().find_map(|field| slot.fields.get(field));
            if value.is_some_and(|v| v.tag == 0x06 && self.string_of(v.data) == tag) {
                return Val::object(id as u32);
            }
        }
        Val::null()
    }

    /// Write a field by DM name under every interned id. Some large DMBs carry
    /// duplicate string entries, and bytecode can use any of them.
    pub(crate) fn set_field_by_name(&self, object: Val, name: &str, value: Val) {
        if object.tag != 0x29 {
            return;
        }
        let mut ids = self.string_ids(name);
        if ids.is_empty() {
            ids.push(self.alloc_string(name.to_owned()));
        }
        let mut objects = self.objects.borrow_mut();
        if let Some(slot) = objects.get_mut(object.data as usize) {
            for id in ids {
                slot.fields.insert(id, value);
            }
        }
    }

    /// BYOND gives every client empty built-in `verbs` and `screen` lists even
    /// when the DMB has no class default for them. TG reads both during login,
    /// so seed them before running the DMB's `/client/New`.
    pub(crate) fn init_client_builtin_fields(&self, client: Val) {
        // Class defaults hold one shared `verbs` list. Give each client its own
        // copy so TG's per-client `add_verb` calls cannot leak across connections.
        if let Some(verbs) = self.field_by_name(client, "verbs")
            && verbs.tag == 0x28
        {
            let items = self.dmlists.borrow().get(verbs.data as usize).cloned().unwrap_or_default();
            let id = {
                let mut lists = self.dmlists.borrow_mut();
                let id = lists.len() as u32;
                lists.push(items);
                self.assoc.borrow_mut().resize(lists.len(), Assoc::default());
                id
            };
            self.set_field_by_name(client, "verbs", Val { tag: 0x28, data: id });
        }
        for name in ["verbs", "screen"] {
            if self.field_by_name(client, name).is_some_and(|v| v.tag != 0x00) {
                continue;
            }
            let id = {
                let mut lists = self.dmlists.borrow_mut();
                let id = lists.len() as u32;
                lists.push(Vec::new());
                self.assoc.borrow_mut().resize(lists.len(), Assoc::default());
                id
            };
            self.set_field_by_name(client, name, Val { tag: 0x28, data: id });
        }
        // Track this client's private verbs list so list mutations can refresh
        // the 0x0026 appearance after TG's runtime add_verb/remove_verb calls.
        if let Some(verbs) = self.field_by_name(client, "verbs")
            && verbs.tag == 0x28
        {
            self.verb_list_owners.borrow_mut().insert(verbs.data, client.data);
        }
    }

    /// The built-in form of a client or mob lifecycle proc, reached through
    /// `..()` or an explicit call when the DMB has no override.
    pub(crate) fn client_builtin(
        &self,
        name: &str,
        src: Val,
        argv: &[Val],
        f: &Frame,
        depth: usize,
    ) -> Option<Result<Val, String>> {
        let class = self.objects.borrow().get(src.data as usize).map(|slot| slot.class_id)?;
        if self.class_is_client(class) {
            match name {
                "New" | "Login" => {
                    if wire_log() {
                        eprintln!("[client] built-in client {name} object={}", src.data);
                    }
                    let Some(mob) = self.client_mob(src, depth) else {
                        return Some(Ok(Val::null()));
                    };
                    let mob = match mob {
                        Ok(mob) => mob,
                        Err(error) => return Some(Err(error)),
                    };
                    return Some(self.call_mob_login(src, mob, depth));
                }
                "Topic" => {
                    // BYOND's built-in `/client/Topic(href, href_list, hsrc, ...)`
                    // redirects the href to `hsrc.Topic(href, href_list)`. TG's
                    // override calls `..()` for exactly this behavior.
                    let href = argv.first().copied().unwrap_or(Val::null());
                    let href_list = argv.get(1).copied().unwrap_or(Val::null());
                    let hsrc = argv.get(2).copied().unwrap_or(Val::null());
                    if hsrc.tag != 0x29 || hsrc == src {
                        return Some(Ok(Val::null()));
                    }
                    let class = self.objects.borrow().get(hsrc.data as usize)
                        .map(|slot| slot.class_id as usize);
                    let Some(proc) = class.and_then(|class| self.class_method(class, "Topic")) else {
                        return Some(Ok(Val::null()));
                    };
                    if wire_log() {
                        eprintln!(
                            "[client] built-in Topic redirect client={} hsrc={} proc={}",
                            src.data, hsrc.data, proc
                        );
                    }
                    return Some(self.call_as(proc, vec![href, href_list], depth + 1, hsrc, f.usr));
                }
                "Logout" => return Some(Ok(Val::null())),
                _ => return None,
            }
        }
        if name == "Login" && self.class_is_mob(class) {
            if wire_log() {
                eprintln!("[client] built-in mob Login object={}", src.data);
            }
            // `/mob/Login`'s built-in parent only needs to expose the client on
            // the mob; TG's override does the rest.
            let usr = f.usr;
            if self.class_is_client_of(usr) {
                self.set_field_by_name(src, "client", usr);
            }
            return Some(Ok(Val::null()));
        }
        if name == "Logout" && self.class_is_mob(class) {
            let null = Val::null();
            self.set_field_by_name(src, "client", null);
            return Some(Ok(Val::null()));
        }
        let _ = argv;
        None
    }

    fn client_mob(&self, client: Val, depth: usize) -> Option<Result<Val, String>> {
        if let Some(mob) = self.field_by_name(client, "mob").filter(|v| v.tag == 0x29) {
            if wire_log() {
                eprintln!("[client] built-in New reusing client.mob object={}", mob.data);
            }
            return Some(Ok(mob));
        }
        let class = self.world_mob_class()?;
        if wire_log() {
            eprintln!("[client] built-in New creating mob from class={class}");
        }
        let mob = match self.new_mob(class, depth) {
            Some(Ok(mob)) => mob,
            Some(Err(error)) => return Some(Err(error)),
            None => return None,
        };
        self.set_field_by_name(client, "mob", mob);
        if self.field_by_name(client, "eye").is_none_or(|v| v.tag == 0x00) {
            self.set_field_by_name(client, "eye", mob);
        }
        Some(Ok(mob))
    }

    fn call_mob_login(&self, client: Val, mob: Val, depth: usize) -> Result<Val, String> {
        self.set_field_by_name(mob, "client", client);
        // BYOND copies the client's key/ckey onto the mob when it logs in. TG
        // reads `mob.ckey` in places such as Vote's `ui_act`, where `usr` is
        // the mob, so leaving it null makes admin lookups fail there.
        if let Some(ckey) = self.field_by_name(client, "ckey") {
            self.set_field_by_name(mob, "ckey", ckey);
        }
        let class = self.objects.borrow().get(mob.data as usize).map(|slot| slot.class_id as usize);
        let Some(proc) = class.and_then(|class| self.class_method(class, "Login")) else {
            return Ok(Val::null());
        };
        if wire_log() {
            eprintln!("[client] built-in New calling mob Login proc={proc} mob={} client={}", mob.data, client.data);
        }
        self.call_as(proc, Vec::new(), depth + 1, mob, client)
    }

    fn world_mob_class(&self) -> Option<u32> {
        for id in self.string_ids("mob") {
            let Some(value) = self.world.fields.get(&id).copied() else { continue };
            if wire_log() {
                eprintln!("[client] world.mob candidate id={id} tag=0x{:02x} data={} path={:?}",
                    value.tag, value.data, self.class_paths.get(value.data as usize));
            }
            if matches!(value.tag, 0x08 | 0x09 | 0x0A | 0x0B | 0x20)
                && (value.data as usize) < self.class_paths.len()
            {
                return Some(value.data);
            }
            if value.tag == 0x06 {
                let path = self.string_of(value.data);
                if let Some(class) = self.class_paths.iter().position(|p| p == &path) {
                    return Some(class as u32);
                }
            }
        }
        // The engine seeds world.fields["mob"] from the DMB's mobtype index.
        // These are only defensive fallbacks for DMBs whose world header cannot
        // be read; prefer the known lobby mob over mobtypes[0], which is a
        // savefile-order entry rather than the default login type.
        for preferred in ["/mob/dead/new_player", "/mob/player", "/mob"] {
            if let Some(class) = self.class_paths.iter().position(|p| p == preferred) {
                if wire_log() {
                    eprintln!("[client] world.mob fallback preferred={preferred} class={class}");
                }
                return Some(class as u32);
            }
        }
        if let Some(&class) = self.mob_classes.first() {
            if (class as usize) < self.class_paths.len() {
                if wire_log() {
                    eprintln!("[client] world.mob fallback mobtypes[0]={class} path={:?}", self.class_paths.get(class as usize));
                }
                return Some(class);
            }
        }
        None
    }

    /// Allocate an object from DMB defaults, run its field initializers and its
    /// DM `New`, exactly as the VM's `new` opcode does for a mob.
    fn new_mob(&self, class: u32, depth: usize) -> Option<Result<Val, String>> {
        let mut fields: HashMap<u32, Val> = self.class_defaults.get(class as usize)?.iter().copied().collect();
        let tag = class_type_tag(self.class_paths.get(class as usize).map_or("", String::as_str));
        fields.insert(self.type_field, Val { tag, data: class });
        fields.insert(self.loc_id_spatial, Val::null());
        let id = {
            let mut objects = self.objects.borrow_mut();
            let id = objects.len() as u32;
            objects.push(ObjSlot { class_id: class, fields });
            id
        };
        let object = Val::object(id);
        if let Err(error) = self.run_initializers(class, object, depth) {
            return Some(Err(error));
        }
        if let Some(proc) = self.find_new_proc(class) {
            if let Err(error) = self.call(proc, Vec::new(), depth + 1, object) {
                return Some(Err(error));
            }
        }
        Some(Ok(object))
    }

    fn string_ids(&self, name: &str) -> Vec<u32> {
        let mut out: Vec<u32> = self.strings.iter().enumerate()
            .filter(|(_, text)| text.as_str() == name)
            .map(|(i, _)| i as u32)
            .collect();
        let dynamic = self.dyn_strings.borrow();
        let base = self.strings.len() as u32;
        out.extend(dynamic.iter().enumerate()
            .filter(|(_, text)| text.as_str() == name)
            .map(|(i, _)| base + i as u32));
        out
    }

    fn class_is_client_of(&self, value: Val) -> bool {
        if value.tag != 0x29 {
            return false;
        }
        self.objects.borrow().get(value.data as usize)
            .map(|slot| self.class_is_client(slot.class_id))
            .unwrap_or(false)
    }

    fn class_is_mob(&self, mut class: u32) -> bool {
        for _ in 0..64 {
            if self.class_paths.get(class as usize).is_some_and(|p| p == "/mob") {
                return true;
            }
            let Some(&parent) = self.class_parents.get(class as usize) else { break };
            if parent == class || parent == 0xFFFF {
                break;
            }
            class = parent;
        }
        false
    }
}
