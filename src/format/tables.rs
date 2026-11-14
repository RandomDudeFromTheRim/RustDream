//! DMB section and string-table discovery.

use crate::binary::{parse_grid, xorjump9, Header, Reader};

pub(crate) fn parse_lists(data: &[u8], large: bool, off: usize) -> Option<(usize, usize)> {
    if off + 2 > data.len() {
        return None;
    }
    let mut r = Reader::new(data, off);
    let n = r.id(large) as usize;
    if n == 0 || n > 1_000_000 {
        return None;
    }
    for _ in 0..n {
        let len = r.u16() as usize;
        if r.p + len * if large { 4 } else { 2 } > data.len() {
            return None;
        }
        for _ in 0..len {
            r.id(large);
        }
    }
    Some((r.p, n))
}

pub(crate) fn parse_procs(data: &[u8], vgen: u32, large: bool, off: usize, list_count: usize) -> Option<(usize, usize)> {
    if off + 2 > data.len() {
        return None;
    }
    let mut r = Reader::new(data, off);
    let n = r.id(large) as usize;
    if n == 0 || n > 1_000_000 {
        return None;
    }
    for i in 0..n {
        if vgen >= 224 || large {
            r.id(large);
        }
        r.id(large); // name
        r.id(large); // desc
        r.id(large); // verbCategory
        let u1 = r.u8();
        let u2 = r.u8();
        let flags = r.u8();
        let mut extra = String::new();
        if flags >= 0x80 {
            let x = r.u32();
            let y = r.u8();
            extra = format!(" extra={:x}/{:x}", x, y);
        }
        let code = r.id(large);
        let locals = r.id(large);
        let args = r.id(large);
        if [31usize, 32, 1000, 2994, 2995, 2996].contains(&i) {
            eprintln!("[procraw] i={} u1={} u2={} flags={:#x}{} code={} locals={} args={}", i, u1, u2, flags, extra, code, locals, args);
        }
        let ok = |v: u32| v == 0xFFFF || (v as usize) < list_count;
        if !ok(code) || !ok(locals) || !ok(args) {
            return None;
        }
        if r.p > data.len() {
            return None;
        }
    }
    Some((r.p, n))
}

pub(crate) fn parse_vars(data: &[u8], vgen: u32, lhs: u32, large: bool, off: usize) -> Option<(usize, usize)> {
    if off + 2 > data.len() {
        return None;
    }
    let mut r = Reader::new(data, off);
    let n = r.id(large) as usize;
    if n > 1_000_000 {
        return None;
    }
    for _ in 0..n {
        r.u8();
        r.u32();
        r.id(large);
        if r.p > data.len() {
            return None;
        }
    }
    if vgen >= 512 && lhs >= 512 {
        r.u32();
    }
    Some((r.p, n))
}

pub(crate) fn parse_sb7(data: &[u8], large: bool, off: usize) -> Option<(usize, usize)> {
    if off + 2 > data.len() {
        return None;
    }
    let mut r = Reader::new(data, off);
    let n = r.id(large) as usize;
    if n > 1_000_000 {
        return None;
    }
    for _ in 0..n {
        r.id(large);
        if r.p > data.len() {
            return None;
        }
    }
    Some((r.p, n))
}

pub(crate) fn parse_instances(data: &[u8], large: bool, off: usize) -> Option<(usize, usize)> {
    if off + 2 > data.len() {
        return None;
    }
    let mut r = Reader::new(data, off);
    let n = r.id(large) as usize;
    if n > 1_000_000 {
        return None;
    }
    for _ in 0..n {
        r.u8();
        r.u32();
        r.id(large);
        if r.p > data.len() {
            return None;
        }
    }
    Some((r.p, n))
}

/// Find the list table by validating the whole chain lists->procs->vars->sb7->instances
/// and requiring the remainder to be small (tail blocks).
pub(crate) fn discover(data: &[u8], h: &Header) -> Option<(usize, usize, usize, usize, usize, usize)> {
    let mut best: Option<(usize, usize, usize, usize, usize, usize)> = None;
    let mut best_rem = usize::MAX;
    let start = 0x40usize;
    for off in start..data.len().saturating_sub(8) {
        let Some((lend, ln)) = parse_lists(data, h.large, off) else { continue };
        let Some((pend, pn)) = parse_procs(data, h.vgen, h.large, lend, ln) else { continue };
        let Some((vend, vn)) = parse_vars(data, h.vgen, h.lhs, h.large, pend) else { continue };
        let Some((send, _)) = parse_sb7(data, h.large, vend) else { continue };
        let Some((iend, inn)) = parse_instances(data, h.large, send) else { continue };
        let rem = data.len().saturating_sub(iend);
        if pn > 0 && vn > 0 && inn > 0 && ln >= pn && rem >= 8 && rem < 1 << 16 && rem < best_rem {
            best_rem = rem;
            best = Some((off, ln, pn, vn, inn, iend));
        }
    }
    best
}

