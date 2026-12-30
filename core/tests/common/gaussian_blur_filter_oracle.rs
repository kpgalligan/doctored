//! The Rust kernel `blood/gaussian_blur_filter.blood` replaced, kept as its oracle: the core's own code as it stood.

use std::ops::Range;

use crate::filter_kernels_oracle::SampleRange;
use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_gaussian_fast_oracle::{BAND_ROWS, MAX_SIGMA};

const PASSES: u32 = 4;
const SCALE: f64 = 0.99;

pub const FITTED_MIN_RADIUS: f64 = 7.0;

pub fn runs(radius: f64) -> bool {
    radius >= FITTED_MIN_RADIUS
}

pub fn kernel_sigma(radius: f64) -> f64 {
    SCALE * radius
}

fn geometry(v: f64) -> (usize, f64) {
    let l = (0.5 * (12.0 * v + 1.0).sqrt() - 0.5).floor().max(0.0);
    let next = (l + 1.0) * (l + 1.0);
    let alpha = (2.0 * l + 1.0) * (l * (l + 1.0) - 3.0 * v) / (6.0 * (v - next));
    (l as usize, alpha)
}

pub struct Line {
    passes: usize,
    pub l: usize,
    pub alpha: f64,
}

impl Line {
    pub fn new(radius: f64) -> Self {
        let sigma = kernel_sigma(radius);
        let (l, alpha) = geometry(sigma * sigma / f64::from(PASSES));
        Line {
            passes: PASSES as usize,
            l,
            alpha,
        }
    }

    pub fn pad(&self) -> usize {
        self.passes * (self.l + 1)
    }

    fn pass(&self, x: &[[f64; 4]], y: &mut [[f64; 4]], stride: usize) {
        let (l, alpha) = (self.l, self.alpha);
        let reach = 2 * l + 2;
        let rows = x.len() / stride - reach;
        let norm = 1.0 / (2.0 * l as f64 + 1.0 + 2.0 * alpha);
        for c in 0..stride {
            let at = |r: usize| x[r * stride + c];
            // The inner sum over x[i + 1 ..= i + 2l + 1].
            let mut sum = [0.0_f64; 4];
            for r in 1..=2 * l + 1 {
                let v = at(r);
                for k in 0..4 {
                    sum[k] += v[k];
                }
            }
            for i in 0..rows {
                let (a, b) = (at(i), at(i + reach));
                let mut out = [0.0_f64; 4];
                for k in 0..4 {
                    out[k] = (sum[k] + alpha * (a[k] + b[k])) * norm;
                }
                y[i * stride + c] = out;
                if i + 1 < rows {
                    let (enter, leave) = (at(i + reach), at(i + 1));
                    for k in 0..4 {
                        sum[k] += enter[k] - leave[k];
                    }
                }
            }
        }
    }

    fn run<'a>(
        &self,
        buf: &'a mut [[f64; 4]],
        scratch: &'a mut [[f64; 4]],
        len: usize,
        stride: usize,
    ) -> &'a [[f64; 4]] {
        let mut extended = len + 2 * self.pad();
        let (mut from, mut to) = (buf, scratch);
        for _ in 0..self.passes {
            let next = extended - 2 * (self.l + 1);
            self.pass(&from[..extended * stride], &mut to[..next * stride], stride);
            std::mem::swap(&mut from, &mut to);
            extended = next;
        }
        let from: &'a [[f64; 4]] = from;
        &from[..len * stride]
    }
}

fn checked(radius: f64) -> Result<(), String> {
    if !radius.is_finite() || radius <= 0.0 || radius > f64::from(MAX_SIGMA) {
        return Err("Gaussian sigma must be finite, positive and at most 1000".into());
    }
    Ok(())
}

const BLOCK: usize = 32;

