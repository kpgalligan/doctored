//! The ONE codec for Photoshop's binary- and descriptor-body adjustment
//! records: a pixel-less `nvrt`/`thrs`/`post`/`levl`/`curv`/`blnc`/`hue2`/
//! `phfl`/`expA`/`vibA`/`blwh`/`mixr`/`brit`/`selc` record decodes to a
//! Doctored adjustment meta (`adjust.rs`'s byte-form schema), and a Doctored
//! `invert`/`threshold`/`posterize`/`levels`/`curves`/`color_balance`/
//! `hue_saturation`/`photo_filter`/`exposure`/`vibrance`/`black_and_white`/
//! `channel_mixer`/`bcs`/`selective_color` layer encodes back to that record.
//! Nothing else in the crate parses or writes one of these bodies —
//! `psd_adjustment_mixr.blood` is its private half for `mixr` and
//! `psd_adjustment_extra.blood` for `brit` (with its `CgEd` companion block,
//! `Encoded::companion`) and `selc`, both reached only from here, and
//! `adjustment_preset_file` (Photoshop's `.acv`/`.alv`/`.ahu`/`.eap`/`.blw`/
//! `.cha` preset files) is the one other caller of `decode`, handing it the
//! file's body as a record body — and nothing else inserts the typed
//! `evaluation` key:
//! `typed_description` is the only adapter from the byte-form meta to the
//! 16-bit document's form. `vibA` and `blwh` are descriptor bodies (`u32
//! version = 16` then a descriptor structure); `psd_descriptor` is their
//! framing and this module owns every class and key. `expA` is a BINARY body
//! per Adobe's table — the phase plan's "descriptor" label for it was an
//! error.
//!
//! Layouts follow Adobe's "Additional Layer Information" table
//! (https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/), big-endian,
//! `i16` signed. Import accepts a body whose framed length is at least the
//! listed size and ignores any tail; a shorter body is declined. Export writes
//! exactly the listed size — except `curv`, whose natural length
//! `7 + Σ(2 + 4·count)` is always odd, so it appends one zero pad byte (the
//! importer refuses odd block lengths) and `decode` ignores it as a tail;
//! `encode` pads any other odd body the same way.
//!
//! | key | body | mapping (import ←; export →) |
//! |---|---|---|
//! | nvrt | none | `invert` |
//! | thrs | u16 level, 2 pad (import also accepts len 2) | `level = L/255` ← ; `L = round(level*255).clamp(1,255)` → |
//! | post | u16 levels, 2 pad | `levels = N`; declined when N > 64 |
//! | blnc | 3×3 i16 shadows/midtones/highlights × (cyan_red, magenta_green, yellow_blue), u8 preserve_luminosity, 1 pad (20) | `v/100`, flag≠0 ← ; `round(v*100)`, the bool → |
//! | levl | u16 version=2; 29 × (u16 in_floor, in_ceil, out_floor, out_ceil, gamma×100) (292); measured against Photoshop 2025 (`tests/fixtures/psd_photoshop/adjustments_channels/`): record 0 is the composite and records 1, 2, 3 red, green, blue, and every body is 632 bytes — the 292 plus a 340-byte tail (`Lvls`, u16 version 3, u16 total record count 62, 33 more identity records, 2 pad) that import ignores; Photoshop applies a per-channel record BEFORE the composite one (out = composite(channel(v))), which is `adjust_levels`' order | records 0..=3 are each checked in order ("input ceiling does not exceed its floor", "gamma is outside 0.10…9.99"); record 0 → the master `black=floor/255, white=ceil/255, gamma=g/100`, plus `output_black=out_floor/255, output_white=out_ceil/255` when not (0, 255); records 1, 2, 3 → `r`, `g`, `b` objects of the same keys when not `[0,255,0,255,100]`; records 4..=28 and the `Lvls` tail are ignored ← ; record 0 from the master and records 1..=3 from `r`/`g`/`b` (identity when absent), each floor=`round(black*255).min(253)`, ceil=`round(white*255).clamp(floor+1,255)`, g=`round(gamma*100).clamp(10,999)`, output=`round(o*255).clamp(0,255)`; records 4..=28 identity → |
//! | curv | u8 is_map, u16 version (1\|4), u32 channel bitmask; per set bit ascending: u16 count, count × (u16 OUTPUT, u16 INPUT); Doctored's encoder then writes ONE zero pad byte. Measured against Photoshop 2025 (`adjustments_channels/`): a point curve is `is_map` 0, version 1, and its bitmask holds ONLY the channels given (composite + red is 3, no identity green/blue), followed DIRECTLY (no pad byte; zero padding only at the body's end) by a `Crv ` tail at version 4 naming the same curves by channel index; a `Mpng` (mapped) curve is `is_map` 1, version 1, bitmask 1 and 256 map bytes, then a `Crv ` tail at version 3; Photoshop applies a per-channel curve BEFORE the composite one | bit0→`rgb`, 1→`r`, 2→`g`, 3→`b`, points `[in,out]`; `is_map` 1 reads 256 bytes per set bit, ascending, into `rgb_map`/`r_map`/`g_map`/`b_map` (every set bit kept, identity or not); `is_map` ∉ {0,1} is declined ("map flag is not 0 or 1"); the `Crv ` tail is ignored ← ; point form: is_map 0, version 1, bit 0 always present (identity when `rgb` absent); map form (any `*_map` key, `curve_map_body`): is_map 1, version 1, bits `1` plus each present `r_map`/`g_map`/`b_map`, 256 bytes per set bit (identity when `rgb_map` absent), then the tail as Photoshop writes it — `Crv `, u16 3, u32 set-bit count, per set bit u16 bit index + the same 256 bytes — and the generic pad (532 bytes composite-only, byte-identical to Photoshop's) → |
//! | hue2 | u16 version=2, u8 colorize, 1 pad, 3×i16 colorization (hue,sat,light), 3×i16 master, 6 × (4×i16 range a,b,c,d; 3×i16 hue,sat,light) (100) | master `hue=h, saturation=s/100, lightness=l/100`; `colorize=flag≠0`, `colorize_hue=h mod 360`; band i: `inner=arc(b,c)/2`, `center=(b+inner) mod 360`, `falloff=(arc(a,b)+arc(c,d))/2` ← ; a=c0−inner−falloff, b=c0−inner, c=c0+inner, d=c0+inner+falloff, each `round() mod 360` → |
//! | phfl | u16 version; v2: u16 colour_space + 4×u16 components; v3: 3×u32 XYZ; then u32 density, u8 preserve_luminosity, 3 pad (v2 20, v3 22) | v2 space 0: `color="#rrggbb"` from `round(c/257)`; v2 space 7 (Lab, the space Photoshop 2025 actually writes): components `[L, a, b]` as **i16** hundredths → `lab::lab_to_srgb8` (declines if the built-in sRGB profile has no model) → `to_document`; both then `density=d/100`, flag≠0 ← ; v2, space 0, `c*257`, `round(density*100).clamp(1,100)`, the bool → |
//! | expA | u16 version=1, f32 exposure, f32 offset, f32 gamma, 2 pad (16; import accepts 14) | `exposure=e, offset=o, gamma=g` PLUS `evaluation="document_v2"`, so the layer evaluates through the document profile at both depths ← ; version 1, the three as f32 (defaults 0, 0, 1), `evaluation` ignored → |
//! | vibA | u32 version=16, descriptor class `null`: `vibrance` long, `Strt` long (58) | `vibrance=v/100`, `saturation=Strt/100`; a missing key omits the param (schema default) ← ; `round(v*100)`, `round(s*100)` → |
//! | mixr | u16 version=1, u16 monochrome, 4 × (5 × i16 percent: R, G, B, K, constant) (44); measured against Photoshop-written files, see `psd_adjustment_mixr.blood` | off: records 0–2 → `red`/`green`/`blue` `{r, g, b, constant}` = `v/100`; on: record 0 → `gray`; declined for version ≠ 1, a CMYK body (nonzero K source or record 3) or a read field outside −200…200 ← ; version 1, the visible rows as `round(v*100)`, K and every unwritten record 0; a hidden row that differs from its default is an export loss (`Encoded::unwritten`) → |
//! | brit | 8 bytes, with the values in the record's `CgEd` descriptor; layout and mapping in `psd_adjustment_extra.blood` | `bcs` with `saturation` 0; a `bcs` layer with saturation has no record and is baked by the export |
//! | selc | Adobe's 84-byte selective-colour table; layout and mapping in `psd_adjustment_extra.blood` | `selective_color` |
//! | blwh | u32 version=16, descriptor class `null`: `Rd  ` `Yllw` `Grn ` `Cyn ` `Bl  ` `Mgnt` long; `useTint` bool; `tintColor` Objc class `RGBC` {`Rd  `, `Grn `, `Bl  ` doub 0…255}; `bwPresetKind` long; `blackAndWhitePresetFileName` TEXT (294) | weights `/100` as `reds`…`magentas`, `tint=useTint`, `tint_color` from the rounded RGBC doubles; a `tintColor` that is not an `RGBC` object of three finite doubles is declined; preset kind and file name ignored ← ; `round(w*100)`, the bool, RGBC doubles from `tint_color`, preset kind 1, name "" → |
//!
//! A CMYK document (#1 phase 3 and the styles batch) reads and writes twelve
//! kinds through [`decode_cmyk`] / [`encode_cmyk`], its description the
//! `cmyk_adjust` schema with the typed `evaluation` key (`cmyk_adjust_layer`):
//!
//! | key | CMYK body | mapping (import ←; export →) |
//! |---|---|---|
//! | levl | the RGB layout; records 0–4 = composite, C, M, Y, K in the stored `L = 1 − ink` domain | record 0 → the top-level stage, records 1–4 → `c`/`m`/`y`/`k` when not the identity, each through `levels_stage` ← ; `levels_record` per stage, records 5–28 identity → (`psd_adjustment_cmyk.blood`) |
//! | curv | the RGB point layout; bits 0–4 = composite, C, M, Y, K, points in `L` | each point reflected `(255 − in, 255 − out)` onto ink as `cmyk`/`c`/`m`/`y`/`k`, a two-point identity omitted; a mapped curve declines ← ; the reflection back, the composite bit always → (`psd_adjustment_cmyk.blood`) |
//! | hue2 | the RGB body | the RGB arm both ways |
//! | nvrt, thrs, post, blnc, selc | the RGB bodies | the RGB arms both ways: `invert`, `threshold` `level`, `posterize` `levels`, `color_balance`, `selective_color` (the CMYK schema is the RGB one) |
//! | brit + CgEd | the RGB pair | `bcs` without `saturation` (a plate has none) ← ; the RGB pair → |
//! | phfl | the RGB layout | `photo_filter` `ink`: space 2 CMYK exactly, space 0/7 through `to_ink` ← ; version 2 space 2 → (`psd_adjustment_cmyk.blood`) |
//! | mixr | the 44-byte body | records 0–3 the Cyan…Black outputs `{c, m, y, k, constant}`, Monochrome's Gray in record 0 (`psd_adjustment_mixr.blood`) |
//! | grdm | Adobe's gradient settings | `gradient_map` stops `{position, ink, opacity}`, reverse, dither (`psd_adjustment_grdm.blood`) |
//!
//! Every other kind (Exposure, Vibrance, Black & White, which a CMYK
//! document refuses) declines on a CMYK document with [`CMYK_KIND`], and a decoded
//! body that `cmyk_adjust` refuses declines as out of range.
//!
//! `to_document` is the sRGB→DOCUMENT conversion `psd_import::parse` builds
//! from the file's own profile (`None` for an sRGB file and for a profile this
//! crate cannot model). Only the `phfl` Lab arm reads it, for the same reason
//! `style_composite` converts an authored style colour: the decoded colour is
//! authored sRGB and the layer will be evaluated in the document's space.
//!
//! A present descriptor key of the wrong type is declined with the key named;
//! any other descriptor decline reason comes from `psd_descriptor::read`.
//! After the per-kind checks, every `Carried` meta has passed
//! `Adjustment::from_meta`; a body inside its layout whose values Doctored's
//! schema rejects is declined with one fixed reason.
//!
//! `psd_adjustment.rs` is the ONE codec for Photoshop's binary- and descriptor-body adjustment
//! records (`nvrt`/`thrs`/`post`/`levl`/`curv`/`blnc`/`hue2`/`phfl`/`expA`/`vibA`/`blwh`/`mixr`;
//! `KINDS` adds `brit` and `selc` to those twelve, fourteen entries, and `blood/psd_adjustment_mixr.blood` is its private half for the 44-byte
//! Channel Mixer body, whose layout —
//! records 0–2 Red/Green/Blue, Monochrome's Gray in record 0 — was measured against
//! Photoshop-written files in `tests/fixtures/psd_photoshop/channel_mixer/`; a CMYK body or a field
//! outside −200…200 declines, and a hidden row not at its default is an export loss through
//! `Encoded::unwritten`): a pixel-less record of one of those keys decodes to a byte-form
//! `adjust.rs` meta and imports as a carried adjustment layer on both depths
//! (`GroupRecords::carried`, `typed_description` adds the typed `evaluation` key; an `expA` import
//! authors `document_v2` so it evaluates identically at both depths), a malformed or unsupported
//! body is declined and omitted with its reason, and the twelve matching Doctored ops encode back
//! to those records on export (any odd body is padded to an even length inside the codec).
//!
//! Both directions are `blood/psd_adjustment.blood`'s, with `mixr` in `blood/psd_adjustment_mixr.blood`, `brit` and `selc` in
//! `psd_adjustment_extra.blood`, a CMYK document's own in `psd_adjustment_cmyk.blood` and `grdm` in `psd_adjustment_grdm.blood`. The
//! params to write are read where they lie here, and those read cross flat (`json_value`). Here are the kinds' names, the meta's text,
//! the parsers that have the last word on a value, and a `phfl` colour through a document's profile.

