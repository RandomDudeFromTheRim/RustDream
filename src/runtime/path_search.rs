//! Rectangle search for native walking. It deliberately does not reuse tile A*.

use super::state::*;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Rect {
    fn overlaps(self, b: Self) -> bool {
        self.x < b.x + b.w && b.x < self.x + self.w && self.y < b.y + b.h && b.y < self.y + self.h
    }

    fn gap(self, b: Self) -> i32 {
        if self.overlaps(b) {
            return -1;
        }
        (b.x - self.x - self.w).max(self.x - b.x - b.w).max(0)
            + (b.y - self.y - self.h).max(self.y - b.y - b.h).max(0)
    }

    fn heuristic(self, b: Self) -> f32 {
        if self.overlaps(b) {
            return -1e20;
        }
        let dx = (self.x - b.x) as f32 + (self.w - b.w) as f32 * 0.5;
        let dy = (self.y - b.y) as f32 + (self.h - b.h) as f32 * 0.5;
        f64::from(dx * dx + dy * dy).sqrt() as f32
    }

    fn direction(self, b: Self) -> i32 {
        let mut dir = 0;
        if self.x + self.w <= b.x {
            dir |= 4;
        } else if b.x + b.w <= self.x {
            dir |= 8;
        }
        if self.y + self.h <= b.y {
            dir |= 1;
        } else if b.y + b.h <= self.y {
            dir |= 2;
        }
        dir
    }

    fn translated(self, dir: i32, amount: i32) -> Self {
        let (dx, dy, _) = dir_delta(dir);
        Self {
            x: self.x + dx * amount,
            y: self.y + dy * amount,
            ..self
        }
    }
}

pub(crate) struct Budget {
    count: usize,
    recovering: bool,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            count: 1000,
            recovering: false,
        }
    }
}

impl Budget {
    pub(super) fn advance(&mut self) {
        if self.count < 1000 {
            self.count = (self.count + 20).min(1000);
            if self.count == 1000 {
                self.recovering = false;
            }
        }
    }

    fn reached(&mut self) {
        if self.count < 1000 {
            self.count = ((self.count as f32 * 1.25) as usize).min(1000);
            self.recovering = false;
        }
    }

    fn exhausted(&mut self) {
        if self.recovering {
            self.count = (self.count + 1).min(1000);
            if self.count == 1000 {
                self.recovering = false;
            }
        } else {
            self.count = (self.count as f32 * 0.8) as usize;
            if self.count < 100 {
                self.count = 100;
                self.recovering = true;
            }
        }
    }
}

struct Node {
    rect: Rect,
    cost: f32,
    heuristic: f32,
    parent: Option<usize>,
    heap: Option<usize>,
}

fn better(a: usize, b: usize, nodes: &[Node]) -> bool {
    let (a, b) = (&nodes[a], &nodes[b]);
    let (af, bf) = (a.cost + a.heuristic, b.cost + b.heuristic);
    af < bf || (af == bf && a.heuristic < b.heuristic)
}

fn sift_up(heap: &mut [usize], nodes: &mut [Node], mut index: usize) {
    while index > 0 {
        let parent = (index - 1) / 2;
        if !better(heap[index], heap[parent], nodes) {
            break;
        }
        heap.swap(index, parent);
        nodes[heap[index]].heap = Some(index);
        nodes[heap[parent]].heap = Some(parent);
        index = parent;
    }
}

fn push(heap: &mut Vec<usize>, nodes: &mut [Node], id: usize) {
    nodes[id].heap = Some(heap.len());
    heap.push(id);
    let index = heap.len() - 1;
    sift_up(heap, nodes, index);
}

fn remove(heap: &mut Vec<usize>, nodes: &mut [Node], mut index: usize) -> usize {
    let result = heap[index];
    let last = heap.pop().unwrap();
    nodes[result].heap = None;
    if index < heap.len() {
        heap[index] = last;
        nodes[last].heap = Some(index);
        while index * 2 + 1 < heap.len() {
            let mut child = index * 2 + 1;
            if child + 1 < heap.len() && better(heap[child + 1], heap[child], nodes) {
                child += 1;
            }
            if !better(heap[child], heap[index], nodes) {
                break;
            }
            heap.swap(index, child);
            nodes[heap[index]].heap = Some(index);
            nodes[heap[child]].heap = Some(child);
            index = child;
        }
    }
    result
}

