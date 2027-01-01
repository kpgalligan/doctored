//! HDR Toning PRESET files (`.hdt`) from Photoshop, decoded to `hdr_toning`'s
//! Local Adaptation arguments (the request `hdr_local_adaptation`'s module
//! doc states) for the user preset library.
//!
//! # The layout
//!
//! The format is unpublished, so this reading is best effort, from the sixteen
//! sample files an installed Photoshop ships: each parses exactly, with
//! nothing left over. Big-endian throughout:
//!
//! 1. `hdrt`, u32 3, f32 strength, u32 2;
//! 2. u32 n (1…256), then n UTF-16 units of a name. Every sample stores
//!    `Default` and a NUL, so the name is skipped: the host names the preset
//!    after the FILE;
//! 3. u16 2, u16 count (the request's 2…16), count × (u16 output, u16 input),
//!    the Toning Curve, then count × u8 point flags (0 or 1);
//! 4. eight zero bytes, f32 radius, u32 method (3, Local Adaptation, in every
//!    sample; any other refuses by its number), two f32 that are not read;
//! 5. `hdra`, u32 6, f32 exposure, saturation, detail, shadow, highlight,
//!    gamma and vibrance, u8 smooth_edges (0 or 1), one u8 that is not read.
//!
//! A file that does not parse exactly is refused whole: each fixed field
//! names itself and its stored value, a short file names the field it ends
//! in, bytes after the last field are counted, and every f32 must be finite.
//! Files are capped at [`MAX_FILE_BYTES`] (a 16-point file with a 256-unit
//! name is under 700 bytes), checked before the bytes are read.
//!
//! # The curve's pair order and flags
//!
//! Each stored pair is (output, input) ([`curve_point`]), and a point flag of
//! 0 marks a corner and 1 a smooth point ([`CORNER_POINT`]); every sample's
//! identity curve, and every endpoint, carries 1. A recorded take measured
//! both (Photoshop 26.10.0). It loaded files written in this layout, every
//! value but the curve at the application's defaults, and rendered each beside
//! the same curve passed explicitly in the four readings (either pair order,
//! either flag polarity): only this reading matched, for the curves of the two
//! "High Contrast" samples and for one whose flags alternate between interior
//! points. Read this way, those two samples are S-curves.
//!
//! # What the import changes
//!
//! The answer is the arguments and a report, one line for each value the
//! arguments do not carry as stored: corner points are counted, because
//! Doctored's Toning Curve is smooth through every point. Nothing is clamped:
//! every value, gamma included, is imported as stored, and the ranges are the
//! request's own (`LocalAdaptation::parse`, the one implementation), whose
//! sentence is the refusal. Recorded takes (`hdt-gamma-85`, Photoshop
//! 26.10.0) measured files in this layout storing a gamma of 3.0 to 4.64
//! rendering unlike the file storing 2, unlike the file storing 1 and unlike
//! one another.
//!
//! A stored f32 becomes the f64 of its shortest decimal, so a value entered
//! as 1.15 reads 1.15, not the f32's 1.1499999761….
//!
//! The fields, their refusals and the report are `blood/hdr_toning_preset_file.blood`'s.

use serde_json::{json, Map, Value};

use crate::blood;
use crate::hdr_local_adaptation::LocalAdaptation;
use crate::native_stream::laid;

/// The largest preset file accepted, in bytes.
pub(crate) const MAX_FILE_BYTES: usize = 4096;

/// The refusal for a preset file of `len` bytes over `MAX_FILE_BYTES`.
pub(crate) fn too_large(len: usize) -> String {
    format!("hdr toning preset file is {len} bytes; the limit is {MAX_FILE_BYTES}")
}

/// A decoded file: `hdr_toning`'s arguments and the report (module doc).
pub(crate) struct Decoded {
    pub(crate) arguments: Map<String, Value>,
    pub(crate) report: Vec<String>,
}

/// A file's numbers as Blood reads them (`hdr_toning_preset_file.Stored`, which says what each is).
#[repr(C)]
#[derive(Default)]
pub struct Stored {
    strength: f32,
    radius: f32,
    exposure: f32,
    saturation: f32,
    detail: f32,
    shadow: f32,
    highlight: f32,
    gamma: f32,
    vibrance: f32,
    smooth_edges: u32,
    count: u32,
    corners: u32,
    curve: [[u16; 2]; 16],
}

/// A stored f32 as the f64 of its shortest decimal (module doc).
fn shortest(stored: f32) -> f64 {
    stored.to_string().parse().unwrap_or(f64::from(stored))
}

/// Decodes a `.hdt` file's `bytes` (module doc). `Err` is a lowercase
/// sentence naming why the file cannot be used. Never panics.
pub(crate) fn decode(bytes: &[u8]) -> Result<Decoded, String> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(too_large(bytes.len()));
    }
    let mut read = [Stored::default()];
    let report = laid(|report, refusal| blood::hdt_read(bytes, &mut read, report, refusal))?;
    let [read] = read;
    let curve = &read.curve[..read.count as usize];
    let arguments: Map<String, Value> = [
        ("method", json!("local_adaptation")),
        ("radius", json!(shortest(read.radius))),
        ("strength", json!(shortest(read.strength))),
        ("smooth_edges", json!(read.smooth_edges != 0)),
        ("gamma", json!(shortest(read.gamma))),
        ("exposure", json!(shortest(read.exposure))),
        ("detail", json!(shortest(read.detail))),
        ("shadow", json!(shortest(read.shadow))),
        ("highlight", json!(shortest(read.highlight))),
        ("vibrance", json!(shortest(read.vibrance))),
        ("saturation", json!(shortest(read.saturation))),
        ("toning_curve", json!(curve)),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value))
    .collect();
    LocalAdaptation::parse(&arguments)
        .map_err(|reason| format!("this hdr toning preset cannot be used: {reason}"))?;
    Ok(Decoded {
        arguments,
        report: report.texts(),
    })
}
