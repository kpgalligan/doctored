//! BÉZIER PATH GEOMETRY — the kernel under `doc_path`: the path model,
//! its JSON, its caps, the outline verbs `artwork_coverage` rasterizes, the
//! control box and the point maps. It names no document type.
//!
//! **Model.** A [`PathShape`] is a fill rule and a list of [`Subpath`]s; a
//! subpath is a list of [`Anchor`]s and a `closed` flag. An anchor holds its
//! point and two handles, all ABSOLUTE canvas coordinates in the canvas's
//! continuous space (the top-left corner of pixel `(x, y)` is `(x, y)`). The
//! segment from anchor `a` to the next anchor `b` is the cubic
//! `(a.point, a.handle_out, b.handle_in, b.point)`, and a straight line when
//! both handles sit on their points. A closed subpath also has the segment
//! from its last anchor back to its first; an open one is closed by a straight
//! line for FILL only. `smooth` is an editing hint (the host keeps a smooth
//! anchor's handles collinear) and changes no geometry.
//!
//! A shape may also HOLD OPERATIONS (`ops`, one [`SubpathOp`] per subpath;
//! `designs/v1-paths-held-subpaths.md`). Without them the subpaths' windings
//! are summed under the fill rule, as always. With them each subpath's own
//! region is taken under the fill rule on its own winding, and the regions
//! fold in order (unite, subtract, intersect, exclude), from everything when
//! the first subtracts and from nothing otherwise; when no later one
//! intersects, the shape covers what its subpaths do not reach
//! ([`PathShape::unbounded`]).
//! Every operation `unite` is not the same shape as none: a counter-wound
//! hole is filled by the union and cut by the summed winding. The list is
//! one per subpath ([`PathShape::refusal`]), and every map keeps it.
//!
//! **Quantization.** Every stored coordinate is quantized to four decimals by
//! `style_json::q4_f64`, the crate's one quantizer, when a shape is read
//! ([`PathShape::from_value`]), mapped ([`PathShape::mapped`]) or written
//! ([`PathShape::to_value`]). The stored value is therefore its own canonical
//! form: what a host reads back, echoes in, saves and reopens are all equal,
//! so an echoed shape is refused as unchanged instead of registering a
//! phantom edit. 1e-4 px is far below anything a path is drawn or rasterized
//! at, and a map applied a thousand times drifts by at most a tenth of a
//! pixel.
//!
//! **Caps.** [`MAX_PATH_ANCHORS`] and [`MAX_SUBPATHS`] bound one shape and
//! [`MAX_COORDINATE`] bounds every coordinate; `doc_path` adds the document
//! caps. A subpath with no anchor is refused, which is what lets a shape's
//! encoded size be bounded per anchor (`doc_path::MAX_DOCUMENT_PATH_ANCHORS`).
//!
//! **JSON**, the one form that crosses the FFI, is stored in `.rz` and is the
//! MCP `subpaths` argument:
//! `{"fill_rule":"nonzero"|"evenodd","subpaths":[{"closed":bool,"anchors":
//! [{"x":f,"y":f,"in":[x,y],"out":[x,y],"smooth":bool}]}]}`. `in` and `out`
//! default to the point, `smooth` and `closed` to false and `fill_rule` to
//! `nonzero`; an anchor may also be the pair `[x, y]`, a corner. A shape
//! holding operations gives EVERY subpath `"op":"unite"|"subtract"|
//! "intersect"|"exclude"`; one without writes no `op` key (the prior JSON),
//! and a shape some of whose subpaths carry one and others not is refused.
//!
//! **Segments.** Segment `i` of a subpath runs from anchor `i` to anchor
//! `i + 1`; a closed subpath's last segment (index `n − 1`) runs from its
//! last anchor back to its first. An open subpath of `n` anchors has `n − 1`
//! segments: the straight closure a fill adds is not one. A closed subpath of
//! ONE anchor has a segment only when a handle makes it a loop.
//!
//! **Coverage** ([`PathShape::coverage`]) is `artwork_coverage::rasterize`
//! over [`PathShape::commands`] and nothing else: the crate's one analytic
//! area rasterizer, so a path's fill, its selection and its vector mask all
//! agree with a shape layer drawn from the same outline. A shape holding
//! operations goes to its sibling `artwork_ops_coverage::rasterize_ops` over
//! the same commands, which folds the subpaths per run between crossings, so
//! a shared edge leaves no seam. A hard edge is that same coverage cut at one
//! half.
//!
//! **Flattening** ([`PathShape::flattened`]) is for what FOLLOWS the outline
//! (a stroke, the canvas overlay), at the caller's tolerance; the master copy
//! of the subdivision is `artwork_coverage::cubic`, which flattens for
//! coverage at a fixed 1/4096 px and emits edges, not points. It lives in
//! `path_flatten`; the Pen's hit test and anchor edits
//! ([`PathShape::hit`], [`PathShape::inserting_anchor`],
//! [`PathShape::converting_anchor`]) live in `path_edit`.
//!
//! The geometry (the quantizer, the segments, the outline, the box, the maps' storing, the coverage) runs in
//! `blood/path_geometry.blood`, which takes a shape as [`Records`]. The JSON, the caps and the refusals'
//! sentences are here.

