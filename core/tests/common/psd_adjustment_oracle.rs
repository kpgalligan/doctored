//! `core/src/psd_adjustment.rs` as it was before Blood took it (`blood/psd_adjustment.blood`): the parity tests' oracle, but that a conversion is a closure and the
//! last word on the params is asked of the core.

use doctored_core::blood::probe_adjustments as core;
use serde_json::{json, Map, Value};

use crate::psd_adjustment_cmyk_oracle as psd_adjustment_cmyk;
use crate::psd_adjustment_extra_oracle as psd_adjustment_extra;
use crate::psd_adjustment_grdm_oracle as psd_adjustment_grdm;
use crate::psd_adjustment_mixr_oracle as psd_adjustment_mixr;
use crate::psd_adjustment_readers_oracle::{
    color_hex, lab_to_srgb8, parse_color, parse_map, MAP_KEYS,
};
use crate::psd_descriptor_oracle::{self as psd_descriptor, Descriptor, Item};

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

const HUE_WHEEL: [&str; 6] = ["reds", "yellows", "greens", "cyans", "blues", "magentas"];
const TONES: [&str; 3] = ["shadows", "midtones", "highlights"];
const TONE_KEYS: [&str; 3] = ["cyan_red", "magenta_green", "yellow_blue"];
const CURVE_CHANNELS: [&str; 4] = ["rgb", "r", "g", "b"];
const BW_KEYS: [&[u8; 4]; 6] = [b"Rd  ", b"Yllw", b"Grn ", b"Cyn ", b"Bl  ", b"Mgnt"];
const BW_DEFAULTS: [f64; 6] = [0.4, 0.6, 0.4, 0.6, 0.2, 0.8];
const RGB_KEYS: [&[u8; 4]; 3] = [b"Rd  ", b"Grn ", b"Bl  "];
const TINT: &str = "tint colour is not an RGB descriptor";
pub const SHORT: &str = "body is shorter than its layout";
const OUT_OF_RANGE: &str = "parameters fall outside Doctored's ranges";

/// A decoded record: the file key, its report name and the byte-form meta
/// (`{"type":"adjust","op":..,"params":{..}}`), which parses.
pub struct Carried {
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

pub enum AdjustmentBody {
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
/// only a Channel Mixer's hidden row (`psd_adjustment_mixr::hidden_row_loss`)
/// — which the export preflight reports as a loss.
pub struct Encoded {
    pub key: [u8; 4],
    pub kind: &'static str,
    pub body: Vec<u8>,
    pub unwritten: Option<&'static str>,
    /// A second block the record needs directly after this one — today only
    /// Brightness/Contrast's `CgEd` descriptor (`psd_adjustment_extra`).
    pub companion: Option<([u8; 4], Vec<u8>)>,
}

/// The meta with the typed root key the 16-bit document requires.
pub fn typed_description(meta: &str) -> String {
    let mut value: Value = serde_json::from_str(meta).unwrap_or(Value::Null);
    if let Some(root) = value.as_object_mut() {
        root.insert("evaluation".into(), Value::String("precision_v1".into()));
    }
    value.to_string()
}

/// The `op` of an adjustment meta, or `None` when it is not one.
pub fn op(meta: &str) -> Option<String> {
    let value: Value = serde_json::from_str(meta).ok()?;
    let root = value.as_object()?;
    if root.get("type")?.as_str()? != "adjust" {
        return None;
    }
    Some(root.get("op")?.as_str()?.to_string())
}

// -------------------------------------------------------------- decoding --

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let out = self.bytes.get(self.at..self.at.checked_add(count)?)?;
        self.at += count;
        Some(out)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }
    fn i16(&mut self) -> Option<i16> {
        Some(self.u16()? as i16)
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }
    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }
}

enum Outcome {
    Params(Map<String, Value>),
    Declined(String),
}

fn declined(reason: &str) -> Option<Outcome> {
    Some(Outcome::Declined(reason.to_string()))
}

fn params(pairs: Vec<(&str, Value)>) -> Option<Outcome> {
    Some(Outcome::Params(
        pairs
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    ))
}

/// An identity `levl` record: `(in_floor, in_ceil, out_floor, out_ceil,
/// gamma×100)`.
pub const LEVELS_IDENTITY: [u16; 5] = [0, 255, 0, 255, 100];

