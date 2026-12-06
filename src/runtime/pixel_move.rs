//! Clean-room pixel movement geometry, swept collision clipping, tile-boundary
//! normalization, turf coverage, and sorted move touch sets (BYOND 516.1667).

use super::state::Val;

/// BYOND's pixel geometry tolerance: 1/1024 pixel.
pub(crate) const EPS: f32 = 1.0 / 1024.0;

/// `appearance_flags` bit 11 (`TILE_MOVER`): locks the atom to tile movement.
pub(crate) const TILE_MOVER_FLAG: u32 = 0x800;

/// Pixel-space axis-aligned bounding box relative to an atom's turf origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PixBox {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: u16,
    pub(crate) h: u16,
}

impl PixBox {
    pub(crate) fn new(x: f32, y: f32, w: u16, h: u16) -> Self {
        Self { x, y, w, h }
    }
}

/// Result of a swept AABB test against an obstacle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SweepHit {
    /// No overlap at the full endpoint or the currently retained endpoint.
    None,
    /// Retained endpoint touches the obstacle boundary within `EPS`; displacement unchanged.
    Touch,
    /// Retained endpoint penetrates the obstacle; displacement was clipped to contact.
    Penetrate,
}

/// Snap a float to the nearest integer when strictly within `1/1024` of one.
pub(crate) fn snap_near_int(x: f32) -> f32 {
    if !x.is_finite() {
        return x;
    }
    let fl = x.floor();
    let frac = x - fl;
    if frac < EPS {
        fl
    } else if frac > 1.0 - EPS {
        fl + 1.0
    } else {
        x
    }
}

/// Round a nonzero pixel offset away from zero to a whole tile dimension (tile-snap mode).
pub(crate) fn snap_to_tile_step(offset: f32, tile: u16) -> f32 {
    if offset == 0.0 || tile == 0 {
        return offset;
    }
    let t = f32::from(tile);
    let tiles = if offset >= 0.0 {
        (f64::from(offset) / f64::from(t)).ceil()
    } else {
        (f64::from(offset) / f64::from(t)).floor()
    };
    (tiles as f32) * t
}

/// Normalize a bounding-box origin `(px, py)` relative to 1-based tile `(tx, ty)`
/// into `[0, tw) x [0, th)` by shifting whole tiles into `(tx, ty)` (clamped to
/// `1..=maxx`, `1..=maxy`). Any offset that cannot be absorbed at a map edge
/// stays in `(px, py)` so edge clipping can handle it.
pub(crate) fn normalize_pixel_offset(
    tx: i32,
    ty: i32,
    px: f32,
    py: f32,
    tw: i32,
    th: i32,
    maxx: i32,
    maxy: i32,
) -> (i32, i32, f32, f32) {
    if tw <= 0 || th <= 0 || maxx <= 0 || maxy <= 0 {
        return (tx, ty, px, py);
    }
    let sx = (px + EPS).floor() as i32;
    let sy = (py + EPS).floor() as i32;
    if (0..tw).contains(&sx) && (0..th).contains(&sy) {
        return (tx, ty, px, py);
    }
    let req_dx = sx.div_euclid(tw);
    let req_dy = sy.div_euclid(th);
    let new_tx = (tx + req_dx).clamp(1, maxx);
    let new_ty = (ty + req_dy).clamp(1, maxy);
    let actual_dx = new_tx - tx;
    let actual_dy = new_ty - ty;
    (
        new_tx,
        new_ty,
        px - (actual_dx * tw) as f32,
        py - (actual_dy * th) as f32,
    )
}

