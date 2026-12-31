//! OUTLINE MAPS — an outline in `artwork_coverage`'s command form (verbs 0
//! move, 1 line, 2 quadratic, 3 cubic, 4 close) sent through a NON-LINEAR
//! point map and returned as moves, lines and closes, ready for
//! `dr_artwork_path_coverage`. Text on a path bends its underline and
//! strikethrough this way; Warp Text bends its glyphs and decorations through
//! an envelope (`outline_envelope`). A kernel over `path_along` and
//! `outline_envelope`; it names no document type.
//!
//! **Subdivision.** A non-linear map bends straight lines, so every segment,
//! lines included, is walked by its own parameter: a piece `[t0, t1]` is
//! emitted as the chord between its two mapped ends once the mapped midpoint
//! and both mapped quarter points lie within `tolerance` of that chord
//! (`artwork_coverage::distance`, to the chord SEGMENT), and is split in half
//! otherwise. A line is always split at least once, since three of its points
//! can be collinear under a map that still bends it between them. The depth
//! is capped at 20 (2²⁰ pieces of one segment, far past the output cap), where a piece is emitted whatever its
//! flatness. Every emitted vertex is the map of a point on the source
//! segment, and a vertex that is not finite or lies past
//! `MAX_OUTLINE_COORDINATE` refuses the whole outline: a map of finite
//! numbers can still overflow (an `along` baseline of 1e308), and the
//! output must stay what the coverage scan accepts.
//!
//! **Closure.** A subpath left open (a move or the end with no close) is
//! closed here by the mapped straight line back to its start and a close
//! verb, which is the closure a fill adds, so the output never relies on a
//! straight implicit close of a bent outline.
//!
//! The walk and the maps run in `blood/outline_map.blood`.

use crate::artwork_coverage::{refused, MAX_PATH_POINTS};
use crate::blood;
use crate::blood_host::Lists;
use crate::outline_envelope::Envelope;
use crate::path_along::Along;

/// A non-linear point map.
pub enum OutlineMap<'a> {
    /// Text on a path: source x is a distance along `along` from `start`,
    /// source y is measured down from `baseline` (layout space, y down), and
    /// `shift` raises the result along the normal. A point maps to
    /// `F.point + up·(baseline − y + shift)` with `F` the extended frame at
    /// `start + x` and `up = (t.y, −t.x)`, the tangent turned a quarter
    /// toward screen-up for a path running left to right.
    Along {
        along: &'a Along,
        start: f64,
        baseline: f64,
        shift: f64,
    },
    /// Warp Text: the text block's box bent by one of the envelope styles
    /// (`outline_envelope`'s module doc holds the formulas).
    Envelope(&'a Envelope),
}

/// `commands` and `points` (the verbs and point counts of
/// `artwork_coverage::outline`) through `map`, as verbs 0 move, 1 line and 4
/// close and their points, each piece within `tolerance` pixels of the mapped
/// curve at its midpoint and quarter points (the module doc). `Err` for an
/// unknown verb, a point count that does not match the verbs, a coordinate
/// that is not finite or past `MAX_OUTLINE_COORDINATE`, in or MAPPED, more
/// than `MAX_PATH_POINTS` verbs or points in or out, and a tolerance that is
/// not positive and finite (a smaller one is raised to
/// `MIN_FLATTEN_TOLERANCE`).
pub fn map_outline(
    commands: &[u8],
    points: &[[f64; 2]],
    map: &OutlineMap<'_>,
    tolerance: f64,
) -> Result<(Vec<u8>, Vec<[f64; 2]>), String> {
    let (answer, lists) = Lists::taken(|context| match map {
        OutlineMap::Along {
            along,
            start,
            baseline,
            shift,
        } => blood::outline_map_along(
            commands,
            points,
            &along.points,
            &along.lengths,
            along.closed,
            &[*start, *baseline, *shift],
            tolerance,
            context,
        ),
        OutlineMap::Envelope(envelope) => {
            let envelope = [**envelope];
            blood::outline_map_envelope(commands, points, &envelope, tolerance, context)
        }
    })?;
    match answer {
        blood::DONE => Ok((lists.bytes, lists.points)),
        16 => Err(format!(
            "the mapped outline exceeds {MAX_PATH_POINTS} points; use a larger tolerance"
        )),
        17 => Err("the mapped outline leaves its finite geometry bounds".into()),
        18 => Err("an outline map tolerance must be a positive number".into()),
        why => Err(refused(why)),
    }
}