use serde_json::{json, Map, Value};

use crate::artwork_coverage::rasterized;
use crate::artwork_ops_coverage::{codes, holds_outside};
use crate::blood;
use crate::blood_host::Lists;
use crate::job_control::JobContext;
use crate::precision_image::pixel_count;

/// The most anchors one shape may hold. Three outline points per anchor keeps
/// the largest shape (98,304 points) well inside
/// `artwork_coverage::MAX_PATH_POINTS`.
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

/// An [`Anchor`] as Blood takes it (`path_geometry.Anchor`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct AnchorRecord {
    pub(crate) point: [f64; 2],
    pub(crate) handle_in: [f64; 2],
    pub(crate) handle_out: [f64; 2],
    pub(crate) smooth: u64,
}

impl From<&Anchor> for AnchorRecord {
    fn from(a: &Anchor) -> Self {
        AnchorRecord {
            point: a.point,
            handle_in: a.handle_in,
            handle_out: a.handle_out,
            smooth: u64::from(a.smooth),
        }
    }
}

impl From<&AnchorRecord> for Anchor {
    fn from(a: &AnchorRecord) -> Self {
        Anchor {
            point: a.point,
            handle_in: a.handle_in,
            handle_out: a.handle_out,
            smooth: a.smooth != 0,
        }
    }
}

/// A [`Subpath`] as Blood takes it: how many of the shape's anchors are its own, and its `closed` flag.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SubpathRecord {
    pub(crate) count: u64,
    pub(crate) closed: u64,
}

/// A shape as Blood takes it: every subpath's anchors in one list, and how the list is cut.
pub(crate) struct Records {
    pub(crate) anchors: Vec<AnchorRecord>,
    pub(crate) subpaths: Vec<SubpathRecord>,
}

