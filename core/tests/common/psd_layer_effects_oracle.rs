//! `core/src/psd_layer_effects.rs` as it was before Blood took it (`blood/psd_layer_effects.blood`): the parity tests' oracle.

use doctored_core::blood::probe_psd_styles as live;
use serde_json::{json, Map, Value};

use crate::psd_descriptor_oracle::{self as psd_descriptor, Descriptor, Item};
use crate::psd_layer_effects_fx_oracle as fx;
pub use crate::psd_layer_effects_fx_oracle::FxColours;
use doctored_core::blood::probe_psd::BlendMode;
use doctored_core::style::{
    is_stacked, BlendIf, BlendIfChannel, BlendIfRange, Effect, EffectKind, GlobalLight, Knockout,
    LayerStyle, FULL_RAMP, MAX_INSTANCES,
};

const SWITCHED_OFF: &str = "layer effects are switched off";
/// A `<kind>Multi` list past [`MAX_INSTANCES`] (module doc, `lmfx`).
const CAPPED: &str = "list holds more than 10 instances of one effect";
/// A `<kind>Multi` item that is not an effect object.
const NOT_AN_EFFECT: &str = "stacked effect list holds an item that is not an effect";

/// The `lmfx` list key of each repeating kind (module doc,
/// `stacked-effects-557/take1`).
const MULTI: [(EffectKind, &str); 5] = [
    (EffectKind::DropShadow, "dropShadowMulti"),
    (EffectKind::InnerShadow, "innerShadowMulti"),
    (EffectKind::Stroke, "frameFXMulti"),
    (EffectKind::ColorOverlay, "solidFillMulti"),
    (EffectKind::GradientOverlay, "gradientFillMulti"),
];

/// The kinds in the order Photoshop keys them in `lmfx` (module doc).
const LMFX_ORDER: [EffectKind; 10] = [
    EffectKind::DropShadow,
    EffectKind::InnerShadow,
    EffectKind::OuterGlow,
    EffectKind::ColorOverlay,
    EffectKind::GradientOverlay,
    EffectKind::PatternOverlay,
    EffectKind::Stroke,
    EffectKind::InnerGlow,
    EffectKind::BevelEmboss,
    EffectKind::Satin,
];

/// The `lmfx` list key of `kind`, `None` for a kind that holds one.
fn multi_key(kind: EffectKind) -> Option<&'static str> {
    MULTI.iter().find(|(k, _)| *k == kind).map(|(_, key)| *key)
}

/// THE ONE list-order map (module doc): Photoshop's `<kind>Multi` list is
/// top first, Doctored's instances bottom first, so either direction is a
/// reversal (`stacked-effects-557/take1`, TOPFIRST).
fn listed<T>(mut items: Vec<T>) -> Vec<T> {
    items.reverse();
    items
}
const STROKE_MINIMUM: &str = "stroke size is below Photoshop's 1 px minimum";
const SATIN_RANGE: &str = "satin distance is outside Photoshop's 1–250 px range";
const MASK: &str = "enabled mask has density or feather, which a PSD mask cannot store";

/// The four Blend If channels in blending-ranges slot order.
const CHANNEL_SLOTS: [(BlendIfChannel, &str); 4] = [
    (BlendIfChannel::Gray, "gray"),
    (BlendIfChannel::Red, "red"),
    (BlendIfChannel::Green, "green"),
    (BlendIfChannel::Blue, "blue"),
];

/// A CMYK file's five Blend If channels in slot order (module doc).
const CMYK_CHANNEL_SLOTS: [(BlendIfChannel, &str); 5] = [
    (BlendIfChannel::Gray, "gray"),
    (BlendIfChannel::Cyan, "cyan"),
    (BlendIfChannel::Magenta, "magenta"),
    (BlendIfChannel::Yellow, "yellow"),
    (BlendIfChannel::Black, "black"),
];

