//! A map's canvas box as it was before Phase 4.6: `bounds` of `core/src/source_transform.rs` and what it calls of `doc_transform.rs`
//! and `doc_perspective.rs`.

use doctored_core::source_transform::SourceTransform;

use crate::doc_perspective_oracle::{Affine, Homography};

const EXACT_EPSILON: f64 = 1e-9;
const MIN_DETERMINANT: f64 = 1e-9;
const MIN_CORNER_W: f64 = 1e-6;
const MAX_PIXELS: u64 = 100_000_000;

/// True when `v` is within [`EXACT_EPSILON`] of `target`.
fn near(v: f64, target: f64) -> bool {
    (v - target).abs() <= EXACT_EPSILON
}

/// Snaps a coordinate sitting within [`EXACT_EPSILON`] of an integer onto that
/// integer. Applied to the transformed corners BEFORE the outward rounding, so
/// a composition's floating-point residue cannot inflate the extent.
pub fn snap_to_integer(v: f64) -> f64 {
    let rounded = v.round();
    if near(v, rounded) {
        rounded
    } else {
        v
    }
}

/// The corners' axis-aligned box `(left, top, right, bottom)`, each corner
/// snapped onto an integer within [`EXACT_EPSILON`] and the box then rounded
/// OUTWARD. `None` when a corner is not finite. [`bounds_of_corners`] adds the
/// range and size checks; `selected_pixels_transform` clips the box to the
/// canvas instead, so it needs the unchecked edges.
pub fn corner_box(corners: [(f64, f64); 4]) -> Option<(f64, f64, f64, f64)> {
    let mut min = (f64::INFINITY, f64::INFINITY);
    let mut max = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for (x, y) in corners {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let (x, y) = (snap_to_integer(x), snap_to_integer(y));
        min = (min.0.min(x), min.1.min(y));
        max = (max.0.max(x), max.1.max(y));
    }
    Some((min.0.floor(), min.1.floor(), max.0.ceil(), max.1.ceil()))
}

/// The extent shared by both transform pipelines: `transformed_bounds` feeds
/// it the affinely mapped corners, `doc_perspective` the destination quad
/// itself (which IS the corners' image, so no mapping residue re-enters).
pub fn bounds_of_corners(corners: [(f64, f64); 4]) -> Option<(i32, i32, u32, u32)> {
    let (left, top, right, bottom) = corner_box(corners)?;
    if left < f64::from(i32::MIN)
        || top < f64::from(i32::MIN)
        || right > f64::from(i32::MAX)
        || bottom > f64::from(i32::MAX)
    {
        return None;
    }
    let (w, h) = ((right - left) as u64, (bottom - top) as u64);
    if w == 0 || h == 0 || w.checked_mul(h)? > MAX_PIXELS {
        return None;
    }
    Some((left as i32, top as i32, w as u32, h as u32))
}

/// Shared raw-plane extent preflight, before transform buffers are allocated.
pub fn transformed_plane_bounds(
    dims: (u32, u32),
    offset: (i32, i32),
    m: &Affine,
) -> Option<(i32, i32, u32, u32)> {
    if !m.is_finite() || m.inverse().is_none() {
        return None;
    }
    let (x, y) = (f64::from(offset.0), f64::from(offset.1));
    let (w, h) = (f64::from(dims.0), f64::from(dims.1));
    bounds_of_corners([
        m.apply(x, y),
        m.apply(x + w, y),
        m.apply(x, y + h),
        m.apply(x + w, y + h),
    ])
}

/// Bounds for independent source planes under the already validated forward
/// homography. A plane extending across the horizon is refused as a whole.
pub fn transformed_projective_bounds(
    size: (u32, u32),
    offset: (i32, i32),
    forward: &[f64; 9],
) -> Option<(i32, i32, u32, u32)> {
    bounds_of_corners(project_corners(size, offset, forward)?)
}

/// The plane rect's four corners (TL, TR, BL, BR) through the forward
/// homography. `None` when a corner's homogeneous w falls below
/// [`MIN_CORNER_W`], i.e. the rect reaches the horizon.
pub fn project_corners(
    size: (u32, u32),
    offset: (i32, i32),
    forward: &[f64; 9],
) -> Option<[(f64, f64); 4]> {
    let (x, y) = (f64::from(offset.0), f64::from(offset.1));
    let (w, h) = (f64::from(size.0), f64::from(size.1));
    let mut corners = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)];
    for corner in &mut corners {
        let (x, y) = *corner;
        let den = forward[6] * x + forward[7] * y + forward[8];
        if den < MIN_CORNER_W {
            return None;
        }
        *corner = (
            (forward[0] * x + forward[1] * y + forward[2]) / den,
            (forward[3] * x + forward[4] * y + forward[5]) / den,
        );
    }
    Some(corners)
}

pub fn bounds(dim: (u32, u32), transform: SourceTransform) -> Result<(i32, i32, u32, u32), String> {
    let result = match transform {
        SourceTransform::Affine(matrix) => {
            let matrix = Affine::from_array(matrix);
            if !matrix.is_finite() || matrix.inverse().is_none() {
                return Err("source transform is nonfinite or singular".into());
            }
            transformed_plane_bounds(dim, (0, 0), &matrix)
        }
        SourceTransform::Projective(matrix) => {
            let map = Homography(matrix);
            map.visible_inverse()
                .filter(|_| map.determinant().abs() >= MIN_DETERMINANT)
                .ok_or("source transform is nonfinite or singular")?;
            transformed_projective_bounds(dim, (0, 0), &matrix)
        }
    };
    result.ok_or_else(|| "source transform crosses the horizon or exceeds supported bounds".into())
}
