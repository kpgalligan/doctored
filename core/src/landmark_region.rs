//! LANDMARK REGIONS (Select ▸ Face Parts…) — smooth u16 coverage of
//! regions described by landmark POINT LOOPS (a face detector's eye, lip or
//! brow outline), the KERNEL under `ffi_landmark`. It names no document type.
//!
//! **Request.** A region is three lists of loops — `include`, `exclude` and
//! `clip` — and its coverage is `include × clip × (1 − exclude)`, each list
//! the union of its loops. The request's coverage is the union (per-sample
//! max) of its regions. Every coordinate is canvas continuous space, as in
//! `path_geometry` (the top-left corner of pixel `(x, y)` is `(x, y)`). A
//! loop is CLOSED (at least three points), or an open LINE with a
//! `half_width`, whose region is the band of that half-width around it
//! ([`band_outline`]).
//!
//! **Curve.** Each closed loop becomes one closed subpath: the centripetal
//! Catmull–Rom spline (α = 0.5) through every point ([`spline_subpath`]),
//! written as cubic Bézier anchors. Landmark points come unevenly spaced —
//! the two ends of a band outline sit a band's width apart beside long runs,
//! and a blinking eye's upper and lower lids nearly touch — and the uniform
//! spline overshoots on such spacing into cusps and small self-loops, which
//! fill as spurs or holes. The centripetal parameterization provably has
//! neither (Yuksel, Schaefer & Keyser, "Parameterization and applications of
//! Catmull–Rom curves", 2011) and still passes through every landmark.
//!
//! **Coverage** is `PathShape::coverage` (`artwork_coverage::rasterize`, the
//! crate's one analytic area rasterizer) under the nonzero rule, each loop
//! first turned to positive signed area so a list's coverage is the union of
//! its loops whichever way the caller wound them. A region is rasterized over
//! the integer box of its include loops' control points, clipped to the
//! canvas: the curve lies inside its control hull, so nothing outside the box
//! can be covered. Planes combine by [`product_into`], the crate's rounding
//! convention for a coverage product.
//!
//! **Degenerate input.** Points closer than 1e-6 px (`MERGE_DISTANCE`) to the one
//! before them are merged (cyclically for a closed loop), so a repeated
//! closing point adds no zero-length segment. A closed loop left with fewer
//! than three distinct points, or a band with fewer than two, covers
//! nothing: a region with no such include loop, or whose box misses the
//! canvas, is skipped; an exclude loop of that kind excludes nothing; a clip
//! list made only of them covers nothing, so its region is skipped. Fewer RAW
//! points than that is a malformed request and is refused.
//!
//! The bands, the splines, the windows and the planes' folding run in `blood/landmark_region.blood`; the request, its
//! caps and the planes, whose allocation may fail, are here.

use serde_json::Value;

use crate::artwork_coverage::rasterized;
use crate::blood;
use crate::blood_host::Lists;
use crate::job_control::JobContext;
use crate::path_geometry::{
    coverage_scratch as path_coverage_scratch, Anchor, AnchorRecord, Subpath, MAX_COORDINATE,
};
use crate::precision_image::{filled, pixel_count};

/// The most regions one request may hold: seven parts of a few dozen faces.
pub const MAX_LANDMARK_REGIONS: usize = 1_024;
/// The most loops in one region's include, exclude or clip list.
pub const MAX_REGION_LOOPS: usize = 16;
/// The most points one loop may hold. A face detector's densest outline is
/// under a hundred points.
pub const MAX_LOOP_POINTS: usize = 1_024;
/// The most points over the whole request. A band doubles its points and a
/// spline anchor is three rasterizer points, so one region's include list at
/// its caps (16 × 2,048 × 3) stays inside `artwork_coverage::MAX_PATH_POINTS`.
pub const MAX_LANDMARK_POINTS: usize = 262_144;

/// One loop of a region: a closed outline (`half_width` `None`), or an open
/// line whose region is the band of `half_width` around it.
#[derive(Clone, Debug, PartialEq)]
pub struct LandmarkLoop {
    pub points: Vec<[f64; 2]>,
    pub half_width: Option<f64>,
}

/// One region: `include × clip × (1 − exclude)`, each list a union.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct LandmarkRegion {
    pub include: Vec<LandmarkLoop>,
    pub exclude: Vec<LandmarkLoop>,
    pub clip: Vec<LandmarkLoop>,
}

/// A [`LandmarkLoop`] as Blood takes it, counting its own of the request's points.
#[repr(C)]
pub(crate) struct LoopRecord {
    count: usize,
    banded: u64,
    half_width: f64,
}