use std::sync::OnceLock;

use serde_json::{json, Map, Value};

use crate::adjust::Adjustment;
use crate::authored_color::AuthoredColors;
use crate::blood;
use crate::blood_host::Lists;
use crate::json_value::{self, Authored, Held};
use crate::psd_descriptor::listed;
use crate::style_json::q4_f64;
use crate::style_names::color_hex;

/// The fourteen kinds: file key, report name, Doctored op.
const KINDS: [([u8; 4], &str, &str); 14] = [
    (*b"nvrt", "Invert", "invert"),
    (*b"thrs", "Threshold", "threshold"),
    (*b"post", "Posterize", "posterize"),
    (*b"levl", "Levels", "levels"),
    (*b"curv", "Curves", "curves"),
    (*b"blnc", "Color Balance", "color_balance"),
    (*b"hue2", "Hue/Saturation", "hue_saturation"),
    (*b"phfl", "Photo Filter", "photo_filter"),
    (*b"expA", "Exposure", "exposure"),
    (*b"vibA", "Vibrance", "vibrance"),
    (*b"blwh", "Black & White", "black_and_white"),
    (*b"mixr", "Channel Mixer", "channel_mixer"),
    (*b"brit", "Brightness/Contrast", "bcs"),
    (*b"selc", "Selective Color", "selective_color"),
];

