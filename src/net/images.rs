//! `client.images` on the wire: s2c `0x0033` (create), `0x0034` (delete) and
//! `0x0035` (modify).
//!
//! Layouts (byond-re `net/functions.c` ServerMakeImageMsg,
//! ServerSendImageDeleteMsg, ServerSendImageUpdateMsg; Fugue
//! `proto/g4_imageop.cpp`):
//!
//! - `0x0033`/`0x0035`: `[image id u32][appid u32][loc kind u8][loc id u32]`
//!   `[vis_contents count u16]` then `count x [type u8][value u32]`. The loc is
//!   the image's `loc` in network-ref form: null is kind 0 id 0xffff, a turf is
//!   kind 7 with its flat cell, an obj kind 1, a mob kind 2, an area kind 4.
//!   The appearance is published (`0x0026`) before the frame that names it.
//! - `0x0034`: `n x [image id u32]`, every image a client lost since the last
//!   flush in one frame. dd.exe queues removals and sends them right before the
//!   next `0x0033` to that client (or at the end of the tick).
//!
//! dd.exe sends `0x0033` when an image enters a client's list, `0x0035` to every
//! client holding it when its appearance or loc changes, and queues `0x0034`
//! when it leaves a list or is deleted. rustyond compares each client's list
//! with what it last sent after VM work, so several changes to one image within
//! a tick produce one `0x0035`, and an image removed and re-added within one
//! tick produces nothing (dd.exe sends `0x0034` and `0x0033`).

use std::collections::{HashMap, HashSet};

use super::appearance::or_appearance_word;
use super::bytes::Writer;
use super::ids::Table;
use super::server::ResourceFile;
use super::wire::{map_appearance_body, WireWorld};
use crate::runtime::{Val, Vm};

pub const S2C_IMAGE_CREATE: u16 = 0x0033;
pub const S2C_IMAGE_DELETE: u16 = 0x0034;
pub const S2C_IMAGE_MODIFY: u16 = 0x0035;

/// Appearance-word bit for `image.override` (the image replaces the loc's own
/// appearance on that client).
pub const OVERRIDE_BIT: u32 = 0x40000;

/// One image as a client was last told about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WireImage {
    pub object: u32,
    pub image_id: u32,
    pub appid: u32,
    pub loc_kind: u8,
    pub loc_id: u32,
}

impl WireImage {
    /// The `0x0033`/`0x0035` body. rustyond does not model image
    /// vis_contents, so the value list is always empty.
    pub fn body(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(15);
        w.u32le(self.image_id).u32le(self.appid).u8(self.loc_kind).u32le(self.loc_id).u16le(0);
        w.into_vec()
    }
}

/// The `0x0034` body for these image ids.
pub fn delete_body(ids: &[u32]) -> Vec<u8> {
    let mut w = Writer::with_capacity(ids.len() * 4);
    for &id in ids {
        w.u32le(id);
    }
    w.into_vec()
}

/// What one client needs to hear to go from `old` to `new`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImageDiff {
    pub deleted: Vec<u32>,
    pub created: Vec<WireImage>,
    pub modified: Vec<WireImage>,
}

impl ImageDiff {
    pub fn between(old: &[WireImage], new: &[WireImage]) -> ImageDiff {
        let mut diff = ImageDiff::default();
        // dd.exe's pending-removal queue is a stack, so the last removal is
        // sent first; without the removal order, use the reverse list order.
        for gone in old.iter().rev() {
            if !new.iter().any(|n| n.object == gone.object) {
                diff.deleted.push(gone.image_id);
            }
        }
        for image in new {
            match old.iter().find(|o| o.object == image.object) {
                None => diff.created.push(*image),
                Some(before) if before != image => diff.modified.push(*image),
                Some(_) => {}
            }
        }
        diff
    }
}

/// Server-wide image bookkeeping: stable image ids, the shared appearance id of
/// each shown image, and what each connection holds.
#[derive(Default)]
pub struct ImageCache {
    ids: HashMap<u32, u32>,
    free_ids: Vec<u32>,
    next_id: u32,
    /// object -> (appid, the body it was interned from).
    appearances: HashMap<u32, (u32, Vec<u8>)>,
    pub held: HashMap<u64, Vec<WireImage>>,
    warned_vis_contents: bool,
    warned_area_loc: bool,
}

impl ImageCache {
    fn image_id(&mut self, object: u32) -> u32 {
        if let Some(&id) = self.ids.get(&object) {
            return id;
        }
        let id = self.free_ids.pop().unwrap_or_else(|| {
            let id = self.next_id;
            self.next_id += 1;
            id
        });
        self.ids.insert(object, id);
        id
    }

