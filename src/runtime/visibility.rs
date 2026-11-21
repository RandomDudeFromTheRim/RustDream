//! Live visual links between atom instances and images.

use std::collections::{HashMap, HashSet};

use super::lists::Lists;
use super::state::{DELETED_CLASS, Frame, Val, field_target};

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub(crate) enum VisSide {
    Contents,
    Locs,
}

impl VisSide {
    fn opposite(self) -> Self {
        match self {
            Self::Contents => Self::Locs,
            Self::Locs => Self::Contents,
        }
    }
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub(crate) struct VisView {
    pub(crate) owner: u32,
    pub(crate) side: VisSide,
}

pub(crate) struct VisibilityLists {
    image_class: Option<u32>,
    views: HashMap<u32, VisView>,
    lists: HashMap<VisView, u32>,
}

impl VisibilityLists {
    pub(crate) fn new(image_class: Option<u32>) -> Self {
        Self {
            image_class,
            views: HashMap::new(),
            lists: HashMap::new(),
        }
    }

    pub(crate) fn view(&self, id: u32) -> Option<VisView> {
        self.views.get(&id).copied()
    }

    pub(crate) fn contents(&self, owner: u32) -> Option<u32> {
        self.lists
            .get(&VisView {
                owner,
                side: VisSide::Contents,
            })
            .copied()
    }
}

impl Lists<'_> {
    pub(crate) fn visibility_view(&self, id: u32) -> Option<VisView> {
        self.visibility.borrow().view(id)
    }

    fn visual_class(&self, object: u32) -> Option<(u8, bool)> {
        let class = self.objects.borrow().get(object as usize)?.class_id;
        let tag = *self.class_tags.get(class as usize)?;
        Some((tag, self.visibility.borrow().image_class == Some(class)))
    }

    fn permits_visibility(&self, object: u32, side: VisSide, public: bool) -> bool {
        self.visual_class(object).is_some_and(|(tag, image)| {
            matches!(tag, 0x08..=0x0a) || image && (side == VisSide::Contents || !public)
        })
    }

    fn visibility_id(&self, view: VisView) -> u32 {
        if let Some(&id) = self.visibility.borrow().lists.get(&view) {
            return id;
        }
        let id = self.create(Vec::new(), false);
        let mut visibility = self.visibility.borrow_mut();
        visibility.views.insert(id, view);
        visibility.lists.insert(view, id);
        id
    }

    pub(crate) fn visibility_value(&self, view: VisView) -> Option<Val> {
        self.permits_visibility(view.owner, view.side, true)
            .then(|| Val {
                tag: 0x28,
                data: self.visibility_id(view),
            })
    }

    pub(crate) fn dead_visibility_view(&self, value: Val) -> bool {
        value.tag == 0x28
            && self.visibility_view(value.data).is_some_and(|view| {
                self.objects
                    .borrow()
                    .get(view.owner as usize)
                    .is_none_or(|slot| slot.class_id == DELETED_CLASS)
            })
    }

    /// Keep the view's list id stable so aliases observe every replacement.
    /// Reverse links are updated directly to preserve their insertion order.
    pub(crate) fn replace_visibility(&self, id: u32, mut items: Vec<Val>) {
        let Some(view) = self.visibility_view(id) else {
            return;
        };
        let other_side = view.side.opposite();
        let mut members = HashSet::new();
        items.retain(|item| {
            item.tag == 0x29
                && item.data != view.owner
                && self.permits_visibility(item.data, other_side, false)
                && members.insert(item.data)
        });
        let previous = {
            let mut lists = self.items.borrow_mut();
            std::mem::replace(&mut lists[id as usize], items)
        };
        let old_members: HashSet<u32> = previous.iter().map(|item| item.data).collect();
        for removed in previous.iter().filter(|item| !members.contains(&item.data)) {
            let reverse = self.visibility_id(VisView {
                owner: removed.data,
                side: other_side,
            });
            self.items.borrow_mut()[reverse as usize].retain(|item| item.data != view.owner);
        }
        for item in self
            .items(id)
            .iter()
            .filter(|item| !old_members.contains(&item.data))
        {
            let reverse = self.visibility_id(VisView {
                owner: item.data,
                side: other_side,
            });
            self.items.borrow_mut()[reverse as usize].push(Val::object(view.owner));
        }
    }

    pub(crate) fn clear_visual_links(&self, owner: u32) {
        for side in [VisSide::Contents, VisSide::Locs] {
            let id = self
                .visibility
                .borrow()
                .lists
                .get(&VisView { owner, side })
                .copied();
            if let Some(id) = id {
                self.replace_visibility(id, Vec::new());
            }
        }
    }
}

pub(crate) fn visibility_field(f: &Frame, id: u32) -> Option<Val> {
    fn side(name: &str) -> Option<VisSide> {
        match name {
            "vis_contents" => Some(VisSide::Contents),
            "vis_locs" => Some(VisSide::Locs),
            _ => None,
        }
    }
    if !matches!(f.cache.get().tag, 0x00 | 0x29) {
        return None;
    }
    let index = id as usize;
    let side = if let Some(name) = f.strings.get(index) {
        side(name)
    } else {
        f.dyn_strings
            .borrow()
            .get(index.checked_sub(f.strings.len())?)
            .and_then(|name| side(name))
    }?;
    let owner = field_target(f)? as u32;
    f.lists().visibility_value(VisView { owner, side })
}
