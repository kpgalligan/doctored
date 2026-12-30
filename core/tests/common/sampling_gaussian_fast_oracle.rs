//! The Rust kernel `blood/sampling_gaussian_fast.blood` replaced, kept as its oracle: the core's own code as it stood.

use std::ops::Range;

use crate::job_oracle::{reserved_vec, JobContext};

pub const BAND_ROWS: u32 = 128;
pub const MAX_SIGMA: f32 = 1000.0;

pub const LEGACY_FAST_SIGMA: f32 = 4.0;

fn checked(sigma: f64) -> Result<(), String> {
    if !sigma.is_finite() || sigma <= 0.0 || sigma > f64::from(MAX_SIGMA) {
        return Err("Gaussian sigma must be finite, positive and at most 1000".into());
    }
    Ok(())
}

const TERMS: [(f64, f64, f64, f64); 2] = [
    (1.680, 3.735, 1.783, 0.6318),
    (-0.6803, -0.2598, 1.723, 1.997),
];

pub fn halo(sigma: f64) -> u32 {
    ((4.0 * sigma).ceil() + 4.0) as u32
}

#[derive(Clone, Copy)]
struct Complex(f64, f64);
impl Complex {
    fn mul(self, o: Complex) -> Complex {
        Complex(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn add(self, o: Complex) -> Complex {
        Complex(self.0 + o.0, self.1 + o.1)
    }
    fn div(self, o: Complex) -> Complex {
        let d = o.0 * o.0 + o.1 * o.1;
        Complex(
            (self.0 * o.0 + self.1 * o.1) / d,
            (self.1 * o.0 - self.0 * o.1) / d,
        )
    }
}

pub struct Deriche {
    pub n: [f64; 4],
    pub m: [f64; 4],
    pub d: [f64; 4],
    pub causal_gain: f64,
    pub anticausal_gain: f64,
}

impl Deriche {
    pub fn new(s: f64) -> Self {
        // The causal impulse response is Σ r_j p_j^i over four complex poles
        // (two conjugate pairs), so H⁺ = N/D with D = Π(1 − p_j z⁻¹).
        let mut poles = [Complex(0.0, 0.0); 4];
        let mut residues = [Complex(0.0, 0.0); 4];
        let mut distance = [Complex(0.0, 0.0); 4];
        for (t, &(cosine, sine, decay, frequency)) in TERMS.iter().enumerate() {
            let e = (-decay / s).exp();
            let theta = frequency / s;
            let half = (theta / 2.0).sin();
            for (k, sign) in [1.0, -1.0].into_iter().enumerate() {
                let j = 2 * t + k;
                poles[j] = Complex(e * theta.cos(), sign * e * theta.sin());
                residues[j] = Complex(cosine / 2.0, -sign * sine / 2.0);
                // 1 − p without cancellation: the DC gain divides by it, and
                // at large σ the pole is within 1e-3 of 1.
                distance[j] = Complex(
                    -(-decay / s).exp_m1() + e * 2.0 * half * half,
                    -sign * e * theta.sin(),
                );
            }
        }
        let times = |poly: &[Complex], p: Complex| {
            let mut out = vec![Complex(0.0, 0.0); poly.len() + 1];
            for (i, &c) in poly.iter().enumerate() {
                out[i] = out[i].add(c);
                out[i + 1] = out[i + 1].add(c.mul(Complex(-p.0, -p.1)));
            }
            out
        };
        let mut denominator = vec![Complex(1.0, 0.0)];
        for &p in &poles {
            denominator = times(&denominator, p);
        }
        let mut numerator = [Complex(0.0, 0.0); 4];
        let mut gain = Complex(0.0, 0.0);
        for j in 0..4 {
            let mut term = vec![residues[j]];
            for (k, &p) in poles.iter().enumerate() {
                if k != j {
                    term = times(&term, p);
                }
            }
            for i in 0..4 {
                numerator[i] = numerator[i].add(term[i]);
            }
            gain = gain.add(residues[j].div(distance[j]));
        }
        // The whole kernel is the causal half plus its mirror without the
        // shared centre tap.
        let scale = 1.0 / (2.0 * gain.0 - numerator[0].0);
        let n = numerator.map(|c| c.0 * scale);
        let d = [
            denominator[1].0,
            denominator[2].0,
            denominator[3].0,
            denominator[4].0,
        ];
        Deriche {
            n,
            m: [
                n[1] - d[0] * n[0],
                n[2] - d[1] * n[0],
                n[3] - d[2] * n[0],
                -d[3] * n[0],
            ],
            d,
            causal_gain: gain.0 * scale,
            anticausal_gain: gain.0 * scale - n[0],
        }
    }

    fn row(&self, x: &[[f64; 4]], y: &mut [[f64; 4]]) {
        let [n0, n1, n2, n3] = self.n;
        let [m1, m2, m3, m4] = self.m;
        let [d1, d2, d3, d4] = self.d;
        let first = x[0];
        let mut xs = [first; 3];
        let mut ys = [first.map(|v| v * self.causal_gain); 4];
        for (xi, yi) in x.iter().zip(y.iter_mut()) {
            let v: [f64; 4] = std::array::from_fn(|c| {
                n0 * xi[c] + n1 * xs[0][c] + n2 * xs[1][c] + n3 * xs[2][c]
                    - d1 * ys[0][c]
                    - d2 * ys[1][c]
                    - d3 * ys[2][c]
                    - d4 * ys[3][c]
            });
            xs = [*xi, xs[0], xs[1]];
            ys = [v, ys[0], ys[1], ys[2]];
            *yi = v;
        }
        let last = x[x.len() - 1];
        let mut xs = [last; 4];
        let mut ys = [last.map(|v| v * self.anticausal_gain); 4];
        for (xi, yi) in x.iter().zip(y.iter_mut()).rev() {
            let v: [f64; 4] = std::array::from_fn(|c| {
                m1 * xs[0][c] + m2 * xs[1][c] + m3 * xs[2][c] + m4 * xs[3][c]
                    - d1 * ys[0][c]
                    - d2 * ys[1][c]
                    - d3 * ys[2][c]
                    - d4 * ys[3][c]
            });
            xs = [*xi, xs[0], xs[1], xs[2]];
            ys = [v, ys[0], ys[1], ys[2]];
            for c in 0..4 {
                yi[c] += v[c];
            }
        }
    }
}

pub fn band(
    dimensions: (u32, u32),
    sigma: f64,
    rows: Range<u32>,
    read: impl Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    checked(sigma)?;
    let (w, h) = dimensions;
    if w == 0 || !rows.start.is_multiple_of(BAND_ROWS) || rows.start >= rows.end || rows.end > h {
        return Err("fast Gaussian band rows lie outside the plane".into());
    }
    let filter = Deriche::new(sigma);
    let halo = halo(sigma);
    let width = w as usize;
    let len = (rows.end - rows.start) as usize;
    let window = h.min(BAND_ROWS.saturating_add(halo.saturating_mul(2))) as usize;
    let mut out = reserved_vec(len * width)?;
    out.resize(len * width, [0.0_f32; 4]);
    let mut win: Vec<[f32; 4]> = reserved_vec(window * width)?;
    let mut x: Vec<[f64; 4]> = reserved_vec(width)?;
    x.resize(width, [0.0; 4]);
    let mut y: Vec<[f64; 4]> = reserved_vec(width)?;
    y.resize(width, [0.0; 4]);
    let mut state: Vec<[f64; 4]> = reserved_vec(4 * width)?;
    state.resize(4 * width, [0.0; 4]);
    let [n0, n1, n2, n3] = filter.n;
    let [m1, m2, m3, m4] = filter.m;
    let [d1, d2, d3, d4] = filter.d;
    for t0 in rows.clone().step_by(BAND_ROWS as usize) {
        // The window comes from the whole tile, whatever `rows.end` is; only
        // the rows written are clipped to it.
        let tile_end = (t0 + BAND_ROWS).min(h);
        let t1 = tile_end.min(rows.end);
        let top = t0.saturating_sub(halo);
        let bottom = tile_end.saturating_add(halo).min(h);
        let n = (bottom - top) as usize;
        // Horizontal, every window row.
        win.clear();
        for r in top..bottom {
            job.check()?;
            let base = r as usize * width;
            for (i, xi) in x.iter_mut().enumerate() {
                *xi = read(base + i).map(f64::from);
            }
            filter.row(&x, &mut y);
            win.extend(y.iter().map(|v| v.map(|c| c as f32)));
        }
        let (lo, hi) = ((t0 - top) as usize, (t1 - top) as usize);
        let at = |r: usize| &win[r * width..(r + 1) * width];
        // Vertical causal half: rows top..t1, the tile's rows kept in `out`.
        let first = at(0);
        for slot in state.chunks_exact_mut(width) {
            for (s, p) in slot.iter_mut().zip(first) {
                *s = p.map(|v| f64::from(v) * filter.causal_gain);
            }
        }
        for r in 0..hi {
            job.check()?;
            let (x0, x1, x2, x3) = (
                at(r),
                at(r.saturating_sub(1)),
                at(r.saturating_sub(2)),
                at(r.saturating_sub(3)),
            );
            let (new, y1, y2, y3) = causal_slots(&mut state, width, r % 4);
            for c in 0..width {
                let y4 = new[c];
                new[c] = std::array::from_fn(|k| {
                    n0 * f64::from(x0[c][k])
                        + n1 * f64::from(x1[c][k])
                        + n2 * f64::from(x2[c][k])
                        + n3 * f64::from(x3[c][k])
                        - d1 * y1[c][k]
                        - d2 * y2[c][k]
                        - d3 * y3[c][k]
                        - d4 * y4[k]
                });
            }
            if r >= lo {
                let row = (t0 as usize - rows.start as usize + r - lo) * width;
                for (o, v) in out[row..row + width].iter_mut().zip(new.iter()) {
                    *o = v.map(|c| c as f32);
                }
            }
        }
        // Vertical anticausal half: rows bottom−1 down to t0, summed and
        // clamped into the tile.
        let last = at(n - 1);
        for slot in state.chunks_exact_mut(width) {
            for (s, p) in slot.iter_mut().zip(last) {
                *s = p.map(|v| f64::from(v) * filter.anticausal_gain);
            }
        }
        for r in (lo..n).rev() {
            job.check()?;
            let (x1, x2, x3, x4) = (
                at((r + 1).min(n - 1)),
                at((r + 2).min(n - 1)),
                at((r + 3).min(n - 1)),
                at((r + 4).min(n - 1)),
            );
            let (new, y1, y2, y3) = anticausal_slots(&mut state, width, r % 4);
            for c in 0..width {
                let y4 = new[c];
                new[c] = std::array::from_fn(|k| {
                    m1 * f64::from(x1[c][k])
                        + m2 * f64::from(x2[c][k])
                        + m3 * f64::from(x3[c][k])
                        + m4 * f64::from(x4[c][k])
                        - d1 * y1[c][k]
                        - d2 * y2[c][k]
                        - d3 * y3[c][k]
                        - d4 * y4[k]
                });
            }
            if r < hi {
                let row = (t0 as usize - rows.start as usize + r - lo) * width;
                for (o, v) in out[row..row + width].iter_mut().zip(new.iter()) {
                    let sum: [f64; 4] = std::array::from_fn(|k| f64::from(o[k]) + v[k]);
                    // A NaN fails `> 0` and `max` drops it, so it lands on 0.
                    let a = sum[3] as f32;
                    let alpha = if a > 0.0 { a.min(1.0) } else { 0.0 };
                    *o = [
                        (sum[0] as f32).max(0.0).min(alpha),
                        (sum[1] as f32).max(0.0).min(alpha),
                        (sum[2] as f32).max(0.0).min(alpha),
                        alpha,
                    ];
                }
            }
        }
        job.report(f64::from(t1 - rows.start) / len as f64, 6)?;
    }
    Ok(out)
}

type Slots<'a> = (
    &'a mut [[f64; 4]],
    &'a [[f64; 4]],
    &'a [[f64; 4]],
    &'a [[f64; 4]],
);

fn causal_slots(state: &mut [[f64; 4]], width: usize, k: usize) -> Slots<'_> {
    let (a, rest) = state.split_at_mut(width);
    let (b, rest) = rest.split_at_mut(width);
    let (c, d) = rest.split_at_mut(width);
    match k {
        0 => (a, d, c, b),
        1 => (b, a, d, c),
        2 => (c, b, a, d),
        _ => (d, c, b, a),
    }
}

fn anticausal_slots(state: &mut [[f64; 4]], width: usize, k: usize) -> Slots<'_> {
    let (a, rest) = state.split_at_mut(width);
    let (b, rest) = rest.split_at_mut(width);
    let (c, d) = rest.split_at_mut(width);
    match k {
        0 => (a, b, c, d),
        1 => (b, c, d, a),
        2 => (c, d, a, b),
        _ => (d, a, b, c),
    }
}