/// One `levl` record as a stage's canonical keys: the input points and gamma
/// always, the output pair only when it is not the full range.
pub fn levels_stage(record: [u16; 5]) -> Vec<(&'static str, Value)> {
    let [floor, ceil, out_floor, out_ceil, gamma] = record;
    let mut pairs = vec![
        ("black", json!(f64::from(floor) / 255.0)),
        ("white", json!(f64::from(ceil) / 255.0)),
        ("gamma", json!(f64::from(gamma) / 100.0)),
    ];
    if (out_floor, out_ceil) != (0, 255) {
        pairs.push(("output_black", json!(f64::from(out_floor) / 255.0)));
        pairs.push(("output_white", json!(f64::from(out_ceil) / 255.0)));
    }
    pairs
}

/// `((y - x) mod 360 + 360) mod 360`: the ascending arc from x to y.
fn arc(x: i32, y: i32) -> i32 {
    (y - x).rem_euclid(360)
}

/// `key` as a long scaled by 1/100, when present.
fn hundredths_of(descriptor: &Descriptor, key: &[u8]) -> Result<Option<Value>, String> {
    Ok(descriptor
        .long(key)?
        .map(|value| json!(f64::from(value) / 100.0)))
}

/// The `vibA` descriptor's params; `Err` is the decline reason.
fn vibrance_params(body: &[u8]) -> Result<Vec<(&'static str, Value)>, String> {
    let descriptor = psd_descriptor::read(body)?;
    let mut out = Vec::new();
    if let Some(value) = hundredths_of(&descriptor, b"vibrance")? {
        out.push(("vibrance", value));
    }
    if let Some(value) = hundredths_of(&descriptor, b"Strt")? {
        out.push(("saturation", value));
    }
    Ok(out)
}

/// The `blwh` descriptor's params; `Err` is the decline reason.
fn black_and_white_params(body: &[u8]) -> Result<Vec<(&'static str, Value)>, String> {
    let descriptor = psd_descriptor::read(body)?;
    let mut out = Vec::new();
    for (key, name) in BW_KEYS.iter().zip(HUE_WHEEL) {
        if let Some(value) = hundredths_of(&descriptor, *key)? {
            out.push((name, value));
        }
    }
    if let Some(tint) = descriptor.bool(b"useTint")? {
        out.push(("tint", json!(tint)));
    }
    if let Some(color) = descriptor
        .object(b"tintColor")
        .map_err(|_| TINT.to_string())?
    {
        if color.class != b"RGBC" {
            return Err(TINT.to_string());
        }
        let mut rgb = [0u8; 3];
        for (slot, key) in rgb.iter_mut().zip(RGB_KEYS) {
            let value = color
                .double(key)
                .ok()
                .flatten()
                .filter(|value| value.is_finite())
                .ok_or_else(|| TINT.to_string())?;
            *slot = value.round().clamp(0.0, 255.0) as u8;
        }
        out.push(("tint_color", json!(color_hex(rgb))));
    }
    Ok(out)
}

