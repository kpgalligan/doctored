//! KERNEL: HDR Toning's Local Adaptation — the request, the
//! log range, the edge-aware base/detail split, the
//! per-pixel map, the Toning Curve's histogram and the post-render plan. Free
//! functions over linear RGB; the document adapter is `doc_hdr_toning`, the
//! request's other methods `hdr_toning`. Measured against Photoshop 26.10.0
//! at its defaults (`hdr-toning-564/take3`): it differs, 19.3 / 11.0
//! codes (max / mean, 8-bit scale) on the chart and 14.4 / 11.0 on the merged
//! bracket against a gate of 2 / 0.5, with Photoshop's controls other than
//! radius, strength, gamma and exposure at its own values; it ships as
//! declared.
//!
//! # The request
//!
//! `{"method":"local_adaptation", …}` with every key optional (defaults in
//! parentheses): `radius` 1…500 px (16), `strength` 0.1…4 (0.52),
//! `smooth_edges` (false), `gamma` 0.1…10 (1), `exposure` −5…5 stops (0),
//! `detail` −100…300 (30), `shadow` and `highlight` −100…100 (0), `vibrance`
//! −100…100 (0), `saturation` −100…100 (20) and `toning_curve`, 2–16
//! `[in, out]` points in 0…255 (the `curves` op's `rgb` list; the identity by
//! default). An unknown key and every out-of-range value refuse by name.
//!
//! # The map
//!
//! Each visible pixel (alpha > 0) has linear `c`, clamped to ≥ 0; `Yˢ` is
//! `LUMA·c` of the unclamped triple.
//!
//! 1. `Y = LUMA·c`, `ℓ = log2(max(Y, LOG_FLOOR))`. The range [`log_range`]
//!    is `low` (the 0.1 % alpha-weighted quantile of `ℓ`) and `span`
//!    (`max ℓ − low`, at least `MIN_SPAN_STOPS`). The black floor `F`
//!    (`FloorEvidence`): `ℓ₀` is the same quantile over the visible pixels
//!    that are not exactly black (every channel 0), and the band is those of
//!    them with `ℓ < ℓ₀ +` `FLOOR_BAND_STOPS`. When the band's pixels with a
//!    channel below zero carry at least `FLOOR_SHARE` of its weight, `F` is
//!    the alpha-weighted median of their `|Yˢ|`, read from 256 levels of
//!    `log2`, eight a stop up from `LOG_FLOOR`, at the level's centre, and it
//!    is kept when `2^(max ℓ)` is at least `FLOOR_TOP_SCALE`·κF (κ of
//!    step 5); otherwise `F = 0`.
//! 2. `t = clamp((ℓ − low)/span, 0, 1)`; `t′` the Toning Curve at `t`.
//! 3. `d = B(t′) − t′`, the guided base at the Radius
//!    (`sampling_presence::base_delta_in`, the same filter as Presence, Dehaze
//!    and Smart Sharpen), with an epsilon level of a step of `strength` stops
//!    (halved with Smooth Edges). Base `B = t′ + d`, detail `D = −d`.
//! 4. `L = (B − 1)·span·k + (1 + detail/100)·D·span + exposure`, with
//!    `k = min(1, DISPLAY_STOPS/span)/gamma`; `Y′ = 2^L`.
//! 5. `S = max(Yˢ, 0)` and the chroma weight `w = S²/(S² + (κF)²)`, κ =
//!    `FLOOR_CHROMA_SCALE`: `w = 0` at `S = 0`, and `w = 1` for `S > 0`
//!    when `F = 0`. `c′ = Y′·((1 − w) + w·c/Y)` (`c·Y′/Y` at `w = 1`; its
//!    luminance is `Y′` at every `w`), a neutral `Y′` for `Y = 0`; then
//!    Vibrance and Saturation (`adjust_color::Vibrance`, linear), then the
//!    caller's [`DisplayCurve`] (clip and encode).
//! 6. Shadow and Highlight: `ShadowsHighlights::sliders` on the encoded
//!    triple, guided by the encoded BASE luminance
//!    `2^((B − 1)·span·k + exposure)` clamped to 0…1, so the guide is the
//!    neighbourhood's tone rather than the pixel's own detail.
//!
//! # The black floor
//!
//! A pixel keeps its colour `c/Y` at its new luminance, and the map lifts the
//! bottom of the range the most, so a pixel whose channels are a capture's
//! black level and noise rather than light would come out a saturated
//! primary. A capture shows where that floor is: its black level and noise
//! push channels below zero there, while the darkest colours a scene holds
//! keep every channel at or above zero. So the floor is read from the
//! darkest stop of the range, and only when pixels below zero make up a real
//! share of it: a stray pixel, a sliver of colour outside the gamut or an
//! exact-black border sets no floor, and the median keeps a few large
//! outliers from setting its level. A pixel whose signed luminance is not
//! above zero holds no light and lifts as a neutral, as a black one does. The
//! floor lifts as a neutral grey, and a colour keeps more of its chroma the
//! further it lies above it: `w` is 0.06 at `2F`, a half at `κF` (`8F`) and
//! 0.98 at `7κF` (`56F`, about six stops up). A floor lies far under the
//! picture's light, so one is kept only when the range's top reaches `7κF`:
//! the fade never reaches the brightest colours, and a picture of a few
//! stops whose darkest stop is a colour outside the gamut (a field of one
//! saturated colour) sets none and keeps its colour. A picture of wider range
//! whose darkest stop is at least a quarter colour outside the gamut (a
//! render, a document converted to a narrower profile) does read that stop as
//! a floor, and its colours there fade over the six stops above it as a
//! capture's noise does. The tone (`Y`, `ℓ`, the range, the base and the
//! histogram) does not read `F`: only chroma fades. A document with no
//! channel below zero (every 8- and 16-bit source, every non-negative float)
//! has `F = 0` and keeps `c·Y′/Y` exactly. A float file whose noise was
//! clipped at zero before it arrived shows no floor and is mapped as before.
//!
//! The passes and the map are Blood's (`blood/hdr_local_adaptation.blood`), which has the constants
//! named above.