/// The slot table of a file's colour mode.
fn channel_slots(cmyk: bool) -> &'static [(BlendIfChannel, &'static str)] {
    if cmyk {
        &CMYK_CHANNEL_SLOTS
    } else {
        &CHANNEL_SLOTS
    }
}

/// One record's carried style, with what each construct contributed — the
/// import report names them and `FeatureMarkers::carry_style` clears exactly
/// those markers.
pub struct Carried {
    pub style: LayerStyle,
    pub effects: Vec<&'static str>,
    pub fill: bool,
    pub ranges: bool,
    /// The parsed style kept the record's `knko`.
    pub knockout: bool,
    /// The parsed style kept the record's `infx`.
    pub interior: bool,
}

pub enum StyleBody {
    /// No effects body, no nondefault fill opacity and no carried ranges —
    /// or the three together describe an identity style.
    Absent,
    Carried(Carried),
    /// `reason` reads after "whose" in the import report.
    Declined {
        reason: String,
    },
}

/// The three constructs of ONE layer record, as `psd_group_records` framed
/// them: `effects` the FIRST `lfx2` body, `stacked` the FIRST `lmfx` body.
pub struct RecordStyle<'a> {
    pub effects: Option<&'a [u8]>,
    pub fill: Option<&'a [u8]>,
    pub ranges: &'a [u8],
    pub stacked: Option<&'a [u8]>,
    /// The FIRST `knko` body, verbatim, and `None` on a closing divider.
    pub knockout: Option<&'a [u8]>,
    /// The FIRST `infx` body, verbatim, and `None` on a closing divider.
    pub interior: Option<&'a [u8]>,
    /// The FIRST `fxrp` body, verbatim (`psd_pattern_fill`).
    pub reference: Option<&'a [u8]>,
    /// The record rectangle's top left (x, y): a pattern anchor's base.
    pub top_left: (i32, i32),
    /// The file's pattern table (`psd_patterns`).
    pub patterns: &'a crate::psd_patterns_oracle::PatternTable,
}

/// What a `patternFill` needs beside its descriptor (`psd_pattern_fill::read`).
pub struct PatternContext<'a> {
    pub patterns: &'a crate::psd_patterns_oracle::PatternTable,
    pub reference: Option<(f64, f64)>,
    pub top_left: (i32, i32),
}

// -------------------------------------------------------------- decoding --

/// `effect` (read by `psd_layer_effects_fx::read`) with the pattern fill
/// its class nests, through the file's pattern table and the record's
/// `fxrp`: an `FrFX` whose `PntT` is `Ptrn` gains its `pattern_fill`
/// (`psd_pattern_fill::read_fill` with the stroke's link key `Lnkd`), and an
/// `ebbl` its `texture_enabled` and `texture`
/// (`psd_pattern_fill::read_texture`; `useTexture` true with no texture read
/// declines). Every other effect comes back as it is.
fn with_pattern_fill(
    effect: Value,
    key: &[u8; 4],
    object: &Descriptor,
    pattern: &PatternContext<'_>,
) -> Result<Value, String> {
    if key == b"ebbl" {
        let used = object.bool(b"useTexture")?.unwrap_or(false);
        let texture = crate::psd_pattern_fill_oracle::read_texture(
            object,
            pattern.patterns,
            pattern.reference,
            pattern.top_left,
        )?;
        if used && texture.is_none() {
            return Err(crate::psd_pattern_fill_oracle::TEXTURE_MISSING.to_string());
        }
        let Value::Object(mut o) = effect else {
            return Ok(effect);
        };
        if used {
            o.insert("texture_enabled".into(), Value::Bool(true));
        }
        if let Some(texture) = texture {
            o.insert("texture".into(), Value::Object(texture));
        }
        return Ok(Value::Object(o));
    }
    if key != b"FrFX" || object.enumeration(b"PntT")?.is_none_or(|id| id != b"Ptrn") {
        return Ok(effect);
    }
    let fill = crate::psd_pattern_fill_oracle::read_fill(
        object,
        b"Lnkd",
        pattern.patterns,
        pattern.reference,
        pattern.top_left,
        crate::psd_pattern_fill_oracle::STROKE_MISSING,
    )?;
    let Value::Object(mut o) = effect else {
        return Ok(effect);
    };
    o.insert("pattern_fill".into(), Value::Object(fill));
    Ok(Value::Object(o))
}

