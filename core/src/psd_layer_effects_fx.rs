//! The per-effect half of the ONE `lfx2` codec: one reader and one writer for
//! each of Photoshop's nine effect `Objc` classes, plus the `Grdn` gradient,
//! the `ShpC` contour and the `RGBC` colour they nest. The framing, the
//! `masterFXSwitch`/`Scl ` envelope, the blend-id table, the blending ranges
//! and `iOpa` live in `psd_layer_effects`, whose module doc is the mapping
//! table; nothing else in the crate reads or writes one of these classes.
//!
//! Colours cross through [`FxColours`]: an RGB document's `RGBC` in its own
//! space — its doubles read beyond the byte grid as a slot's wide colour
//! (`linear`: `authored_color::wide_out`, kept only when it is not an
//! sRGB byte, so an sRGB file's integers add no key) and a slot's wide colour
//! written as the document's numbers (`wide_into`: the byte grid in an 8-bit
//! file, `Rgb16`'s fractional numbers in a 16-bit one) — or (#1) a CMYK document's `CMYC` ink {`Cyn ` `Mgnt` `Ylw ` `Blck`
//! doub 0…100} to and from the slot's `ink` — an `RGBC` in a CMYK file reads
//! as an sRGB hex with no ink, and a slot with no ink writes its hex as
//! `RGBC` (the CMYK export first gives every slot one,
//! `cmyk_style::with_all_inks`) — or (#1 phase 3a) a gray file's `Grsc`
//! {`Gry ` doub, Photoshop's K percent} to and from the slot's gray
//! (`gray_style::grsc_colour` / `grsc_k_percent`, the latter the Grayscale
//! export's, #1 phase 3b; an `RGBC` in a gray file reads as an sRGB hex,
//! which the gray open greys) — or (#1 Lab phase 3a) a Lab file's `LbCl`
//! {`Lmnc` L\*, `A   ` a\*, `B   ` b\*} read as the sRGB hex of that Lab
//! colour (`psd_import_lab::lbcl_srgb`), an `RGBC` there as an sRGB hex (a
//! Lab document's style colours are authored sRGB, `lab_style`), and (#1
//! Lab phase 3b) written as the `LbCl` of the slot's hex
//! (`psd_export_lab::srgb_lbcl`, the read inverted).
//!
//! Reading produces one style-JSON effect object per class
//! (`style`'s schema): every key the class carries is inserted, absent keys
//! are simply left out so the schema default applies, and every number is
//! handed over raw — `LayerStyle::from_value` clamps and quantizes it. Writing
//! emits every key Photoshop's dialog reads plus the fixed
//! written-only defaults (the glows' technique, offset), which the reader
//! ignores; a bevel's `bvlT` crosses both ways as `technique` (#2: read
//! only when it is a Chisel, so a Smooth `SfBL` adds no key); a glow's `Grad` and `ShdN` cross both ways as its `fill_type`
//! gradient, `gradient` stops and `jitter` (`style_glow_gradient`: a
//! `Grad` makes the glow a Gradient one, `ShdN` is read only when above 0,
//! and `Clr ` is written and read in either mode); a bevel's `useTexture` and texture keys cross both ways through
//! `psd_pattern_fill` (read in `psd_layer_effects`, beside the pattern
//! table); the shadows' and glows' `Nose` crosses both ways as `noise` (read
//! only when above 0, so a `Nose` 0 adds no key). The contour-family keys
//! (`TrnS`/`MpgS`, `AntA`, `Inpr`, `useShape`, `antialiasGloss`) cross both
//! ways through `psd_contour`.
//!
//! Every class and key is `blood/psd_layer_effects_fx.blood`'s, with the contours (`blood/psd_contour.blood`). What is Rust's is here: how
//! a colour crosses the document's profile, the style JSON made of what was read, and a style told for the writer.

use serde_json::{json, Map, Value};

use crate::authored_color::{hex_equivalent, wide_into, wide_out, AuthoredColors};
use crate::blend::BlendMode;
use crate::psd_descriptor::{Hear, Told};
use crate::psd_pattern_fill::{pattern_of, tell_fill};
use crate::psd_patterns::PatternTable;
use crate::style::{
    Contour, ContourPreset, Effect, GlobalLight, GlowFill, GradientFill, InnerShadow, OuterGlow,
    StrokeFill,
};
use crate::style_names::{blend_mode_name, color_hex, enum_name, CONTOUR_PRESETS};

