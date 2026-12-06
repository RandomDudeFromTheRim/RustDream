//! Low-level BYOND DMB binary reading primitives and grid/string decoding.

#[derive(Default, Debug)]
pub(crate) struct Header {
    pub(crate) vgen: u32,
    pub(crate) lhs: u32,
    pub(crate) rhs: u32,
    pub(crate) flags: u32,
    pub(crate) flags2: u32,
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

/// Parse the DMB text header: `#` lines are skipped (DD ignores them, `#!` included),
/// then `world bin v<GEN>`, `min compatibility v<LHS>[ <RHS>]` and the flags word
/// (a second u32 follows when bit 31 is set). DD refuses worlds older than GEN 222
/// and worlds that need a newer server than 516.
pub(crate) fn try_parse_header(data: &[u8]) -> Result<Header, String> {
    let line_end = |from: usize| {
        data.get(from..)
            .and_then(|rest| rest.iter().position(|&b| b == b'\n'))
            .map(|i| from + i)
            .ok_or_else(|| "corrupt headers in world file".to_string())
    };
    let mut h = Header::default();
    let mut pos = 0usize;
    while data.get(pos) == Some(&b'#') {
        pos = line_end(pos)? + 1;
    }
    let eol = line_end(pos)?;
    let line = &data[pos..eol];
    let Some(ver) = line.strip_prefix(b"world bin v") else {
        return Err("Bad world!".into());
    };
    // DD converts a file whose line ends were turned into CRLF before reading on.
    // rustyond reads the buffer it was given, so it reports the corruption instead.
    if ver.last() == Some(&b'\r') {
        return Err("end of line corruption (CRLF line ends in the world file)".into());
    }
    h.base = pos;
    h.vgen = std::str::from_utf8(ver)
        .ok()
        .and_then(|t| t.parse().ok())
        .ok_or_else(|| "Bad world!".to_string())?;
    if h.vgen < 222 {
        return Err(format!("Error: world out of date (compiled for version {}).", h.vgen));
    }
    pos = eol + 1;
    let eol = line_end(pos)?;
    let compat = std::str::from_utf8(&data[pos..eol])
        .ok()
        .and_then(|t| t.strip_prefix("min compatibility v"))
        .ok_or_else(|| "Bad world!".to_string())?;
    let mut bits = compat.split(' ');
    let mut number = || bits.next().and_then(|t| t.parse::<u32>().ok());
    h.lhs = number().ok_or_else(|| "Bad world!".to_string())?;
    h.rhs = number().unwrap_or(h.lhs);
    if h.lhs > 516 {
        return Err(format!(
            "Error: server is out of date (world compiled for at least version {}).",
            h.lhs
        ));
    }
    let flags = data.get(eol + 1..eol + 5).ok_or_else(|| "corrupt headers in world file".to_string())?;
    h.flags = u32::from_le_bytes(flags.try_into().unwrap());
    if h.flags & 0x8000_0000 != 0 {
        let flags2 = data.get(eol + 5..eol + 9).ok_or_else(|| "corrupt headers in world file".to_string())?;
        h.flags2 = u32::from_le_bytes(flags2.try_into().unwrap());
    }
    h.large = h.flags & 0x4000_0000 != 0;
    Ok(h)
}

pub(crate) fn parse_header(data: &[u8]) -> Header {
    try_parse_header(data).unwrap_or_else(|err| panic!("cannot load world: {err}"))
}

/// Position of the map grid: after the two header lines and the flags word(s).
fn grid_start(data: &[u8], h: &Header) -> Option<usize> {
    let first = h.base + data.get(h.base..)?.iter().position(|&b| b == b'\n')? + 1;
    let second = first + data.get(first..)?.iter().position(|&b| b == b'\n')? + 1;
    Some(second + 4 + if h.flags & 0x8000_0000 != 0 { 4 } else { 0 })
}

/// Walk the map grid runs. DD rejects a run that overflows the map ("corrupt map
/// data in world file"), and reading past EOF gives such a run, so both end the
/// walk with `None`. A zero-length run is legal and covers no turfs.
fn walk_grid(data: &[u8], h: &Header, mut run: impl FnMut(u32, u32, u32, u32)) -> Option<(u16, u16, u16, usize)> {
    let mut r = Reader::new(data, grid_start(data, h)?);
    if r.p + 6 > data.len() {
        return None;
    }
    let w = r.u16();
    let hgt = r.u16();
    let z = r.u16();
    let total = (w as u64) * (hgt as u64) * (z as u64);
    let id_bytes = if h.large { 4 } else { 2 };
    let mut got = 0u64;
    while got < total {
        if r.p + 3 * id_bytes + 1 > data.len() {
            return None;
        }
        let turf = r.id(h.large);
        let area = r.id(h.large);
        let extra = r.id(h.large);
        let dup = r.u8() as u32;
        got += dup as u64;
        if got > total {
            return None;
        }
        if dup != 0 {
            run(turf, area, extra, dup);
        }
    }
    Some((w, hgt, z, r.p))
}

/// Grid dimensions, the total string byte count that follows the grid, and the
/// offset after it. A corrupt grid reports an empty map ending at EOF, so the
/// table walk after it fails instead of reading garbage.
pub(crate) fn parse_grid(data: &[u8], h: &Header) -> (u16, u16, u16, u32, usize) {
    match walk_grid(data, h, |_, _, _, _| {}) {
        Some((w, hgt, z, p)) => {
            let mut r = Reader::new(data, p);
            let total_str = r.u32();
            (w, hgt, z, total_str, r.p)
        }
        None => (0, 0, 0, 0, data.len()),
    }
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
                continue;
            }
            total += len;
            break;
        }
        if p + total > end {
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
    let mut runs = Vec::new();
    let (w, hh, z, _) = walk_grid(data, h, |t, a, e, dup| runs.push((t, a, e, dup)))?;
    Some((w, hh, z, runs))
}

