//! Ordered associations keep their search-tree shape when map resize clears keys.
use super::{lists::AKey, state::Val};

const NONE: u32 = u32::MAX;

#[derive(Clone, Debug)]
struct Node {
    order: AKey,
    pair: (Val, Val),
    child: [u32; 2],
    parent: u32,
    red: bool,
}

#[derive(Clone, Debug)]
pub(super) struct AlistTree {
    nodes: Vec<Node>,
    root: u32,
}

impl AlistTree {
    pub(super) fn with_first(order: AKey, pair: (Val, Val)) -> Self {
        Self {
            nodes: vec![Node { order, pair, child: [NONE; 2], parent: NONE, red: false }],
            root: 0,
        }
    }

    fn node(&self, id: u32) -> &Node {
        &self.nodes[id as usize]
    }

    fn node_mut(&mut self, id: u32) -> &mut Node {
        &mut self.nodes[id as usize]
    }

    fn is_red(&self, id: u32) -> bool {
        id != NONE && self.node(id).red
    }

    fn paint(&mut self, id: u32, red: bool) {
        if id != NONE {
            self.node_mut(id).red = red;
        }
    }

    fn find(&self, order: AKey) -> (u32, u32, usize) {
        let mut parent = NONE;
        let mut cursor = self.root;
        let mut side = 0;
        while cursor != NONE {
            let node = self.node(cursor);
            if order == node.order {
                break;
            }
            parent = cursor;
            side = usize::from(order > node.order);
            cursor = node.child[side];
        }
        (cursor, parent, side)
    }

    pub(super) fn get(&self, order: AKey) -> Option<Val> {
        let (id, _, _) = self.find(order);
        (id != NONE).then(|| self.node(id).pair.1)
    }

    pub(super) fn replace_value(&mut self, order: AKey, value: Val) -> Option<Val> {
        let (id, _, _) = self.find(order);
        (id != NONE).then(|| std::mem::replace(&mut self.node_mut(id).pair.1, value))
    }

    pub(super) fn set(&mut self, order: AKey, pair: (Val, Val)) -> Option<Val> {
        let (existing, parent, side) = self.find(order);
        if existing != NONE {
            return Some(std::mem::replace(&mut self.node_mut(existing).pair.1, pair.1));
        }
        let inserted = u32::try_from(self.nodes.len()).expect("alist node index overflow");
        assert_ne!(inserted, NONE);
        self.nodes.push(Node { order, pair, child: [NONE; 2], parent, red: true });
        self.attach(parent, side, inserted);
        self.fix_insert(inserted);
        None
    }

    fn side(&self, parent: u32, child: u32) -> usize {
        usize::from(self.node(parent).child[1] == child)
    }

    fn attach(&mut self, parent: u32, side: usize, child: u32) {
        if parent == NONE {
            self.root = child;
        } else {
            self.node_mut(parent).child[side] = child;
        }
        if child != NONE {
            self.node_mut(child).parent = parent;
        }
    }

    /// Lift one child over its parent, preserving the in-order sequence.
    fn lift(&mut self, parent: u32, side: usize) {
        let child = self.node(parent).child[side];
        let middle = self.node(child).child[1 - side];
        let grandparent = self.node(parent).parent;
        let old_side = if grandparent == NONE { 0 } else { self.side(grandparent, parent) };
        self.attach(parent, side, middle);
        self.attach(grandparent, old_side, child);
        self.attach(child, 1 - side, parent);
    }

    fn fix_insert(&mut self, mut id: u32) {
        while self.is_red(self.node(id).parent) {
            let mut parent = self.node(id).parent;
            let grandparent = self.node(parent).parent;
            let side = self.side(grandparent, parent);
            let uncle = self.node(grandparent).child[1 - side];
            if self.is_red(uncle) {
                self.paint(parent, false);
                self.paint(uncle, false);
                self.paint(grandparent, true);
                id = grandparent;
                continue;
            }
            if self.side(parent, id) != side {
                self.lift(parent, 1 - side);
                parent = id;
            }
            self.paint(parent, false);
            self.paint(grandparent, true);
            self.lift(grandparent, side);
            break;
        }
        self.paint(self.root, false);
    }

    pub(super) fn remove(&mut self, order: AKey) -> Option<Val> {
        let (id, _, _) = self.find(order);
        (id != NONE).then(|| self.remove_node(id).1)
    }

    fn remove_node(&mut self, id: u32) -> (Val, Val) {
        let removed = self.node(id).pair;
        let [left, right] = self.node(id).child;
        let hole = if left != NONE && right != NONE {
            let successor = self.first(right);
            let order = self.node(successor).order;
            let pair = self.node(successor).pair;
            let node = self.node_mut(id);
            node.order = order;
            node.pair = pair;
            successor
        } else {
            id
        };
        let node = self.node(hole);
        let child = if node.child[0] != NONE { node.child[0] } else { node.child[1] };
        let parent = node.parent;
        let side = if parent == NONE { 0 } else { self.side(parent, hole) };
        let red = node.red;
        self.attach(parent, side, child);
        if !red {
            self.fix_remove(child, parent, side);
        }

        let last = (self.nodes.len() - 1) as u32;
        self.nodes.swap_remove(hole as usize);
        if hole != last {
            // The deleted node is detached. Its replacement keeps the moved
            // node's topology, so iteration and subsequent searches agree.
            let node = self.node(hole);
            let parent = node.parent;
            let children = node.child;
            let side = if parent == NONE { 0 } else { self.side(parent, last) };
            self.attach(parent, side, hole);
            for child in children {
                if child != NONE {
                    self.node_mut(child).parent = hole;
                }
            }
        }
        if self.nodes.capacity() > 128 && self.nodes.len() <= self.nodes.capacity() / 4 {
            self.nodes.shrink_to(self.nodes.len().saturating_mul(2).max(128));
        }
        removed
    }