/// The body of one of the fourteen keys as byte-form params; `None` is a body
/// shorter than its layout.
fn decode_params(
    key: [u8; 4],
    body: &[u8],
    to_document: Option<&dyn Fn([u8; 3]) -> [u8; 3]>,
) -> Option<Outcome> {
    let mut r = Reader { bytes: body, at: 0 };
    match &key {
        b"nvrt" => params(vec![]),
        b"thrs" => {
            let level = r.u16()?;
            params(vec![("level", json!(f64::from(level) / 255.0))])
        }
        b"post" => {
            let levels = r.u16()?;
            r.take(2)?;
            if levels > 64 {
                return declined("level count exceeds 64");
            }
            params(vec![("levels", json!(levels))])
        }
        b"blnc" => {
            let mut tones = Vec::with_capacity(3);
            for tone in TONES {
                let mut object = Map::new();
                for component in TONE_KEYS {
                    object.insert(component.into(), json!(f64::from(r.i16()?) / 100.0));
                }
                tones.push((tone, Value::Object(object)));
            }
            let preserve = r.u8()? != 0;
            r.take(1)?;
            tones.push(("preserve_luminosity", json!(preserve)));
            params(tones)
        }
        b"levl" => {
            let version = r.u16()?;
            let mut records = [[0u16; 5]; 29];
            for record in &mut records {
                for field in record.iter_mut() {
                    *field = r.u16()?;
                }
            }
            if version != 2 {
                return declined("version is not 2");
            }
            for [floor, ceil, _, _, gamma] in &records[..=3] {
                if ceil <= floor {
                    return declined("input ceiling does not exceed its floor");
                }
                if !(10..=999).contains(gamma) {
                    return declined("gamma is outside 0.10…9.99");
                }
            }
            let mut pairs = levels_stage(records[0]);
            for (name, record) in ["r", "g", "b"].into_iter().zip(&records[1..=3]) {
                if *record != LEVELS_IDENTITY {
                    let object: Map<String, Value> = levels_stage(*record)
                        .into_iter()
                        .map(|(key, value)| (key.to_string(), value))
                        .collect();
                    pairs.push((name, Value::Object(object)));
                }
            }
            params(pairs)
        }
        b"curv" => {
            let is_map = r.u8()?;
            let version = r.u16()?;
            let bits = r.u32()?;
            if is_map > 1 {
                return declined("map flag is not 0 or 1");
            }
            if !matches!(version, 1 | 4) {
                return declined("version is not 1 or 4");
            }
            if bits & !0xF != 0 {
                return declined("channel bits beyond blue are set");
            }
            let mut channels = Vec::new();
            if is_map == 1 {
                for (bit, name) in MAP_KEYS.iter().enumerate() {
                    if bits & (1 << bit) != 0 {
                        let map = r.take(256)?.iter().map(|&v| json!(v)).collect();
                        channels.push((*name, Value::Array(map)));
                    }
                }
                return params(channels);
            }
            for (bit, name) in CURVE_CHANNELS.iter().enumerate() {
                if bits & (1 << bit) == 0 {
                    continue;
                }
                let count = r.u16()?;
                if !(2..=16).contains(&count) {
                    return declined("point count is outside 2…16");
                }
                let mut points = Vec::with_capacity(usize::from(count));
                for _ in 0..count {
                    let output = r.u16()?;
                    let input = r.u16()?;
                    if input > 255 || output > 255 {
                        return declined("point value exceeds 255");
                    }
                    points.push(json!([input, output]));
                }
                channels.push((*name, Value::Array(points)));
            }
            params(channels)
        }
        b"hue2" => {
            let version = r.u16()?;
            let colorize = r.u8()? != 0;
            r.take(1)?;
            let mut triples = [[0i16; 3]; 2];
            for triple in &mut triples {
                for value in triple.iter_mut() {
                    *value = r.i16()?;
                }
            }
            let mut ranges = [[0i16; 7]; 6];
            for range in &mut ranges {
                for value in range.iter_mut() {
                    *value = r.i16()?;
                }
            }
            if version != 2 {
                return declined("version is not 2");
            }
            let [tint, master] = triples;
            let mut bands = Map::new();
            for (name, range) in HUE_WHEEL.iter().zip(ranges) {
                let [a, b, c, d, hue, sat, light] = range.map(i32::from);
                let inner = f64::from(arc(b, c)) / 2.0;
                let center = (f64::from(b) + inner).rem_euclid(360.0);
                let falloff = f64::from(arc(a, b) + arc(c, d)) / 2.0;
                bands.insert(
                    (*name).into(),
                    json!({
                        "hue": f64::from(hue),
                        "saturation": f64::from(sat) / 100.0,
                        "lightness": f64::from(light) / 100.0,
                        "center": center,
                        "inner": inner,
                        "falloff": falloff,
                    }),
                );
            }
            params(vec![
                ("hue", json!(f64::from(master[0]))),
                ("saturation", json!(f64::from(master[1]) / 100.0)),
                ("lightness", json!(f64::from(master[2]) / 100.0)),
                ("bands", Value::Object(bands)),
                ("colorize", json!(colorize)),
                ("colorize_hue", json!(f64::from(tint[0].rem_euclid(360)))),
                ("colorize_saturation", json!(f64::from(tint[1]) / 100.0)),
                ("colorize_lightness", json!(f64::from(tint[2]) / 100.0)),
            ])
        }
        b"phfl" => {
            let version = r.u16()?;
            match version {
                3 => return declined("XYZ colour form is not mapped"),
                2 => {}
                _ => return declined("version is not 2 or 3"),
            }
            let space = r.u16()?;
            let mut components = [0u16; 4];
            for component in &mut components {
                *component = r.u16()?;
            }
            let density = r.u32()?;
            let preserve = r.u8()? != 0;
            r.take(3)?;
            let color: [u8; 3] = match space {
                0 => std::array::from_fn(|i| {
                    (f64::from(components[i]) / 257.0).round().clamp(0.0, 255.0) as u8
                }),
                // Photoshop 2025 writes every photo filter — RGB picker, Lab
                // picker, preset and default alike — as space 7, whose four
                // components are the PSD colour structure's Lab: SIGNED 16-bit
                // hundredths, so a and b carry their two's-complement negative
                // half. The colour is authored sRGB once it is out of Lab, and
                // converts into the document's space exactly as a style colour
                // does.
                7 => {
                    let lab = std::array::from_fn(|i| f32::from(components[i] as i16) * 0.01);
                    let Some(rgb) = lab_to_srgb8(lab) else {
                        return declined("the built-in sRGB profile has no model");
                    };
                    to_document.map_or(rgb, |transform| transform(rgb))
                }
                _ => return declined("colour space is not RGB or Lab"),
            };
            params(vec![
                ("color", json!(color_hex(color))),
                ("density", json!(f64::from(density) / 100.0)),
                ("preserve_luminosity", json!(preserve)),
            ])
        }
        b"expA" => {
            let version = r.u16()?;
            let exposure = r.f32()?;
            let offset = r.f32()?;
            let gamma = r.f32()?;
            if version != 1 {
                return declined("version is not 1");
            }
            params(vec![
                ("exposure", json!(f64::from(exposure))),
                ("offset", json!(f64::from(offset))),
                ("gamma", json!(f64::from(gamma))),
                ("evaluation", json!("document_v2")),
            ])
        }
        b"vibA" => match vibrance_params(body) {
            Ok(pairs) => params(pairs),
            Err(reason) => declined(&reason),
        },
        b"blwh" => match black_and_white_params(body) {
            Ok(pairs) => params(pairs),
            Err(reason) => declined(&reason),
        },
        b"mixr" => match psd_adjustment_mixr::decode(body)? {
            Ok(params) => Some(Outcome::Params(params)),
            Err(reason) => declined(&reason),
        },
        // With no `CgEd` beside it, a `brit` body is the legacy form.
        b"brit" => brightness_outcome(body, None),
        b"selc" => match psd_adjustment_extra::decode_selective(body)? {
            Ok(params) => Some(Outcome::Params(params)),
            Err(reason) => declined(&reason),
        },
        _ => None,
    }
}

