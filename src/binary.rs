//! Low-level BYOND DMB binary reading primitives and grid/string decoding.

#[derive(Default)]
pub(crate) struct Header {
    pub(crate) vgen: u32,
    pub(crate) lhs: u32,
    pub(crate) rhs: u32,
    pub(crate) flags: u32,
    pub(crate) large: bool,
    pub(crate) base: usize,
}

pub(crate) struct Reader<'a> {
    pub(crate) d: &'a [u8],
    pub(crate) p: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(d: &'a [u8], p: usize) -> Self {
        Self { d, p }
    }
    pub(crate) fn u8(&mut self) -> u8 {
        if self.p + 1 > self.d.len() {
            self.p = self.d.len();
            return 0;
        }
        let v = self.d[self.p];
        self.p += 1;
        v
    }
    pub(crate) fn u16(&mut self) -> u16 {
        if self.p + 2 > self.d.len() {
            self.p = self.d.len();
            return 0;
        }
        let v = u16::from_le_bytes([self.d[self.p], self.d[self.p + 1]]);
        self.p += 2;
        v
    }
    pub(crate) fn u32(&mut self) -> u32 {
        if self.p + 4 > self.d.len() {
            self.p = self.d.len();
            return 0;
        }
        let v = u32::from_le_bytes([
            self.d[self.p],
            self.d[self.p + 1],
            self.d[self.p + 2],
            self.d[self.p + 3],
        ]);
        self.p += 4;
        v
    }
    pub(crate) fn f32(&mut self) -> f32 {
        f32::from_bits(self.u32())
    }
    pub(crate) fn id(&mut self, large: bool) -> u32 {
        if large {
            self.u32()
        } else {
            self.u16() as u32
        }
    }
}

pub(crate) fn parse_header(data: &[u8]) -> Header {
    let mut h = Header::default();
    let mut pos = 0usize;
    loop {
        let eol = data[pos..].iter().position(|&b| b == b'\n').map(|i| pos + i).expect("header eol");
        let line = &data[pos..eol];
        if line.first() == Some(&b'#') {
            pos = eol + 1;
            continue;
        }
        let text = std::str::from_utf8(line).expect("utf8 header");
        assert!(text.starts_with("world bin v"), "bad header: {text}");
        h.base = pos;
        h.vgen = text[11..].parse().expect("gen");
        pos = eol + 1;
        break;
    }
    let eol = data[pos..].iter().position(|&b| b == b'\n').map(|i| pos + i).expect("compat eol");
    let text = std::str::from_utf8(&data[pos..eol]).expect("utf8 compat");
    let bits: Vec<&str> = text.trim_start_matches("min compatibility v").split(' ').collect();
    h.lhs = bits[0].parse().expect("lhs");
    h.rhs = if bits.len() > 1 { bits[1].parse().expect("rhs") } else { h.lhs };
    h.flags = u32::from_le_bytes([data[eol + 1], data[eol + 2], data[eol + 3], data[eol + 4]]);
    h.large = h.flags & 0x4000_0000 != 0;
    h
}

pub(crate) fn parse_grid(data: &[u8], h: &Header) -> (u16, u16, u16, u32, usize) {
    let mut r = Reader::new(data, h.base);
    r.p = data[..].iter().position(|&b| b == b'\n').unwrap() + 1;
    let eol = r.p + data[r.p..].iter().position(|&b| b == b'\n').unwrap();
    r.p = eol + 1;
    let _flags = r.u32();
    if h.flags & 0x8000_0000 != 0 {
        let _ = r.u32();
    }
    let w = r.u16();
    let hgt = r.u16();
    let z = r.u16();
    let total = (w as u32) * (hgt as u32) * (z as u32);
    let mut got = 0u32;
    while got < total {
        let _turf = r.id(h.large);
        let _area = r.id(h.large);
        let _extra = r.id(h.large);
        let dup = r.u8() as u32;
        got += dup;
    }
    let total_str = r.u32();
    (w, hgt, z, total_str, r.p)
}

pub(crate) fn xorjump9(buf: &[u8], key: u8) -> Vec<u8> {
    let mut k = key;
    buf.iter()
        .map(|&b| {
            let o = b ^ k;
            k = k.wrapping_add(9);
            o
        })
        .collect()
}

pub(crate) fn parse_strings(data: &[u8], base: usize, mut p: usize, n: usize, end: usize) -> Vec<Vec<u8>> {
    let mut out = Vec::with_capacity(n);
    while out.len() < n && p + 2 <= end {
        let mut total = 0usize;
        loop {
            if p + 2 > end {
                return out;
            }
            let lp = p;
            let raw = u16::from_le_bytes([data[p], data[p + 1]]);
            p += 2;
            let len = (raw ^ (((lp - base) & 0xFFFF) as u16)) as usize;
            if len == 0xFFFF {
                total += 0xFFFF;
                if total > 0x40000 {
                    return out;
                }
                continue;
            }
            total += len;
            break;
        }
        if p + total > end || total > 0x40000 {
            return out;
        }
        let key = ((p - base) & 0xFF) as u8;
        let dec = xorjump9(&data[p..p + total], key);
        out.push(dec);
        p += total;
    }
    out
}


pub(crate) fn parse_grid_runs(data: &[u8], h: &Header) -> Option<(u16, u16, u16, Vec<(u32, u32, u32, u32)>)> {
    let mut r = Reader::new(data, h.base);
    r.p = data.iter().position(|&b| b == b'\n')? + 1;
    let eol = r.p + data[r.p..].iter().position(|&b| b == b'\n')?;
    r.p = eol + 1;
    let _flags = r.u32();
    if h.flags & 0x8000_0000 != 0 {
        r.u32();
    }
    let w = r.u16();
    let hh = r.u16();
    let z = r.u16();
    let total = (w as u32) * (hh as u32) * (z as u32);
    let mut runs = Vec::new();
    let mut got = 0u32;
    while got < total {
        let t = r.id(h.large);
        let a = r.id(h.large);
        let e = r.id(h.large);
        let dup = r.u8() as u32;
        if dup == 0 {
            break;
        }
        got += dup;
        runs.push((t, a, e, dup));
    }
    Some((w, hh, z, runs))
}

