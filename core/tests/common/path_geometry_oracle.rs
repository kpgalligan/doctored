//! `path_geometry` as the core ran it before Blood, for `blood_paths.rs`.

use doctored_core::path_geometry as live;

use crate::artwork_coverage_oracle;
use crate::artwork_ops_coverage_oracle;
use crate::job_oracle::JobContext;

/// The most anchors one shape may hold. Three outline points per anchor keeps
/// the largest shape (98,304 points) well inside
/// `artwork_coverage_oracle::MAX_PATH_POINTS`.
pub const MAX_PATH_ANCHORS: usize = 32_768;
/// The most subpaths one shape may hold.
pub const MAX_SUBPATHS: usize = 4_096;
/// The largest magnitude a coordinate may have. It is several times the
/// longest canvas side this build allows, so a handle may sit far outside the
/// canvas, and small enough that a quantized coordinate prints in at most
/// twelve characters (`-999999.9999`), which the `.rz` size bound relies on.
pub const MAX_COORDINATE: f64 = 1_000_000.0;
/// The most points [`PathShape::flattened`] answers over all subpaths
/// (16 MiB of points). A path drawn on a canvas flattens to a few thousand
/// at a quarter pixel; only a curve spanning much of the coordinate wall at
/// a tiny tolerance reaches this, and it is refused instead of allocated.
pub const MAX_FLATTENED_POINTS: usize = 1_048_576;
/// The finest flatten tolerance, in pixels: `artwork_coverage`'s own
/// flatness. A smaller request is flattened at this.
pub const MIN_FLATTEN_TOLERANCE: f64 = 1.0 / 4096.0;

pub type Point = [f64; 2];

/// One anchor: its point and the two handles of the segments that meet at it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub point: [f64; 2],
    /// The second control point of the segment ARRIVING at this anchor.
    pub handle_in: [f64; 2],
    /// The first control point of the segment LEAVING this anchor.
    pub handle_out: [f64; 2],
    /// An editing hint: the host keeps the two handles collinear.
    pub smooth: bool,
}

impl Anchor {
    /// A corner anchor: both handles on the point.
    pub fn corner(point: [f64; 2]) -> Self {
        Anchor {
            point,
            handle_in: point,
            handle_out: point,
            smooth: false,
        }
    }
}

/// One contour.
#[derive(Clone, Debug, PartialEq)]
pub struct Subpath {
    pub anchors: Vec<Anchor>,
    pub closed: bool,
}

/// How overlapping contours combine when the shape is filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

/// How one subpath's own region folds into the regions before it: union,
/// difference, intersection or symmetric difference. The crate's one home
/// for the operation: a shape's JSON name and a PSD path record's word
/// (`vector_mask_combine::op_from_word`) both read into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubpathOp {
    Unite,
    Subtract,
    Intersect,
    Exclude,
}

impl SubpathOp {
    /// The operation an FFI code names (`dr_artwork_path_coverage`'s `ops`):
    /// 0 unite, 1 subtract, 2 intersect, 3 exclude, the declaration order;
    /// `None` for any other code.
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Unite),
            1 => Some(Self::Subtract),
            2 => Some(Self::Intersect),
            3 => Some(Self::Exclude),
            _ => None,
        }
    }
}

/// A whole path: every contour, the fill rule and, when it holds them, one
/// operation per subpath (the module doc's Model). An empty shape (no
/// subpath) is valid and covers nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct PathShape {
    pub subpaths: Vec<Subpath>,
    pub fill_rule: FillRule,
    pub ops: Option<Vec<SubpathOp>>,
}

impl Default for PathShape {
    fn default() -> Self {
        PathShape {
            subpaths: Vec::new(),
            fill_rule: FillRule::NonZero,
            ops: None,
        }
    }
}

/// What [`PathShape::hit`] found under a point. `index` is the anchor's
/// index in its subpath, or the segment's (the module doc's numbering).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathHit {
    None,
    Anchor {
        subpath: usize,
        index: usize,
    },
    HandleIn {
        subpath: usize,
        index: usize,
    },
    HandleOut {
        subpath: usize,
        index: usize,
    },
    /// The nearest point of segment `index`, at parameter `t` in `[0, 1]`:
    /// the cubic's own parameter on a curved segment, the fraction of the
    /// length on a straight one. It is what
    /// [`PathShape::inserting_anchor`] takes.
    Segment {
        subpath: usize,
        index: usize,
        t: f64,
    },
}

