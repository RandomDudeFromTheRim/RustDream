use super::state::{alloc_creation_seq, object_field_from, Frame, ObjSlot, Val, Vm};
use crate::format::resources::Resources;
use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::rc::Rc;
use flate2::Compression;
use flate2::write::ZlibEncoder;

pub(crate) const PIXELS: u8 = 0xFE;
const DYNAMIC_RESOURCE: u32 = 1 << 31;
const DIRECTIONS: [i32; 8] = [2, 1, 4, 8, 6, 10, 5, 9];
type Pixel = [u8; 4];

/// BYOND's savefile serialisation of the canonical empty `/icon()` (a 32x32
/// one-colour DMI). `icon2base64()` depends on the `filedata(...)` wrapper and
/// on the exact base64 payload length, so use dd.exe's own bytes here.
const EMPTY_ICON_BASE64: &str = "\
iVBORw0KGgoAAAANSUhEUgAAACAAAAAgAQMAAABJtOi3AAAAA1BMVEUAAACnej3aAAAAAXRSTlMA\n\
QObYZgAAAEl6VFh0RGVzY3JpcHRpb24AAHicU1ZwcnX39FNw8fXkKkstKs7Mz1OwVTDRM+DiLM9M\n\
KckAcoyNuDgzUjPTM0ogHGUFVz8XsAYA8dsPbUt93jsAAAAMSURBVAiZY2AY3AAAAKAAAeUbT64A\n\
AAAASUVORK5CYII=\n";

fn base64_lines(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut column = 0usize;
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let quad = [
            ALPHABET[(b0 >> 2) as usize],
            ALPHABET[((b0 & 3) << 4 | b1 >> 4) as usize],
            ALPHABET[((b1 & 15) << 2 | b2 >> 6) as usize],
            ALPHABET[(b2 & 63) as usize],
        ];
        for (i, c) in quad.into_iter().enumerate() {
            if (chunk.len() == 1 && i >= 1) || (chunk.len() == 2 && i == 3) {
                out.push('=');
            } else {
                out.push(c as char);
            }
        }
        column += 4;
        if column == 76 {
            out.push('\n');
            column = 0;
        }
    }
    if column != 0 {
        out.push('\n');
    }
    out
}

fn base64_decode(s: &str) -> Vec<u8> {
    fn nibble(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0u32;
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace()) {
        if c == b'=' {
            break;
        }
        let Some(value) = nibble(c) else {
            continue;
        };
        acc = acc << 6 | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

fn zlib_bytes(data: &[u8], best: bool, byond_header: Option<[u8; 2]>) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), if best { Compression::best() } else { Compression::default() });
    let _ = encoder.write_all(data);
    let mut out = encoder.finish().unwrap_or_default();
    if let Some(header) = byond_header
        && out.len() >= 2
    {
        out[0] = header[0];
        out[1] = header[1];
    }
    out
}

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 12);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = crc32fast::Hasher::new();
    crc.update(kind);
    crc.update(data);
    out.extend_from_slice(&crc.finalize().to_be_bytes());
    out
}

#[derive(Clone)]
pub(crate) struct Icon {
    width: usize,
    height: usize,
    states: Vec<State>,
    /// Name of the DMI state this icon was selected from. The visible DMI uses
    /// an unnamed state, but dd.exe's internal DDMI reference keeps the source
    /// state name.
    ref_state: Option<String>,
}

#[derive(Clone)]
struct State {
    name: String,
    moving: bool,
    directions: usize,
    frames: usize,
    tiles: Vec<Vec<Pixel>>,
    /// Per-frame `delay` values as written in the DMI (only meaningful with
    /// more than one frame).
    delay: Option<String>,
    /// Other per-state DMI keys (`loop`, `rewind`, `hotspot`, ...) kept verbatim
    /// so an exported icon describes the same animation.
    extra: Vec<(String, String)>,
}

impl State {
    fn new(name: String) -> Self {
        Self {
            name,
            moving: false,
            directions: 1,
            frames: 1,
            tiles: Vec::new(),
            delay: None,
            extra: Vec::new(),
        }
    }

    fn direction(&self, dir: i32) -> Option<usize> {
        if dir == 0 || self.directions == 1 {
            Some(0)
        } else {
            DIRECTIONS
                .iter()
                .take(self.directions)
                .position(|&value| value == dir)
        }
    }

    fn tile(&self, dir: i32, frame: usize) -> Option<&[Pixel]> {
        let direction = self.direction(dir)?;
        let index = (frame.max(1) - 1)
            .checked_mul(self.directions)?
            .checked_add(direction)?;
        self.tiles.get(index).map(Vec::as_slice)
    }
}

impl Icon {
    /// A valid DMI PNG for a decoded icon. Empty icons use dd.exe's canonical
    /// bytes (see `EMPTY_ICON_BASE64`); other icons get a palette PNG plus the
    /// DMI description block that BYOND's savefile serialiser expects.
    fn dmi_png(&self) -> Option<Vec<u8>> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let mut meta = format!(
            "# BEGIN DMI\nversion = 4.0\n\twidth = {}\n\theight = {}\n",
            self.width, self.height
        );
        for state in &self.states {
            meta.push_str(&format!(
                "state = \"{}\"\n\tdirs = {}\n\tframes = {}\n",
                state.name, state.directions, state.frames
            ));
            if state.frames > 1
                && let Some(delay) = &state.delay
            {
                meta.push_str(&format!("\tdelay = {delay}\n"));
            }
            if state.moving {
                meta.push_str("\tmovement = 1\n");
            }
            for (key, value) in &state.extra {
                meta.push_str(&format!("\t{key} = {value}\n"));
            }
        }
        meta.push_str("# END DMI\n");

        // Every state's frames and directions go into one atlas, in DMI order
        // (state by state, frame-major, then direction), on the smallest square
        // grid of tiles that holds them all.
        let tiles: Vec<&[Pixel]> = self
            .states
            .iter()
            .flat_map(|state| state.tiles.iter().map(Vec::as_slice))
            .collect();
        let count = tiles.len().max(1);
        let columns = (1..=count).find(|c| c * c >= count).unwrap_or(1);
        let rows = count.div_ceil(columns);
        let (sheet_width, sheet_height) = (columns * self.width, rows * self.height);
        let pixel_at = |x: usize, y: usize| -> Pixel {
            let tile = (y / self.height) * columns + x / self.width;
            tiles
                .get(tile)
                .and_then(|t| t.get((y % self.height) * self.width + x % self.width))
                .copied()
                .unwrap_or([0, 0, 0, 0])
        };

