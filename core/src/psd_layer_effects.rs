//! The ONE codec for Photoshop's layer-effects and blending-options
//! constructs: the `lfx2` and `lmfx` descriptor blocks, the `iOpa` fill-opacity block and
//! the layer record's blending ranges, in BOTH directions and at BOTH depths.
//! A record carrying them imports as one Doctored `LayerStyle`; a Doctored
//! style exports as the same three constructs, and is rasterized
//! (`psd_export_rasterize`) only for what Photoshop's own dialog or a PSD mask
//! cannot hold. Per-effect descriptor reading and writing lives in
//! `psd_layer_effects_fx`; `psd_descriptor` is the framing and owns no key.
//!
//! # `lfx2`
//!
//! Body: `u32 0` then a `psd_descriptor` version-16 structure of class
//! `null`. A leading word other than 0, a descriptor that does not read, or
//! another class is NOT a decline — it is simply not an effects body, and the
//! record keeps its unchanged presence-only marker sentence.
//!
//! | key | value | mapping (← import, → export) |
//! |---|---|---|
//! | `Scl ` | UntF `#Prc` | → 100; ← a value ≠ 100 applies `LayerStyle::scaled(v / 100)` |
//! | `masterFXSwitch` | bool | → true; ← false declines |
//! | `DrSh` `IrSh` `OrGl` `IrGl` `ebbl` `ChFX` `SoFi` `GrFl` `FrFX` | Objc, class = key | one effect each: drop shadow, inner shadow, outer glow, inner glow, bevel & emboss, satin, colour overlay, gradient overlay, stroke |
//!
//! Common effect keys: `enab` ←→ `enabled`; `present`/`showInDialog` → true;
//! `Md  ` enum `BlnM` (one id table in `PSD_BLEND_KEYS` order, read through
//! `psd::map_psd_blend(i + 1)`); `Clr ` Objc `RGBC` {`Rd  ` `Grn ` `Bl  `
//! doub 0…255} in the DOCUMENT's RGB — a style colour is authored sRGB, so
//! `→` converts with `AuthoredColors::color` and `←` with the reverse
//! (`authored_color`: the matrix transform, or the LUT pipeline on a LUT
//! profile that converts both ways), at both depths; `Opct` `#Prc` =
//! opacity × 100.
//!
//! Per effect: DrSh/IrSh `uglg`, `lagl` `#Ang` (→ the RESOLVED angle), `Dstn`
//! `#Pxl`, `Ckmt` `#Prc` spread/choke × 100, `blur` `#Pxl` size, DrSh
//! `layerConceals`. OrGl/IrGl `Ckmt`, `blur`, IrGl `glwS` enum `IGSr`
//! `SrcE`/`SrcC`; a `Grad` in either declines. ebbl `hglM hglC hglO sdwM sdwC
//! sdwO`, `bvlS` enum `BESl` `InrB OtrB Embs PlEb` (`strokeEmboss` declines),
//! `bvlD` enum `BESs` `In  ` up / `Out ` down, `uglg`, `lagl`, `Lald` `#Ang`
//! altitude, `srgR` `#Prc` depth × 100, `blur` size, `Sftn` `#Pxl`. ChFX
//! `Invr`, `lagl`, `Dstn`, `blur`. GrFl `Grad`, `Angl` `#Ang`, `Type` enum
//! `GrdT` `Lnr ` `Rdl ` `Angl` `Rflc` `Dmnd` (and the stroke's string id
//! `shapeburst`), `Rvrs`, `Algn`, `Scl ` `#Prc` scale × 100, `Dthr`
//! bool dither. FrFX `Styl` enum `FStl` `OutF InsF CtrF`, `PntT` enum `FrFl`
//! `SClr`/`GrFl`/`Ptrn`, `Sz  ` `#Pxl`, then `Clr `, the GrFl gradient keys,
//! or the pattern fill's items (`Ptrn`, `Angl`, `Scl `, `Lnkd`, `phase`; its
//! tile in `Patt`/`Pat2`, `psd_pattern_fill`; a pattern the file does not
//! carry declines).
//!
//! `Grad` = Objc `Grdn` {`Nm  ` "", `GrdF` enum `GrdF` `CstS` (else
//! declines), `Intr` doub Smoothness × 4096 (read as `smoothness` =
//! `Intr` / 4096 when present and not 4096; written from it, 4096 at the
//! default 100 %), `Clrs` VlLs of Objc `Clrt` {`Clr ` RGBC,
//! `Type` enum `Clry` `UsrS`, `Lctn` long round(position × 4096), `Mdpn` long
//! round(midpoint × 100) of the PREVIOUS stop}, `Trns` VlLs of Objc `TrnS`
//! {`Opct` `#Prc`, `Lctn`, `Mdpn` long round(opacity_midpoint × 100) of the
//! previous stop}, one per stop at the same `Lctn`; stop 0's `Mdpn` is 50
//! (Photoshop's segment `i` reads stop `i + 1`'s `Mdpn`, so in
//! position order our stop `i`'s `midpoint` / `opacity_midpoint` = stop
//! `i + 1`'s `Mdpn` / 100 when present and not 50; 50 at the default; a
//! PSD or `.asl` an earlier build wrote, which put stop `i`'s own there,
//! re-reads its midpoints one stop earlier)}. A transparency list whose count or locations
//! differ from `Clrs`, or a stop count outside 2…32, declines.
//!
//! Contours (`psd_contour`), carried both ways: DrSh, IrSh, OrGl and
//! IrGl `TrnS` Objc `ShpC` → `contour`, `AntA` → `anti_aliased`; OrGl and
//! IrGl `Inpr` `#Prc` → `range` (as written, enabled or not); ChFX `MpgS` →
//! `contour`, `AntA` → `anti_aliased`; ebbl `TrnS` → `gloss_contour`,
//! `antialiasGloss` → `gloss_anti_aliased`, `useShape` → `contour_enabled`
//! and, only when it is true, `MpgS` → `contour`, `AntA` →
//! `contour_anti_aliased`, `Inpr` → `contour_range`. `ShpC` = {`Nm  `, optional
//! `Crv ` VlLs of `CrPt` {`Hrzn`, `Vrtc`, optional `Cnty` (false = a
//! corner)}}: Linear writes {`Nm  ` "Linear", `Crv ` [CrPt {0, 0}, {255,
//! 255}]} as before, another preset its `$$$/Contours/Defaults/…` name, a
//! custom curve `Nm  ` "Custom" and its `Crv `. `AntA` is written as
//! `anti_aliased || contour is Linear`; an `AntA`/`antialiasGloss` is read
//! only beside a contour that is not Linear; ebbl writes `AntA`/`Inpr` only
//! when `useShape` is true.
//!
//! `Nose` ↔ `noise` on the shadows and glows (read only
//! when above 0). On `OrGl`/`IrGl` (`style_glow_gradient`): `Grad` ↔
//! `fill_type` gradient with the `gradient`'s stops (written only for a
//! Gradient glow; `Clr ` is written and read in either mode) and `ShdN` ↔
//! `jitter` (read only when above 0). `useTexture` ↔ `texture_enabled` and,
//! when it is on, the texture's `Ptrn`, `Scl `, `textureDepth`, `InvT`,
//! `Algn` and `phase` ↔ `texture` on `ebbl`
//! (`psd_pattern_fill`). `bvlT` ↔ `technique` on `ebbl` (#2): `SfBL` smooth
//! (read as no key), `PrBL` chisel_hard, `Slmt` chisel_soft. Written-only
//! defaults, IGNORED on read: `GlwT` enum `BETE` `SfBL`, `Ofst` Objc `Pnt `
//! {`Hrzn` 0, `Vrtc` 0}. Unit tags are ignored on read.
//!
//! Import builds the whole style as JSON and parses it with
//! `LayerStyle::from_value(_, Strictness::Strict)`, so numbers clamp and
//! quantize exactly as every other style does and a parse error IS the
//! decline reason. An `lrFX` beside an `lfx2` or `lmfx` is Photoshop's
//! legacy duplicate and does not block the carry. A GROUP record's
//! unstacked effects are `lfxs` in Photoshop's files (the `lfx2` body under
//! a section key: `blend-if-multichannel-558/take1`'s p1–p3, and on a Normal
//! group `convert-smart-object-158/take2`'s `BI_event.psd`), so import reads
//! the first `lfx2` or `lfxs` of a record and export writes `lfxs` on every
//! group record's unstacked style.
//!
//! # `lmfx`: stacked instances
//!
//! A style holding two or more instances of one kind (`style_instances`) is
//! Photoshop's `lmfx` block, and Photoshop writes it INSTEAD of `lfx2`
//! (`stacked-effects-557/take1`: every stacked case's record holds `lmfx`
//! and `lrFX`, no `lfx2`). Its body is the `lfx2` framing, `u32 0` then a
//! version-16 `null` descriptor, keyed in Photoshop's order: `Scl `,
//! `masterFXSwitch`, `dropShadowMulti`, `innerShadowMulti`, `OrGl`,
//! `solidFillMulti`, `gradientFillMulti`, `frameFXMulti`, `IrGl`, `ebbl`,
//! `ChFX`, `numModifyingFX` (long: the count of enabled effects). Each of the
//! five repeating kinds is a VlLs of the `lfx2` effect objects ([`MULTI`]),
//! the other four single objects. Photoshop's list holds the instances TOP
//! FIRST (take1: list[0] draws on top) and Doctored's array bottom first, so
//! [`listed`] is the ONE place either direction reverses. The writer omits a
//! kind the style does not hold (Photoshop writes a one-item list of a
//! disabled default there; the `lfx2` writer omits it too) and writes a
//! repeating kind it holds once as a one-item list, as Photoshop does. An
//! unstacked style writes exactly the `lfx2` it always did ([`effect_blocks`]).
//!
//! On read the effects come from the record's FIRST `lmfx` when it frames,
//! else from its `lfx2`; within the chosen descriptor a kind's `<kind>Multi`
//! list applies when present, else its single key. A list of more than ten
//! declines ([`CAPPED`]), as does an item that is not an effect object.
//!
//! # `iOpa` and the blending ranges
//!
//! `iOpa` = `[round(fill × 255), 0, 0, 0]`; it is carried back only in
//! exactly that framing, and 255 is the 100 % default, not a carry. A pixel
//! record in Color Burn, Color Dodge or Difference writes it at 255 too
//! ([`encode_fill_for`], #2): without it Photoshop reads the record as a
//! legacy layer.
//!
//! The record's blending ranges are 40 bytes: the pairs gray, red, green,
//! blue, alpha of `[lo0, lo1, hi0, hi1]` this layer then `[…]` underlying,
//! with every pair Doctored does not use at its unrestricted
//! `[0, 0, 255, 255]` default. They are carried back when the section's
//! length is at least 8 and a multiple of 8 and every nondefault slot is one
//! of 0…3 (gray, red, green, blue): each nondefault slot becomes one range of
//! a multichannel Blend If (a nondefault alpha slot 4 or any
//! later slot is not carried, as before).
//!
//! A CMYK file's (#1) are the same 40 bytes over the pairs gray, cyan,
//! magenta, yellow and black (Photoshop take1, `cmyk-styles-547/take1/psd`:
//! a Cyan This Layer `[0, 0, 60, 140]` is the second pair's first word, the
//! slider numbers as set), carried back from every nondefault slot of 0…4,
//! and written by [`encode_ranges_for`], each range in its own slot. An effect colour there is a
//! `CMYC` ink (`psd_layer_effects_fx::FxColours::Cmyk`).
//!
//! At 32 bits an effect colour's `RGBC` numbers are the document's LINEAR light
//! × 255 (`float-styles-473/take5`; `FxColours::Float` writes them through
//! `style_float::FloatStyle::descriptor_numbers`, and the 32-bit open reads them through the
//! profile's linear twin), never the encoded numbers an 8- or 16-bit file holds.
//!
//! # `knko` and `infx`
//!
//! Blending Options > Knockout and "Blend Interior Effects as Group" ride the
//! record's ONE style, on rasters and OPENING folder records at both depths.
//! `knko` = `[k, 0, 0, 0]` with k 0/1/2 = none/shallow/deep; `infx` =
//! `[0 | 1, 0, 0, 0]`. Any other framing — a different length, a nonzero pad
//! byte, an unrecognized k — is NOT carried and keeps the record's unchanged
//! presence-only marker sentence, exactly as `iOpa` does. `clbl` is
//! observation-only and is never interpreted. A CLOSING divider (`lsct` 3)
//! never carries either key, because its decoded style is attached to nothing.
//! A lone `infx` describes an identity style and stays `Absent`.
//!
//! They are WRITTEN only when non-default and only beside a style that is
//! written rather than baked, after `iOpa` and before `lclr`, `infx` first.
//!
//! `psd_layer_effects.rs` is the ONE codec for Photoshop's layer-effects and blending-options
//! constructs (`lfx2`, `iOpa` and the record's blending ranges), both directions and both depths,
//! (and `lmfx`'s `<kind>Multi` lists of stacked instances),
//! with `psd_layer_effects_fx.rs` holding the per-effect read/write for the nine `Objc` classes,
//! the `Grdn` gradient, the `ShpC` contour and the `RGBC` colour. A record's three constructs
//! decode into ONE `LayerStyle` built as style JSON and parsed with `LayerStyle::from_value(_,
//! Strict)`, attached to a raster or a folder at 8 bits and through `with_layer_style` at 16 (a
//! style the typed rules refuse (the padded-plane limit) is reported and dropped; the
//! file's 1037/1049 light becomes the document's own at both depths, so carried effects keep
//! `use_global_light`); `FeatureMarkers::carry_style` clears exactly the markers that were carried,
//! an identity result stays `Absent`, a body that is not an effects descriptor keeps its
//! presence-only marker sentence byte-for-byte, and an `lmfx` carries stacked instances in place
//! of the `lfx2`.
//!
//! Both directions are `blood/psd_layer_effects.blood`'s, over the descriptors there. Here a record's constructs become one style: the JSON
//! made of what was read, parsed as every style is, and a style is told for the writer (`psd_layer_effects_fx`).