pub fn band(
    dimensions: (u32, u32),
    radius: f64,
    rows: Range<u32>,
    range: &SampleRange,
    read: impl Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    checked(radius)?;
    let (w, h) = dimensions;
    if w == 0 || !rows.start.is_multiple_of(BAND_ROWS) || rows.start >= rows.end || rows.end > h {
        return Err("Gaussian Blur band rows lie outside the plane".into());
    }
    let unit = matches!(range, SampleRange::Unit);
    let line = Line::new(radius);
    let pad = line.pad();
    let halo = pad as u32;
    let width = w as usize;
    let len = (rows.end - rows.start) as usize;
    let window = h.min(BAND_ROWS.saturating_add(halo.saturating_mul(2))) as usize;
    let block = BLOCK.min(width);
    let mut out = reserved_vec(len * width)?;
    out.resize(len * width, [0.0_f32; 4]);
    let mut win: Vec<[f32; 4]> = reserved_vec(window * width)?;
    let mut row: Vec<[f64; 4]> = reserved_vec(width + 2 * pad)?;
    row.resize(width + 2 * pad, [0.0; 4]);
    let mut row_scratch: Vec<[f64; 4]> = reserved_vec(width + 2 * pad)?;
    row_scratch.resize(width + 2 * pad, [0.0; 4]);
    let mut col: Vec<[f64; 4]> = reserved_vec((window + 2 * pad) * block)?;
    col.resize((window + 2 * pad) * block, [0.0; 4]);
    let mut col_scratch: Vec<[f64; 4]> = reserved_vec((window + 2 * pad) * block)?;
    col_scratch.resize((window + 2 * pad) * block, [0.0; 4]);
    for t0 in rows.clone().step_by(BAND_ROWS as usize) {
        // The window comes from the whole tile, whatever `rows.end` is; only
        // the rows written are clipped to it.
        let tile_end = (t0 + BAND_ROWS).min(h);
        let t1 = tile_end.min(rows.end);
        let top = t0.saturating_sub(halo);
        let bottom = tile_end.saturating_add(halo).min(h);
        let n = (bottom - top) as usize;
        // Horizontal, every window row: extend once, run every pass.
        win.clear();
        for r in top..bottom {
            job.check()?;
            let base = r as usize * width;
            let (first, last) = (read(base), read(base + width - 1));
            for (i, v) in row.iter_mut().enumerate() {
                let sample = if i < pad {
                    first
                } else if i >= pad + width {
                    last
                } else {
                    read(base + i - pad)
                };
                *v = sample.map(f64::from);
            }
            let done = line.run(&mut row, &mut row_scratch, width, 1);
            win.extend(done.iter().map(|v| v.map(|c| c as f32)));
        }
        // Vertical, a block of columns at a time over the window extended by
        // `pad` copies of its end rows; only the tile's rows are kept, and
        // those never read a copy of an inner window edge.
        let (lo, hi) = ((t0 - top) as usize, (t1 - top) as usize);
        for c0 in (0..width).step_by(block) {
            job.check()?;
            let cols = block.min(width - c0);
            for e in 0..n + 2 * pad {
                let r = e.saturating_sub(pad).min(n - 1);
                for c in 0..cols {
                    col[e * cols + c] = win[r * width + c0 + c].map(f64::from);
                }
            }
            let done = line.run(&mut col, &mut col_scratch, n, cols);
            for r in lo..hi {
                let at = (t0 as usize - rows.start as usize + r - lo) * width + c0;
                for c in 0..cols {
                    let v = done[r * cols + c];
                    out[at + c] = if unit {
                        // A NaN fails `> 0` and `max` drops it, so it lands on 0.
                        let a = v[3] as f32;
                        let alpha = if a > 0.0 { a.min(1.0) } else { 0.0 };
                        [
                            (v[0] as f32).max(0.0).min(alpha),
                            (v[1] as f32).max(0.0).min(alpha),
                            (v[2] as f32).max(0.0).min(alpha),
                            alpha,
                        ]
                    } else {
                        v.map(|x| x as f32)
                    };
                }
            }
        }
        job.report(f64::from(t1 - rows.start) / len as f64, 6)?;
    }
    Ok(out)
}
