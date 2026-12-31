//! DISTANCE ALONG ONE SUBPATH — [`Along`], one subpath's arc length and the
//! FRAME (a point and the unit tangent) at a distance along it: what text on a
//! path places each glyph by, and what `outline_map` bends an outline along.
//! A kernel over `path_flatten` (the master copy of the flattening); it names
//! no document type.
//!
//! **Measure.** The subpath is flattened by [`PathShape::flattened`] at
//! [`ALONG_TOLERANCE`] (1/64 px), its closing segment included when it is
//! closed, and the polyline is measured: lengths are cumulative chord lengths,
//! a frame is the point a linear interpolation reaches on the chord holding
//! that distance and the chord's own direction. Zero-length chords are
//! dropped, so every chord has a direction.
//!
//! **Error.** Every flattened piece lies within τ = [`ALONG_TOLERANCE`] of its
//! chord (the flattener's rule). For a curve whose radius of curvature is at
//! least `r` everywhere, a piece of sagitta `s ≤ τ` subtends a half-angle
//! `θ` with `cos θ = 1 − s/r`, so: a frame's POINT lies within τ of the curve;
//! the measured LENGTH is short of the true one (a chord is never longer than
//! its arc) by at most a factor τ/(3r) to leading order (`1 − sin θ/θ ≈ θ²/6`
//! and `s/r ≈ θ²/2`); and a frame's TANGENT is within `acos(1 − τ/r)` of the
//! curve's tangent at the nearest point. A distance measured along the
//! polyline therefore drifts from the true arc length by at most that factor
//! of the distance itself. A straight segment is exact. For a 100 px radius
//! the length is short by at most 5·10⁻⁵ of itself and the tangent is within
//! 0.8°.
//!
//! **Ends.** A CLOSED subpath wraps: any finite distance is taken modulo the
//! length. An OPEN one has a frame only at distances in `0..=length`; past
//! either end [`Along::frames`] answers none and `Along.frame_extended` (`outline_map`'s)
//! continues straight along the end chord. `reversed` measures from the other
//! end (a closed subpath still starts at its first anchor and runs the other
//! way round).
//!
//! The measuring and the frames run in `blood/path_along.blood`; the measured subpath is held here.

use crate::blood;
use crate::blood_host::Lists;
use crate::path_flatten::too_many_points;
use crate::path_geometry::{AnchorRecord, PathShape};

/// The most distances one frames request may ask (`dr_path_frames`): a line
/// of text asks one per glyph, and 65,536 glyphs is far past the longest line
/// the coverage rasterizer accepts.
pub const MAX_FRAMES: usize = 65_536;

/// A point on the subpath and the unit tangent there, in the direction of
/// travel.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub point: [f64; 2],
    pub tangent: [f64; 2],
}

/// One subpath as a measured polyline.
#[derive(Clone, Debug)]
pub struct Along {
    /// The polyline, at least two points, no two consecutive ones equal; a
    /// closed subpath's last point repeats its first.
    pub(crate) points: Vec<[f64; 2]>,
    /// `lengths[k]` is the distance from the first point to `points[k]`.
    pub(crate) lengths: Vec<f64>,
    pub(crate) closed: bool,
}

const NO_LENGTH: &str = "the subpath has no length";

impl Along {
    /// Subpath `subpath` of `shape` measured from its first anchor, or from
    /// its other end when `reversed`. `Err` for no such subpath, the
    /// flattener's refusal, or a subpath with no length (one anchor, or every
    /// anchor on one point).
    pub fn new(shape: &PathShape, subpath: usize, reversed: bool) -> Result<Along, String> {
        let one = shape
            .subpaths
            .get(subpath)
            .ok_or_else(|| format!("the path has no subpath {subpath}"))?;
        let anchors: Vec<AnchorRecord> = one.anchors.iter().map(AnchorRecord::from).collect();
        let (answer, lists) = Lists::taken(|context| {
            blood::along_measured(&anchors, u64::from(one.closed), reversed, context)
        })?;
        match answer {
            3 => Err(too_many_points()),
            4 => Err(NO_LENGTH.into()),
            _ => Ok(Along {
                points: lists.points,
                lengths: lists.numbers,
                closed: one.closed,
            }),
        }
    }

    /// The subpath's measured length, closing segment included.
    pub fn length(&self) -> f64 {
        self.lengths.last().copied().unwrap_or(0.0)
    }

    /// The frame at each of `distances` along the subpath. Closed: any finite distance,
    /// taken modulo the length. Open: none outside `0..=length`. None for
    /// a distance that is not finite. A frame that is none is four NaNs.
    pub fn frames(&self, distances: &[f64]) -> Vec<Frame> {
        self.framed(distances, false)
    }

    /// [`Self::frames`], or with `extended` those `outline_map` bends an outline by, where an OPEN subpath continues
    /// straight past either end along its end chord's direction, so every finite distance has a frame.
    pub(crate) fn framed(&self, distances: &[f64], extended: bool) -> Vec<Frame> {
        let mut frames = vec![Frame::default(); distances.len()];
        let flags = u32::from(self.closed) | u32::from(extended) << 1;
        blood::along_frames(&self.points, &self.lengths, flags, distances, &mut frames);
        frames
    }
}