/// A [`LandmarkRegion`] as Blood takes it, counting its own of the request's loops, in this order.
#[repr(C)]
pub(crate) struct RegionRecord {
    include: usize,
    exclude: usize,
    clip: usize,
}

/// Each sample's product with `by`'s, two u16 coverages, rounded to nearest — the convention of
/// every coverage product in the crate (`scoped_auto::mul` is the same
/// expression; `ffi_path::dr_path_coverage`'s clip uses this one).
pub(crate) fn product_into(plane: &mut [u16], by: &[u16]) {
    blood::coverage_product(plane, by);
}

/// The working memory [`landmark_coverage`] may hold over a `width` x
/// `height` canvas beyond the request: the rasterizer's scratch and the plane
/// it answers (`path_geometry::coverage_scratch`), plus the other two of a
/// region's three planes and the canvas output.
pub fn coverage_scratch(width: u32, height: u32) -> u64 {
    path_coverage_scratch(width, height) + 3 * u64::from(width) * u64::from(height) * 2
}

fn coordinate(v: &Value) -> Result<f64, String> {
    let v = v.as_f64().ok_or("a landmark coordinate must be a number")?;
    if !v.is_finite() || v.abs() > MAX_COORDINATE {
        return Err(format!(
            "a landmark coordinate is not finite or is outside ±{MAX_COORDINATE}"
        ));
    }
    Ok(v)
}

fn point(v: &Value) -> Result<[f64; 2], String> {
    match v.as_array().map(Vec::as_slice) {
        Some([x, y]) => Ok([coordinate(x)?, coordinate(y)?]),
        _ => Err("a landmark point must be an [x, y] pair".into()),
    }
}

fn landmark_loop(v: &Value, total: &mut usize) -> Result<LandmarkLoop, String> {
    let object = v.as_object().ok_or("a landmark loop must be an object")?;
    let half_width = match object.get("half_width") {
        None => None,
        Some(h) => {
            let h = h
                .as_f64()
                .filter(|h| h.is_finite() && *h > 0.0 && *h <= MAX_COORDINATE)
                .ok_or("a landmark loop's half_width must be a positive number")?;
            Some(h)
        }
    };
    let list = object
        .get("points")
        .and_then(Value::as_array)
        .ok_or("a landmark loop needs a points array")?;
    if list.len() > MAX_LOOP_POINTS {
        return Err(format!(
            "too many points in a landmark loop (max {MAX_LOOP_POINTS})"
        ));
    }
    let least = if half_width.is_some() { 2 } else { 3 };
    if list.len() < least {
        return Err(if half_width.is_some() {
            "a landmark line needs at least two points".into()
        } else {
            "a landmark loop needs at least three points".into()
        });
    }
    *total += list.len();
    if *total > MAX_LANDMARK_POINTS {
        return Err(format!(
            "too many landmark points (max {MAX_LANDMARK_POINTS})"
        ));
    }
    Ok(LandmarkLoop {
        points: list.iter().map(point).collect::<Result<_, _>>()?,
        half_width,
    })
}

fn loops(
    region: &serde_json::Map<String, Value>,
    key: &str,
    total: &mut usize,
) -> Result<Vec<LandmarkLoop>, String> {
    let Some(value) = region.get(key) else {
        return Ok(Vec::new());
    };
    let list = value
        .as_array()
        .ok_or_else(|| format!("a landmark region's {key} must be an array"))?;
    if list.len() > MAX_REGION_LOOPS {
        return Err(format!(
            "too many loops in a landmark region's {key} (max {MAX_REGION_LOOPS})"
        ));
    }
    list.iter().map(|v| landmark_loop(v, total)).collect()
}

/// Reads the request JSON
/// `{"regions":[{"include":[LOOP…],"exclude":[LOOP…],"clip":[LOOP…]}]}`,
/// where `LOOP` is `{"points":[[x,y],…]}` or
/// `{"points":[[x,y],…],"half_width":h}`. Refuses malformed JSON, a missing
/// or empty `include`, a loop with fewer than three points (two for a line),
/// a coordinate that is not finite or is past `MAX_COORDINATE`, a
/// `half_width` that is not a positive number, and any cap; every count is
/// checked against its array's length before the array is read.
pub fn regions_from_json(text: &str) -> Result<Vec<LandmarkRegion>, String> {
    let value: Value = serde_json::from_str(text)
        .map_err(|e| format!("landmark regions json is malformed: {e}"))?;
    let list = value
        .as_object()
        .and_then(|o| o.get("regions"))
        .and_then(Value::as_array)
        .ok_or("landmark regions json needs a regions array")?;
    if list.len() > MAX_LANDMARK_REGIONS {
        return Err(format!(
            "too many landmark regions (max {MAX_LANDMARK_REGIONS})"
        ));
    }
    let mut total = 0usize;
    list.iter()
        .map(|entry| {
            let region = entry
                .as_object()
                .ok_or("a landmark region must be an object")?;
            if !region.get("include").is_some_and(Value::is_array) {
                return Err("a landmark region needs an include array".to_string());
            }
            let include = loops(region, "include", &mut total)?;
            if include.is_empty() {
                return Err("a landmark region's include must not be empty".into());
            }
            Ok(LandmarkRegion {
                include,
                exclude: loops(region, "exclude", &mut total)?,
                clip: loops(region, "clip", &mut total)?,
            })
        })
        .collect()
}