impl From<&PathShape> for Records {
    fn from(shape: &PathShape) -> Self {
        let anchors = shape.subpaths.iter().flat_map(|s| &s.anchors);
        let subpath = |s: &Subpath| SubpathRecord {
            count: s.anchors.len() as u64,
            closed: u64::from(s.closed),
        };
        Records {
            anchors: anchors.map(AnchorRecord::from).collect(),
            subpaths: shape.subpaths.iter().map(subpath).collect(),
        }
    }
}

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
    /// The JSON name.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Unite => "unite",
            Self::Subtract => "subtract",
            Self::Intersect => "intersect",
            Self::Exclude => "exclude",
        }
    }

    /// The operation a JSON name names, `None` for an unknown one.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name {
            "unite" => Some(Self::Unite),
            "subtract" => Some(Self::Subtract),
            "intersect" => Some(Self::Intersect),
            "exclude" => Some(Self::Exclude),
            _ => None,
        }
    }

    /// The operation an FFI code names (`dr_artwork_path_coverage`'s `ops`):
    /// 0 unite, 1 subtract, 2 intersect, 3 exclude, the declaration order;
    /// `None` for any other code.
    pub(crate) fn from_code(code: u8) -> Option<Self> {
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

/// The working memory [`PathShape::coverage`] may hold over a `width` x
/// `height` window, beyond the shape itself: the rasterizer's edge and
/// cluster lists at `artwork_coverage::MAX_PATH_EDGES` (196 bytes an edge,
/// 118 MiB with its growth margin), the u16 plane it answers and its
/// per-row accumulation planes. The master copy of this figure, with its
/// itemization, is `ffi_artwork::dr_artwork_path_coverage`; the two move
/// together with `MAX_PATH_EDGES`.
pub(crate) fn coverage_scratch(width: u32, height: u32) -> u64 {
    118 * 1024 * 1024 + u64::from(width) * u64::from(height) * 2 + u64::from(width) * 24
}

/// A coordinate as the model stores it: quantized, with `-0.0` folded into
/// `0.0` so the printed form has one spelling.
pub(crate) fn stored(v: f64) -> f64 {
    let mut out = 0.0;
    blood::path_stored(v, &mut out);
    out
}

/// One coordinate out of JSON: a finite number inside the wall, quantized
/// FIRST so what is stored is exactly what was range-checked.
fn coordinate(v: &Value) -> Result<f64, String> {
    let v = v.as_f64().ok_or("a path coordinate must be a number")?;
    if !v.is_finite() {
        return Err("a path coordinate must be finite".into());
    }
    let v = stored(v);
    if v.abs() > MAX_COORDINATE {
        return Err(format!("a path coordinate is outside ±{MAX_COORDINATE}"));
    }
    Ok(v)
}

/// A `[x, y]` pair out of JSON.
fn pair(v: &Value) -> Result<[f64; 2], String> {
    match v.as_array().map(Vec::as_slice) {
        Some([x, y]) => Ok([coordinate(x)?, coordinate(y)?]),
        _ => Err("a path point must be an [x, y] pair".into()),
    }
}

fn anchor(v: &Value) -> Result<Anchor, String> {
    if v.is_array() {
        return Ok(Anchor::corner(pair(v)?));
    }
    let object = v
        .as_object()
        .ok_or("a path anchor must be an object or an [x, y] pair")?;
    let point = [
        coordinate(object.get("x").ok_or("a path anchor needs x")?)?,
        coordinate(object.get("y").ok_or("a path anchor needs y")?)?,
    ];
    let handle = |key: &str| object.get(key).map_or(Ok(point), pair);
    Ok(Anchor {
        point,
        handle_in: handle("in")?,
        handle_out: handle("out")?,
        smooth: flag(object, "smooth")?,
    })
}

/// An optional boolean key; absent is false.
fn flag(object: &Map<String, Value>, key: &str) -> Result<bool, String> {
    match object.get(key) {
        None => Ok(false),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| format!("a path's {key} must be a boolean")),
    }
}

/// The refusal of more than [`MAX_SUBPATHS`] subpaths (shared with
/// `artwork_ops_coverage`).
pub(crate) fn too_many_subpaths() -> String {
    format!("too many subpaths in a path (max {MAX_SUBPATHS})")
}

fn too_many_anchors() -> String {
    format!("too many anchors in a path (max {MAX_PATH_ANCHORS})")
}

const EMPTY_SUBPATH: &str = "a subpath needs at least one anchor";

/// A shape whose operation list is not one per subpath.
const OPS_MISMATCH: &str = "a path's operations do not match its subpaths";

/// A subpath's optional `op` key: absent or null is none.
fn subpath_op(entry: &Map<String, Value>) -> Result<Option<SubpathOp>, String> {
    match entry.get("op") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .and_then(SubpathOp::from_name)
            .map(Some)
            .ok_or_else(|| "a subpath's op must be unite, subtract, intersect or exclude".into()),
    }
}

