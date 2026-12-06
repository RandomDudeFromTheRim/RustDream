//! Deflate-backed archive for large dynamic strings (> 4 KiB).
//!
//! Keeps recent large operands directly readable in RAM up to `HOT_BYTES`;
//! older redundant text is compressed losslessly so public string IDs keep
//! their exact spelling without retaining full uncompressed buffers, and
//! hash-table rehashing never needs to inflate a row.

use std::borrow::Cow;
use std::io::{Read, Write};
use std::sync::Mutex;

use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};

const HOT_BYTES: usize = 2 << 20;

enum Bytes {
    Plain(Box<str>),
    Deflated(Box<[u8]>),
}

struct Row {
    bytes: Bytes,
    hash: u64,
    len: usize,
}

#[derive(Default)]
pub(super) struct Archive {
    rows: Vec<Row>,
    next: usize,
    hot_bytes: usize,
    cache: Mutex<Option<(usize, String)>>,
}

impl Archive {
    pub(super) fn push(&mut self, text: String, hash: u64) -> u32 {
        let index = self.rows.len();
        let len = text.len();
        self.hot_bytes += len;
        self.rows.push(Row { bytes: Bytes::Plain(text.into_boxed_str()), hash, len });
        while self.hot_bytes > HOT_BYTES && self.next + 1 < self.rows.len() {
            let row = &mut self.rows[self.next];
            self.next += 1;
            self.hot_bytes -= row.len;
            let Bytes::Plain(text) = &row.bytes else { continue };
            if text.is_empty() {
                continue;
            }
            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
            if encoder.write_all(text.as_bytes()).is_ok()
                && let Ok(bytes) = encoder.finish()
                && bytes.len() <= row.len * 3 / 4
            {
                row.bytes = Bytes::Deflated(bytes.into_boxed_slice());
            }
        }
        index as u32
    }

    /// Drop a released row's text (string reclaim). The row slot stays so later
    /// row indexes do not move. Returns the logical text bytes released.
    pub(super) fn free(&mut self, index: u32) -> usize {
        let i = index as usize;
        let len = std::mem::take(&mut self.rows[i].len);
        if i >= self.next {
            self.hot_bytes = self.hot_bytes.saturating_sub(len);
        }
        self.rows[i].bytes = Bytes::Plain(Box::default());
        if self.cache.get_mut().unwrap().as_ref().is_some_and(|(old, _)| *old == i) {
            *self.cache.get_mut().unwrap() = None;
        }
        len
    }

    pub(super) fn logical_bytes(&self) -> usize {
        self.rows.iter().map(|row| row.len).sum()
    }

    pub(super) fn row_len(&self, index: u32) -> usize {
        self.rows[index as usize].len
    }

    pub(super) fn hash(&self, index: u32) -> u64 {
        self.rows[index as usize].hash
    }

    pub(super) fn get(&self, index: u32) -> Cow<'_, str> {
        let row = &self.rows[index as usize];
        match &row.bytes {
            Bytes::Plain(text) => Cow::Borrowed(text),
            Bytes::Deflated(bytes) => {
                let mut cache = self.cache.lock().unwrap();
                if let Some((old, text)) = cache.as_ref()
                    && *old == index as usize
                {
                    return Cow::Owned(text.clone());
                }
                let mut text = String::with_capacity(row.len);
                DeflateDecoder::new(bytes.as_ref())
                    .read_to_string(&mut text)
                    .expect("internally compressed UTF-8");
                if row.len <= HOT_BYTES {
                    *cache = Some((index as usize, text.clone()));
                }
                Cow::Owned(text)
            }
        }
    }

    pub(super) fn matches(&self, index: u32, text: &str) -> bool {
        self.rows[index as usize].len == text.len() && self.get(index) == text
    }

    pub(super) fn memory(&self) -> (usize, usize, usize, usize) {
        let mut buffers = self.cache.lock().unwrap().as_ref().map_or(0, |(_, text)| text.capacity());
        let mut archived = 0;
        let mut compressed = 0;
        for row in &self.rows {
            match &row.bytes {
                Bytes::Plain(text) => buffers += text.len(),
                Bytes::Deflated(bytes) => {
                    buffers += bytes.len();
                    archived += row.len;
                    compressed += bytes.len();
                }
            }
        }
        (self.rows.capacity() * size_of::<Row>(), buffers, archived, compressed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cold_large_strings_keep_exact_text_and_hash_and_release_bytes() {
        let mut pool = Archive::default();
        let text = format!("{}é", "01".repeat(HOT_BYTES / 2));
        let first = pool.push(text.clone(), 21);
        pool.push("x".repeat(8192), 22);
        let (_, resident, archived, compressed) = pool.memory();
        assert_eq!(archived, text.len());
        assert!(compressed < archived / 4 && resident < archived / 3);
        assert_eq!(pool.hash(first), 21);
        assert!(pool.matches(first, &text));
        assert!(!pool.matches(first, &"z".repeat(text.len())));
        assert_eq!(pool.get(first), text);
        assert_eq!(pool.free(first), text.len());
        assert_eq!(pool.row_len(first), 0);
    }
}
