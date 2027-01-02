//! Radiance RGBE (`.hdr`): the pure inspect / decode / encode SEAM for the
//! 32-bit float document, over the `image` crate's codec.
//!
//! # The boundary
//!
//! As with `tiff_float` and `exr_float`, this module reads and writes the
//! container and decides nothing about what a sample means: `float_io` owns
//! the profile a `PRIMARIES=` line becomes and what `EXPOSURE=` and
//! `COLORCORR=` are told to the user. Both are REPORTED in the plan and
//! applied nowhere.
//!
//! # What is read
//!
//! A file starting `#?RADIANCE` or `#?RGBE`, `FORMAT=32-bit_rle_rgbe` (or no
//! FORMAT line, which is the same format), the standard `-Y H +X W`
//! orientation, flat or run-length encoded scanlines in either the new or the
//! old scheme. Each pixel is four bytes — three mantissas and a shared
//! exponent — and decodes to `m · 2^(e − 136)` per channel, zero when `e` is
//! 0. There is no alpha and no negative value in the format.
//!
//! Refused by name, before the codec is asked: any other FORMAT (`xyze` is
//! CIE XYZ, which would need a conversion this slice does not make) and any
//! other orientation (the codec has no reader for the seven others).
//!
//! # What is written
//!
//! `HdrEncoder`'s bytes — new-scheme RLE for widths 8…32768, flat otherwise —
//! with ONE header line spliced in before the blank line that ends the
//! header: `PRIMARIES=` and the eight xy numbers, red green blue white, which
//! is how the format states the space its RGB is in. The encoder takes the
//! largest channel's exponent and truncates each mantissa, so a round trip is
//! within one mantissa step (1/256 of the largest channel's power of two).
//!
//! The walk of the header, the plan, the codec's calls and where the line goes are Blood's (`blood/radiance_hdr.blood`,
//! through `codecs_float`); the sentences that quote the header are made, and the numbers' text is read and written, here.

use std::io::Write;

use crate::blood;
use crate::blood_host::refusable;
use crate::cancel_io::{settle, Polled};
use crate::codecs::{bytes_of, bytes_of_mut};
use crate::codecs_float::{radiance_written, Radiance};
use crate::exr_float::Chromaticities;
use crate::job_control::JobContext;
use crate::precision_image::filled;

/// The one pixel format this seam reads and writes.
const FORMAT_RGBE: &str = "32-bit_rle_rgbe";

/// True when `bytes` start with either Radiance signature.
pub fn is_radiance(bytes: &[u8]) -> bool {
    let mut found = false;
    blood::is_radiance(bytes, &mut found);
    found
}

/// What a Radiance file's header says, before a scanline is read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadiancePlan {
    pub width: u32,
    pub height: u32,
    /// The `PRIMARIES=` line; `None` when the file has none.
    pub primaries: Option<Chromaticities>,
    /// The product of the file's `EXPOSURE=` lines. Reported, not applied.
    pub exposure: Option<f32>,
    /// The product of the file's `COLORCORR=` lines. Reported, not applied.
    pub color_correction: Option<[f32; 3]>,
    /// A byte plane for the codec plus the f32 plane a decode returns. The codec
    /// fills that one itself, so a decode holds half of this.
    pub scratch_bytes: u64,
}

fn problem(category: &str, label: &str, error: impl std::fmt::Display) -> String {
    format!("Radiance HDR {category} for {label}: {error}")
}

/// The refusals the codec would word without naming the element, and the
/// `PRIMARIES=` line it does not parse.
fn header_checks(bytes: &[u8], label: &str) -> Result<Option<Chromaticities>, String> {
    let (mut start, mut end) = (0, 0);
    let answer = blood::radiance_header(bytes, &mut start, &mut end);
    let text = String::from_utf8_lossy(&bytes[start..end]);
    match answer {
        blood::DONE => return Ok(None),
        3 => return Err(problem("decode", label, "the header never ends")),
        4 => {
            return Err(problem(
                "format",
                label,
                format!("the pixel format {text} is unavailable; {FORMAT_RGBE} is supported"),
            ))
        }
        5 => {
            return Err(problem(
                "format",
                label,
                format!(
                    "the orientation \"{text}\" is unavailable; -Y height +X width is supported"
                ),
            ))
        }
        _ => {}
    }
    let numbers: Vec<f32> = text
        .split_whitespace()
        .filter_map(|number| number.parse::<f32>().ok())
        .filter(|number| number.is_finite())
        .collect();
    if numbers.len() != 8 || text.split_whitespace().count() != 8 {
        return Err(problem(
            "format",
            label,
            "PRIMARIES must state eight numbers: red, green, blue and white as x y pairs",
        ));
    }
    Ok(Some(std::array::from_fn(|i| {
        [numbers[i * 2], numbers[i * 2 + 1]]
    })))
}

