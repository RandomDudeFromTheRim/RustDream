//! view()/range()/viewers()/hearers(): view sizes, line of sight, darkness and
//! invisibility.
//!
//! None of this is in the annotated decompilation (the view helpers were never
//! annotated), so every rule here is measured against dd.exe 516.1667 with the probes
//! `viewrules` and `viewrules2` (map grids of what view() returns around opaque
//! objects, in lit and dark areas, for turf, obj and mob centres):
//!
//! - Size: a number is a square radius (negative: empty list); text is a view size
//!   `"WxH"` read like `sscanf("%dx%d")`, covering `W/2` tiles left and `(W-1)/2`
//!   right (`H` likewise down and up); a size of 0 or less is an empty list and text
//!   that doesn't parse is the runtime error `invalid view size`. No size is
//!   `world.view` (or a client centre's `view`).
//! - Line of sight ([`Los`]): a tile is seen when light reaches it along a monotone
//!   king-move path toward it from the viewer (each step stays inside the box
//!   between the viewer and the tile). A diagonal step between two opaque tiles is
//!   squeezed: the tile it reaches is not seen, but light still passes on through
//!   it diagonally, or straight on when the neighbour beside the next tile is lit,
//!   unless the step started on an axis through the viewer. An opaque tile is seen
//!   when a lit neighbour on its near side reaches it (for a tile on an axis, either
//!   the near tile or both near diagonals). This reproduces dd.exe on every probe
//!   layout except a few corners of multi-wall layouts (see RUNTIME-STATUS).
//! - Darkness: a tile is lit when its area has luminosity, or an atom on the map
//!   (a turf, or a movable directly on a turf) with luminosity L is fewer than L
//!   tiles away (Chebyshev; opacity does not stop light). A mob centre also sees
//!   unlit tiles fewer than `see_in_dark` tiles away; other centres see only lit
//!   tiles. An unseen tile hides its contents and does not add its area.
//! - Invisibility: an atom shows when its `invisibility` is at most the viewer's
//!   `see_invisible` (a mob's var; 100 for any other centre, and for range()).
//! - `sight`: BLIND sees nothing and SEE_THRU ignores opacity; the other flags make
//!   no difference to view().
//! - viewers()/hearers(): the mobs standing on turfs within the size around a centre
//!   that is a turf or stands on one (anything else has none), ordered by x then y.
//!   A viewer must see the centre from its own position with its own sight; a hearer
//!   only needs line of sight.

use super::state::*;
use std::collections::HashSet;

const BLIND: i32 = 1;
const SEE_THRU: i32 = 512;
/// The `see_invisible` of a centre that is not a mob, and of range().
const PLAIN_SEE_INVISIBLE: f32 = 100.0;

/// Tiles covered around a centre: `left` to the west, `right` to the east, and so on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Extent {
    left: i32,
    right: i32,
    down: i32,
    up: i32,
}

impl Extent {
    fn square(r: i32) -> Self {
        Extent { left: r, right: r, down: r, up: r }
    }

    fn size(w: i32, h: i32) -> Self {
        Extent { left: w / 2, right: (w - 1) / 2, down: h / 2, up: (h - 1) / 2 }
    }

    fn radius(&self) -> i32 {
        self.left.max(self.right).max(self.down).max(self.up)
    }

    fn contains(&self, dx: i32, dy: i32) -> bool {
        (-self.left..=self.right).contains(&dx) && (-self.down..=self.up).contains(&dy)
    }
}

/// `sscanf(text, "%dx%d")`: optional leading whitespace and sign before each number,
/// a lowercase `x` between, anything after ignored.
pub(crate) fn parse_view_size(text: &str) -> Option<(i32, i32)> {
    fn int(s: &str) -> Option<(i64, &str)> {
        let s = s.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
        let (sign, rest) = match s.as_bytes().first() {
            Some(b'-') => (-1, &s[1..]),
            Some(b'+') => (1, &s[1..]),
            _ => (1, s),
        };
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let value = rest[..digits].bytes().fold(0i64, |acc, d| (acc * 10 + i64::from(d - b'0')).min(1 << 40));
        Some((sign * value, &rest[digits..]))
    }
    let (w, rest) = int(text)?;
    let rest = rest.strip_prefix('x')?;
    let (h, _) = int(rest)?;
    let clamp = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    Some((clamp(w), clamp(h)))
}