        let mut palette: Vec<Pixel> = Vec::new();
        let mut lookup: HashMap<Pixel, u8> = HashMap::new();
        let mut indices = Vec::with_capacity(sheet_width * sheet_height);
        let mut truecolor = false;
        'scan: for y in 0..sheet_height {
            for x in 0..sheet_width {
                let px = pixel_at(x, y);
                let i = match lookup.get(&px) {
                    Some(&i) => i,
                    None => {
                        if palette.len() == 256 {
                            truecolor = true;
                            break 'scan;
                        }
                        palette.push(px);
                        let i = (palette.len() - 1) as u8;
                        lookup.insert(px, i);
                        i
                    }
                };
                indices.push(i);
            }
        }

        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&(sheet_width as u32).to_be_bytes());
        ihdr.extend_from_slice(&(sheet_height as u32).to_be_bytes());
        let mut raw = Vec::new();
        let mut chunks: Vec<(&[u8; 4], Vec<u8>)> = Vec::new();
        if truecolor {
            // More than 256 distinct colours do not fit a palette: write RGBA.
            ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
            for y in 0..sheet_height {
                raw.push(0);
                for x in 0..sheet_width {
                    raw.extend_from_slice(&pixel_at(x, y));
                }
            }
        } else {
            let depth: u8 = match palette.len() {
                0..=2 => 1,
                3..=4 => 2,
                5..=16 => 4,
                _ => 8,
            };
            ihdr.extend_from_slice(&[depth, 3, 0, 0, 0]);
            for row in indices.chunks(sheet_width) {
                raw.push(0);
                let mut byte = 0u8;
                let mut bits = 0u8;
                for &i in row {
                    byte |= i << (8 - depth - bits);
                    bits += depth;
                    if bits == 8 {
                        raw.push(byte);
                        byte = 0;
                        bits = 0;
                    }
                }
                if bits != 0 {
                    raw.push(byte);
                }
            }
            let plte: Vec<u8> = palette.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
            let alphas: Vec<u8> = palette.iter().map(|p| p[3]).collect();
            chunks.push((b"PLTE", plte));
            chunks.push((b"tRNS", alphas));
        }
        let compressed_meta = zlib_bytes(meta.as_bytes(), true, Some([0x78, 0x9c]));
        let mut ztxt = b"Description\0\0".to_vec();
        ztxt.extend_from_slice(&compressed_meta);
        chunks.push((b"zTXt", ztxt));
        // dd.exe's image stream declares a 256-byte window (`08 99`). Our
        // encoder uses a 32K window, so that header is only truthful when the
        // input is short enough that no match can reach further back; larger
        // images keep the encoder's own header so strict inflaters accept them.
        let header = (raw.len() <= 256).then_some([0x08, 0x99]);
        chunks.push((b"IDAT", zlib_bytes(&raw, false, header)));
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        out.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
        for (kind, data) in &chunks {
            out.extend_from_slice(&png_chunk(kind, data));
        }
        out.extend_from_slice(&png_chunk(b"IEND", &[]));
        Some(out)
    }

    /// The bytes fcopy()/fcopy_rsc() see for a decoded icon. Zero-sized
    /// `/icon()` values use dd.exe's canonical 182-byte DMI; other icons are
    /// serialised as a palette DMI with BYOND's zlib header.
    fn file_bytes(&self) -> Vec<u8> {
        if self.width == 0 || self.height == 0 {
            return base64_decode(EMPTY_ICON_BASE64);
        }
        self.dmi_png().unwrap_or_default()
    }

    /// The short DDMI operation string dd.exe stores for `fcopy_rsc(icon)`.
    /// Its bytes are not the DMI: `length()` and `md5()` report this reference,
    /// while `fcopy()` writes `file_bytes()`. The forms here are the ones dd.exe
    /// produces for a zero-sized icon and for one decoded icon state; richer
    /// operation pipelines need their own captured evidence.
    fn ref_bytes(&self) -> Vec<u8> {
        let mut payload = Vec::new();
        if self.width == 0 || self.height == 0 {
            payload.extend_from_slice(&[0x01, 0xff, 0xff, 0x00, 0x00, 0x01]);
        } else {
            payload.extend_from_slice(&[0x01, 0x00, 0x00, 0x00, 0x00, 0x08, 0x05]);
            let name = self.ref_state.as_deref()
                .or_else(|| self.states.first().map(|state| state.name.as_str()))
                .unwrap_or_default();
            payload.extend_from_slice(name.as_bytes());
            payload.extend_from_slice(&[0x00, 0x40, 0xff, 0xff, 0xff]);
        }
        let mut out = b"DDMI".to_vec();
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&payload);
        out
    }
}

pub(crate) struct IconStore<'a> {
    pub(crate) archive: PathBuf,
    pub(crate) dmb: &'a [u8],
    pub(crate) large: bool,
    pub(crate) resources: OnceCell<Result<Resources, String>>,
    pub(crate) dynamic: RefCell<Vec<(String, Vec<u8>)>>,
    /// fcopy_rsc(icon) makes a resource whose visible bytes are the icon's DMI,
    /// but whose length()/md5() are the short internal icon reference. Keep
    /// that distinction here without changing the cache entries themselves.
    pub(crate) resource_meta: RefCell<HashMap<u32, (usize, Vec<u8>)>>,
    pub(crate) icons: RefCell<Vec<Rc<Icon>>>,
}

impl IconStore<'_> {
    pub(crate) fn retained_bytes(&self) -> (usize, usize, usize) {
        let icons = self.icons.borrow();
        let decoded = icons.iter().flat_map(|icon| &icon.states)
            .flat_map(|state| &state.tiles).map(|tile| tile.capacity() * size_of::<Pixel>()).sum();
        let resources = self.dynamic.borrow().iter().map(|(_, bytes)| bytes.capacity()).sum();
        (icons.len(), decoded, resources)
    }

    pub(crate) fn resources(&self) -> Result<&Resources, String> {
        self.resources
            .get_or_init(|| Resources::open(&self.archive, self.dmb, self.large))
            .as_ref()
            .map_err(Clone::clone)
    }

    pub(crate) fn resource(&self, id: u32) -> Option<Cow<'_, [u8]>> {
        if id & DYNAMIC_RESOURCE != 0 {
            let dynamic = self.dynamic.borrow();
            return dynamic
                .get((id & !DYNAMIC_RESOURCE) as usize)
                .map(|(_, data)| Cow::Owned(data.clone()));
        }
        self.resources().ok()?.get(id).map(Cow::Borrowed)
    }

    pub(crate) fn resource_name(&self, id: u32) -> Option<String> {
        if id & DYNAMIC_RESOURCE != 0 {
            return self
                .dynamic
                .borrow()
                .get((id & !DYNAMIC_RESOURCE) as usize)
                .map(|(name, _)| name.clone());
        }
        self.resources().ok()?.name(id).map(str::to_owned)
    }

    pub(crate) fn cache_resource(&self, name: String, data: Vec<u8>) -> Val {
        let mut resources = self.dynamic.borrow_mut();
        let data_id = resources.len() as u32 | DYNAMIC_RESOURCE;
        resources.push((name, data));
        Val {
            tag: 0x0c,
            data: data_id,
        }
    }

    pub(crate) fn set_resource_meta(&self, id: u32, len: usize, hash: Vec<u8>) {
        // The cache entry keeps the icon's visible DMI bytes. Only DM's
        // length()/md5() view of the resource uses the short DDMI reference.
        self.resource_meta.borrow_mut().insert(id, (len, hash));
    }

    pub(crate) fn resource_len(&self, id: u32) -> Option<usize> {
        self.resource_meta.borrow().get(&id).map(|(len, _)| *len)
    }

    pub(crate) fn resource_hash(&self, id: u32) -> Option<Vec<u8>> {
        self.resource_meta.borrow().get(&id).map(|(_, hash)| hash.clone())
    }
}

fn dmi_states(metadata: &str) -> Result<(usize, usize, Vec<State>), String> {
    let (mut width, mut height) = (32, 32);
    let mut states: Vec<State> = Vec::new();
    for line in metadata.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        let number = || {
            value
                .parse::<usize>()
                .map_err(|_| format!("invalid DMI value {value:?}"))
        };
        match key.trim() {
            "width" => width = number()?,
            "height" => height = number()?,
            "state" => {
                let name = value
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .ok_or("invalid DMI state name")?;
                states.push(State::new(name.to_owned()));
            }
            "dirs" => {
                states
                    .last_mut()
                    .ok_or("DMI dirs without state")?
                    .directions = number()?
            }
            "frames" => states.last_mut().ok_or("DMI frames without state")?.frames = number()?,
            "movement" => {
                states
                    .last_mut()
                    .ok_or("DMI movement without state")?
                    .moving = number()? != 0
            }
            "delay" => {
                if let Some(state) = states.last_mut() {
                    state.delay = Some(value.to_owned());
                }
            }
            "version" => {}
            other => {
                if let Some(state) = states.last_mut() {
                    state.extra.push((other.to_owned(), value.to_owned()));
                }
            }
        }
    }
    Ok((width, height, states))
}

