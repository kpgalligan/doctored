//! Auto-Align Layers' Cylindrical and Spherical projections (phase
//! 2b-2) and the lens-corrected plane of Collage and Reposition (phase 2b-5):
//! the inverse map that reprojects one layer, a pinhole view, onto the
//! reference camera's cylinder or sphere (or through a plane map), its exact
//! forward map, and the destination rect. One value type over plain numbers; the adapters are
//! `doc_align_projection` and `precision_align_projection`, and the resample
//! is `puppet_render::render` through [`InverseMap`].
//!
//! THE CONVENTION. Canvas pixels, x right, y down, pixel centres at
//! half-integers. A layer is a pinhole view with its principal point at
//! `centre` and a focal length of `focal` pixels: its point q sees the ray
//! ((q − centre)/f, 1) of its own camera. `rotation` (row-major 3×3) maps a
//! ray of the REFERENCE camera to the same ray in this layer's camera. The
//! surface is the reference camera's, unrolled at `focal` pixels a radian: a
//! destination point p has the longitude θ = (p.x − origin.x)/f (positive to
//! the right), and
//! - Cylindrical: h = (p.y − origin.y)/f, the ray d = (sin θ, h, cos θ);
//! - Spherical: φ = (p.y − origin.y)/f, d = (sin θ cos φ, sin φ, cos θ cos φ),
//!
//! where `origin` is where the reference's optical axis (θ = 0 and h or
//! φ = 0) lands. The inverse takes r = R·d and q = centre + f·(r.x, r.y)/r.z.
//! The forward map is its exact inverse: d = Rᵀ·((q − centre)/f, 1),
//! θ = atan2(d.x, d.z), and h = d.y / hypot(d.x, d.z) or
//! φ = atan2(d.y, hypot(d.x, d.z)).
//!
//! THE LENS (phase 2b-4). A `distortion` k ≠ 0 makes the layer's
//! pixels the distorted image of the pinhole view: the pinhole point q_u
//! reads the layer at q = `lens_model::radial_map(c, R, q_u, [k, 0, 0], 1)`,
//! c and R the layer rect's `align_distortion::lens_frame`. The inverse
//! refuses a q_u past the first fold (`lens_model::radial_monotone`); the
//! forward map undistorts first (`lens_model::radial_unmap`, whose `None` is
//! the destination rect's [`FAR_SIDE`]). k = 0 takes neither branch, so the
//! map is bit-identical to the lens-free one.
//!
//! THE PLANE (phase 2b-5). Collage and Reposition with Geometric
//! Distortion: `map` (row-major 3×3, a similarity or a translation the host
//! reduced the registration to) takes the layer's CORRECTED canvas point to
//! the destination. The inverse takes u = `unmap`·p (u's w above 0), refuses a
//! u outside the clip rect (each layer keeps its own frame size, as take3's
//! Collage and Reposition D rows show), then reads the layer at the lens's q
//! as above. No focal, rotation, centre or origin: the surfaces' fields are
//! inert on the plane, and `map`/`unmap` are the identity on the surfaces.
//!
//! THE CLIP is Photoshop's index-space clip (phase 2b-5): a destination
//! pixel has content iff its centre's source lies in the layer's PIXEL-CENTRE
//! rect [x0 + ½, x0 + w − ½] × [y0 + ½, y0 + h − ½] (closed). A destination
//! point past the surface (|θ| > π, or Spherical |φ| > π/2), whose ray is
//! behind the layer's camera, or whose source point (and on the plane its
//! corrected point) lies outside that rect has no source and renders
//! transparent. The clip is what gives the projected layer a crisp edge, so
//! its content bounds are the projected rect itself; take2's Cylindrical
//! 974 × 399 is the union of three such rects.
//!
//! THE DESTINATION (phase 2b-5) is the pixel-span of the clip rect's
//! forward image: the pixel-centre perimeter walked every `PERIMETER_STEP`
//! (on the plane, its four corners through `map`, a homography mapping its
//! sides to segments) gives lo and hi per axis, and the rect runs from
//! ceil(lo − ½ − `RECT_SLACK`) to floor(hi − ½ + `RECT_SLACK`) + 1
//! (exclusive), at least one pixel: exactly the pixels whose centres the
//! image reaches. With the reference's axis on a pixel centre (the host's
//! `origin`) this reproduces all twelve of take2's and take3's rows (C rows
//! L/C/R 555/556/555 at x 0/209/419, Spherical 385 and Cylindrical 399 high);
//! the smallest margin is 0.09 px, the right layer's left edge. The Rotate
//! Canvas rule, ceil(bw) × ceil(bh) over the edge extent (2f·atan(½) =
//! 556.38), gives 557 and is rejected, as is 2b-2's outward rounding of the
//! edge extent (556/557/556). The map is continuous and one-to-one on the
//! rays in front of the layer's camera, so the image of the rect is the
//! region its perimeter's image bounds. A perimeter step whose θ jumps by
//! more than π crosses the surface's seam, behind the reference camera (the
//! layer reaches round past the far side; a 360° panorama is not built), and a
//! perimeter ray at a pole, or a plane corner whose w is not above 0, has no
//! image: both refuse [`FAR_SIDE`].
//!
//! EPSILONS, and why:
//! - `HORIZON` 1e-9 (relative): a ray with r.z at most 1e-9·|r| lands more
//!   than 1e9 focal lengths from the principal point, outside any layer the
//!   pixel limit admits, so refusing it loses nothing and keeps the division
//!   from overflowing into a point that merely looks finite.
//! - `POLE` 1e-12 (relative): a ray whose horizontal part is below 1e-12 of
//!   its length has no longitude worth the name; atan2 of two such numbers is
//!   rounding noise.
//! - `ORTHONORMAL` 1e-6 (the largest entry of RRᵀ − I): the host sends a
//!   polar factor converged to 1e-12 and written as JSON decimals, far inside
//!   it, while a skew of 1e-6 moves a point 6000 px out by 0.006 px, which no
//!   one would see; a matrix farther off is not a rotation the host meant.
//! - `PERIMETER_STEP` 0.5 px: the forward map's scale is about one
//!   destination pixel per layer pixel, so half-pixel samples of a smooth
//!   curve miss its extreme by the chord error step²/(8ρ), 0.0003 px at a
//!   curvature radius ρ of 100 px.
//! - `RECT_SLACK` 0.01 px: the widening of the pixel-span rule, thirty
//!   times that chord error and a ninth of take2's smallest margin (0.09 px),
//!   so a walk that falls just short of a pixel centre the true image reaches
//!   still counts it, and no pixel the image misses by more is added.
//!
//! The maps, their refusals and the rect are `blood/align_projection.blood`'s; Rust keeps the value they are
//! made from and the refusals' wording.
use crate::blood;
use crate::doc::MAX_PIXELS;
use crate::puppet_mesh::{Place, Rect};
use crate::puppet_render::InverseMap;