/// Line of sight from a viewer at (0, 0) to every tile within `r`, given which tiles
/// are opaque. See the module notes for the rule.
pub(crate) struct Los {
    r: i32,
    side: i32,
    level: Vec<u8>,
    seen: Vec<bool>,
}

const DARK: u8 = 0;
const HALF: u8 = 1;
const FULL: u8 = 2;

impl Los {
    pub(crate) fn compute(r: i32, opaque: impl Fn(i32, i32) -> bool) -> Los {
        let r = r.max(0);
        let side = 2 * r + 1;
        let cells = (side * side) as usize;
        let mut los = Los { r, side, level: vec![DARK; cells], seen: vec![false; cells] };
        let centre = los.index(0, 0);
        los.level[centre] = FULL;
        los.seen[centre] = true;
        let mut order: Vec<(i32, i32)> = Vec::with_capacity(cells);
        for y in -r..=r {
            for x in -r..=r {
                if (x, y) != (0, 0) {
                    order.push((x, y));
                }
            }
        }
        order.sort_by_key(|&(x, y)| (x.abs().max(y.abs()), x.abs().min(y.abs())));
        let sgn = i32::signum;
        for (x, y) in order {
            let (ax, ay, sx, sy) = (x.abs(), y.abs(), sgn(x), sgn(y));
            let mut parents = [(0, 0); 2];
            let count = if ax > ay {
                parents[0] = (x - sx, y);
                parents[1] = (x - sx, y - sy);
                1 + usize::from(ay > 0)
            } else if ay > ax {
                parents[0] = (x, y - sy);
                parents[1] = (x - sx, y - sy);
                1 + usize::from(ax > 0)
            } else {
                parents[0] = (x - sx, y - sy);
                1
            };
            let parents = &parents[..count];
            let i = los.index(x, y);
            if opaque(x, y) {
                let mut seen = parents.iter().any(|&(px, py)| los.lvl(px, py) == FULL);
                if !seen && ax == ay {
                    seen = los.lvl(x - sx, y) == FULL || los.lvl(x, y - sy) == FULL;
                }
                if !seen && y == 0 {
                    seen = los.lvl(x - sx, 1) == FULL && los.lvl(x - sx, -1) == FULL;
                } else if !seen && x == 0 {
                    seen = los.lvl(1, y - sy) == FULL && los.lvl(-1, y - sy) == FULL;
                }
                los.seen[i] = seen;
                continue;
            }
            let mut best = DARK;
            for &(px, py) in parents {
                let lp = los.lvl(px, py);
                if lp == DARK {
                    continue;
                }
                let diagonal = px != x && py != y;
                let squeezed = diagonal && opaque(x, py) && opaque(px, y);
                if lp == FULL {
                    if !squeezed {
                        best = FULL;
                    } else if px != 0 && py != 0 {
                        best = best.max(HALF);
                    }
                } else if diagonal {
                    if !squeezed {
                        best = FULL;
                    }
                } else {
                    let beside = if ax > ay { (x, y - sy) } else { (x - sx, y) };
                    if los.lvl(beside.0, beside.1) == FULL {
                        best = FULL;
                    }
                }
            }
            los.level[i] = best;
            los.seen[i] = best == FULL;
        }
        los
    }

    fn index(&self, x: i32, y: i32) -> usize {
        ((y + self.r) * self.side + (x + self.r)) as usize
    }

    fn lvl(&self, x: i32, y: i32) -> u8 {
        if x.abs() > self.r || y.abs() > self.r {
            return DARK;
        }
        self.level[self.index(x, y)]
    }

    pub(crate) fn visible(&self, x: i32, y: i32) -> bool {
        x.abs() <= self.r && y.abs() <= self.r && self.seen[self.index(x, y)]
    }
}

/// What a centre can see with.
#[derive(Clone, Copy)]
struct Sight {
    see_in_dark: f32,
    see_invisible: f32,
    thru: bool,
    blind: bool,
}