/// The `lfx2` body's descriptor, or `None` when the body is not one at all.
fn framed(body: &[u8]) -> Option<Descriptor> {
    let version = body.get(..4)?;
    if u32::from_be_bytes(version.try_into().ok()?) != 0 {
        return None;
    }
    let descriptor = psd_descriptor::read(&body[4..]).ok()?;
    (descriptor.class == b"null").then_some(descriptor)
}

/// The fill opacity an `iOpa` body carries, or `None` when it is not in
/// Photoshop's exact framing or is the 100 % default.
fn decode_fill(body: &[u8]) -> Option<f32> {
    if body.len() != 4 || body[1..] != [0, 0, 0] || body[0] == 255 {
        return None;
    }
    Some(f32::from(body[0]) / 255.0)
}

/// The knockout a `knko` body carries, or `None` when it is not in
/// Photoshop's exact framing or is the `none` default. Adobe specifies one
/// value byte followed by three padding bytes.
fn decode_knockout(body: &[u8]) -> Option<Knockout> {
    if body.len() != 4 || body[1..] != [0, 0, 0] {
        return None;
    }
    match body[0] {
        1 => Some(Knockout::Shallow),
        2 => Some(Knockout::Deep),
        _ => None,
    }
}

/// Whether an `infx` body carries "Blend Interior Effects as Group", or
/// `None` when it is not in Photoshop's exact framing or is the off default.
fn decode_interior(body: &[u8]) -> Option<bool> {
    (body.len() == 4 && body[1..] == [0, 0, 0] && body[0] == 1).then_some(true)
}

/// Every nondefault channel pair of a blending-ranges section as one
/// canonical Blend If, or `None` (no nondefault pair, a malformed length, or
/// a nondefault pair outside the mode's slot table); a CMYK file's slots are
/// its five (module doc).
fn decode_ranges(bytes: &[u8], cmyk: bool) -> Option<BlendIf> {
    if bytes.len() < 8 || !bytes.len().is_multiple_of(8) {
        return None;
    }
    let table = channel_slots(cmyk);
    let mut ranges = Vec::new();
    for (index, slot) in bytes.as_chunks::<8>().0.iter().enumerate() {
        if slot[..4] == FULL_RAMP && slot[4..] == FULL_RAMP {
            continue;
        }
        let (channel, _) = table.get(index)?;
        ranges.push(BlendIfRange {
            channel: *channel,
            this_layer: slot[..4].try_into().ok()?,
            underlying: slot[4..].try_into().ok()?,
        });
    }
    let (first, rest) = ranges.split_first()?;
    BlendIf::from_ranges(*first, rest).ok()
}

/// The channels named in an import report sentence: `"gray"`, `"gray and
/// red"`, `"gray, red and blue"` (the slot names, [`channel_name`]).
pub fn channel_list(channels: &[BlendIfChannel]) -> String {
    let names: Vec<&str> = channels.iter().map(|c| channel_name(*c)).collect();
    match names.split_last() {
        None => String::new(),
        Some((last, [])) => (*last).to_string(),
        Some((last, init)) => format!("{} and {last}", init.join(", ")),
    }
}