use serde_json::{json, Map, Value};

use crate::blend::BlendMode;
use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::psd_descriptor::{listed, Descriptor, Hear, Item, Told};
use crate::psd_layer_effects_fx as fx;
pub(crate) use crate::psd_layer_effects_fx::FxColours;
use crate::style::{
    BlendIf, BlendIfChannel, BlendIfRange, Effect, GlobalLight, Knockout, LayerStyle, Strictness,
};
use crate::style_names::{enum_name, CHANNELS, KNOCKOUTS};

const MASK: &str = "enabled mask has density or feather, which a PSD mask cannot store";

/// One record's carried style, with what each construct contributed — the
/// import report names them and `FeatureMarkers::carry_style` clears exactly
/// those markers.
pub(crate) struct Carried {
    pub style: LayerStyle,
    pub effects: Vec<&'static str>,
    pub fill: bool,
    pub ranges: bool,
    /// The parsed style kept the record's `knko`.
    pub knockout: bool,
    /// The parsed style kept the record's `infx`.
    pub interior: bool,
}

pub(crate) enum StyleBody {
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
pub(crate) struct RecordStyle<'a> {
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
    pub patterns: &'a crate::psd_patterns::PatternTable,
}

// -------------------------------------------------------------- decoding --

/// The channels named in an import report sentence: `"gray"`, `"gray and
/// red"`, `"gray, red and blue"` (the slot names, [`channel_name`]).
pub(crate) fn channel_list(channels: &[BlendIfChannel]) -> String {
    let names: Vec<&str> = channels.iter().map(|c| channel_name(*c)).collect();
    match names.split_last() {
        None => String::new(),
        Some((last, [])) => (*last).to_string(),
        Some((last, init)) => format!("{} and {last}", init.join(", ")),
    }
}

