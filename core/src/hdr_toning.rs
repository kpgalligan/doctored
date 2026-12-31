//! KERNEL: Image ▸ Adjustments ▸ HDR Toning… — the request,
//! the three GLOBAL methods, the plane statistics they read and the
//! post-render memory plan. Free functions over linear RGB triples; the
//! document adapters are `doc_hdr_toning`. Local Adaptation (the fourth
//! method, spatial, phase 4b) parses here into [`HdrRequest::Local`] and is
//! the `hdr_local_adaptation` kernel.
//!
//! # The request
//!
//! JSON, read by hand so an unknown key refuses:
//! `{"method":"exposure_gamma","exposure":f,"gamma":f}` (exposure in −20…20
//! stops, gamma 0.01…9.99, defaults 0 and 1 — `adjust_tone::Exposure::parse`'s
//! own ranges, read through it), `{"method":"highlight_compression"}`,
//! `{"method":"equalize_histogram"}` and `{"method":"local_adaptation", …}`
//! (its keys and ranges are `hdr_local_adaptation`'s module doc).
//!
//! # The maps
//!
//! Each map takes a LINEAR triple in the document's primaries and answers an
//! ENCODED triple in [0, 1] (the document profile's own forward curve, the
//! caller's [`DisplayCurve`]); alpha never passes through a map. These are the
//! declared default members of the Photoshop take
//! (`scripts/photoshop-probe/hdr_toning_564_take.py`):
//!
//! * **Exposure and Gamma (EG-LIN)** — `adjust_tone::Exposure::apply_linear`
//!   per channel (gain `2^exposure`, no pedestal, the reciprocal power
//!   `1/gamma`, `adjust_tone::Exposure`'s direction), then the clip and the
//!   curve. Measured against Photoshop 26.10.0 (`hdr-toning-564/take3`;
//!   max / mean codes at 8-bit scale, chart and merged bracket, gate 2 / 0.5):
//!   (0, 1) matches (0.02 / 0.002); (+1.5, 1.8) misses by up to 117 / 54 and
//!   (−2, 0.6) by up to 108 / 54. Highlight Compression misses (85 / 5.4,
//!   21 / 1.9) and Equalize Histogram misses (70 / 16, 21 / 13). No fitted
//!   family met the gate on the held-out merged rows, so these members ship
//!   as declared, their numbers pinned by `float_hdr_toning_photoshop.rs`.
//! * **Highlight Compression (HC-RW)** — the extended Reinhard curve
//!   (`float_document::ToneMap::Reinhard`) per channel with its white point the
//!   image's largest RGB sample, held to [1, `FLOAT_RANGE_MAX`]: the brightest
//!   sample lands exactly at white and nothing clips. An image whose samples
//!   are all at or below 1 has white 1, which is then the clip's own curve
//!   bent below 1 — the method always compresses.
//! * **Equalize Histogram (EH-LOGSUM)** — one `equalize::Histogram` of 65536
//!   levels over every R, G and B sample's `log2(max(v, 2⁻²⁰))`, spread
//!   linearly over the image's own log range, each sample weighted by its
//!   alpha (alpha 0 adds nothing). The table's `lut / 65535` IS the encoded
//!   value of each channel: equalization spreads the image's log tones over
//!   the whole output range, so it is the output curve itself. With fewer
//!   than two occupied levels there is nothing to spread and every sample
//!   maps through the clip and the curve.
//!
//! # Two passes, no buffer
//!
//! Equalize Histogram needs the log range before any sample can be binned,
//! so [`analyse`] takes a source it can read again — `pixels` returns a fresh
//! iterator over the rendered runs on each call — and makes a range pass and
//! then a histogram pass. No per-sample buffer exists, so [`plan_bytes`]
//! counts none for the global methods; Local Adaptation's guided pass holds
//! its own planes (`hdr_local_adaptation::plan_bytes`).
//!
//! The passes and the maps are Blood's (`blood/hdr_toning.blood`).

use serde_json::{Map, Value};

use crate::adjust_tone::Exposure;
use crate::blood;
use crate::blood_host::{streamed, Hosted, Recolour, Stream};
use crate::hdr_local_adaptation::{self, LocalAdaptation};
use crate::precision_image::{pixel_count, BOOKKEEPING_BYTES};
use crate::precision_sampling::{adoption_copy_bytes, float_adoption_copy_bytes};

/// The feature's own allowance per canvas pixel on top of the stage terms
/// [`plan_bytes`] states: allocator rounding of the tiled planes, the
/// transient iterator state the terms do not name, and the display
/// preparation and publication inside the same measured call. Held to the
/// house rule by `scripts/stack-admission/measure.py`'s tone cases (gate
/// M-tone, a Release app at 24 MP, three runs): the 16-bit source's peak of
/// 965,067,472 bytes needs ⌈1.25 ×⌉ = 1,206,334,340, and 11 is the smallest
/// integer that passes it (10 does not; the 8-bit source needs 8). A miss
/// raises this constant, never a shared one.
pub(crate) const HDR_TONING_MARGIN_BYTES_PER_PIXEL: u64 = 11;

