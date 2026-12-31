//! `landmark_region` as the core ran it before Blood, for `blood_coverage.rs`.

pub use doctored_core::landmark_region::{LandmarkLoop, LandmarkRegion};

use crate::artwork_coverage_oracle::pixel_count;
use crate::job_oracle::reserved_vec;
use crate::job_oracle::JobContext;
use crate::path_geometry_oracle::{Anchor, FillRule, PathShape, Subpath};

/// Points closer than this, in pixels, are one point: far below anything a
/// detector resolves, and far enough above zero that every knot interval of
/// the spline (its square root, 1e-3) is a safe divisor.
const MERGE_DISTANCE: f64 = 1e-6;

/// The product of two u16 coverages, rounded to nearest — the convention of
/// every coverage product in the crate (`scoped_auto::mul` is the same
/// expression; `ffi_path::dr_path_coverage`'s clip uses this one).
pub fn product(a: u16, b: u16) -> u16 {
    ((u32::from(a) * u32::from(b) + 32767) / 65535) as u16
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The points with each one closer than [`MERGE_DISTANCE`] to the last kept
/// one dropped; `cyclic` also drops trailing points that close onto the first.
fn merged(points: &[[f64; 2]], cyclic: bool) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::with_capacity(points.len());
    for &p in points {
        if out.last().is_none_or(|&q| distance(p, q) >= MERGE_DISTANCE) {
            out.push(p);
        }
    }
    if cyclic {
        while out.len() > 1 && distance(out[0], out[out.len() - 1]) < MERGE_DISTANCE {
            out.pop();
        }
    }
    out
}

/// Twice the signed (shoelace) area of the closed polygon through `points`.
fn signed_area2(points: &[[f64; 2]]) -> f64 {
    let n = points.len();
    (0..n)
        .map(|i| {
            let a = points[i];
            let b = points[(i + 1) % n];
            a[0] * b[1] - b[0] * a[1]
        })
        .sum()
}

/// The closed outline of the band of `half_width` around the open line
/// through `points`: each point offset by `half_width` along its normal —
/// the normal of the central difference `P[i+1] − P[i−1]`, one-sided at the
/// two ends — the `+` side in order, then the `−` side reversed. Points must
/// be pairwise distinct from their neighbours (two at least); a central
/// difference of zero (a line doubling straight back) falls back to the
/// forward one.
pub fn band_outline(points: &[[f64; 2]], half_width: f64) -> Vec<[f64; 2]> {
    let n = points.len();
    if n < 2 {
        return Vec::new();
    }
    let normal = |i: usize| {
        let before = points[i.saturating_sub(1)];
        let after = points[(i + 1).min(n - 1)];
        let mut t = [after[0] - before[0], after[1] - before[1]];
        let mut length = t[0].hypot(t[1]);
        if length < MERGE_DISTANCE {
            let (a, b) = if i + 1 < n {
                (points[i], points[i + 1])
            } else {
                (points[i - 1], points[i])
            };
            t = [b[0] - a[0], b[1] - a[1]];
            length = t[0].hypot(t[1]).max(MERGE_DISTANCE);
        }
        [-t[1] / length, t[0] / length]
    };
    let mut outline = Vec::with_capacity(2 * n);
    let normals: Vec<[f64; 2]> = (0..n).map(normal).collect();
    for (p, m) in points.iter().zip(&normals) {
        outline.push([p[0] + half_width * m[0], p[1] + half_width * m[1]]);
    }
    for (p, m) in points.iter().zip(&normals).rev() {
        outline.push([p[0] - half_width * m[0], p[1] - half_width * m[1]]);
    }
    outline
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
    let n = points.len();
    if n < 3 {
        return Subpath {
            anchors: Vec::new(),
            closed: true,
        };
    }
    let at = |i: usize| points[i % n];
    // d[i] is the knot interval of segment i → i + 1.
    let d: Vec<f64> = (0..n).map(|i| distance(at(i), at(i + 1)).sqrt()).collect();
    // The tangent at point i, between segments i − 1 and i.
    let tangent = |i: usize| {
        let (p0, p1, p2) = (at(i + n - 1), at(i), at(i + 1));
        let (d0, d1) = (d[(i + n - 1) % n], d[i]);
        [0, 1].map(|k| (p1[k] - p0[k]) / d0 - (p2[k] - p0[k]) / (d0 + d1) + (p2[k] - p1[k]) / d1)
    };
    let tangents: Vec<[f64; 2]> = (0..n).map(tangent).collect();
    let anchors = (0..n)
        .map(|i| {
            let p = at(i);
            let m = tangents[i];
            let before = d[(i + n - 1) % n] / 3.0;
            let after = d[i] / 3.0;
            Anchor {
                point: p,
                handle_in: [p[0] - m[0] * before, p[1] - m[1] * before],
                handle_out: [p[0] + m[0] * after, p[1] + m[1] * after],
                smooth: true,
            }
        })
        .collect();
    Subpath {
        anchors,
        closed: true,
    }
}