const OUT_OF_RANGE: &str = "parameters fall outside Doctored's ranges";

/// A decoded record: the file key, its report name and the byte-form meta
/// (`{"type":"adjust","op":..,"params":{..}}`), which parses.
pub(crate) struct Carried {
    pub key: [u8; 4],
    pub kind: &'static str,
    pub meta: String,
}

impl Carried {
    /// The Doctored op the meta carries.
    pub fn op(&self) -> &'static str {
        if self.key == GRADIENT_MAP.0 {
            return GRADIENT_MAP.2;
        }
        KINDS
            .iter()
            .find(|(key, _, _)| *key == self.key)
            .map_or("", |(_, _, op)| op)
    }
}

pub(crate) enum AdjustmentBody {
    /// The key is not one of the fourteen.
    Absent,
    Carried(Carried),
    /// One of the fourteen whose body cannot be carried; `reason` reads after
    /// "whose" in the import report.
    Declined {
        key: [u8; 4],
        kind: &'static str,
        reason: String,
    },
}

/// One encoded record: the file key, its report name and an even-length body.
/// `unwritten` is the clause for layer state the record cannot hold — today
/// only a Channel Mixer's hidden row (`psd_adjustment_mixr.hidden_row_loss`)
/// — which the export preflight reports as a loss.
pub(crate) struct Encoded {
    pub key: [u8; 4],
    pub kind: &'static str,
    pub body: Vec<u8>,
    pub unwritten: Option<&'static str>,
    /// A second block the record needs directly after this one — today only
    /// Brightness/Contrast's `CgEd` descriptor (`psd_adjustment_extra.blood`).
    pub companion: Option<([u8; 4], Vec<u8>)>,
}