/// Validate the lists->procs->vars->sb7->instances chain at `off`.
pub(crate) fn try_chain(data: &[u8], h: &Header, off: usize) -> Option<(usize, usize, usize, usize, usize)> {
    let (lend, ln) = parse_lists(data, h.large, off)?;
    let (pend, pn) = parse_procs(data, h.vgen, h.large, lend, ln)?;
    let (vend, vn) = parse_vars(data, h.vgen, h.lhs, h.large, pend)?;
    let (send, _) = parse_sb7(data, h.large, vend)?;
    let (iend, inn) = parse_instances(data, h.large, send)?;
    let rem = data.len().saturating_sub(iend);
    if pn == 0 || vn == 0 || inn == 0 || ln < pn || rem < 8 || rem >= 1 << 20 {
        return None;
    }
    Some((ln, pn, vn, inn, iend))
}

/// Cheap scan for the largest run of printable-after-XORJUMP9 positions.
pub(crate) fn find_string_region(data: &[u8], base: usize) -> (usize, usize) {
    let mut best = (0usize, 0usize);
    let mut cur_start = 0usize;
    let mut cur_len = 0usize;
    let mut p = 0x30usize;
    while p + 12 <= data.len() {
        let key = ((p - base) & 0xFF) as u8;
        let mut k = key;
        let mut printable = 0;
        for j in 0..12 {
            let b = data[p + j] ^ k;
            if (32..127).contains(&b) {
                printable += 1;
            }
            k = k.wrapping_add(9);
        }
        if printable >= 10 {
            if cur_len == 0 {
                cur_start = p;
            }
            cur_len += 1;
        } else {
            if cur_len > best.1 {
                best = (cur_start, cur_len);
            }
            cur_len = 0;
        }
        p += 1;
    }
    if cur_len > best.1 {
        best = (cur_start, cur_len);
    }
    best
}

/// Parse strings forward from `p`, stopping when an entry is not printable text.
pub(crate) fn string_region_end(data: &[u8], base: usize, mut p: usize) -> usize {
    loop {
        let lp = p;
        if p + 2 > data.len() {
            return lp;
        }
        let raw = u16::from_le_bytes([data[p], data[p + 1]]);
        let mut len = (raw ^ (((lp - base) & 0xFFFF) as u16)) as usize;
        p += 2;
        while len == 0xFFFF {
            if p + 2 > data.len() {
                return lp;
            }
            let raw2 = u16::from_le_bytes([data[p], data[p + 1]]);
            p += 2;
            len = (raw2 ^ (((p - 2 - base) & 0xFFFF) as u16)) as usize;
        }
        if p + len > data.len() || len > 1 << 20 {
            return lp;
        }
        let key = ((p - base) & 0xFF) as u8;
        let dec = xorjump9(&data[p..p + len], key);
        if len > 0 {
            let printable = dec.iter().filter(|&&b| (32..127).contains(&b)).count();
            if printable * 10 < len * 9 {
                return lp;
            }
        }
        p += len;
    }
}

/// Discovery by string region + chain probe around its end.
pub(crate) fn parse_string_entries(data: &[u8], base: usize, start: usize) -> (usize, usize, usize) {
    let mut p = start;
    let mut n = 0usize;
    let mut sum = 0usize;
    loop {
        let lp = p;
        if p + 2 > data.len() {
            return (n, p, sum);
        }
        let k = ((lp - base) & 0xFFFF) as u16;
        let raw = u16::from_le_bytes([data[p], data[p + 1]]);
        let mut len = (raw ^ k) as usize;
        p += 2;
        while len == 0xFFFF {
            if p + 2 > data.len() {
                return (n, lp, sum);
            }
            let k2 = ((p - base) & 0xFFFF) as u16;
            let raw2 = u16::from_le_bytes([data[p], data[p + 1]]);
            p += 2;
            len = (raw2 ^ k2) as usize;
        }
        if len > 1 << 17 || p + len > data.len() {
            return (n, lp, sum);
        }
        if len > 0 {
            let key = ((p - base) & 0xFF) as u8;
            let dec = xorjump9(&data[p..p + len], key);
            if dec.iter().any(|&b| b < 32) {
                return (n, lp, sum);
            }
        }
        p += len;
        sum += len + 1;
        n += 1;
    }
}