/// Photoshop's title of the effect a `fx::CLASSES` type (or
/// `pattern_overlay`) names, for a dropped-effect sentence.
pub fn effect_title(name: &str) -> &'static str {
    match name {
        "drop_shadow" => "Drop Shadow",
        "inner_shadow" => "Inner Shadow",
        "outer_glow" => "Outer Glow",
        "inner_glow" => "Inner Glow",
        "bevel_emboss" => "Bevel & Emboss",
        "satin" => "Satin",
        "color_overlay" => "Color Overlay",
        "gradient_overlay" => "Gradient Overlay",
        "stroke" => "Stroke",
        _ => "Pattern Overlay",
    }
}

/// The instances one `fx::CLASSES` kind contributes: its `<kind>Multi` list
/// when present (Photoshop's top-first order reversed, [`listed`]), else its
/// single key, else none. `dropped` Some reads leniently: an instance whose
/// read errs is skipped and named, and so is a list past [`MAX_INSTANCES`]
/// or an item that is not an effect object.
fn read_kind(
    d: &Descriptor,
    key: [u8; 4],
    name: &'static str,
    colors: FxColours<'_>,
    pattern: &PatternContext<'_>,
    dropped: &mut Option<&mut Vec<String>>,
) -> Result<Vec<Value>, String> {
    let mut keep = |read: Result<Value, String>| -> Result<Option<Value>, String> {
        match (read, dropped.as_deref_mut()) {
            (Ok(effect), _) => Ok(Some(effect)),
            (Err(reason), Some(dropped)) => {
                dropped.push(format!("{}: {reason}", effect_title(name)));
                Ok(None)
            }
            (Err(reason), None) => Err(reason),
        }
    };
    let multi = EffectKind::from_type_name(name).and_then(multi_key);
    let items = match multi.map(|k| d.list(k.as_bytes())).transpose() {
        Ok(items) => items.flatten(),
        Err(reason) => return Ok(keep(Err(reason))?.into_iter().collect()),
    };
    if let Some(items) = items {
        if items.len() > MAX_INSTANCES {
            return Ok(keep(Err(CAPPED.to_string()))?.into_iter().collect());
        }
        let mut read = Vec::with_capacity(items.len());
        for item in items {
            let effect = match item {
                Item::Object(object) => fx::read(&key, name, object, colors)
                    .and_then(|effect| with_pattern_fill(effect, &key, object, pattern)),
                _ => Err(NOT_AN_EFFECT.to_string()),
            };
            read.extend(keep(effect)?);
        }
        return Ok(listed(read));
    }
    let object = match d.object(&key) {
        Ok(Some(object)) => object,
        Ok(None) => return Ok(Vec::new()),
        Err(reason) => return Ok(keep(Err(reason))?.into_iter().collect()),
    };
    let effect = fx::read(&key, name, object, colors)
        .and_then(|effect| with_pattern_fill(effect, &key, object, pattern));
    Ok(keep(effect)?.into_iter().collect())
}

/// The effect objects of an effects descriptor `d` (an `lfx2`/`lmfx` body,
/// or an `.asl` style's `Lefx`, `asl`) as style JSON values in
/// `fx::CLASSES` order, then the single `patternFill`. `dropped` None is
/// strict (the PSD importer: the first error is the record's decline
/// reason); Some is lenient: an effect whose read errs is skipped and
/// pushed as "<Title>: <reason>" ([`effect_title`]).
pub fn read_effect_list(
    d: &Descriptor,
    colors: FxColours<'_>,
    pattern: &PatternContext<'_>,
    mut dropped: Option<&mut Vec<String>>,
) -> Result<Vec<Value>, String> {
    let mut list = Vec::new();
    for (key, name) in fx::CLASSES {
        list.extend(read_kind(d, key, name, colors, pattern, &mut dropped)?);
    }
    // Pattern Overlay: one single key in both bodies (`psd_pattern_fill`),
    // carried at every mode (a CMYK record converts its tile to ink at
    // composite time, `cmyk_style::effect_inks`).
    let overlay = d.object(b"patternFill").and_then(|object| {
        object
            .map(|object| {
                crate::psd_pattern_fill_oracle::read(
                    object,
                    pattern.patterns,
                    pattern.reference,
                    pattern.top_left,
                )
            })
            .transpose()
    });
    match (overlay, dropped) {
        (Ok(effect), _) => list.extend(effect),
        (Err(reason), Some(dropped)) => {
            dropped.push(format!("{}: {reason}", effect_title("pattern_overlay")))
        }
        (Err(reason), None) => return Err(reason),
    }
    Ok(list)
}