use serde_json::{Map, Value};

use crate::adjust_color::Vibrance;
use crate::adjust_curves::CurveLuts;
use crate::adjust_tone::ShadowsHighlights;
use crate::blood;
use crate::blood_host::{streamed, Hosted, Recolour, Stream};
use crate::filter_kernels::SampleRange;
use crate::hdr_toning::{encoder, in_runs, DisplayCurve};
use crate::job_control::JobContext;
use crate::precision_image::{filled, pixel_count};
use crate::precision_sampling::adoption_copy_bytes;
use crate::sampling_gaussian::CONTROLLED_JOB_WORK;
use crate::sampling_presence::{base_delta_in, base_plan, RADIUS_LIMIT};

/// The range histogram's levels, for the plan.
const RANGE_LEVELS: u64 = 65536;

/// The Toning Curve histogram's bins: one per 8-bit code of the curve editor.
const HISTOGRAM_BINS: usize = 256;

/// The request's largest `gamma` (module doc), a limit of Doctored's own: at
/// 10 the base's tones already fit in under one stop (`k` of step 4 is at
/// most `DISPLAY_STOPS/span/10`). A preset file's gamma is imported as stored
/// and refused above it (`hdr_toning_preset_file`). Recorded
/// takes (`hdt-gamma-85/take1` and `take2`, Photoshop 26.10.0) measured `.hdt`
/// files storing 3.0 to 4.64 rendering unlike the file storing 2, unlike the
/// file storing 1 and unlike one another.
const MAX_GAMMA: f64 = 10.0;

/// The point counts the request's `toning_curve` takes (module doc).
pub(crate) const TONING_CURVE_POINTS: std::ops::RangeInclusive<usize> = 2..=16;

/// The Local Adaptation request (module doc).
#[derive(Clone)]
pub(crate) struct LocalAdaptation {
    radius: f64,
    numbers: Numbers,
    /// `None` is the identity curve, skipped.
    curve: Option<CurveLuts>,
    /// Shadow and Highlight through `ShadowsHighlights::sliders`; `None` when
    /// both are 0.
    tone: Option<ShadowsHighlights>,
}

