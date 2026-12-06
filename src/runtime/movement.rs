//! BYOND's built-in atom movement procs: what `..()` reaches when a DM override of
//! `Move`, `Enter`, `Exit`, `Cross`, `Uncross`, `Entered`, `Exited`, `Crossed`,
//! `Uncrossed` or `Bump` has no DM parent, and what a call to one of those procs runs
//! when no DM override exists at all.
//!
//! Supports both tile movement (`LEGACY_MOVEMENT_MODE` fast path) and full pixel
//! movement + swept collision bounds (`Move(NewLoc, Dir, step_x, step_y)`, vector
//! destinations, tile-snap mode, slide subdivision with residual carry, map-edge
//! clipping, overhanging multi-tile movables, sorted touch sets, and `movement_mode`
//! rules for `Enter`/`Exit`/`Cross`).

use super::pixel_move::{
    boxes_overlap, covered_turf_coords, normalize_pixel_offset, snap_near_int, snap_to_tile_step,
    sweep_clip, touch_flags, BumpSet, PixBox, SweepHit, TouchSet, EPS,
};
use super::state::*;

impl<'a> Vm<'a> {
    /// Call `name` on `target` the way a DM proc call would: the most derived DM
    /// definition if there is one, else the built-in proc, else null.
    pub(crate) fn call_hook(&self, target: Val, name: &str, args: Vec<Val>, f: &Frame, depth: usize) -> Result<Val, String> {
        if let Some(proc) = self.dm_method(target, name) {
            return self.call_frame(proc, args, depth + 1, target, f);
        }
        self.atom_builtin(name, target, &args, f, depth).unwrap_or(Ok(Val::null()))
    }

    pub(super) fn dm_method(&self, target: Val, name: &str) -> Option<usize> {
        if target.tag != 0x29 {
            return None;
        }
        let mut class = self.objects.borrow().get(target.data as usize).map(|o| o.class_id as usize);
        for _ in 0..64 {
            let c = class?;
            let path = self.class_paths.get(c)?;
            if let Some(&i) = self.proc_index.get(&format!("{path}/proc/{name}"))
                .or_else(|| self.proc_index.get(&format!("{path}/{name}")))
            {
                return Some(i);
            }
            class = self.class_parents.get(c).copied().filter(|&p| p != 0xFFFF).map(|p| p as usize);
        }
        None
    }

    /// The built-in version of an atom movement proc, or None if `name` isn't one or
    /// `src` isn't an atom.
    pub(crate) fn atom_builtin(&self, name: &str, src: Val, argv: &[Val], f: &Frame, depth: usize) -> Option<Result<Val, String>> {
        if src.tag != 0x29 || !matches!(object_tag(f, src.data), 0x08 | 0x09 | 0x0A | 0x0B) {
            return None;
        }
        // Native dispatch owns copied arguments while the builtin can call DM.
        // The receiver and future contents-iterator participants are separate.
        let _arguments = (!argv.is_empty()).then(|| super::refcount::BorrowedValueRoots::enter(argv, &self.world.ref_counts));
        let arg = |i: usize| argv.get(i).copied().unwrap_or_else(Val::null);
        let movable = matches!(object_tag(f, src.data), 0x08 | 0x09);
        Some(match name {
            "Move" if movable => self.builtin_move(src, arg(0), arg(1), arg(2), arg(3), false, f, depth),
            "Enter" => self.builtin_enter(src, arg(0), f, depth),
            "Exit" => self.builtin_exit(src, arg(0), f, depth),
            "Cross" => Ok(Val::num(f32::from(u8::from(self.cross_allows(src, arg(0), f))))),
            "Uncross" => Ok(Val::num(1.0)),
            "Entered" | "Exited" | "Crossed" | "Uncrossed" => Ok(Val::null()),
            "Bump" if movable => self.builtin_bump(src, arg(0), f, depth),
            _ => return None,
        })
    }

    /// Directional move helper used by `step*` and `walk*` built-ins (`MoveDir`):
    /// - Vector destinations pass straight to `Move(vector)`.
    /// - Pixel movers standing on a same-z turf step by `speed` (falling back to
    ///   `mover.step_size`, then `world.icon_size` width) along each active axis
    ///   (E beats W, N beats S) and call `Move(cur_loc, dir, new_step_x, new_step_y)`.
    /// - Ordinary tile movers call `Move(dest, dir)`.
    pub(crate) fn move_dir_args(
        &self,
        f: &Frame,
        mover: Val,
        dest: Val,
        dir: i32,
        speed: f32,
    ) -> Option<Vec<Val>> {
        if dest.tag == VEC_TAG {
            return Some(vec![dest]);
        }
        if mover.tag != 0x29 || !matches!(object_tag(f, mover.data), 0x08 | 0x09) {
            return None;
        }
        let dir_byte = dir & 0xff;
        if is_pixel_mover(f, mover.data, false) {
            if let Some(cur_loc) = object_loc(f, mover.data).filter(|&l| object_tag(f, l) == 0x0A) {
                let same_z = dest.tag == 0x29
                    && object_tag(f, dest.data) == 0x0A
                    && {
                        let grid = f.world.grid.borrow();
                        matches!(
                            (grid.positions.get(&cur_loc), grid.positions.get(&dest.data)),
                            (Some(&(_, _, za)), Some(&(_, _, zb))) if za == zb
                        )
                    };
                if same_z {
                    let (tw, _) = world_tile_pixels(&f.world);
                    let (mut sx, mut sy, own_step_size, _, _, _, _) = movable_geometry(f, mover.data);
                    let eff_speed = if speed != 0.0 {
                        speed.abs()
                    } else if own_step_size != 0.0 {
                        own_step_size
                    } else {
                        tw as f32
                    };
                    if dir_byte & 0x0c != 0 {
                        sx += if dir_byte & 0x04 != 0 { eff_speed } else { -eff_speed };
                    }
                    if dir_byte & 0x03 != 0 {
                        sy += if dir_byte & 0x01 != 0 { eff_speed } else { -eff_speed };
                    }
                    return Some(vec![
                        Val::object(cur_loc),
                        Val::num(dir_byte as f32),
                        Val::num(sx),
                        Val::num(sy),
                    ]);
                }
            }
        }
        Some(vec![dest, Val::num(dir_byte as f32)])
    }

