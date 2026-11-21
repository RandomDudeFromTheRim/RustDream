//! Network-facing input that has to run inside the VM: arrow-key movement.
//!
//! DreamSeeker's movement command is authoritative for nothing. BYOND runs the
//! bound mob's `Move()` (including DM overrides, `Enter`/`Exit`/`Cross` and
//! `Bump`) and only then tells the client the new position. The server decodes
//! the key and keeps the VM queue; this module turns one decoded step into that
//! VM call.

use super::state::*;

impl<'a> Vm<'a> {
    /// The mob and wire-space position a freshly logged-in client should start
    /// from: `client.eye` if set, else `client.mob`, and that atom's turf.
    /// Returns zero-based coordinates because that is what the wire uses.
    pub(crate) fn client_view_target(
        &self,
        client_id: u32,
    ) -> Option<(u32, u16, u16, u16, u8, u16, u16)> {
        let client = Val::object(client_id);
        let mob = self.field_by_name(client, "eye")
            .filter(|v| v.tag == 0x29)
            .or_else(|| self.field_by_name(client, "mob").filter(|v| v.tag == 0x29))?;
        let frame = self.standalone_frame(mob, 0);
        let coords = atom_coords(&frame, mob.data);
        drop(frame);
        let (x, y, z) = coords?;
        let dir = self.field_by_name(mob, "dir").map_or(2, |v| v.as_f32() as u8);
        let (view_w, view_h) = self.client_view_diameter(client);
        Some((
            mob.data,
            x.saturating_sub(1).max(0) as u16,
            y.saturating_sub(1).max(0) as u16,
            z.saturating_sub(1).max(0) as u16,
            dir,
            view_w,
            view_h,
        ))
    }

    /// The client's current view diameter. Stock derives every viewport field
    /// from `client.view`, which TG changes at runtime (square/widescreen, zoom,
    /// UI autofit). Returning `(0, 0)` means "keep the DMB default".
    fn client_view_diameter(&self, client: Val) -> (u16, u16) {
        let Some(value) = self.field_by_name(client, "view") else {
            return (0, 0);
        };
        let clamp = |n: f32| -> u16 {
            if !n.is_finite() || n < 1.0 { 0 } else { (n as u64).min(0x7fff) as u16 }
        };
        match value.tag {
            0x06 | 0x0d => {
                let text = self.string_of(value.data).to_ascii_lowercase();
                let (w, h) = text.split_once('x').unwrap_or((&text, &text));
                (clamp(w.trim().parse::<f32>().unwrap_or(0.0)),
                 clamp(h.trim().parse::<f32>().unwrap_or(0.0)))
            }
            0x2a => {
                let n = clamp(value.as_f32());
                (n, n)
            }
            _ => (0, 0),
        }
    }

    /// Move the mob bound to a wire connection one step in `dir`, using the real
    /// movement chain. Returns the mob and its new turf, if it moved.
    ///
    /// `dir` is the BYOND direction byte from the client's input frame. Movement
    /// is only applied when the client still owns `mob`, matching DD's rule that
    /// input goes to the current eye/mob rather than to whatever was bound when
    /// the packet was queued.
    pub(crate) fn walk_client_mob(
        &self,
        client: Val,
        mob: Val,
        dir: u8,
    ) -> Result<Option<(Val, u32)>, String> {
        if client.tag != 0x29 || mob.tag != 0x29 {
            return Ok(None);
        }
        let owned = self.field_by_name(client, "mob") == Some(mob);
        if !owned {
            return Ok(None);
        }
        let depth = 0;
        let old_turf = atom_turf_of(self, mob.data);
        // dd.exe routes a direction key through the client's direction proc
        // (`client.North()`), whose default calls `client.Move()`, whose default
        // calls `mob.Move()`. Worlds put move delays and restraint checks in
        // `/client/Move`, so the chain must start at the client.
        let Some(name) = client_dir_proc(dir) else {
            return Ok(None);
        };
        let frame = self.standalone_frame(mob, depth);
        let client_class = self.objects.borrow().get(client.data as usize).map(|o| o.class_id as usize);
        let moved = match client_class.and_then(|class| self.class_method(class, name)) {
            Some(proc) => self.call_as(proc, Vec::new(), depth + 1, client, mob)?,
            None => match self.client_builtin(name, client, &[], &frame, depth) {
                Some(result) => result?,
                None => Val::null(),
            },
        };
        drop(frame);
        if !self.truthy(&moved) {
            return Ok(None);
        }
        let new_turf = atom_turf_of(self, mob.data);
        if new_turf.is_none() || new_turf == old_turf {
            return Ok(None);
        }
        Ok(Some((mob, new_turf.unwrap())))
    }

