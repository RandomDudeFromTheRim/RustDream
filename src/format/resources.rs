use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

pub(crate) type ResourceKey = (u32, u8);

struct Resource {
    name: String,
    bytes: Range<usize>,
}

pub(crate) struct Resources {
    archive: Vec<u8>,
    entries: HashMap<ResourceKey, Resource>,
    cache: Vec<ResourceKey>,
}

impl Resources {
    pub(crate) fn open(path: &Path, dmb: &[u8], large: bool) -> Result<Self, String> {
        let archive =
            std::fs::read(path).map_err(|err| format!("reading {}: {err}", path.display()))?;
        let mut entries = HashMap::new();
        let mut offset = 0;
        while offset < archive.len() {
            let header = archive
                .get(offset..offset + 5)
                .ok_or("short RSC entry header")?;
            let size = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
            let start = offset + 5;
            let entry = archive.get(start..start + size).ok_or("short RSC entry")?;
            offset = start + size;
            if header[4] == 0 {
                continue;
            }
            if header[4] != 1 || entry.len() < 17 {
                return Err("invalid RSC entry".into());
            }
            let key = (
                u32::from_le_bytes(entry[1..5].try_into().unwrap()),
                entry[0],
            );
            let data_len = u32::from_le_bytes(entry[13..17].try_into().unwrap()) as usize;
            let name_end = entry[17..]
                .iter()
                .position(|&b| b == 0)
                .ok_or("unterminated RSC filename")?;
            let data_start = 18 + name_end;
            if data_start + data_len > entry.len() {
                return Err("short RSC resource data".into());
            }
            entries.insert(
                key,
                Resource {
                    name: String::from_utf8_lossy(&entry[17..17 + name_end]).into_owned(),
                    bytes: start + data_start..start + data_start + data_len,
                },
            );
        }

        // The terminal cache table has an ID-width count and five bytes per
        // entry. Validate its keys against the archive to disambiguate a suffix.
        let id_size = if large { 4 } else { 2 };
        let mut cache = None;
        for count in 1..=entries.len() {
            let Some(start) = dmb.len().checked_sub(count * 5 + id_size) else {
                break;
            };
            let mut raw = [0; 4];
            raw[..id_size].copy_from_slice(&dmb[start..start + id_size]);
            if u32::from_le_bytes(raw) as usize != count {
                continue;
            }
            let candidate: Vec<_> = dmb[start + id_size..]
                .chunks_exact(5)
                .map(|entry| (u32::from_le_bytes(entry[..4].try_into().unwrap()), entry[4]))
                .collect();
            if candidate.iter().all(|key| entries.contains_key(key)) {
                if cache.replace(candidate).is_some() {
                    return Err("ambiguous DMB resource cache table".into());
                }
            }
        }
        let cache = cache.ok_or("could not match DMB resource cache table to RSC")?;
        Ok(Self {
            archive,
            entries,
            cache,
        })
    }

    pub(crate) fn get(&self, id: u32) -> Option<&[u8]> {
        let key = self.cache.get(id as usize)?;
        self.archive.get(self.entries.get(key)?.bytes.clone())
    }

    pub(crate) fn name(&self, id: u32) -> Option<&str> {
        let key = self.cache.get(id as usize)?;
        Some(&self.entries.get(key)?.name)
    }

    /// Translate a DMB cache ordinal into the CRC id used by the desktop
    /// resource list. The wire appearance record needs the latter.
    pub(crate) fn cache_key(&self, id: u32) -> Option<ResourceKey> {
        self.cache.get(id as usize).copied()
    }

    /// DMB cache order. The desktop manifest and appearance icon ordinals use
    /// this order, not the physical `.rsc` archive order.
    pub(crate) fn cache_entries(&self) -> &[ResourceKey] {
        &self.cache
    }
}