    /// True if `mover` is in `obstacle.group` (can swap positions / pass in non-legacy or pixel mode).
    fn can_mob_swap(&self, f: &Frame, mover: u32, obstacle: u32) -> bool {
        let group_id = self.alloc_string("group".to_owned());
        let group = f.objects.borrow().get(obstacle as usize)
            .and_then(|slot| object_field(f, slot, group_id))
            .unwrap_or_else(Val::null);
        group.tag == 0x28 && f.list_items(group.data).iter().any(|v| v.tag == 0x29 && v.data == mover)
    }

    /// The built-in `Bump`: two group-mates swap positions when a move into the
    /// obstacle was refused. Locs are written directly, so no movement hooks fire.
    fn builtin_bump(&self, src: Val, obstacle: Val, f: &Frame, depth: usize) -> Result<Val, String> {
        if obstacle.tag != 0x29 || object_tag(f, obstacle.data) != 0x08 {
            return Ok(Val::null());
        }
        if object_tag(f, src.data) != 0x08 {
            return Ok(Val::null());
        }
        let has_step = |id: u32| -> bool {
            let (sx, sy, _, _, _, _, _) = movable_geometry(f, id);
            sx != 0.0 || sy != 0.0
        };
        // Both sides pixel movers: the default does not swap.
        if has_step(src.data) && has_step(obstacle.data) {
            return Ok(Val::null());
        }
        if !self.can_mob_swap(f, src.data, obstacle.data) {
            return Ok(Val::null());
        }
        let (Some(old_src), Some(old_obstacle)) = (object_loc(f, src.data), object_loc(f, obstacle.data)) else {
            return Ok(Val::null());
        };
        if old_src == old_obstacle {
            return Ok(Val::null());
        }
        set_loc(f, src.data, Val::null());
        set_loc(f, obstacle.data, Val::null());
        set_loc(f, src.data, Val::object(old_obstacle));
        set_loc(f, obstacle.data, Val::object(old_src));
        let _ = depth;
        Ok(Val::null())
    }

    fn is_dense(&self, f: &Frame, v: Val) -> bool {
        v.tag == 0x29 && f.objects.borrow().get(v.data as usize)
            .and_then(|slot| object_field(f, slot, self.density_id))
            .is_some_and(|v| v.truthy())
    }

    fn cross_allows(&self, src: Val, mover: Val, f: &Frame) -> bool {
        if mover.tag == 0 || (mover.tag == 0x29 && mover.data == src.data) {
            return true;
        }
        let src_tag = object_tag(f, src.data);
        if src_tag == 0x0B {
            return true;
        }
        if !(self.is_dense(f, src) && self.is_dense(f, mover)) {
            return true;
        }
        // Dense mob vs dense mob: in non-legacy movement mode or when either mob
        // is a pixel mover, default Cross defers to group membership (`CanSwap`).
        if src_tag == 0x08 && mover.tag == 0x29 && object_tag(f, mover.data) == 0x08 {
            if f.world.movement_mode != 0
                || is_pixel_mover(f, src.data, false)
                || is_pixel_mover(f, mover.data, false)
            {
                return self.can_mob_swap(f, mover.data, src.data);
            }
        }
        false
    }

    /// Atoms directly inside `loc` other than `except`, snapshotted.
    fn contents_except(&self, f: &Frame, loc: u32, except: u32) -> Vec<Val> {
        f.contents.borrow().get(loc).iter().copied()
            .filter(|&id| id != except)
            .map(Val::object)
            .collect()
    }

    fn set_move_obstacle(&self, value: Option<Val>) {
        if let Some(old) = self.move_obstacle.replace(value) {
            super::refcount::candidate(old);
        }
    }

    fn take_move_obstacle(&self) -> Option<Val> {
        let value = self.move_obstacle.take();
        if let Some(value) = value {
            super::refcount::candidate(value);
        }
        value
    }

    fn builtin_enter(&self, src: Val, mover: Val, f: &Frame, depth: usize) -> Result<Val, String> {
        let allowed = match object_tag(f, src.data) {
            0x0A => {
                let mut ok = self.truthy(&self.call_hook(src, "Cross", vec![mover], f, depth)?);
                if ok {
                    // Only LEGACY_MOVEMENT_MODE iterates non-pixel turf contents inside Enter.
                    if f.world.movement_mode == 0 {
                        for thing in self.contents_except(f, src.data, mover.data) {
                            if is_pixel_mover(f, thing.data, false) {
                                continue;
                            }
                            if !self.truthy(&self.call_hook(thing, "Cross", vec![mover], f, depth)?) {
                                self.set_move_obstacle(Some(thing));
                                ok = false;
                                break;
                            }
                        }
                    }
                } else {
                    self.set_move_obstacle(Some(src));
                }
                ok
            }
            0x0B => {
                let ok = self.truthy(&self.call_hook(src, "Cross", vec![mover], f, depth)?);
                if !ok {
                    self.set_move_obstacle(Some(src));
                }
                ok
            }
            _ => true,
        };
        Ok(Val::num(f32::from(u8::from(allowed))))
    }

    fn builtin_exit(&self, src: Val, mover: Val, f: &Frame, depth: usize) -> Result<Val, String> {
        let mut ok = true;
        if object_tag(f, src.data) == 0x0A {
            ok = self.truthy(&self.call_hook(src, "Uncross", vec![mover], f, depth)?);
            if ok && f.world.movement_mode == 0 {
                for thing in self.contents_except(f, src.data, mover.data) {
                    if is_pixel_mover(f, thing.data, false) {
                        continue;
                    }
                    if !self.truthy(&self.call_hook(thing, "Uncross", vec![mover], f, depth)?) {
                        ok = false;
                        break;
                    }
                }
            }
        }
        Ok(Val::num(f32::from(u8::from(ok))))
    }

    /// The area a turf sits in, or None for anything that isn't a turf.
    fn area_of_loc(&self, f: &Frame, loc: Option<u32>) -> Option<u32> {
        let loc = loc?;
        (object_tag(f, loc) == 0x0A).then(|| object_loc(f, loc)).flatten()
    }