/// The equalization's level count: the 16-bit output's own code count.
const LEVELS: usize = 65536;

/// The heap the Equalize Histogram statistics hold: the f64 bins and the u16
/// table beside them.
const HISTOGRAM_BYTES: u64 = (LEVELS as u64) * (8 + 2);

/// One parsed HDR Toning request: a global method, or Local Adaptation.
pub(crate) enum HdrRequest {
    Global(HdrMethod),
    Local(Box<LocalAdaptation>),
}

/// One parsed global HDR Toning method.
#[derive(Clone)]
pub(crate) enum HdrMethod {
    ExposureGamma(Exposure),
    HighlightCompression,
    EqualizeHistogram,
}

/// The method's wire name — the request's `method`.
fn method_name(method: &HdrMethod) -> &'static str {
    match method {
        HdrMethod::ExposureGamma(_) => "exposure_gamma",
        HdrMethod::HighlightCompression => "highlight_compression",
        HdrMethod::EqualizeHistogram => "equalize_histogram",
    }
}

/// The module doc's request. `Err` names what is wrong: not JSON, not an
/// object, no or an unknown `method`, a key the method does not take, and a
/// value outside its range (Local Adaptation's are
/// `LocalAdaptation::parse`'s).
pub(crate) fn parse(json: &str) -> Result<HdrRequest, String> {
    let value: Value = serde_json::from_str(json)
        .map_err(|e| format!("hdr toning request is not valid JSON: {e}"))?;
    let object = value
        .as_object()
        .ok_or("an hdr toning request must be a JSON object")?;
    let name = object
        .get("method")
        .and_then(Value::as_str)
        .ok_or("an hdr toning request requires a \"method\" name")?;
    let method = match name {
        "exposure_gamma" => HdrMethod::ExposureGamma(exposure(object)?),
        "highlight_compression" => HdrMethod::HighlightCompression,
        "equalize_histogram" => HdrMethod::EqualizeHistogram,
        "local_adaptation" => {
            return Ok(HdrRequest::Local(Box::new(LocalAdaptation::parse(
                object,
            )?)))
        }
        other => {
            return Err(format!(
                "hdr toning method \"{other}\" is not one of equalize_histogram, exposure_gamma, highlight_compression or local_adaptation"
            ))
        }
    };
    for key in object.keys() {
        let admitted = key == "method"
            || (matches!(method, HdrMethod::ExposureGamma(_))
                && (key == "exposure" || key == "gamma"));
        if !admitted {
            return Err(format!(
                "\"{key}\" is not an argument of hdr toning's {} method",
                method_name(&method)
            ));
        }
    }
    Ok(HdrRequest::Global(method))
}

/// Exposure and Gamma's two values through `Exposure::parse`, each checked
/// alone first so a refusal names the one out of range.
fn exposure(object: &Map<String, Value>) -> Result<Exposure, String> {
    let alone = |key: &str| {
        let mut map = Map::new();
        if let Some(value) = object.get(key) {
            map.insert(key.into(), value.clone());
        }
        Exposure::parse(&map)
    };
    alone("exposure").ok_or("hdr toning exposure must be a number in -20…20 stops")?;
    alone("gamma").ok_or("hdr toning gamma must be a number in 0.01…9.99")?;
    let mut map = Map::new();
    for key in ["exposure", "gamma"] {
        if let Some(value) = object.get(key) {
            map.insert(key.into(), value.clone());
        }
    }
    Exposure::parse(&map).ok_or_else(|| "hdr toning exposure or gamma is out of range".into())
}

/// The document profile's forward curve, as the caller builds it: a LINEAR
/// triple clipped to [0, 1] and encoded (`FloatPolicy::encode_sdr` under the
/// clip map). The kernel holds no curve code of its own; it hands over a run at a time.
pub(crate) trait DisplayCurve {
    fn encode(&self, rgb: [f32; 3]) -> [f32; 3];
}

/// What a method reads of the whole plane before it maps a pixel, as Blood holds it: the largest
/// RGB sample, and Equalize Histogram's log range where `equalized` is not 0.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Statistics {
    pub max: f32,
    pub low: f32,
    pub span: f32,
    pub equalized: u32,
}

/// [`Statistics`] with Equalize Histogram's table, empty for the other methods.
pub(crate) struct PlaneStats {
    pub(crate) statistics: Statistics,
    pub(crate) table: Vec<u16>,
}

/// The method as Blood takes it: its code and Exposure and Gamma's op.
fn coded(method: &HdrMethod) -> (i32, &[Exposure]) {
    match method {
        HdrMethod::ExposureGamma(exposure) => (0, std::slice::from_ref(exposure)),
        HdrMethod::HighlightCompression => (1, &[]),
        HdrMethod::EqualizeHistogram => (2, &[]),
    }
}