impl<'a> Vm<'a> {
    fn search_box(&self, f: &Frame, atom: Val) -> Option<(Rect, i32)> {
        self.pixel_box(f, atom).map(|(r, z)| {
            (
                Rect {
                    x: r.x0,
                    y: r.y0,
                    w: r.x1 - r.x0,
                    h: r.y1 - r.y0,
                },
                z,
            )
        })
    }

    fn path_blockers(
        &self,
        f: &Frame,
        mover: Val,
        target: Val,
        query: Rect,
        z: i32,
        start: Rect,
        seen: &mut HashSet<Rect>,
        blockers: &mut Vec<Rect>,
    ) {
        let (sx, sy) = (i32::from(self.world.tile_w), i32::from(self.world.tile_h));
        for y in query.y.div_euclid(sy)..=(query.y + query.h - 1).div_euclid(sy) {
            for x in query.x.div_euclid(sx)..=(query.x + query.w - 1).div_euclid(sx) {
                let tile = Rect {
                    x: x * sx,
                    y: y * sy,
                    w: sx,
                    h: sy,
                };
                let mut add = |rect: Rect| {
                    if !rect.overlaps(start) && seen.insert(rect) {
                        blockers.push(rect);
                    }
                };
                let Some(turf) = self.turf_at(x + 1, y + 1, z) else {
                    add(tile);
                    continue;
                };
                if !self.atom_flag(f, mover.data, self.density_id) {
                    continue;
                }
                let area = object_loc(f, turf);
                let mut blocked = self.atom_flag(f, turf, self.density_id)
                    || area.is_some_and(|id| self.atom_flag(f, id, self.density_id));
                if !blocked {
                    let contents = f.contents.borrow();
                    for kind in [0x09, 0x08] {
                        if contents.get(turf).iter().copied().any(|id| {
                            id != mover.data
                                && object_tag(f, id) == kind
                                && self.atom_flag(f, id, self.density_id)
                        }) {
                            blocked = true;
                            break;
                        }
                    }
                }
                if blocked {
                    add(tile);
                }
                // Pixel-overlap blockers need their own bounds rather than the
                // containing tile. The current movement engine still limits
                // supported execution to ordinary tile bounds.
                let _ = target;
            }
        }
    }