/// The whole record as one style JSON, parsed strictly. `Ok(None)` is an
/// identity result — nothing to carry.
fn build(
    effects: Option<&Descriptor>,
    fill: Option<f32>,
    ranges: Option<BlendIf>,
    keys: (Option<Knockout>, Option<bool>),
    colors: FxColours<'_>,
    pattern: &PatternContext<'_>,
) -> Result<Option<Carried>, String> {
    let (knockout, interior) = keys;
    let mut root = Map::new();
    root.insert("fill_opacity".into(), json!(fill.unwrap_or(1.0)));
    if let Some(knockout) = knockout {
        root.insert(
            "knockout".into(),
            json!(["none", "shallow", "deep"][knockout as usize].to_string()),
        );
    }
    if interior == Some(true) {
        root.insert("blend_interior_as_group".into(), json!(true));
    }
    if let Some(blend_if) = ranges {
        root.insert("blend_if".into(), live::blend_if_value(&blend_if));
    }
    if let Some(descriptor) = effects {
        if descriptor.bool(b"masterFXSwitch")? == Some(false) {
            return Err(SWITCHED_OFF.to_string());
        }
        let list = read_effect_list(descriptor, colors, pattern, None)?;
        root.insert("effects".into(), Value::Array(list));
    }
    let mut style = live::style_from(&Value::Object(root))?;
    if let Some(scale) = effects.map(|d| d.unit(b"Scl ")).transpose()?.flatten() {
        if scale.is_finite() && (scale - 100.0).abs() > f64::EPSILON {
            style = style.scaled(scale / 100.0);
        }
    }
    let style = style.normalized();
    if style.is_identity() {
        return Ok(None);
    }
    // One name a kind: stacked instances are adjacent after the sort.
    let mut names: Vec<&'static str> = style.effects.iter().map(|e| e.kind().type_name()).collect();
    names.dedup();
    Ok(Some(Carried {
        effects: names,
        fill: fill.is_some(),
        ranges: ranges.is_some() && style.blend_if.is_some(),
        knockout: knockout.is_some() && style.knockout != Knockout::None,
        interior: interior == Some(true) && style.blend_interior_as_group,
        style,
    }))
}

/// The record's three constructs as one Doctored style. `colors` is how an
/// effect colour crosses (`FxColours`: an RGB file's conversion back to the
/// sRGB every authored style colour is stored in, or a CMYK file's ink).
/// Never panics.
pub fn decode(record: RecordStyle<'_>, colors: FxColours<'_>) -> StyleBody {
    // The stacked `lmfx` when it frames, else the `lfx2` (module doc).
    let effects = record
        .stacked
        .and_then(framed)
        .or_else(|| record.effects.and_then(framed));
    let fill = record.fill.and_then(decode_fill);
    let ranges = decode_ranges(record.ranges, matches!(colors, FxColours::Cmyk));
    let knockout = record.knockout.and_then(decode_knockout);
    let interior = record.interior.and_then(decode_interior);
    if effects.is_none()
        && fill.is_none()
        && ranges.is_none()
        && knockout.is_none()
        && interior.is_none()
    {
        return StyleBody::Absent;
    }
    let pattern = PatternContext {
        patterns: record.patterns,
        reference: record
            .reference
            .and_then(crate::psd_pattern_fill_oracle::reference_of),
        top_left: record.top_left,
    };
    match build(
        effects.as_ref(),
        fill,
        ranges,
        (knockout, interior),
        colors,
        &pattern,
    ) {
        Ok(None) => StyleBody::Absent,
        Ok(Some(carried)) => StyleBody::Carried(carried),
        Err(reason) => StyleBody::Declined { reason },
    }
}

