//! `generator()` and the `/generator` datum (opcode 0x15e MakeGenerator, `Rand()`).
//!
//! As in BYOND, `/generator` is a DM type from the built-in stddef code: its `New`
//! runs `MakeGenerator(type, rand, A, B)` and keeps the result, a native generator
//! value (tag `BINOBJ`), in `_binobj`; `Rand()` is the `Rand` opcode on that value.
//! `"[G]"` and `"[G._binobj]"` both print the generator's description.
//!
//! Behaviour comes from the DM reference (`/proc/generator`) and dd.exe probes
//! (tests/probes_diff/generator). The draw order and formulas were measured in dd.exe
//! itself: after `rand_seed(s)`, `G.Rand()` is compared with plain `rand()` draws from
//! the same seed, so every formula here consumes the VM's one random stream in the
//! order dd.exe does.
//!
//! * `t` for a range `A..B` is `A + (B - A) * t01`, where `t01` is:
//!   UNIFORM `r`; NORMAL `sigmoid(sqrt(2) * erfinv(2r - 1))` with Winitzki's erfinv
//!   approximation (a = 0.147), which reproduces dd.exe to float precision; LINEAR and
//!   SQUARE the inverse CDF of a density proportional to |x| (or x^2) over the sorted
//!   range, when the range does not cross zero.
//! * `vector` lerps both ends by one `t01`; `box` draws each axis in x, y, z order.
//! * `circle` / `sphere`: the radius is drawn first, then a direction from components
//!   `2r - 1`; a candidate outside the unit disc/ball (or at its centre) drops its first
//!   component and draws one more (a sliding window), until one lands inside.
//! * `square` / `cube`: the half-size is drawn first, then one draw picks a side (4) or a
//!   face (6) and its fractional part is one coordinate; a cube draws one more for the
//!   second face coordinate.
//! * `color` lerps channels (truncated) or the 20 colour-matrix values.
//!
//! Known differences, reported through `[rustyond]` diagnostics: LINEAR/SQUARE on a
//! range that crosses zero (dd.exe uses a piecewise curve not yet measured).

use super::state::{Frame, Val, Vector, Vm, VEC_TAG};

/// The value tag of a native generator (BYOND's binobj tag).
pub(crate) const BINOBJ: u8 = 0x45;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    /// A non-text type: dd.exe makes a generator that prints as "" and returns `rand()`.
    Blank,
    Num,
    Vector,
    Box,
    Color,
    Circle,
    Sphere,
    Square,
    Cube,
}

#[derive(Clone)]
pub(crate) enum End {
    Num(f32),
    Vec { c: [f32; 3], dim: u8 },
    /// `#rrggbb[aa]` as written, plus its channels.
    Rgba { text: String, rgba: [u8; 4] },
    Matrix([f32; 20]),
}

#[derive(Clone)]
pub(crate) struct Generator {
    pub(crate) kind: Kind,
    a: End,
    b: End,
    dist: u8,
}

const DIST_NAMES: [&str; 4] = ["UNIFORM_RAND", "NORMAL_RAND", "LINEAR_RAND", "SQUARE_RAND"];

const IDENTITY: [f32; 20] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0,
];

/// Winitzki's closed-form approximation of erf^-1 (a = 0.147).
fn erfinv(x: f32) -> f32 {
    let a = 0.147f32;
    let l = (1.0 - x * x).ln();
    let first = 2.0 / (std::f32::consts::PI * a) + l / 2.0;
    ((first * first - l / a).sqrt() - first).sqrt().copysign(x)
}

impl Generator {
    /// The `0..1` interpolation parameter for one draw over `lo..hi`.
    fn t01(dist: u8, lo: f32, hi: f32, r: f32) -> (f32, bool) {
        let power = match dist {
            1 => {
                let z = std::f32::consts::SQRT_2 * erfinv(2.0 * r - 1.0);
                return (1.0 / (1.0 + (-z).exp()), true);
            }
            2 => 2.0,
            3 => 3.0,
            _ => return (r, true),
        };
        let (low, high) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        if low < 0.0 && high > 0.0 {
            // dd.exe's curve for a range crossing zero is not measured yet.
            return (r, false);
        }
        if high == low {
            return (0.0, true);
        }
        // Density proportional to |x|^(power - 1) over the sorted range, inverted from
        // its low end. dd.exe then applies that fraction from A towards B, so a
        // reversed range mirrors the curve.
        let (x0, x1) = (low.abs().powf(power), high.abs().powf(power));
        let magnitude = (x0 + (x1 - x0) * r).powf(1.0 / power);
        let value = if low >= 0.0 { magnitude } else { -magnitude };
        ((value - low) / (high - low), true)
    }
}

