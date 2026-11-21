//! `client.images`: the per-client list of `/image` objects the client is shown.
//!
//! In dd.exe this is a special list backed by the client's link, not an ordinary
//! `/list`: only image values may be added (anything else is the runtime error
//! "wrong type of value for list"), an image already in it is not added again, and
//! deleting an image removes it from every client's list. rustyond keeps it as a
//! real DM list (so reads, `in`, `len` and iteration work unchanged) and enforces
//! those rules on every path that adds to it. The net layer reads the list after
//! each tick and sends `0x0033`/`0x0034`/`0x0035` (`src/net/images.rs`).

use super::state::*;

impl<'a> Vm<'a> {
    /// The client owning `list` when it is a client's `images` list.
    pub(crate) fn client_image_list_owner(&self, list: u32) -> Option<u32> {
        self.image_list_owners.borrow().get(&list).copied()
    }

    /// A value `client.images` accepts: an object of `/image` or a subtype. A
    /// `/mutable_appearance` is an appearance in dd.exe, not an image.
    pub(crate) fn is_image_value(&self, f: &Frame, v: Val) -> bool {
        if v.tag != 0x29 {
            return false;
        }
        let class = f.objects.borrow().get(v.data as usize).map(|slot| slot.class_id);
        class.is_some_and(|class| self.is_image_class(class))
    }

    /// Whether VM object `id` is a live `/image` (used by the net layer).
    pub(crate) fn is_image_object(&self, id: u32) -> bool {
        let class = self.objects.borrow().get(id as usize).map(|slot| slot.class_id);
        class.is_some_and(|class| self.is_image_class(class))
    }

    fn is_image_class(&self, class: u32) -> bool {
        let mut c = Some(class as usize);
        for _ in 0..64 {
            let Some(id) = c else { return false };
            match self.class_paths.get(id).map(String::as_str) {
                Some("/image") => return true,
                None => return false,
                _ => {}
            }
            c = self.class_parents.get(id).copied().filter(|&p| p != 0xFFFF).map(|p| p as usize);
        }
        false
    }

    /// `client.images += x`, `|= x` and `Add(x)`: append each image not already
    /// present. A list operand adds its items one by one; null adds nothing.
    pub(crate) fn client_images_add(&self, f: &Frame, list: u32, value: Val) -> Result<(), String> {
        let items = if value.tag == 0x28 { f.lists().items(value.data) } else { vec![value] };
        for item in items {
            if item.tag == 0x00 {
                continue;
            }
            if !self.is_image_value(f, item) {
                return Err("wrong type of value for list".into());
            }
            let lists = f.lists();
            if !lists.contains(list, item) {
                lists.append(list, &[item], &[]);
            }
        }
        Ok(())
    }

    /// `client.images = L` (TG's `mob/Login` does `client.images = list()`): the
    /// client keeps its own special list, emptied and refilled from `L`. A null
    /// value just empties it.
    pub(crate) fn assign_client_images(&self, f: &Frame, list: u32, value: Val) -> Result<(), String> {
        if value.tag != 0x00 && value.tag != 0x28 && !self.is_image_value(f, value) {
            return Err("wrong type of value for list".into());
        }
        if value.tag == 0x28 && value.data == list {
            return Ok(());
        }
        f.lists().replace_items(list, Vec::new());
        self.client_images_add(f, list, value)
    }

    /// The client `images` list a field write on `owner` would replace, if any.
    pub(crate) fn client_images_field(&self, f: &Frame, owner: u32, field: u32) -> Option<u32> {
        if !self.image_list_owners.borrow().values().any(|&client| client == owner) {
            return None;
        }
        let current = f.objects.borrow().get(owner as usize)
            .and_then(|slot| slot.fields.get(&field).copied())?;
        (current.tag == 0x28 && self.client_image_list_owner(current.data) == Some(owner))
            .then_some(current.data)
    }

    /// A deleted image leaves every client's `images` list (dd.exe removes it
    /// when the image is deallocated; the net layer then sends `0x0034`).
    pub(crate) fn forget_client_image(&self, f: &Frame, image: u32) {
        let lists: Vec<u32> = self.image_list_owners.borrow().keys().copied().collect();
        let target = Val::object(image);
        for list in lists {
            let store = f.lists();
            if store.contains(list, target) {
                let items: Vec<Val> = store.items(list).into_iter().filter(|v| *v != target).collect();
                store.replace_items(list, items);
            }
        }
    }

    /// `target << image`: the DM reference's other way to show an image; it
    /// adds the image to the `images` list of every client `target` reaches
    /// (`world` reaches all of them).
    pub(crate) fn output_image(&self, f: &Frame, target: Val, image: Val) -> Result<(), String> {
        let Some(clients) = self.wire_targets(&target) else { return Ok(()) };
        let lists: Vec<u32> = self.image_list_owners.borrow().iter()
            .filter(|(_, client)| clients.is_empty() || clients.contains(client))
            .map(|(list, _)| *list)
            .collect();
        for list in lists {
            self.client_images_add(f, list, image)?;
        }
        Ok(())
    }
}
