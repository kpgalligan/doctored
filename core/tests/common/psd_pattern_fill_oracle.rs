//! `core/src/psd_pattern_fill.rs` as it was before Blood took it (`blood/psd_pattern_fill.blood`): the parity tests' oracle.

use serde_json::{json, Map, Value};

use crate::psd_descriptor_oracle::{Descriptor, Item};
use crate::psd_layer_effects_fx_oracle as fx;
use crate::psd_layer_effects_oracle::Block;
use crate::psd_patterns_oracle::{pattern_id, PatternTable};
use doctored_core::blood::probe_psd_styles::{pattern_value, placed_fill, PRESETS};
use doctored_core::style::{BevelTexture, LayerStyle, PatternFill, PatternOverlay};

const MISSING: &str = "pattern overlay names a pattern the file does not carry";

/// A Pattern Stroke's missing-pattern decline (module doc).
pub const STROKE_MISSING: &str = "stroke names a pattern the file does not carry";

/// An enabled bevel texture's missing-pattern decline (module doc).
pub const TEXTURE_MISSING: &str = "bevel texture names a pattern the file does not carry";

/// A TEXT item's string.
fn text<'a>(d: &'a Descriptor, key: &[u8]) -> Option<&'a str> {
    d.items.iter().find_map(|(k, item)| match item {
        Item::Text(s) if k == key => Some(s.as_str()),
        _ => None,
    })
}

/// A number stored as `doub` or `UntF`.
fn number(d: &Descriptor, key: &[u8]) -> Result<Option<f64>, String> {
    match d.double(key) {
        Ok(Some(v)) => Ok(Some(v)),
        Ok(None) => Ok(None),
        Err(_) => d.unit(key),
    }
}

/// The `patternFill` object as `pattern_overlay` style JSON (module doc).
/// `reference` is the record's `fxrp`, `top_left` its rectangle's corner.
pub fn read(
    d: &Descriptor,
    patterns: &PatternTable,
    reference: Option<(f64, f64)>,
    top_left: (i32, i32),
) -> Result<Value, String> {
    let mut o = Map::new();
    o.insert("type".into(), json!("pattern_overlay"));
    fx::put(&mut o, "enabled", d.bool(b"enab")?);
    fx::put(&mut o, "blend", fx::blend(d, b"Md  ")?);
    fx::put(&mut o, "opacity", fx::fraction(d, b"Opct")?);
    o.extend(read_fill(
        d, b"Algn", patterns, reference, top_left, MISSING,
    )?);
    Ok(Value::Object(o))
}

/// A pattern fill's keys read from `d` (module doc) as `style_pattern_fill`
/// JSON: `Ptrn` resolved through `patterns` (`missing` when the file does
/// not carry it), `Angl`, `Scl `, `link_key` (`Algn` on an overlay, `Lnkd`
/// on a stroke; absent = linked) and `phase`, and a linked fill's anchor =
/// `top_left` − round(`reference`).
pub fn read_fill(
    d: &Descriptor,
    link_key: &[u8; 4],
    patterns: &PatternTable,
    reference: Option<(f64, f64)>,
    top_left: (i32, i32),
    missing: &str,
) -> Result<Map<String, Value>, String> {
    let mut o = Map::new();
    // Canonicalized into -180..180 by the style parser (`style_json`).
    if let Some(angle) = number(d, b"Angl")?.filter(|a| a.is_finite()) {
        o.insert("angle".into(), json!(angle));
    }
    let reference_pattern = d.object(b"Ptrn")?.ok_or(missing)?;
    let name = text(reference_pattern, b"Nm  ").unwrap_or("");
    let id = text(reference_pattern, b"Idnt").unwrap_or("");
    let (_, stored_name, tile) = patterns.find(id, name).ok_or(missing)?;
    let tile = tile.as_ref().map_err(Clone::clone)?;
    // A preset Doctored wrote comes back as that preset.
    let preset = PRESETS.iter().find_map(|(p, _)| {
        doctored_core::style::Pattern::preset(p)
            .filter(|pattern| pattern_id(pattern) == id && *pattern.tile == *tile)
    });
    let pattern = preset.unwrap_or_else(|| doctored_core::style::Pattern {
        source: doctored_core::style::PatternSource::Custom {
            name: if name.is_empty() {
                stored_name.clone()
            } else {
                name.to_string()
            },
        },
        tile: std::sync::Arc::new(tile.clone()),
    });
    o.insert("pattern".into(), pattern_value(&pattern));
    fx::put(&mut o, "scale", fx::fraction(d, b"Scl ")?);
    let linked = d.bool(link_key)?.unwrap_or(true);
    o.insert("link_with_layer".into(), json!(linked));
    if let Some(phase) = d.object(b"phase")? {
        let x = number(phase, b"Hrzn")?.unwrap_or(0.0);
        let y = number(phase, b"Vrtc")?.unwrap_or(0.0);
        o.insert("phase".into(), json!([x, y]));
    }
    if linked {
        let (mx, my) = reference
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .map_or((0, 0), |(x, y)| (x.round() as i64, y.round() as i64));
        let clamp = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
        o.insert(
            "anchor".into(),
            json!([
                clamp(i64::from(top_left.0) - mx),
                clamp(i64::from(top_left.1) - my)
            ]),
        );
    }
    Ok(o)
}