/// [`RadiancePlan`] as it crosses (`radiance_hdr.Plan`): bit 0 of `stated` is for the exposure, bit 1 for the correction.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct RadianceRecord {
    width: u32,
    height: u32,
    stated: u32,
    exposure: f32,
    color_correction: [f32; 3],
    scratch_bytes: u64,
}

/// The checks of the header, and the plan of a file that is opened in `held`.
fn planned(
    bytes: &[u8],
    held: &mut Radiance<'_>,
    label: &str,
    limit: u64,
) -> Result<RadiancePlan, String> {
    if !is_radiance(bytes) {
        return Err(problem("format", label, "input is not a Radiance HDR file"));
    }
    let primaries = header_checks(bytes, label)?;
    let mut plan = [RadianceRecord::default()];
    held.walked(|radiance| {
        refusable(|refusal| {
            blood::radiance_plan(radiance, bytes, label.as_bytes(), limit, &mut plan, refusal)
        })
    })?;
    let [plan] = plan;
    Ok(RadiancePlan {
        width: plan.width,
        height: plan.height,
        primaries,
        exposure: (plan.stated & 1 != 0).then_some(plan.exposure),
        color_correction: (plan.stated & 2 != 0).then_some(plan.color_correction),
        scratch_bytes: plan.scratch_bytes,
    })
}

/// Header-only inspection. Allocates no pixels.
pub fn inspect(bytes: &[u8], label: &str) -> Result<RadiancePlan, String> {
    planned(bytes, &mut Radiance::new(bytes), label, u64::MAX)
}

/// Decodes a Radiance file whose plan costs at most `limit` scratch bytes:
/// the plan and `width * height * 3` RGB samples, row 0 = top.
pub fn decode(bytes: &[u8], label: &str, limit: u64) -> Result<(RadiancePlan, Vec<f32>), String> {
    let mut held = Radiance::new(bytes);
    let plan = planned(bytes, &mut held, label, limit)?;
    let mut samples = filled(plan.width as usize * plan.height as usize * 3, 0.0)?;
    held.walked(|radiance| {
        let samples = bytes_of_mut(&mut samples);
        refusable(|refusal| blood::radiance_decode(radiance, label.as_bytes(), samples, refusal))
    })?;
    Ok((plan, samples))
}

/// Writes `rgb` (`width * height * 3` samples, row 0 = top) as a Radiance
/// RGBE file declaring `primaries`: `HdrEncoder`'s bytes with one
/// `PRIMARIES=` header line spliced in (module doc).
pub fn encode(
    width: u32,
    height: u32,
    rgb: &[f32],
    primaries: Chromaticities,
) -> Result<Vec<u8>, String> {
    encode_polled(width, height, rgb, primaries, JobContext::NONE)
}

/// [`encode`] through `cancel_io::Polled`: `HdrEncoder` writes each scanline
/// as it is encoded, so `job` is polled throughout; a cancel answers exactly
/// `operation cancelled`.
pub(crate) fn encode_polled(
    width: u32,
    height: u32,
    rgb: &[f32],
    primaries: Chromaticities,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    refusable(|refusal| blood::radiance_encodes(width, height, rgb.len(), refusal))?;
    let mut out = Vec::new();
    let encoded = encode_into(&mut Polled::new(&mut out, job), width, height, rgb);
    settle(job, encoded)?;
    // The header ends at its first blank line; the new line goes before it.
    let (mut blank, mut found) = (0, false);
    blood::radiance_blank(&out, &mut blank, &mut found);
    if !found {
        return Err("Radiance HDR encode failed: the encoder wrote no header".into());
    }
    let numbers: Vec<String> = primaries
        .iter()
        .flatten()
        .map(|value| value.to_string())
        .collect();
    let line = format!("PRIMARIES= {}\n", numbers.join(" "));
    out.splice(blank + 1..blank + 1, line.bytes());
    Ok(out)
}

/// The codec's own file, of samples that are as many as they should be.
pub(crate) fn encode_into(
    out: &mut impl Write,
    width: u32,
    height: u32,
    rgb: &[f32],
) -> Result<(), String> {
    radiance_written(out, |sink| {
        refusable(|refusal| blood::radiance_encode(width, height, bytes_of(rgb), sink, refusal))
    })
    .map(drop)
}
