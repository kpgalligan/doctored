//! The Photoshop STYLE LIBRARY writer (`.asl`): the Styles panel's
//! Export Styles… / Export Group… and MCP `export_style_presets`, through
//! `dr_asl_encode`. The layout is `asl`'s (its module doc), which reads every
//! file written here back: `u16` 2, `8BSL`, `u16` 3, the pattern section
//! (`psd_patterns::tail_blocks`' `Patt` body: every distinct pattern the
//! presets' pattern fills hold), the style count and each style record
//! (`u32` length, then the record). Records take Photoshop 26.10's own form
//! (its libraries `styles_a.asl` / `styles_b.asl`; Photoshop refused
//! the earlier form with "program error"): the record is zero-padded to a
//! multiple of 4 and its length counts that padding, so nothing is padded
//! outside a record.
//!
//! A record is the IDENTITY descriptor (`null`: `Nm  ` the name, `Idnt` the
//! 8-4-4-4-12 hex text, `psd_patterns::uuid_text`, of
//! `psd_patterns::fnv1a128` over the name and the canonical style JSON, so
//! the same preset always gets the same id) and the STYLE (`Styl`:
//! `documentMode`, an empty `documentMode` object; `Lefx`, `Scl ` and then
//! the effects: the items a PSD record's effects block frames,
//! `psd_layer_effects::effect_items`, less that body's `masterFXSwitch` and
//! `numModifyingFX`, which Photoshop's libraries do not hold, written with
//! each effect's OWN stored angle and altitude — a library carries no
//! document light — and colours as sRGB, `FxColours::Rgb(None)`: a wide
//! colour writes its sRGB numbers unquantized, which re-read as the same wide
//! colour inside sRGB's gamut and as its clamped byte outside it; then
//! `blendOptions` only when the preset carries a blending option (layer
//! blending, fill not 1, Blend Interior, a knockout or a non-identity Blend
//! If), and then always Photoshop's full form, S9 of `styles_b.asl`: `Opct`,
//! `Md  `, `fillOpacity`, `blendInterior`, `knockout` and `Blnd`, in that
//! order, with Normal, 100 %, false and `None` for the unset ones, and in
//! `Blnd` one entry per non-identity range, in canonical channel order,
//! `asl::BLND_CHANNELS` / `asl::BLND_RAMPS`, empty when there is none.
//! Photoshop 26.10 crashed on a `blendOptions` without `Opct`/`Md  `,
//! and its form has no "style options without layer blending", so a
//! preset with blending null but a style blending option re-reads with
//! blending Normal 100 %).
//!
//! A preset whose style does not canonicalize (`style_presets::preset_style`)
//! or that Photoshop's dialog cannot hold (`psd_layer_effects::bake_reason`),
//! or any of whose Blend If ranges reads a CMYK plate, is skipped and named
//! "<name>: <reason>". The output stays inside the reader's caps
//! (`asl::MAX_ASL_STYLES`, `asl::MAX_ASL_BYTES`).
//!
//! A record and the file around them are `blood/asl_write.blood`'s. Here are the presets' JSON and their canonical form.

use serde_json::{json, Value};

use crate::asl::MAX_ASL_STYLES;
use crate::blend::BlendMode;
use crate::blood;
use crate::blood_host::refusable;
use crate::psd_descriptor::{listed, Told};
use crate::psd_layer_effects::FxColours;
use crate::psd_layer_effects_fx::tell_effects;
use crate::psd_patterns::tail_blocks;
use crate::style::{blend_mode_from_name, LayerStyle, Strictness};
use crate::style_presets::preset_style;

/// One preset to write: its name, its style and, when it includes blending
/// options, the layer mode and opacity (0..=1).
pub(crate) struct AslPreset {
    pub name: String,
    pub style: LayerStyle,
    pub blending: Option<(BlendMode, f32)>,
}

/// The library holding every preset that can be written, and a sentence
/// naming each skipped one (module doc). `Err` when none is left or the file
/// would pass the reader's caps.
pub(crate) fn write(presets: &[AslPreset]) -> Result<(Vec<u8>, Vec<String>), String> {
    let mut skipped = Vec::new();
    let mut kept: Vec<LayerStyle> = Vec::new();
    // Every record, one after another, and where each ends.
    let (mut records, mut ends) = (Vec::new(), Vec::new());
    for preset in presets {
        match record(preset) {
            Ok((style, bytes)) => {
                kept.push(style);
                records.extend_from_slice(&bytes);
                ends.push(records.len());
            }
            Err(reason) => skipped.push(format!("{}: {reason}", preset.name)),
        }
    }
    if kept.is_empty() {
        return Err(if skipped.is_empty() {
            "there are no style presets to write".to_string()
        } else {
            format!(
                "no style preset can be written to a style library ({})",
                skipped.join("; ")
            )
        });
    }
    if kept.len() > MAX_ASL_STYLES {
        return Err(format!(
            "a style library holds at most {MAX_ASL_STYLES} styles, not {}",
            kept.len()
        ));
    }
    let patterns = tail_blocks(&kept, false);
    let section = patterns
        .first()
        .map_or(&[][..], |(_, body)| body.as_slice());
    let mut bytes = 0;
    refusable(|refusal| blood::asl_bytes(section.len(), &ends, &mut bytes, refusal))?;
    let mut out = vec![0; bytes];
    blood::asl_write(section, &records, &ends, &mut out);
    Ok((out, skipped))
}