/// Enumerate 1-based `(x, y)` coordinates of every map tile whose rectangle has
/// positive overlap with `box` positioned on 1-based turf `(tx, ty)`.
/// Enumerated in increasing `y`, then increasing `x`.
pub(crate) fn covered_turf_coords(
    tx: i32,
    ty: i32,
    box_x: f32,
    box_y: f32,
    bw: u16,
    bh: u16,
    tw: i32,
    th: i32,
    maxx: i32,
    maxy: i32,
) -> Vec<(i32, i32)> {
    if bw == 0 || bh == 0 || tw <= 0 || th <= 0 || maxx <= 0 || maxy <= 0 {
        return Vec::new();
    }
    let bx = snap_near_int(box_x);
    let by = snap_near_int(box_y);
    let tw_f = tw as f32;
    let th_f = th as f32;
    let x0 = (tx - 1) as f32 * tw_f + bx;
    let y0 = (ty - 1) as f32 * th_f + by;
    let x1 = x0 + f32::from(bw);
    let y1 = y0 + f32::from(bh);
    let min_tx = ((x0 / tw_f).floor() as i32 + 1).max(1);
    let max_tx = (((x1 - EPS) / tw_f).floor() as i32 + 1).min(maxx);
    let min_ty = ((y0 / th_f).floor() as i32 + 1).max(1);
    let max_ty = (((y1 - EPS) / th_f).floor() as i32 + 1).min(maxy);
    if min_tx > max_tx || min_ty > max_ty {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(((max_tx - min_tx + 1) * (max_ty - min_ty + 1)) as usize);
    for y in min_ty..=max_ty {
        for x in min_tx..=max_tx {
            out.push((x, y));
        }
    }
    out
}

/// Pixel-box overlap test on the same z-level with `1/1024` pixel tolerance.
pub(crate) fn boxes_overlap(
    a_tx: i32,
    a_ty: i32,
    a: PixBox,
    b_tx: i32,
    b_ty: i32,
    b: PixBox,
    tw: i32,
    th: i32,
) -> bool {
    let dx = (b_tx - a_tx) as f32 * tw as f32 + b.x - a.x;
    if dx >= f32::from(a.w) - EPS || -dx >= f32::from(b.w) - EPS {
        return false;
    }
    let dy = (b_ty - a_ty) as f32 * th as f32 + b.y - a.y;
    dy < f32::from(a.h) - EPS && -dy < f32::from(b.h) - EPS
}

/// Swept pixel-box collision test of mover `a` moving by `(full_dx, full_dy)` against
/// obstacle `b`, clipping the currently retained displacement `(step_dx, step_dy)` along
/// the requested direction when penetration occurs.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sweep_clip(
    a_tx: i32,
    a_ty: i32,
    a: PixBox,
    b_tx: i32,
    b_ty: i32,
    b: PixBox,
    tw: i32,
    th: i32,
    full_dx: f32,
    full_dy: f32,
    step_dx: &mut f32,
    step_dy: &mut f32,
) -> SweepHit {
    let rel_x = (b_tx - a_tx) as f32 * tw as f32 + (b.x - a.x);
    let x_lo = rel_x - f32::from(a.w);
    let x_hi = rel_x + f32::from(b.w);
    if full_dx + EPS <= x_lo || x_hi <= full_dx - EPS {
        return SweepHit::None;
    }
    let rel_y = (b_ty - a_ty) as f32 * th as f32 + (b.y - a.y);
    let y_lo = rel_y - f32::from(a.h);
    let y_hi = rel_y + f32::from(b.h);
    if full_dy + EPS <= y_lo || y_hi <= full_dy - EPS {
        return SweepHit::None;
    }

    // Both the full requested endpoint and the currently retained endpoint must reach B.
    let sx = *step_dx;
    let sy = *step_dy;
    if sx + EPS < x_lo || x_hi < sx - EPS || sy + EPS < y_lo || y_hi < sy - EPS {
        return SweepHit::None;
    }

    // Contact within EPS on any face does not shorten the move.
    if sx - EPS < x_lo || x_hi < sx + EPS || sy - EPS < y_lo || y_hi < sy + EPS {
        return SweepHit::Touch;
    }

    // Penetration: choose the hit axis/axes by comparing time-to-contact along x and y.
    let gap_x = if x_lo < 0.0 {
        if x_hi > 0.0 { 0.0 } else { -x_hi }
    } else {
        x_lo
    };
    let gap_y = if y_lo < 0.0 {
        if y_hi > 0.0 { 0.0 } else { -y_hi }
    } else {
        y_lo
    };

    let (hit_x, hit_y) = if full_dy == 0.0 {
        (true, false)
    } else if full_dx == 0.0 {
        (false, true)
    } else {
        let ex = if gap_x == 0.0 {
            0.0
        } else if full_dx > 0.0 {
            x_lo
        } else {
            -x_hi
        };
        let ey = if gap_y == 0.0 {
            0.0
        } else if full_dy > 0.0 {
            y_lo
        } else {
            -y_hi
        };
        let cmp = full_dy.abs() * ex - full_dx.abs() * ey;
        (cmp >= 0.0, cmp <= 0.0)
    };

    let mut t = 1.0f64;
    if sx != full_dx && full_dx != 0.0 {
        t = f64::from(sx / full_dx);
    }
    if sy != full_dy && full_dy != 0.0 {
        t = t.min(f64::from(sy / full_dy));
    }
    if hit_x && full_dx != 0.0 {
        let edge = if full_dx > 0.0 { x_lo } else { x_hi };
        t = t.min(f64::from(edge) / f64::from(full_dx));
    }
    if hit_y && full_dy != 0.0 {
        let edge = if full_dy > 0.0 { y_lo } else { y_hi };
        t = t.min(f64::from(edge) / f64::from(full_dy));
    }
    let t = t.max(0.0) as f32;
    *step_dx = t * full_dx;
    *step_dy = t * full_dy;
    SweepHit::Penetrate
}