/// The tail of the refusal a layer that reaches round past the far side
/// answers; the adapters prefix it with the feature and the layer.
pub const FAR_SIDE: &str = "it reaches round past the far side of the projection.";
pub const PIXEL_LIMIT_REFUSAL: &str =
    "Auto-Align Layers would make the layer larger than the pixel limit.";

/// The surface a layer is reprojected onto, by its code in Blood.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u64)]
pub enum ProjectionKind {
    #[default]
    Cylindrical = 0,
    Spherical = 1,
    Plane = 2,
}

/// One layer's reprojection; see the module doc for every field.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct LayerProjection {
    kind: ProjectionKind,
    focal: f64,
    rotation: [f64; 9],
    centre: [f64; 2],
    origin: [f64; 2],
    source: Place,
    distortion: f64,
    /// The plane's corrected point to destination; identity on the surfaces.
    map: [f64; 9],
    /// `map`'s inverse.
    unmap: [f64; 9],
}

/// `out`, or the refusal the export answered.
fn checked<T>(answer: i32, out: T) -> Result<T, String> {
    let refusal = match answer {
        3 => "project layer focal must be a finite number above 0",
        4 => "project layer centre and origin must be finite",
        5 => "project layer rotation must be an orthonormal 3x3 matrix with determinant 1",
        6 => "project layer map must be invertible with a positive determinant",
        7 => FAR_SIDE,
        8 => PIXEL_LIMIT_REFUSAL,
        _ => return Ok(out),
    };
    Err(refusal.into())
}

impl LayerProjection {
    /// The projection, refusing a focal that is not finite or not above 0
    /// and a rotation that is not finite, not orthonormal within
    /// `ORTHONORMAL` or a reflection. `centre` and `origin` must be finite;
    /// `distortion` is the lens coefficient (module doc), checked by the
    /// adapter (`align_distortion::folds`).
    pub fn new(
        kind: ProjectionKind,
        focal: f64,
        rotation: [f64; 9],
        centre: [f64; 2],
        origin: [f64; 2],
        source: Rect,
        distortion: f64,
    ) -> Result<Self, String> {
        let mut out = Self::default();
        let answer = blood::projection_new(
            kind as u64,
            focal,
            &rotation,
            &centre,
            &origin,
            &[source.into()],
            distortion,
            &mut out,
        );
        checked(answer, out)
    }

    /// The plane (module doc): `map` takes the layer's CORRECTED canvas point
    /// to the destination. Refuses a map that is not finite or whose
    /// determinant is not above 0 (or whose inverse is not finite).
    /// `distortion` is checked by the adapter, as on the surfaces.
    pub fn plane(map: [f64; 9], source: Rect, distortion: f64) -> Result<Self, String> {
        let mut out = Self::default();
        let answer = blood::projection_plane(&map, &[source.into()], distortion, &mut out);
        checked(answer, out)
    }

    /// The canvas point of the layer that the destination point `p` comes
    /// from, or `None` where the module doc's clip says there is none.
    pub fn inverse(&self, p: [f64; 2]) -> Option<[f64; 2]> {
        let (mut out, mut found) = ([0.0; 2], false);
        blood::projection_inverse(std::slice::from_ref(self), &p, &mut out, &mut found);
        found.then_some(out)
    }

    /// The destination rect: the pixel-span of the clip rect's image (the
    /// module doc). Refuses [`FAR_SIDE`] for a perimeter that crosses the
    /// seam or meets a pole (on the plane, a corner whose w is not above 0),
    /// and [`PIXEL_LIMIT_REFUSAL`] for a rect past `MAX_PIXELS` or an origin
    /// past i32.
    pub fn dest_rect(&self) -> Result<Rect, String> {
        let mut out = Place::default();
        let one = std::slice::from_ref(self);
        let answer = blood::projection_dest_rect(one, MAX_PIXELS, &mut out);
        checked(answer, out.rect())
    }
}

impl InverseMap for LayerProjection {
    fn walk(&self, rects: &[Place; 2], planes: usize, context: u64, job: u64) -> i32 {
        blood::render_projection(std::slice::from_ref(self), rects, planes, context, job)
    }
}
