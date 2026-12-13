use super::state::*;

// Keep absolute coordinates so changing the containing turf never discards
// fractional steps or the part of an offset outside the map.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PixelLocation {
    x: f32,
    y: f32,
    z: i32,
}

impl Vm<'_> {
    pub(super) fn pixel_location(&self, v: Val) -> Option<PixelLocation> {
        self.pixlocs.borrow().get(v.data as usize).copied()
    }

    fn store_pixloc(&self, p: PixelLocation) -> Val {
        let mut points = self.pixlocs.borrow_mut();
        let data = points.len() as u32;
        points.push(p);
        Val {
            tag: PIXLOC_TAG,
            data,
        }
    }

    fn pixel_origin(&self, f: &Frame, atom: Val, dir: u8) -> Option<PixelLocation> {
        if atom.tag == PIXLOC_TAG {
            return self.pixel_location(atom);
        }
        if atom.tag != 0x29 {
            return None;
        }
        let atom = if object_tag(f, atom.data) == 0x0b {
            let (x, y, z) = atom_coords(f, atom.data)?;
            Val::object(self.turf_at(x, y, z)?)
        } else {
            atom
        };
        let (b, z) = self.pixel_box(f, atom)?;
        let axis = |lo: i32, hi: i32, plus, minus, step| {
            let offset = if dir & plus != 0 {
                (hi - lo) as f32
            } else if dir & minus != 0 {
                0.0
            } else {
                (hi - lo) as f32 / 2.0
            };
            let fraction = self
                .field_by_name(atom, step)
                .filter(|v| v.tag == 0x2a)
                .map_or(0.0, |v| v.as_f32().fract());
            lo as f32 + 1.0 + offset + fraction
        };
        Some(PixelLocation {
            x: axis(b.x0, b.x1, 4, 8, "step_x"),
            y: axis(b.y0, b.y1, 1, 2, "step_y"),
            z,
        })
    }

    pub(super) fn bound_pixloc(&self, f: &Frame, atom: Val, dir: u8) -> Val {
        self.pixel_origin(f, atom, dir)
            .map_or_else(Val::null, |p| self.store_pixloc(p))
    }

    pub(super) fn new_pixloc(&self, f: &Frame, args: &[Val]) -> Result<Val, String> {
        if !(1..=3).contains(&args.len()) {
            return Ok(Val::null());
        }
        let first = args[0];
        let p = if first.tag == 0x2a {
            if args.len() < 3 {
                return Err("pixloc(x,y,z) requires 3 numbers".into());
            }
            let z = args[2].as_f32();
            if z.fract() != 0.0 || z < 1.0 || z > self.world.grid.borrow().dimensions.2 as f32 {
                return Err(format!(
                    "z={} is out of bounds in pixloc()",
                    self.render_val(&args[2])
                ));
            }
            PixelLocation {
                x: first.as_f32(),
                y: args[1].as_f32(),
                z: z as i32,
            }
        } else {
            let Some(mut point) = self.pixel_origin(f, first, 10) else {
                return Ok(Val::null());
            };
            if let Some(offset) = args.get(1) {
                if offset.tag == VEC_TAG {
                    if let Some(v) = self.vectors.borrow().get(offset.data as usize) {
                        point.x += v.x;
                        point.y += v.y;
                    }
                } else {
                    point.x += offset.as_f32();
                    point.y += args.get(2).map_or(0.0, |v| v.as_f32());
                }
            }
            point
        };
        Ok(self.store_pixloc(p))
    }

    fn pixel_axes(&self, p: PixelLocation) -> ((i32, f32), (i32, f32)) {
        let (w, h, _) = self.world.grid.borrow().dimensions;
        let axis = |pos: f32, tile: u16, count: i32| {
            let stride = if tile == 0 { 32.0 } else { f32::from(tile) };
            let cell =
                (((pos - 1.0 + 1.0 / 1024.0) / stride).floor() as i32).clamp(0, (count - 1).max(0));
            (cell + 1, pos - 1.0 - cell as f32 * stride)
        };
        (
            axis(p.x, self.world.tile_w, w),
            axis(p.y, self.world.tile_h, h),
        )
    }

    pub(super) fn pixloc_text(&self, v: Val) -> String {
        let Some(p) = self.pixel_location(v) else {
            return String::new();
        };
        let num = |n| format_val(&Val::num(n), self.strings);
        format!("pixloc({},{},{})", num(p.x), num(p.y), p.z)
    }

    pub(super) fn pixloc_field(&self, v: Val, id: u32) -> Result<Val, String> {
        let p = self.pixel_location(v).ok_or("bad pixloc")?;
        let ((x, sx), (y, sy)) = self.pixel_axes(p);
        Ok(match self.string_of(id).as_str() {
            "x" => Val::num(p.x),
            "y" => Val::num(p.y),
            "z" => Val::num(p.z as f32),
            "step_x" => Val::num(sx),
            "step_y" => Val::num(sy),
            "loc" => self.turf_at(x, y, p.z).map_or_else(Val::null, Val::object),
            "type" => Val {
                tag: 0x59,
                data: self.lookup_class("/pixloc").ok_or("missing /pixloc")? as u32,
            },
            name => return Err(format!("Undefined variable /pixloc/var/{name}")),
        })
    }

    pub(super) fn write_pixloc(&self, v: Val, id: u32, value: Val) -> Result<(), String> {
        let mut p = self.pixel_location(v).ok_or("bad pixloc")?;
        let ((_, sx), (_, sy)) = self.pixel_axes(p);
        match self.string_of(id).as_str() {
            "x" => p.x = value.as_f32(),
            "y" => p.y = value.as_f32(),
            "z" => {
                p.z = value.as_f32() as i32;
                if !(1..=self.world.grid.borrow().dimensions.2).contains(&p.z) {
                    return Err("turf out of bounds".into());
                }
            }
            "step_x" => p.x += value.as_f32() - sx,
            "step_y" => p.y += value.as_f32() - sy,
            "loc" => {
                if value.tag != 0x29 {
                    return Err("bad turf".into());
                }
                let (x, y, z) = self
                    .world
                    .grid
                    .borrow()
                    .positions
                    .get(&value.data)
                    .copied()
                    .ok_or("bad turf")?;
                p.x = (x - 1) as f32 * f32::from(self.world.tile_w) + 1.0 + sx;
                p.y = (y - 1) as f32 * f32::from(self.world.tile_h) + 1.0 + sy;
                p.z = z;
            }
            name => return Err(format!("Undefined variable /pixloc/var/{name}")),
        }
        self.pixlocs.borrow_mut()[v.data as usize] = p;
        Ok(())
    }
}
