//! What `core/src/psd_adjustment*.rs` read through other modules before Blood took them, for their oracles: the JSON readers of
//! `adjust_parse`, `adjust_curves`' map, `style_names`' colour, `adjust_mix`'s rows and `lab_to_srgb8`.

use std::ops::RangeInclusive;

use serde_json::{Map, Value};

use crate::lab_oracle::lab_to_srgb;

/// `num_in` without the narrowing: the JSON number itself, for a kernel
/// that must round the same value another writer rounds (`color_balance`'s
/// whole units and the PSD `blnc` writer's `hundredths`).
pub fn num_in_f64(
    params: &Map<String, Value>,
    key: &str,
    range: RangeInclusive<f64>,
    default: f64,
) -> Option<f64> {
    let value = match params.get(key) {
        None => default,
        Some(v) => v.as_f64()?,
    };
    range.contains(&value).then_some(value)
}

/// `params[key]` as a nested object. The outer `None` is malformed (the key
/// is present but is not an object); the inner `None` means the key is
/// absent, which every nested block in the schema treats as "all defaults".
pub fn obj<'a>(
    params: &'a Map<String, Value>,
    key: &str,
) -> Option<Option<&'a Map<String, Value>>> {
    match params.get(key) {
        None => Some(None),
        Some(v) => Some(Some(v.as_object()?)),
    }
}

/// `params[key]` as a boolean, or `default` when the key is absent. A
/// present non-boolean (`"true"`, `1`) is malformed rather than coerced —
/// the same strictness every other reader here applies.
pub fn boolean(params: &Map<String, Value>, key: &str, default: bool) -> Option<bool> {
    match params.get(key) {
        None => Some(default),
        Some(v) => v.as_bool(),
    }
}

/// The N named floats of an OPTIONAL nested object — `color_balance`'s tone
/// triples, `channel_mixer`'s matrix rows and `selective_color`'s ink
/// quartets all have this shape. An absent object takes `defaults` whole; a
/// present one is read key by key with `num_in`, so a missing key inside
/// it still takes its default and a wrong type or an out-of-range value
/// still makes the whole meta malformed.
pub fn nested<const N: usize>(
    params: &Map<String, Value>,
    key: &str,
    keys: [&str; N],
    range: RangeInclusive<f64>,
    defaults: [f64; N],
) -> Option<[f32; N]> {
    // Every caller's range is bounded, so the narrowing of an in-range
    // value is always finite; the check is `num_in`'s, kept.
    let wide = nested_f64(params, key, keys, range, defaults)?;
    let narrowed = wide.map(|v| v as f32);
    narrowed.iter().all(|v| v.is_finite()).then_some(narrowed)
}

/// [`nested`] without the narrowing, read key by key with [`num_in_f64`].
pub fn nested_f64<const N: usize>(
    params: &Map<String, Value>,
    key: &str,
    keys: [&str; N],
    range: RangeInclusive<f64>,
    defaults: [f64; N],
) -> Option<[f64; N]> {
    let Some(sub) = obj(params, key)? else {
        return Some(defaults);
    };
    let mut out = [0.0f64; N];
    for ((slot, name), default) in out.iter_mut().zip(keys).zip(defaults) {
        *slot = num_in_f64(sub, name, range.clone(), default)?;
    }
    Some(out)
}

/// Parses one map-form channel: exactly 256 numbers, each an integer
/// 0…255 (a float with a zero fraction is accepted). Anything else is
/// `None` — a map is never clamped, because a value outside it is not a
/// drawn curve but a corrupt one.
pub fn parse_map(value: &Value) -> Option<[u8; 256]> {
    let list = value.as_array()?;
    if list.len() != 256 {
        return None;
    }
    let mut table = [0u8; 256];
    for (slot, entry) in table.iter_mut().zip(list) {
        let v = entry.as_f64()?;
        if v.fract() != 0.0 || !(0.0..=255.0).contains(&v) {
            return None;
        }
        *slot = v as u8;
    }
    Some(table)
}

pub const MAP_KEYS: [&str; 4] = ["rgb_map", "r_map", "g_map", "b_map"];

/// Parses `#rrggbb` or `#rrggbbaa` (case-insensitive; alpha ignored);
/// `None` for anything else. Works on the BYTES, one hex digit at a time:
/// slicing the `&str` by byte index would panic on a multi-byte character
/// straddling the slice (`"#aé123"` is six bytes after the `#`), and
/// `u8::from_str_radix` would accept a sign (`"#+1+2+3"`), which no colour
/// syntax allows — a non-hex byte anywhere is simply not a colour.
pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?.as_bytes();
    if hex.len() != 6 && hex.len() != 8 {
        return None;
    }
    let nibble = |b: u8| char::from(b).to_digit(16).map(|d| d as u8);
    let byte = |i: usize| Some((nibble(hex[i])? << 4) | nibble(hex[i + 1])?);
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// Lowercase `#rrggbb`.
pub fn color_hex(color: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2])
}

pub const MIXER_KEYS: [&str; 4] = ["r", "g", "b", "constant"];
pub const MIXER_ROWS: [(&str, [f64; 4]); 3] = [
    ("red", [1.0, 0.0, 0.0, 0.0]),
    ("green", [0.0, 1.0, 0.0, 0.0]),
    ("blue", [0.0, 0.0, 1.0, 0.0]),
];
pub const MIXER_GRAY: [f64; 4] = [0.4, 0.4, 0.2, 0.0];

/// The one place a Photoshop Lab colour becomes an sRGB byte triple:
/// [`lab_to_srgb`], rounded and clamped. `None` exactly when it is.
pub fn lab_to_srgb8(lab: [f32; 3]) -> Option<[u8; 3]> {
    lab_to_srgb(lab).map(|(c, _)| c.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8))
}
