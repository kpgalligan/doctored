//! The Rust kernel `blood/perspective_crop.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::doc_perspective_oracle::{quad_mean_scale, solve_rect_to_quad, Homography};

/// `doc::MAX_PIXELS`.
const MAX_PIXELS: u64 = 100_000_000;

/// Largest corner coordinate accepted, in canvas pixels: far past any canvas
/// the pixel budget allows, and small enough that the solve stays well inside
/// f64's exact-integer range.
pub const MAX_COORDINATE: f64 = 1e7;

/// The sentence for a corner that is not a finite canvas coordinate.
pub const CORNERS_INVALID: &str =
    "perspective crop corners must be finite and within 10,000,000 pixels of the canvas origin";
/// The sentence for a quad the fold check refuses.
pub const QUAD_INVALID: &str =
    "perspective crop corners must form a convex quadrilateral (not concave, crossed or collapsed)";
/// The sentence for an empty or oversized result.
pub const SIZE_INVALID: &str =
    "perspective crop width and height must be positive and the result at most 100,000,000 pixels";
/// `perspective_crop::PerspectiveCropRequest`, without its filter.
#[derive(Clone, Copy, Debug)]
pub struct PerspectiveCropRequest {
    /// TL, TR, BR, BL source canvas points, `x, y` each.
    pub quad: [f64; 8],
    pub width: u32,
    pub height: u32,
}

impl PerspectiveCropRequest {
    /// The row-major destination → source homography, after every value
    /// check: corners finite and within [`MAX_COORDINATE`], a positive size
    /// within `MAX_PIXELS`, and a quad that passes the fold check.
    pub fn source_map(&self) -> Result<[f64; 9], String> {
        if !self
            .quad
            .iter()
            .all(|v| v.is_finite() && v.abs() <= MAX_COORDINATE)
        {
            return Err(CORNERS_INVALID.into());
        }
        if self.width == 0
            || self.height == 0
            || u64::from(self.width) * u64::from(self.height) > MAX_PIXELS
        {
            return Err(SIZE_INVALID.into());
        }
        let rect = (0.0, 0.0, f64::from(self.width), f64::from(self.height));
        solve_rect_to_quad(rect, &self.quad)
            .map(|h| h.0)
            .ok_or_else(|| QUAD_INVALID.into())
    }

    /// The source → destination map (the visible-side inverse of
    /// [`Self::source_map`]'s homography), for the points that follow the
    /// picture: colour samplers. `None` when the inverse is not finite.
    pub fn destination_map(&self) -> Result<impl Fn(f64, f64) -> (f64, f64), String> {
        let forward = Homography(self.source_map()?);
        let g = forward.visible_inverse().ok_or(QUAD_INVALID)?;
        Ok(move |x: f64, y: f64| {
            let w = g[6] * x + g[7] * y + g[8];
            if w <= 0.0 {
                return (f64::NAN, f64::NAN);
            }
            (
                (g[0] * x + g[1] * y + g[2]) / w,
                (g[3] * x + g[4] * y + g[5]) / w,
            )
        })
    }

    /// Scale Effects: `sqrt(W·H / area(quad))`, the reciprocal of the factor
    /// `doc_perspective::perspective_layer` uses for content landing on a
    /// quad, since here the quad lands on the rectangle.
    pub fn style_factor(&self) -> f64 {
        let onto_quad = quad_mean_scale(self.quad, self.width, self.height);
        if onto_quad > 0.0 && onto_quad.is_finite() {
            1.0 / onto_quad
        } else {
            1.0
        }
    }
}