/// Opacity of the map tiles in a rectangle, read once per call.
struct Opacity {
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    cells: Vec<bool>,
}

impl Opacity {
    fn opaque(&self, x: i32, y: i32) -> bool {
        let (i, j) = (x - self.x0, y - self.y0);
        if i < 0 || j < 0 || i >= self.w || j >= self.h {
            return true;
        }
        self.cells[(j * self.w + i) as usize]
    }
}

impl Vm<'_> {
    fn num_var(&self, id: u32, name: &str) -> f32 {
        self.field_by_name(Val::object(id), name).filter(|v| v.tag == 0x2A).map_or(0.0, |v| v.as_f32())
    }

    fn opacity_around(&self, f: &Frame, (cx, cy, z): (i32, i32, i32), r: i32) -> Opacity {
        let (x0, y0, w, h) = (cx - r, cy - r, 2 * r + 1, 2 * r + 1);
        let mut cells = Vec::with_capacity((w * h) as usize);
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                cells.push(self.turf_at(x, y, z).is_none_or(|turf| self.tile_opaque(f, turf)));
            }
        }
        Opacity { x0, y0, w, h, cells }
    }

    fn tile_opaque(&self, f: &Frame, turf: u32) -> bool {
        self.atom_flag(f, turf, self.opacity_id)
            || f.contents.borrow().get(turf).iter().any(|&id| self.atom_flag(f, id, self.opacity_id))
    }

    /// Which tiles within `r` of the centre are lit. A light source farther away than
    /// the largest luminosity found near the view is not seen (none is that bright in
    /// practice); everything else follows the module notes.
    fn lit_around(&self, f: &Frame, (cx, cy, z): (i32, i32, i32), r: i32) -> Vec<bool> {
        let side = 2 * r + 1;
        let mut lit = vec![false; (side * side) as usize];
        let mut all_lit = true;
        for dy in -r..=r {
            for dx in -r..=r {
                let i = ((dy + r) * side + (dx + r)) as usize;
                if let Some(turf) = self.turf_at(cx + dx, cy + dy, z) {
                    lit[i] = object_loc(f, turf).is_some_and(|area| self.num_var(area, "luminosity") > 0.0);
                }
                all_lit &= lit[i];
            }
        }
        if all_lit {
            return lit;
        }
        let mut sources: Vec<(i32, i32, f32)> = Vec::new();
        let mut scanned = -1;
        let mut reach = r;
        while scanned < reach {
            for y in cy - reach..=cy + reach {
                for x in cx - reach..=cx + reach {
                    if (x - cx).abs().max((y - cy).abs()) <= scanned {
                        continue;
                    }
                    let Some(turf) = self.turf_at(x, y, z) else { continue };
                    let mut lum = self.num_var(turf, "luminosity");
                    for &id in f.contents.borrow().get(turf) {
                        lum = lum.max(self.num_var(id, "luminosity"));
                    }
                    if lum > 0.0 {
                        sources.push((x, y, lum));
                    }
                }
            }
            scanned = reach;
            let brightest = sources.iter().map(|s| s.2).fold(0.0f32, f32::max);
            reach = reach.max(r + (brightest.ceil() as i32 - 1).max(0));
        }
        for dy in -r..=r {
            for dx in -r..=r {
                let i = ((dy + r) * side + (dx + r)) as usize;
                if !lit[i] {
                    let (x, y) = (cx + dx, cy + dy);
                    lit[i] = sources.iter().any(|&(sx, sy, lum)| ((sx - x).abs().max((sy - y).abs()) as f32) < lum);
                }
            }
        }
        lit
    }

    fn sight_of(&self, f: &Frame, id: u32) -> Sight {
        if object_tag(f, id) != 0x08 {
            return Sight { see_in_dark: 0.0, see_invisible: PLAIN_SEE_INVISIBLE, thru: false, blind: false };
        }
        // A value set at run time is a field. A compiled one is in the DMB mob type
        // table (inherited); without either the engine defaults are see_in_dark 2,
        // see_invisible 0, sight 0 (dd.exe, probe `viewrules` T30).
        let table = self.mob_vision_of(id);
        let var = |name: &str, compiled: Option<u32>, default: f32| {
            self.field_by_name(Val::object(id), name)
                .filter(|v| v.tag == 0x2A)
                .map(|v| v.as_f32())
                .or(compiled.map(|c| c as f32))
                .unwrap_or(default)
        };
        let sight = var("sight", table.map(|t| t.sight()), 0.0) as i32;
        Sight {
            see_in_dark: var("see_in_dark", table.map(|t| u32::from(t.see_in_dark)), 2.0),
            see_invisible: var("see_invisible", table.map(|t| u32::from(t.see_invisible)), 0.0),
            thru: sight & SEE_THRU != 0,
            blind: sight & BLIND != 0,
        }
    }

    fn mob_vision_of(&self, id: u32) -> Option<crate::format::MobVision> {
        let mut class = self.objects.borrow().get(id as usize)?.class_id;
        for _ in 0..64 {
            if let Some(vision) = self.mob_vision.get(class as usize).copied().flatten() {
                return Some(vision);
            }
            class = self.class_parents.get(class as usize).copied().filter(|&p| p != 0xFFFF && p != class)?;
        }
        None
    }

    fn shows(&self, id: u32, see_invisible: f32) -> bool {
        self.num_var(id, "invisibility") <= see_invisible
    }

    /// The tiles a view size covers, or None for an empty list.
    fn view_extent(&self, distance: Val, default: Option<Val>) -> Result<Option<Extent>, String> {
        let distance = if distance.tag == 0 { default.unwrap_or(Val::null()) } else { distance };
        match distance.tag {
            0x00 => Ok(Some(Extent::size(self.view_size.0, self.view_size.1))),
            0x06 => {
                let (w, h) = parse_view_size(&self.string_of(distance.data)).ok_or("invalid view size")?;
                Ok((w > 0 && h > 0).then(|| Extent::size(w, h)))
            }
            _ => {
                let n = distance.as_f32();
                Ok((n >= 0.0).then(|| Extent::square(n.min(1e6) as i32)))
            }
        }
    }

    /// view/oview/range/orange(Dist, Center), arguments in either order.
    pub(crate) fn range_items(&self, f: &Frame, a: Val, b: Val, outer: bool, visible: bool) -> Result<Vec<Val>, String> {
        let is_atom = |v: Val| v.tag == 0x29;
        let (distance, center) = if is_atom(a) { (b, a) } else { (a, b) };
        let mut center = if center.tag == 0 { f.usr } else { center };
        if center.tag != 0x29 {
            return Ok(Vec::new());
        }
        // view(client): the client's eye (or mob), and its view size by default.
        let mut default = None;
        let class = f.objects.borrow().get(center.data as usize).map(|slot| slot.class_id);
        if class.is_some_and(|class| self.class_is_client(class)) {
            default = self.field_by_name(center, "view");
            let eye = self.field_by_name(center, "eye").filter(|v| v.tag == 0x29);
            match eye.or_else(|| self.field_by_name(center, "mob").filter(|v| v.tag == 0x29)) {
                Some(target) => center = target,
                None => return Ok(Vec::new()),
            }
        }
        // A size that covers nothing still lists the centre's own contents (dd.exe:
        // range(-1, obj) is the obj's contents, probe `spatial`).
        let extent = self.view_extent(distance, default)?;
        let id = center.data;
        let tag = object_tag(f, id);
        let skip = outer.then_some(id);
        let sight = if visible {
            self.sight_of(f, id)
        } else {
            Sight { see_in_dark: f32::INFINITY, see_invisible: PLAIN_SEE_INVISIBLE, thru: true, blind: false }
        };
        let mut out = Vec::new();
        if sight.blind {
            return Ok(out);
        }
        let shown = |item: u32| Some(item) != skip && self.shows(item, sight.see_invisible);
        if tag == 0x0B {
            out.push(center);
            let contents = f.contents.borrow();
            for &turf in contents.get(id) {
                out.push(Val::object(turf));
                out.extend(contents.get(turf).iter().copied().map(Val::object));
            }
            return Ok(out);
        }
        if !matches!(tag, 0x08..=0x0A) {
            return Ok(out);
        }
        if !outer && tag != 0x0A {
            out.extend(f.contents.borrow().get(id).iter().copied().filter(|&item| shown(item)).map(Val::object));
        }
        let Some(extent) = extent else {
            return Ok(out);
        };
        let Some((cx, cy, z)) = atom_coords(f, id) else {
            // Inside a container: the container and what else is in it.
            if let Some(parent) = object_loc(f, id) {
                if self.shows(parent, sight.see_invisible) {
                    out.push(Val::object(parent));
                }
                let items: Vec<u32> = f.contents.borrow().get(parent).to_vec();
                out.extend(items.into_iter().filter(|&item| shown(item)).map(Val::object));
            } else if !outer && self.shows(id, sight.see_invisible) {
                out.push(center);
            }
            return Ok(out);
        };
        let (w, h, _) = self.world.grid.borrow().dimensions;
        let radius = extent.radius().min(w.max(h));
        let los = (visible && !sight.thru).then(|| {
            let opacity = self.opacity_around(f, (cx, cy, z), radius);
            Los::compute(radius, |dx, dy| opacity.opaque(cx + dx, cy + dy))
        });
        let lit = (visible && sight.see_in_dark <= radius as f32).then(|| self.lit_around(f, (cx, cy, z), radius));
        let side = 2 * radius + 1;
        let mut areas = HashSet::new();
        for r in 0..=radius {
            for x in (cx - r).max(1)..=(cx + r).min(w) {
                let edge_column = (x - cx).abs() == r;
                for y in (cy - r).max(1)..=(cy + r).min(h) {
                    if !edge_column && (y - cy).abs() != r {
                        continue;
                    }
                    let (dx, dy) = (x - cx, y - cy);
                    if !extent.contains(dx, dy) {
                        continue;
                    }
                    let Some(turf) = self.turf_at(x, y, z) else { continue };
                    if los.as_ref().is_some_and(|los| !los.visible(dx, dy)) {
                        continue;
                    }
                    if let Some(lit) = &lit {
                        let near = (dx.abs().max(dy.abs()) as f32) < sight.see_in_dark;
                        if !near && !lit[((dy + radius) * side + (dx + radius)) as usize] {
                            continue;
                        }
                    }
                    if Some(turf) == skip {
                        continue;
                    }
                    if self.shows(turf, sight.see_invisible) {
                        out.push(Val::object(turf));
                    }
                    if let Some(area) = object_loc(f, turf)
                        && areas.insert(area)
                    {
                        out.push(Val::object(area));
                    }
                    // A turf lists its objs before its mobs (dd.exe, probe `viewrules2`).
                    let mut items: Vec<u32> = f.contents.borrow().get(turf).to_vec();
                    items.sort_by_key(|&item| object_tag(f, item) == 0x08);
                    out.extend(items.into_iter().filter(|&item| shown(item)).map(Val::object));
                }
            }
        }
        Ok(out)
    }

    /// viewers/oviewers/hearers/ohearers(Depth, Center).
    pub(crate) fn viewers_of(&self, f: &Frame, a: Val, b: Val, outer: bool, hearers: bool) -> Result<Vec<Val>, String> {
        let (depth, center) = if a.tag == 0x29 { (b, a) } else { (a, b) };
        let center = if center.tag == 0 { f.usr } else { center };
        if center.tag != 0x29 {
            return Ok(Vec::new());
        }
        let turf = match object_tag(f, center.data) {
            0x0A => center.data,
            0x08 | 0x09 => match object_loc(f, center.data) {
                Some(loc) if object_tag(f, loc) == 0x0A => loc,
                _ => return Ok(Vec::new()),
            },
            _ => return Ok(Vec::new()),
        };
        let Some((cx, cy, z)) = atom_coords(f, turf) else {
            return Ok(Vec::new());
        };
        let Some(extent) = self.view_extent(depth, None)? else {
            return Ok(Vec::new());
        };
        let (w, h, _) = self.world.grid.borrow().dimensions;
        let radius = extent.radius().min(w.max(h));
        let mut mobs: Vec<(i32, i32, u32)> = Vec::new();
        for y in (cy - extent.down).max(1)..=(cy + extent.up).min(h) {
            for x in (cx - extent.left).max(1)..=(cx + extent.right).min(w) {
                let Some(tile) = self.turf_at(x, y, z) else { continue };
                for &id in f.contents.borrow().get(tile) {
                    if object_tag(f, id) == 0x08 && !(outer && id == center.data) {
                        mobs.push((x, y, id));
                    }
                }
            }
        }
        if mobs.is_empty() {
            return Ok(Vec::new());
        }
        // Every path between a candidate and the centre stays inside this square.
        let opacity = self.opacity_around(f, (cx, cy, z), radius + 1);
        let center_invisibility = self.num_var(center.data, "invisibility");
        let mut lit_center = None;
        let mut out = Vec::new();
        for (mx, my, id) in mobs {
            let (dx, dy) = (cx - mx, cy - my);
            let dist = dx.abs().max(dy.abs());
            let sight = self.sight_of(f, id);
            if !hearers {
                if sight.blind || center_invisibility > sight.see_invisible {
                    continue;
                }
                if dist as f32 >= sight.see_in_dark
                    && !*lit_center.get_or_insert_with(|| self.lit_around(f, (cx, cy, z), 0)[0])
                {
                    continue;
                }
            }
            if hearers || !sight.thru {
                let los = Los::compute(dist, |ox, oy| opacity.opaque(mx + ox, my + oy));
                if !los.visible(dx, dy) {
                    continue;
                }
            }
            out.push((mx, my, id));
        }
        out.sort_by_key(|&(x, y, _)| (x, y));
        Ok(out.into_iter().map(|(_, _, id)| Val::object(id)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(blockers: &[(i32, i32)]) -> Los {
        Los::compute(7, |x, y| blockers.contains(&(x, y)))
    }

    #[test]
    fn view_size_parses_like_sscanf() {
        assert_eq!(parse_view_size("19x15"), Some((19, 15)));
        assert_eq!(parse_view_size(" 3x3"), Some((3, 3)));
        assert_eq!(parse_view_size("3x3x3"), Some((3, 3)));
        assert_eq!(parse_view_size("-3x3"), Some((-3, 3)));
        assert_eq!(parse_view_size("3X3"), None);
        assert_eq!(parse_view_size("x3"), None);
        assert_eq!(parse_view_size("3x"), None);
        assert_eq!(parse_view_size("3"), None);
        assert_eq!(parse_view_size(""), None);
        assert_eq!(Extent::size(4, 4), Extent { left: 2, right: 1, down: 2, up: 1 });
    }

    #[test]
    fn one_blocker_hides_the_straight_line_behind_it() {
        let los = grid(&[(1, 0)]);
        assert!(los.visible(1, 0));
        assert!((2..=7).all(|x| !los.visible(x, 0)));
        assert!(los.visible(2, 1) && los.visible(3, 1) && los.visible(7, -1));
        // A blocker off the lines through the viewer hides nothing (viewrules T4).
        let los = grid(&[(2, 1)]);
        assert!((-7..=7).all(|x| (-7..=7).all(|y| los.visible(x, y))));
    }

    #[test]
    fn diagonal_squeezes() {
        // At the viewer: the whole quadrant is dark (viewrules T6).
        let los = grid(&[(1, 0), (0, 1)]);
        assert!(!los.visible(1, 1) && !los.visible(3, 2) && !los.visible(0, 2));
        // Farther out only the tile beyond the corner is hidden (viewrules2 T3).
        let los = grid(&[(2, 1), (1, 2)]);
        assert!(!los.visible(2, 2));
        assert!(los.visible(3, 3) && los.visible(3, 2) && los.visible(2, 3));
        // An opaque tile behind another one on an axis shows (viewrules2 T1).
        let los = grid(&[(1, 0), (3, 0)]);
        assert!(los.visible(3, 0) && !los.visible(2, 0) && !los.visible(4, 0));
    }
}