/// The request's numbers that Blood reads.
#[repr(C)]
#[derive(Clone)]
pub struct Numbers {
    strength: f64,
    gamma: f64,
    exposure: f64,
    detail: f64,
    /// Vibrance and Saturation as `adjust_color` parses them (the sliders
    /// over 100), built once.
    color: Vibrance,
    smooth_edges: u32,
}

/// One number key in `range`, its default when absent; a refusal names it.
fn number(
    object: &Map<String, Value>,
    key: &str,
    range: std::ops::RangeInclusive<f64>,
    default: f64,
    unit: &str,
) -> Result<f64, String> {
    let Some(value) = object.get(key) else {
        return Ok(default);
    };
    match value.as_f64() {
        Some(v) if v.is_finite() && range.contains(&v) => Ok(v),
        _ => Err(format!(
            "hdr toning {key} must be a number in {}…{}{unit}",
            range.start(),
            range.end()
        )),
    }
}

/// The Toning Curve: 2–16 `[in, out]` pairs, each value in 0…255, through
/// `CurveLuts::parse_precision` as the `curves` op's `rgb` list. `None` for
/// the identity.
fn toning_curve(value: &Value) -> Result<Option<CurveLuts>, String> {
    let refusal =
        || "hdr toning toning_curve must be 2 to 16 [in, out] points in 0…255".to_string();
    let points = value.as_array().ok_or_else(refusal)?;
    if !TONING_CURVE_POINTS.contains(&points.len()) {
        return Err(refusal());
    }
    for point in points {
        let pair = point.as_array().ok_or_else(refusal)?;
        let inside = |v: &Value| v.as_f64().is_some_and(|v| (0.0..=255.0).contains(&v));
        if pair.len() != 2 || !pair.iter().all(inside) {
            return Err(refusal());
        }
    }
    let mut params = Map::new();
    params.insert("rgb".into(), value.clone());
    let luts = CurveLuts::parse_precision(&params).ok_or_else(|| {
        "hdr toning toning_curve needs at least two points with different inputs".to_string()
    })?;
    Ok((!luts.is_identity()).then_some(luts))
}

impl LocalAdaptation {
    /// The request's keys besides `method` (module doc).
    pub(crate) fn parse(object: &Map<String, Value>) -> Result<Self, String> {
        const KEYS: [&str; 12] = [
            "method",
            "radius",
            "strength",
            "smooth_edges",
            "gamma",
            "exposure",
            "detail",
            "shadow",
            "highlight",
            "vibrance",
            "saturation",
            "toning_curve",
        ];
        if let Some(key) = object.keys().find(|k| !KEYS.contains(&k.as_str())) {
            return Err(format!(
                "\"{key}\" is not an argument of hdr toning's local_adaptation method"
            ));
        }
        let smooth_edges = match object.get("smooth_edges") {
            None => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err("hdr toning smooth_edges must be true or false".into()),
        };
        let vibrance = number(object, "vibrance", -100.0..=100.0, 0.0, "")?;
        let saturation = number(object, "saturation", -100.0..=100.0, 20.0, "")?;
        let shadow = number(object, "shadow", -100.0..=100.0, 0.0, "")?;
        let highlight = number(object, "highlight", -100.0..=100.0, 0.0, "")?;
        let mut color = Map::new();
        color.insert("vibrance".into(), Value::from(vibrance / 100.0));
        color.insert("saturation".into(), Value::from(saturation / 100.0));
        let color =
            Vibrance::parse(&color).ok_or("hdr toning vibrance or saturation is out of range")?;
        Ok(Self {
            radius: number(object, "radius", 1.0..=500.0, 16.0, " pixels")?,
            numbers: Numbers {
                strength: number(object, "strength", 0.1..=4.0, 0.52, "")?,
                gamma: number(object, "gamma", 0.1..=MAX_GAMMA, 1.0, "")?,
                exposure: number(object, "exposure", -5.0..=5.0, 0.0, " stops")?,
                detail: number(object, "detail", -100.0..=300.0, 30.0, "")?,
                color,
                smooth_edges: u32::from(smooth_edges),
            },
            curve: object
                .get("toning_curve")
                .map(toning_curve)
                .transpose()?
                .flatten(),
            tone: (shadow != 0.0 || highlight != 0.0)
                .then(|| ShadowsHighlights::sliders(shadow, highlight, 0.0)),
        })
    }

