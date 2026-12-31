//! The Rust kernel `blood/doc_perspective.blood` replaced, kept as its oracle: the core's own code as it stood, with
//! `blood/doc_transform.blood`'s affine map and `style.rs`' mean scale.

/// `doc_transform`'s limits.
const MIN_DETERMINANT: f64 = 1e-9;
pub const EXACT_EPSILON: f64 = 1e-9;

/// Smallest homogeneous w the forward map may give a source corner, with the
/// solve normalized so w = 1 at the rect's top-left. The four corner w's are
/// `1`, `1 + g`, `1 + h` and `1 + g + h` in the unit-square frame; one at or
/// below zero means the quad is concave or self-intersecting — the map folds
/// through the horizon inside the layer — which is refused rather than
/// rendered as a fold. The threshold is scale-invariant because the
/// normalization pins w's unit, and 1e-6 (rather than 0) keeps a corner from
/// sitting so close to the horizon that its pixels stretch without bound.
const MIN_CORNER_W: f64 = 1e-6;

/// A row-major 3x3 projective matrix in canvas space: row 0 is the x
/// numerator, row 1 the y numerator, row 2 the denominator. The typed geometry
/// planner shares this internal model; quads still cross the FFI, and the
/// resamplers take the raw array.
#[derive(Clone, Copy, Debug)]
pub struct Homography(pub [f64; 9]);

impl Homography {
    /// Inverse oriented to the visible side of the projective horizon.
    pub fn visible_inverse(&self) -> Option<[f64; 9]> {
        let mut inverse = self.adjugate();
        if !inverse.is_finite() {
            return None;
        }
        if self.determinant() < 0.0 {
            for v in &mut inverse.0 {
                *v = -*v;
            }
        }
        Some(inverse.0)
    }
    pub fn determinant(&self) -> f64 {
        let m = &self.0;
        m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6])
            + m[2] * (m[3] * m[7] - m[4] * m[6])
    }

    /// The adjugate — a scale of the inverse, which is all a projective map
    /// needs (numerator and denominator share the scale, so it cancels in
    /// the divide). Using it directly skips the division by the determinant
    /// and the precision it would cost.
    fn adjugate(&self) -> Homography {
        let m = &self.0;
        Homography([
            m[4] * m[8] - m[5] * m[7],
            m[2] * m[7] - m[1] * m[8],
            m[1] * m[5] - m[2] * m[4],
            m[5] * m[6] - m[3] * m[8],
            m[0] * m[8] - m[2] * m[6],
            m[2] * m[3] - m[0] * m[5],
            m[3] * m[7] - m[4] * m[6],
            m[1] * m[6] - m[0] * m[7],
            m[0] * m[4] - m[1] * m[3],
        ])
    }

    fn is_finite(&self) -> bool {
        self.0.iter().all(|v| v.is_finite())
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
/// (determinant below [`MIN_DETERMINANT`] in the unit-square frame, where
/// with w pinned to 1 the determinant is area-LIKE — exactly the area when
/// `g = h = 0` — so the floor refuses quads whose area is under a
/// billionth of a square pixel, a few hundred-thousandths of a pixel
/// across), or when any intermediate is not finite.
pub fn solve_rect_to_quad(rect: (f64, f64, f64, f64), quad: &[f64; 8]) -> Option<Homography> {
    let (rx, ry, rw, rh) = rect;
    if rw <= 0.0 || rh <= 0.0 {
        return None;
    }
    let [x0, y0, x1, y1, x2, y2, x3, y3] = *quad;
    // Second differences: zero exactly when the quad is a parallelogram.
    let dx3 = x0 - x1 + x2 - x3;
    let dy3 = y0 - y1 + y2 - y3;

    // Unit square -> quad, corners (0,0)->TL, (1,0)->TR, (1,1)->BR,
    // (0,1)->BL, in the form [a b c; d e f; g h 1].
    let (g, h);
    if dx3.abs() <= EXACT_EPSILON && dy3.abs() <= EXACT_EPSILON {
        g = 0.0;
        h = 0.0;
    } else {
        let dx1 = x1 - x2;
        let dy1 = y1 - y2;
        let dx2 = x3 - x2;
        let dy2 = y3 - y2;
        let den = dx1 * dy2 - dx2 * dy1;
        if den.abs() < MIN_DETERMINANT {
            return None;
        }
        g = (dx3 * dy2 - dx2 * dy3) / den;
        h = (dx1 * dy3 - dx3 * dy1) / den;
    }
    // Corner w's in the normalized frame; at or below zero the quad is
    // concave/self-intersecting and the map folds inside the rect.
    for w in [1.0, 1.0 + g, 1.0 + h, 1.0 + g + h] {
        if w < MIN_CORNER_W || w.is_nan() {
            return None;
        }
    }
    let unit = Homography([
        x1 - x0 + g * x1,
        x3 - x0 + h * x3,
        x0,
        y1 - y0 + g * y1,
        y3 - y0 + h * y3,
        y0,
        g,
        h,
        1.0,
    ]);
    if !unit.is_finite() || unit.determinant().abs() < MIN_DETERMINANT {
        return None;
    }
    // Compose with rect -> unit square: (x, y) -> ((x-rx)/rw, (y-ry)/rh).
    // Multiplying columns directly keeps it exact where the inputs are.
    let m = &unit.0;
    let full = Homography([
        m[0] / rw,
        m[1] / rh,
        m[2] - m[0] * rx / rw - m[1] * ry / rh,
        m[3] / rw,
        m[4] / rh,
        m[5] - m[3] * rx / rw - m[4] * ry / rh,
        m[6] / rw,
        m[7] / rh,
        m[8] - m[6] * rx / rw - m[7] * ry / rh,
    ]);
    full.is_finite().then_some(full)
}

/// A 2x3 affine matrix in CANVAS space, in `CGAffineTransform` element order:
/// `[a, b, c, d, tx, ty]` maps `(x, y)` to
/// `(a*x + c*y + tx, b*x + d*y + ty)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    /// x scale (row 0, column 0).
    pub a: f64,
    /// y shear (row 0, column 1).
    pub b: f64,
    /// x shear (row 1, column 0).
    pub c: f64,
    /// y scale (row 1, column 1).
    pub d: f64,
    /// x translation.
    pub tx: f64,
    /// y translation.
    pub ty: f64,
}