    /// Bring the shared records up to date for the images some client shows.
    /// Returns the records by object, and appids that were recycled to a new
    /// body (every connection must get those bodies again).
    pub fn update(
        &mut self,
        vm: &Vm<'_>,
        resources: &[ResourceFile],
        world: &mut WireWorld,
        shown: &[u32],
    ) -> (HashMap<u32, WireImage>, Vec<u32>) {
        let mut records = HashMap::new();
        let mut recycled = Vec::new();
        for &object in shown {
            let Some(probe) = image_appearance_probe(vm, resources, object) else { continue };
            let current = self.appearances.get(&object)
                .filter(|(_, body)| body.get(4..) == probe.get(4..))
                .map(|(appid, _)| *appid);
            let appid = match current {
                Some(appid) => appid,
                None => {
                    let (appid, _, was_recycled) = world.intern_appearance(probe.clone());
                    if was_recycled {
                        recycled.push(appid);
                    }
                    if let Some((old, _)) = self.appearances.insert(object, (appid, probe)) {
                        world.release_appearance(old);
                    }
                    appid
                }
            };
            let (loc_kind, loc_id) = self.image_loc(vm, world, object);
            if !self.warned_vis_contents && has_vis_contents(vm, object) {
                self.warned_vis_contents = true;
                eprintln!("[rustyond] image vis_contents is not sent; 0x0033/0x0035 carry an empty list");
            }
            let image_id = self.image_id(object);
            records.insert(object, WireImage { object, image_id, appid, loc_kind, loc_id });
        }
        // Images no client shows any more give up their appearance; a deleted
        // image also gives its id back.
        let shown: HashSet<u32> = shown.iter().copied().collect();
        let stale: Vec<u32> = self.appearances.keys().copied().filter(|o| !shown.contains(o)).collect();
        for object in stale {
            if let Some((appid, _)) = self.appearances.remove(&object) {
                world.release_appearance(appid);
            }
        }
        let dead: Vec<u32> = self.ids.keys().copied()
            .filter(|&o| !shown.contains(&o) && !vm.is_image_object(o))
            .collect();
        for object in dead {
            if let Some(id) = self.ids.remove(&object) {
                self.free_ids.push(id);
            }
        }
        (records, recycled)
    }

    /// `image.loc` in network-ref form.
    fn image_loc(&mut self, vm: &Vm<'_>, world: &mut WireWorld, object: u32) -> (u8, u32) {
        let Some(loc) = vm.field_by_name(Val::object(object), "loc").filter(|v| v.tag == 0x29) else {
            return (0, 0xffff);
        };
        let class = vm.objects.borrow().get(loc.data as usize).map(|slot| slot.class_id);
        let Some(path) = class.and_then(|c| vm.class_paths.get(c as usize)) else {
            return (0, 0xffff);
        };
        match crate::runtime::class_type_tag(path) {
            0x0A => match super::server::vm_turf_cell(vm, world, loc.data) {
                Some(cell) => (7, cell as u32),
                None => (0, 0xffff),
            },
            0x09 => (1, world.refs.ensure(Table::Obj, loc.data).0),
            0x08 => (2, world.refs.ensure(Table::Mob, loc.data).0),
            0x0B => {
                if !self.warned_area_loc {
                    self.warned_area_loc = true;
                    eprintln!("[rustyond] an image on an area is sent with a null loc (area refs are not modelled)");
                }
                (0, 0xffff)
            }
            _ => (0, 0xffff),
        }
    }
}

/// The image objects in a client's `images` list, in list order, each once.
pub fn client_image_objects(vm: &Vm<'_>, client_id: u32) -> Vec<u32> {
    let Some(list) = vm.field_by_name(Val::object(client_id), "images").filter(|v| v.tag == 0x28) else {
        return Vec::new();
    };
    let items = vm.dmlists.borrow().get(list.data as usize).cloned().unwrap_or_default();
    let mut out: Vec<u32> = Vec::with_capacity(items.len());
    for item in items {
        if item.tag == 0x29 && vm.is_image_object(item.data) && !out.contains(&item.data) {
            out.push(item.data);
        }
    }
    out
}

/// The image's `0x0026` body with id 0, ready for interning: its own
/// appearance plus the override bit.
fn image_appearance_probe(vm: &Vm<'_>, resources: &[ResourceFile], object: u32) -> Option<Vec<u8>> {
    let mut body = map_appearance_body(vm, resources, object, 0)?;
    let overrides = vm.field_by_name(Val::object(object), "override").is_some_and(|v| v.truthy());
    if overrides {
        or_appearance_word(&mut body, OVERRIDE_BIT)?;
    }
    Some(body)
}

fn has_vis_contents(vm: &Vm<'_>, object: u32) -> bool {
    vm.field_by_name(Val::object(object), "vis_contents")
        .filter(|v| v.tag == 0x28)
        .is_some_and(|v| vm.dmlists.borrow().get(v.data as usize).is_some_and(|l| !l.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(object: u32, image_id: u32, appid: u32, loc: u32) -> WireImage {
        WireImage { object, image_id, appid, loc_kind: 7, loc_id: loc }
    }

    #[test]
    fn create_body_matches_the_fugue_layout() {
        let body = img(5, 3, 0x1234, 0x20).body();
        assert_eq!(body, [3, 0, 0, 0, 0x34, 0x12, 0, 0, 7, 0x20, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn delete_body_is_a_list_of_ids() {
        assert_eq!(delete_body(&[1, 0x102]), [1, 0, 0, 0, 2, 1, 0, 0]);
    }

    #[test]
    fn diff_orders_removals_newest_first_and_splits_changes() {
        let old = [img(1, 10, 100, 0), img(2, 11, 100, 0), img(3, 12, 100, 0)];
        let new = [img(2, 11, 101, 0), img(3, 12, 100, 0), img(4, 13, 100, 0)];
        let diff = ImageDiff::between(&old, &new);
        assert_eq!(diff.deleted, vec![10]);
        assert_eq!(diff.modified, vec![img(2, 11, 101, 0)]);
        assert_eq!(diff.created, vec![img(4, 13, 100, 0)]);

        let gone = ImageDiff::between(&old, &[]);
        assert_eq!(gone.deleted, vec![12, 11, 10]);
        assert!(ImageDiff::between(&old, &old).created.is_empty());
    }
}