    /// The guided filter's box half-width: the Radius rounded, at most
    /// `sampling_presence::RADIUS_LIMIT` (192), where its sigma reaches
    /// `sampling_denoise::plan_bounded`'s limit. A Radius above 192 runs at
    /// 192 — a recorded decision, not a refusal, so the full 1…500 range
    /// stays enterable.
    pub(crate) fn guided_radius(&self) -> u32 {
        (self.radius.round() as u32).clamp(1, RADIUS_LIMIT)
    }

    /// The guided filter's epsilon level on the `t` scale: a step of
    /// `strength` stops is `strength/span` there, halved with Smooth Edges
    /// (`blood/hdr_local_adaptation.blood`).
    pub(crate) fn epsilon_level(&self, span: f32) -> f64 {
        let mut out = 0.0;
        blood::local_epsilon_level(std::slice::from_ref(&self.numbers), span, &mut out);
        out
    }

    /// The Toning Curve as Blood takes it: the points and the second derivatives of its red spline
    /// and of its composite one, all empty for the identity.
    fn splines(&self) -> Splines<'_> {
        self.curve
            .as_ref()
            .and_then(CurveLuts::splines)
            .map_or((&[], &[], &[], &[]), |[red, _, _, all]| {
                (&red.points, &red.m, &all.points, &all.m)
            })
    }
}

type Splines<'a> = (&'a [[f64; 2]], &'a [f64], &'a [[f64; 2]], &'a [f64]);

/// The log range (module doc, step 1).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct LogRange {
    pub low: f32,
    pub span: f32,
    /// `ℓ₀`, the black floor's band starts from it (module doc, step 1).
    pub floor_low: f32,
    /// `max ℓ`, the top a black floor must lie under (module doc, step 1).
    pub high: f32,
}

/// The module doc's range from two fresh passes over the pixels
/// (`blood/hdr_local_adaptation.blood`).
pub(crate) fn log_range<I: Iterator<Item = [f32; 4]>>(
    pixels: impl Fn() -> I,
) -> Result<LogRange, String> {
    let mut range = LogRange::default();
    let stream = streamed(pixels);
    let host = Hosted::<Stream>::new(&stream);
    let answer = blood::local_log_range(&mut range, host.context());
    host.settle(answer)?;
    Ok(range)
}

/// What [`adapt`] keeps for the map pass: the range, the base delta `d` per
/// pixel in raster order, and the black floor `F` (0 for none).
pub(crate) struct Adapted {
    pub(crate) range: LogRange,
    pub(crate) delta: Vec<f32>,
    pub(crate) floor: f32,
}

