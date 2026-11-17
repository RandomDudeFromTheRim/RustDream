//! Byte helpers. Frame headers and the c2s sequence are BIG-endian; payload
//! scalars are LITTLE-endian (matching Fugue's net/bytes.h).

#[derive(Default)]
pub struct Writer {
    pub buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }
    pub fn with_capacity(n: usize) -> Self {
        Self { buf: Vec::with_capacity(n) }
    }
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.buf.push(v);
        self
    }
    pub fn u16le(&mut self, v: u16) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn u32le(&mut self, v: u32) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn u64le(&mut self, v: u64) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn f32le(&mut self, v: f32) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn u16be(&mut self, v: u16) -> &mut Self {
        self.buf.extend_from_slice(&v.to_be_bytes());
        self
    }
    pub fn u32be(&mut self, v: u32) -> &mut Self {
        self.buf.extend_from_slice(&v.to_be_bytes());
        self
    }
    pub fn raw(&mut self, b: &[u8]) -> &mut Self {
        self.buf.extend_from_slice(b);
        self
    }
    pub fn cstr(&mut self, s: &str) -> &mut Self {
        self.raw(s.as_bytes());
        self.u8(0)
    }
    pub fn cstr_bytes(&mut self, b: &[u8]) -> &mut Self {
        self.raw(b);
        self.u8(0)
    }
    pub fn len(&self) -> usize {
        self.buf.len()
    }
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }
    /// Clone the accumulated bytes. Taking `&mut self` keeps fluent chains like
    /// `Writer::new().u32le(1).finish()` working.
    pub fn finish(&mut self) -> Vec<u8> {
        self.buf.clone()
    }
    /// Consume the writer and return its buffer without cloning.
    pub fn into_vec(self) -> Vec<u8> {
        self.buf
    }
}

/// Bounds-checked little/big-endian reader over a borrowed byte slice.
pub struct Reader<'a> {
    pub b: &'a [u8],
    pub p: usize,
}

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Self { b, p: 0 }
    }
    pub fn remaining(&self) -> usize {
        self.b.len().saturating_sub(self.p)
    }
    pub fn is_empty(&self) -> bool {
        self.remaining() == 0
    }
    pub fn u8(&mut self) -> Option<u8> {
        let v = *self.b.get(self.p)?;
        self.p += 1;
        Some(v)
    }
    pub fn u16le(&mut self) -> Option<u16> {
        let a = self.take(2)?;
        Some(u16::from_le_bytes([a[0], a[1]]))
    }
    pub fn u32le(&mut self) -> Option<u32> {
        let a = self.take(4)?;
        Some(u32::from_le_bytes([a[0], a[1], a[2], a[3]]))
    }
    pub fn u16be(&mut self) -> Option<u16> {
        let a = self.take(2)?;
        Some(u16::from_be_bytes([a[0], a[1]]))
    }
    pub fn u32be(&mut self) -> Option<u32> {
        let a = self.take(4)?;
        Some(u32::from_be_bytes([a[0], a[1], a[2], a[3]]))
    }
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.p.checked_add(n)?;
        let s = self.b.get(self.p..end)?;
        self.p = end;
        Some(s)
    }
    pub fn cstr(&mut self) -> Option<&'a [u8]> {
        let rest = self.b.get(self.p..)?;
        let n = rest.iter().position(|&c| c == 0)?;
        let s = &rest[..n];
        self.p += n + 1;
        Some(s)
    }
    pub fn cstr_lossy(&mut self) -> Option<String> {
        self.cstr().map(|b| String::from_utf8_lossy(b).into_owned())
    }
}

pub fn le16(p: &[u8]) -> Option<u16> {
    Some(u16::from_le_bytes([*p.get(0)?, *p.get(1)?]))
}
pub fn le32(p: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes([*p.get(0)?, *p.get(1)?, *p.get(2)?, *p.get(3)?]))
}
pub fn be16(p: &[u8]) -> Option<u16> {
    Some(u16::from_be_bytes([*p.get(0)?, *p.get(1)?]))
}
pub fn be32(p: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes([*p.get(0)?, *p.get(1)?, *p.get(2)?, *p.get(3)?]))
}