/// The meta with the typed root key the 16-bit document requires.
pub(crate) fn typed_description(meta: &str) -> String {
    let mut value: Value = serde_json::from_str(meta).unwrap_or(Value::Null);
    if let Some(root) = value.as_object_mut() {
        root.insert("evaluation".into(), Value::String("precision_v1".into()));
    }
    value.to_string()
}

/// The `op` of an adjustment meta, or `None` when it is not one.
pub(crate) fn op(meta: &str) -> Option<String> {
    let value: Value = serde_json::from_str(meta).ok()?;
    let root = value.as_object()?;
    if root.get("type")?.as_str()? != "adjust" {
        return None;
    }
    Some(root.get("op")?.as_str()?.to_string())
}

// -------------------------------------------------------------- decoding --

/// An identity `levl` record: `(in_floor, in_ceil, out_floor, out_ceil,
/// gamma×100)`.
pub(crate) const LEVELS_IDENTITY: [u16; 5] = [0, 255, 0, 255, 100];

/// One `levl` record as a stage's canonical keys: the input points and gamma
/// always, the output pair only when it is not the full range.
pub(crate) fn levels_stage(record: [u16; 5]) -> Map<String, Value> {
    // A stage holds no colour, and taking lists refuses nothing.
    Lists::taken(|context| blood::psd_levels_stage(&record, context))
        .and_then(|(_, lists)| json_value::hear(&lists, &|_| Ok(Value::Null)))
        .unwrap_or_default()
}