pub(crate) fn find_string_table(data: &[u8], base: usize, total: usize) -> Option<(usize, usize, usize)> {
    let mut best = (0usize, 0usize, 0usize);
    let mut s = 0x30usize;
    while s + 4 <= data.len() {
        let mut q = s;
        let mut ok = true;
        for _ in 0..6 {
            if q + 2 > data.len() {
                ok = false;
                break;
            }
            let k = ((q - base) & 0xFFFF) as u16;
            let raw = u16::from_le_bytes([data[q], data[q + 1]]);
            let l = (raw ^ k) as usize;
            if l > 300 || q + 2 + l > data.len() {
                ok = false;
                break;
            }
            if l > 0 {
                let key = ((q + 2 - base) & 0xFF) as u8;
                let dec = xorjump9(&data[q + 2..q + 2 + l], key);
                if dec.iter().any(|&b| b < 32) {
                    ok = false;
                    break;
                }
            }
            q += 2 + l;
        }
        if ok {
            let (n, end, sum) = parse_string_entries(data, base, s);
            if n > 100 {
                let diff = sum.abs_diff(total);
                if diff * 5 <= total {
                    return Some((s, n, end));
                }
            }
            if n > best.1 {
                best = (s, n, end);
            }
            s = end.max(s + 1);
        } else {
            s += 1;
        }
    }
    if best.1 > 100 {
        Some(best)
    } else {
        None
    }
}

pub(crate) fn parse_entries_bound(data: &[u8], base: usize, start: usize, bound: usize) -> (usize, usize) {
    let mut p = start;
    let mut n = 0usize;
    loop {
        if p + 2 > data.len() || p > bound {
            return (n, p);
        }
        let lp = p;
        let k = ((lp - base) & 0xFFFF) as u16;
        let raw = u16::from_le_bytes([data[p], data[p + 1]]);
        let len = (raw ^ k) as usize;
        p += 2;
        if len > 1 << 17 || p + len > bound {
            return (n, p - 2);
        }
        if len > 0 {
            let key = ((p - base) & 0xFF) as u8;
            let dec = xorjump9(&data[p..p + len], key);
            let bad = dec.iter().filter(|&&b| b < 32).count();
            if bad * 5 > len {
                return (n, lp);
            }
        }
        p += len;
        n += 1;
    }
}

pub(crate) fn refine_string_start(data: &[u8], base: usize, bound: usize, total: usize) -> Option<(usize, usize)> {
    let win = 2_000_000usize;
    let lo = bound.saturating_sub(total + win);
    let hi = bound.saturating_sub(total.saturating_sub(win));
    let mut s = lo;
    while s + 8 < hi.min(data.len()) {
        let mut q = s;
        let mut ok = true;
        for _ in 0..6 {
            if q + 2 > data.len() {
                ok = false;
                break;
            }
            let k = ((q - base) & 0xFFFF) as u16;
            let raw = u16::from_le_bytes([data[q], data[q + 1]]);
            let l = (raw ^ k) as usize;
            if l > 300 || q + 2 + l > data.len() {
                ok = false;
                break;
            }
            if l > 0 {
                let key = ((q + 2 - base) & 0xFF) as u8;
                let dec = xorjump9(&data[q + 2..q + 2 + l], key);
                if dec.iter().any(|&b| b < 32) {
                    ok = false;
                    break;
                }
            }
            q += 2 + l;
        }
        if ok {
            let (n, end) = parse_entries_bound(data, base, s, bound);
            if n > 1000 && end.abs_diff(bound) <= 16 {
                return Some((s, n));
            }
        }
        s += 1;
    }
    None
}

pub(crate) fn discover_by_strings(data: &[u8], h: &Header) -> Option<(usize, usize, usize, usize, usize, usize)> {
    let _ = find_string_region(data, h.base);
    let total_str = parse_grid(data, h).3 as usize;
    let (start, n, end) = find_string_table(data, h.base, total_str)?;
    eprintln!("string table start=0x{start:x} n={n} end=0x{end:x}");
    for d in 0..64usize {
        let off = end + d;
        let Some((lend, ln)) = parse_lists(data, h.large, off) else { continue };
        eprintln!("  d={d} lists@0x{off:x} ok ln={ln} end=0x{lend:x}");
        let Some((pend, pn)) = parse_procs(data, h.vgen, h.large, lend, ln) else {
            eprintln!("    procs failed @0x{lend:x}");
            continue;
        };
        eprintln!("    procs ok pn={pn} end=0x{pend:x}");
        let Some((vend, vn)) = parse_vars(data, h.vgen, h.lhs, h.large, pend) else {
            eprintln!("    vars failed @0x{pend:x}");
            continue;
        };
        eprintln!("    vars ok vn={vn} end=0x{vend:x}");
        let Some((send, _)) = parse_sb7(data, h.large, vend) else {
            eprintln!("    sb7 failed @0x{vend:x}");
            continue;
        };
        let Some((iend, inn)) = parse_instances(data, h.large, send) else {
            eprintln!("    instances failed @0x{send:x}");
            continue;
        };
        eprintln!("    instances ok inn={inn} end=0x{iend:x} rem={}", data.len() - iend);
        if pn > 0 && vn > 0 && inn > 0 && ln >= pn {
            let total_str = parse_grid(data, h).3 as usize;
            if let Some((ts, tn)) = refine_string_start(data, h.base, end, total_str) {
                eprintln!("refined string start=0x{ts:x} n={tn} (bound=0x{end:x})");
            } else {
                eprintln!("refine failed (bound=0x{end:x})");
            }
            return Some((off, ln, pn, vn, inn, iend));
        }
    }
    None
}

