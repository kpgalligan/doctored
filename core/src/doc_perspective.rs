//! Perspective transform: one layer resampled so its rect lands on an
//! arbitrary convex quad — the projective generalization of `doc_transform`'s
//! affine pipeline, which owns the shared resamplers, extent rounding and
//! epsilon conventions this module reuses.
//!
//! The public currency is the destination QUAD, not a 3x3 matrix: the four
//! canvas points the layer rect's corners land on, in the rect's own corner
//! order TL, TR, BR, BL (clockwise on a y-down canvas). Hosts drag corners
//! and agents think in corners; the homography that realizes the mapping is
//! an implementation detail solved here, so no caller carries projective
//! math and no matrix element-order convention has to cross the FFI.
//!
//! A quad that is a parallelogram (within `doc_transform`'s canvas-pixel
//! epsilon) IS an affine transform, and is delegated to
//! [`DrDocument::transform_layer`] — inheriting its lossless exact paths, so
//! an integer translation expressed as corners still costs no resample.
//!
//! The solve and the homography's inverse and determinant are `blood/doc_perspective.blood`'s.

use image::imageops::FilterType;

use crate::blood;
use crate::doc::{DrDocument, LayerRaster};
use crate::doc_lock::EditKind;
use crate::doc_transform::{
    bounds_of_corners, resample_mask_outside, resample_rgba, Affine, Sampler, SourceMap,
    EXACT_EPSILON,
};
use crate::style::{quad_mean_scale, scaled_style};

/// Smallest homogeneous w a forward map may give a corner; `blood/doc_perspective.blood` has the
/// reasons, and solves with the same.
const MIN_CORNER_W: f64 = 1e-6;

/// A row-major 3x3 projective matrix in canvas space: row 0 is the x
/// numerator, row 1 the y numerator, row 2 the denominator. The typed geometry
/// planner shares this internal model; quads still cross the FFI, and the
/// resamplers take the raw array.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Homography(pub(crate) [f64; 9]);

impl Homography {
    /// Inverse oriented to the visible side of the projective horizon.
    pub(crate) fn visible_inverse(&self) -> Option<[f64; 9]> {
        let (mut out, mut found) = ([0.0; 9], false);
        blood::homography_inverse(&self.0, &mut out, &mut found);
        found.then_some(out)
    }
    pub(crate) fn determinant(&self) -> f64 {
        let mut out = 0.0;
        blood::homography_determinant(&self.0, &mut out);
        out
    }
}

/// Solves the homography mapping the axis-aligned rect `(x0, y0, w, h)` onto
/// `quad` (TL, TR, BR, BL canvas points), normalized so the rect's top-left
/// has homogeneous w = 1.
///
/// The classic 4-point closed form (Heckbert) maps the UNIT square to the
/// quad; the rect is first taken to the unit square by an exact affine, and
/// the two compose. `None` when the quad's corner w's fall below
/// [`MIN_CORNER_W`] (concave or self-intersecting), when the quad collapses
/// (determinant below `doc_transform::MIN_DETERMINANT` in the unit-square frame, where
/// with w pinned to 1 the determinant is area-LIKE — exactly the area when
/// `g = h = 0` — so the floor refuses quads whose area is under a
/// billionth of a square pixel, a few hundred-thousandths of a pixel
/// across), or when any intermediate is not finite.
pub(crate) fn solve_rect_to_quad(
    rect: (f64, f64, f64, f64),
    quad: &[f64; 8],
) -> Option<Homography> {
    let (mut out, mut found) = ([0.0; 9], false);
    blood::homography_solve(
        &[rect.0, rect.1, rect.2, rect.3],
        quad,
        &mut out,
        &mut found,
    );
    found.then_some(Homography(out))
}

/// The affine a parallelogram quad denotes: the rect's TL, TR and BL corners
/// pin all six elements (BR is implied, which is what "parallelogram" means).
pub(crate) fn parallelogram_affine(rect: (f64, f64, f64, f64), quad: &[f64; 8]) -> Affine {
    let (rx, ry, rw, rh) = rect;
    let [x0, y0, x1, y1, _, _, x3, y3] = *quad;
    let a = (x1 - x0) / rw;
    let b = (y1 - y0) / rw;
    let c = (x3 - x0) / rh;
    let d = (y3 - y0) / rh;
    Affine {
        a,
        b,
        c,
        d,
        tx: x0 - a * rx - c * ry,
        ty: y0 - b * rx - d * ry,
    }
}

/// Bounds for independent source planes under the already validated forward
/// homography. A plane extending across the horizon is refused as a whole.
pub(crate) fn transformed_projective_bounds(
    size: (u32, u32),
    offset: (i32, i32),
    forward: &[f64; 9],
) -> Option<(i32, i32, u32, u32)> {
    bounds_of_corners(project_corners(size, offset, forward)?)
}