impl Icon {
    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|e| format!("icon PNG: {e}"))?;
        let mut output = vec![0; reader.output_buffer_size()];
        let info = reader
            .next_frame(&mut output)
            .map_err(|e| format!("icon PNG: {e}"))?;
        let (sheet_width, sheet_height) = (info.width as usize, info.height as usize);
        let mut metadata = None;
        for chunk in &reader.info().compressed_latin1_text {
            if chunk.keyword == "Description" {
                let text = chunk.get_text().map_err(|e| format!("DMI metadata: {e}"))?;
                if text.starts_with("# BEGIN DMI") {
                    metadata = Some(text);
                    break;
                }
            }
        }
        let (width, height, mut states) = if let Some(metadata) = metadata {
            dmi_states(&metadata)?
        } else {
            (sheet_width, sheet_height, vec![State::new(String::new())])
        };
        if width == 0 || height == 0 || sheet_width % width != 0 || sheet_height % height != 0 {
            return Err("DMI dimensions do not divide the atlas".into());
        }
        let columns = sheet_width / width;
        let channels = info.color_type.samples();
        let mut tile = 0;
        for state in &mut states {
            if !matches!(state.directions, 1 | 4 | 8) || state.frames == 0 {
                return Err("invalid DMI direction or frame count".into());
            }
            let count = state
                .frames
                .checked_mul(state.directions)
                .ok_or("DMI size overflow")?;
            for _ in 0..count {
                if tile / columns >= sheet_height / height {
                    return Err("DMI state falls outside the atlas".into());
                }
                let (x, y) = (tile % columns * width, tile / columns * height);
                let mut pixels = Vec::with_capacity(width * height);
                for row in y..y + height {
                    let start = row * info.line_size + x * channels;
                    for pixel in output[start..start + width * channels].chunks_exact(channels) {
                        pixels.push(match pixel {
                            [r, g, b, a] => [*r, *g, *b, *a],
                            [r, g, b] => [*r, *g, *b, 255],
                            [gray, a] => [*gray, *gray, *gray, *a],
                            [gray] => [*gray, *gray, *gray, 255],
                            _ => return Err("unsupported PNG pixel layout".into()),
                        });
                    }
                }
                state.tiles.push(pixels);
                tile += 1;
            }
        }
        Ok(Self {
            width,
            height,
            states,
            ref_state: None,
        })
    }

    fn state(&self, name: &str, moving: bool) -> Option<&State> {
        self.states
            .iter()
            .find(|state| state.name == name && state.moving == moving)
    }

    fn select(&self, name: &str, moving: bool, dir: i32, frame: usize) -> Result<Self, String> {
        // dd.exe does not runtime when `icon(file, state)` names a state the DMI
        // does not contain: it leaves the icon as the whole file. TG relies on
        // this for mask states that only exist in some icon revisions.
        let Some(original) = self.state(name, moving) else {
            return Ok(self.clone());
        };
        let mut state = State::new(String::new());
        state.frames = if frame == 0 { original.frames } else { 1 };
        state.directions = if dir == 0 { original.directions } else { 1 };
        if state.frames > 1 {
            state.delay = original.delay.clone();
            state.extra = original.extra.clone();
        }
        let direction = original.direction(dir).ok_or("invalid icon direction")?;
        for f in 0..state.frames {
            for d in 0..state.directions {
                let index = (frame.max(1) - 1 + f) * original.directions + direction + d;
                state.tiles.push(
                    original
                        .tiles
                        .get(index)
                        .ok_or("invalid icon frame")?
                        .clone(),
                );
            }
        }
        Ok(Self {
            width: self.width,
            height: self.height,
            states: vec![state],
            ref_state: Some(original.name.clone()),
        })
    }
}

fn blend_pixel(dst: Pixel, src: Pixel, mode: u8) -> Pixel {
    let a = u32::from(dst[3]);
    let b = u32::from(src[3]);
    if mode == 6 {
        return blend_pixel(src, dst, 3);
    }
    let intersection = (a * b / 255) as u8;
    let union = (a + b - u32::from(intersection)) as u8;
    let mut out = [
        0,
        0,
        0,
        if matches!(mode, 3 | 5) {
            union
        } else {
            intersection
        },
    ];
    // ICON_OVERLAY and ICON_OR pass the other pixel through where one side is
    // transparent (dd.exe, tests/probes_diff/iconops).
    if matches!(mode, 3 | 5) {
        if a == 0 {
            return src;
        }
        if b == 0 {
            return dst;
        }
    }
    for i in 0..3 {
        out[i] = match mode {
            0 | 4 | 5 => dst[i].saturating_add(src[i]),
            1 => dst[i].saturating_sub(src[i]),
            2 => ((u32::from(dst[i]) * u32::from(src[i]) + 127) / 255) as u8,
            3 => ((u32::from(dst[i]) * (255 - b) + u32::from(src[i]) * b + 127) / 255) as u8,
            _ => unreachable!(),
        };
    }
    out
}