/// The closed outline of the band of `half_width` around the open line
/// through `points`: each point offset by `half_width` along its normal —
/// the normal of the central difference `P[i+1] − P[i−1]`, one-sided at the
/// two ends — the `+` side in order, then the `−` side reversed. Points must
/// be pairwise distinct from their neighbours (two at least); a central
/// difference of zero (a line doubling straight back) falls back to the
/// forward one.
pub fn band_outline(points: &[[f64; 2]], half_width: f64) -> Vec<[f64; 2]> {
    Lists::taken(|context| blood::landmark_band(points, half_width, context))
        .expect("the host takes any lists")
        .1
        .points
}

/// The closed centripetal Catmull–Rom spline through `points` (in order,
/// wrapping) as a closed subpath of cubic anchors, one per point. Segment
/// `P1 → P2`, with neighbours `P0` and `P3`, has knot intervals
/// `dᵢ = |Pᵢ₊₁ − Pᵢ|^½` and end tangents (per unit knot)
/// `M1 = (P1−P0)/d0 − (P2−P0)/(d0+d1) + (P2−P1)/d1` and
/// `M2 = (P2−P1)/d1 − (P3−P1)/(d1+d2) + (P3−P2)/d2`, which are the ends of
/// the Barry–Goldman pyramid's derivative; over an interval of length `d1`
/// the Bézier handles are `P1 + M1·d1/3` and `P2 − M2·d1/3`. Points must be
/// distinct from their cyclic neighbours (every `dᵢ` positive); fewer than
/// three answers an empty subpath.
pub fn spline_subpath(points: &[[f64; 2]]) -> Subpath {
    let mut anchors = vec![AnchorRecord::default(); points.len()];
    let mut count = 0;
    blood::landmark_spline(points, &mut anchors, &mut count);
    Subpath {
        anchors: anchors[..count].iter().map(Anchor::from).collect(),
        closed: true,
    }
}

/// The u16 coverage (65535 = covered) of `regions` over the `width` x
/// `height` canvas, row-major: the per-sample max of each region's
/// `include × clip × (65535 − exclude)` (the module doc). An empty list
/// covers nothing. `Err` is a zero or oversized canvas, the rasterizer's own
/// refusals (its edge and work caps), an allocation failure or a
/// cancellation; the caller admits [`coverage_scratch`] first.
pub(crate) fn landmark_coverage(
    regions: &[LandmarkRegion],
    width: u32,
    height: u32,
    job: JobContext<'_>,
) -> Result<Vec<u16>, String> {
    let n = pixel_count(width, height)?;
    let mut output = filled(n, 0u16)?;
    let records: Vec<RegionRecord> = regions
        .iter()
        .map(|r| RegionRecord {
            include: r.include.len(),
            exclude: r.exclude.len(),
            clip: r.clip.len(),
        })
        .collect();
    let loops = regions
        .iter()
        .flat_map(|r| r.include.iter().chain(&r.exclude).chain(&r.clip));
    let points: Vec<[f64; 2]> = loops.clone().flat_map(|l| &l.points).copied().collect();
    let loops: Vec<LoopRecord> = loops
        .map(|l| LoopRecord {
            count: l.points.len(),
            banded: u64::from(l.half_width.is_some()),
            half_width: l.half_width.unwrap_or(0.0),
        })
        .collect();
    // A region's own plane, and one its exclude and clip lists share where there are any.
    let shared = records.iter().any(|r| r.exclude + r.clip > 0);
    let mut other = filled(if shared { n } else { 0 }, 0u16).unwrap_or_default();
    rasterized(n, |plane| {
        blood::landmark_coverage(
            &points,
            &loops,
            &records,
            &[width, height],
            plane,
            &mut other,
            &mut output,
            blood::host(&job),
        )
    })?;
    Ok(output)
}