impl PathShape {
    /// Reads the module doc's JSON. Refuses a value that is not that shape, a
    /// non-finite coordinate or one past [`MAX_COORDINATE`], more than
    /// [`MAX_SUBPATHS`] subpaths or [`MAX_PATH_ANCHORS`] anchors, a subpath
    /// with no anchor, an unknown `op` and a shape some of whose subpaths
    /// carry an `op` and others not (naming the first without). Both counts
    /// are checked against the array lengths before an anchor is read.
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let object = v.as_object().ok_or("a path shape must be an object")?;
        let fill_rule = match object.get("fill_rule").map(Value::as_str) {
            None | Some(Some("nonzero")) => FillRule::NonZero,
            Some(Some("evenodd")) => FillRule::EvenOdd,
            Some(_) => return Err("a path's fill_rule must be nonzero or evenodd".into()),
        };
        let list = object
            .get("subpaths")
            .and_then(Value::as_array)
            .ok_or("a path shape needs a subpaths array")?;
        if list.len() > MAX_SUBPATHS {
            return Err(too_many_subpaths());
        }
        let mut subpaths = Vec::with_capacity(list.len());
        let mut ops = Vec::with_capacity(list.len());
        let mut total = 0usize;
        for entry in list {
            let entry = entry.as_object().ok_or("a subpath must be an object")?;
            let anchors = entry
                .get("anchors")
                .and_then(Value::as_array)
                .ok_or("a subpath needs an anchors array")?;
            if anchors.is_empty() {
                return Err(EMPTY_SUBPATH.into());
            }
            total += anchors.len();
            if total > MAX_PATH_ANCHORS {
                return Err(too_many_anchors());
            }
            subpaths.push(Subpath {
                anchors: anchors.iter().map(anchor).collect::<Result<_, _>>()?,
                closed: flag(entry, "closed")?,
            });
            ops.push(subpath_op(entry)?);
        }
        // All or none: a shape holds operations when every subpath names one.
        let ops = if ops.iter().any(Option::is_some) {
            if let Some(missing) = ops.iter().position(Option::is_none) {
                return Err(format!(
                    "subpath {missing} has no op while another subpath has one"
                ));
            }
            Some(ops.into_iter().flatten().collect())
        } else {
            None
        };
        Ok(PathShape {
            subpaths,
            fill_rule,
            ops,
        })
    }

    /// The module doc's JSON, every key written and every coordinate
    /// quantized, so `from_value(to_value())` is the shape itself. A shape
    /// without operations writes no `op` key, which is the prior JSON.
    pub fn to_value(&self) -> Value {
        let subpaths: Vec<Value> = self
            .subpaths
            .iter()
            .enumerate()
            .map(|(index, subpath)| {
                let anchors: Vec<Value> = subpath
                    .anchors
                    .iter()
                    .map(|a| {
                        json!({
                            "x": stored(a.point[0]),
                            "y": stored(a.point[1]),
                            "in": [stored(a.handle_in[0]), stored(a.handle_in[1])],
                            "out": [stored(a.handle_out[0]), stored(a.handle_out[1])],
                            "smooth": a.smooth,
                        })
                    })
                    .collect();
                let mut value = json!({"closed": subpath.closed, "anchors": anchors});
                if let Some(op) = self.ops.as_ref().and_then(|ops| ops.get(index)) {
                    value["op"] = json!(op.name());
                }
                value
            })
            .collect();
        json!({
            "fill_rule": match self.fill_rule {
                FillRule::NonZero => "nonzero",
                FillRule::EvenOdd => "evenodd",
            },
            "subpaths": subpaths,
        })
    }

    /// Why this shape may not be stored, or `None`: the rules
    /// [`Self::from_value`] enforces, for a shape built in memory, and an
    /// operation list that is not one per subpath.
    pub fn refusal(&self) -> Option<String> {
        let shape = Records::from(self);
        let held = self.ops.as_ref().map_or(-1, |ops| ops.len() as i64);
        match blood::path_refusal(&shape.anchors, &shape.subpaths, held) {
            2 => Some(too_many_subpaths()),
            3 => Some(OPS_MISMATCH.into()),
            4 => Some(EMPTY_SUBPATH.into()),
            5 => Some(too_many_anchors()),
            6 => Some(format!(
                "a path coordinate is not finite or is outside ±{MAX_COORDINATE}"
            )),
            _ => None,
        }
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
        let mut shape = Records::from(&self);
        blood::path_store(&mut shape.anchors);
        Ok(self.with_anchors(&shape.anchors))
    }

    /// The shape with `anchors` in place of its own, one for one.
    fn with_anchors(&self, anchors: &[AnchorRecord]) -> Self {
        let mut anchors = anchors.iter().map(Anchor::from);
        let subpath = |s: &Subpath| Subpath {
            anchors: anchors.by_ref().take(s.anchors.len()).collect(),
            closed: s.closed,
        };
        PathShape {
            subpaths: self.subpaths.iter().map(subpath).collect(),
            fill_rule: self.fill_rule,
            ops: self.ops.clone(),
        }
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
        let shape = Records::from(self);
        let origin = [origin.0, origin.1];
        let (_, lists) = Lists::taken(|context| {
            blood::path_commands(&shape.anchors, &shape.subpaths, &origin, context)
        })
        .expect("the host takes any lists");
        (lists.bytes, lists.points)
    }

    /// The box `[min x, min y, max x, max y]` of every point and handle — the
    /// control hull, which contains the curve. `None` for an empty shape.
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let (mut out, mut found) = ([0.0; 4], false);
        blood::path_bounds(&Records::from(self).anchors, &mut out, &mut found);
        found.then_some(out)
    }

    /// Every point and handle through `map`, stored as the model stores a
    /// coordinate. Nothing is dropped; a coordinate the map sends past
    /// [`MAX_COORDINATE`] or to no finite value lands on the wall (0 for a
    /// NaN), so a mapped shape is always one [`Self::refusal`] accepts.
    pub fn mapped(&self, map: impl Fn(f64, f64) -> (f64, f64)) -> Self {
        let mut anchors = Records::from(self).anchors;
        let corners = anchors
            .iter()
            .flat_map(|a| [a.point, a.handle_in, a.handle_out]);
        let mut points: Vec<[f64; 2]> = corners.map(|p| map(p[0], p[1]).into()).collect();
        blood::path_store_mapped(&mut points);
        for (a, p) in anchors.iter_mut().zip(points.as_chunks::<3>().0) {
            [a.point, a.handle_in, a.handle_out] = *p;
        }
        self.with_anchors(&anchors)
    }

    /// [`Self::mapped`] by the affine `m = [a, b, c, d, tx, ty]`, the
    /// convention of `doc_transform::Affine::apply`: `x' = a·x + c·y + tx`,
    /// `y' = b·x + d·y + ty`.
    pub fn transformed(&self, m: [f64; 6]) -> Self {
        let mut anchors = Records::from(self).anchors;
        blood::path_transform(&m, &mut anchors);
        self.with_anchors(&anchors)
    }

    /// Whether the shape covers everything its subpaths do not reach: its
    /// operations' fold holds with every subpath outside
    /// (`artwork_ops_coverage::holds_outside`), so the first subtracts and no
    /// later one intersects. A shape without operations never is.
    pub(crate) fn unbounded(&self) -> bool {
        self.ops.as_deref().is_some_and(holds_outside)
    }

    /// The shape's FILL as u16 area coverage over the `width` x `height`
    /// window whose top-left pixel is canvas pixel `origin`, row-major:
    /// 65535 is a wholly covered pixel. It is `artwork_coverage::rasterize`
    /// over [`Self::commands`] under the shape's fill rule — the crate's one
    /// coverage rasterizer — or, for a shape holding operations,
    /// `artwork_ops_coverage::rasterize_ops` over the same commands. With
    /// `anti_alias` false each sample is cut at one half (32768 and above is
    /// 65535, anything less 0). An empty shape covers nothing. `Err` is the
    /// rasterizer's own refusal (a zero or oversized window, its edge and
    /// work caps) or a cancellation.
    pub(crate) fn coverage(
        &self,
        origin: (i32, i32),
        width: u32,
        height: u32,
        anti_alias: bool,
        job: JobContext<'_>,
    ) -> Result<Vec<u16>, String> {
        let n = pixel_count(width, height)?;
        let shape = Records::from(self);
        let ops = self.ops.as_deref().map(codes).unwrap_or_default();
        let rule = u32::from(self.fill_rule == FillRule::EvenOdd)
            | u32::from(self.ops.is_some()) << 1
            | u32::from(!anti_alias) << 2;
        rasterized(n, |plane| {
            blood::path_coverage(
                &shape.anchors,
                &shape.subpaths,
                &ops,
                rule,
                &[origin.0, origin.1],
                &[width, height],
                plane,
                blood::host(&job),
            )
        })
    }
}