/// The params of one record's `body`, or why it is declined. `cmyk` is whether the document is a CMYK one, `companion` a `brit`'s
/// `CgEd`, and `authored` the document's form of a `phfl` colour the file holds in another space.
fn decode_params(
    key: [u8; 4],
    body: &[u8],
    companion: Option<&[u8]>,
    cmyk: bool,
    authored: &Authored,
) -> Result<Map<String, Value>, String> {
    let rows = (key == *b"phfl").then(crate::lab::srgb_rows).flatten();
    let rows: &[[f64; 3]] = rows.as_ref().map_or(&[], |rows| rows);
    let form = u32::from(cmyk) | u32::from(companion.is_some()) << 1;
    let companion = companion.unwrap_or_default();
    let lists = listed(|context, refusal| {
        blood::psd_adjustment_decode(&key, body, companion, form, rows, context, refusal)
    })?;
    json_value::hear(&lists, authored)
}

/// The byte-form params of one of the fourteen keys' body, as an RGB document has them.
pub(crate) fn rgb_params(
    key: [u8; 4],
    body: &[u8],
    companion: Option<&[u8]>,
    to_document: Option<&AuthoredColors>,
) -> Result<Map<String, Value>, String> {
    let authored = |rgb: [u8; 3]| {
        let rgb = to_document.map_or(rgb, |transform| transform.color(rgb));
        Ok(color_hex(rgb).into())
    };
    decode_params(key, body, companion, false, &authored)
}