    fn dir_from_delta(dx: f32, dy: f32) -> f32 {
        let mut dir = 0.0;
        if dx.abs() > 0.41421357 * dy.abs() {
            dir += if dx > 0.0 { 4.0 } else { 8.0 };
        }
        if dy.abs() > 0.41421357 * dx.abs() {
            dir += if dy > 0.0 { 1.0 } else { 2.0 };
        }
        dir
    }

    /// dd.exe's derived `dir` for a Move with a zero/omitted Dir argument.
    fn derived_move_dir(&self, f: &Frame, src: Val, new_loc: Val) -> f32 {
        let old = object_loc(f, src.data);
        let old_turf = old.filter(|&id| object_tag(f, id) == 0x0A);
        let new_turf = (object_tag(f, new_loc.data) == 0x0A).then_some(new_loc.data);
        let (Some(a), Some(b)) = (old_turf, new_turf) else {
            // Either endpoint is not a turf: dd.exe uses SOUTH (2).
            return 2.0;
        };
        let grid = f.world.grid.borrow();
        let (Some(&(ax, ay, az)), Some(&(bx, by, bz))) = (grid.positions.get(&a), grid.positions.get(&b)) else {
            return 2.0;
        };
        if az != bz {
            return if bz > az { 16.0 } else { 32.0 };
        }
        Self::dir_from_delta((bx - ax) as f32, (by - ay) as f32)
    }

    fn write_move_dir(&self, f: &Frame, src_id: u32, dir: f32) {
        if dir == 0.0 {
            return;
        }
        let dir_id = self.alloc_string("dir".to_owned());
        let old = f.objects.borrow().get(src_id as usize).and_then(|slot| object_field(f, slot, dir_id));
        if let Some(slot) = f.objects.borrow_mut().get_mut(src_id as usize) {
            slot.fields.insert(dir_id, Val::num(dir));
        }
        note_dir_write(f, src_id, old, Val::num(dir));
    }

    /// Current `(turf_id, (tx, ty, tz), PixBox)` for a turf or turf-located movable.
    fn atom_turf_box(&self, f: &Frame, id: u32) -> Option<(u32, (i32, i32, i32), PixBox)> {
        let tag = object_tag(f, id);
        let (tw, th) = world_tile_pixels(&f.world);
        match tag {
            0x0A => {
                let coords = f.world.grid.borrow().positions.get(&id).copied()?;
                Some((id, coords, PixBox::new(0.0, 0.0, tw as u16, th as u16)))
            }
            0x08 | 0x09 => {
                let loc = object_loc(f, id).filter(|&l| object_tag(f, l) == 0x0A)?;
                let coords = f.world.grid.borrow().positions.get(&loc).copied()?;
                let (sx, sy, _, bx, by, bw, bh) = movable_geometry(f, id);
                Some((loc, coords, PixBox::new(sx + bx, sy + by, bw, bh)))
            }
            _ => None,
        }
    }

    /// Current overlap/membership relation between movable `src_id` and `entry`
    /// (`maybe_Value_LocRelation_Check`, used to filter Phase 5 hooks after a clipped slide).
    fn atom_relates_to(&self, f: &Frame, src_id: u32, target_tag: u8, target_id: u32) -> bool {
        if src_id == target_id {
            return false;
        }
        let Some((_, (ax, ay, az), a_box)) = self.atom_turf_box(f, src_id) else {
            return false;
        };
        let (tw, th) = world_tile_pixels(&f.world);
        match target_tag {
            0x0A | 0x08 | 0x09 => {
                let Some((_, (bx, by, bz), b_box)) = self.atom_turf_box(f, target_id) else {
                    return false;
                };
                az == bz && boxes_overlap(ax, ay, a_box, bx, by, b_box, tw, th)
            }
            0x0B => {
                let (maxx, maxy, _) = f.world.grid.borrow().dimensions;
                let coords = covered_turf_coords(ax, ay, a_box.x, a_box.y, a_box.w, a_box.h, tw, th, maxx, maxy);
                coords.into_iter().any(|(x, y)| {
                    self.turf_at(x, y, az)
                        .and_then(|t| object_loc(f, t))
                        .is_some_and(|area| area == target_id)
                })
            }
            _ => false,
        }
    }