/// A layer comp's recorded style (`psd_comp_records::chain`): its `Lefx`
/// and fill percent through the same codec as a record's own, `Ok(None)`
/// for no style. A `Lefx` whose `masterFXSwitch` is off is no style (the
/// comp writer's form for one). A pattern overlay's pattern is looked up in
/// `patterns` with no reference point.
pub fn comp_style(
    effects: Option<&Descriptor>,
    fill_percent: f64,
    colors: FxColours<'_>,
    patterns: &crate::psd_patterns_oracle::PatternTable,
) -> Result<Option<LayerStyle>, String> {
    let effects = effects.filter(|d| d.bool(b"masterFXSwitch").ok().flatten() != Some(false));
    let fill = (fill_percent / 100.0) as f32;
    let fill = ((fill - 1.0).abs() > f32::EPSILON).then_some(fill);
    let pattern = PatternContext {
        patterns,
        reference: None,
        top_left: (0, 0),
    };
    Ok(build(effects, fill, None, (None, None), colors, &pattern)?.map(|carried| carried.style))
}

// -------------------------------------------------------------- encoding --

/// Why this style cannot be written as Photoshop layer effects at all, from
/// the STYLE alone — the settings Photoshop's own dialog has no room for.
/// `None` means [`encode`] succeeds.
pub fn bake_reason(style: &LayerStyle) -> Option<String> {
    for effect in style.effects.iter().filter(|e| e.enabled()) {
        match effect {
            Effect::Stroke(stroke) if stroke.size < 1.0 => return Some(STROKE_MINIMUM.to_string()),
            Effect::Satin(satin) if !(1.0..=250.0).contains(&satin.distance) => {
                return Some(SATIN_RANGE.to_string())
            }
            _ => {}
        }
    }
    None
}

/// Why an ENABLED mask cannot travel beside a preserved style: a PSD mask
/// stores neither density nor feather, and dropping them silently would
/// change the picture. `Some` puts the whole style in the bake, where the
/// mask is applied to the pixels instead.
pub fn mask_bake_reason(masked: bool, density: f32, feather: f32) -> Option<String> {
    (masked && (density != 1.0 || feather != 0.0)).then(|| MASK.to_string())
}

/// One additional layer block: its key and body.
pub type Block = ([u8; 4], Vec<u8>);

/// The effects block(s) a record writes for this style (module doc): the
/// `lfx2` an unstacked style always wrote (`lfxs` on a group record,
/// `section`), or a stacked style's `lmfx` alone, Photoshop's form — or the
/// [`bake_reason`] that refuses it. `light` resolves every
/// `use_global_light` angle; `colors` is how a colour crosses (`FxColours`).
pub fn effect_blocks(
    style: &LayerStyle,
    light: GlobalLight,
    colors: FxColours<'_>,
    section: bool,
) -> Result<Vec<Block>, String> {
    let items = effect_items(style, Some(light), colors)?;
    let key = if is_stacked(style) {
        *b"lmfx"
    } else if section {
        *b"lfxs"
    } else {
        *b"lfx2"
    };
    Ok(vec![(key, framed_body(items))])
}

/// The items [`effect_blocks`] frames — an unstacked style's `lfx2` items or
/// a stacked style's `lmfx` ones — or the [`bake_reason`] that refuses the
/// style. The `.asl` writer (`asl_write`) nests the same items as a preset's
/// `Lefx`. `light` is `fx::write`'s: `Some` resolves every
/// `use_global_light` angle, `None` keeps each effect's own.
pub fn effect_items(
    style: &LayerStyle,
    light: Option<GlobalLight>,
    colors: FxColours<'_>,
) -> Result<Vec<(Vec<u8>, Item)>, String> {
    if let Some(reason) = bake_reason(style) {
        return Err(reason);
    }
    if is_stacked(style) {
        return Ok(stacked_items(style, light, colors));
    }
    let mut items = header_items();
    for effect in &style.effects {
        items.push(fx::write(effect, light, colors));
    }
    Ok(items)
}