/// The params of a CMYK document's record.
pub(crate) fn cmyk_params(
    key: [u8; 4],
    body: &[u8],
    companion: Option<&[u8]>,
    to_ink: Option<&dyn Fn([u8; 3]) -> Option<[f32; 4]>>,
) -> Result<Map<String, Value>, String> {
    let authored = |rgb: [u8; 3]| {
        to_ink
            .and_then(|f| f(rgb))
            .map(|ink| json!(ink.map(|v| q4_f64(f64::from(v)))))
            .ok_or_else(|| "colour cannot be converted into the file's CMYK profile".to_string())
    };
    decode_params(key, body, companion, true, &authored)
}

/// One of the fourteen keys with its decoded params, as the record walk
/// carries it: a meta that parses, or the reason it does not.
fn carried(
    key: [u8; 4],
    kind: &'static str,
    op: &str,
    params: Result<Map<String, Value>, String>,
) -> AdjustmentBody {
    let reason = match params {
        Err(reason) => reason,
        Ok(params) => {
            let meta = json!({"type": "adjust", "op": op, "params": params}).to_string();
            if Adjustment::from_meta(&meta).is_some() {
                return AdjustmentBody::Carried(Carried { key, kind, meta });
            }
            OUT_OF_RANGE.to_string()
        }
    };
    AdjustmentBody::Declined { key, kind, reason }
}

/// `Absent` ONLY for a key outside the fourteen; otherwise `Carried` with a
/// meta that parses, or `Declined` with the reason. `to_document` is the
/// module doc's sRGB→document conversion. Never panics.
pub(crate) fn decode(
    key: [u8; 4],
    body: &[u8],
    to_document: Option<&AuthoredColors>,
) -> AdjustmentBody {
    let Some((_, kind, op)) = KINDS.iter().find(|(candidate, _, _)| *candidate == key) else {
        return AdjustmentBody::Absent;
    };
    carried(key, kind, op, rgb_params(key, body, None, to_document))
}

/// A `brit` record with the `CgEd` body of the SAME record, when it has one:
/// Photoshop keeps the values there and leaves `brit` zeroed
/// (`psd_adjustment_extra.blood`). The record walk is the only caller; a `brit`
/// body through [`decode`] is read as the legacy form.
pub(crate) fn decode_brightness(brit: &[u8], cged: Option<&[u8]>) -> AdjustmentBody {
    let key = *b"brit";
    let params = rgb_params(key, brit, cged, None);
    carried(key, "Brightness/Contrast", "bcs", params)
}

/// The CMYK Gradient Map record (`psd_adjustment_grdm.blood`), which the RGB
/// document does not carry and so is not one of the fourteen.
const GRADIENT_MAP: ([u8; 4], &str, &str) = (*b"grdm", "Gradient Map", "gradient_map");

