//! A PSD's adjustment records, for `core/tests/blood_psd_adjustments.rs`: the codec as the core has it under plain types, and what it
//! asks of the rest of the core.

use crate::authored_color::AuthoredColors;
use crate::icc::IccProfile;
use crate::psd_adjustment::{self as codec, AdjustmentBody, Encoded as Record};

/// A record decoded: `None` when it is no adjustment's; else its key, its name, and its meta or why it is declined.
pub type Decoded = Option<([u8; 4], &'static str, Result<String, String>)>;

/// A layer encoded: its key, its name, its body, its loss and its companion.
pub type Encoded = Option<(
    [u8; 4],
    &'static str,
    Vec<u8>,
    Option<&'static str>,
    Option<([u8; 4], Vec<u8>)>,
)>;

fn plain(body: AdjustmentBody) -> Decoded {
    match body {
        AdjustmentBody::Absent => None,
        AdjustmentBody::Carried(held) => Some((held.key, held.kind, Ok(held.meta))),
        AdjustmentBody::Declined { key, kind, reason } => Some((key, kind, Err(reason))),
    }
}

fn record(made: Option<Record>) -> Encoded {
    made.map(|r| (r.key, r.kind, r.body, r.unwritten, r.companion))
}

/// The conversion into a document of `profile`, when it has one.
pub struct Ink(Option<AuthoredColors>);

impl Ink {
    pub fn into_document(profile: &IccProfile) -> Self {
        Ink(AuthoredColors::into_document(profile))
    }

    pub fn converts(&self) -> bool {
        self.0.is_some()
    }

    pub fn color(&self, rgb: [u8; 3]) -> [u8; 3] {
        self.0.as_ref().map_or(rgb, |ink| ink.color(rgb))
    }
}

/// Conversions of a CMYK document's.
type Inks<'a> = dyn Fn([u8; 3]) -> Option<[f32; 4]> + 'a;

/// A record's params as JSON, before the op's parser has looked at them.
pub fn rgb_params(
    key: [u8; 4],
    body: &[u8],
    companion: Option<&[u8]>,
    ink: &Ink,
) -> Result<String, String> {
    let params = codec::rgb_params(key, body, companion, ink.0.as_ref())?;
    Ok(serde_json::Value::Object(params).to_string())
}

pub fn cmyk_params(
    key: [u8; 4],
    body: &[u8],
    companion: Option<&[u8]>,
    to_ink: Option<&Inks>,
) -> Result<String, String> {
    let params = codec::cmyk_params(key, body, companion, to_ink)?;
    Ok(serde_json::Value::Object(params).to_string())
}

pub fn decode(key: [u8; 4], body: &[u8], ink: &Ink) -> Decoded {
    plain(codec::decode(key, body, ink.0.as_ref()))
}

pub fn decode_brightness(brit: &[u8], cged: Option<&[u8]>) -> Decoded {
    plain(codec::decode_brightness(brit, cged))
}

pub fn decode_cmyk(
    key: [u8; 4],
    body: &[u8],
    companion: Option<&[u8]>,
    to_ink: Option<&Inks>,
) -> Decoded {
    plain(codec::decode_cmyk(key, body, companion, to_ink))
}

pub fn encode(meta: &str) -> Encoded {
    record(codec::encode(meta))
}

pub fn encode_cmyk(description: &str) -> Encoded {
    record(codec::encode_cmyk(description))
}

/// Whether the core's parser takes an adjustment's meta.
pub fn parses(meta: &str) -> bool {
    crate::adjust::Adjustment::from_meta(meta).is_some()
}

/// A CMYK description as its parser keeps it.
pub fn cmyk_description(meta: &str) -> Result<String, String> {
    crate::cmyk_adjust_layer::CmykAdjustmentState::new(meta).map(|s| s.description().to_string())
}

/// An adjustment preset file's op and params.
pub fn preset(extension: &str, bytes: &[u8]) -> Result<(String, String), String> {
    let (op, params) = crate::adjustment_preset_file::decode(extension, bytes)?;
    Ok((
        op.to_string(),
        serde_json::Value::Object(params).to_string(),
    ))
}

pub fn cmyk_preset(extension: &str, bytes: &[u8]) -> Result<String, String> {
    crate::cmyk_preset_file::decode_cmyk(bytes, extension).map(|v| v.to_string())
}

pub fn levels_stage(record: [u16; 5]) -> String {
    serde_json::Value::Object(codec::levels_stage(record)).to_string()
}

pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    crate::style_names::parse_color(text)
}

pub fn color_hex(color: [u8; 3]) -> String {
    crate::style_names::color_hex(color)
}