/// A bevel's `ebbl` texture keys (module doc) as its `texture` JSON object:
/// `None` when `Ptrn` is absent, or when `useTexture` is false and any part
/// of the texture fails to read; [`TEXTURE_MISSING`] when the pattern is
/// missing and `useTexture` is true. `reference` and `top_left` as [`read_fill`].
pub fn read_texture(
    d: &Descriptor,
    patterns: &PatternTable,
    reference: Option<(f64, f64)>,
    top_left: (i32, i32),
) -> Result<Option<Map<String, Value>>, String> {
    if d.object(b"Ptrn")?.is_none() {
        return Ok(None);
    }
    let used = d.bool(b"useTexture")?.unwrap_or(false);
    let mut o = match read_fill(d, b"Algn", patterns, reference, top_left, TEXTURE_MISSING) {
        Ok(o) => o,
        // A switched-off texture never renders, so any unreadable part of it
        // (a missing or unsupported tile, a malformed key) drops the texture
        // rather than declining the whole style.
        Err(_) if !used => return Ok(None),
        Err(reason) => return Err(reason),
    };
    o.remove("angle");
    fx::put(&mut o, "depth", fx::fraction(d, b"textureDepth")?);
    fx::put(&mut o, "invert", d.bool(b"InvT")?);
    Ok(Some(o))
}

/// A bevel texture's items after `useTexture` (module doc): [`fill_items`]
/// with `Algn` and no `Angl`, `textureDepth` and `InvT` after `Scl `.
pub fn texture_items(t: &BevelTexture) -> Vec<(Vec<u8>, Item)> {
    let mut items = Vec::new();
    for (key, item) in fill_items(&t.fill, b"Algn") {
        match key.as_slice() {
            b"Angl" => {}
            b"Scl " => {
                items.push((key, item));
                items.push((b"textureDepth".to_vec(), fx::percent(t.depth)));
                items.push((b"InvT".to_vec(), Item::Bool(t.invert)));
            }
            _ => items.push((key, item)),
        }
    }
    items
}

/// The overlay as its `lfx2`/`lmfx` item (module doc).
pub fn write(p: &PatternOverlay) -> (Vec<u8>, Item) {
    let mut items = fx::head(p.enabled, p.blend, p.opacity);
    items.extend(fill_items(&p.fill, b"Algn"));
    fx::tail(&mut items);
    (
        b"patternFill".to_vec(),
        Item::Object(Descriptor {
            class: b"patternFill".to_vec(),
            items,
        }),
    )
}

/// A pattern fill's items (module doc): `Ptrn` {`Nm  `, `Idnt`}, `Angl`,
/// `Scl `, `link_key` (`Algn` on an overlay, `Lnkd` on a stroke) and
/// `phase`.
pub fn fill_items(fill: &PatternFill, link_key: &[u8; 4]) -> Vec<(Vec<u8>, Item)> {
    vec![
        (
            b"Ptrn".to_vec(),
            Item::Object(Descriptor {
                class: b"Ptrn".to_vec(),
                items: vec![
                    (b"Nm  ".to_vec(), Item::Text(fill.pattern.name())),
                    (b"Idnt".to_vec(), Item::Text(pattern_id(&fill.pattern))),
                ],
            }),
        ),
        (
            b"Angl".to_vec(),
            Item::Unit(*b"#Ang", f64::from(fill.angle)),
        ),
        (b"Scl ".to_vec(), fx::percent(fill.scale)),
        (link_key.to_vec(), Item::Bool(fill.link_with_layer)),
        (
            b"phase".to_vec(),
            Item::Object(Descriptor {
                class: b"Pnt ".to_vec(),
                items: vec![
                    (b"Hrzn".to_vec(), Item::Double(f64::from(fill.phase[0]))),
                    (b"Vrtc".to_vec(), Item::Double(f64::from(fill.phase[1]))),
                ],
            }),
        ),
    ]
}

/// The record's `fxrp` body (module doc): when `style` holds a LINKED
/// placed tile (the first in effect order, an overlay's, a Pattern
/// stroke's or an enabled bevel texture's), offset − anchor (the move its
/// tile follows); else, when the
/// record moved since it was made, its `reference`; else `None`.
pub fn record_reference(
    style: Option<&LayerStyle>,
    offset: (i32, i32),
    reference: (i32, i32),
) -> Option<Block> {
    let linked = style.and_then(|style| {
        style
            .effects
            .iter()
            .filter_map(placed_fill)
            .find(|fill| fill.link_with_layer)
    });
    let (x, y) = match linked {
        Some(p) => {
            let anchor = p.anchor.unwrap_or([offset.0, offset.1]);
            (
                f64::from(offset.0) - f64::from(anchor[0]),
                f64::from(offset.1) - f64::from(anchor[1]),
            )
        }
        None if reference != (0, 0) => (f64::from(reference.0), f64::from(reference.1)),
        None => return None,
    };
    let mut body = Vec::with_capacity(16);
    body.extend_from_slice(&x.to_be_bytes());
    body.extend_from_slice(&y.to_be_bytes());
    Some((*b"fxrp", body))
}

/// A record's `fxrp` body as (x, y); `None` unless it is two f64.
pub fn reference_of(body: &[u8]) -> Option<(f64, f64)> {
    let x = f64::from_be_bytes(body.get(0..8)?.try_into().ok()?);
    let y = f64::from_be_bytes(body.get(8..16)?.try_into().ok()?);
    Some((x, y))
}