impl Vm<'_> {
    fn gen_number(&self, v: Val) -> f32 {
        if v.tag == 0x2A { v.as_f32() } else { 0.0 }
    }

    fn gen_vector(&self, f: &Frame, v: Val) -> Result<End, String> {
        match v.tag {
            0x00 => Ok(End::Vec { c: [0.0; 3], dim: 2 }),
            VEC_TAG => {
                let vec = self.vectors.borrow().get(v.data as usize).copied().ok_or("expected vector or list")?;
                Ok(End::Vec { c: [vec.x, vec.y, vec.z], dim: vec.dim.max(2) })
            }
            0x28 => {
                let items = f.lists().items(v.data);
                let mut c = [0.0; 3];
                for (slot, item) in c.iter_mut().zip(&items) {
                    *slot = self.gen_number(*item);
                }
                Ok(End::Vec { c, dim: if items.len() >= 3 { 3 } else { 2 } })
            }
            _ => Err("expected vector or list".into()),
        }
    }

    fn gen_color(&self, f: &Frame, v: Val) -> Result<End, String> {
        match v.tag {
            0x00 => Ok(End::Rgba { text: "#ffffff".into(), rgba: [255; 4] }),
            0x06 => {
                let text = self.string_of(v.data);
                let (rgb, alpha) = super::colors::parse(&text).ok_or("bad color value")?;
                let [_, r, g, b] = rgb.to_be_bytes();
                let a = alpha.unwrap_or(255);
                let text = if alpha.is_some() {
                    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
                } else {
                    format!("#{r:02x}{g:02x}{b:02x}")
                };
                Ok(End::Rgba { text, rgba: [r, g, b, a] })
            }
            0x28 => {
                let items: Vec<f32> = f.lists().items(v.data).iter().map(|item| self.gen_number(*item)).collect();
                let mut m = IDENTITY;
                match items.len() {
                    9 | 12 => {
                        for (i, value) in items.iter().enumerate() {
                            let (row, col) = (i / 3, i % 3);
                            m[if row == 3 { 16 } else { row * 4 } + col] = *value;
                        }
                    }
                    16 | 20 => m[..items.len()].copy_from_slice(&items),
                    _ => return Err("bad color value".into()),
                }
                Ok(End::Matrix(m))
            }
            // dd.exe reads a number or a vector as the identity colour matrix.
            _ => Ok(End::Matrix(IDENTITY)),
        }
    }

    /// Opcode 0x15e `MakeGenerator(type, rand, A, B)`: a native generator value.
    /// `/generator/New` passes its arguments in that order. A generator value as the
    /// type copies it (the operator procs build `new /generator(_binobj + x)`).
    pub(crate) fn make_generator(&self, f: &Frame, stack_args: &[Val]) -> Result<Val, String> {
        let raw = |i: usize| stack_args.get(i).copied().unwrap_or_else(Val::null);
        if raw(0).tag == BINOBJ {
            return Ok(raw(0));
        }
        let args = [raw(0), raw(2), raw(3), raw(1)];
        let arg = |i: usize| args[i];
        let kind = if arg(0).tag == 0x06 {
            let name = self.string_of(arg(0).data);
            match name.as_str() {
                "num" => Kind::Num,
                "vector" => Kind::Vector,
                "box" => Kind::Box,
                "color" => Kind::Color,
                "circle" => Kind::Circle,
                "sphere" => Kind::Sphere,
                "square" => Kind::Square,
                "cube" => Kind::Cube,
                _ => return Err(format!("unknown generator type {name}")),
            }
        } else {
            Kind::Blank
        };
        let (a, b) = match kind {
            Kind::Blank => (End::Num(0.0), End::Num(0.0)),
            Kind::Vector | Kind::Box => (self.gen_vector(f, arg(1))?, self.gen_vector(f, arg(2))?),
            Kind::Color => {
                let (a, b) = (self.gen_color(f, arg(1))?, self.gen_color(f, arg(2))?);
                // One matrix end makes both ends matrices.
                match (&a, &b) {
                    (End::Matrix(_), End::Rgba { rgba, .. }) => (a.clone(), End::Matrix(rgba_matrix(*rgba))),
                    (End::Rgba { rgba, .. }, End::Matrix(_)) => (End::Matrix(rgba_matrix(*rgba)), b.clone()),
                    _ => (a, b),
                }
            }
            _ => (End::Num(self.gen_number(arg(1))), End::Num(self.gen_number(arg(2)))),
        };
        let dist = arg(3).as_f32();
        let dist = if arg(3).tag == 0x2A && (1.0..=3.0).contains(&dist) && dist.fract() == 0.0 { dist as u8 } else { 0 };
        let mut generators = self.generators.borrow_mut();
        let id = generators.len() as u32;
        generators.insert(id, Generator { kind, a, b, dist });
        Ok(Val { tag: BINOBJ, data: id })
    }

    pub(crate) fn generator_of(&self, value: Val) -> Option<Generator> {
        (value.tag == BINOBJ).then(|| self.generators.borrow().get(&value.data).cloned()).flatten()
    }

    fn gen_num_text(&self, x: f32) -> String {
        self.render_val(&Val::num(x))
    }

    fn end_text(&self, end: &End) -> String {
        match end {
            End::Num(x) => self.gen_num_text(*x),
            End::Vec { c, .. } => format!(
                "list({},{},{})",
                self.gen_num_text(c[0]),
                self.gen_num_text(c[1]),
                self.gen_num_text(c[2])
            ),
            End::Rgba { text, .. } => format!("\"{text}\""),
            End::Matrix(m) => {
                let rows: Vec<String> = m
                    .chunks(4)
                    .map(|row| row.iter().map(|x| self.gen_num_text(*x)).collect::<Vec<_>>().join(", "))
                    .collect();
                format!("list({})", rows.join(","))
            }
        }
    }

    /// `"[G]"`: `generator("num", 1, 2, UNIFORM_RAND)`. dd.exe prints a colour
    /// generator's first end twice; a non-text type prints as "".
    pub(crate) fn generator_text(&self, value: Val) -> Option<String> {
        let g = self.generator_of(value)?;
        let name = match g.kind {
            Kind::Blank => return Some(String::new()),
            Kind::Num => "num",
            Kind::Vector => "vector",
            Kind::Box => "box",
            Kind::Color => "color",
            Kind::Circle => "circle",
            Kind::Sphere => "sphere",
            Kind::Square => "square",
            Kind::Cube => "cube",
        };
        let second = if g.kind == Kind::Color { &g.a } else { &g.b };
        Some(format!(
            "generator(\"{name}\", {}, {}, {})",
            self.end_text(&g.a),
            self.end_text(second),
            DIST_NAMES[g.dist as usize]
        ))
    }

    fn push_gen_vector(&self, dim: u8, c: [f32; 3]) -> Val {
        let mut vecs = self.vectors.borrow_mut();
        let id = vecs.len() as u32;
        vecs.push(Vector { dim, x: c[0], y: c[1], z: c[2] });
        Val { tag: VEC_TAG, data: id }
    }

    /// One value from `lo..hi` with the generator's distribution.
    fn gen_draw(&self, f: &Frame, dist: u8, lo: f32, hi: f32) -> f32 {
        let (t, exact) = Generator::t01(dist, lo, hi, self.next_rand());
        if !exact {
            self.diagnose(
                f,
                format!("generator {} over a range crossing zero ({lo} to {hi}) is not dd.exe's curve", DIST_NAMES[dist as usize]),
            );
        }
        lo + (hi - lo) * t
    }

    /// The `Rand` opcode on a generator value (`/generator/proc/Rand`).
    pub(crate) fn generator_rand(&self, f: &Frame, value: Val) -> Option<Val> {
        let g = self.generator_of(value)?;
        let number = |end: &End| if let End::Num(x) = end { *x } else { 0.0 };
        let (a, b) = (number(&g.a), number(&g.b));
        Some(match g.kind {
            Kind::Blank => Val::num(self.next_rand()),
            Kind::Num => Val::num(self.gen_draw(f, g.dist, a, b)),
            Kind::Vector | Kind::Box => {
                let (End::Vec { c: ca, dim: da }, End::Vec { c: cb, dim: db }) = (&g.a, &g.b) else {
                    return Some(Val::null());
                };
                let dim = (*da).max(*db);
                let mut out = [0.0f32; 3];
                if g.kind == Kind::Vector {
                    let t = self.gen_draw(f, g.dist, 0.0, 1.0);
                    for i in 0..3 {
                        out[i] = ca[i] + (cb[i] - ca[i]) * t;
                    }
                } else {
                    for i in 0..dim as usize {
                        out[i] = self.gen_draw(f, g.dist, ca[i], cb[i]);
                    }
                }
                self.push_gen_vector(dim, out)
            }
            Kind::Circle | Kind::Sphere => {
                let radius = self.gen_draw(f, g.dist, a, b);
                let n = if g.kind == Kind::Circle { 2 } else { 3 };
                let mut window: Vec<f32> = (0..n).map(|_| 2.0 * self.next_rand() - 1.0).collect();
                loop {
                    let length = window.iter().map(|c| c * c).sum::<f32>().sqrt();
                    if length > 0.0 && length <= 1.0 {
                        let mut out = [0.0f32; 3];
                        for (slot, c) in out.iter_mut().zip(&window) {
                            *slot = c / length * radius;
                        }
                        break self.push_gen_vector(n as u8, out);
                    }
                    window.remove(0);
                    window.push(2.0 * self.next_rand() - 1.0);
                }
            }
            Kind::Square => {
                let m = self.gen_draw(f, g.dist, a, b);
                let p = self.next_rand() * 4.0;
                let side = (p as usize).min(3);
                let s = 2.0 * (p - side as f32) - 1.0;
                let [x, y] = [[s, -1.0], [-s, 1.0], [1.0, s], [-1.0, -s]][side];
                self.push_gen_vector(2, [x * m, y * m, 0.0])
            }
            Kind::Cube => {
                let m = self.gen_draw(f, g.dist, a, b);
                let p = self.next_rand() * 6.0;
                let face = (p as usize).min(5);
                let s = 2.0 * (p - face as f32) - 1.0;
                let u = 2.0 * self.next_rand() - 1.0;
                let c = [
                    [s, u, 1.0],
                    [-s, -u, -1.0],
                    [s, 1.0, u],
                    [-s, -1.0, -u],
                    [1.0, u, s],
                    [-1.0, -u, -s],
                ][face];
                self.push_gen_vector(3, [c[0] * m, c[1] * m, c[2] * m])
            }
            Kind::Color => {
                let t = self.gen_draw(f, g.dist, 0.0, 1.0);
                match (&g.a, &g.b) {
                    (End::Rgba { rgba: x, .. }, End::Rgba { rgba: y, .. }) => {
                        let c: Vec<u8> = (0..4)
                            .map(|i| (f32::from(x[i]) + (f32::from(y[i]) - f32::from(x[i])) * t) as u8)
                            .collect();
                        let text = if c[3] == 255 {
                            format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
                        } else {
                            format!("#{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3])
                        };
                        Val { tag: 0x06, data: self.alloc_string(text) }
                    }
                    (End::Matrix(x), End::Matrix(y)) => {
                        let items = (0..20).map(|i| Val::num(x[i] + (y[i] - x[i]) * t)).collect();
                        Val { tag: 0x28, data: f.push_list(items) }
                    }
                    _ => Val::null(),
                }
            }
        })
    }
}