    pub(super) fn walk_path_direction(
        &self,
        f: &Frame,
        mover: Val,
        target: Val,
        minimum: i16,
    ) -> i32 {
        let (Some((start, z)), Some((mut goal, tz))) =
            (self.search_box(f, mover), self.search_box(f, target))
        else {
            return 0;
        };
        if z != tz {
            return 0;
        }
        let (sx, sy) = (i32::from(self.world.tile_w), i32::from(self.world.tile_h));
        let view = self.world.get(self.alloc_string("view".to_owned()));
        let radius = if view.tag == 0x06 {
            super::vision::parse_view_size(&self.string_of(view.data))
                .map_or(7, |(x, y)| x.max(y) / 2)
        } else {
            view.as_f32() as i32
        };
        let threshold = sx * (radius.wrapping_mul(2).wrapping_sub(1) as i16 as i32);
        let minimum = i32::from(minimum) * sx.max(sy);
        let gap = start.gap(goal);
        // Native search does not draw from CRT or change its budget if already in range.
        if gap < minimum {
            return 0;
        }
        if gap > threshold {
            let amount = (gap as u32).wrapping_sub(threshold as u32);
            goal.x = goal.x.wrapping_sub(amount as i32);
            goal.y = goal.y.wrapping_sub(amount as i32);
            let doubled = i32::from(amount as u16) * 2;
            goal.w = goal.w.wrapping_add(doubled);
            goal.h = goal.h.wrapping_add(doubled);
        }
        let directions = super::walk_selection::order(start.direction(goal));
        let mut nodes = vec![Node {
            rect: start,
            cost: 0.0,
            heuristic: start.heuristic(goal),
            parent: None,
            heap: Some(0),
        }];
        let mut indexes = HashMap::from([(start, 0)]);
        let mut heap = vec![0];
        let mut closed = Vec::<usize>::new();
        let mut explored = HashSet::new();
        let mut seen_blockers = HashSet::new();
        let mut blockers = Vec::new();
        let step = self
            .field_by_name(mover, "step_size")
            .map_or(sx as f32, |v| v.as_f32());
        let step = if step == 0.0 { sx as f32 } else { step.abs() }.round_ties_even() as i32;
        if step <= 0 {
            return 0;
        }
        let limit = self.world.path_budget.borrow().count;
        let selected = loop {
            if let Some(&next) = heap.first() {
                if nodes[next].rect.gap(goal) < minimum {
                    self.world.path_budget.borrow_mut().reached();
                    break Some(next);
                }
            }
            if heap.is_empty() || closed.len() >= limit {
                if !heap.is_empty() {
                    self.world.path_budget.borrow_mut().exhausted();
                }
                break closed.iter().copied().reduce(|a, b| {
                    if nodes[b].heuristic < nodes[a].heuristic {
                        b
                    } else {
                        a
                    }
                });
            }
            let current = remove(&mut heap, &mut nodes, 0);
            // BYOND inserts into an explored heap too. Its storage order breaks
            // equal-heuristic fallback ties when the target itself is blocked.
            push(&mut closed, &mut nodes, current);
            explored.insert(current);
            for direction in directions {
                let mut distance = step;
                while distance > 0 {
                    let rect = nodes[current].rect.translated(direction, distance);
                    let cost = nodes[current].cost + distance as f32;
                    if let Some(&id) = indexes.get(&rect) {
                        if cost < nodes[id].cost {
                            let index =
                                nodes[id].heap.expect("indexed path node belongs to a heap");
                            if explored.remove(&id) {
                                remove(&mut closed, &mut nodes, index);
                            } else {
                                remove(&mut heap, &mut nodes, index);
                            }
                            nodes[id].cost = cost;
                            nodes[id].parent = Some(current);
                            push(&mut heap, &mut nodes, id);
                        }
                        break;
                    }
                    if distance == step {
                        self.path_blockers(
                            f,
                            mover,
                            target,
                            rect,
                            z,
                            start,
                            &mut seen_blockers,
                            &mut blockers,
                        );
                    }
                    if let Some(blocker) = blockers
                        .iter()
                        .copied()
                        .find(|blocker| rect.overlaps(*blocker))
                    {
                        let (dx, dy, _) = dir_delta(direction);
                        let px = if dx > 0 {
                            rect.x + rect.w - blocker.x
                        } else {
                            blocker.x + blocker.w - rect.x
                        };
                        let py = if dy > 0 {
                            rect.y + rect.h - blocker.y
                        } else {
                            blocker.y + blocker.h - rect.y
                        };
                        let penetration = if dx == 0 {
                            py
                        } else if dy == 0 {
                            px
                        } else {
                            px.min(py)
                        };
                        distance -= penetration.min(distance);
                        continue;
                    }
                    let id = nodes.len();
                    nodes.push(Node {
                        rect,
                        cost,
                        heuristic: rect.heuristic(goal),
                        parent: Some(current),
                        heap: None,
                    });
                    indexes.insert(rect, id);
                    push(&mut heap, &mut nodes, id);
                    break;
                }
            }
        };
        let Some(mut next) = selected else { return 0 };
        for _ in 0..nodes.len() {
            let Some(parent) = nodes[next].parent else {
                return 0;
            };
            if parent == 0 {
                let rect = nodes[next].rect;
                return match rect.x.cmp(&start.x) {
                    std::cmp::Ordering::Less => 8,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 4,
                } | match rect.y.cmp(&start.y) {
                    std::cmp::Ordering::Less => 2,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                };
            }
            next = parent;
        }
        0
    }
}