impl Vm<'_> {
    pub(crate) fn is_icon(&self, value: Val) -> bool {
        match value.tag {
            PIXELS => true,
            0x0c => self.icon_store.resource(value.data)
                .is_some_and(|bytes| bytes.starts_with(b"\x89PNG\r\n\x1a\n")),
            0x29 => self.objects.borrow().get(value.data as usize)
                .and_then(|object| self.class_paths.get(object.class_id as usize))
                .is_some_and(|path| path == "/icon"),
            _ => false,
        }
    }

    /// The DMI bytes represented by a native icon value or an `/icon` datum.
    /// fcopy() and fcopy_rsc() both use these bytes; isfile() on the icon itself
    /// stays false, matching dd.exe.
    pub(crate) fn icon_file_bytes(&self, value: Val) -> Option<Vec<u8>> {
        match value.tag {
            PIXELS => self
                .icon_store
                .icons
                .borrow()
                .get(value.data as usize)
                .map(|icon| icon.file_bytes()),
            0x29 => {
                let inner = self.objects.borrow().get(value.data as usize).and_then(|obj| {
                    object_field_from(
                        obj,
                        self.icon_field,
                        &self.class_defaults,
                        self.class_tags_rc.as_slice(),
                    )
                });
                if let Some(inner) = inner.filter(|inner| inner.tag == PIXELS) {
                    return self.icon_file_bytes(inner);
                }
                self.zero_sized_icon(value).then(|| base64_decode(EMPTY_ICON_BASE64))
            }
            _ => None,
        }
    }

    /// The short DDMI reference dd.exe returns from `fcopy_rsc(icon)`.
    pub(crate) fn icon_ref_bytes(&self, value: Val) -> Option<Vec<u8>> {
        match value.tag {
            PIXELS => self.icon_store.icons.borrow()
                .get(value.data as usize)
                .map(|icon| icon.ref_bytes()),
            0x29 => {
                let inner = self.objects.borrow().get(value.data as usize).and_then(|obj| {
                    object_field_from(
                        obj,
                        self.icon_field,
                        &self.class_defaults,
                        self.class_tags_rc.as_slice(),
                    )
                });
                if let Some(inner) = inner.filter(|inner| inner.tag == PIXELS) {
                    return self.icon_ref_bytes(inner);
                }
                self.zero_sized_icon(value).then(|| {
                    let icon = Icon { width: 0, height: 0, states: Vec::new(), ref_state: None };
                    icon.ref_bytes()
                })
            }
            _ => None,
        }
    }

    /// `new /icon()` is an object with no decoded pixel value. DD keeps it as a
    /// zero-sized icon: reads report 0 and every transform is a no-op that leaves
    /// the object unchanged. Treating it as an errored pixel value makes TG's
    /// `getFlatIcon()` return null and produces the `null.Scale()` cascade.
    pub(crate) fn zero_sized_icon(&self, value: Val) -> bool {
        if value.tag == PIXELS {
            return self.icon_store.icons.borrow()
                .get(value.data as usize)
                .is_some_and(|icon| icon.width == 0 && icon.height == 0);
        }
        self.empty_icon_object(value)
    }

    fn empty_icon_object(&self, value: Val) -> bool {
        if value.tag != 0x29 {
            return false;
        }
        let has_pixels = self
            .objects
            .borrow()
            .get(value.data as usize)
            .and_then(|object| object_field_from(
                object,
                self.icon_field,
                &self.class_defaults,
                self.class_tags_rc.as_slice(),
            ))
            .is_some_and(|inner| inner.tag == PIXELS);
        if has_pixels {
            return false;
        }
        self.objects
            .borrow()
            .get(value.data as usize)
            .and_then(|object| self.class_paths.get(object.class_id as usize))
            .is_some_and(|path| path == "/icon")
    }

    fn empty_icon_export() -> String {
        format!(
            ". = object(\".0\")\n.0\n\ttype = /icon\n\ticon = filedata(\"name=;ext=.dmi;length=182;crc32=0x1aa01630;encoding=base64\",{{\"\n{}\"}})\n",
            EMPTY_ICON_BASE64
        )
    }

    /// `savefile.ExportText()` for an icon, in BYOND's `filedata(...)` syntax.
    pub(crate) fn icon_export_text(&self, value: Val) -> Option<String> {
        // `new /icon()` can be an object (tag 0x29) rather than a decoded icon
        // value. The canonical empty icon has a fixed representation; check the
        // object's class before using it so other datums are unaffected.
        if value.tag == 0x29 {
            let is_icon = self
                .objects
                .borrow()
                .get(value.data as usize)
                .and_then(|object| self.class_paths.get(object.class_id as usize))
                .is_some_and(|path| path == "/icon");
            if is_icon {
                return Some(Self::empty_icon_export());
            }
        }
        let (bytes, encoded) = if value.tag == 0x0c {
            let bytes = self.icon_store.resource(value.data)?.into_owned();
            let b64 = base64_lines(&bytes);
            (bytes, b64)
        } else if value.tag == PIXELS {
            let icons = self.icon_store.icons.borrow();
            let icon = icons.get(value.data as usize)?;
            if icon.width == 0 || icon.height == 0
                || (icon.width == 32 && icon.height == 32 && icon.states.is_empty())
            {
                return Some(Self::empty_icon_export());
            }
            let bytes = icon.file_bytes();
            let b64 = base64_lines(&bytes);
            (bytes, b64)
        } else {
            return None;
        };
        let crc = crc32fast::hash(&bytes);
        if value.tag == 0x0c {
            // A resource-cache entry serialises as a bare filedata block. Only
            // a native /icon value gets the object wrapper.
            return Some(format!(
                ". = filedata(\"name=;ext=.dmi;length={};crc32=0x{crc:08x};encoding=base64\",{{\"\n{}\"}})\n",
                bytes.len(), encoded
            ));
        }
        Some(format!(
            ". = object(\".0\")\n.0\n\ttype = /icon\n\ticon = filedata(\"name=;ext=.dmi;length={};crc32=0x{crc:08x};encoding=base64\",{{\"\n{}\"}})\n",
            bytes.len(), encoded
        ))
    }

    pub(crate) fn new_image(&self, f: &Frame, argv: &[Val], arglist: Val) -> Result<Val, String> {
        const NAMES: [&str; 7] = [
            "icon",
            "loc",
            "icon_state",
            "layer",
            "dir",
            "pixel_x",
            "pixel_y",
        ];
        // An arglist's keyed items are named arguments; the rest are positional.
        let list_store = f.lists();
        let named: Vec<(Val, Val)> = if arglist.tag == 0x28 { list_store.values_of(arglist.data) } else { Vec::new() };
        let argv: Vec<Val> = if arglist.tag == 0x28 {
            list_store.items(arglist.data).into_iter()
                .filter(|item| list_store.get(arglist.data, *item).is_none())
                .collect()
        } else {
            argv.to_vec()
        };
        let mut positional = [None; NAMES.len()];
        for (slot, value) in positional.iter_mut().zip(argv.iter().copied()) {
            *slot = Some(value);
        }
        let mut values = [None; NAMES.len()];
        let omitted_loc = positional[1].is_some_and(|value| value.tag == 0x06);
        for (index, value) in positional.into_iter().enumerate() {
            let slot = index + usize::from(index > 0 && omitted_loc);
            if let Some(target) = values.get_mut(slot) {
                *target = value;
            }
        }
        for (key, value) in named {
            let name = self.render_val(&key);
            let slot = NAMES
                .iter()
                .position(|&param| param == name)
                .ok_or_else(|| format!("bad arg name '{name}'"))?;
            values[slot] = Some(value);
        }
        let class_id = self
            .class_paths
            .iter()
            .position(|path| path == "/image")
            .ok_or("DMB is missing its /image class")? as u32;
        let mut fields: std::collections::HashMap<_, _> = std::collections::HashMap::new();
        fields.insert(
            self.type_field,
            Val {
                tag: 0x3f,
                data: class_id,
            },
        );
        let objects = f.objects.borrow();
        let donor = values[0]
            .filter(|value| value.tag == 0x29)
            .and_then(|value| objects.get(value.data as usize));
        let defaults = [
            Val::null(),
            Val::null(),
            Val::null(),
            Val::num(-1.0),
            Val::num(2.0),
            Val::num(0.0),
            Val::num(0.0),
        ];
        for (index, name) in NAMES.iter().enumerate() {
            if let Some(id) = self
                .strings
                .iter()
                .position(|s| s == name)
                .map(|id| id as u32)
            {
                let mut supplied = values[index];
                if let Some(donor) = donor.filter(|_| index != 1) {
                    if index == 0 {
                        supplied = None;
                    }
                    let inherited = object_field_from(
                        donor,
                        id,
                        &self.class_defaults,
                        self.class_tags_rc.as_slice(),
                    );
                    supplied = supplied.or(inherited);
                }
                fields.insert(id, supplied.unwrap_or(defaults[index]));
            }
        }
        drop(objects);
        let mut objects = f.objects.borrow_mut();
        let id = objects.len() as u32;
        objects.push(ObjSlot { class_id, fields: fields.into(), created: alloc_creation_seq(&f.world) });
        Ok(Val::object(id))
    }

    fn icon_pixels(&self, value: Val) -> Result<Rc<Icon>, String> {
        if value.tag == PIXELS {
            return self
                .icon_store
                .icons
                .borrow()
                .get(value.data as usize)
                .cloned()
                .ok_or_else(|| "invalid icon pixel value".into());
        }
        if value.tag == 0x29 {
            let inner = self
                .objects
                .borrow()
                .get(value.data as usize)
                .and_then(|obj| object_field_from(
                    obj,
                    self.icon_field,
                    &self.class_defaults,
                    self.class_tags_rc.as_slice(),
                ));
            if let Some(inner) = inner.filter(|inner| inner.tag == PIXELS) {
                return self.icon_pixels(inner);
            }
            if self.zero_sized_icon(value) {
                return Ok(Rc::new(Icon { width: 0, height: 0, states: Vec::new(), ref_state: None }));
            }
        }
        Err(format!(
            "expected an icon with pixel data (tag {:#x}, value {})",
            value.tag, value.data
        ))
    }

    fn read_icon(&self, value: Val) -> Result<Rc<Icon>, String> {
        if matches!(value.tag, 0x06 | 0x0c | 0x27) {
            let bytes = self
                .file_bytes(value)
                .ok_or_else(|| format!("cannot read icon resource {}", self.render_val(&value)))?;
            return Ok(Rc::new(Icon::decode(&bytes)?));
        }
        self.icon_pixels(value)
    }

    pub(crate) fn icon_new(&self, args: &[Val]) -> Result<Val, String> {
        let arg = |i| args.get(i).copied().unwrap_or_else(Val::null);
        let mut icon = self.read_icon(arg(0))?;
        if arg(1).tag != 0 {
            icon = Rc::new(icon.select(
                &self.render_val(&arg(1)),
                self.truthy(&arg(4)),
                arg(2).as_f32() as i32,
                arg(3).as_f32() as usize,
            )?);
        }
        Ok(self.store_icon(icon))
    }

    /// A freshly constructed `/icon()` with no source is a real zero-sized icon
    /// value, not a datum-like object. The bytecode treats icon values as
    /// `PIXELS` internally; returning an object here makes Width/Scale read a
    /// null receiver.
    pub(crate) fn new_empty_icon(&self) -> Val {
        self.store_icon(Rc::new(Icon { width: 0, height: 0, states: Vec::new(), ref_state: None }))
    }

    /// Method-call form of the icon built-ins. Some DM call sites use the
    /// dedicated opcodes (`Width`, `Scale`, ...), but a `var/icon` receiver can
    /// also compile to an ordinary proc call. A native icon value has no DMB
    /// class for that call to dispatch through, so handle it here.
    pub(crate) fn icon_method_call(
        &self,
        f: &Frame,
        target: Val,
        name: &str,
        argv: &[Val],
    ) -> Option<Result<Val, String>> {
        if target.tag != PIXELS {
            return None;
        }
        let mut args = Vec::with_capacity(argv.len() + 1);
        args.push(target);
        args.extend_from_slice(argv);
        let arg = |i| args.get(i).copied().unwrap_or_else(Val::null);
        // Every other /icon proc changes the icon in place and returns null
        // (tests/probes_diff/iconproc T33-T35).
        let result = match name {
            "Width" => return Some(self.icon_size(target, Val::num(1.0))),
            "Height" => return Some(self.icon_size(target, Val::num(2.0))),
            "Scale" => self.scale_icon(target, arg(1).as_f32() as i32, arg(2).as_f32() as i32),
            "Shift" => self.shift_icon(
                target,
                arg(1).as_f32() as i32,
                arg(2).as_f32() as i32,
                self.truthy(&arg(3)),
            ),
            "Crop" => self.crop_icon(
                target,
                [
                    arg(1).as_f32() as i32,
                    arg(2).as_f32() as i32,
                    arg(3).as_f32() as i32,
                    arg(4).as_f32() as i32,
                ],
            ),
            "Blend" => self.icon_blend(target, arg(1), arg(2), arg(3), arg(4)),
            "Flip" => self.flip_icon(target, arg(1).as_f32() as i32),
            "Turn" => self.turn_icon_mode(f, target, arg(1), self.truthy(&arg(2))),
            "SwapColor" => self.swap_icon_color(target, arg(1), arg(2)),
            "DrawBox" => self.draw_box(target, arg(1), [arg(2), arg(3), arg(4), arg(5)]),
            "SetIntensity" => self.set_intensity(target, arg(1), arg(2), arg(3)),
            "Insert" => self.insert_icon(&args),
            "MapColors" => self.map_icon_colors(&args),
            _ => return None,
        };
        Some(result.map(|changed| {
            self.icon_in_place(target, changed);
            Val::null()
        }))
    }

    fn store_icon(&self, icon: Rc<Icon>) -> Val {
        let mut icons = self.icon_store.icons.borrow_mut();
        let id = icons.len() as u32;
        icons.push(icon);
        Val {
            tag: PIXELS,
            data: id,
        }
    }

    pub(crate) fn icon_blend(
        &self,
        base: Val,
        source: Val,
        mode: Val,
        x: Val,
        y: Val,
    ) -> Result<Val, String> {
        let mode = if mode.tag == 0 { 3.0 } else { mode.as_f32() };
        if !(0.0..=6.0).contains(&mode) || mode.fract() != 0.0 {
            return Err(format!("unsupported IconBlend mode {mode}"));
        }
        if self.zero_sized_icon(base) {
            return Ok(base);
        }
        let mut result = self.icon_pixels(base)?;
        let base = Rc::make_mut(&mut result);
        let color = if source.tag == 0x06 {
            let text = self.string_of(source.data);
            let hex = text
                .strip_prefix('#')
                .ok_or("expected an icon or hex color")?;
            if !matches!(hex.len(), 6 | 8) {
                return Err("invalid icon blend color".into());
            }
            let parsed = u32::from_str_radix(hex, 16).map_err(|_| "invalid icon blend color")?;
            Some(if hex.len() == 6 {
                (parsed << 8 | 255).to_be_bytes()
            } else {
                parsed.to_be_bytes()
            })
        } else {
            None
        };
        let source = if color.is_none() {
            Some(self.read_icon(source)?)
        } else {
            None
        };
        let (x, y) = (
            i64::from(x.as_f32() as i32) - 1,
            i64::from(y.as_f32() as i32) - 1,
        );
        for state in &mut base.states {
            for (index, pixels) in state.tiles.iter_mut().enumerate() {
                if let Some(color) = color {
                    for pixel in pixels {
                        *pixel = blend_pixel(*pixel, color, mode as u8);
                    }
                    continue;
                }
                let source = source.as_ref().unwrap();
                let Some(other) = source
                    .state(&state.name, state.moving)
                    .or_else(|| source.state("", false))
                else {
                    continue;
                };
                let dir = DIRECTIONS[index % state.directions];
                let frame = index / state.directions % other.frames + 1;
                let Some(overlay) = other.tile(dir, frame) else {
                    continue;
                };
                for sy in 0..source.height {
                    let dy = y + sy as i64;
                    if !(0..base.height as i64).contains(&dy) {
                        continue;
                    }
                    for sx in 0..source.width {
                        let dx = x + sx as i64;
                        if !(0..base.width as i64).contains(&dx) {
                            continue;
                        }
                        let src = overlay[(source.height - sy - 1) * source.width + sx];
                        let dst =
                            &mut pixels[(base.height - dy as usize - 1) * base.width + dx as usize];
                        *dst = blend_pixel(*dst, src, mode as u8);
                    }
                }
            }
        }
        Ok(self.store_icon(result))
    }

    pub(crate) fn shift_icon(
        &self,
        value: Val,
        direction: i32,
        amount: i32,
        wrap: bool,
    ) -> Result<Val, String> {
        if self.zero_sized_icon(value) {
            return Ok(value);
        }
        let icon = self.icon_pixels(value)?;
        let (dx, dy, _) = super::state::dir_delta(direction);
        let dx = i64::from(dx) * i64::from(amount);
        let dy = i64::from(dy) * i64::from(amount);
        let (width, height) = (icon.width as i64, icon.height as i64);
        let shifted = transform_tiles(&icon, icon.width, icon.height, |tile, x, y| {
            let (mut sx, mut sy) = (x as i64 - dx, y as i64 + dy);
            if wrap {
                sx = sx.rem_euclid(width);
                sy = sy.rem_euclid(height);
            }
            sample(tile, sx, sy, width, height)
        })?;
        Ok(self.store_icon(Rc::new(shifted)))
    }

    pub(crate) fn scale_icon(&self, value: Val, width: i32, height: i32) -> Result<Val, String> {
        if self.zero_sized_icon(value) {
            return Ok(value);
        }
        if width <= 0 || height <= 0 {
            return Err("bad icon operation".into());
        }
        let icon = self.icon_pixels(value)?;
        let scaled = Self::scale_pixels(&icon, width as usize, height as usize)?;
        Ok(self.store_icon(Rc::new(scaled)))
    }

    fn scale_pixels(icon: &Icon, width: usize, height: usize) -> Result<Icon, String> {
        transform_tiles(icon, width, height, |tile, x, y| {
            let mut rgb = [0u128; 3];
            let mut alpha = 0u128;
            let mut color_weight = 0u128;
            let mut total_weight = 0u128;
            for (sy, wy) in scale_samples(y, icon.height, height) {
                for (sx, wx) in scale_samples(x, icon.width, width) {
                    let weight = wx as u128 * wy as u128;
                    let pixel = tile[sy * icon.width + sx];
                    if pixel[3] != 0 {
                        for i in 0..3 {
                            rgb[i] += u128::from(pixel[i]) * weight;
                        }
                        color_weight += weight;
                    }
                    alpha += u128::from(pixel[3]) * weight;
                    total_weight += weight;
                }
            }
            let [r, g, b] = rgb.map(|channel| (channel / color_weight.max(1)) as u8);
            [r, g, b, (alpha / total_weight) as u8]
        })
    }

    pub(crate) fn insert_icon(&self, args: &[Val]) -> Result<Val, String> {
        let arg = |i| args.get(i).copied().unwrap_or_else(Val::null);
        if self.zero_sized_icon(arg(0)) {
            return Ok(arg(0));
        }
        let source = self.read_icon(arg(1))?;
        let name = if arg(2).tag == 0 {
            String::new()
        } else {
            self.render_val(&arg(2))
        };
        let dir = arg(3).as_f32() as i32;
        let frame = (arg(4).as_f32() as usize).max(1);
        let moving = self.truthy(&arg(5));
        let tile = source
            .states
            .first()
            .and_then(|state| state.tiles.first())
            .ok_or("bad icon operation")?;
        let mut result = self.icon_pixels(arg(0))?;
        if (result.width, result.height) != (source.width, source.height) {
            result = Rc::new(Self::scale_pixels(&result, source.width, source.height)?);
        }
        let icon = Rc::make_mut(&mut result);
        let index = match icon
            .states
            .iter()
            .position(|state| state.name == name && state.moving == moving)
        {
            Some(index) => index,
            None => {
                let mut state = State::new(name);
                state.moving = moving;
                icon.states.push(state);
                icon.states.len() - 1
            }
        };
        let state = &mut icon.states[index];
        let direction = if dir == 0 {
            0
        } else {
            DIRECTIONS
                .iter()
                .position(|&value| value == dir)
                .ok_or("bad icon operation")?
        };
        let directions = state.directions.max(if direction >= 4 {
            8
        } else if direction > 0 {
            4
        } else {
            1
        });
        let frames = state.frames.max(frame);
        let pixel_count = icon.width * icon.height;
        if frames
            .checked_mul(directions)
            .and_then(|count| count.checked_mul(pixel_count))
            .is_none_or(|pixels| pixels > 64 * 1024 * 1024)
        {
            return Err("bad icon operation".into());
        }
        if directions != state.directions {
            let mut tiles = vec![Vec::new(); frames * directions];
            for (index, existing) in state.tiles.drain(..).enumerate() {
                tiles[index / state.directions * directions + index % state.directions] = existing;
            }
            state.tiles = tiles;
        }
        state.tiles.resize_with(frames * directions, Vec::new);
        state.tiles[(frame - 1) * directions + direction].clone_from(tile);
        for pixels in &mut state.tiles {
            pixels.resize(pixel_count, [0; 4]);
        }
        state.frames = frames;
        state.directions = directions;
        Ok(self.store_icon(result))
    }

    pub(crate) fn map_icon_colors(&self, args: &[Val]) -> Result<Val, String> {
        let (&base, values) = args.split_first().ok_or("bad icon operation")?;
        if self.zero_sized_icon(base) {
            return Ok(base);
        }
        let mut matrix = [[0.0f32; 4]; 5];
        matrix[3][3] = 1.0;
        match values.len() {
            4 | 5 => {
                for (index, value) in values.iter().enumerate() {
                    if value.tag == 0x06 {
                        let (color, alpha) =
                            super::colors::parse(self.string_of(value.data).as_ref())
                                .ok_or("bad icon operation")?;
                        let row = if values.len() == 4 && index == 3 {
                            4
                        } else {
                            index
                        };
                        let [_, r, g, b] = color.to_be_bytes();
                        for (channel, component) in [r, g, b].into_iter().enumerate() {
                            matrix[row][channel] = f32::from(component) / 255.0;
                        }
                        if values.len() == 5 {
                            matrix[row][3] = f32::from(alpha.unwrap_or(255)) / 255.0;
                        }
                    }
                }
            }
            12 => {
                for (index, value) in values.iter().enumerate() {
                    let row = index / 3;
                    matrix[if row == 3 { 4 } else { row }][index % 3] = value.as_f32();
                }
            }
            20 => {
                for (index, value) in values.iter().enumerate() {
                    matrix[index / 4][index % 4] = value.as_f32();
                }
            }
            _ => return Err("bad icon operation".into()),
        }
        let mut result = self.icon_pixels(base)?;
        for state in &mut Rc::make_mut(&mut result).states {
            // Transparent pixels are mapped too, keeping their stored RGB: an alpha
            // offset makes them visible (dd.exe, tests/probes_diff/iconops T29).
            for pixel in state.tiles.iter_mut().flatten() {
                let [r, g, b, a] = pixel.map(f32::from);
                let input = [r, g, b, a, 255.0];
                for (channel, component) in pixel.iter_mut().enumerate() {
                    let value: f32 = matrix
                        .iter()
                        .zip(input)
                        .map(|(row, value)| row[channel] * value)
                        .sum();
                    *component = value.round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        Ok(self.store_icon(result))
    }

    /// icon.DrawBox(rgb, x1, y1, x2 = x1, y2 = y1): fill the rectangle (corners in
    /// either order, 1,1 at the lower left, clipped to the icon) in every state,
    /// direction and frame. The colour replaces the pixels, alpha included; null
    /// clears them (DM reference; dd.exe, probe `iconops`).
    pub(crate) fn draw_box(&self, value: Val, color: Val, corners: [Val; 4]) -> Result<Val, String> {
        if self.zero_sized_icon(value) {
            return Ok(value);
        }
        let paint: Pixel = match color.tag {
            0x00 => [0; 4],
            0x06 => {
                let (rgb, alpha) = super::colors::parse(self.string_of(color.data).as_ref())
                    .ok_or("bad icon operation")?;
                let [_, r, g, b] = rgb.to_be_bytes();
                [r, g, b, alpha.unwrap_or(255)]
            }
            _ => return Err("bad icon operation".into()),
        };
        let [x1, y1, x2, y2] = corners;
        let (x1, y1) = (x1.as_f32() as i64, y1.as_f32() as i64);
        let x2 = if x2.tag == 0 { x1 } else { x2.as_f32() as i64 };
        let y2 = if y2.tag == 0 { y1 } else { y2.as_f32() as i64 };
        let mut result = self.icon_pixels(value)?;
        let icon = Rc::make_mut(&mut result);
        let (width, height) = (icon.width as i64, icon.height as i64);
        let (xa, xb) = (x1.min(x2).max(1), x1.max(x2).min(width));
        let (ya, yb) = (y1.min(y2).max(1), y1.max(y2).min(height));
        for state in &mut icon.states {
            for tile in &mut state.tiles {
                for y in ya..=yb {
                    for x in xa..=xb {
                        let index = ((height - y) * width + (x - 1)) as usize;
                        if let Some(pixel) = tile.get_mut(index) {
                            *pixel = paint;
                        }
                    }
                }
            }
        }
        Ok(self.store_icon(result))
    }

    /// icon.SetIntensity(r, g = r, b = r): scale each pixel's red, green and blue
    /// (rounded, clamped to 255); alpha is kept (DM reference; dd.exe, probe `iconops`).
    /// The built-in `/icon/proc/SetIntensity` passes -1 for an omitted g or b, which
    /// means "same as r".
    pub(crate) fn set_intensity(&self, value: Val, r: Val, g: Val, b: Val) -> Result<Val, String> {
        if self.zero_sized_icon(value) {
            return Ok(value);
        }
        let r = r.as_f32();
        let factor = |v: Val| if v.tag == 0 || v.as_f32() < 0.0 { r } else { v.as_f32() };
        let factors = [r, factor(g), factor(b)];
        let mut result = self.icon_pixels(value)?;
        for state in &mut Rc::make_mut(&mut result).states {
            for pixel in state.tiles.iter_mut().flatten() {
                for (component, k) in pixel.iter_mut().zip(factors) {
                    *component = (f32::from(*component) * k).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        Ok(self.store_icon(result))
    }

    pub(crate) fn crop_icon(&self, value: Val, [x1, y1, x2, y2]: [i32; 4]) -> Result<Val, String> {
        if self.zero_sized_icon(value) {
            return Ok(value);
        }
        let icon = self.icon_pixels(value)?;
        let width = x1.abs_diff(x2) as usize + 1;
        let height = y1.abs_diff(y2) as usize + 1;
        let (left, top) = (
            i64::from(x1.min(x2)) - 1,
            icon.height as i64 - i64::from(y1.max(y2)),
        );
        let cropped = transform_tiles(&icon, width, height, |tile, x, y| {
            sample(
                tile,
                left + x as i64,
                top + y as i64,
                icon.width as i64,
                icon.height as i64,
            )
        })?;
        Ok(self.store_icon(Rc::new(cropped)))
    }

    /// `icon.Turn(angle)`: rotate every frame clockwise about its centre. A non-square
    /// icon is left unchanged. Right angles permute pixels exactly (iconproc T1, T38).
    ///
    /// Other angles are not dd.exe's sampling, which is not a nearest-pixel inverse
    /// rotation for any centre or rounding rule measured (tests/probes_icon/turnmap).
    /// This takes, for each destination pixel centre, the source pixel under it rotated
    /// back (`floor` of the offset from the centre, plus half a pixel on odd sizes), and
    /// leaves it transparent when that point is more than half a pixel outside the icon.
    /// Against the turnmap measurements about 4% of pixels differ (none at 10 or 135
    /// degrees on 8x8, more at 30 and 45 degrees), so each such call prints a
    /// `[rustyond]` diagnostic.
    pub(crate) fn turn_icon(&self, f: &Frame, value: Val, angle: f32) -> Result<Val, String> {
        if self.zero_sized_icon(value) {
            return Ok(value);
        }
        let icon = self.icon_pixels(value)?;
        if icon.width != icon.height {
            return Ok(value);
        }
        let n = icon.width;
        let turns = angle.rem_euclid(360.0);
        let right = (turns / 90.0).fract() == 0.0;
        if !right {
            self.diagnose(f, format!("icon Turn({angle}) at a non-right angle does not sample pixels as dd.exe does"));
        }
        let (c, s) = {
            let t = -f64::from(angle).to_radians();
            (t.cos(), t.sin())
        };
        let half = n as f64 / 2.0;
        let turned = transform_tiles(&icon, n, n, |tile, x, y| {
            let (sx, sy) = if right {
                match turns as u32 {
                    90 => (y, n - 1 - x),
                    180 => (n - 1 - x, n - 1 - y),
                    270 => (n - 1 - y, x),
                    _ => (x, y),
                }
            } else {
                let (px, py) = (x as f64 + 0.5 - half, y as f64 + 0.5 - half);
                let (rx, ry) = (c * px - s * py, s * px + c * py);
                if rx.abs() > half + 0.5 || ry.abs() > half + 0.5 {
                    return [0; 4];
                }
                let odd = if n % 2 == 1 { 0.5 } else { 0.0 };
                let clamp = |v: f64| (((v + odd).floor() + (n / 2) as f64).max(0.0) as usize).min(n - 1);
                (clamp(rx), clamp(ry))
            };
            tile[sy * n + sx]
        })?;
        Ok(self.store_icon(Rc::new(turned)))
    }

    /// The `icon_store` slot an icon value holds its pixels in: a `PIXELS` value, or an
    /// `/icon` object's inner pixels.
    fn icon_slot(&self, value: Val) -> Option<u32> {
        match value.tag {
            PIXELS => Some(value.data),
            0x29 => self
                .objects
                .borrow()
                .get(value.data as usize)
                .filter(|obj| self.class_paths.get(obj.class_id as usize).is_some_and(|path| path == "/icon"))
                .and_then(|obj| object_field_from(obj, self.icon_field, &self.class_defaults, self.class_tags_rc.as_slice()))
                .filter(|inner| inner.tag == PIXELS)
                .map(|inner| inner.data),
            _ => None,
        }
    }

    /// The value an `/icon` proc leaves in the variable it was called on. dd.exe changes
    /// the /icon itself, so every reference to it sees the new pixels and `A == B` stays
    /// true (tests/probes_diff/iconproc T33-T35): `result`'s pixels go into `base`'s slot
    /// and `base` is kept. A `base` with no slot of its own (a file, null) takes `result`.
    pub(crate) fn icon_in_place(&self, base: Val, result: Val) -> Val {
        let (Some(target), Some(source)) = (self.icon_slot(base), self.icon_slot(result)) else {
            return result;
        };
        if target != source {
            let mut icons = self.icon_store.icons.borrow_mut();
            if let Some(pixels) = icons.get(source as usize).cloned()
                && let Some(slot) = icons.get_mut(target as usize)
            {
                *slot = pixels;
            }
        }
        base
    }

    /// A separate copy of an icon value's (or /icon object's) pixels, for a holder that
    /// must not follow later in-place changes (`atom.icon = I`, iconproc T36).
    pub(crate) fn icon_snapshot(&self, value: Val) -> Val {
        let Some(slot) = self.icon_slot(value) else {
            return value;
        };
        let pixels = self.icon_store.icons.borrow().get(slot as usize).cloned();
        pixels.map_or(value, |pixels| self.store_icon(pixels))
    }

    /// `Turn(angle, antialias)`: /icon/proc/Turn runs TurnOrFlipIcon mode 5, or mode 9
    /// with antialias set. dd.exe 516 gives the same pixels either way
    /// (tests/probes_icon/turnmap T11, T12), so the flag changes nothing here.
    pub(crate) fn turn_icon_mode(&self, f: &Frame, value: Val, angle: Val, _antialias: bool) -> Result<Val, String> {
        self.turn_icon(f, value, angle.as_f32())
    }

    /// `icon.Flip(dir)`: mirror every frame. NORTH/SOUTH flip top to bottom,
    /// EAST/WEST left to right; a diagonal mirrors across the other diagonal and needs
    /// a square icon. Anything else leaves the icon unchanged (dd.exe).
    pub(crate) fn flip_icon(&self, value: Val, dir: i32) -> Result<Val, String> {
        if self.zero_sized_icon(value) {
            return Ok(value);
        }
        let icon = self.icon_pixels(value)?;
        let (w, h) = (icon.width, icon.height);
        let square = w == h;
        let map: fn(usize, usize, usize, usize) -> (usize, usize) = match dir {
            1 | 2 => |x, y, _, h| (x, h - 1 - y),
            4 | 8 => |x, y, w, _| (w - 1 - x, y),
            5 | 10 if square => |x, y, _, _| (y, x),
            9 | 6 if square => |x, y, w, _| (w - 1 - y, w - 1 - x),
            _ => return Ok(value),
        };
        let flipped = transform_tiles(&icon, w, h, |tile, x, y| {
            let (sx, sy) = map(x, y, w, h);
            tile[sy * w + sx]
        })?;
        Ok(self.store_icon(Rc::new(flipped)))
    }

    /// `icon.SwapColor(old, new)` (dd.exe, tests/probes_diff/iconops). An old colour
    /// with alpha matches that exact RGBA and is replaced by `new` (opaque when it has
    /// no alpha); an old colour without alpha matches the RGB at any alpha and keeps
    /// each pixel's alpha, unless `new` is fully transparent. A null old colour matches
    /// transparent pixels, and a null new colour is transparent.
    pub(crate) fn swap_icon_color(&self, value: Val, old: Val, new: Val) -> Result<Val, String> {
        if self.zero_sized_icon(value) {
            return Ok(value);
        }
        let color = |v: Val| -> Result<Option<(Pixel, bool)>, String> {
            if v.tag == 0 {
                return Ok(None);
            }
            let text = self.render_val(&v);
            let (rgb, alpha) = super::colors::parse(&text).ok_or("bad color")?;
            let [_, r, g, b] = rgb.to_be_bytes();
            Ok(Some(([r, g, b, alpha.unwrap_or(255)], alpha.is_some())))
        };
        let (old, new) = (color(old)?, color(new)?);
        let mut result = self.icon_pixels(value)?;
        for pixel in Rc::make_mut(&mut result).states.iter_mut().flat_map(|s| s.tiles.iter_mut()).flatten() {
            let keep_alpha = match old {
                None if pixel[3] == 0 => false,
                None => continue,
                // Every fully transparent pixel is the same colour here.
                Some((rgba, true)) if *pixel == rgba || (pixel[3] == 0 && rgba[3] == 0) => false,
                Some((rgba, false)) if pixel[..3] == rgba[..3] => true,
                _ => continue,
            };
            *pixel = match new {
                None => [0; 4],
                Some((rgba, _)) if keep_alpha && rgba[3] != 0 => [rgba[0], rgba[1], rgba[2], pixel[3]],
                Some(_) if keep_alpha => [0; 4],
                Some((rgba, _)) => rgba,
            };
        }
        Ok(self.store_icon(result))
    }

    pub(crate) fn icon_states(&self, icon: Val) -> Result<Vec<Val>, String> {
        let icon = self.read_icon(icon)?;
        let mut states = Vec::new();
        for state in &icon.states {
            let value = Val {
                tag: 0x06,
                data: self.alloc_string(state.name.clone()),
            };
            if !states.contains(&value) {
                states.push(value);
            }
        }
        Ok(states)
    }

    pub(crate) fn icon_size(&self, icon: Val, axis: Val) -> Result<Val, String> {
        let icon = self.icon_pixels(icon)?;
        let size = if axis.as_f32() == 1.0 {
            icon.width
        } else {
            icon.height
        };
        Ok(Val::num(size as f32))
    }

    pub(crate) fn icon_pixel(&self, args: &[Val]) -> Result<Val, String> {
        let arg = |i| args.get(i).copied().unwrap_or_else(Val::null);
        let icon = self.icon_pixels(arg(0))?;
        let (x, y) = (arg(1).as_f32() as usize, arg(2).as_f32() as usize);
        if x == 0 || x > icon.width || y == 0 || y > icon.height {
            return Ok(Val::null());
        }
        let Some(tile) = icon
            .state(&self.render_val(&arg(3)), self.truthy(&arg(6)))
            .and_then(|state| {
                let dir = arg(4).as_f32() as i32;
                if state.directions == 1 && !matches!(dir, 0 | 2) {
                    return None;
                }
                state.tile(dir, arg(5).as_f32() as usize)
            })
        else {
            return Ok(Val::null());
        };
        let [r, g, b, a] = tile[(icon.height - y) * icon.width + x - 1];
        if a == 0 {
            return Ok(Val::null());
        }
        let text = if a == 255 {
            format!("#{r:02x}{g:02x}{b:02x}")
        } else {
            format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
        };
        Ok(Val {
            tag: 0x06,
            data: self.alloc_string(text),
        })
    }
}

fn sample(tile: &[Pixel], x: i64, y: i64, width: i64, height: i64) -> Pixel {
    if (0..width).contains(&x) && (0..height).contains(&y) {
        tile[(y * width + x) as usize]
    } else {
        [0; 4]
    }
}

fn transform_tiles(
    icon: &Icon,
    width: usize,
    height: usize,
    pixel: impl Fn(&[Pixel], usize, usize) -> Pixel,
) -> Result<Icon, String> {
    let area = width.checked_mul(height).ok_or("bad icon operation")?;
    let mut states = Vec::with_capacity(icon.states.len());
    for state in &icon.states {
        let mut tiles = Vec::with_capacity(state.tiles.len());
        for old in &state.tiles {
            let mut next = Vec::new();
            next.try_reserve_exact(area)
                .map_err(|_| "bad icon operation")?;
            for y in 0..height {
                for x in 0..width {
                    next.push(pixel(old, x, y));
                }
            }
            tiles.push(next);
        }
        states.push(State {
            name: state.name.clone(),
            moving: state.moving,
            directions: state.directions,
            frames: state.frames,
            tiles,
            delay: state.delay.clone(),
            extra: state.extra.clone(),
        });
    }
    Ok(Icon {
        width,
        height,
        states,
        ref_state: None,
    })
}

// Enlargement repeats a pixel. Reduction weights each overlapping source
// pixel by the fraction of its span that falls into the destination pixel.
fn scale_samples(index: usize, source: usize, dest: usize) -> impl Iterator<Item = (usize, usize)> {
    let (start, end, unit) = if source <= dest {
        let sample = index * source / dest;
        (sample, sample + 1, 1)
    } else {
        (index * source, (index + 1) * source, dest)
    };
    (start / unit..end.div_ceil(unit)).map(move |sample| {
        (
            sample,
            end.min((sample + 1) * unit) - start.max(sample * unit),
        )
    })
}

#[cfg(test)]
mod dmi_export_tests {
    use super::*;

    fn tile(seed: u32, width: usize, height: usize, colours: u32) -> Vec<Pixel> {
        (0..(width * height) as u32)
            .map(|i| {
                let c = (i * 7 + seed * 13) % colours;
                [(c & 0xff) as u8, ((c >> 8) & 0xff) as u8, (seed & 0xff) as u8, 255]
            })
            .collect()
    }

    fn round_trip(icon: &Icon) -> Icon {
        let bytes = icon.dmi_png().expect("export");
        Icon::decode(&bytes).expect("exported DMI decodes")
    }

    #[test]
    fn every_state_frame_and_direction_survives_export() {
        let (w, h) = (8, 8);
        let mut walk = State::new("walk".into());
        walk.directions = 4;
        walk.frames = 2;
        walk.delay = Some("1,2".into());
        walk.extra.push(("loop".into(), "1".into()));
        walk.tiles = (0..8).map(|i| tile(i, w, h, 40)).collect();
        let mut idle = State::new("idle".into());
        idle.tiles = vec![tile(99, w, h, 40)];
        let icon = Icon { width: w, height: h, states: vec![walk, idle], ref_state: None };
        let back = round_trip(&icon);
        assert_eq!(back.states.len(), 2);
        assert_eq!(back.states[0].name, "walk");
        assert_eq!((back.states[0].directions, back.states[0].frames), (4, 2));
        assert_eq!(back.states[0].delay.as_deref(), Some("1,2"));
        assert_eq!(back.states[0].extra, vec![("loop".to_owned(), "1".to_owned())]);
        for (a, b) in icon.states.iter().zip(&back.states) {
            assert_eq!(a.tiles, b.tiles, "state {}", a.name);
        }
    }

    #[test]
    fn more_than_256_colours_exports_as_rgba() {
        let (w, h) = (32, 32);
        let mut state = State::new(String::new());
        state.tiles = vec![tile(1, w, h, 1000)];
        let icon = Icon { width: w, height: h, states: vec![state], ref_state: None };
        let back = round_trip(&icon);
        assert_eq!(back.states[0].tiles, icon.states[0].tiles);
    }

    #[test]
    fn small_palette_icon_keeps_byond_stream_header() {
        let (w, h) = (4, 4);
        let mut state = State::new(String::new());
        state.tiles = vec![tile(1, w, h, 2)];
        let icon = Icon { width: w, height: h, states: vec![state], ref_state: None };
        let bytes = icon.dmi_png().unwrap();
        let idat = bytes.windows(4).position(|c| c == b"IDAT").unwrap();
        assert_eq!(&bytes[idat + 4..idat + 6], &[0x08, 0x99]);
        assert_eq!(round_trip(&icon).states[0].tiles, icon.states[0].tiles);
    }
}