/// The statistics `method` reads (module doc), from fresh passes over the
/// pixels: none for Exposure and Gamma, the largest RGB sample for Highlight
/// Compression, the log range and then the weighted log histogram for
/// Equalize Histogram. A sample with alpha 0 never counts.
pub(crate) fn analyse<I: Iterator<Item = [f32; 4]>>(
    method: &HdrMethod,
    pixels: impl Fn() -> I,
) -> Result<PlaneStats, String> {
    let mut statistics = Statistics::default();
    let mut table = match method {
        HdrMethod::EqualizeHistogram => vec![0; LEVELS],
        _ => Vec::new(),
    };
    let stream = streamed(pixels);
    let host = Hosted::<Stream>::new(&stream);
    let answer = blood::tone_analyse(coded(method).0, &mut table, &mut statistics, host.context());
    host.settle(answer)?;
    Ok(PlaneStats { statistics, table })
}

/// LINEAR pixels through `method` as ENCODED ones in [0, 1]
/// (module doc, "The maps"), each alpha kept.
pub(crate) fn map_pixels<'a>(
    method: &'a HdrMethod,
    stats: &'a PlaneStats,
    curve: &'a dyn DisplayCurve,
    pixels: impl Iterator<Item = [f32; 4]> + 'a,
) -> impl Iterator<Item = [f32; 4]> + 'a {
    let (code, exposure) = coded(method);
    let encode = encoder(curve);
    in_runs(pixels, move |_, run| {
        let host = Hosted::<Recolour>::new(&encode);
        let answer = blood::tone_map_run(
            code,
            exposure,
            std::slice::from_ref(&stats.statistics),
            &stats.table,
            run,
            host.context(),
        );
        host.settle(answer)
            .expect("a display curve refuses nothing");
    })
}

/// `curve` over straight samples, each alpha kept.
pub(crate) fn encoder(curve: &dyn DisplayCurve) -> impl Fn(&mut [[f32; 4]]) + '_ {
    |run| {
        for p in run {
            let [r, g, b] = curve.encode([p[0], p[1], p[2]]);
            *p = [r, g, b, p[3]];
        }
    }
}

/// How many pixels [`in_runs`] maps at once.
const RUN: usize = 1024;

/// `pixels` through `map` a run at a time; `map` takes the run's first index too.
pub(crate) fn in_runs(
    pixels: impl Iterator<Item = [f32; 4]>,
    mut map: impl FnMut(usize, &mut [[f32; 4]]),
) -> impl Iterator<Item = [f32; 4]> {
    let mut pixels = pixels.fuse();
    let mut run: Vec<[f32; 4]> = Vec::with_capacity(RUN);
    let (mut first, mut at) = (0, 0);
    std::iter::from_fn(move || {
        if at == run.len() {
            first += run.len();
            run.clear();
            run.extend(pixels.by_ref().take(RUN));
            map(first, &mut run);
            at = 0;
        }
        at += 1;
        run.get(at - 1).copied()
    })
}

/// The peak of the stages AFTER the render over a `width` × `height` canvas,
/// with the rendered plane counted as held. A float source holds its f32
/// render (16 B/px) while the u16 result is written contiguously (8 B/px) and
/// tiled (`adoption_copy_bytes`). A u16 source first decodes its u16 render
/// (8 B/px, held) into a contiguous f32 plane (16 B/px) and tiles it
/// (`float_adoption_copy_bytes`), the larger of its two stages. Then the
/// histogram, four bookkeeping units and the feature margin. Local
/// Adaptation's map stage is `hdr_local_adaptation::plan_bytes` (the linear
/// plane held beside its guided pass or its map, and its two histograms) in
/// place of the global map and Equalize Histogram's statistics.
pub(crate) fn plan_bytes(
    request: &HdrRequest,
    width: u32,
    height: u32,
    source_float: bool,
) -> Result<u64, String> {
    let overflow = || "hdr toning working-memory calculation overflow".to_string();
    let count = pixel_count(width, height)? as u64;
    let (map, statistics) = match request {
        HdrRequest::Global(_) => {
            let output = count
                .checked_mul(8)
                .and_then(|bytes| bytes.checked_add(adoption_copy_bytes((width, height)).ok()?))
                .ok_or_else(overflow)?;
            let linear = count.checked_mul(16).ok_or_else(overflow)?;
            (
                linear.checked_add(output).ok_or_else(overflow)?,
                HISTOGRAM_BYTES,
            )
        }
        HdrRequest::Local(la) => (hdr_local_adaptation::plan_bytes(la, width, height)?, 0),
    };
    let stage = if source_float {
        map
    } else {
        let promote = count
            .checked_mul(8 + 16)
            .and_then(|bytes| bytes.checked_add(float_adoption_copy_bytes((width, height)).ok()?))
            .ok_or_else(overflow)?;
        promote.max(map)
    };
    count
        .checked_mul(HDR_TONING_MARGIN_BYTES_PER_PIXEL)
        .and_then(|margin| margin.checked_add(stage))
        .and_then(|bytes| bytes.checked_add(statistics))
        .and_then(|bytes| bytes.checked_add(4 * BOOKKEEPING_BYTES))
        .ok_or_else(overflow)
}