/// The loop's subpath, or `None` when it is degenerate (the module doc).
fn loop_subpath(l: &LandmarkLoop) -> Option<Subpath> {
    let mut points = match l.half_width {
        Some(h) => {
            let line = merged(&l.points, false);
            if line.len() < 2 {
                return None;
            }
            merged(&band_outline(&line, h), true)
        }
        None => merged(&l.points, true),
    };
    if points.len() < 3 {
        return None;
    }
    if signed_area2(&points) < 0.0 {
        points.reverse();
    }
    Some(spline_subpath(&points))
}

/// The nonzero union of a list's non-degenerate loops; `None` when every
/// loop is degenerate (or the list is empty).
fn list_shape(list: &[LandmarkLoop]) -> Option<PathShape> {
    let subpaths: Vec<Subpath> = list.iter().filter_map(loop_subpath).collect();
    (!subpaths.is_empty()).then_some(PathShape {
        subpaths,
        fill_rule: FillRule::NonZero,
        ops: None,
    })
}

/// The integer box `(x0, y0, x1, y1)` of the shape's control points clipped
/// to the canvas, or `None` when it covers no pixel of it.
fn window(shape: &PathShape, width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
    let [min_x, min_y, max_x, max_y] = shape.bounds()?;
    let clamp = |v: f64, side: u32| v.clamp(0.0, f64::from(side)) as u32;
    let (x0, x1) = (clamp(min_x.floor(), width), clamp(max_x.ceil(), width));
    let (y0, y1) = (clamp(min_y.floor(), height), clamp(max_y.ceil(), height));
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
}

/// The u16 coverage (65535 = covered) of `regions` over the `width` x
/// `height` canvas, row-major: the per-sample max of each region's
/// `include × clip × (65535 − exclude)` (the module doc). An empty list
/// covers nothing. `Err` is a zero or oversized canvas, the rasterizer's own
/// refusals (its edge and work caps), an allocation failure or a
/// cancellation; the caller admits [`coverage_scratch`] first.
pub fn landmark_coverage(
    regions: &[LandmarkRegion],
    width: u32,
    height: u32,
    job: JobContext<'_>,
) -> Result<Vec<u16>, String> {
    let n = pixel_count(width, height)?;
    let mut output = reserved_vec(n)?;
    output.resize(n, 0u16);
    let count = regions.len().max(1) as f64;
    for (index, region) in regions.iter().enumerate() {
        job.check()?;
        let job = job.range(index as f64 / count, (index + 1) as f64 / count);
        let Some(include) = list_shape(&region.include) else {
            continue;
        };
        let Some((x0, y0, x1, y1)) = window(&include, width, height) else {
            continue;
        };
        let clip = if region.clip.is_empty() {
            None
        } else {
            match list_shape(&region.clip) {
                Some(shape) => Some(shape),
                None => continue,
            }
        };
        let exclude = list_shape(&region.exclude);
        let (w, h) = (x1 - x0, y1 - y0);
        let origin = (x0 as i32, y0 as i32);
        let mut plane = include.coverage(origin, w, h, true, job.range(0.0, 1.0 / 3.0))?;
        if let Some(clip) = clip {
            let keep = clip.coverage(origin, w, h, true, job.range(1.0 / 3.0, 2.0 / 3.0))?;
            for (sample, &k) in plane.iter_mut().zip(&keep) {
                *sample = product(*sample, k);
            }
        }
        if let Some(exclude) = exclude {
            let cut = exclude.coverage(origin, w, h, true, job.range(2.0 / 3.0, 1.0))?;
            for (sample, &c) in plane.iter_mut().zip(&cut) {
                *sample = product(*sample, u16::MAX - c);
            }
        }
        let (w, x0, y0) = (w as usize, x0 as usize, y0 as usize);
        for (row, line) in plane.chunks_exact(w).enumerate() {
            let start = (y0 + row) * width as usize + x0;
            for (out, &v) in output[start..start + w].iter_mut().zip(line) {
                *out = (*out).max(v);
            }
        }
    }
    job.check()?;
    Ok(output)
}