/// The range pass, then the `(t′, α)` plane with the black floor's evidence,
/// then the guided pass over the plane at [`LocalAdaptation::guided_radius`]
/// in `SampleRange::Unit` (`t′` is in 0…1) with the work ceiling `cap`; the
/// plane is dropped before this returns. `pixels` yields the linear plane in
/// raster order on each call.
pub(crate) fn adapt<I: Iterator<Item = [f32; 4]>>(
    la: &LocalAdaptation,
    pixels: impl Fn() -> I,
    dimensions: (u32, u32),
    cap: u64,
    job: JobContext<'_>,
) -> Result<Adapted, String> {
    let range = log_range(&pixels)?;
    job.check()?;
    job.range(0.0, 0.2).report(1.0, 5)?;
    let mut plane: Vec<[f32; 2]> = filled(pixel_count(dimensions.0, dimensions.1)?, [0.0; 2])?;
    let (mut count, mut floor) = (0, 0.0);
    let (red, red_m, all, all_m) = la.splines();
    let stream = streamed(&pixels);
    let host = Hosted::<Stream>::new(&stream);
    let answer = blood::local_plane(
        red,
        red_m,
        all,
        all_m,
        std::slice::from_ref(&range),
        &mut plane,
        &mut count,
        &mut floor,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    if plane.len() != count {
        job.check()?;
        return Err("hdr toning read a plane of the wrong size".into());
    }
    let delta = base_delta_in(
        |i| {
            let [t, alpha] = plane[i];
            [t, t, t, alpha]
        },
        dimensions,
        la.guided_radius(),
        la.epsilon_level(range.span),
        cap,
        &SampleRange::Unit,
        job.range(0.2, 1.0),
    )?;
    drop(plane);
    Ok(Adapted {
        range,
        delta,
        floor,
    })
}

/// LINEAR pixels as ENCODED ones in [0, 1] (module doc, steps 1–6), each alpha kept; they are
/// the plane [`adapt`] read, in raster order.
pub(crate) fn map_pixels<'a>(
    la: &'a LocalAdaptation,
    adapted: &'a Adapted,
    curve: &'a dyn DisplayCurve,
    pixels: impl Iterator<Item = [f32; 4]> + 'a,
) -> impl Iterator<Item = [f32; 4]> + 'a {
    let (red, red_m, all, all_m) = la.splines();
    let encode = encoder(curve);
    in_runs(pixels, move |first, run| {
        let host = Hosted::<Recolour>::new(&encode);
        let end = adapted.delta.len().min(first + run.len());
        let answer = blood::local_map_run(
            std::slice::from_ref(&la.numbers),
            red,
            red_m,
            all,
            all_m,
            la.tone.as_slice(),
            std::slice::from_ref(&adapted.range),
            adapted.floor,
            &adapted.delta[first.min(end)..end],
            run,
            host.context(),
        );
        host.settle(answer)
            .expect("a display curve refuses nothing");
    })
}

/// The Toning Curve's histogram (module doc, step 1's range): 256
/// alpha-weighted bins of `round(255·t)`, `t` clamped and taken BEFORE the
/// curve (the editor draws the curve over its own input), and the range whose
/// ends are the axis' stops.
pub(crate) fn histogram<I: Iterator<Item = [f32; 4]>>(
    pixels: impl Fn() -> I,
) -> Result<([f64; HISTOGRAM_BINS], LogRange), String> {
    let (mut bins, mut range) = ([0.0; HISTOGRAM_BINS], LogRange::default());
    let stream = streamed(pixels);
    let host = Hosted::<Stream>::new(&stream);
    let answer = blood::local_histogram(&mut bins, &mut range, host.context());
    host.settle(answer)?;
    Ok((bins, range))
}

/// The kernel's peak AFTER the render over a `width` × `height` canvas, with
/// the linear plane (16 B/px) held throughout: the larger of the guided stage
/// (the 8 B/px `(t′, α)` plane beside `sampling_presence::base_plan` at the
/// guided radius, under no work ceiling, `CONTROLLED_JOB_WORK`) and the map
/// stage (the 4 B/px delta beside the 8 B/px u16 output and its tiling,
/// `adoption_copy_bytes`); then the range histogram and 256 levels (the
/// Toning Curve's bins, or the black floor's histogram in the plane pass).
pub(crate) fn plan_bytes(la: &LocalAdaptation, width: u32, height: u32) -> Result<u64, String> {
    let overflow = || "hdr toning working-memory calculation overflow".to_string();
    let count = pixel_count(width, height)? as u64;
    let (guided, _) = base_plan((width, height), la.guided_radius(), CONTROLLED_JOB_WORK)?;
    let guided_stage = count
        .checked_mul(8)
        .and_then(|bytes| bytes.checked_add(guided))
        .ok_or_else(overflow)?;
    let map_stage = count
        .checked_mul(4 + 8)
        .and_then(|bytes| bytes.checked_add(adoption_copy_bytes((width, height)).ok()?))
        .ok_or_else(overflow)?;
    count
        .checked_mul(16)
        .and_then(|linear| linear.checked_add(guided_stage.max(map_stage)))
        .and_then(|bytes| bytes.checked_add(RANGE_LEVELS * 8))
        .and_then(|bytes| bytes.checked_add(HISTOGRAM_BINS as u64 * 8))
        .ok_or_else(overflow)
}
