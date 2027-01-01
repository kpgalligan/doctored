//! Photoshop STYLE LIBRARIES (`.asl`): the reader the Styles
//! panel's Import Styles… and MCP `import_style_presets` share (its writer,
//! Export Styles…, is `asl_write`). Framing only:
//! every descriptor goes through `psd_descriptor`, every effect object
//! through `psd_layer_effects::read_effect_list` (so an effect reads exactly
//! as it does in a PSD's `lfx2`), and the pattern section through
//! `psd_patterns::read_table`.
//!
//! # The layout (big-endian)
//!
//! `u16` 2, `8BSL`, `u16` 3, `u32` the pattern section's length and that
//! many bytes (the PSD `Patt` block's records, `psd_patterns`), then `u32`
//! the style count (at most [`MAX_ASL_STYLES`]) and per style `u32` its
//! length and that many bytes, padded to a multiple of 4 from the file's
//! start. The length may count that padding (Photoshop's form, and
//! `asl_write`'s: the record ends in 0–3 zero bytes and nothing
//! follows it) or not (the earlier writer's, the pad outside the record);
//! both read. A style record is two version-16 descriptors back to back: the
//! IDENTITY (`null`: `Nm  ` the name, `Idnt` its id) and the STYLE (`Styl`:
//! `documentMode`, `Lefx` the effects, `blendOptions` the blending), read
//! with `obj ` references (`psd_descriptor::read_with_references`): a Blend
//! If entry names its channel by one.
//!
//! # A style
//!
//! - `Lefx` is an `lfx2`/`lmfx` body's descriptor: its effects are read
//!   LENIENTLY (`read_effect_list` with a `dropped` list: an effect Doctored
//!   does not model, Stroke Emboss for one, is skipped and named "<Title>:
//!   <reason>"), colours as sRGB (`FxColours::Rgb(None)`: a style library
//!   carries no document), patterns from the file's own section, no
//!   reference point (`psd_pattern_fill`: a preset keeps no anchor anyway).
//!   `Scl ` other than 100 scales the style as the PSD importer does;
//!   `masterFXSwitch` false drops every effect, each named; a `Lefx` key no
//!   reader knows is named "Layer effects: <key>".
//! - `blendOptions`: `Md  ` and `Opct` are the style's BLENDING (the layer
//!   mode and opacity a preset that includes blending options sets);
//!   `fillOpacity`, `knockout` and `blendInterior` join the style; a key
//!   holding Photoshop's default (`blendClipped` true,
//!   `transparencyShapesLayer` true, `layerMaskAsGlobalMask` and
//!   `vectorMaskAsGlobalMask` false, `channelRestrictions` of three
//!   channels) is not a loss and is not named; every other key is named
//!   "Blending Options: <key>". `Blnd` is Blend If: a list of entries, each
//!   `Chnl` (a reference whose `Enmr` is `Gry `, `Rd  `, `Grn ` or `Bl  `,
//!   `BLND_CHANNELS`) and the two ramps as longs, `this_layer` =
//!   `[SrcB, Srcl, SrcW, Srcm]` and `underlying` = `[DstB, Dstl, DstW,
//!   Dstt]` (`BLND_RAMPS`, settled by a Photoshop-authored library;
//!   Photoshop writes only the restricted entries). Entries at the full ramp `[0, 0, 255, 255]` are skipped; EVERY
//!   other entry becomes one range of the style's `blend_if`, canonicalized
//!   by `BlendIf::from_ranges` (several restricted channels give `extra`).
//!   A channel named twice, another channel, or a ramp out of order is named
//!   "Blending Options: Blnd".
//! - The result is parsed strictly and canonicalized as every preset is
//!   (`style_presets::preset_style`); a style that parses to an identity is
//!   `None`, as is one that does not parse (its reason named "Style:
//!   <reason>"), and the host skips it.
//!
//! A file that is not this layout, or is truncated anywhere, is `Err` with a
//! lowercase sentence; nothing panics.
//!
//! The file, its descriptors and what is kept of each are `blood/asl.blood`'s, a style at a time. Here a style's JSON is made of what it
//! tells, parsed, and made a preset's.

use serde_json::{json, Value};