/// The `Scl ` and `masterFXSwitch` items both bodies open with.
fn header_items() -> Vec<(Vec<u8>, Item)> {
    vec![
        (b"Scl ".to_vec(), Item::Unit(*b"#Prc", 100.0)),
        (b"masterFXSwitch".to_vec(), Item::Bool(true)),
    ]
}

/// A stacked style's `lmfx` items (module doc): the kinds in Photoshop's key
/// order, each repeating kind a list of its instances top first.
fn stacked_items(
    style: &LayerStyle,
    light: Option<GlobalLight>,
    colors: FxColours<'_>,
) -> Vec<(Vec<u8>, Item)> {
    let mut items = header_items();
    for kind in LMFX_ORDER {
        let held: Vec<&Effect> = style.effects.iter().filter(|e| e.kind() == kind).collect();
        if held.is_empty() {
            continue;
        }
        match multi_key(kind) {
            Some(key) => {
                let list = held.iter().map(|e| fx::write(e, light, colors).1).collect();
                items.push((key.as_bytes().to_vec(), Item::List(listed(list))));
            }
            None => items.extend(held.iter().map(|e| fx::write(e, light, colors))),
        }
    }
    let enabled = style.effects.iter().filter(|e| e.enabled()).count();
    items.push((
        b"numModifyingFX".to_vec(),
        Item::Long(i32::try_from(enabled).unwrap_or(i32::MAX)),
    ));
    items
}

/// `u32 0` then the version-16 `null` descriptor of `items`, padded even.
fn framed_body(items: Vec<(Vec<u8>, Item)>) -> Vec<u8> {
    let mut out = 0u32.to_be_bytes().to_vec();
    out.extend_from_slice(&psd_descriptor::write(&Descriptor {
        class: b"null".to_vec(),
        items,
    }));
    // An additional layer block must have an even length; the reader ignores
    // the descriptor's tail.
    if !out.len().is_multiple_of(2) {
        out.push(0);
    }
    out
}

/// The bytes [`effect_blocks`] writes for this style, framing included (12
/// per block); 0 when it refuses.
pub fn effect_block_bytes(style: &LayerStyle, light: GlobalLight, colors: FxColours<'_>) -> u64 {
    // `lfxs` and `lfx2` frame the same body, so the count holds for both.
    effect_blocks(style, light, colors, false).map_or(0, |blocks| {
        blocks.iter().map(|(_, body)| 12 + body.len() as u64).sum()
    })
}

/// The record's 40-byte blending ranges: each range's two ramps in its
/// channel's slot, and the unrestricted default everywhere else.
pub fn encode_ranges(blend_if: &BlendIf) -> [u8; 40] {
    let mut out = [0u8; 40];
    out.copy_from_slice(&encode_ranges_for(blend_if, false));
    out
}

/// The blending ranges of an RGB (`cmyk` false: [`encode_ranges`]'s 40
/// bytes) or a CMYK file (its five pairs, also 40 bytes — take1's length,
/// module doc).
pub fn encode_ranges_for(blend_if: &BlendIf, cmyk: bool) -> Vec<u8> {
    let mut out = vec![0u8; 40];
    for slot in out.as_chunks_mut::<4>().0 {
        slot.copy_from_slice(&FULL_RAMP);
    }
    for range in blend_if.ranges() {
        let index = channel_slots(cmyk)
            .iter()
            .position(|(channel, _)| *channel == range.channel)
            .unwrap_or(0);
        out[index * 8..index * 8 + 4].copy_from_slice(&range.this_layer);
        out[index * 8 + 4..index * 8 + 8].copy_from_slice(&range.underlying);
    }
    out
}