/// Photoshop's title of the effect a style JSON effect type names, for a dropped-effect sentence.
pub(crate) fn effect_title(name: &str) -> &'static str {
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

/// A record's or a comp's effects as they were read (`psd_layer_effects.effects_told`): the style JSON's list, and the percentage
/// "Scale Effects" applies, or why its key does not read.
struct ReadEffects {
    list: Value,
    scale: Result<Option<f64>, String>,
}

/// What is told of an effects descriptor, or `None` of none.
fn hear_effects(
    hear: &mut Hear,
    colors: FxColours<'_>,
    patterns: &crate::psd_patterns::PatternTable,
) -> Option<ReadEffects> {
    if !hear.flag() {
        return None;
    }
    let list = fx::hear_effects(hear, colors, patterns);
    let scale = match hear.word() {
        0 => Ok(None),
        1 => Ok(Some(hear.number())),
        _ => Err(hear.text()),
    };
    Some(ReadEffects { list, scale })
}

/// The whole record as one style JSON, parsed strictly. `Ok(None)` is an
/// identity result — nothing to carry.
fn build(
    effects: Option<ReadEffects>,
    fill: Option<f32>,
    ranges: Option<BlendIf>,
    keys: (Option<Knockout>, Option<bool>),
) -> Result<Option<Carried>, String> {
    let (knockout, interior) = keys;
    let mut root = Map::new();
    root.insert("fill_opacity".into(), json!(fill.unwrap_or(1.0)));
    if let Some(knockout) = knockout {
        root.insert(
            "knockout".into(),
            json!(enum_name(&KNOCKOUTS, knockout).to_string()),
        );
    }
    if interior == Some(true) {
        root.insert("blend_interior_as_group".into(), json!(true));
    }
    if let Some(blend_if) = ranges {
        root.insert(
            "blend_if".into(),
            crate::style_json_write::blend_if_value(&blend_if),
        );
    }
    let mut factor = Ok(None);
    if let Some(ReadEffects { list, scale }) = effects {
        root.insert("effects".into(), list);
        factor = scale;
    }
    let mut style = LayerStyle::from_value(&Value::Object(root), Strictness::Strict)?;
    if let Some(scale) = factor? {
        style = style.scaled(scale / 100.0);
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

/// A Blend If channel by its place in [`BlendIfChannel`] (`style_model.BlendIfChannel`).
fn channel_from(code: usize) -> BlendIfChannel {
    CHANNELS[code].1
}

/// The record's ranges as one canonical Blend If, or `None` of none.
fn hear_ranges(hear: &mut Hear) -> Option<BlendIf> {
    let ranges: Vec<BlendIfRange> = (0..hear.word())
        .map(|_| BlendIfRange {
            channel: channel_from(hear.word()),
            this_layer: std::array::from_fn(|_| hear.word() as u8),
            underlying: std::array::from_fn(|_| hear.word() as u8),
        })
        .collect();
    let (first, rest) = ranges.split_first()?;
    BlendIf::from_ranges(*first, rest).ok()
}

/// The record's three constructs as one Doctored style. `colors` is how an
/// effect colour crosses (`FxColours`: an RGB file's conversion back to the
/// sRGB every authored style colour is stored in, or a CMYK file's ink).
/// Never panics.
pub(crate) fn decode(record: RecordStyle<'_>, colors: FxColours<'_>) -> StyleBody {
    let corner = [record.top_left.0, record.top_left.1];
    let read = listed(|context, refusal| {
        blood::style_decode(
            record.effects.unwrap_or_default(),
            record.stacked.unwrap_or_default(),
            record.fill.unwrap_or_default(),
            record.knockout.unwrap_or_default(),
            record.interior.unwrap_or_default(),
            record.ranges,
            colors.mode(),
            &record.patterns.names.bytes,
            &record.patterns.names.words,
            record.reference.unwrap_or_default(),
            &corner,
            context,
            refusal,
        )
    });
    let style = read.and_then(|lists| {
        let mut hear = Hear::new(&lists);
        if !hear.flag() {
            return Ok(None);
        }
        let fill = hear.flag().then(|| hear.number() as f32);
        let ranges = hear_ranges(&mut hear);
        let knockout = match hear.word() {
            1 => Some(Knockout::Shallow),
            2 => Some(Knockout::Deep),
            _ => None,
        };
        let interior = hear.flag().then_some(true);
        let effects = hear_effects(&mut hear, colors, record.patterns);
        build(effects, fill, ranges, (knockout, interior))
    });
    match style {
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
pub(crate) fn comp_style(
    effects: Option<&Descriptor>,
    fill_percent: f64,
    colors: FxColours<'_>,
    patterns: &crate::psd_patterns::PatternTable,
) -> Result<Option<LayerStyle>, String> {
    let mut told = Told::default();
    told.flag(effects.is_some());
    if let Some(effects) = effects {
        told.descriptor(effects);
    }
    let (mut opacity, mut filled) = (0.0, false);
    let lists = listed(|context, refusal| {
        blood::style_comp(
            &told.bytes,
            &told.words,
            fill_percent,
            colors.mode(),
            &patterns.names.bytes,
            &patterns.names.words,
            &mut opacity,
            &mut filled,
            context,
            refusal,
        )
    })?;
    let effects = hear_effects(&mut Hear::new(&lists), colors, patterns);
    let fill = filled.then_some(opacity);
    Ok(build(effects, fill, None, (None, None))?.map(|carried| carried.style))
}

// -------------------------------------------------------------- encoding --

/// Why this style cannot be written as Photoshop layer effects at all, from
/// the STYLE alone — the settings Photoshop's own dialog has no room for.
/// `None` means [`effect_blocks`] succeeds.
pub(crate) fn bake_reason(style: &LayerStyle) -> Option<String> {
    let (kinds, sizes): (Vec<u32>, Vec<f32>) = style
        .enabled_effects()
        .filter_map(|effect| match effect {
            Effect::Stroke(stroke) => Some((effect.kind() as u32, stroke.size)),
            Effect::Satin(satin) => Some((effect.kind() as u32, satin.distance)),
            _ => None,
        })
        .unzip();
    refusable(|refusal| blood::effects_bake(&kinds, &sizes, refusal)).err()
}

/// Why an ENABLED mask cannot travel beside a preserved style: a PSD mask
/// stores neither density nor feather, and dropping them silently would
/// change the picture. `Some` puts the whole style in the bake, where the
/// mask is applied to the pixels instead.
pub(crate) fn mask_bake_reason(masked: bool, density: f32, feather: f32) -> Option<String> {
    (masked && (density != 1.0 || feather != 0.0)).then(|| MASK.to_string())
}

/// One additional layer block: its key and body.
pub(crate) type Block = ([u8; 4], Vec<u8>);

/// The effects block(s) a record writes for this style (module doc): the
/// `lfx2` an unstacked style always wrote (`lfxs` on a group record,
/// `section`), or a stacked style's `lmfx` alone, Photoshop's form — or the
/// [`bake_reason`] that refuses it. `light` resolves every
/// `use_global_light` angle; `colors` is how a colour crosses (`FxColours`).
pub(crate) fn effect_blocks(
    style: &LayerStyle,
    light: GlobalLight,
    colors: FxColours<'_>,
    section: bool,
) -> Result<Vec<Block>, String> {
    let mut told = Told::default();
    fx::tell_effects(&mut told, &style.effects, Some(light), colors);
    let mut stacked = false;
    let lists = listed(|context, refusal| {
        blood::effect_block(&told.bytes, &told.words, &mut stacked, context, refusal)
    })?;
    let key = if stacked {
        *b"lmfx"
    } else if section {
        *b"lfxs"
    } else {
        *b"lfx2"
    };
    Ok(vec![(key, lists.bytes)])
}

/// The items [`effect_blocks`] frames — an unstacked style's `lfx2` items or
/// a stacked style's `lmfx` ones — or the [`bake_reason`] that refuses the
/// style: a layer comp's `Lefx` (`psd_comps`). `light` resolves every
/// `use_global_light` angle.
pub(crate) fn effect_items(
    style: &LayerStyle,
    light: GlobalLight,
    colors: FxColours<'_>,
) -> Result<Vec<(Vec<u8>, Item)>, String> {
    let mut told = Told::default();
    fx::tell_effects(&mut told, &style.effects, Some(light), colors);
    let lists =
        listed(|context, refusal| blood::effect_items(&told.bytes, &told.words, context, refusal))?;
    Ok(Hear::new(&lists).entries())
}

/// The bytes [`effect_blocks`] writes for this style, framing included (12
/// per block); 0 when it refuses.
pub(crate) fn effect_block_bytes(
    style: &LayerStyle,
    light: GlobalLight,
    colors: FxColours<'_>,
) -> u64 {
    // `lfxs` and `lfx2` frame the same body, so the count holds for both.
    effect_blocks(style, light, colors, false).map_or(0, |blocks| {
        blocks.iter().map(|(_, body)| 12 + body.len() as u64).sum()
    })
}

/// The record's 40-byte blending ranges: each range's two ramps in its
/// channel's slot, and the unrestricted default everywhere else.
pub(crate) fn encode_ranges(blend_if: &BlendIf) -> [u8; 40] {
    ranges_for(blend_if, false)
}

/// The blending ranges of an RGB (`cmyk` false: [`encode_ranges`]'s 40
/// bytes) or a CMYK file (its five pairs, also 40 bytes — take1's length,
/// module doc).
pub(crate) fn encode_ranges_for(blend_if: &BlendIf, cmyk: bool) -> Vec<u8> {
    ranges_for(blend_if, cmyk).to_vec()
}

fn ranges_for(blend_if: &BlendIf, cmyk: bool) -> [u8; 40] {
    let (channels, ramps): (Vec<u32>, Vec<[u8; 8]>) = blend_if
        .ranges()
        .map(|range| {
            let mut ramps = [0; 8];
            ramps[..4].copy_from_slice(&range.this_layer);
            ramps[4..].copy_from_slice(&range.underlying);
            (range.channel as u32, ramps)
        })
        .unzip();
    let mut out = [0u8; 40];
    blood::blend_ranges(&channels, &ramps, cmyk, &mut out);
    out
}

/// The `iOpa` body for this fill opacity; `None` at the 100 % default, which
/// Photoshop writes no block for.
pub(crate) fn encode_fill(fill_opacity: f32) -> Option<[u8; 4]> {
    fill_body(-1, fill_opacity)
}

/// The `iOpa` body a PIXEL record in `mode` writes for this fill opacity:
/// [`encode_fill`]'s, and `[255, 0, 0, 0]` at 100 % too for a mode whose records always carry one (Color Burn,
/// Color Dodge and Difference, `psd_layer_effects.is_legacy_fill`).
pub(crate) fn encode_fill_for(mode: BlendMode, fill_opacity: f32) -> Option<[u8; 4]> {
    fill_body(mode.to_c(), fill_opacity)
}

fn fill_body(mode: i32, fill_opacity: f32) -> Option<[u8; 4]> {
    let (mut byte, mut written) = (0, false);
    blood::fill_byte(fill_opacity, mode, &mut byte, &mut written);
    written.then_some([byte, 0, 0, 0])
}

/// The `infx` and `knko` blocks this style needs, in the order Photoshop
/// writes them. Empty at the two defaults, because Photoshop writes no block
/// for either one — which is what keeps a key-free document's bytes exactly
/// what the previous writer produced.
pub(crate) fn knockout_blocks(style: &LayerStyle) -> Vec<Block> {
    let knockout = style.knockout as u8;
    let written = Lists::bytes(|context| {
        blood::knockout_blocks(knockout, style.blend_interior_as_group, context)
    });
    let block = |block: &[u8; 8]| {
        let (key, body) = block.split_at(4);
        ([key[0], key[1], key[2], key[3]], body.to_vec())
    };
    written.as_chunks::<8>().0.iter().map(block).collect()
}

/// What the import and export reports CALL these two keys, worded once:
/// `knockout (shallow)` / `knockout (deep)`, `Blend interior effects as
/// group`, or the two joined by ` and `. `None` at both defaults.
pub(crate) fn knockout_clause(knockout: Knockout, interior: bool) -> Option<String> {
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
pub(crate) fn knockout_keys(knockout: Knockout, interior: bool) -> String {
    match (knockout != Knockout::None, interior) {
        (true, true) => "knko and infx records".to_string(),
        (true, false) => "knko record".to_string(),
        _ => "infx record".to_string(),
    }
}

/// The name the import report gives a carried Blend If channel.
pub(crate) fn channel_name(channel: BlendIfChannel) -> &'static str {
    enum_name(&CHANNELS, channel)
}