use crate::blend::BlendMode;
use crate::blood;
use crate::blood_host::refusable;
use crate::psd_descriptor::{listed, Hear};
use crate::psd_layer_effects::{effect_title, FxColours};
use crate::psd_layer_effects_fx::{hear_mode, hear_settings};
use crate::psd_patterns::{read_table, PatternTable};
use crate::style::{blend_mode_name, LayerStyle, Strictness};
use crate::style_presets::preset_style;

/// The largest file the reader accepts: the host refuses a bigger one
/// before reading it (`dr_asl_decode`). 64 MiB holds a thousand styles each
/// with a full-size custom pattern. `asl.MAX_ASL_BYTES` is the same.
pub(crate) const MAX_ASL_BYTES: usize = 64 << 20;

/// The most styles one library may declare. `asl.MAX_ASL_STYLES` is the same.
pub(crate) const MAX_ASL_STYLES: usize = 1000;

/// One style of a library.
pub(crate) struct AslStyle {
    pub name: String,
    /// `None` when nothing Doctored models is left (module doc).
    pub style: Option<LayerStyle>,
    /// The layer mode and opacity (0..=1) of a style saved with its blending
    /// options.
    pub blending: Option<(BlendMode, f32)>,
    pub dropped: Vec<String>,
}

/// The refusal for a file of `len` bytes past [`MAX_ASL_BYTES`].
pub(crate) fn too_large(len: usize) -> String {
    format!("style library is {len} bytes, over the 64 MiB limit")
}

/// Every style of the library `bytes` (module doc).
pub(crate) fn read(bytes: &[u8]) -> Result<Vec<AslStyle>, String> {
    let mut head = [0; 4];
    refusable(|refusal| blood::asl_open(bytes, &mut head, refusal))?;
    let [start, end, count, mut at] = head;
    let patterns = read_table(&bytes[start..end]);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        out.push(style_record(bytes, &mut at, &patterns)?);
    }
    Ok(out)
}

/// The style record at `at`, which goes on to the next: its name, what was left out, and, when its own descriptor reads, its blending
/// and the style its settings are.
fn style_record(bytes: &[u8], at: &mut usize, patterns: &PatternTable) -> Result<AslStyle, String> {
    let names = &patterns.names;
    let lists = listed(|context, refusal| {
        blood::asl_style(bytes, at, &names.bytes, &names.words, context, refusal)
    })?;
    let mut hear = Hear::new(&lists);
    let name = hear.text();
    let mut dropped: Vec<String> = (0..hear.word())
        .map(|_| match (hear.text(), hear.text()) {
            (kind, why) if kind.is_empty() => why,
            (kind, why) => format!("{}: {why}", effect_title(&kind)),
        })
        .collect();
    if !hear.flag() {
        return Ok(AslStyle {
            name,
            style: None,
            blending: None,
            dropped,
        });
    }
    let blending = hear
        .flag()
        .then(|| (hear_mode(&mut hear), hear.number() as f32));
    let root = hear_settings(&mut hear, FxColours::Rgb(None), patterns);
    let scale = hear.flag().then(|| hear.number());
    let parsed =
        LayerStyle::from_value(&Value::Object(root), Strictness::Strict).map(|style| match scale {
            Some(s) => style.scaled(s / 100.0),
            _ => style,
        });
    let style = match parsed.and_then(|style| preset_style(&style.to_json())) {
        Ok(style) => Some(style).filter(|s| !s.is_identity()),
        Err(reason) => {
            dropped.push(format!("Style: {reason}"));
            None
        }
    };
    Ok(AslStyle {
        name,
        style,
        blending,
        dropped,
    })
}

/// `{"styles": [{"name", "style": object | null, "blending": {"mode",
/// "opacity"} | null, "dropped": [sentence]}]}` (`dr_asl_decode`).
pub(crate) fn report_json(styles: &[AslStyle]) -> String {
    let list: Vec<Value> = styles
        .iter()
        .map(|s| {
            let style = s
                .style
                .as_ref()
                .and_then(|style| serde_json::from_str::<Value>(&style.to_json()).ok())
                .unwrap_or(Value::Null);
            let blending = s.blending.map_or(Value::Null, |(mode, opacity)| {
                json!({"mode": blend_mode_name(mode),
                       "opacity": crate::style_json_write::number(opacity)})
            });
            json!({"name": s.name, "style": style, "blending": blending, "dropped": s.dropped})
        })
        .collect();
    json!({ "styles": list }).to_string()
}