/// One preset's canonical style and its record bytes (padded, module doc),
/// or why it is skipped. An effect keeps its OWN stored angle and altitude.
fn record(preset: &AslPreset) -> Result<(LayerStyle, Vec<u8>), String> {
    let json = preset.style.to_json();
    let style = preset_style(&json)?;
    let mut told = Told::default();
    told.piece(preset.name.as_bytes());
    told.piece(style.to_json().as_bytes());
    tell_effects(&mut told, &style.effects, None, FxColours::Rgb(None));
    told.number(f64::from(style.fill_opacity));
    told.flag(style.blend_interior_as_group);
    told.words.push(style.knockout as u64);
    // The ranges in canonical order (`BlendIf::from_ranges`), the identity
    // ones left out.
    let blend_if = style.blend_if.filter(|b| !b.is_identity());
    let ranges: Vec<_> = blend_if
        .iter()
        .flat_map(|b| b.ranges())
        .filter(|r| !r.is_identity())
        .collect();
    told.words.push(ranges.len() as u64);
    for range in ranges {
        told.words.push(range.channel as u64);
        let ramps = range.this_layer.into_iter().chain(range.underlying);
        told.words.extend(ramps.map(u64::from));
    }
    told.flag(preset.blending.is_some());
    if let Some((mode, opacity)) = preset.blending {
        told.words.push(mode.to_c() as u64);
        told.number(f64::from(opacity));
    }
    let lists =
        listed(|context, refusal| blood::asl_record(&told.bytes, &told.words, context, refusal))?;
    Ok((style, lists.bytes))
}

/// `dr_asl_encode`'s body: `[{"name", "style": object, "blending": {"mode",
/// "opacity"} | null}]` in, `{"asl": "<standard base64>", "skipped":
/// [sentence]}` out. A preset whose name is not a string, whose style does
/// not parse or whose blending does not read is skipped and named; `Err` on
/// JSON that is not such a list, more than [`MAX_ASL_STYLES`] presets, or
/// [`write`]'s refusals.
pub(crate) fn encode_json(json: &str) -> Result<String, String> {
    let value: Value = serde_json::from_str(json).map_err(|e| format!("not valid JSON: {e}"))?;
    let list = value
        .as_array()
        .ok_or("presets must be an array of {name, style, blending}")?;
    if list.len() > MAX_ASL_STYLES {
        return Err(format!(
            "a style library holds at most {MAX_ASL_STYLES} styles, not {}",
            list.len()
        ));
    }
    let mut presets = Vec::with_capacity(list.len());
    let mut skipped = Vec::new();
    for (i, entry) in list.iter().enumerate() {
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .map_or_else(|| format!("preset {}", i + 1), str::to_string);
        match preset(entry, &name) {
            Ok(preset) => presets.push(preset),
            Err(reason) => skipped.push(format!("{name}: {reason}")),
        }
    }
    let (bytes, written_skipped) = write(&presets).map_err(|reason| {
        if skipped.is_empty() {
            reason
        } else {
            format!("{reason}; {}", skipped.join("; "))
        }
    })?;
    skipped.extend(written_skipped);
    Ok(json!({
        "asl": crate::adjust_lut::base64_encode(&bytes),
        "skipped": skipped,
    })
    .to_string())
}

/// One input entry as a preset to write.
fn preset(entry: &Value, name: &str) -> Result<AslPreset, String> {
    let style = entry.get("style").ok_or("style is missing")?;
    let style = LayerStyle::from_value(style, Strictness::Strict)?;
    let blending = match entry.get("blending") {
        None | Some(Value::Null) => None,
        Some(b) => {
            let mode = b
                .get("mode")
                .and_then(Value::as_str)
                .and_then(blend_mode_from_name)
                .ok_or("blending.mode must be a blend mode name")?;
            let opacity = b
                .get("opacity")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .ok_or("blending.opacity must be a number")?;
            Some((mode, opacity.clamp(0.0, 1.0) as f32))
        }
    };
    Ok(AslPreset {
        name: name.to_string(),
        style,
        blending,
    })
}