fn brightness_outcome(brit: &[u8], cged: Option<&[u8]>) -> Option<Outcome> {
    match psd_adjustment_extra::decode_brightness(brit, cged)? {
        Ok(params) => Some(Outcome::Params(params)),
        Err(reason) => declined(&reason),
    }
}

/// One of the fourteen keys with its decode outcome, as the record walk
/// carries it: a meta that parses, or the reason it does not.
fn carried(key: [u8; 4], kind: &'static str, op: &str, outcome: Option<Outcome>) -> AdjustmentBody {
    let reason = match outcome {
        None => SHORT.to_string(),
        Some(Outcome::Declined(reason)) => reason,
        Some(Outcome::Params(params)) => {
            let meta = json!({"type": "adjust", "op": op, "params": params}).to_string();
            if core::parses(&meta) {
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
pub fn decode(
    key: [u8; 4],
    body: &[u8],
    to_document: Option<&dyn Fn([u8; 3]) -> [u8; 3]>,
) -> AdjustmentBody {
    let Some((_, kind, op)) = KINDS.iter().find(|(candidate, _, _)| *candidate == key) else {
        return AdjustmentBody::Absent;
    };
    carried(key, kind, op, decode_params(key, body, to_document))
}

/// A `brit` record with the `CgEd` body of the SAME record, when it has one:
/// Photoshop keeps the values there and leaves `brit` zeroed
/// (`psd_adjustment_extra`). The record walk is the only caller; a `brit`
/// body through [`decode`] is read as the legacy form.
pub fn decode_brightness(brit: &[u8], cged: Option<&[u8]>) -> AdjustmentBody {
    carried(
        *b"brit",
        "Brightness/Contrast",
        "bcs",
        brightness_outcome(brit, cged),
    )
}

/// The decline reason of a kind a CMYK document has no adjustment layer of.
pub const CMYK_KIND: &str = "kind has no CMYK adjustment layer in Doctored";

/// The CMYK Gradient Map record (`psd_adjustment_grdm`), which the RGB
/// document does not carry and so is not one of the fourteen.
const GRADIENT_MAP: ([u8; 4], &str, &str) = (*b"grdm", "Gradient Map", "gradient_map");

/// An RGB decode's outcome as the CMYK arms' `Result`.
fn as_result(outcome: Option<Outcome>) -> Option<Result<Map<String, Value>, String>> {
    match outcome? {
        Outcome::Params(params) => Some(Ok(params)),
        Outcome::Declined(reason) => Some(Err(reason)),
    }
}

/// The params of a CMYK record: this match stood in [`decode_cmyk`].
pub fn cmyk_params(
    key: [u8; 4],
    body: &[u8],
    companion: Option<&[u8]>,
    to_ink: Option<&dyn Fn([u8; 3]) -> Option<[f32; 4]>>,
) -> Option<Result<Map<String, Value>, String>> {
    match &key {
        b"levl" => psd_adjustment_cmyk::decode_levels(body),
        b"curv" => psd_adjustment_cmyk::decode_curves(body),
        // The RGB layouts, whose params are the CMYK schema's own.
        b"hue2" | b"nvrt" | b"thrs" | b"post" | b"blnc" | b"selc" => {
            as_result(decode_params(key, body, None))
        }
        // Brightness/Contrast on separate plates has no Saturation.
        b"brit" => as_result(brightness_outcome(body, companion)).map(|outcome| {
            outcome.map(|mut params| {
                params.remove("saturation");
                params
            })
        }),
        b"phfl" => psd_adjustment_cmyk::decode_photo_filter(body, to_ink),
        b"mixr" => psd_adjustment_mixr::decode_cmyk_body(body),
        b"grdm" => psd_adjustment_grdm::decode(body),
        _ => Some(Err(CMYK_KIND.to_string())),
    }
}

/// The params of an RGB one, a `brit` with its `CgEd`.
pub fn rgb_params(
    key: [u8; 4],
    body: &[u8],
    companion: Option<&[u8]>,
    to_document: Option<&dyn Fn([u8; 3]) -> [u8; 3]>,
) -> Result<Map<String, Value>, String> {
    let outcome = if companion.is_some() {
        brightness_outcome(body, companion)
    } else {
        decode_params(key, body, to_document)
    };
    as_result(outcome).unwrap_or_else(|| Err(SHORT.to_string()))
}

/// A CMYK file's adjustment body (module doc): `Absent` ONLY for a key
/// outside the fourteen and `grdm`; `Carried` with a typed CMYK description
/// (`meta`, evaluation `precision_v1`) that `cmyk_adjust` parses, or
/// `Declined`. `companion` is the record's `CgEd` (Brightness/Contrast) and
/// `to_ink` the file's sRGB → ink conversion (a `phfl` colour Photoshop wrote
/// as RGB or Lab). Never panics.
pub fn decode_cmyk(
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
    let outcome = cmyk_params(key, body, companion, to_ink);
    let reason = match outcome {
        None => SHORT.to_string(),
        Some(Err(reason)) => reason,
        Some(Ok(params)) => {
            let meta = json!({"type": "adjust", "evaluation": "precision_v1", "op": op,
                              "params": params})
            .to_string();
            match core::cmyk_description(&meta) {
                Ok(meta) => return AdjustmentBody::Carried(Carried { key, kind, meta }),
                Err(_) => OUT_OF_RANGE.to_string(),
            }
        }
    };
    AdjustmentBody::Declined { key, kind, reason }
}

/// A CMYK adjustment record's description (`cmyk_adjust_layer`) as its
/// Photoshop record (module doc), or `None` for an op with none. Reads only
/// `op` and `params`; the body is always even-length.
pub fn encode_cmyk(description: &str) -> Option<Encoded> {
    let value: Value = serde_json::from_str(description).ok()?;
    let root = value.as_object()?;
    let op = root.get("op")?.as_str()?;
    let empty = Map::new();
    let params = match root.get("params") {
        None => &empty,
        Some(value) => value.as_object()?,
    };
    let mut companion = None;
    let mut body = match op {
        "levels" => psd_adjustment_cmyk::encode_levels(params)?,
        "curves" => psd_adjustment_cmyk::encode_curves(params)?,
        "hue_saturation" | "invert" | "threshold" | "posterize" | "color_balance"
        | "selective_color" => encode_params(op, params)?,
        "bcs" => {
            let (brit, cged) = psd_adjustment_extra::encode_brightness(params)??;
            companion = Some((*b"CgEd", cged));
            brit
        }
        "photo_filter" => psd_adjustment_cmyk::encode_photo_filter(params)?,
        "channel_mixer" => psd_adjustment_mixr::encode_cmyk_body(params)?,
        "gradient_map" => psd_adjustment_grdm::encode(params)?,
        _ => return None,
    };
    if !body.len().is_multiple_of(2) {
        body.push(0);
    }
    let (key, kind) = if op == GRADIENT_MAP.2 {
        (GRADIENT_MAP.0, GRADIENT_MAP.1)
    } else {
        let (key, kind, _) = KINDS.iter().find(|(_, _, candidate)| *candidate == op)?;
        (*key, *kind)
    };
    Some(Encoded {
        key,
        kind,
        body,
        unwritten: None,
        companion,
    })
}

// -------------------------------------------------------------- encoding --

fn number(params: &Map<String, Value>, key: &str, default: f64) -> Option<f64> {
    match params.get(key) {
        None => Some(default),
        Some(value) => value.as_f64(),
    }
}

fn flag(params: &Map<String, Value>, key: &str, default: bool) -> Option<bool> {
    match params.get(key) {
        None => Some(default),
        Some(value) => value.as_bool(),
    }
}

fn nested<'a>(params: &'a Map<String, Value>, key: &str) -> Option<&'a Map<String, Value>> {
    params.get(key).and_then(Value::as_object)
}

fn hundredths(value: f64) -> i16 {
    (value * 100.0).round().clamp(-32768.0, 32767.0) as i16
}

fn degrees(value: f64) -> i16 {
    value.round().rem_euclid(360.0) as i16
}

fn push_i16(out: &mut Vec<u8>, value: i16) {
    out.extend_from_slice(&value.to_be_bytes());
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_be_bytes());
}

fn push_f32(out: &mut Vec<u8>, value: f64) {
    out.extend_from_slice(&(value as f32).to_be_bytes());
}

/// `round(value * 100)` as a descriptor long.
fn long_hundredths(value: f64) -> Item {
    Item::Long(
        (value * 100.0)
            .round()
            .clamp(-2_147_483_648.0, 2_147_483_647.0) as i32,
    )
}

/// One channel's curve points as `(input, output)` pairs, or the identity
/// when the channel is absent.
fn curve_points(params: &Map<String, Value>, key: &str) -> Option<Vec<(u16, u16)>> {
    let Some(value) = params.get(key) else {
        return Some(vec![(0, 0), (255, 255)]);
    };
    let list = value.as_array()?;
    let mut points = Vec::with_capacity(list.len());
    for entry in list {
        let pair = entry.as_array()?;
        if pair.len() != 2 {
            return None;
        }
        let code = |v: &Value| v.as_f64().map(|v| v.round().clamp(0.0, 255.0) as u16);
        points.push((code(&pair[0])?, code(&pair[1])?));
    }
    Some(points)
}

/// The map-form `curv` body (module doc): `None` when a present map is not
/// 256 integers 0…255. The caller pads it to an even length.
fn curve_map_body(params: &Map<String, Value>) -> Option<Vec<u8>> {
    let mut maps = Vec::with_capacity(4);
    let mut bits = 0u32;
    for (bit, name) in MAP_KEYS.iter().enumerate() {
        match params.get(*name) {
            Some(value) => {
                maps.push((bit as u16, parse_map(value)?));
                bits |= 1 << bit;
            }
            // The composite bit is always written, as for points.
            None if bit == 0 => {
                maps.push((0, std::array::from_fn(|i| i as u8)));
                bits |= 1;
            }
            None => {}
        }
    }
    let mut out = vec![1];
    push_u16(&mut out, 1);
    out.extend_from_slice(&bits.to_be_bytes());
    for (_, map) in &maps {
        out.extend_from_slice(map);
    }
    out.extend_from_slice(b"Crv ");
    push_u16(&mut out, 3);
    out.extend_from_slice(&(maps.len() as u32).to_be_bytes());
    for (bit, map) in &maps {
        push_u16(&mut out, *bit);
        out.extend_from_slice(map);
    }
    Some(out)
}

/// One stage's `levl` record; absent keys are the identity, so an absent
/// channel object writes the identity record.
pub fn levels_record(stage: &Map<String, Value>) -> Option<[u16; 5]> {
    let black = number(stage, "black", 0.0)?;
    let white = number(stage, "white", 1.0)?;
    let gamma = number(stage, "gamma", 1.0)?;
    let code = |value: f64| (value * 255.0).round().clamp(0.0, 255.0) as u16;
    let floor = ((black * 255.0).round().clamp(0.0, 253.0)) as u16;
    let ceil = ((white * 255.0).round()).clamp(f64::from(floor) + 1.0, 255.0) as u16;
    let g = (gamma * 100.0).round().clamp(10.0, 999.0) as u16;
    let out_floor = code(number(stage, "output_black", 0.0)?);
    let out_ceil = code(number(stage, "output_white", 1.0)?);
    Some([floor, ceil, out_floor, out_ceil, g])
}

fn encode_params(op: &str, params: &Map<String, Value>) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    match op {
        "invert" => {}
        "threshold" => {
            let level = number(params, "level", 0.5)?;
            push_u16(&mut out, (level * 255.0).round().clamp(1.0, 255.0) as u16);
            out.extend_from_slice(&[0, 0]);
        }
        "posterize" => {
            let levels = number(params, "levels", 4.0)?;
            push_u16(&mut out, levels.round().clamp(0.0, 65535.0) as u16);
            out.extend_from_slice(&[0, 0]);
        }
        "color_balance" => {
            let empty = Map::new();
            for tone in TONES {
                let object = nested(params, tone).unwrap_or(&empty);
                for component in TONE_KEYS {
                    push_i16(&mut out, hundredths(number(object, component, 0.0)?));
                }
            }
            out.push(u8::from(flag(params, "preserve_luminosity", true)?));
            out.push(0);
        }
        "levels" => {
            push_u16(&mut out, 2);
            let empty = Map::new();
            let mut stages = vec![params];
            for name in ["r", "g", "b"] {
                stages.push(match params.get(name) {
                    None => &empty,
                    Some(value) => value.as_object()?,
                });
            }
            for stage in stages {
                for field in levels_record(stage)? {
                    push_u16(&mut out, field);
                }
            }
            for _ in 4..29 {
                for field in LEVELS_IDENTITY {
                    push_u16(&mut out, field);
                }
            }
        }
        "curves" if MAP_KEYS.iter().any(|key| params.contains_key(*key)) => {
            out = curve_map_body(params)?;
        }
        "curves" => {
            out.push(0);
            push_u16(&mut out, 1);
            let mut bits = 1u32;
            for (bit, name) in CURVE_CHANNELS.iter().enumerate().skip(1) {
                if params.contains_key(*name) {
                    bits |= 1 << bit;
                }
            }
            out.extend_from_slice(&bits.to_be_bytes());
            for (bit, name) in CURVE_CHANNELS.iter().enumerate() {
                if bits & (1 << bit) == 0 {
                    continue;
                }
                let points = curve_points(params, name)?;
                push_u16(&mut out, points.len() as u16);
                for (input, output) in points {
                    push_u16(&mut out, output);
                    push_u16(&mut out, input);
                }
            }
            // The natural length is always odd; the block length must be even.
            out.push(0);
        }
        "hue_saturation" => {
            push_u16(&mut out, 2);
            out.push(u8::from(flag(params, "colorize", false)?));
            out.push(0);
            push_i16(&mut out, degrees(number(params, "colorize_hue", 0.0)?));
            push_i16(
                &mut out,
                hundredths(number(params, "colorize_saturation", 0.25)?),
            );
            push_i16(
                &mut out,
                hundredths(number(params, "colorize_lightness", 0.0)?),
            );
            push_i16(
                &mut out,
                number(params, "hue", 0.0)?.round().clamp(-180.0, 180.0) as i16,
            );
            push_i16(&mut out, hundredths(number(params, "saturation", 0.0)?));
            push_i16(&mut out, hundredths(number(params, "lightness", 0.0)?));
            let empty = Map::new();
            let bands = nested(params, "bands").unwrap_or(&empty);
            for (index, name) in HUE_WHEEL.iter().enumerate() {
                let band = nested(bands, name).unwrap_or(&empty);
                let center = number(band, "center", 60.0 * index as f64)?;
                let inner = number(band, "inner", 15.0)?;
                let falloff = number(band, "falloff", 30.0)?;
                for edge in [
                    center - inner - falloff,
                    center - inner,
                    center + inner,
                    center + inner + falloff,
                ] {
                    push_i16(&mut out, degrees(edge));
                }
                push_i16(
                    &mut out,
                    number(band, "hue", 0.0)?.round().clamp(-180.0, 180.0) as i16,
                );
                push_i16(&mut out, hundredths(number(band, "saturation", 0.0)?));
                push_i16(&mut out, hundredths(number(band, "lightness", 0.0)?));
            }
        }
        "photo_filter" => {
            let color = match params.get("color") {
                None => [0xec, 0x8a, 0x00],
                Some(value) => parse_color(value.as_str()?)?,
            };
            let density = number(params, "density", 0.25)?;
            push_u16(&mut out, 2);
            push_u16(&mut out, 0);
            for component in color {
                push_u16(&mut out, u16::from(component) * 257);
            }
            push_u16(&mut out, 0);
            out.extend_from_slice(
                &((density * 100.0).round().clamp(1.0, 100.0) as u32).to_be_bytes(),
            );
            out.push(u8::from(flag(params, "preserve_luminosity", true)?));
            out.extend_from_slice(&[0, 0, 0]);
        }
        "exposure" => {
            push_u16(&mut out, 1);
            push_f32(&mut out, number(params, "exposure", 0.0)?);
            push_f32(&mut out, number(params, "offset", 0.0)?);
            push_f32(&mut out, number(params, "gamma", 1.0)?);
            out.extend_from_slice(&[0, 0]);
        }
        "vibrance" => {
            let descriptor = Descriptor {
                class: b"null".to_vec(),
                items: vec![
                    (
                        b"vibrance".to_vec(),
                        long_hundredths(number(params, "vibrance", 0.0)?),
                    ),
                    (
                        b"Strt".to_vec(),
                        long_hundredths(number(params, "saturation", 0.0)?),
                    ),
                ],
            };
            out = psd_descriptor::write(&descriptor);
        }
        "black_and_white" => {
            let color = match params.get("tint_color") {
                None => [0x99, 0x8a, 0x66],
                Some(value) => parse_color(value.as_str()?)?,
            };
            let mut items = Vec::with_capacity(10);
            for ((key, name), default) in BW_KEYS.iter().zip(HUE_WHEEL).zip(BW_DEFAULTS) {
                items.push((
                    key.to_vec(),
                    long_hundredths(number(params, name, default)?),
                ));
            }
            items.push((
                b"useTint".to_vec(),
                Item::Bool(flag(params, "tint", false)?),
            ));
            items.push((
                b"tintColor".to_vec(),
                Item::Object(Descriptor {
                    class: b"RGBC".to_vec(),
                    items: RGB_KEYS
                        .iter()
                        .zip(color)
                        .map(|(key, component)| (key.to_vec(), Item::Double(f64::from(component))))
                        .collect(),
                }),
            ));
            items.push((b"bwPresetKind".to_vec(), Item::Long(1)));
            items.push((
                b"blackAndWhitePresetFileName".to_vec(),
                Item::Text(String::new()),
            ));
            out = psd_descriptor::write(&Descriptor {
                class: b"null".to_vec(),
                items,
            });
        }
        "channel_mixer" => out = psd_adjustment_mixr::encode(params)?,
        "selective_color" => out = psd_adjustment_extra::encode_selective(params)?,
        _ => return None,
    }
    if !out.len().is_multiple_of(2) {
        out.push(0);
    }
    Some(out)
}

