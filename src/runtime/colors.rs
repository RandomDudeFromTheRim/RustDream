use super::state::Val;

pub(crate) fn channels(color: Option<&str>, space: i32) -> Result<Vec<Val>, String> {
    let (hex, alpha) = match color {
        None => (0xffffff, None),
        Some(color) => parse(color).ok_or("bad color")?,
    };
    let [_, r, g, b] = hex.to_be_bytes();
    let rgb = [f64::from(r), f64::from(g), f64::from(b)];
    let values = match space {
        1..=3 => convert(rgb.map(|channel| channel / 255.0), space),
        _ => rgb,
    };
    Ok(values
        .into_iter()
        .map(|channel| Val::num(channel as f32))
        .chain(alpha.map(|channel| Val::num(f32::from(channel))))
        .collect())
}

pub(crate) fn parse(color: &str) -> Option<(u32, Option<u8>)> {
    if let Some(hex) = color.strip_prefix('#') {
        if !matches!(hex.len(), 3 | 4 | 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let rgba = u32::from_str_radix(hex, 16).ok()?;
        return Some(match hex.len() {
            3 => (expand_short(rgba), None),
            4 => (expand_short(rgba >> 4), Some((rgba & 15) as u8 * 17)),
            6 => (rgba, None),
            _ => (rgba >> 8, Some(rgba as u8)),
        });
    }
    let hex = match color.to_ascii_lowercase().as_str() {
        "black" => 0x000000,
        "white" => 0xffffff,
        "red" => 0xff0000,
        "green" => 0x00c000,
        "blue" => 0x0000ff,
        "yellow" => 0xffff00,
        "cyan" | "aqua" => 0x00ffff,
        "magenta" | "fuchsia" => 0xff00ff,
        "purple" => 0x800080,
        "navy" => 0x000080,
        "lime" => 0x00ff00,
        "maroon" => 0x800000,
        "olive" => 0x808000,
        "teal" => 0x008080,
        "gray" | "grey" => 0x808080,
        "silver" => 0xc0c0c0,
        "transparent" => return Some((0, Some(0))),
        _ => return None,
    };
    Some((hex, None))
}

fn expand_short(value: u32) -> u32 {
    ((value >> 8) * 17 << 16) | ((value >> 4 & 15) * 17 << 8) | ((value & 15) * 17)
}

fn convert([r, g, b]: [f64; 3], space: i32) -> [f64; 3] {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let chroma = max - min;
    let hue = if chroma == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / chroma).rem_euclid(6.0)
    } else if max == g {
        (b - r) / chroma + 2.0
    } else {
        (r - g) / chroma + 4.0
    } * 60.0;
    let (saturation, value) = match space {
        1 => (if max > 0.0 { chroma / max } else { 0.0 }, max),
        2 => {
            let lightness = (max + min) / 2.0;
            let saturation = if chroma > 0.0 {
                chroma / (1.0 - (2.0 * lightness - 1.0).abs())
            } else {
                0.0
            };
            (saturation, lightness)
        }
        _ => {
            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            let saturation = if chroma > 0.0 {
                let hue_luma = (luma - min) / chroma;
                let available = if luma < hue_luma {
                    luma / hue_luma
                } else {
                    (1.0 - luma) / (1.0 - hue_luma)
                };
                chroma / available
            } else {
                0.0
            };
            (saturation, luma)
        }
    };
    [hue, saturation * 100.0, value * 100.0]
}
