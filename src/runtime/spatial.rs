use super::state::*;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

type Coords = (i32, i32, i32);

impl Vm<'_> {
    pub(crate) fn turf_at(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        let (w, h, d) = self.world_dims;
        if x < 1 || y < 1 || z < 1 || x > w || y > h || z > d {
            return None;
        }
        let idx =
            ((z - 1) as usize * h as usize + (y - 1) as usize) * w as usize + (x - 1) as usize;
        self.grid_turfs
            .get(idx)
            .copied()
            .filter(|&id| id != u32::MAX)
    }

    pub(crate) fn block_coords(&self, a: Coords, b: Coords) -> Vec<Val> {
        let (w, h, d) = self.world_dims;
        let mut out = Vec::new();
        for z in a.2.min(b.2).max(1)..=a.2.max(b.2).min(d) {
            for y in a.1.min(b.1).max(1)..=a.1.max(b.1).min(h) {
                for x in a.0.min(b.0).max(1)..=a.0.max(b.0).min(w) {
                    out.extend(self.turf_at(x, y, z).map(Val::object));
                }
            }
        }
        out
    }

    pub(crate) fn block_items(&self, f: &Frame, a: Val, b: Val) -> Vec<Val> {
        if a.tag == 0x29
            && b.tag == 0x29
            && object_tag(f, a.data) == 0x0A
            && object_tag(f, b.data) == 0x0A
            && let (Some(&a), Some(&b)) = (f.turf_pos.get(&a.data), f.turf_pos.get(&b.data))
        {
            return self.block_coords(a, b);
        }
        Vec::new()
    }

    pub(crate) fn delete_movable(&self, f: &Frame, id: u32) {
        let mut pending = vec![id];
        while let Some(id) = pending.pop() {
            pending.extend_from_slice(f.contents.borrow().get(id));
            set_loc(f, id, Val::null());
            let mut objects = f.objects.borrow_mut();
            let slot = &mut objects[id as usize];
            slot.class_id = DELETED_CLASS;
            slot.fields.clear();
        }
    }

    fn append_cell(
        &self,
        f: &Frame,
        out: &mut Vec<Val>,
        areas: &mut HashSet<u32>,
        turf: u32,
        skip: Option<u32>,
    ) {
        if Some(turf) == skip {
            return;
        }
        out.push(Val::object(turf));
        if let Some(area) = object_loc(f, turf)
            && areas.insert(area)
        {
            out.push(Val::object(area));
        }
        out.extend(
            f.contents
                .borrow()
                .get(turf)
                .iter()
                .copied()
                .filter(|&id| Some(id) != skip)
                .map(Val::object),
        );
    }

    pub(crate) fn range_items(
        &self,
        f: &Frame,
        a: Val,
        b: Val,
        outer: bool,
        visible: bool,
    ) -> Vec<Val> {
        let (distance, center) = if a.tag == 0x29 { (b, a) } else { (a, b) };
        let center = if center.tag == 0 { f.src } else { center };
        if center.tag != 0x29 {
            return Vec::new();
        }
        let id = center.data;
        let tag = object_tag(f, id);
        let skip = outer.then_some(id);
        let mut out = Vec::new();
        if tag == 0x0B {
            out.push(center);
            let contents = f.contents.borrow();
            for &turf in contents.get(id) {
                out.push(Val::object(turf));
                out.extend(contents.get(turf).iter().copied().map(Val::object));
            }
            return out;
        }
        if !matches!(tag, 0x08..=0x0A) {
            return out;
        }
        if !outer && tag != 0x0A {
            out.extend(f.contents.borrow().get(id).iter().copied().map(Val::object));
        }
        let Some((cx, cy, z)) = atom_coords(f, id) else {
            if let Some(parent) = object_loc(f, id) {
                out.push(Val::object(parent));
                out.extend(
                    f.contents
                        .borrow()
                        .get(parent)
                        .iter()
                        .copied()
                        .filter(|&item| Some(item) != skip)
                        .map(Val::object),
                );
            } else if !outer {
                out.push(center);
            }
            return out;
        };
        let (w, h, _) = self.world_dims;
        let (rx, ry) = if distance.tag == 0 {
            (self.view_size.0 / 2, self.view_size.1 / 2)
        } else {
            let r = distance.as_f32() as i32;
            (r, r)
        };
        let mut areas = HashSet::new();
        for r in 0..=rx.max(ry).min(w.max(h)) {
            let ymin = (cy - r.min(ry)).max(1);
            let ymax = (cy + r.min(ry)).min(h);
            for x in (cx - r.min(rx)).max(1)..=(cx + r.min(rx)).min(w) {
                let individual_edge = (x - cx).abs() == r;
                let ys = if individual_edge {
                    ymin..=ymax
                } else {
                    (cy - r).max(ymin)..=(cy + r).min(ymax)
                };
                for y in ys {
                    if !individual_edge && (y - cy).abs() != r {
                        continue;
                    }
                    if let Some(turf) = self.turf_at(x, y, z) {
                        if !visible || self.tile_visible(f, (cx, cy, z), (x, y, z)) {
                            self.append_cell(f, &mut out, &mut areas, turf, skip);
                        }
                    }
                }
            }
        }
        out
    }

    fn atom_flag(&self, f: &Frame, id: u32, field: u32) -> bool {
        f.objects
            .borrow()
            .get(id as usize)
            .and_then(|slot| slot.fields.get(&field))
            .is_some_and(Val::truthy)
    }

    fn tile_visible(&self, f: &Frame, (cx, cy, z): Coords, (x, y, _): Coords) -> bool {
        let (dx, dy) = ((x - cx).abs(), (y - cy).abs());
        let (sx, sy) = ((x - cx).signum(), (y - cy).signum());
        let steps = dx.max(dy);
        // Follow the interior of the tile's ray. The destination may itself be opaque.
        for i in 1..steps {
            let tx = cx + sx * ((i * dx * 2 + steps) / (2 * steps));
            let ty = cy + sy * ((i * dy * 2 + steps) / (2 * steps));
            if let Some(turf) = self.turf_at(tx, ty, z) {
                if self.atom_flag(f, turf, self.opacity_id)
                    || f.contents
                        .borrow()
                        .get(turf)
                        .iter()
                        .copied()
                        .any(|id| self.atom_flag(f, id, self.opacity_id))
                {
                    // Test the other side of a tile boundary when the ray is between cells.
                    if dx != 0 && dy != 0 && self.tile_visible_from_edge(f, (cx, cy, z), (x, y, z))
                    {
                        return true;
                    }
                    return false;
                }
            }
        }
        true
    }

    fn tile_visible_from_edge(&self, f: &Frame, (cx, cy, z): Coords, (x, y, _): Coords) -> bool {
        let (dx, dy) = ((x - cx).abs(), (y - cy).abs());
        let (sx, sy) = ((x - cx).signum(), (y - cy).signum());
        let steps = dx.max(dy);
        (1..steps).all(|i| {
            let ax = if dx == steps {
                i
            } else {
                (i * dx + steps - 1) / steps
            };
            let ay = if dy == steps {
                i
            } else {
                (i * dy + steps - 1) / steps
            };
            self.turf_at(cx + sx * ax, cy + sy * ay, z)
                .is_some_and(|turf| {
                    !self.atom_flag(f, turf, self.opacity_id)
                        && !f
                            .contents
                            .borrow()
                            .get(turf)
                            .iter()
                            .copied()
                            .any(|id| self.atom_flag(f, id, self.opacity_id))
                })
        })
    }

    fn val_coords(&self, f: &Frame, v: Val) -> Option<Coords> {
        if v.tag != 0x29 {
            return None;
        }
        atom_turf(f, v.data)
            .and_then(|id| f.turf_pos.get(&id).copied())
            .or_else(|| atom_coords(f, v.data))
    }

    pub(crate) fn step_dir(&self, f: &Frame, from: Val, dir: i32) -> Val {
        self.val_coords(f, from)
            .and_then(|(x, y, z)| {
                let (dx, dy, dz) = dir_delta(dir);
                self.turf_at(x + dx, y + dy, z + dz).map(Val::object)
            })
            .unwrap_or_else(Val::null)
    }

    pub(crate) fn step_random(&self, f: &Frame, from: Val) -> Val {
        let dirs = [1, 4, 5, 2, 6, 10, 8, 9];
        self.step_dir(f, from, dirs[(self.next_u64() % 8) as usize])
    }

    pub(crate) fn step_towards(&self, f: &Frame, from: Val, target: Val) -> Val {
        if let (Some((x, y, z)), Some((tx, ty, _))) =
            (self.val_coords(f, from), self.val_coords(f, target))
        {
            if let Some(id) = self.turf_at(x + (tx - x).signum(), y + (ty - y).signum(), z) {
                return Val::object(id);
            }
        }
        Val::null()
    }

    pub(crate) fn step_to(&self, f: &Frame, from: Val, target: Val, min: Val) -> Val {
        let (Some((x, y, z)), Some((tx, ty, tz))) =
            (self.val_coords(f, from), self.val_coords(f, target))
        else {
            return Val::null();
        };
        let tag = object_tag(f, from.data);
        let (dx, dy) = (tx - x, ty - y);
        let dist = dx.abs().max(dy.abs());
        if !matches!(tag, 0x08 | 0x09)
            || z != tz
            || dist == 0
            || (min.as_f32() > 0.0 && dist <= min.as_f32() as i32 + 1)
        {
            return Val::null();
        }
        let min = min.as_f32().max(0.0) as i32;
        let distance = |x: i32, y: i32| {
            let (dx, dy) = ((tx - x).abs(), (ty - y).abs());
            let (major, minor) = (dx.max(dy), dx.min(dy));
            let remaining = (major - min).max(0);
            (major, 10 * remaining + 4 * (minor - min).max(0))
        };
        let target_turf = self.turf_at(tx, ty, z);
        let mut visited = HashMap::from([((x, y), 0)]);
        let mut frontier = BinaryHeap::from([Reverse((distance(x, y).1, 0, 0, 0, x, y, None))]);
        let mut order = 0;
        while let Some(Reverse((_, rank, cost, _, x, y, first))) = frontier.pop() {
            if cost != visited[&(x, y)] {
                continue;
            }
            if let Some(first) = first {
                if distance(x, y).0 <= min {
                    return Val::object(first);
                }
            }
            let (dx, dy) = (tx - x, ty - y);
            let mut directions = [
                (0, -1),
                (-1, 0),
                (1, 0),
                (0, 1),
                (-1, -1),
                (1, -1),
                (-1, 1),
                (1, 1),
            ];
            // Among equally short routes, favor the dominant axis for longer runs.
            let preferred = match (dx.abs(), dy.abs()) {
                (ax, ay) if ax > ay && ay > 1 => (dx.signum(), 0),
                (ax, ay) if ay > ax && ax > 1 => (0, dy.signum()),
                _ => (dx.signum(), dy.signum()),
            };
            directions.sort_by_key(|&(sx, sy)| (sx, sy) != preferred);
            for (direction_rank, (sx, sy)) in directions.into_iter().enumerate() {
                let (nx, ny) = (x + sx, y + sy);
                let Some(turf) = self.turf_at(nx, ny, z) else {
                    continue;
                };
                if tag == 0x08
                    && Some(turf) != target_turf
                    && self.atom_flag(f, turf, self.density_id)
                {
                    continue;
                }
                let next = cost + if sx != 0 && sy != 0 { 14 } else { 10 };
                let best = visited.entry((nx, ny)).or_insert(i32::MAX);
                if next < *best {
                    *best = next;
                    order += 1;
                    let rank = if first.is_some() {
                        rank
                    } else {
                        direction_rank
                    };
                    frontier.push(Reverse((
                        next + distance(nx, ny).1,
                        rank,
                        next,
                        order,
                        nx,
                        ny,
                        first.or(Some(turf)),
                    )));
                }
            }
        }
        Val::null()
    }

    pub(crate) fn step_away(&self, f: &Frame, from: Val, target: Val, max: Val) -> Val {
        if let (Some((x, y, z)), Some((tx, ty, _))) =
            (self.val_coords(f, from), self.val_coords(f, target))
        {
            let (dx, dy) = (x - tx, y - ty);
            if max.tag != 0 && dx.abs().max(dy.abs()) > max.as_f32() as i32 {
                return Val::null();
            }
            if dx == 0 && dy == 0 {
                let mut neighbors = Vec::new();
                for direction in [1, 2, 4, 8, 5, 6, 9, 10] {
                    let turf = self.step_dir(f, from, direction);
                    if turf.tag != 0 {
                        neighbors.push(turf);
                    }
                }
                if !neighbors.is_empty() {
                    return neighbors[(self.next_u64() as usize) % neighbors.len()];
                }
            } else if let Some(id) = self.turf_at(x + dx.signum(), y + dy.signum(), z) {
                return Val::object(id);
            }
        }
        Val::null()
    }

    pub(crate) fn dist_between(&self, f: &Frame, a: Val, b: Val) -> f32 {
        if val_eq(&a, &b) {
            return -1.0;
        }
        if let (Some((x, y, _)), Some((tx, ty, _))) = (self.val_coords(f, a), self.val_coords(f, b))
        {
            return (x - tx).abs().max((y - ty).abs()) as f32;
        }
        f32::INFINITY
    }

    pub(crate) fn dir_between(&self, f: &Frame, a: Val, b: Val) -> f32 {
        if let (Some((x, y, _)), Some((tx, ty, _))) = (self.val_coords(f, a), self.val_coords(f, b))
        {
            return delta_dir(tx - x, ty - y);
        }
        0.0
    }
}
