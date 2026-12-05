use std::{borrow::Borrow, ops::Deref, rc::Rc};

/// Immutable spelling shared by the ID table, lookup key and borrowed-text cache.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub(crate) struct SharedText(Rc<String>);

impl From<String> for SharedText {
    fn from(text: String) -> Self {
        Self(Rc::new(text))
    }
}
impl Deref for SharedText {
    type Target = String;
    fn deref(&self) -> &String {
        &self.0
    }
}
impl Borrow<str> for SharedText {
    fn borrow(&self) -> &str {
        self.0.as_str()
    }
}
impl Borrow<String> for SharedText {
    fn borrow(&self) -> &String {
        &self.0
    }
}
impl SharedText {
    pub(crate) fn rc(&self) -> Rc<String> {
        self.0.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn pool_lookup_and_cached_views_share_one_buffer() {
        let text = "a".repeat(1_000_000);
        let original = text.as_ptr();
        let spelling = SharedText::from(text);
        let pool = [spelling.clone()];
        let mut index = HashMap::new();
        index.insert(spelling, 123u32);
        let cached = pool[0].rc();
        assert_eq!(cached.as_ptr(), original);
        let (key, &id) = index.get_key_value(cached.as_str()).unwrap();
        assert_eq!(id, 123);
        assert!(Rc::ptr_eq(&cached, &key.rc()));
        assert_eq!(index.get(cached.as_ref()), Some(&123));
        drop(pool);
        drop(index);
        assert_eq!(cached.len(), 1_000_000);
    }
}