/// How an effect's colours cross the file (module doc).
#[derive(Clone, Copy)]
pub(crate) enum FxColours<'a> {
    /// An RGB document: `RGBC` in the document's space, converted to and
    /// from the authored sRGB through the transform.
    Rgb(Option<&'a AuthoredColors>),
    /// A 16-bit RGB document: read as `Rgb`; a wide colour writes the
    /// document's fractional numbers.
    Rgb16(Option<&'a AuthoredColors>),
    /// A CMYK document: `CMYC` ink to and from the slot's ink (#1).
    Cmyk,
    /// A gray file: `Grsc` K percent read as the slot's gray through its
    /// Gray profile (#1 phase 3a).
    Gray(&'a crate::gray_document::GrayPolicy),
    /// A Lab file: `LbCl` read as the sRGB hex of its Lab colour, `RGBC` as
    /// an sRGB hex (#1 Lab phase 3a).
    Lab,
    /// A 32-bit float RGB document's WRITE: `RGBC` numbers are the
    /// document's linear light × 255
    /// (`style_float::FloatStyle::descriptor_numbers`), as Photoshop 26.10.0
    /// stores them at 32 bits. No reader constructs it: the 32-bit open reads
    /// through `Rgb` with the profile's linear twin, the same numbers.
    Float(&'a crate::style_float::FloatStyle),
}

impl FxColours<'_> {
    /// The mode's place in `psd_layer_effects_fx.ColourMode`.
    pub(crate) fn mode(self) -> u32 {
        match self {
            FxColours::Rgb(_) | FxColours::Rgb16(_) | FxColours::Float(_) => 0,
            FxColours::Cmyk => 1,
            FxColours::Gray(_) => 2,
            FxColours::Lab => 3,
        }
    }
}

// --------------------------------------------------------------- reading --

/// A read colour: its hex, from a `CMYC` its ink (percent / 100), and from
/// an RGB document's `RGBC` off the sRGB byte grid its wide colour.
type ReadColour = (String, Option<[f64; 4]>, Option<[f32; 3]>);

/// A colour as the file holds it (`psd_style_settings.Colour`).
pub(crate) enum FileColour {
    /// An `RGBC`'s nearest bytes, and its numbers in 0…1.
    Rgb([u8; 3], [f32; 3]),
    Ink([f64; 4]),
    Gray(f64),
    Lab([f64; 3]),
}

pub(crate) fn hear_colour(hear: &mut Hear) -> FileColour {
    match hear.word() {
        0 => FileColour::Rgb(
            std::array::from_fn(|_| hear.word() as u8),
            std::array::from_fn(|_| hear.number() as f32),
        ),
        1 => FileColour::Ink(std::array::from_fn(|_| hear.number())),
        2 => FileColour::Gray(hear.number()),
        _ => FileColour::Lab(std::array::from_fn(|_| hear.number())),
    }
}

/// One colour slot as `(#rrggbb, ink, wide colour)` (module doc): an RGB document's
/// `RGBC` converted from its space back to the sRGB every authored style
/// colour is stored in, with no ink; a CMYK document's `CMYC` as its ink
/// beside a placeholder hex the import canonicalises, or an
/// `RGBC` there as an sRGB hex with no ink.
fn colour(read: FileColour, colours: FxColours<'_>) -> ReadColour {
    let (mut rgb, numbers) = match read {
        FileColour::Rgb(rgb, numbers) => (rgb, numbers),
        FileColour::Ink(ink) => return ("#000000".to_string(), Some(ink), None),
        FileColour::Gray(k) => {
            let FxColours::Gray(policy) = colours else {
                unreachable!("only a gray file's reader answers a K percent")
            };
            let (rgb, linear) = crate::gray_style::grsc_colour(policy, k);
            return (color_hex(rgb), None, linear);
        }
        FileColour::Lab(lab) => {
            let rgb = crate::psd_import_lab::lbcl_srgb(lab);
            return (color_hex(rgb), None, None);
        }
    };
    // A CMYK file's `RGBC` stays an sRGB hex (its ink is authoritative), a gray file's (the open greys it) and a Lab file's too.
    let (FxColours::Rgb(colors) | FxColours::Rgb16(colors)) = colours else {
        return (color_hex(rgb), None, None);
    };
    let linear = wide_out(colors, numbers);
    if let Some(byte) = hex_equivalent(linear) {
        return (color_hex(byte), None, None);
    }
    if let Some(transform) = colors {
        rgb = transform.color(rgb);
    }
    (color_hex(rgb), None, Some(linear))
}

/// What a reader told of an object (`psd_style_settings.Settings`) as the style JSON's: its colours converted from the document's space,
/// its patterns out of the file's table.
pub(crate) fn hear_settings(
    hear: &mut Hear,
    colours: FxColours<'_>,
    patterns: &PatternTable,
) -> Map<String, Value> {
    let mut o = Map::new();
    for _ in 0..hear.word() {
        let key = hear.text();
        match hear.word() {
            // A colour slot is up to three keys: `color`, from a `CMYC` the ink
            // under its key, and a wide colour under its own (a gradient stop
            // carries none).
            6 => {
                let (ink_key, linear_key) = (hear.text(), hear.text());
                let (hex, ink, linear) = colour(hear_colour(hear), colours);
                o.insert(key, json!(hex));
                if let Some(ink) = ink {
                    o.insert(ink_key, json!(ink));
                }
                if let Some(linear) = linear.filter(|_| !linear_key.is_empty()) {
                    o.insert(linear_key, json!(linear.map(f64::from)));
                }
            }
            kind => {
                o.insert(key, hear_value(kind, hear, colours, patterns));
            }
        }
    }
    o
}

/// A value of `kind` that is no colour.
fn hear_value(
    kind: usize,
    hear: &mut Hear,
    colours: FxColours<'_>,
    patterns: &PatternTable,
) -> Value {
    match kind {
        0 => json!(hear.flag()),
        1 => json!(hear.number()),
        2 => json!(hear.word() as i64),
        3 => json!(hear.text()),
        4 => json!(blend_mode_name(hear_mode(hear))),
        5 => {
            let preset = ContourPreset::ALL[hear.word()];
            json!({ "preset": enum_name(&CONTOUR_PRESETS, preset) })
        }
        7 => {
            let place = hear.word();
            let (name, id) = (hear.text(), hear.text());
            pattern_of(patterns, place, name, &id)
        }
        8 => Value::Object(hear_settings(hear, colours, patterns)),
        _ => hear_list(hear, colours, patterns),
    }
}

/// A list's values.
fn hear_list(hear: &mut Hear, colours: FxColours<'_>, patterns: &PatternTable) -> Value {
    (0..hear.word())
        .map(|_| {
            let kind = hear.word();
            hear_value(kind, hear, colours, patterns)
        })
        .collect()
}

/// The effect list of a style (`psd_layer_effects.read_effect_list`).
pub(crate) fn hear_effects(
    hear: &mut Hear,
    colours: FxColours<'_>,
    patterns: &PatternTable,
) -> Value {
    let kind = hear.word();
    hear_value(kind, hear, colours, patterns)
}

pub(crate) fn hear_mode(hear: &mut Hear) -> BlendMode {
    BlendMode::from_c(hear.word() as i32).unwrap_or(BlendMode::Normal)
}

// --------------------------------------------------------------- writing --
// A style as `blood/psd_style_records.blood` hears it, in its order.

fn tell_single(told: &mut Told, v: f32) {
    told.number(f64::from(v));
}

fn tell_mode(told: &mut Told, mode: BlendMode) {
    told.words.push(mode.to_c() as u64);
}

/// One colour slot in the file's numbers (module doc): an RGB document's
/// in its own space — a wide colour as the document's numbers on the byte
/// grid (`Rgb`) or fractional (`Rgb16`) —; a CMYK document's
/// slot's ink, or the hex's bytes verbatim where
/// it has none; a gray file's K percent; a Lab file's L*, a*, b* of the hex; a
/// 32-bit float document's linear light (`Float`).
pub(crate) fn tell_paint(
    told: &mut Told,
    color: [u8; 3],
    ink: Option<[f32; 4]>,
    linear: Option<[f32; 3]>,
    colours: FxColours<'_>,
) {
    let (kind, numbers): (u64, Vec<f64>) = match (colours, ink) {
        (FxColours::Rgb(colors) | FxColours::Rgb16(colors), _) => match linear {
            Some(linear) => {
                let deep = matches!(colours, FxColours::Rgb16(_));
                (1, wide_into(colors, linear, deep).map(f64::from).to_vec())
            }
            None => {
                let color = colors.map_or(color, |transform| transform.color(color));
                (0, color.map(f64::from).to_vec())
            }
        },
        // A Lab document's `LbCl` (#1 Lab phase 3b): the authored sRGB hex
        // as its L*, a*, b* (`psd_export_lab::srgb_lbcl`, the exact inverse
        // of the read's `lbcl_srgb`). The wide `linear` slot is not written:
        // a Lab document's style colours are authored sRGB bytes.
        (FxColours::Lab, _) => (3, crate::psd_export_lab::srgb_lbcl(color).to_vec()),
        // A 32-bit document's numbers are its linear light × 255.
        (FxColours::Float(style), _) => {
            let unit = crate::style_render::unit_color(color);
            let numbers = style.descriptor_numbers(unit, linear);
            (1, numbers.map(f64::from).to_vec())
        }
        (FxColours::Cmyk, Some(ink)) => (2, ink.map(f64::from).to_vec()),
        (FxColours::Cmyk, None) => (0, color.map(f64::from).to_vec()),
        (FxColours::Gray(policy), _) => {
            let k = crate::gray_style::grsc_k_percent(policy, color, linear);
            (4, vec![k])
        }
    };
    told.words.push(kind);
    for number in numbers {
        told.number(number);
    }
}

fn tell_contour(told: &mut Told, contour: &Contour) {
    match contour {
        Contour::Preset(preset) => told.words.push(*preset as u64),
        Contour::Custom(curve) => {
            let points = curve.points();
            told.words
                .extend([ContourPreset::ALL.len() as u64, points.len() as u64]);
            for p in points {
                tell_single(told, p.x);
                tell_single(told, p.y);
                told.flag(p.corner);
            }
        }
    }
}

/// A gradient fill. `linear[i]` (a `GdFl` fill
/// layer's wide stops, `psd_gradient_fill`) is `fill.stops[i]`'s wide colour;
/// every effect passes `None`.
pub(crate) fn tell_gradient(
    told: &mut Told,
    fill: &GradientFill,
    colours: FxColours<'_>,
    linear: Option<&[[f32; 3]]>,
) {
    told.words.push(fill.stops.len() as u64);
    for (i, stop) in fill.stops.iter().enumerate() {
        tell_single(told, stop.position);
        let wide = linear.and_then(|linear| linear.get(i).copied());
        tell_paint(told, stop.color, stop.ink, wide, colours);
        tell_single(told, stop.opacity);
        tell_single(told, stop.midpoint);
        tell_single(told, stop.opacity_midpoint);
    }
    told.words.push(fill.style as u64);
    tell_single(told, fill.angle);
    tell_single(told, fill.scale);
    told.flag(fill.reverse);
    told.flag(fill.align_with_layer);
    told.flag(fill.dither);
    tell_single(told, fill.smoothness);
}

/// A drop or an inner shadow, which differ in a name and in what the drop shadow's `knocks_out` is.
fn tell_shadow(
    told: &mut Told,
    e: &InnerShadow,
    knocks_out: bool,
    light: Option<GlobalLight>,
    colours: FxColours<'_>,
) {
    told.flag(e.enabled);
    tell_mode(told, e.blend);
    tell_paint(told, e.color, e.ink, e.linear, colours);
    tell_single(told, e.opacity);
    told.flag(e.use_global_light);
    tell_single(told, light.map_or(e.angle, |light| e.resolved_angle(light)));
    tell_single(told, e.distance);
    tell_single(told, e.choke);
    tell_single(told, e.size);
    tell_contour(told, &e.contour);
    told.flag(e.anti_aliased);
    tell_single(told, e.noise);
    told.flag(knocks_out);
}

/// An outer or an inner glow, which differ in a name and in the inner glow's `source`.
fn tell_glow(told: &mut Told, e: &OuterGlow, source: u64, colours: FxColours<'_>) {
    told.flag(e.enabled);
    tell_mode(told, e.blend);
    tell_paint(told, e.color, e.ink, e.linear, colours);
    for v in [e.opacity, e.spread, e.size, e.noise, e.jitter] {
        tell_single(told, v);
    }
    let gradient = e.fill_type == GlowFill::Gradient;
    told.flag(gradient);
    if gradient {
        tell_gradient(told, &e.gradient, colours, None);
    }
    tell_contour(told, &e.contour);
    told.flag(e.anti_aliased);
    tell_single(told, e.range);
    told.words.push(source);
}

/// One effect: its kind's place, then what it holds.
/// `light` `Some` tells each `use_global_light` effect's angle and altitude
/// resolved under it (a PSD record); `None` the effect's own stored
/// values (an `.asl` preset, which carries no document light).
fn tell_effect(
    told: &mut Told,
    effect: &Effect,
    light: Option<GlobalLight>,
    colours: FxColours<'_>,
) {
    told.words.push(effect.kind() as u64);
    match effect {
        Effect::DropShadow(e) => {
            let shared = InnerShadow {
                enabled: e.enabled,
                blend: e.blend,
                color: e.color,
                ink: e.ink,
                linear: e.linear,
                opacity: e.opacity,
                angle: e.angle,
                use_global_light: e.use_global_light,
                distance: e.distance,
                choke: e.spread,
                size: e.size,
                contour: e.contour,
                anti_aliased: e.anti_aliased,
                noise: e.noise,
            };
            tell_shadow(told, &shared, e.layer_knocks_out, light, colours);
        }
        Effect::InnerShadow(e) => tell_shadow(told, e, false, light, colours),
        Effect::OuterGlow(e) => tell_glow(told, e, 0, colours),
        Effect::InnerGlow(e) => {
            let shared = OuterGlow {
                enabled: e.enabled,
                blend: e.blend,
                color: e.color,
                ink: e.ink,
                linear: e.linear,
                opacity: e.opacity,
                spread: e.choke,
                size: e.size,
                contour: e.contour,
                anti_aliased: e.anti_aliased,
                range: e.range,
                noise: e.noise,
                fill_type: e.fill_type,
                gradient: e.gradient.clone(),
                jitter: e.jitter,
            };
            tell_glow(told, &shared, e.source as u64, colours);
        }
        Effect::BevelEmboss(e) => {
            told.flag(e.enabled);
            tell_mode(told, e.highlight_blend);
            let highlight = (e.highlight_color, e.highlight_ink, e.highlight_linear);
            tell_paint(told, highlight.0, highlight.1, highlight.2, colours);
            tell_single(told, e.highlight_opacity);
            tell_mode(told, e.shadow_blend);
            tell_paint(told, e.shadow_color, e.shadow_ink, e.shadow_linear, colours);
            tell_single(told, e.shadow_opacity);
            told.words
                .extend([e.style as u64, e.direction as u64, e.technique as u64]);
            told.flag(e.use_global_light);
            tell_single(told, light.map_or(e.angle, |light| e.resolved_angle(light)));
            tell_single(
                told,
                light.map_or(e.altitude, |light| e.resolved_altitude(light)),
            );
            for v in [e.depth, e.size, e.soften] {
                tell_single(told, v);
            }
            tell_contour(told, &e.gloss_contour);
            told.flag(e.gloss_anti_aliased);
            told.flag(e.contour_enabled);
            tell_contour(told, &e.contour);
            told.flag(e.contour_anti_aliased);
            tell_single(told, e.contour_range);
            told.flag(e.texture_enabled);
            if e.texture_enabled {
                tell_fill(told, &e.texture.fill);
                tell_single(told, e.texture.depth);
                told.flag(e.texture.invert);
            }
        }
        Effect::Satin(e) => {
            told.flag(e.enabled);
            tell_mode(told, e.blend);
            tell_paint(told, e.color, e.ink, e.linear, colours);
            for v in [e.opacity, e.angle, e.distance, e.size] {
                tell_single(told, v);
            }
            told.flag(e.invert);
            told.flag(e.anti_aliased);
            tell_contour(told, &e.contour);
        }
        Effect::ColorOverlay(e) => {
            told.flag(e.enabled);
            tell_mode(told, e.blend);
            tell_single(told, e.opacity);
            told.words.push(StrokeFill::Color as u64);
            tell_paint(told, e.color, e.ink, e.linear, colours);
        }
        Effect::GradientOverlay(e) => {
            told.flag(e.enabled);
            tell_mode(told, e.blend);
            tell_single(told, e.opacity);
            told.words.push(StrokeFill::Gradient as u64);
            tell_gradient(told, &e.gradient, colours, None);
        }
        Effect::PatternOverlay(e) => {
            told.flag(e.enabled);
            tell_mode(told, e.blend);
            tell_single(told, e.opacity);
            told.words.push(StrokeFill::Pattern as u64);
            tell_fill(told, &e.fill);
        }
        Effect::Stroke(e) => {
            told.flag(e.enabled);
            told.words.push(e.position as u64);
            tell_mode(told, e.blend);
            tell_single(told, e.opacity);
            tell_single(told, e.size);
            told.words.push(e.fill_type as u64);
            match e.fill_type {
                StrokeFill::Color => tell_paint(told, e.color, e.ink, e.linear, colours),
                StrokeFill::Gradient => tell_gradient(told, &e.gradient, colours, None),
                StrokeFill::Pattern => tell_fill(told, &e.pattern_fill),
            }
        }
    }
}

/// A style's effects, in their order (`psd_style_records.hear_effects`).
pub(crate) fn tell_effects(
    told: &mut Told,
    effects: &[Effect],
    light: Option<GlobalLight>,
    colours: FxColours<'_>,
) {
    told.words.push(effects.len() as u64);
    for effect in effects {
        tell_effect(told, effect, light, colours);
    }
}
