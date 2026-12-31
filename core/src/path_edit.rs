//! PATH EDITING GEOMETRY — what the Pen and the two selection tools ask of a
//! shape: the hit test ([`PathShape::hit`]), the subpath whose fill lies
//! under a point ([`PathShape::subpath_at`]), inserting an anchor on a
//! segment ([`PathShape::inserting_anchor`]) and converting an anchor between
//! corner and smooth ([`PathShape::converting_anchor`]). A kernel beside
//! `path_geometry`, which holds the model, [`PathHit`], the caps and the
//! segment numbering these use. It names no document type.
//!
//! They run in `blood/path_edit.blood`; what stays here is putting the edited anchors back in the shape.

use crate::blood;
use crate::path_geometry::{Anchor, AnchorRecord, PathHit, PathShape, Records};

/// A [`PathHit`] as Blood answers it: which kind, and where.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct HitRecord {
    kind: u64,
    subpath: usize,
    index: usize,
    t: f64,
}

impl From<HitRecord> for PathHit {
    fn from(hit: HitRecord) -> Self {
        let HitRecord {
            subpath, index, t, ..
        } = hit;
        match hit.kind {
            0 => PathHit::None,
            1 => PathHit::Anchor { subpath, index },
            2 => PathHit::HandleIn { subpath, index },
            3 => PathHit::HandleOut { subpath, index },
            _ => PathHit::Segment { subpath, index, t },
        }
    }
}

impl PathShape {
    /// What lies within `tolerance` pixels of `at`, nearest first within
    /// each kind and the kinds in this order: an ANCHOR's point; with
    /// `handles`, a HANDLE that is off its point (one sitting on its point
    /// cannot be picked apart from the anchor); a SEGMENT, with the
    /// parameter of its nearest point. So an anchor wins over the segments
    /// that end on it. `handles` false never answers a handle: a press that
    /// cannot grab one (the Pen's plain click) must reach the segment a
    /// handle tip lies near. `None` for a miss, a negative or NaN tolerance,
    /// or a non-finite point.
    pub fn hit(&self, at: [f64; 2], tolerance: f64, handles: bool) -> PathHit {
        self.hit_at(at, tolerance, handles).0
    }

    /// [`Self::hit`] beside the distance it compared, 0 for a miss.
    pub(crate) fn hit_at(&self, at: [f64; 2], tolerance: f64, handles: bool) -> (PathHit, f64) {
        let shape = Records::from(self);
        let press = [at[0], at[1], tolerance];
        let (mut hit, mut distance) = ([HitRecord::default()], 0.0);
        blood::path_hit(
            &shape.anchors,
            &shape.subpaths,
            &press,
            handles,
            &mut hit,
            &mut distance,
        );
        (hit[0].into(), distance)
    }

    /// The subpath whose FILL lies under `at`. Each subpath is judged ALONE,
    /// whatever the shape's fill rule, by the nonzero winding of its outline
    /// flattened at [`SUBPATH_FLATNESS`]; an open subpath is closed by the
    /// straight line a fill adds. Among the subpaths that enclose the point
    /// the answer is the one with the smallest control box (the innermost: a
    /// hole drawn inside a blob is reachable whichever was drawn first), a tie
    /// going to the later subpath, which draws on top. `None`: nothing
    /// encloses the point, the point is not finite, or the shape flattens past
    /// the flattener's point cap.
    pub fn subpath_at(&self, at: [f64; 2]) -> Option<usize> {
        let shape = Records::from(self);
        let (mut index, mut found) = (0, false);
        blood::path_subpath_at(&shape.anchors, &shape.subpaths, &at, &mut index, &mut found);
        found.then_some(index)
    }

    /// The shape with one more anchor ON segment `segment` of `subpath`, at
    /// parameter `t` ([`PathHit::Segment`]'s), the outline unchanged: a
    /// curved segment is split by de Casteljau — the new anchor is smooth,
    /// and the two anchors it sits between have the handle facing it
    /// shortened — and a straight one gets a corner at that fraction of its
    /// length. `None` (nothing to insert): no such subpath or segment, a `t`
    /// that is NaN or not strictly between 0 and 1, or a shape already at
    /// [`MAX_PATH_ANCHORS`]. The outline is kept to the model's four
    /// decimals.
    pub fn inserting_anchor(&self, subpath: usize, segment: usize, t: f64) -> Option<Self> {
        let path = self.subpaths.get(subpath)?;
        let mut anchors: Vec<AnchorRecord> = path.anchors.iter().map(AnchorRecord::from).collect();
        let (mut added, mut found) = ([AnchorRecord::default()], false);
        blood::path_insert(
            &mut anchors,
            u64::from(path.closed),
            self.anchor_count(),
            segment,
            t,
            &mut added,
            &mut found,
        );
        if !found {
            return None;
        }
        anchors.insert(segment + 1, added[0]);
        let mut out = self.clone();
        out.subpaths[subpath].anchors = anchors.iter().map(Anchor::from).collect();
        Some(out)
    }

    /// The shape with anchor `anchor` of `subpath` converted. To a CORNER
    /// (`smooth` false): both handles go onto the point. To a SMOOTH anchor:
    /// the handles are laid along the line from the previous anchor to the
    /// next one (the neighbours a closed subpath wraps to), each a third of
    /// the way to its neighbour — the usual automatic handle; an end of an
    /// open subpath has one neighbour and gets the one handle facing it, and
    /// when both neighbours are the same point the handles lie across the
    /// line to it. `None`: no such subpath or anchor, an anchor that is
    /// already exactly that (an identical shape would be a phantom edit), or
    /// a smooth request with no neighbour at a different point to aim at.
    pub fn converting_anchor(&self, subpath: usize, anchor: usize, smooth: bool) -> Option<Self> {
        let path = self.subpaths.get(subpath)?;
        let anchors: Vec<AnchorRecord> = path.anchors.iter().map(AnchorRecord::from).collect();
        let flags = u32::from(path.closed) | u32::from(smooth) << 1;
        let (mut converted, mut found) = ([AnchorRecord::default()], false);
        blood::path_convert(&anchors, flags, anchor, &mut converted, &mut found);
        if !found {
            return None;
        }
        let mut out = self.clone();
        out.subpaths[subpath].anchors[anchor] = Anchor::from(&converted[0]);
        Some(out)
    }
}