    /// Populate `touch` with covered turfs, their areas, and their overlapping movables
    /// (both direct `contents` and `overhangs`) for old and/or new bounds.
    #[allow(clippy::too_many_arguments)]
    fn populate_touch_set(
        &self,
        f: &Frame,
        src_id: u32,
        old_turf: Option<(u32, (i32, i32, i32), PixBox)>,
        new_turf: Option<(u32, (i32, i32, i32), PixBox)>,
        touch: &mut TouchSet,
    ) {
        let (tw, th) = world_tile_pixels(&f.world);
        let (maxx, maxy, _) = f.world.grid.borrow().dimensions;
        let legacy_mode = f.world.movement_mode == 0;

        let mut add_box = |turf_info: (u32, (i32, i32, i32), PixBox), side_flag: u16| {
            let (_, (tx, ty, tz), bx) = turf_info;
            let coords = covered_turf_coords(tx, ty, bx.x, bx.y, bx.w, bx.h, tw, th, maxx, maxy);
            for (x, y) in coords {
                let Some(turf) = self.turf_at(x, y, tz) else { continue };
                touch.add(0x0A, turf, side_flag);
                if let Some(area) = object_loc(f, turf).filter(|&a| object_tag(f, a) == 0x0B) {
                    touch.add(0x0B, area, side_flag);
                }
            }
        };

        if let Some(info) = old_turf {
            add_box(info, touch_flags::OLD);
        }
        if let Some(info) = new_turf {
            add_box(info, touch_flags::NEW);
        }

        // Snapshot covered turfs (turfs come first in TouchSet because rank(0x0A) == 1).
        let turfs: Vec<(u32, u16)> = touch
            .entries
            .iter()
            .take_while(|e| e.tag == 0x0A)
            .map(|e| (e.id, e.flags & (touch_flags::OLD | touch_flags::NEW)))
            .collect();

        for (turf, turf_sides) in turfs {
            let candidates: Vec<u32> = {
                let contents = f.contents.borrow();
                let direct = contents.get(turf);
                let over = contents.overhangs_of(turf);
                let mut list = Vec::with_capacity(direct.len() + over.len());
                list.extend_from_slice(direct);
                for &id in over {
                    if !list.contains(&id) {
                        list.push(id);
                    }
                }
                list
            };
            for item in candidates {
                if item == src_id {
                    continue;
                }
                let tag = object_tag(f, item);
                if !matches!(tag, 0x08 | 0x09) {
                    continue;
                }
                if legacy_mode && !is_pixel_mover(f, item, false) {
                    touch.add(tag, item, turf_sides | touch_flags::LEGACY_CONTENT);
                    continue;
                }
                let Some((_, (ix, iy, iz), ibox)) = self.atom_turf_box(f, item) else {
                    continue;
                };
                let mut flags = 0u16;
                if turf_sides & touch_flags::OLD != 0
                    && let Some((_, (ox, oy, oz), obox)) = old_turf
                    && oz == iz
                    && boxes_overlap(ox, oy, obox, ix, iy, ibox, tw, th)
                {
                    flags |= touch_flags::OLD;
                }
                if turf_sides & touch_flags::NEW != 0
                    && let Some((_, (nx, ny, nz), nbox)) = new_turf
                    && nz == iz
                    && boxes_overlap(nx, ny, nbox, ix, iy, ibox, tw, th)
                {
                    flags |= touch_flags::NEW;
                }
                if flags != 0 {
                    touch.add(tag, item, flags);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn builtin_move(
        &self,
        src: Val,
        mut new_loc: Val,
        dir_arg: Val,
        step_x_arg: Val,
        step_y_arg: Val,
        is_substep: bool,
        f: &Frame,
        depth: usize,
    ) -> Result<Val, String> {
        if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
            return Ok(Val::num(0.0));
        }

        let (tw, th) = world_tile_pixels(&f.world);
        let (cur_sx, cur_sy, own_step_size, bx, by, bw, bh) = movable_geometry(f, src.data);
        let mut req_sx = step_x_arg.as_f32();
        let mut req_sy = step_y_arg.as_f32();
        let mut dir = dir_arg.as_f32();
        let mut vector_dest = false;

        // Vector destination: valid only when the mover currently stands on a turf.
        if new_loc.tag == VEC_TAG {
            let Some(cur_turf) = object_loc(f, src.data).filter(|&l| object_tag(f, l) == 0x0A) else {
                return Ok(Val::num(0.0));
            };
            let Some((vx, vy)) = f.vectors.borrow().get(new_loc.data as usize).map(|v| (v.x, v.y)) else {
                return Ok(Val::num(0.0));
            };
            if !vx.is_finite() || !vy.is_finite() {
                return Ok(Val::num(0.0));
            }
            new_loc = Val::object(cur_turf);
            req_sx = cur_sx + vx + req_sx;
            req_sy = cur_sy + vy + req_sy;
            vector_dest = true;
            if dir == 0.0 && (vx != 0.0 || vy != 0.0) {
                dir = Self::dir_from_delta(vx, vy);
            }
        }

        if !req_sx.is_finite() || !req_sy.is_finite() {
            return Ok(Val::num(0.0));
        }

        // An explicit non-zero Dir updates facing even if destination validation fails.
        if dir != 0.0 {
            self.write_move_dir(f, src.data, dir);
        }

        if new_loc.tag != 0x29 || !matches!(object_tag(f, new_loc.data), 0x08..=0x0B) {
            return Ok(Val::num(0.0));
        }

        // Tile-snap mode rounds non-zero requested step offsets away from zero to whole tiles.
        let tile_snap = is_tile_locked(f, src.data);
        if tile_snap {
            req_sx = snap_to_tile_step(req_sx, tw as u16);
            req_sy = snap_to_tile_step(req_sy, th as u16);
        }

        let old = object_loc(f, src.data);
        let old_is_turf = old.is_some_and(|id| object_tag(f, id) == 0x0A);
        let new_is_turf = object_tag(f, new_loc.data) == 0x0A;

        // Normalize target bounding-box origin (step + bound) across tile boundaries.
        let old_box = PixBox::new(cur_sx + bx, cur_sy + by, bw, bh);
        let mut target_box_x = req_sx + bx;
        let mut target_box_y = req_sy + by;
        let mut new_turf_coords: Option<(i32, i32, i32)> = None;
        if new_is_turf {
            let (maxx, maxy, _) = f.world.grid.borrow().dimensions;
            if let Some((ntx, nty, ntz)) = f.world.grid.borrow().positions.get(&new_loc.data).copied() {
                let (norm_tx, norm_ty, norm_px, norm_py) = normalize_pixel_offset(
                    ntx, nty, target_box_x, target_box_y, tw, th, maxx, maxy,
                );
                if let Some(norm_turf) = self.turf_at(norm_tx, norm_ty, ntz) {
                    new_loc = Val::object(norm_turf);
                }
                target_box_x = norm_px;
                target_box_y = norm_py;
                new_turf_coords = Some((norm_tx, norm_ty, ntz));
            }
        }

        let old_turf_coords = old
            .filter(|_| old_is_turf)
            .and_then(|id| f.world.grid.borrow().positions.get(&id).copied());

        // Compute pixel displacement and slide vs jump classification on same-z turf moves.
        let eff_step_size = if own_step_size == 0.0 { tw as f32 } else { own_step_size };
        let (dx, dy, is_slide) = match (old_turf_coords, new_turf_coords) {
            (Some((ox, oy, oz)), Some((nx, ny, nz))) if oz == nz => {
                let dx = (nx - ox) as f32 * tw as f32 + target_box_x - old_box.x;
                let dy = (ny - oy) as f32 * th as f32 + target_box_y - old_box.y;
                let max_x = eff_step_size.max(tw as f32) + EPS;
                let max_y = eff_step_size.max(th as f32) + EPS;
                (dx, dy, dx.abs() <= max_x && dy.abs() <= max_y)
            }
            _ => (0.0, 0.0, false),
        };

        // Derive dir when omitted (after vector/pixel normalization).
        if dir == 0.0 {
            let derived = if old_is_turf && new_is_turf && (dx != 0.0 || dy != 0.0) {
                Self::dir_from_delta(dx, dy)
            } else {
                self.derived_move_dir(f, src, new_loc)
            };
            if derived != 0.0 {
                dir = derived;
                self.write_move_dir(f, src.data, dir);
            }
        }

        // Same location with zero pixel change: no-op returning 1 at top level.
        if old == Some(new_loc.data)
            && (!new_is_turf || (dx.abs() < EPS && dy.abs() < EPS && !vector_dest)
                || (dx == 0.0 && dy == 0.0))
        {
            return Ok(Val::num(if is_substep { 0.0 } else { 1.0 }));
        }

        // Subdivide long slides that exceed min(bound, icon) on either axis.
        if !is_substep && is_slide {
            let lim_x = i32::from(bw).min(tw).max(1) as f32;
            let lim_y = i32::from(bh).min(th).max(1) as f32;
            if dx.abs() > lim_x || dy.abs() > lim_y {
                let x_dom = dy.abs() <= dx.abs();
                let slope = if x_dom {
                    if dx != 0.0 { f64::from(dy) / f64::from(dx) } else { 0.0 }
                } else {
                    f64::from(dx) / f64::from(dy)
                };
                let mut rem_dx = dx;
                let mut rem_dy = dy;
                let mut carry_x = 0.0f64;
                let mut carry_y = 0.0f64;
                let mut total_moved = 0.0f32;
                for _ in 0..512 {
                    if rem_dx.abs() < EPS && rem_dy.abs() < EPS {
                        break;
                    }
                    let (sx, sy) = if !tile_snap {
                        if rem_dx.abs() <= lim_x && rem_dy.abs() <= lim_y {
                            (rem_dx, rem_dy)
                        } else {
                            let mut scale = 1.0f64;
                            if rem_dx != 0.0 {
                                scale = scale.min(f64::from(lim_x) / f64::from(rem_dx).abs());
                            }
                            if rem_dy != 0.0 {
                                scale = scale.min(f64::from(lim_y) / f64::from(rem_dy).abs());
                            }
                            let (step_x64, step_y64) = if x_dom {
                                (f64::from(rem_dx) * scale, f64::from(rem_dx) * scale * slope)
                            } else {
                                (f64::from(rem_dy) * scale * slope, f64::from(rem_dy) * scale)
                            };
                            let sx = (step_x64 + carry_x) as f32;
                            let sy = (step_y64 + carry_y) as f32;
                            carry_x = (step_x64 + carry_x) - f64::from(sx);
                            carry_y = (step_y64 + carry_y) - f64::from(sy);
                            if carry_x.abs() < f64::from(EPS) { carry_x = 0.0; }
                            if carry_y.abs() < f64::from(EPS) { carry_y = 0.0; }
                            (sx, sy)
                        }
                    } else {
                        let sx = if rem_dx.abs() <= rem_dy.abs() * 0.5 {
                            0.0
                        } else if rem_dx > 0.0 {
                            lim_x
                        } else {
                            -lim_x
                        };
                        let sy = if rem_dy.abs() <= rem_dx.abs() * 0.5 {
                            0.0
                        } else if rem_dy > 0.0 {
                            lim_y
                        } else {
                            -lim_y
                        };
                        if rem_dx.abs() < sx.abs() { rem_dx = sx; }
                        if rem_dy.abs() < sy.abs() { rem_dy = sy; }
                        (sx, sy)
                    };
                    let slice_major = sx.abs().max(sy.abs());
                    rem_dx -= sx;
                    rem_dy -= sy;
                    let sub_sx = (target_box_x - bx) - rem_dx;
                    let sub_sy = (target_box_y - by) - rem_dy;
                    let moved = self
                        .builtin_move(src, new_loc, Val::num(dir), Val::num(sub_sx), Val::num(sub_sy), true, f, depth)?
                        .as_f32();
                    total_moved += moved;
                    if moved <= slice_major - EPS {
                        break;
                    }
                    if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                        break;
                    }
                }
                return Ok(Val::num(snap_near_int(total_moved)));
            }
        }

        // Fast tile path: LEGACY_MOVEMENT_MODE non-pixel movers with zero step offsets
        // and no overhanging movables on either turf.
        let use_bounds_path = f.world.movement_mode != 0
            || is_pixel_mover(f, src.data, false)
            || req_sx != 0.0
            || req_sy != 0.0
            || vector_dest
            || (old_is_turf && old.is_some_and(|t| f.contents.borrow().has_overhangs(t)))
            || (new_is_turf && f.contents.borrow().has_overhangs(new_loc.data));

        if !use_bounds_path {
            return self.builtin_move_tile(src, old, new_loc, f, depth);
        }

        self.builtin_move_bounds(
            src,
            old,
            old_turf_coords,
            old_box,
            new_loc,
            new_turf_coords,
            target_box_x,
            target_box_y,
            bx,
            by,
            dx,
            dy,
            is_slide,
            tile_snap,
            is_substep,
            f,
            depth,
        )
    }

    /// Original single-tile movement path (`LEGACY_MOVEMENT_MODE`, no pixel offsets/overhangs).
    fn builtin_move_tile(
        &self,
        src: Val,
        old: Option<u32>,
        new_loc: Val,
        f: &Frame,
        depth: usize,
    ) -> Result<Val, String> {
        let old_val = old.map_or_else(Val::null, Val::object);
        let old_area = self.area_of_loc(f, old);
        let new_area = self.area_of_loc(f, Some(new_loc.data));
        let area_changes = old_area != new_area;

        if let Some(o) = old {
            if !self.truthy(&self.call_hook(Val::object(o), "Exit", vec![src, new_loc], f, depth)?) {
                return Ok(Val::num(0.0));
            }
            if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                return Ok(Val::num(0.0));
            }
        }
        if area_changes && let Some(a) = old_area {
            if !self.truthy(&self.call_hook(Val::object(a), "Exit", vec![src, new_loc], f, depth)?) {
                return Ok(Val::num(0.0));
            }
            if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                return Ok(Val::num(0.0));
            }
        }
        self.set_move_obstacle(None);
        let mut entered = self.truthy(&self.call_hook(new_loc, "Enter", vec![src, old_val], f, depth)?);
        let mut obstacle = (!entered).then(|| self.take_move_obstacle().unwrap_or(new_loc));
        if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
            return Ok(Val::num(0.0));
        }
        if area_changes && let Some(a) = new_area {
            self.set_move_obstacle(None);
            let area = Val::object(a);
            if !self.truthy(&self.call_hook(area, "Enter", vec![src, old_val], f, depth)?) {
                entered = false;
                obstacle.get_or_insert_with(|| self.take_move_obstacle().unwrap_or(area));
            }
            if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                return Ok(Val::num(0.0));
            }
        }
        if !entered {
            if let Some(obstacle) = obstacle {
                self.call_hook(src, "Bump", vec![obstacle], f, depth)?;
            }
            return Ok(Val::num(0.0));
        }

        let slide = match (old, old.map(|o| object_tag(f, o)), object_tag(f, new_loc.data)) {
            (Some(o), Some(0x0A), 0x0A) => {
                let grid = f.world.grid.borrow();
                match (grid.positions.get(&o), grid.positions.get(&new_loc.data)) {
                    (Some(&(ax, ay, az)), Some(&(bx, by, bz))) =>
                        az == bz && (ax - bx).abs() <= 1 && (ay - by).abs() <= 1,
                    _ => false,
                }
            }
            _ => false,
        };

        if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
            return Ok(Val::num(0.0));
        }
        set_loc(f, src.data, new_loc);

        if let Some(o) = old {
            let o = Val::object(o);
            self.call_hook(o, "Exited", vec![src, new_loc], f, depth)?;
            if object_tag(f, o.data) == 0x0A {
                for thing in self.contents_except(f, o.data, src.data) {
                    self.call_hook(thing, "Uncrossed", vec![src], f, depth)?;
                }
            }
        }
        if area_changes && let Some(a) = old_area {
            self.call_hook(Val::object(a), "Exited", vec![src, new_loc], f, depth)?;
        }
        self.call_hook(new_loc, "Entered", vec![src, old_val], f, depth)?;
        if object_tag(f, new_loc.data) == 0x0A {
            for thing in self.contents_except(f, new_loc.data, src.data) {
                self.call_hook(thing, "Crossed", vec![src, old_val], f, depth)?;
            }
        }
        if area_changes && let Some(a) = new_area {
            self.call_hook(Val::object(a), "Entered", vec![src, old_val], f, depth)?;
        }
        Ok(Val::num(if slide { f32::from(self.world.tile_w) } else { 1.0 }))
    }

    /// Full pixel/bounds movement path (Phases 1-5 with sorted `TouchSet`, swept
    /// collision + map-edge clipping, `Bump`, and `Exited`/`Uncrossed`/`Entered`/`Crossed`).
    #[allow(clippy::too_many_arguments)]
    fn builtin_move_bounds(
        &self,
        src: Val,
        old: Option<u32>,
        old_turf_coords: Option<(i32, i32, i32)>,
        old_box: PixBox,
        mut new_loc: Val,
        new_turf_coords: Option<(i32, i32, i32)>,
        mut target_box_x: f32,
        mut target_box_y: f32,
        bx: f32,
        by: f32,
        dx: f32,
        dy: f32,
        is_slide: bool,
        tile_snap: bool,
        is_substep: bool,
        f: &Frame,
        depth: usize,
    ) -> Result<Val, String> {
        let (tw, th) = world_tile_pixels(&f.world);
        let old_val = old.map_or_else(Val::null, Val::object);
        let old_is_turf = old_turf_coords.is_some();
        let new_is_turf = new_turf_coords.is_some();
        let old_area = self.area_of_loc(f, old);
        let new_area = self.area_of_loc(f, Some(new_loc.data));
        let new_box = PixBox::new(target_box_x, target_box_y, old_box.w, old_box.h);

        // Phase 1: Build sorted touch set across old and new covered turfs, areas, and movables.
        let mut touch = TouchSet::default();
        self.populate_touch_set(
            f,
            src.data,
            old.zip(old_turf_coords).map(|(t, c)| (t, c, old_box)),
            new_turf_coords.map(|c| (new_loc.data, c, new_box)),
            &mut touch,
        );

        // Phase 2: Exit / Uncross on left atoms.
        if old_is_turf {
            'exit_phase: loop {
                touch.clear_dirty();
                let mut idx = 0usize;
                while idx < touch.entries.len() {
                    let entry = touch.entries[idx];
                    idx += 1;
                    if entry.flags & (touch_flags::NEW | touch_flags::LEGACY_CONTENT) != 0 {
                        continue;
                    }
                    let allowed = match entry.tag {
                        0x0A => {
                            if entry.flags & touch_flags::EXIT_DONE != 0 {
                                continue;
                            }
                            touch.entries[idx - 1].flags |= touch_flags::EXIT_DONE;
                            self.truthy(&self.call_hook(entry.val(), "Exit", vec![src, new_loc], f, depth)?)
                        }
                        0x0B => {
                            if entry.flags & touch_flags::EXIT_DONE != 0 || Some(entry.id) == new_area {
                                continue;
                            }
                            touch.entries[idx - 1].flags |= touch_flags::EXIT_DONE;
                            self.truthy(&self.call_hook(entry.val(), "Exit", vec![src, new_loc], f, depth)?)
                        }
                        0x08 | 0x09 => {
                            if entry.flags & touch_flags::UNCROSS_DONE != 0 {
                                continue;
                            }
                            touch.entries[idx - 1].flags |= touch_flags::UNCROSS_DONE;
                            self.truthy(&self.call_hook(entry.val(), "Uncross", vec![src], f, depth)?)
                        }
                        _ => true,
                    };
                    if !allowed || !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                        return Ok(Val::num(0.0));
                    }
                    if touch.dirty {
                        continue 'exit_phase;
                    }
                }
                break;
            }
        } else if let Some(container) = old {
            if !self.truthy(&self.call_hook(Val::object(container), "Exit", vec![src, new_loc], f, depth)?) {
                return Ok(Val::num(0.0));
            }
            if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                return Ok(Val::num(0.0));
            }
        }

        // Phase 3: Map-edge clipping (for slides) + Enter / Cross on newly touched atoms.
        let mut slide_dx = dx;
        let mut slide_dy = dy;
        let mut blocked = false;
        let mut bumps = BumpSet::default();

        if new_is_turf {
            // Clip slides against map edges (1..=maxx, 1..=maxy).
            if is_slide && let Some((ox, oy, _)) = old_turf_coords {
                let (maxx, maxy, _) = f.world.grid.borrow().dimensions;
                let bw = old_box.w;
                let bh = old_box.h;
                if dx != 0.0 {
                    let (edge_tx, edge_x) = if dx > 0.0 { (maxx, tw as f32) } else { (1, -(f32::from(bw))) };
                    let edge_box = PixBox::new(edge_x, -(f32::from(bh)), bw, (maxy * th) as u16 + bh.saturating_mul(2));
                    if sweep_clip(ox, oy, old_box, edge_tx, 1, edge_box, tw, th, dx, dy, &mut slide_dx, &mut slide_dy) != SweepHit::None {
                        blocked = true;
                    }
                }
                if dy != 0.0 {
                    let (edge_ty, edge_y) = if dy > 0.0 { (maxy, th as f32) } else { (1, -(f32::from(bh))) };
                    let edge_box = PixBox::new(-(f32::from(bw)), edge_y, (maxx * tw) as u16 + bw.saturating_mul(2), bh);
                    if sweep_clip(ox, oy, old_box, 1, edge_ty, edge_box, tw, th, dx, dy, &mut slide_dx, &mut slide_dy) != SweepHit::None {
                        blocked = true;
                    }
                }
            }

            'enter_phase: loop {
                touch.clear_dirty();
                let mut idx = 0usize;
                while idx < touch.entries.len() {
                    let entry = touch.entries[idx];
                    idx += 1;
                    if entry.flags & (touch_flags::OLD | touch_flags::LEGACY_CONTENT) != 0 {
                        continue;
                    }
                    match entry.tag {
                        0x0A => {
                            if entry.flags & touch_flags::ENTER_DONE != 0 {
                                continue;
                            }
                            touch.entries[idx - 1].flags |= touch_flags::ENTER_DONE;
                            self.set_move_obstacle(None);
                            let ok = self.truthy(&self.call_hook(entry.val(), "Enter", vec![src, old_val], f, depth)?);
                            if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                                return Ok(Val::num(0.0));
                            }
                            if !ok {
                                let obs = if f.world.movement_mode == 0 {
                                    self.take_move_obstacle().unwrap_or_else(|| entry.val())
                                } else {
                                    entry.val()
                                };
                                if is_slide && let Some((ox, oy, _)) = old_turf_coords
                                    && let Some((_, (tx, ty, _), tbox)) = self.atom_turf_box(f, entry.id)
                                {
                                    let hit = sweep_clip(ox, oy, old_box, tx, ty, tbox, tw, th, dx, dy, &mut slide_dx, &mut slide_dy);
                                    if hit != SweepHit::None {
                                        if hit == SweepHit::Penetrate {
                                            blocked = true;
                                        }
                                        bumps.insert(object_tag(f, obs.data), obs.data);
                                    }
                                } else {
                                    blocked = true;
                                    bumps.insert(object_tag(f, obs.data), obs.data);
                                }
                            }
                        }
                        0x0B => {
                            if entry.flags & touch_flags::ENTER_DONE != 0 || Some(entry.id) == old_area {
                                continue;
                            }
                            touch.entries[idx - 1].flags |= touch_flags::ENTER_DONE;
                            self.set_move_obstacle(None);
                            let ok = self.truthy(&self.call_hook(entry.val(), "Enter", vec![src, old_val], f, depth)?);
                            if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                                return Ok(Val::num(0.0));
                            }
                            if !ok {
                                blocked = true;
                                slide_dx = 0.0;
                                slide_dy = 0.0;
                                bumps.insert(0x0B, entry.id);
                            }
                        }
                        0x08 | 0x09 => {
                            if entry.flags & touch_flags::CROSS_DONE != 0 {
                                continue;
                            }
                            touch.entries[idx - 1].flags |= touch_flags::CROSS_DONE;
                            let ok = self.truthy(&self.call_hook(entry.val(), "Cross", vec![src], f, depth)?);
                            if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                                return Ok(Val::num(0.0));
                            }
                            if !ok {
                                if is_slide && let Some((ox, oy, _)) = old_turf_coords
                                    && let Some((_, (ix, iy, _), ibox)) = self.atom_turf_box(f, entry.id)
                                {
                                    let hit = sweep_clip(ox, oy, old_box, ix, iy, ibox, tw, th, dx, dy, &mut slide_dx, &mut slide_dy);
                                    if hit != SweepHit::None {
                                        if hit == SweepHit::Penetrate {
                                            blocked = true;
                                        }
                                        bumps.insert(entry.tag, entry.id);
                                    }
                                } else {
                                    blocked = true;
                                    bumps.insert(entry.tag, entry.id);
                                }
                            }
                        }
                        _ => {}
                    }
                    if touch.dirty {
                        continue 'enter_phase;
                    }
                }
                break;
            }
        } else {
            // Entering a non-turf container.
            self.set_move_obstacle(None);
            let ok = self.truthy(&self.call_hook(new_loc, "Enter", vec![src, old_val], f, depth)?);
            if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                return Ok(Val::num(0.0));
            }
            if !ok {
                let obs = self.take_move_obstacle().unwrap_or(new_loc);
                self.call_hook(src, "Bump", vec![obs], f, depth)?;
                return Ok(Val::num(0.0));
            }
        }

        // Phase 4: Apply position (full or clipped slide) and dispatch Bump().
        let mut pixels_moved = 0.0f32;
        let did_move: bool;

        if !blocked && bumps.is_empty() {
            if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                return Ok(Val::num(0.0));
            }
            set_loc(f, src.data, new_loc);
            if new_is_turf {
                set_step_offset(f, src.data, target_box_x - bx, target_box_y - by);
            } else {
                set_step_offset(f, src.data, 0.0, 0.0);
            }
            did_move = true;
            pixels_moved = if is_slide {
                let dist = dx.abs().max(dy.abs());
                if dist == 0.0 && !is_substep { 1.0 } else { snap_near_int(dist) }
            } else {
                1.0
            };
        } else if is_slide {
            if tile_snap {
                let trunc_tile = |v: f32, tile: i32| -> f32 {
                    let r = (v + 0.5).floor() as i32;
                    if r == 0 || tile == 0 { 0.0 } else { ((r / tile) * tile) as f32 }
                };
                slide_dx = trunc_tile(slide_dx, tw);
                slide_dy = trunc_tile(slide_dy, th);
            }
            if slide_dx.abs() >= EPS || slide_dy.abs() >= EPS {
                let final_bx = snap_near_int(target_box_x - dx + slide_dx);
                let final_by = snap_near_int(target_box_y - dy + slide_dy);
                let (maxx, maxy, _) = f.world.grid.borrow().dimensions;
                if let Some((ntx, nty, ntz)) = new_turf_coords {
                    let (ftx, fty, fpx, fpy) = normalize_pixel_offset(
                        ntx, nty, final_bx, final_by, tw, th, maxx, maxy,
                    );
                    if let Some(final_turf) = self.turf_at(ftx, fty, ntz) {
                        new_loc = Val::object(final_turf);
                    }
                    target_box_x = fpx;
                    target_box_y = fpy;
                }
                if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                    return Ok(Val::num(0.0));
                }
                set_loc(f, src.data, new_loc);
                set_step_offset(f, src.data, target_box_x - bx, target_box_y - by);
                pixels_moved = snap_near_int(slide_dx.abs().max(slide_dy.abs()));
                did_move = true;
            } else {
                did_move = false;
            }
            for obs_id in bumps.drain_reverse() {
                if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                    return Ok(Val::num(0.0));
                }
                self.call_hook(src, "Bump", vec![Val::object(obs_id)], f, depth)?;
            }
        } else {
            for obs_id in bumps.drain_reverse() {
                if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                    return Ok(Val::num(0.0));
                }
                self.call_hook(src, "Bump", vec![Val::object(obs_id)], f, depth)?;
            }
            return Ok(Val::num(0.0));
        }

        if !did_move || !matches!(object_tag(f, src.data), 0x08 | 0x09) {
            return Ok(Val::num(pixels_moved));
        }

        // Phase 5: Exited / Uncrossed on departed atoms, then Entered / Crossed on newly overlapped atoms.
        let final_area = self.area_of_loc(f, Some(new_loc.data));
        if old_is_turf {
            'exited_phase: loop {
                touch.clear_dirty();
                let mut idx = 0usize;
                while idx < touch.entries.len() {
                    let entry = touch.entries[idx];
                    idx += 1;
                    if entry.flags & touch_flags::NEW != 0 {
                        continue;
                    }
                    match entry.tag {
                        0x0A => {
                            if entry.flags & touch_flags::EXITED_DONE != 0 {
                                continue;
                            }
                            touch.entries[idx - 1].flags |= touch_flags::EXITED_DONE;
                            if blocked && self.atom_relates_to(f, src.data, entry.tag, entry.id) {
                                continue;
                            }
                            self.call_hook(entry.val(), "Exited", vec![src, new_loc], f, depth)?;
                        }
                        0x08 | 0x09 => {
                            if entry.flags & touch_flags::UNCROSSED_DONE != 0 {
                                continue;
                            }
                            touch.entries[idx - 1].flags |= touch_flags::UNCROSSED_DONE;
                            if blocked && self.atom_relates_to(f, src.data, entry.tag, entry.id) {
                                continue;
                            }
                            self.call_hook(entry.val(), "Uncrossed", vec![src], f, depth)?;
                        }
                        0x0B => {
                            if entry.flags & touch_flags::EXITED_DONE != 0 || Some(entry.id) == final_area {
                                continue;
                            }
                            touch.entries[idx - 1].flags |= touch_flags::EXITED_DONE;
                            if blocked && self.atom_relates_to(f, src.data, entry.tag, entry.id) {
                                continue;
                            }
                            self.call_hook(entry.val(), "Exited", vec![src, new_loc], f, depth)?;
                        }
                        _ => {}
                    }
                    if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                        return Ok(Val::num(pixels_moved));
                    }
                    if touch.dirty {
                        continue 'exited_phase;
                    }
                }
                break;
            }
        } else if let Some(container) = old {
            self.call_hook(Val::object(container), "Exited", vec![src, new_loc], f, depth)?;
            if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                return Ok(Val::num(pixels_moved));
            }
        }

        if new_is_turf {
            'entered_phase: loop {
                touch.clear_dirty();
                let mut idx = 0usize;
                while idx < touch.entries.len() {
                    let entry = touch.entries[idx];
                    idx += 1;
                    if entry.flags & touch_flags::OLD != 0 {
                        continue;
                    }
                    match entry.tag {
                        0x0A => {
                            if entry.flags & touch_flags::ENTERED_DONE != 0 {
                                continue;
                            }
                            touch.entries[idx - 1].flags |= touch_flags::ENTERED_DONE;
                            if blocked && !self.atom_relates_to(f, src.data, entry.tag, entry.id) {
                                continue;
                            }
                            self.call_hook(entry.val(), "Entered", vec![src, old_val], f, depth)?;
                        }
                        0x08 | 0x09 => {
                            if entry.flags & touch_flags::CROSSED_DONE != 0 {
                                continue;
                            }
                            touch.entries[idx - 1].flags |= touch_flags::CROSSED_DONE;
                            if blocked && !self.atom_relates_to(f, src.data, entry.tag, entry.id) {
                                continue;
                            }
                            self.call_hook(entry.val(), "Crossed", vec![src, old_val], f, depth)?;
                        }
                        0x0B => {
                            if entry.flags & touch_flags::ENTERED_DONE != 0 || Some(entry.id) == old_area {
                                continue;
                            }
                            touch.entries[idx - 1].flags |= touch_flags::ENTERED_DONE;
                            if blocked && !self.atom_relates_to(f, src.data, entry.tag, entry.id) {
                                continue;
                            }
                            self.call_hook(entry.val(), "Entered", vec![src, old_val], f, depth)?;
                        }
                        _ => {}
                    }
                    if !matches!(object_tag(f, src.data), 0x08 | 0x09) {
                        return Ok(Val::num(pixels_moved));
                    }
                    if touch.dirty {
                        continue 'entered_phase;
                    }
                }
                break;
            }
        } else {
            self.call_hook(new_loc, "Entered", vec![src, old_val], f, depth)?;
        }

        Ok(Val::num(pixels_moved))
    }
}