/// `None` when the meta is not an adjustment, its op is not one of the
/// fourteen, or it is a `bcs` layer with saturation, which Photoshop's
/// Brightness/Contrast record cannot hold. Reads ONLY `op` and `params`; every other root key (the typed
/// `evaluation`, host versioning) is ignored. The body is always even-length.
pub fn encode(meta: &str) -> Option<Encoded> {
    let value: Value = serde_json::from_str(meta).ok()?;
    let root = value.as_object()?;
    if root.get("type")?.as_str()? != "adjust" {
        return None;
    }
    let op = root.get("op")?.as_str()?;
    let empty = Map::new();
    let params = match root.get("params") {
        None => &empty,
        Some(value) => value.as_object()?,
    };
    let (key, kind, _) = KINDS.iter().find(|(_, _, candidate)| *candidate == op)?;
    let (body, companion) = if op == "bcs" {
        let (brit, cged) = psd_adjustment_extra::encode_brightness(params)??;
        (brit, Some((*b"CgEd", cged)))
    } else {
        (encode_params(op, params)?, None)
    };
    let unwritten = if op == "channel_mixer" {
        psd_adjustment_mixr::hidden_row_loss(params)
    } else {
        None
    };
    Some(Encoded {
        key: *key,
        kind,
        body,
        unwritten,
        companion,
    })
}
