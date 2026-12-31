//! PATH FLATTENING — [`PathShape::flattened`], each subpath as a
//! polyline within the caller's tolerance, for what FOLLOWS the outline (a
//! stroke, the canvas overlay). A kernel beside `path_geometry`, which holds
//! the model, the caps ([`MIN_FLATTEN_TOLERANCE`], [`MAX_FLATTENED_POINTS`])
//! and the segment numbering this walks. The master copy of the subdivision
//! is `artwork_coverage::cubic`, which flattens for coverage at a fixed
//! 1/4096 px and emits edges, not points. It names no document type.
//!
//! It runs in `blood/path_flatten.blood`.

use crate::blood;
use crate::blood_host::Lists;
use crate::path_geometry::{PathShape, Records, MAX_FLATTENED_POINTS};

/// The refusal of a shape past [`MAX_FLATTENED_POINTS`].
pub(crate) fn too_many_points() -> String {
    format!("the path flattens to more than {MAX_FLATTENED_POINTS} points; use a larger tolerance")
}

/// A subpath's points and whether it is closed.
pub type Polyline = (Vec<[f64; 2]>, bool);

impl PathShape {
    /// Each subpath as a polyline and its `closed` flag, every point within
    /// `tolerance` pixels of the curve and the curve within `tolerance` of
    /// the polyline (clamped up to [`MIN_FLATTEN_TOLERANCE`]; a NaN is that
    /// floor). The polyline starts at the first anchor and passes through
    /// every anchor in order. A CLOSED subpath's polyline covers its closing
    /// segment and does NOT repeat the first point at its end — the flag
    /// says so; an open one ends on its last anchor (the straight closure a
    /// fill adds is not followed). `Err` when the whole shape needs more
    /// than [`MAX_FLATTENED_POINTS`] points.
    pub fn flattened(&self, tolerance: f64) -> Result<Vec<Polyline>, String> {
        let shape = Records::from(self);
        let (answer, lists) = Lists::taken(|context| {
            blood::path_flattened(&shape.anchors, &shape.subpaths, tolerance, context)
        })?;
        if answer != blood::DONE {
            return Err(too_many_points());
        }
        let mut from = 0;
        let polyline = |(&end, &closed): (&usize, &u8)| {
            let points = lists.points[from..end].to_vec();
            from = end;
            (points, closed != 0)
        };
        Ok(lists
            .counts
            .iter()
            .zip(&lists.bytes)
            .map(polyline)
            .collect())
    }
}
