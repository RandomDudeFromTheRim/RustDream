use super::state::*;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

type Coords = (i32, i32, i32);

impl Vm<'_> {
    pub(crate) fn turf_at(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        let grid = self.world.grid.borrow();
        let (w, h, d) = grid.dimensions;
        if x < 1 || y < 1 || z < 1 || x > w || y > h || z > d {
            return None;
        }
        let idx =
            ((z - 1) as usize * h as usize + (y - 1) as usize) * w as usize + (x - 1) as usize;
        grid.turfs
            .get(idx)
            .copied()
            .filter(|&id| id != u32::MAX)
    }

    pub(crate) fn resize_z(&self, f: &Frame, value: Val, depth: usize) -> Result<(), String> {
        let n = value.as_f32();
        if !n.is_finite() || n < 1.0 || n.fract() != 0.0 || n >= i32::MAX as f32 {
            return Err("invalid world.maxz".into());
        }
        let new_z = n as i32;
        let (width, height, old_z) = self.world.grid.borrow().dimensions;
        if new_z == old_z {
            return Ok(());
        }
        let plane = (width as usize).checked_mul(height as usize).ok_or("map size overflow")?;
        let size = plane.checked_mul(new_z as usize).ok_or("map size overflow")?;
        if new_z < old_z {
            let removed = {
                let mut grid = self.world.grid.borrow_mut();
                grid.dimensions.2 = new_z;
                let split = size.min(grid.turfs.len());
                let removed = grid.turfs.split_off(split);
                for id in &removed {
                    grid.positions.remove(id);
                }
                removed
            };
            for id in removed.into_iter().filter(|&id| id != u32::MAX) {
                self.delete_movable(f, id);
            }
            f.world.note_mutation(MapMutation::WorldResized);
            return Ok(());
        }

        let turf_class = self.world.default_turf;
        let area_class = self.world.default_area;
        if f.class_tags.get(turf_class as usize) != Some(&0x0a)
            || f.class_tags.get(area_class as usize) != Some(&0x0b)
        {
            return Err("world defaults do not identify a turf and area class".into());
        }
        let existing_area = f.objects.borrow().iter().position(|slot| slot.class_id == area_class);
        let create = |class_id, tag| {
            let mut fields: HashMap<_, _> = HashMap::new();
            fields.insert(self.type_field, Val { tag, data: class_id });
            let mut objects = f.objects.borrow_mut();
            let id = objects.len() as u32;
            objects.push(ObjSlot { class_id, fields: fields.into(), created: alloc_creation_seq(&f.world) });
            id
        };
        let area = existing_area.map_or_else(|| create(area_class, 0x0b), |id| id as u32);
        let new_turfs = {
            let mut grid = self.world.grid.borrow_mut();
            let additional = size.saturating_sub(grid.turfs.len());
            grid.turfs.try_reserve(additional).map_err(|err| format!("allocating map: {err}"))?;
            grid.turfs.resize(plane * old_z as usize, u32::MAX);
            grid.dimensions.2 = new_z;
            let mut created = Vec::new();
            for z in old_z + 1..=new_z {
                for y in 1..=height {
                    for x in 1..=width {
                        let id = create(turf_class, 0x0a);
                        grid.turfs.push(id);
                        grid.positions.insert(id, (x, y, z));
                        created.push(id);
                    }
                }
            }
            grid.positions.entry(area).or_insert((1, 1, old_z + 1));
            created
        };
        for &id in &new_turfs {
            set_loc(f, id, Val::object(area));
        }
        self.boot_progress("z_allocated", true, None);
        f.world.note_mutation(MapMutation::WorldResized);
        let initialize = |class, id| -> Result<(), String> {
            let obj = Val::object(id);
            self.run_initializers(class, obj, depth)?;
            if let Some(proc) = self.find_new_proc(class) {
                self.call_frame(proc, Vec::new(), depth + 1, obj, f)?;
                self.suspended.set(false);
            }
            Ok(())
        };
        if existing_area.is_none() {
            initialize(area_class, area)?;
        }
        for id in new_turfs {
            initialize(turf_class, id)?;
        }
        Ok(())
    }

    /// BYOND creates the new turfs as soon as `world.maxx`/`world.maxy` grows.
    /// TG's map loader relies on that: `increase_max_x/y` immediately calls
    /// `block()` over the expanded strip before it writes any map atoms into it.
    pub(crate) fn resize_world_dim(
        &self,
        f: &Frame,
        id: u32,
        value: Val,
        depth: usize,
    ) -> Result<(), String> {
        let n = value.as_f32();
        if !n.is_finite() || n < 1.0 || n.fract() != 0.0 || n >= i32::MAX as f32 {
            return Err(format!("invalid world dimension field {id}"));
        }
        let requested = n as i32;
        let (old_w, old_h, old_d) = self.world.grid.borrow().dimensions;
        let is_x = id == f.world.maxx_id;
        let (new_w, new_h) = if is_x {
            (requested, old_h)
        } else {
            (old_w, requested)
        };
        if new_w == old_w && new_h == old_h {
            self.world.set(id, value);
            return Ok(());
        }
        let new_size = (new_w as usize)
            .checked_mul(new_h as usize)
            .and_then(|plane| plane.checked_mul(old_d as usize))
            .ok_or("map size overflow")?;

        let turf_class = self.world.default_turf;
        let area_class = self.world.default_area;
        if f.class_tags.get(turf_class as usize) != Some(&0x0a)
            || f.class_tags.get(area_class as usize) != Some(&0x0b)
        {
            return Err("world defaults do not identify a turf and area class".into());
        }
        let create = |class_id, tag| {
            let mut fields: HashMap<_, _> = HashMap::new();
            fields.insert(self.type_field, Val { tag, data: class_id });
            let mut objects = f.objects.borrow_mut();
            let id = objects.len() as u32;
            objects.push(ObjSlot { class_id, fields: fields.into(), created: alloc_creation_seq(&f.world) });
            id
        };
        let existing_area = f.objects.borrow().iter().position(|slot| slot.class_id == area_class);
        let area = existing_area.map_or_else(|| create(area_class, 0x0b), |id| id as u32);

        let old_turfs = self.world.grid.borrow().turfs.clone();
        let mut new_turfs = vec![u32::MAX; new_size];
        let mut removed = Vec::new();
        let mut added = Vec::new();
        for z in 0..old_d as usize {
            for y in 0..old_h as usize {
                for x in 0..old_w as usize {
                    let old = old_turfs[(z * old_h as usize + y) * old_w as usize + x];
                    if x < new_w as usize && y < new_h as usize {
                        new_turfs[(z * new_h as usize + y) * new_w as usize + x] = old;
                    } else if old != u32::MAX {
                        removed.push(old);
                    }
                }
            }
        }
        for z in 0..old_d as usize {
            for y in 0..new_h as usize {
                for x in 0..new_w as usize {
                    if x < old_w as usize && y < old_h as usize {
                        continue;
                    }
                    let turf = create(turf_class, 0x0a);
                    new_turfs[(z * new_h as usize + y) * new_w as usize + x] = turf;
                    added.push((turf, x as i32 + 1, y as i32 + 1, z as i32 + 1));
                }
            }
        }
        {
            let mut grid = self.world.grid.borrow_mut();
            grid.turfs = new_turfs;
            grid.dimensions = (new_w, new_h, old_d);
            for turf in &removed {
                grid.positions.remove(turf);
            }
            for (turf, x, y, z) in &added {
                grid.positions.insert(*turf, (*x, *y, *z));
            }
            if existing_area.is_none() {
                grid.positions.entry(area).or_insert((1, 1, 1));
            }
        }
        for (turf, _, _, _) in &added {
            set_loc(f, *turf, Val::object(area));
        }
        // dd.exe deletes the turfs past the new edge together with everything on
        // them, as shrinking `maxz` does (probe: worldshrink).
        for turf in removed {
            self.delete_movable(f, turf);
        }
        self.world.set(id, value);
        f.world.note_mutation(MapMutation::WorldResized);
        let initialize = |class, id| -> Result<(), String> {
            let obj = Val::object(id);
            self.run_initializers(class, obj, depth)?;
            if let Some(proc) = self.find_new_proc(class) {
                self.call_frame(proc, Vec::new(), depth + 1, obj, f)?;
                self.suspended.set(false);
            }
            Ok(())
        };
        if existing_area.is_none() {
            initialize(area_class, area)?;
        }
        for (turf, _, _, _) in added {
            initialize(turf_class, turf)?;
        }
        Ok(())
    }

    /// One-based map coordinates of a movable's location, matching `atom.x/y/z`.
    pub(crate) fn object_coords(&self, id: u32) -> Option<Coords> {
        let loc = self
            .objects
            .borrow()
            .get(id as usize)?
            .fields
            .get(&self.loc_id_spatial)
            .copied()?;
        if loc.tag != 0x29 {
            return None;
        }
        self.world.grid.borrow().positions.get(&loc.data).copied()
    }

    pub(crate) fn block_coords(&self, a: Coords, b: Coords) -> Vec<Val> {
        let (w, h, d) = self.world.grid.borrow().dimensions;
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
            && let (Some(a), Some(b)) = {
                let grid = f.world.grid.borrow();
                (grid.positions.get(&a.data).copied(), grid.positions.get(&b.data).copied())
            }
        {
            return self.block_coords(a, b);
        }
        Vec::new()
    }

    /// `del(x)` on an object: dd.exe runs its `Del()`, then the object is gone and
    /// every reference to it reads as null (tests/probes_diff/delsem). Turfs, areas
    /// and clients keep their own lifecycles.
    pub(crate) fn delete_object(&self, f: &Frame, v: Val, depth: usize) -> Result<(), String> {
        let Some(class) = f.objects.borrow().get(v.data as usize).map(|slot| slot.class_id) else {
            return Ok(());
        };
        if class == DELETED_CLASS || self.class_is_client(class) {
            return Ok(());
        }
        let kind = object_tag(f, v.data);
        if matches!(kind, 0x0A | 0x0B) {
            return Ok(());
        }
        if let Some(proc) = self.class_method(class as usize, "Del") {
            // `del` does not wait for a Del() that sleeps.
            let suspended = self.suspended.replace(false);
            let result = self.call_frame(proc, Vec::new(), depth + 1, v, f);
            self.suspended.set(suspended);
            result?;
        }
        if f.objects.borrow().get(v.data as usize).is_none_or(|slot| slot.class_id == DELETED_CLASS) {
            return Ok(());
        }
        if self.database_store.delete_crashes(v.data) {
            self.diagnose(f, super::database::SECOND_CLOSE.into());
        }
        if matches!(kind, 0x08 | 0x09) {
            self.delete_movable(f, v.data);
        } else {
            self.forget_object(v.data);
            let mut objects = f.objects.borrow_mut();
            let slot = &mut objects[v.data as usize];
            slot.class_id = DELETED_CLASS;
            slot.fields.clear();
        }
        Ok(())
    }

    /// Drops the side tables keyed by an object id that is being deleted.
    pub(crate) fn forget_object(&self, id: u32) {
        self.regex_store.remove(id);
        self.database_store.forget(id);
        self.builtin_types.borrow_mut().remove(&id);
        self.savefiles.borrow_mut().remove(&id);
    }

    pub(crate) fn delete_movable(&self, f: &Frame, id: u32) {
        self.forget_object(id);
        f.world.note_mutation(MapMutation::Deleted(id));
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
        let (w, h, _) = self.world.grid.borrow().dimensions;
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

    pub(crate) fn atom_flag(&self, f: &Frame, id: u32, field: u32) -> bool {
        f.objects
            .borrow()
            .get(id as usize)
            .and_then(|slot| object_field(f, slot, field))
            .is_some_and(|v| v.truthy())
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
            .and_then(|id| f.world.grid.borrow().positions.get(&id).copied())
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