impl Affine {
    /// Reads the six elements in the order the FFI receives them
    /// (`[a, b, c, d, tx, ty]`).
    pub fn from_array(m: [f64; 6]) -> Self {
        Affine {
            a: m[0],
            b: m[1],
            c: m[2],
            d: m[3],
            tx: m[4],
            ty: m[5],
        }
    }

    pub fn is_finite(&self) -> bool {
        [self.a, self.b, self.c, self.d, self.tx, self.ty]
            .iter()
            .all(|v| v.is_finite())
    }

    pub fn determinant(&self) -> f64 {
        self.a * self.d - self.b * self.c
    }

    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        (
            self.a * x + self.c * y + self.tx,
            self.b * x + self.d * y + self.ty,
        )
    }

    /// The inverse map, or `None` when the matrix is singular (or so close to
    /// it that the inverse is meaningless).
    pub fn inverse(&self) -> Option<Affine> {
        let det = self.determinant();
        if !det.is_finite() || det.abs() < MIN_DETERMINANT {
            return None;
        }
        let inv = Affine {
            a: self.d / det,
            b: -self.b / det,
            c: -self.c / det,
            d: self.a / det,
            tx: (self.c * self.ty - self.d * self.tx) / det,
            ty: (self.b * self.tx - self.a * self.ty) / det,
        };
        if inv.is_finite() {
            Some(inv)
        } else {
            None
        }
    }
}

/// The mean scale a perspective warp applies to a `lw` x `lh` layer whose
/// corners land on `quad` (x, y pairs in corner order): the square root of
/// the area ratio, with the quad's area from the shoelace formula. The area
/// — never the bounding box — is what stays 1 for a pure rotation, and it
/// equals `sqrt(|det|)` when the quad is a parallelogram, so the affine and
/// perspective commit paths agree.
pub fn quad_mean_scale(quad: [f64; 8], lw: u32, lh: u32) -> f64 {
    let mut twice_area = 0.0;
    for i in 0..4 {
        let (x0, y0) = (quad[2 * i], quad[2 * i + 1]);
        let j = (i + 1) % 4;
        let (x1, y1) = (quad[2 * j], quad[2 * j + 1]);
        twice_area += x0 * y1 - x1 * y0;
    }
    let source = f64::from(lw) * f64::from(lh);
    if source <= 0.0 {
        return 1.0;
    }
    (twice_area.abs() / 2.0 / source).sqrt()
}