/// The `iOpa` body for this fill opacity; `None` at the 100 % default, which
/// Photoshop writes no block for.
pub fn encode_fill(fill_opacity: f32) -> Option<[u8; 4]> {
    let byte = live::opacity_code(fill_opacity);
    (byte != 255).then_some([byte, 0, 0, 0])
}

/// The blend modes whose PIXEL records always carry `iOpa`, even at 255:
/// Photoshop reads a Color Burn, Color Dodge or Difference record WITHOUT one
/// as a pre-Fill "legacy" layer — its opacity reopens as Fill and its
/// semi-transparent pixels fade toward the mode's neutral (#2 take1: op60
/// written 153 / 255 read back 255 / 153; the same modes' Fill tiles, whose
/// records carried `iOpa`, read back as written).
pub const LEGACY_FILL_MODES: [BlendMode; 3] = [
    BlendMode::ColorBurn,
    BlendMode::ColorDodge,
    BlendMode::Difference,
];

/// The `iOpa` body a PIXEL record in `mode` writes for this fill opacity:
/// [`encode_fill`]'s, and `[255, 0, 0, 0]` at 100 % too for a mode in
/// [`LEGACY_FILL_MODES`]. A 255 body reopens as no style ([`decode_fill`]).
pub fn encode_fill_for(mode: BlendMode, fill_opacity: f32) -> Option<[u8; 4]> {
    let byte = live::opacity_code(fill_opacity);
    (byte != 255 || LEGACY_FILL_MODES.contains(&mode)).then_some([byte, 0, 0, 0])
}

/// The `infx` and `knko` blocks this style needs, in the order Photoshop
/// writes them. Empty at the two defaults, because Photoshop writes no block
/// for either one — which is what keeps a key-free document's bytes exactly
/// what the previous writer produced.
pub fn knockout_blocks(style: &LayerStyle) -> Vec<([u8; 4], Vec<u8>)> {
    let mut out = Vec::new();
    if style.blend_interior_as_group {
        out.push((*b"infx", vec![1, 0, 0, 0]));
    }
    let code = match style.knockout {
        Knockout::None => 0u8,
        Knockout::Shallow => 1,
        Knockout::Deep => 2,
    };
    if code != 0 {
        out.push((*b"knko", vec![code, 0, 0, 0]));
    }
    out
}

/// What the import and export reports CALL these two keys, worded once:
/// `knockout (shallow)` / `knockout (deep)`, `Blend interior effects as
/// group`, or the two joined by ` and `. `None` at both defaults.
pub fn knockout_clause(knockout: Knockout, interior: bool) -> Option<String> {
    let mut parts = Vec::new();
    match knockout {
        Knockout::None => {}
        Knockout::Shallow => parts.push("knockout (shallow)".to_string()),
        Knockout::Deep => parts.push("knockout (deep)".to_string()),
    }
    if interior {
        parts.push("Blend interior effects as group".to_string());
    }
    (!parts.is_empty()).then(|| parts.join(" and "))
}

/// The Photoshop records those two keys are written as, worded once:
/// `knko record`, `infx record` or `knko and infx records`.
pub fn knockout_keys(knockout: Knockout, interior: bool) -> String {
    match (knockout != Knockout::None, interior) {
        (true, true) => "knko and infx records".to_string(),
        (true, false) => "knko record".to_string(),
        _ => "infx record".to_string(),
    }
}

/// The name the import report gives a carried Blend If channel.
pub fn channel_name(channel: BlendIfChannel) -> &'static str {
    CHANNEL_SLOTS
        .iter()
        .chain(CMYK_CHANNEL_SLOTS.iter())
        .find(|(candidate, _)| *candidate == channel)
        .map_or("gray", |(_, name)| *name)
}