pub fn lerp(a: Point, b: Point, t: f64) -> Point {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// Whether the segment between two anchors is a straight line: both handles
/// sit on their points. [`PathShape::commands`] draws it with a line verb.
pub fn is_line(a: &Anchor, b: &Anchor) -> bool {
    a.handle_out == a.point && b.handle_in == b.point
}

impl Subpath {
    /// How many segments the subpath has (the module doc's rule).
    pub fn segment_count(&self) -> usize {
        let n = self.anchors.len();
        match (n, self.closed) {
            (0, _) => 0,
            (1, true) => {
                let only = &self.anchors[0];
                usize::from(only.handle_out != only.point || only.handle_in != only.point)
            }
            (_, true) => n,
            (_, false) => n - 1,
        }
    }

    /// The two anchors segment `index` joins.
    pub fn segment(&self, index: usize) -> Option<(&Anchor, &Anchor)> {
        (index < self.segment_count()).then(|| {
            (
                &self.anchors[index],
                &self.anchors[(index + 1) % self.anchors.len()],
            )
        })
    }
}

/// The working memory [`PathShape::coverage`] may hold over a `width` x
/// `height` window, beyond the shape itself: the rasterizer's edge and
/// cluster lists at `artwork_coverage_oracle::MAX_PATH_EDGES` (196 bytes an edge,
/// 118 MiB with its growth margin), the u16 plane it answers and its
/// per-row accumulation planes. The master copy of this figure, with its
/// itemization, is `ffi_artwork::dr_artwork_path_coverage`; the two move
/// together with `MAX_PATH_EDGES`.
pub fn coverage_scratch(width: u32, height: u32) -> u64 {
    118 * 1024 * 1024 + u64::from(width) * u64::from(height) * 2 + u64::from(width) * 24
}

/// `style_json`'s quantizer.
pub fn q4_f64(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

/// A coordinate as the model stores it: quantized, with `-0.0` folded into
/// `0.0` so the printed form has one spelling.
pub fn stored(v: f64) -> f64 {
    let v = q4_f64(v);
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

/// A MAPPED coordinate as the model stores it. A map can send a point past
/// the coordinate wall or, for a projective map, to no finite value at all; a
/// path is never dropped, so such a coordinate is put on the wall (0 for a
/// NaN). This is float safety at ±1,000,000 px, not a clamp into the canvas.
pub fn stored_mapped(v: f64) -> f64 {
    if v.is_nan() {
        return 0.0;
    }
    stored(v.clamp(-MAX_COORDINATE, MAX_COORDINATE))
}

/// The refusal of more than [`MAX_SUBPATHS`] subpaths (shared with
/// `artwork_ops_coverage`).
pub fn too_many_subpaths() -> String {
    format!("too many subpaths in a path (max {MAX_SUBPATHS})")
}

fn too_many_anchors() -> String {
    format!("too many anchors in a path (max {MAX_PATH_ANCHORS})")
}

const EMPTY_SUBPATH: &str = "a subpath needs at least one anchor";

/// A shape whose operation list is not one per subpath.
const OPS_MISMATCH: &str = "a path's operations do not match its subpaths";

impl From<live::SubpathOp> for SubpathOp {
    fn from(op: live::SubpathOp) -> Self {
        match op {
            live::SubpathOp::Unite => Self::Unite,
            live::SubpathOp::Subtract => Self::Subtract,
            live::SubpathOp::Intersect => Self::Intersect,
            live::SubpathOp::Exclude => Self::Exclude,
        }
    }
}

impl From<&live::PathShape> for PathShape {
    fn from(shape: &live::PathShape) -> Self {
        let anchor = |a: &live::Anchor| Anchor {
            point: a.point,
            handle_in: a.handle_in,
            handle_out: a.handle_out,
            smooth: a.smooth,
        };
        let subpath = |s: &live::Subpath| Subpath {
            anchors: s.anchors.iter().map(anchor).collect(),
            closed: s.closed,
        };
        let ops = shape.ops.as_ref();
        PathShape {
            subpaths: shape.subpaths.iter().map(subpath).collect(),
            fill_rule: match shape.fill_rule {
                live::FillRule::NonZero => FillRule::NonZero,
                live::FillRule::EvenOdd => FillRule::EvenOdd,
            },
            ops: ops.map(|ops| ops.iter().map(|&op| op.into()).collect()),
        }
    }
}

impl PathShape {
    /// Why this shape may not be stored, or `None`: the rules
    /// [`Self::from_value`] enforces, for a shape built in memory, and an
    /// operation list that is not one per subpath.
    pub fn refusal(&self) -> Option<String> {
        if self.subpaths.len() > MAX_SUBPATHS {
            return Some(too_many_subpaths());
        }
        if self
            .ops
            .as_ref()
            .is_some_and(|ops| ops.len() != self.subpaths.len())
        {
            return Some(OPS_MISMATCH.into());
        }
        if self.subpaths.iter().any(|s| s.anchors.is_empty()) {
            return Some(EMPTY_SUBPATH.into());
        }
        if self.anchor_count() > MAX_PATH_ANCHORS {
            return Some(too_many_anchors());
        }
        let inside = |v: f64| v.is_finite() && stored(v).abs() <= MAX_COORDINATE;
        if !self
            .subpaths
            .iter()
            .flat_map(|s| &s.anchors)
            .flat_map(|a| [a.point, a.handle_in, a.handle_out])
            .flatten()
            .all(inside)
        {
            return Some(format!(
                "a path coordinate is not finite or is outside ±{MAX_COORDINATE}"
            ));
        }
        None
    }

    /// The shape as the model stores it — every coordinate quantized, and an
    /// empty operation list (a shape of no subpath) as none — or its
    /// [`Self::refusal`].
    pub fn validated(mut self) -> Result<Self, String> {
        if let Some(reason) = self.refusal() {
            return Err(reason);
        }
        if self.ops.as_ref().is_some_and(Vec::is_empty) {
            self.ops = None;
        }
        for anchor in self.subpaths.iter_mut().flat_map(|s| &mut s.anchors) {
            for p in [
                &mut anchor.point,
                &mut anchor.handle_in,
                &mut anchor.handle_out,
            ] {
                *p = [stored(p[0]), stored(p[1])];
            }
        }
        Ok(self)
    }

    /// The anchors of every subpath.
    pub fn anchor_count(&self) -> usize {
        self.subpaths.iter().map(|s| s.anchors.len()).sum()
    }

    /// The FILL outline as `artwork_coverage`'s verbs (0 move, 1 line, 3
    /// cubic, 4 close) and their points, shifted so `origin` becomes (0, 0).
    /// A segment whose two handles sit on their points is a line. Every
    /// subpath ends with a close: a closed one after its closing segment, an
    /// open one in place of it (the straight closure a fill uses).
    pub fn commands(&self, origin: (f64, f64)) -> (Vec<u8>, Vec<[f64; 2]>) {
        let at = |p: [f64; 2]| [p[0] - origin.0, p[1] - origin.1];
        let mut verbs = Vec::new();
        let mut points = Vec::new();
        for subpath in &self.subpaths {
            let Some(first) = subpath.anchors.first() else {
                continue;
            };
            verbs.push(0);
            points.push(at(first.point));
            let mut segment = |a: &Anchor, b: &Anchor| {
                if a.handle_out == a.point && b.handle_in == b.point {
                    verbs.push(1);
                    points.push(at(b.point));
                } else {
                    verbs.push(3);
                    points.extend([at(a.handle_out), at(b.handle_in), at(b.point)]);
                }
            };
            for pair in subpath.anchors.windows(2) {
                segment(&pair[0], &pair[1]);
            }
            if subpath.closed {
                let last = &subpath.anchors[subpath.anchors.len() - 1];
                // A one-anchor closed subpath has a closing segment only when
                // a handle makes it a loop.
                if subpath.anchors.len() > 1
                    || last.handle_out != last.point
                    || last.handle_in != last.point
                {
                    segment(last, first);
                }
            }
            verbs.push(4);
        }
        (verbs, points)
    }

    /// The box `[min x, min y, max x, max y]` of every point and handle — the
    /// control hull, which contains the curve. `None` for an empty shape.
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let mut all = self
            .subpaths
            .iter()
            .flat_map(|s| &s.anchors)
            .flat_map(|a| [a.point, a.handle_in, a.handle_out]);
        let first = all.next()?;
        Some(all.fold([first[0], first[1], first[0], first[1]], |b, p| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        }))
    }

    /// Every point and handle through `map`, stored as the model stores a
    /// coordinate. Nothing is dropped; a coordinate the map sends past
    /// [`MAX_COORDINATE`] or to no finite value lands on the wall (0 for a
    /// NaN), so a mapped shape is always one [`Self::refusal`] accepts.
    pub fn mapped(&self, map: impl Fn(f64, f64) -> (f64, f64)) -> Self {
        let point = |p: [f64; 2]| {
            let (x, y) = map(p[0], p[1]);
            [stored_mapped(x), stored_mapped(y)]
        };
        PathShape {
            subpaths: self
                .subpaths
                .iter()
                .map(|subpath| Subpath {
                    anchors: subpath
                        .anchors
                        .iter()
                        .map(|a| Anchor {
                            point: point(a.point),
                            handle_in: point(a.handle_in),
                            handle_out: point(a.handle_out),
                            smooth: a.smooth,
                        })
                        .collect(),
                    closed: subpath.closed,
                })
                .collect(),
            fill_rule: self.fill_rule,
            ops: self.ops.clone(),
        }
    }

    /// [`Self::mapped`] by the affine `m = [a, b, c, d, tx, ty]`, the
    /// convention of `doc_transform::Affine::apply`: `x' = a·x + c·y + tx`,
    /// `y' = b·x + d·y + ty`.
    pub fn transformed(&self, m: [f64; 6]) -> Self {
        self.mapped(|x, y| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]))
    }

    /// Whether the shape covers everything its subpaths do not reach: its
    /// operations' fold holds with every subpath outside
    /// (`artwork_ops_coverage_oracle::holds_outside`), so the first subtracts and no
    /// later one intersects. A shape without operations never is.
    pub fn unbounded(&self) -> bool {
        self.ops
            .as_deref()
            .is_some_and(artwork_ops_coverage_oracle::holds_outside)
    }

    /// The shape's FILL as u16 area coverage over the `width` x `height`
    /// window whose top-left pixel is canvas pixel `origin`, row-major:
    /// 65535 is a wholly covered pixel. It is `artwork_coverage_oracle::rasterize`
    /// over [`Self::commands`] under the shape's fill rule — the crate's one
    /// coverage rasterizer — or, for a shape holding operations,
    /// `artwork_ops_coverage_oracle::rasterize_ops` over the same commands. With
    /// `anti_alias` false each sample is cut at one half (32768 and above is
    /// 65535, anything less 0). An empty shape covers nothing. `Err` is the
    /// rasterizer's own refusal (a zero or oversized window, its edge and
    /// work caps) or a cancellation.
    pub fn coverage(
        &self,
        origin: (i32, i32),
        width: u32,
        height: u32,
        anti_alias: bool,
        job: JobContext<'_>,
    ) -> Result<Vec<u16>, String> {
        let (verbs, points) = self.commands((f64::from(origin.0), f64::from(origin.1)));
        let even_odd = self.fill_rule == FillRule::EvenOdd;
        let mut coverage = match &self.ops {
            None => {
                artwork_coverage_oracle::rasterize(&verbs, &points, width, height, even_odd, job)?
            }
            Some(ops) => artwork_ops_coverage_oracle::rasterize_ops(
                &verbs, &points, ops, width, height, even_odd, job,
            )?,
        };
        if !anti_alias {
            for sample in &mut coverage {
                *sample = if *sample >= 32768 { u16::MAX } else { 0 };
            }
        }
        Ok(coverage)
    }
}