/// A colour as the matrix that maps white to it.
fn rgba_matrix(rgba: [u8; 4]) -> [f32; 20] {
    let mut m = [0.0; 20];
    for i in 0..4 {
        m[i * 5] = f32::from(rgba[i]) / 255.0;
    }
    m
}

#[cfg(test)]
mod tests {
    use super::Generator;

    #[test]
    fn same_sign_linear_and_square_follow_the_measured_curves() {
        // dd.exe: generator("num", 10, 20, LINEAR_RAND) after rand() = 0.191519439 gives 12.5481405.
        let (t, exact) = Generator::t01(2, 10.0, 20.0, 0.191_519_44);
        assert!(exact && (10.0 + 10.0 * t - 12.548_14).abs() < 1e-3);
        // SQUARE_RAND over 10..20 gives 13.2773485.
        let (t, _) = Generator::t01(3, 10.0, 20.0, 0.191_519_44);
        assert!((10.0 + 10.0 * t - 13.277_349).abs() < 1e-3);
        // LINEAR_RAND from 20 down to 10 mirrors the curve: r = 0.0103741288 gives 19.8455811.
        let (t, _) = Generator::t01(2, 20.0, 10.0, 0.010_374_129);
        assert!((20.0 - 10.0 * t - 19.845_58).abs() < 1e-3);
        // Negative ranges: -20..-10 SQUARE_RAND, r = 0.41702199, gives -17.191431.
        let (t, _) = Generator::t01(3, -20.0, -10.0, 0.417_022);
        assert!((-20.0 + 10.0 * t + 17.191_431).abs() < 1e-3);
        assert!(!Generator::t01(2, -20.0, 20.0, 0.5).1);
    }

    #[test]
    fn normal_matches_dd_to_float_precision() {
        // dd.exe: generator("num", 10, 20, NORMAL_RAND) after rand() = 0.0103741288 gives 10.9027071.
        let (t, _) = Generator::t01(1, 10.0, 20.0, 0.010_374_129);
        assert!((10.0 + 10.0 * t - 10.902_707).abs() < 1e-3);
        let (t, _) = Generator::t01(1, 10.0, 20.0, 0.967_029_8);
        assert!((10.0 + 10.0 * t - 18.627_411).abs() < 1e-3);
    }
}