/// Membership and per-phase completion bits for [`TouchEntry`].
pub(crate) mod touch_flags {
    pub(crate) const OLD: u16 = 0x0001;
    pub(crate) const NEW: u16 = 0x0002;
    pub(crate) const LEGACY_CONTENT: u16 = 0x0008;
    pub(crate) const ENTER_DONE: u16 = 0x0010;
    pub(crate) const EXIT_DONE: u16 = 0x0020;
    pub(crate) const CROSS_DONE: u16 = 0x0040;
    pub(crate) const UNCROSS_DONE: u16 = 0x0080;
    pub(crate) const ENTERED_DONE: u16 = 0x0100;
    pub(crate) const EXITED_DONE: u16 = 0x0200;
    pub(crate) const CROSSED_DONE: u16 = 0x0400;
    pub(crate) const UNCROSSED_DONE: u16 = 0x0800;
}

/// BYOND value sort rank for atoms in `Move`'s touch set:
/// turf (1) < obj (2) < mob (3) < area (4).
pub(crate) fn atom_sort_rank(atom_tag: u8) -> u8 {
    match atom_tag {
        0x0A => 1, // turf
        0x09 => 2, // obj
        0x08 => 3, // mob
        0x0B => 4, // area
        _ => 5,
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TouchEntry {
    pub(crate) rank: u8,
    pub(crate) tag: u8,
    pub(crate) id: u32,
    pub(crate) flags: u16,
}

impl TouchEntry {
    pub(crate) fn val(self) -> Val {
        Val::object(self.id)
    }

    fn key(self) -> (u8, u32) {
        (self.rank, self.id)
    }
}

/// Sorted unique atom set for a single bounds-based `Move()`.
/// Inserting a new entry marks the set dirty so active hook phases restart
/// while preserving per-entry completion flags.
#[derive(Default)]
pub(crate) struct TouchSet {
    pub(crate) entries: Vec<TouchEntry>,
    pub(crate) dirty: bool,
}

impl TouchSet {
    pub(crate) fn add(&mut self, tag: u8, id: u32, flags: u16) {
        let rank = atom_sort_rank(tag);
        let key = (rank, id);
        match self.entries.binary_search_by_key(&key, |e| e.key()) {
            Ok(i) => {
                self.entries[i].flags |= flags;
            }
            Err(i) => {
                self.entries.insert(
                    i,
                    TouchEntry { rank, tag, id, flags },
                );
                self.dirty = true;
            }
        }
    }

    pub(crate) fn clear_dirty(&mut self) {
        self.dirty = false;
    }
}

/// Sorted unique obstacle list for `Bump()` callbacks.
#[derive(Default)]
pub(crate) struct BumpSet {
    entries: Vec<(u8, u32)>,
}

impl BumpSet {
    pub(crate) fn insert(&mut self, tag: u8, id: u32) {
        let key = (atom_sort_rank(tag), id);
        if let Err(i) = self.entries.binary_search(&key) {
            self.entries.insert(i, key);
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// BYOND dispatches `Bump` from the end of the sorted unique set.
    pub(crate) fn drain_reverse(&mut self) -> Vec<u32> {
        let out = self.entries.iter().rev().map(|&(_, id)| id).collect();
        self.entries.clear();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_near_int_respects_1024_epsilon() {
        assert_eq!(snap_near_int(5.0005), 5.0);
        assert_eq!(snap_near_int(4.9995), 5.0);
        assert_eq!(snap_near_int(-2.0005), -2.0);
        assert_eq!(snap_near_int(5.25), 5.25);
        assert_eq!(snap_near_int(5.001), 5.001);
    }

    #[test]
    fn normalize_crosses_positive_negative_and_clamps_map_edges() {
        // Cross +x and -y on a 10x10 map with 32x32 tiles.
        assert_eq!(normalize_pixel_offset(5, 5, 36.0, -4.0, 32, 32, 10, 10), (6, 4, 4.0, 28.0));
        // Near-boundary tolerance: 31.9995 snaps into the next tile with tiny negative remainder.
        let (tx, ty, px, py) = normalize_pixel_offset(5, 5, 31.9995, 0.0, 32, 32, 10, 10);
        assert_eq!((tx, ty), (6, 5));
        assert!((px - (-0.0005)).abs() < 1e-6);
        assert_eq!(py, 0.0);
        // Map edge clamping retains unabsorbed offset.
        assert_eq!(normalize_pixel_offset(1, 10, -10.0, 40.0, 32, 32, 10, 10), (1, 10, -10.0, 40.0));
        // Asymmetric icon dimensions 48x24.
        assert_eq!(normalize_pixel_offset(2, 2, 50.0, 50.0, 48, 24, 10, 10), (3, 4, 2.0, 2.0));
    }

    #[test]
    fn covered_turf_coords_handles_exact_edges_and_overhangs() {
        assert_eq!(covered_turf_coords(3, 3, 0.0, 0.0, 32, 32, 32, 32, 10, 10), vec![(3, 3)]);
        assert_eq!(
            covered_turf_coords(3, 3, 1.0, 0.0, 32, 32, 32, 32, 10, 10),
            vec![(3, 3), (4, 3)]
        );
        assert_eq!(
            covered_turf_coords(3, 3, 16.0, 16.0, 32, 32, 32, 32, 10, 10),
            vec![(3, 3), (4, 3), (3, 4), (4, 4)]
        );
        // 1/1024 near-integer snap prevents spurious neighbor coverage.
        assert_eq!(covered_turf_coords(3, 3, 0.0005, 0.0, 32, 32, 32, 32, 10, 10), vec![(3, 3)]);
    }

    #[test]
    fn sweep_clip_distinguishes_miss_touch_and_penetration() {
        let mover = PixBox::new(0.0, 0.0, 16, 16);
        let wall = PixBox::new(0.0, 0.0, 32, 32);

        // Moving east from (2,2) toward wall at (3,2): gap is 16px (32 - 16).
        let (mut sx, mut sy) = (16.0, 0.0);
        assert_eq!(
            sweep_clip(2, 2, mover, 3, 2, wall, 32, 32, 16.0, 0.0, &mut sx, &mut sy),
            SweepHit::Touch
        );
        assert_eq!((sx, sy), (16.0, 0.0));

        // Attempting 20px east clips cleanly to 16px.
        let (mut sx, mut sy) = (20.0, 0.0);
        assert_eq!(
            sweep_clip(2, 2, mover, 3, 2, wall, 32, 32, 20.0, 0.0, &mut sx, &mut sy),
            SweepHit::Penetrate
        );
        assert_eq!((sx, sy), (16.0, 0.0));

        // Diagonal slide (20, 10) clips proportionally by t = 16/20 = 0.8 -> (16, 8).
        let (mut sx, mut sy) = (20.0, 10.0);
        assert_eq!(
            sweep_clip(2, 2, mover, 3, 2, wall, 32, 32, 20.0, 10.0, &mut sx, &mut sy),
            SweepHit::Penetrate
        );
        assert!((sx - 16.0).abs() < 1e-4 && (sy - 8.0).abs() < 1e-4);

        // Miss when moving west away from wall.
        let (mut sx, mut sy) = (-8.0, 0.0);
        assert_eq!(
            sweep_clip(2, 2, mover, 3, 2, wall, 32, 32, -8.0, 0.0, &mut sx, &mut sy),
            SweepHit::None
        );
    }

    #[test]
    fn touch_set_sorts_by_atom_rank_then_id_and_merges_flags() {
        let mut ts = TouchSet::default();
        ts.add(0x0B, 5, touch_flags::OLD);
        ts.add(0x08, 20, touch_flags::NEW);
        ts.add(0x0A, 12, touch_flags::OLD);
        ts.add(0x09, 3, touch_flags::OLD);
        ts.add(0x0A, 12, touch_flags::NEW);
        assert!(ts.dirty);
        let keys: Vec<(u8, u32, u16)> = ts.entries.iter().map(|e| (e.tag, e.id, e.flags)).collect();
        assert_eq!(
            keys,
            vec![
                (0x0A, 12, touch_flags::OLD | touch_flags::NEW),
                (0x09, 3, touch_flags::OLD),
                (0x08, 20, touch_flags::NEW),
                (0x0B, 5, touch_flags::OLD),
            ]
        );
    }
}
