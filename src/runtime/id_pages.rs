//! Direct lookup by stable VM handle. Empty pages release their backing and the
//! directory for each vacant group, even when later groups remain in use.

const GROUP: usize = 256;

struct Group<T> {
    entries: [Option<T>; GROUP],
    used: usize,
}

pub(super) struct Directory<T> {
    groups: Vec<Option<Box<Group<T>>>>,
    spare_group: Option<Box<Group<T>>>,
    groups_used: usize,
    pub(super) pages_used: usize,
}

impl<T> Default for Directory<T> {
    fn default() -> Self {
        Self {
            groups: Vec::new(),
            spare_group: None,
            groups_used: 0,
            pages_used: 0,
        }
    }
}

impl<T> Directory<T> {
    #[inline]
    pub(super) fn get(&self, page: usize) -> Option<&T> {
        self.groups.get(page / GROUP)?.as_ref()?.entries[page % GROUP].as_ref()
    }

    #[inline]
    pub(super) fn get_mut(&mut self, page: usize) -> Option<&mut T> {
        self.groups.get_mut(page / GROUP)?.as_mut()?.entries[page % GROUP].as_mut()
    }

    pub(super) fn entry(&mut self, page: usize, init: impl FnOnce() -> T) -> &mut T {
        let index = page / GROUP;
        if self.groups.len() <= index {
            self.groups.resize_with(index + 1, || None);
        }
        let group = self.groups[index].get_or_insert_with(|| {
            self.groups_used += 1;
            self.spare_group.take().unwrap_or_else(|| {
                Box::new(Group {
                    entries: std::array::from_fn(|_| None),
                    used: 0,
                })
            })
        });
        group.entries[page % GROUP].get_or_insert_with(|| {
            group.used += 1;
            self.pages_used += 1;
            init()
        })
    }

    pub(super) fn remove(&mut self, page: usize) -> T {
        let entry = &mut self.groups[page / GROUP];
        let group = entry.as_mut().expect("removing absent page group");
        let removed = group.entries[page % GROUP]
            .take()
            .expect("removing absent page");
        self.pages_used -= 1;
        group.used -= 1;
        if group.used == 0 {
            self.spare_group = entry.take();
            self.groups_used -= 1;
        }
        removed
    }

    pub(super) fn bytes(&self) -> usize {
        self.groups.capacity() * size_of::<Option<Box<Group<T>>>>()
            + (self.groups_used + usize::from(self.spare_group.is_some())) * size_of::<Group<T>>()
    }
}

/// Uniform-size bit and count pages reuse one empty allocation at the hot boundary.
pub(super) struct Pages<T> {
    directory: Directory<Box<T>>,
    spare_page: Option<Box<T>>,
}

impl<T> Default for Pages<T> {
    fn default() -> Self {
        Self {
            directory: Directory::default(),
            spare_page: None,
        }
    }
}

impl<T> Pages<T> {
    #[inline]
    pub(super) fn get(&self, page: usize) -> Option<&T> {
        self.directory.get(page).map(Box::as_ref)
    }

    #[inline]
    pub(super) fn get_mut(&mut self, page: usize) -> Option<&mut T> {
        self.directory.get_mut(page).map(Box::as_mut)
    }

    pub(super) fn entry(&mut self, page: usize, init: impl FnOnce() -> T) -> &mut T {
        self.directory.entry(page, || {
            if let Some(mut spare) = self.spare_page.take() {
                *spare = init();
                spare
            } else {
                Box::new(init())
            }
        })
    }

    pub(super) fn remove(&mut self, page: usize) {
        self.spare_page = Some(self.directory.remove(page));
    }

    pub(super) fn bytes(&self) -> usize {
        self.directory.bytes()
            + (self.directory.pages_used + usize::from(self.spare_page.is_some())) * size_of::<T>()
    }
}
