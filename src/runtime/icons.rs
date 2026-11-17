use super::state::{Frame, ObjSlot, Val, Vm};
use crate::format::resources::Resources;
use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::io::Cursor;
use std::path::PathBuf;
use std::rc::Rc;

const PIXELS: u8 = 0xFE;
const DYNAMIC_RESOURCE: u32 = 1 << 31;
const DIRECTIONS: [i32; 8] = [2, 1, 4, 8, 6, 10, 5, 9];
type Pixel = [u8; 4];

#[derive(Clone)]
pub(crate) struct Icon {
    width: usize,
    height: usize,
    states: Vec<State>,
}

#[derive(Clone)]
struct State {
    name: String,
    moving: bool,
    directions: usize,
    frames: usize,
    tiles: Vec<Vec<Pixel>>,
}

impl State {
    fn new(name: String) -> Self {
        Self {
            name,
            moving: false,
            directions: 1,
            frames: 1,
            tiles: Vec::new(),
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

pub(crate) struct IconStore<'a> {
    pub(crate) archive: PathBuf,
    pub(crate) dmb: &'a [u8],
    pub(crate) large: bool,
    pub(crate) resources: OnceCell<Result<Resources, String>>,
    pub(crate) dynamic: RefCell<Vec<(String, Vec<u8>)>>,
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
            _ => {}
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
        })
    }

    fn state(&self, name: &str, moving: bool) -> Option<&State> {
        self.states
            .iter()
            .find(|state| state.name == name && state.moving == moving)
    }

    fn select(&self, name: &str, moving: bool, dir: i32, frame: usize) -> Result<Self, String> {
        let original = self
            .state(name, moving)
            .ok_or_else(|| format!("DMI state {name:?} not found"))?;
        let mut state = State::new(String::new());
        state.frames = if frame == 0 { original.frames } else { 1 };
        state.directions = if dir == 0 { original.directions } else { 1 };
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
    if mode == 3 {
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
            2 => (u32::from(dst[i]) * u32::from(src[i]) / 255) as u8,
            3 => ((u32::from(dst[i]) * (255 - b) + u32::from(src[i]) * b + 127) / 255) as u8,
            _ => unreachable!(),
        };
    }
    out
}

impl Vm<'_> {
    pub(crate) fn is_icon(&self, value: Val) -> bool {
        match value.tag {
            0x0c => self.icon_store.resource(value.data)
                .is_some_and(|bytes| bytes.starts_with(b"\x89PNG\r\n\x1a\n")),
            0x29 => self.objects.borrow().get(value.data as usize)
                .and_then(|object| self.class_paths.get(object.class_id as usize))
                .is_some_and(|path| path == "/icon"),
            _ => false,
        }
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
        let lists = f.dmlists.borrow();
        let argv = if arglist.tag == 0x28 {
            lists
                .get(arglist.data as usize)
                .map_or(&[][..], Vec::as_slice)
        } else {
            argv
        };
        let assoc = f.assoc.borrow();
        let items = (arglist.tag == 0x28)
            .then(|| assoc.get(arglist.data as usize))
            .flatten();
        let mut positional = [None; NAMES.len()];
        for (slot, value) in positional.iter_mut().zip(argv.iter().copied()) {
            *slot = Some(value);
        }
        if let Some(items) = items {
            for &((tag, data), value) in items {
                if tag == 0x2a {
                    let position = Val { tag, data }.as_f32();
                    if position >= 1.0 && position.fract() == 0.0 {
                        if let Some(slot) = positional.get_mut(position as usize - 1) {
                            *slot = Some(value);
                        }
                    }
                }
            }
        }
        let mut values = [None; NAMES.len()];
        let omitted_loc = positional[1].is_some_and(|value| value.tag == 0x06);
        for (index, value) in positional.into_iter().enumerate() {
            let slot = index + usize::from(index > 0 && omitted_loc);
            if let Some(target) = values.get_mut(slot) {
                *target = value;
            }
        }
        if let Some(items) = items {
            for &((tag, data), value) in items.iter().filter(|((tag, _), _)| *tag != 0x2a) {
                let name = self.render_val(&Val { tag, data });
                let slot = NAMES
                    .iter()
                    .position(|&param| param == name)
                    .ok_or_else(|| format!("bad arg name '{name}'"))?;
                values[slot] = Some(value);
            }
        }
        let class_id = self
            .class_paths
            .iter()
            .position(|path| path == "/image")
            .ok_or("DMB is missing its /image class")? as u32;
        let mut fields: std::collections::HashMap<_, _> = self.class_defaults[class_id as usize]
            .iter()
            .copied()
            .collect();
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
                    let inherited = donor.fields.get(&id).copied().or_else(|| {
                        self.class_defaults[donor.class_id as usize]
                            .iter()
                            .find_map(|&(key, value)| (key == id).then_some(value))
                    });
                    supplied = supplied.or(inherited);
                }
                fields.insert(id, supplied.unwrap_or(defaults[index]));
            }
        }
        drop(objects);
        let mut objects = f.objects.borrow_mut();
        let id = objects.len() as u32;
        objects.push(ObjSlot { class_id, fields });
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
                .and_then(|obj| obj.fields.get(&self.icon_field))
                .copied();
            if let Some(inner) = inner.filter(|inner| inner.tag == PIXELS) {
                return self.icon_pixels(inner);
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
            for pixel in state
                .tiles
                .iter_mut()
                .flatten()
                .filter(|pixel| pixel[3] != 0)
            {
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

    pub(crate) fn crop_icon(&self, value: Val, [x1, y1, x2, y2]: [i32; 4]) -> Result<Val, String> {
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
        });
    }
    Ok(Icon {
        width,
        height,
        states,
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
