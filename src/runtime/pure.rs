//! Built-ins that are plain functions of their arguments: `sign`, degree trig, radix
//! `text2num`, `spantext`, and the `values_*` list procs. Each rule here was measured
//! against dd.exe (tests/probes_diff/mathops, textops, valuesops).

use super::lists::Lists;
use super::state::Val;

/// The NaN x86 arithmetic produces (`inf - inf`), sign bit set; dd.exe prints it as
/// `-nan(ind)`.
pub(crate) const DEFAULT_NAN: f32 = f32::from_bits(0xFFC0_0000);

/// `sign(x)`: NaN and anything that isn't a number give 0.
pub(crate) fn sign(v: Val) -> f32 {
    if v.tag != 0x2A {
        return 0.0;
    }
    let x = v.as_f32();
    if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 }
}

/// `sin(x)` / `cos(x)` in degrees. dd.exe reduces the angle modulo 360 first, so
/// multiples of 90 come out exact (`cos(90)` is 0, not 6e-17). A non-number is 0.
pub(crate) fn trig_degrees(v: Val, cos: bool) -> f32 {
    let x = if v.tag == 0x2A { f64::from(v.as_f32()) } else { 0.0 };
    if !x.is_finite() {
        return DEFAULT_NAN;
    }
    let r = x.rem_euclid(360.0);
    // Exact quarter turns; sin is cos shifted by 90 degrees.
    let quarter = if cos { r } else { (r + 270.0).rem_euclid(360.0) };
    match quarter {
        q if q == 0.0 => 1.0,
        q if q == 90.0 || q == 270.0 => 0.0,
        q if q == 180.0 => -1.0,
        _ => {
            let rad = r.to_radians();
            (if cos { rad.cos() } else { rad.sin() }) as f32
        }
    }
}

/// `tan(x)` in degrees, reduced modulo 360 like `trig_degrees`: exactly 0 at 0 and 180,
/// `inf` at 90 and `-inf` at 270.
pub(crate) fn tan_degrees(v: Val) -> f32 {
    let x = if v.tag == 0x2A { f64::from(v.as_f32()) } else { 0.0 };
    if !x.is_finite() {
        return DEFAULT_NAN;
    }
    match x.rem_euclid(360.0) {
        r if r == 0.0 || r == 180.0 => 0.0,
        r if r == 90.0 => f32::INFINITY,
        r if r == 270.0 => f32::NEG_INFINITY,
        r => r.to_radians().tan() as f32,
    }
}

/// `arctan(x, y)`: the angle of (x, y) in degrees, 0 when both parts are below 1e-10.
pub(crate) fn arctan2_degrees(x: f32, y: f32) -> f32 {
    if x.abs() < 1e-10 && y.abs() < 1e-10 {
        return 0.0;
    }
    f64::from(y).atan2(f64::from(x)).to_degrees() as f32
}

/// The 24 bits BYOND's bit operators keep.
pub(crate) const BIT_MASK: u32 = 0x00FF_FFFF;

/// A bit operator's operand as a 32-bit integer (dd.exe, tests/probes_diff/numfmt):
/// truncated, with anything above 2^31 read as 0x7FFFFFFF and anything below -2^31 as
/// -0x7FFFFFFF. 2^31 itself wraps to 0x80000000. Callers mask with `BIT_MASK`.
pub(crate) fn bit_int(x: f32) -> u32 {
    if x > 2_147_483_648.0 {
        0x7FFF_FFFF
    } else if x < -2_147_483_648.0 {
        0x8000_0001
    } else {
        x as i64 as i32 as u32
    }
}