    /// The turf one step from `mob`'s current turf in `dir`, honouring nested
    /// containers through `atom_turf`; `None` when the step leaves the map.
    pub(crate) fn step_from_mob(&self, mob: Val, dir: u8) -> Option<Val> {
        let turf = atom_turf_of(self, mob.data)?;
        let frame = self.standalone_frame(mob, 0);
        let target = self.step_dir(&frame, Val::object(turf), i32::from(dir));
        drop(frame);
        (target.tag == 0x29).then_some(target)
    }

    /// A frame tied to the world but with no active proc, for built-ins that need
    /// the VM's shared maps (`step_dir`, `call_hook`, movement). Not pushed on
    /// the trace stack: it is not a DM call.
    pub(crate) fn standalone_frame(&self, src: Val, _depth: usize) -> Frame {
        Frame {
            detached_spawn: false,
            world: self.world.clone(),
            args: Vec::new(),
            args_list: std::cell::Cell::new(None),
            locals: Vec::new(),
            src,
            usr: src,
            dot: Val::null(),
            cache: std::cell::Cell::new(Val::null()),
            cache_key: std::cell::Cell::new(Val::null()),
            contents: self.contents.clone(),
            flag: false,
            globals: self.globals.clone(),
            objects: self.objects.clone(),
            dmlists: self.dmlists.clone(),
            assoc: self.assoc.clone(),
            class_defaults: self.class_defaults.clone(),
            class_list_defaults: self.class_list_defaults.clone(),
            dmb_defaults: self.dmb_defaults.clone(),
            strings: self.strings_rc.clone(),
            dyn_strings: self.dyn_strings.clone(),
            intern: self.intern.clone(),
            key_ids: self.key_ids.clone(),
            ckey_ids: self.ckey_ids.clone(),
            iters: Vec::new(),
            saved_iters: Vec::new(),
            len_id: self.len_id,
            parents: self.parents_rc.clone(),
            class_tags: self.class_tags_rc.clone(),
            parent_type_id: self.parent_type_id,
            contents_id: self.contents_id,
            x_id: self.x_id,
            y_id: self.y_id,
            z_id: self.z_id,
            size_id: self.size_id,
            vectors: self.vectors.clone(),
            loc_id_spatial: self.loc_id_spatial,
            vars_id: self.vars_id,
            class_var_order: self.class_var_order.clone(),
            builtin_var_ids: self.builtin_var_ids.clone(),
            world_var_ids: self.world_var_ids.clone(),
            vars_proxies: self.vars_proxies.clone(),
            alist_ids: self.alist_ids.clone(),
            tries: Vec::new(),
            dbg_file: super::errors::NO_FILE,
            dbg_line: 0,
        }
    }
}

/// Metres-of-code helper: the containing turf of a mob/obj, through containers.
fn atom_turf_of(vm: &Vm<'_>, id: u32) -> Option<u32> {
    let frame = vm.standalone_frame(Val::object(id), 0);
    let turf = atom_turf(&frame, id);
    drop(frame);
    turf
}

/// The `/client` proc a direction key calls, by BYOND direction value.
pub(crate) fn client_dir_proc(dir: u8) -> Option<&'static str> {
    Some(match dir {
        1 => "North",
        2 => "South",
        4 => "East",
        8 => "West",
        5 => "Northeast",
        9 => "Northwest",
        6 => "Southeast",
        10 => "Southwest",
        _ => return None,
    })
}

/// The BYOND direction a `/client` direction proc steps in.
pub(crate) fn client_proc_dir(name: &str) -> Option<u8> {
    (1..=10).find(|&d| client_dir_proc(d) == Some(name))
}