/// The plane rect's four corners (TL, TR, BL, BR) through the forward
/// homography. `None` when a corner's homogeneous w falls below
/// [`MIN_CORNER_W`], i.e. the rect reaches the horizon.
pub(crate) fn project_corners(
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

impl DrDocument {
    /// Transforms layer `idx` so its rect (offset plus pixel dimensions, in
    /// canvas coordinates) lands corner-for-corner on `quad` — four canvas
    /// points in the order TL, TR, BR, BL of the SOURCE rect. The layer's
    /// new offset and size are the quad's bounding box, rounded outward with
    /// the same integer snapping as `transform_layer`; pixels are resampled
    /// by inverse-mapping destination pixel centres through the solved
    /// homography, with `transform_layer`'s premultiplied kernels. Extent
    /// pixels outside the quad come out fully transparent, as do samples
    /// beyond the source. A layer MASK rides along with the same map, extent
    /// and kernel; everything else about the layer — name, opacity, blend
    /// mode, visibility, mask-enabled flag, `meta` — survives, exactly as in
    /// `transform_layer`.
    ///
    /// A PARALLELOGRAM quad (opposite sides equal within the shared 1e-9
    /// canvas-pixel epsilon) is an affine transform and delegates to
    /// [`DrDocument::transform_layer`], keeping its lossless exact paths: an
    /// integer translation handed over as corners is still a plain pixel
    /// copy.
    ///
    /// Returns `None` when `idx` is out of range, any quad coordinate is not
    /// finite, the quad is concave or self-intersecting (the fold check in
    /// [`solve_rect_to_quad`]), the quad collapses toward zero area, the
    /// filter is unknown, or the destination extent is empty, outside the
    /// i32 offset range, or over the pixel budget — the same refusal surface
    /// as `transform_layer`, with the quad shape checks in place of the
    /// determinant check.
    pub fn perspective_layer(
        &self,
        idx: usize,
        quad: [f64; 8],
        filter: FilterType,
    ) -> Option<Self> {
        self.under_locks(idx, EditKind::Position, |doc| {
            doc.perspective_layer_unlocked(idx, quad, filter)
        })
    }

    /// The body of [`Self::perspective_layer`], outside the lock gate. Split
    /// out only so the gate is one line; that method is its only caller.
    fn perspective_layer_unlocked(
        &self,
        idx: usize,
        quad: [f64; 8],
        filter: FilterType,
    ) -> Option<Self> {
        let layer = self.raster_layer(idx)?;
        if !quad.iter().all(|v| v.is_finite()) {
            return None;
        }
        let (lw, lh) = layer.pixels.dimensions();
        let rect = (
            f64::from(layer.offset.0),
            f64::from(layer.offset.1),
            f64::from(lw),
            f64::from(lh),
        );
        let dx3 = quad[0] - quad[2] + quad[4] - quad[6];
        let dy3 = quad[1] - quad[3] + quad[5] - quad[7];
        if dx3.abs() <= EXACT_EPSILON && dy3.abs() <= EXACT_EPSILON {
            return self.transform_layer(idx, parallelogram_affine(rect, &quad), filter);
        }
        let sampler = Sampler::from_filter(filter)?;
        let forward = solve_rect_to_quad(rect, &quad)?;
        let inverse = Homography(forward.visible_inverse()?);
        // The extent comes from the quad itself — it IS the corners' image,
        // so no solve residue re-enters the rounding.
        let dest = bounds_of_corners([
            (quad[0], quad[1]),
            (quad[2], quad[3]),
            (quad[4], quad[5]),
            (quad[6], quad[7]),
        ])?;
        let (dx, dy, _, _) = dest;
        if !self.native_layers_fit_dimensions(self.layers.iter().enumerate().map(|(i, l)| {
            if i == idx {
                (dest.2, dest.3)
            } else {
                l.pixels.dimensions()
            }
        })) {
            return None;
        }
        let mask_dest = match layer.mask.as_ref().filter(|_| layer.mask_properties.linked) {
            Some(mask) => {
                let mdest = transformed_projective_bounds(
                    mask.dimensions(),
                    layer.mask_properties.offset,
                    &forward.0,
                )?;
                if !layer.mask_properties.valid((mdest.2, mdest.3)) {
                    return None;
                }
                if !self.native_masks_fit_dimensions(self.layers.iter().enumerate().filter_map(
                    |(i, l)| {
                        l.mask.as_ref().map(|m| {
                            if i == idx {
                                (mdest.2, mdest.3)
                            } else {
                                m.dimensions()
                            }
                        })
                    },
                )) {
                    return None;
                }
                Some(mdest)
            }
            None => None,
        };
        // Both independent destinations and aggregate capacities passed before
        // either large raster buffer is allocated.
        let map = SourceMap::projective(&inverse.0, layer.offset, (dx, dy));
        let pixels = {
            let image = layer.pixels.to_contiguous().ok()?;
            LayerRaster::unseeded(resample_rgba(
                &image,
                dest,
                &map,
                sampler,
                self.linear_light.as_deref(),
            ))
        };
        let (mask, mask_offset) = if let (Some(raw), Some(mdest)) = (&layer.mask, mask_dest) {
            let offset = (mdest.0, mdest.1);
            let map = SourceMap::projective(&inverse.0, layer.mask_properties.offset, offset);
            let raw = raw.to_image().ok()?;
            (
                Some(crate::doc::GrayRaster::new(
                    resample_mask_outside(
                        &raw,
                        mdest,
                        &map,
                        sampler,
                        layer.mask_properties.outside_coverage,
                        crate::job_control::JobContext::NONE,
                    )
                    .ok()?,
                )),
                offset,
            )
        } else {
            (layer.mask.clone(), layer.mask_properties.offset)
        };

        let mut doc = self.clone();
        let target = doc.layers.get_mut(idx)?;
        target.pixels = pixels;
        target.mask = mask;
        target.mask_properties.offset = mask_offset;
        target.offset = (dx, dy);
        // "Scale Effects" by the area-based mean scale (the parallelogram
        // early return above scales through transform_layer itself).
        target.style = scaled_style(&target.style, quad_mean_scale(quad, lw, lh));
        Some(doc)
    }
}