/// `a & b`, `a | b`, `a ^ b`, `~a`, `a << b`, `a >> b` on numbers, and their
/// assignment forms (`assign` true). `>>` masks its operand to 24 bits before
/// shifting; `>>=` masks only the result.
pub(crate) fn bit_op(op: &str, a: f32, b: f32, assign: bool) -> f32 {
    let (x, y) = (bit_int(a), bit_int(b));
    let shift = y & 31;
    let r = match op {
        "&" => x & y,
        "|" => x | y,
        "^" => x ^ y,
        "~" => !x,
        "<<" => x << shift,
        _ if assign => x >> shift,
        _ => (x & BIT_MASK) >> shift,
    };
    (r & BIT_MASK) as f32
}

/// MT19937, the generator dd.exe uses for `rand`, `prob` and `pick` (dmb version 500 and
/// later): `rand_seed(42)` then `rand(1,1000)` gives 375, 797, 951 on both.
#[derive(Clone)]
pub(crate) struct MtRand {
    state: [u32; 624],
    index: usize,
}

impl MtRand {
    pub(crate) fn new(seed: u32) -> Self {
        let mut state = [0u32; 624];
        state[0] = seed;
        for i in 1..624 {
            let prev = state[i - 1];
            state[i] = 1_812_433_253u32.wrapping_mul(prev ^ (prev >> 30)).wrapping_add(i as u32);
        }
        MtRand { state, index: 624 }
    }