#[cfg(test)]
mod tests {
    use super::{parse_grid, parse_grid_runs, try_parse_header};

    /// A narrow-id file: optional `#` lines, the two header lines, flags, a 2x1x1 grid.
    fn dmb(prefix: &str, ver: u32, compat: &str, runs: &[(u16, u8)]) -> Vec<u8> {
        let mut d = format!("{prefix}world bin v{ver}\nmin compatibility v{compat}\n").into_bytes();
        d.extend_from_slice(&0x140u32.to_le_bytes());
        for v in [2u16, 1, 1] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        for &(turf, dup) in runs {
            for id in [turf, 0, 0xFFFF] {
                d.extend_from_slice(&id.to_le_bytes());
            }
            d.push(dup);
        }
        d.extend_from_slice(&1234u32.to_le_bytes());
        d
    }

    #[test]
    fn header_versions_and_comment_lines() {
        let h = try_parse_header(&dmb("#! dd\n# note\n", 516, "514 468", &[(1, 2)])).unwrap();
        assert_eq!((h.vgen, h.lhs, h.rhs, h.flags, h.base), (516, 514, 468, 0x140, 13));
        let one = try_parse_header(&dmb("", 516, "514", &[(1, 2)])).unwrap();
        assert_eq!((one.lhs, one.rhs), (514, 514));
        assert!(try_parse_header(&dmb("", 221, "221", &[])).unwrap_err().contains("out of date"));
        assert!(try_parse_header(&dmb("", 517, "517", &[])).unwrap_err().contains("server is out of date"));
        let crlf = b"world bin v516\r\nmin compatibility v514\r\n\0\0\0\0".to_vec();
        assert!(try_parse_header(&crlf).unwrap_err().contains("end of line"));
    }

    #[test]
    fn grid_starts_after_comment_lines() {
        let d = dmb("# a comment\n", 516, "514 468", &[(7, 2)]);
        let h = try_parse_header(&d).unwrap();
        assert_eq!(parse_grid_runs(&d, &h).unwrap(), (2, 1, 1, vec![(7, 0, 0xFFFF, 2)]));
        assert_eq!(parse_grid(&d, &h).3, 1234);
    }

    #[test]
    fn grid_zero_runs_overflow_and_eof() {
        // A zero-length run covers nothing and the walk goes on.
        let d = dmb("", 516, "514", &[(3, 0), (7, 2)]);
        let h = try_parse_header(&d).unwrap();
        assert_eq!(parse_grid_runs(&d, &h).unwrap().3, vec![(7, 0, 0xFFFF, 2)]);
        // A run past the map size is corrupt.
        let d = dmb("", 516, "514", &[(7, 3)]);
        assert!(parse_grid_runs(&d, &try_parse_header(&d).unwrap()).is_none());
        // Zero runs up to EOF end the walk instead of spinning.
        let mut d = dmb("", 516, "514", &[(7, 0)]);
        d.truncate(d.len() - 4);
        let h = try_parse_header(&d).unwrap();
        assert!(parse_grid_runs(&d, &h).is_none());
        assert_eq!(parse_grid(&d, &h), (0, 0, 0, 0, d.len()));
    }
}
