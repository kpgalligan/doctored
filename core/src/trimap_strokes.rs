//! Categorical trimap painting for an explicitly supplied 0/128/255 plane.
//! A round-cap stroke labels pixel centers whose distance from any polyline
//! segment is <= radius. There is no antialias coverage or compositing: the last
//! stroke wins, and Unknown deliberately removes a prior known constraint.
//!
//! This constructor does not infer a trimap from alpha or enable a matting
//! candidate. Geometry is preflighted before output allocation: the sum of all
//! clipped segment-box areas is capped, including repeated/overlapping visits.
//! That is the actual loop work rather than only the final affected area.
//!
//! Explicit base labels only; no alpha initializer is inferred. Typed strict JSON, point/stroke
//! caps, aggregate segment-box work admission and cooperative cancellation precede atomic
//! caller-buffer publication.
//!
//! The segments and the painting are Blood's (`blood/trimap_strokes.blood`); the strokes' JSON and its
//! checks are here.

use crate::{blood, doc::MAX_PIXELS, job_control::JobContext};
use serde::Deserialize;

pub(crate) const MAX_JSON_BYTES: usize = 4 * 1024 * 1024;
pub(crate) const MAX_STROKES: usize = 256;
pub(crate) const MAX_STROKE_POINTS: usize = 8192;
pub(crate) const MAX_POINTS: usize = 65_536;
pub(crate) const MAX_VISITS: u64 = 64_000_000;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Label {
    Background,
    Unknown,
    Foreground,
}
impl Label {
    fn byte(self) -> u8 {
        match self {
            Self::Background => 0,
            Self::Unknown => 128,
            Self::Foreground => 255,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stroke {
    label: Label,
    radius: f64,
    points: Vec<[f64; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    version: u32,
    width: u32,
    height: u32,
    strokes: Vec<Stroke>,
}

pub(crate) fn pixel_count(width: u32, height: u32) -> Result<usize, String> {
    let n = u64::from(width) * u64::from(height);
    if width == 0 || height == 0 || n > MAX_PIXELS {
        return Err("trimap dimensions must be nonzero and fit the canvas pixel limit".into());
    }
    Ok(n as usize)
}

pub(crate) fn scratch_bytes(n: usize, json_bytes: usize) -> u64 {
    // The JSON multiplier covers the owned text and typed deserialization,
    // including vector growth before malformed/oversized point lists refuse.
    // The fixed allowance covers the bounded segment plan and parser overhead.
    n as u64 + json_bytes as u64 * 8 + 16 * 1024 * 1024
}

/// A stroke's segment as Blood keeps it: its round-capped line and its box on the canvas.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Segment {
    pub origin: [f64; 2],
    pub vector: [f64; 2],
    pub inverse_length_squared: f64,
    pub radius_squared: f64,
    /// Left, top, right and bottom.
    pub bounds: [usize; 4],
}
impl Segment {
    pub(crate) fn new(a: [f64; 2], b: [f64; 2], radius: f64, width: u32, height: u32) -> Self {
        let mut out = [Self::default()];
        blood::trimap_segment(&a, &b, radius, width, height, &mut out);
        out[0]
    }

    pub(crate) fn visits(&self) -> u64 {
        ((self.bounds[2] - self.bounds[0]) * (self.bounds[3] - self.bounds[1])) as u64
    }

    /// Gives the segment's pixels `value` in a mask of `width`, polling at each row and in it.
    pub(crate) fn stamp(
        &self,
        width: u32,
        value: bool,
        mask: &mut [bool],
        job: JobContext<'_>,
    ) -> Result<(), String> {
        let segment = std::slice::from_ref(self);
        let host = blood::host(&job);
        blood::finished(blood::segment_stamp(
            segment,
            width as usize,
            value,
            mask,
            host,
        ))
    }
}

pub(crate) fn apply_strokes(
    input: &[u8],
    width: u32,
    height: u32,
    json: &str,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    let n = pixel_count(width, height)?;
    if input.len() != n || json.len() > MAX_JSON_BYTES {
        return Err("trimap input length or 4 MiB stroke payload limit exceeded".into());
    }
    job.reserve(scratch_bytes(n, json.len()))?;
    match blood::trimap_check(input, blood::host(&job)) {
        3 => return Err("trimap contains a noncategorical label; use only 0, 128 or 255".into()),
        answer => blood::finished(answer)?,
    }
    job.report(0.1, 2)?;
    let payload: Payload =
        serde_json::from_str(json).map_err(|e| format!("invalid trimap strokes: {e}"))?;
    if payload.version != 1 || payload.width != width || payload.height != height {
        return Err("trimap stroke version or canvas dimensions do not match".into());
    }
    if payload.strokes.len() > MAX_STROKES {
        return Err("trimap has more than 256 strokes".into());
    }
    let mut points = 0usize;
    let mut visits = 0u64;
    let mut plan = Vec::new();
    let mut labels = Vec::new();
    for stroke in &payload.strokes {
        job.check()?;
        points += stroke.points.len();
        if stroke.points.is_empty()
            || stroke.points.len() > MAX_STROKE_POINTS
            || points > MAX_POINTS
        {
            return Err(
                "trimap permits 1–8192 points per stroke and 65536 points per request".into(),
            );
        }
        if !stroke.radius.is_finite()
            || !(0.5..=512.0).contains(&stroke.radius)
            || stroke
                .points
                .iter()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > 100_000.0)
        {
            return Err(
                "trimap radius must be 0.5–512 and finite coordinates within ±100000".into(),
            );
        }
        let start = plan.len();
        plan.resize(start + stroke.points.len(), Segment::default());
        let mut count = 0;
        match blood::trimap_plan(
            &stroke.points,
            stroke.radius,
            width,
            height,
            MAX_VISITS,
            &mut visits,
            &mut plan[start..],
            &mut count,
            blood::host(&job),
        ) {
            3 => return Err("trimap strokes exceed 64 million segment-box pixel visits; shorten strokes or reduce the radius".into()),
            answer => blood::finished(answer)?,
        }
        plan.truncate(start + count);
        labels.resize(plan.len(), stroke.label.byte());
    }
    job.report(0.2, 2)?;
    let mut output = vec![0; n];
    blood::finished(blood::trimap_paint(
        input,
        width as usize,
        &plan,
        &labels,
        visits,
        &mut output,
        blood::host(&job),
    ))?;
    Ok(output)
}