    pub(crate) fn next_u32(&mut self) -> u32 {
        if self.index >= 624 {
            for k in 0..624 {
                let y = (self.state[k] & 0x8000_0000) | (self.state[(k + 1) % 624] & 0x7FFF_FFFF);
                let mag = if y & 1 != 0 { 0x9908_B0DF } else { 0 };
                self.state[k] = self.state[(k + 397) % 624] ^ (y >> 1) ^ mag;
            }
            self.index = 0;
        }
        let mut y = self.state[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9D2C_5680;
        y ^= (y << 15) & 0xEFC6_0000;
        y ^ (y >> 18)
    }
}

fn is_c_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

/// C's `strtoul` on 32-bit Windows: leading whitespace, an optional sign (a `-` negates
/// modulo 2^32), `0x` when the radix is 16, saturation at 2^32-1. Returns the value and
/// how many bytes it consumed (0 when it read no digits).
fn strtoul(bytes: &[u8], radix: u32) -> (u32, usize) {
    let mut i = 0;
    while bytes.get(i).copied().is_some_and(is_c_space) {
        i += 1;
    }
    let mut negate = false;
    if let Some(&sign @ (b'+' | b'-')) = bytes.get(i) {
        negate = sign == b'-';
        i += 1;
    }
    let digit = |b: u8| (b as char).to_digit(radix);
    if radix == 16
        && bytes.get(i) == Some(&b'0')
        && matches!(bytes.get(i + 1), Some(b'x' | b'X'))
        && bytes.get(i + 2).copied().and_then(digit).is_some()
    {
        i += 2;
    }
    let start = i;
    let mut value: u64 = 0;
    let mut overflow = false;
    while let Some(d) = bytes.get(i).copied().and_then(digit) {
        value = value * u64::from(radix) + u64::from(d);
        if value > u64::from(u32::MAX) {
            overflow = true;
            value = u64::from(u32::MAX);
        }
        i += 1;
    }
    if i == start {
        return (0, 0);
    }
    let value = if overflow { u32::MAX } else if negate { (value as u32).wrapping_neg() } else { value as u32 };
    (value, i)
}

/// The number at the start of `text` as C's `strtod` reads it (whitespace, sign, digits,
/// fraction, exponent, `0x` hex), or `None` when it reads nothing.
fn strtod_prefix(text: &str) -> Option<f64> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while bytes.get(i).copied().is_some_and(is_c_space) {
        i += 1;
    }
    let sign_at = i;
    if matches!(bytes.get(i), Some(b'+' | b'-')) {
        i += 1;
    }
    let negative = bytes.get(sign_at) == Some(&b'-');
    if bytes.get(i) == Some(&b'0') && matches!(bytes.get(i + 1), Some(b'x' | b'X'))
        && bytes.get(i + 2).is_some_and(u8::is_ascii_hexdigit)
    {
        let value = f64::from(strtoul(&bytes[i + 2..], 16).0);
        return Some(if negative { -value } else { value });
    }
    let digits_start = i;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    let mut any = i > digits_start;
    if bytes.get(i) == Some(&b'.') {
        let frac_start = i + 1;
        let mut j = frac_start;
        while bytes.get(j).is_some_and(u8::is_ascii_digit) {
            j += 1;
        }
        if any || j > frac_start {
            any = true;
            i = j;
        }
    }
    if !any {
        return None;
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(bytes.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        let exp_digits = j;
        while bytes.get(j).is_some_and(u8::is_ascii_digit) {
            j += 1;
        }
        if j > exp_digits {
            i = j;
        }
    }
    text[sign_at..i].trim_start_matches('+').parse::<f64>().ok()
}

/// `text2num(text, radix)` with the radix already checked to be 2..=36. `None` is null.
///
/// Radix 10 is C's `strtod` on the leading part of the text, null when the float result
/// is infinite or NaN. Other radixes (dd.exe, byond-re notes/text2num-radix.md):
/// - a `-` that is the very first character is taken off and applied at the end
///   (`"-0"` stays 0);
/// - the integer part is `strtoul` in the radix, so `" -5"` wraps to 4294967291;
/// - `.` then a second `strtoul` gives the fraction F / radix^n, n the bytes it read;
/// - for a radix up to 14, `e`/`E` and a decimal exponent multiply by radix^E;
/// - no integer digits is null, and anything after the number is ignored.
pub(crate) fn text2num_radix(text: &str, radix: u32) -> Option<f32> {
    if radix == 10 {
        let value = strtod_prefix(text)? as f32;
        return value.is_finite().then_some(value);
    }
    let mut bytes = text.as_bytes();
    let negative = bytes.first() == Some(&b'-');
    if negative {
        bytes = &bytes[1..];
    }
    let (whole, used) = strtoul(bytes, radix);
    if used == 0 {
        return None;
    }
    let mut i = used;
    let mut value = f64::from(whole);
    if bytes.get(i) == Some(&b'.') {
        i += 1;
        let (fraction, n) = strtoul(&bytes[i..], radix);
        if n > 0 {
            value += f64::from(fraction) / f64::from(radix).powi(n as i32);
            i += n;
        }
    }
    if radix <= 14 && matches!(bytes.get(i), Some(b'e' | b'E')) {
        let rest = &bytes[i + 1..];
        let mut j = 0;
        while rest.get(j).copied().is_some_and(is_c_space) {
            j += 1;
        }
        let sign_at = j;
        if matches!(rest.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        let digits = j;
        while rest.get(j).is_some_and(u8::is_ascii_digit) {
            j += 1;
        }
        let exponent: i32 = if j > digits {
            std::str::from_utf8(&rest[sign_at..j]).ok().and_then(|s| s.parse().ok()).unwrap_or(0)
        } else {
            0
        };
        value *= f64::from(radix).powi(exponent);
    }
    let value = value as f32;
    Some(if negative && value != 0.0 { -value } else { value })
}

/// Resolve spantext()'s `Start` over `len` units: negative counts back from the end and
/// clamps to 1. 0 or past the end means there is nothing to span (`None`).
fn span_start(len: usize, start: i64) -> Option<usize> {
    let pos = if start < 0 { (len as i64 + 1 + start).max(1) } else { start };
    (pos >= 1 && pos as usize <= len).then(|| pos as usize - 1)
}

/// The bytes of `text` from byte `from` that are characters of `needles` (or, with
/// `invert`, that are not). A start inside a multi-byte character spans nothing.
fn span_bytes(text: &str, needles: &str, from: usize, invert: bool) -> usize {
    let Some(rest) = text.get(from..) else { return 0 };
    rest.chars().take_while(|c| needles.contains(*c) != invert).map(char::len_utf8).sum()
}

/// `spantext(Haystack, Needles, Start)` (or `nonspantext` with `invert`): counts bytes.
pub(crate) fn spantext(text: &str, needles: &str, start: i64, invert: bool) -> usize {
    span_start(text.len(), start).map_or(0, |from| span_bytes(text, needles, from, invert))
}

/// `spantext_char(Haystack, Needles, Start)` (or `nonspantext_char`). dd.exe spans bytes
/// from the character position, then reports how many characters the first that-many
/// bytes of the whole string hold (a split character counts). That is the span itself
/// only when Start is 1 or the text before Start is ASCII; this reproduces the rest too.
pub(crate) fn spantext_char(text: &str, needles: &str, start: i64, invert: bool) -> usize {
    let Some(char_index) = span_start(text.chars().count(), start) else { return 0 };
    let from = text.char_indices().nth(char_index).map_or(text.len(), |(i, _)| i);
    let n = span_bytes(text, needles, from, invert);
    text.as_bytes()[..n.min(text.len())].iter().filter(|&&b| b & 0xC0 != 0x80).count()
}

/// The keys `values_*` walks: a `/list`'s vector (duplicates and all), or an alist's keys.
fn value_keys(lists: &Lists<'_>, list: Val) -> Vec<Val> {
    if list.tag == 0x28 { lists.items(list.data) } else { Vec::new() }
}

fn number_value(lists: &Lists<'_>, list: Val, key: Val) -> Option<f32> {
    lists.get(list.data, key).filter(|v| v.tag == 0x2A).map(|v| v.as_f32())
}

/// `values_sum(L)` / `values_product(L)`: over the items whose value is a number.
pub(crate) fn values_fold(lists: &Lists<'_>, list: Val, product: bool) -> f32 {
    value_keys(lists, list)
        .into_iter()
        .filter_map(|key| number_value(lists, list, key))
        .fold(if product { 1.0 } else { 0.0 }, |acc, x| if product { acc * x } else { acc + x })
}

/// `values_dot(A, B)`: the sum of A[k] * B[k] over the keys with a value in both, in key
/// order; a value that isn't a number counts as 0.
pub(crate) fn values_dot(lists: &Lists<'_>, a: Val, b: Val) -> f32 {
    if a.tag != 0x28 || b.tag != 0x28 {
        return 0.0;
    }
    let num = |v: Val| if v.tag == 0x2A { v.as_f32() } else { 0.0 };
    lists
        .values_of(a.data)
        .into_iter()
        .filter_map(|(key, va)| Some(num(va) * num(lists.get(b.data, key)?)))
        .sum()
}

/// `values_cut_under(L, Min, inclusive)` and `values_cut_over(L, Max, inclusive)`: remove
/// every item whose value is past the limit, equal to it when inclusive, NaN, or not a
/// number at all (an item with no value included). Returns how many items went. A limit
/// that isn't a number counts as 0.
pub(crate) fn values_cut(lists: &Lists<'_>, list: Val, limit: Val, inclusive: bool, over: bool) -> usize {
    if list.tag != 0x28 {
        return 0;
    }
    let limit = if limit.tag == 0x2A { limit.as_f32() } else { 0.0 };
    let cut = |key: Val| match number_value(lists, list, key) {
        None => true,
        Some(x) if x.is_nan() => true,
        Some(x) => {
            let past = if over { x > limit } else { x < limit };
            past || (inclusive && x == limit)
        }
    };
    let keys = value_keys(lists, list);
    if lists.is_alist(list.data) {
        let gone: Vec<Val> = keys.into_iter().filter(|&k| cut(k)).collect();
        for &key in &gone {
            lists.remove_key(list.data, key);
        }
        return gone.len();
    }
    let total = keys.len();
    let kept: Vec<Val> = keys.into_iter().filter(|&k| !cut(k)).collect();
    let removed = total - kept.len();
    if removed > 0 {
        lists.replace_items(list.data, kept);
    }
    removed
}