    fn fix_remove(&mut self, mut id: u32, mut parent: u32, mut side: usize) {
        while id != self.root && !self.is_red(id) {
            let far = 1 - side;
            let mut brother = self.node(parent).child[far];
            if self.is_red(brother) {
                self.paint(brother, false);
                self.paint(parent, true);
                self.lift(parent, far);
                brother = self.node(parent).child[far];
            }
            let [near_child, far_child] = if brother == NONE {
                [NONE; 2]
            } else {
                [self.node(brother).child[side], self.node(brother).child[far]]
            };
            if !self.is_red(near_child) && !self.is_red(far_child) {
                self.paint(brother, true);
                id = parent;
                parent = self.node(id).parent;
                if parent != NONE {
                    side = self.side(parent, id);
                }
                continue;
            }
            if !self.is_red(far_child) {
                self.paint(near_child, false);
                self.paint(brother, true);
                self.lift(brother, side);
                brother = self.node(parent).child[far];
            }
            self.paint(brother, self.is_red(parent));
            self.paint(parent, false);
            self.paint(self.node(brother).child[far], false);
            self.lift(parent, far);
            id = self.root;
        }
        self.paint(id, false);
    }

    /// Rewrites key and value slots in place for map resize. Explicit deletion
    /// unlinks matching keys even if they can no longer be found by a search.
    pub(super) fn erase_reference(&mut self, dead: Val, clear_key: bool, mut release: impl FnMut(Val)) {
        if !clear_key {
            loop {
                let mut id = self.first(self.root);
                while id != NONE && self.node(id).pair.0 != dead {
                    id = self.next(id);
                }
                if id == NONE {
                    break;
                }
                let (key, value) = self.remove_node(id);
                release(key);
                release(value);
            }
        }
        for node in &mut self.nodes {
            if node.pair.0 == dead {
                node.order = AKey::default();
                node.pair.0 = Val::null();
                release(dead);
            }
            if node.pair.1 == dead {
                node.pair.1 = Val::null();
                release(dead);
            }
        }
    }

    pub(super) fn len(&self) -> usize {
        self.nodes.len()
    }

    fn first(&self, mut id: u32) -> u32 {
        while id != NONE && self.node(id).child[0] != NONE {
            id = self.node(id).child[0];
        }
        id
    }

    fn next(&self, mut id: u32) -> u32 {
        let right = self.node(id).child[1];
        if right != NONE {
            return self.first(right);
        }
        let mut parent = self.node(id).parent;
        while parent != NONE && self.side(parent, id) == 1 {
            id = parent;
            parent = self.node(id).parent;
        }
        parent
    }

    pub(super) fn iter(&self) -> TreeIter<'_> {
        TreeIter { tree: self, next: self.first(self.root) }
    }
}

pub(crate) struct TreeIter<'a> {
    tree: &'a AlistTree,
    next: u32,
}

impl Iterator for TreeIter<'_> {
    type Item = (AKey, Val, Val);

    fn next(&mut self) -> Option<Self::Item> {
        let id = self.next;
        if id == NONE {
            return None;
        }
        let node = self.tree.node(id);
        self.next = self.tree.next(id);
        Some((node.order, node.pair.0, node.pair.1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn check_branch(tree: &AlistTree, id: u32, parent: u32) -> (usize, usize) {
        if id == NONE {
            return (0, 1);
        }
        let node = tree.node(id);
        assert_eq!(node.parent, parent);
        if node.red {
            assert!(!tree.is_red(node.child[0]));
            assert!(!tree.is_red(node.child[1]));
        }
        let (left, lh) = check_branch(tree, node.child[0], id);
        let (right, rh) = check_branch(tree, node.child[1], id);
        assert_eq!(lh, rh);
        (left + right + 1, lh + usize::from(!node.red))
    }

    #[test]
    fn inserts_and_successor_removals_preserve_order_and_colors() {
        let mut tree = AlistTree::with_first(AKey::default(), (Val::null(), Val::null()));
        let mut expected = BTreeMap::new();
        expected.insert(AKey::default(), (Val::null(), Val::null()));
        let mut random = 17u32;
        for i in 0..4000 {
            random = random.wrapping_mul(1664525).wrapping_add(1013904223);
            let key = (random >> 15) % 211;
            let order = AKey::numeric_for_test(key);
            if random >> 31 == 0 {
                let pair = (Val::num(key as f32), Val::num(i as f32));
                assert_eq!(tree.set(order, pair), expected.insert(order, pair).map(|p| p.1));
            } else {
                assert_eq!(tree.remove(order), expected.remove(&order).map(|p| p.1));
            }
            assert!(!tree.is_red(tree.root));
            assert_eq!(check_branch(&tree, tree.root, NONE).0, expected.len());
            assert!(tree.iter().eq(expected.iter().map(|(&order, &(key, value))| (order, key, value))));
        }
    }
}
