//! The Rust kernel `blood/adjust_curves.blood` replaced, kept as its oracle: the core's own code as it
//! stood (its `Spline`).

#[derive(Clone)]
pub struct Spline {
    pub points: Vec<(f64, f64)>,
    pub m: Vec<f64>,
}
impl Spline {
    /// Solves the tridiagonal system for the interior second derivatives:
    /// `h[i−1]·M[i−1] + 2(h[i−1] + h[i])·M[i] + h[i]·M[i+1] = 6(d[i] − d[i−1])`
    /// with `h` the interval widths and `d` the secant slopes, by the Thomas
    /// algorithm (the matrix is strictly diagonally dominant, so it needs no
    /// pivoting). Parsing drops duplicate `x` values, so every interval is
    /// positive; near-equal ones give large but finite `M`.
    pub fn new(points: &[(f64, f64)]) -> Self {
        let n = points.len();
        let h: Vec<f64> = (0..n - 1).map(|k| points[k + 1].0 - points[k].0).collect();
        let d: Vec<f64> = (0..n - 1)
            .map(|k| (points[k + 1].1 - points[k].1) / h[k])
            .collect();
        let mut m = vec![0.0f64; n];
        if n > 2 {
            // Forward sweep over the interior rows 1..n−1: `c` the
            // eliminated super-diagonal, `r` the eliminated right side.
            let mut c = vec![0.0f64; n];
            let mut r = vec![0.0f64; n];
            for i in 1..n - 1 {
                let diagonal = 2.0 * (h[i - 1] + h[i]) - h[i - 1] * c[i - 1];
                c[i] = h[i] / diagonal;
                r[i] = (6.0 * (d[i] - d[i - 1]) - h[i - 1] * r[i - 1]) / diagonal;
            }
            for i in (1..n - 1).rev() {
                m[i] = r[i] - c[i] * m[i + 1];
            }
        }
        Self {
            points: points.to_vec(),
            m,
        }
    }

    /// `S(x)` on segment `k` (`x` in `[x_k, x_k+1]`), the standard
    /// second-derivative form.
    fn segment(&self, k: usize, x: f64) -> f64 {
        let (x0, y0) = self.points[k];
        let (x1, y1) = self.points[k + 1];
        let h = x1 - x0;
        let a = (x1 - x) / h;
        let b = (x - x0) / h;
        a * y0
            + b * y1
            + ((a * a * a - a) * self.m[k] + (b * b * b - b) * self.m[k + 1]) * h * h / 6.0
    }

    /// `S'` at the first point and at the last.
    fn end_slopes(&self) -> (f64, f64) {
        let n = self.points.len();
        let (x0, y0) = self.points[0];
        let (x1, y1) = self.points[1];
        let h0 = x1 - x0;
        let first = (y1 - y0) / h0 - h0 * (2.0 * self.m[0] + self.m[1]) / 6.0;
        let (xa, ya) = self.points[n - 2];
        let (xb, yb) = self.points[n - 1];
        let hn = xb - xa;
        let last = (yb - ya) / hn + hn * (self.m[n - 2] + 2.0 * self.m[n - 1]) / 6.0;
        (first, last)
    }

    /// The segment holding `x`, for `x` inside the point range.
    fn segment_at(&self, x: f64) -> usize {
        let n = self.points.len();
        self.points
            .partition_point(|p| p.0 <= x)
            .saturating_sub(1)
            .min(n - 2)
    }

    /// The 8/16-bit curve: flat beyond the ends, clamped to [0, 255].
    pub fn value(&self, x: f64) -> f64 {
        let points = &self.points;
        let n = points.len();
        if x <= points[0].0 {
            return points[0].1;
        }
        if x >= points[n - 1].0 {
            return points[n - 1].1;
        }
        self.segment(self.segment_at(x), x).clamp(0.0, 255.0)
    }

    /// The 32-bit curve (module doc): `S` inside the points with no clamp,
    /// the end slope above the last point, flat below the first unless the
    /// first sits at `x = 0`, where its slope continues. The ends were
    /// measured on take2's I1 (a first point at 0), I2 (a first point at 64)
    /// and A1 (a last point at 192).
    pub fn value_float(&self, x: f64) -> f64 {
        let n = self.points.len();
        let (x0, y0) = self.points[0];
        let (xn, yn) = self.points[n - 1];
        if x > xn {
            return yn + self.end_slopes().1 * (x - xn);
        }
        if x < x0 {
            return if x0 == 0.0 {
                y0 + self.end_slopes().0 * x
            } else {
                y0
            };
        }
        self.segment(self.segment_at(x), x)
    }
}