/// A CMYK file's adjustment body (module doc): `Absent` ONLY for a key
/// outside the fourteen and `grdm`; `Carried` with a typed CMYK description
/// (`meta`, evaluation `precision_v1`) that `cmyk_adjust` parses, or
/// `Declined`. `companion` is the record's `CgEd` (Brightness/Contrast) and
/// `to_ink` the file's sRGB → ink conversion (a `phfl` colour Photoshop wrote
/// as RGB or Lab). Never panics.
pub(crate) fn decode_cmyk(
    key: [u8; 4],
    body: &[u8],
    companion: Option<&[u8]>,
    to_ink: Option<&dyn Fn([u8; 3]) -> Option<[f32; 4]>>,
) -> AdjustmentBody {
    let (kind, op) = if key == GRADIENT_MAP.0 {
        (GRADIENT_MAP.1, GRADIENT_MAP.2)
    } else {
        let Some((_, kind, op)) = KINDS.iter().find(|(candidate, _, _)| *candidate == key) else {
            return AdjustmentBody::Absent;
        };
        (*kind, *op)
    };
    let reason = match cmyk_params(key, body, companion, to_ink) {
        Err(reason) => reason,
        Ok(params) => {
            let meta = json!({"type": "adjust", "evaluation": "precision_v1", "op": op,
                              "params": params})
            .to_string();
            match crate::cmyk_adjust_layer::CmykAdjustmentState::new(&meta) {
                Ok(state) => {
                    return AdjustmentBody::Carried(Carried {
                        key,
                        kind,
                        meta: state.description().to_string(),
                    })
                }
                Err(_) => OUT_OF_RANGE.to_string(),
            }
        }
    };
    AdjustmentBody::Declined { key, kind, reason }
}

// -------------------------------------------------------------- encoding --

/// The clause of a loss Blood counts from 1 (`psd_adjustment_mixr.hidden_row_loss`), or `None` for 0.
fn unwritten(loss: usize) -> Option<&'static str> {
    static LOSSES: OnceLock<Vec<String>> = OnceLock::new();
    let losses = LOSSES.get_or_init(|| {
        // Taking a list refuses nothing.
        Lists::taken(blood::mixer_losses).map_or_else(|_| Vec::new(), |(_, lists)| lists.texts())
    });
    loss.checked_sub(1).map(|place| losses[place].as_str())
}

/// A layer's record from its root object, of which only `params` is read; `None` when it has none.
fn encoded(
    root: &Map<String, Value>,
    (key, kind, op): ([u8; 4], &'static str, &str),
    cmyk: bool,
) -> Option<Encoded> {
    let empty = Value::Object(Map::new());
    let params = root.get("params").unwrap_or(&empty);
    if !params.is_object() {
        return None;
    }
    let held = [Held::of(params)];
    // Taking lists refuses nothing.
    let (answer, lists) =
        Lists::taken(|context| blood::psd_adjustment_encode(op.as_bytes(), cmyk, &held, context))
            .ok()?;
    if answer != blood::DONE {
        return None;
    }
    let (loss, ends) = (lists.counts[0], &lists.counts[1..]);
    let mut body = lists.bytes;
    let companion = body.split_off(ends[0]);
    Some(Encoded {
        key,
        kind,
        body,
        unwritten: unwritten(loss),
        companion: (ends.len() == 2).then_some((*b"CgEd", companion)),
    })
}

/// A CMYK adjustment record's description (`cmyk_adjust_layer`) as its
/// Photoshop record (module doc), or `None` for an op with none. Reads only
/// `op` and `params`; the body is always even-length.
pub(crate) fn encode_cmyk(description: &str) -> Option<Encoded> {
    let value: Value = serde_json::from_str(description).ok()?;
    let root = value.as_object()?;
    let op = root.get("op")?.as_str()?;
    let named = if op == GRADIENT_MAP.2 {
        GRADIENT_MAP
    } else {
        *KINDS.iter().find(|(_, _, candidate)| *candidate == op)?
    };
    encoded(root, named, true)
}

/// `None` when the meta is not an adjustment, its op is not one of the
/// fourteen, or it is a `bcs` layer with saturation, which Photoshop's
/// Brightness/Contrast record cannot hold. Reads ONLY `op` and `params`; every other root key (the typed
/// `evaluation`, host versioning) is ignored. The body is always even-length.
pub(crate) fn encode(meta: &str) -> Option<Encoded> {
    let value: Value = serde_json::from_str(meta).ok()?;
    let root = value.as_object()?;
    if root.get("type")?.as_str()? != "adjust" {
        return None;
    }
    let op = root.get("op")?.as_str()?;
    let named = *KINDS.iter().find(|(_, _, candidate)| *candidate == op)?;
    encoded(root, named, false)
}
