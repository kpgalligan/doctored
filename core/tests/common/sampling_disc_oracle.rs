//! The Rust kernel `blood/sampling_disc.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_radial_oracle::premultiplied;

const LUMA_R: f32 = 0.2126;
const LUMA_G: f32 = 0.7152;
const LUMA_B: f32 = 0.0722;

pub const LENS_HIGHLIGHT_GAIN: f64 = 8.0;

const HELD_WEIGHT_FLOOR: f64 = 1e-6;

pub enum DiscWeight<'a> {
    Even,
    Highlight { brightness: f64, threshold: f64 },
    Held(&'a dyn Fn(usize) -> f64),
}

type Sums = [f64; 5];

pub fn disc_plane(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    radius_at: impl Fn(usize, usize) -> f64,
    max_radius: u32,
    weight: DiscWeight<'_>,
    alpha_floor: f64,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let reach = max_radius as usize;
    let rows = 2 * reach + 1;
    let stride = w + 2 * reach + 1;
    // spans[r·rows + (dy + R)] is the half-width of row dy of D_r (unused, 0,
    // where |dy| > r). The argument of the root is an integer plus ¼, never a
    // perfect square, so the correctly rounded root floors exactly.
    let mut spans: Vec<u32> = reserved_vec((reach + 1) * rows)?;
    for r in 0..=reach {
        let limit = (r as f64 + 0.5) * (r as f64 + 0.5);
        for dy in -(reach as i64)..=reach as i64 {
            spans.push(if dy.unsigned_abs() as usize > r {
                0
            } else {
                (limit - (dy * dy) as f64).sqrt().floor() as u32
            });
        }
    }
    // Source pixel `i`'s weight, its premultiplied sample `p`.
    let weigh = |i: usize, p: [f32; 4]| -> f64 {
        match weight {
            DiscWeight::Even => 1.0,
            DiscWeight::Highlight {
                brightness,
                threshold,
            } => {
                let y = f64::from(LUMA_R) * f64::from(p[0])
                    + f64::from(LUMA_G) * f64::from(p[1])
                    + f64::from(LUMA_B) * f64::from(p[2]);
                let t = threshold / 255.0;
                1.0 + brightness / 100.0
                    * LENS_HIGHLIGHT_GAIN
                    * ((y - t) / (1.0 - t).max(1.0 / 255.0)).clamp(0.0, 1.0)
            }
            DiscWeight::Held(held) => {
                let k = held(i);
                // A NaN weighs 0 rather than poisoning the rest of its row's
                // prefix sums.
                if k.is_nan() {
                    0.0
                } else {
                    k.clamp(0.0, 1.0)
                }
            }
        }
    };
    let mut ring: Vec<Sums> = reserved_vec(rows * stride)?;
    ring.resize(rows * stride, [0.0; 5]);
    let mut loaded = 0_usize;
    let mut out = reserved_vec(w * h)?;
    for y in 0..h {
        job.check()?;
        // Source rows up to y + R, each built once into its ring slot.
        while loaded <= (y + reach).min(h - 1) {
            let row = &mut ring[(loaded % rows) * stride..(loaded % rows + 1) * stride];
            let mut running = [0.0_f64; 5];
            row[0] = running;
            for j in 0..stride - 1 {
                let x = (j as i64 - reach as i64).clamp(0, w as i64 - 1) as usize;
                let p = premultiplied(read(loaded * w + x));
                let k = weigh(loaded * w + x, p);
                for c in 0..4 {
                    running[c] += k * f64::from(p[c]);
                }
                running[4] += k;
                row[j + 1] = running;
            }
            loaded += 1;
        }
        let disc = |x: usize, r: usize| -> [f64; 4] {
            if r == 0 {
                return premultiplied(read(y * w + x)).map(f64::from);
            }
            let mut acc = [0.0_f64; 5];
            for dy in -(r as i64)..=r as i64 {
                let source = (y as i64 + dy).clamp(0, h as i64 - 1) as usize;
                let hw = spans[r * rows + (dy + reach as i64) as usize] as usize;
                let at = (source % rows) * stride + x + reach;
                let (low, high) = (ring[at - hw], ring[at + hw + 1]);
                for c in 0..5 {
                    acc[c] += high[c] - low[c];
                }
            }
            if acc[4] < HELD_WEIGHT_FLOOR {
                return premultiplied(read(y * w + x)).map(f64::from);
            }
            std::array::from_fn(|c| acc[c] / acc[4])
        };
        for x in 0..w {
            job.every(y * w + x)?;
            let rho = radius_at(x, y);
            let rho = if rho.is_finite() {
                rho.clamp(0.0, reach as f64)
            } else {
                0.0
            };
            let lower = rho.floor();
            let t = rho - lower;
            let mut mean = disc(x, lower as usize);
            if t > 0.0 {
                let upper = disc(x, lower as usize + 1);
                for c in 0..4 {
                    mean[c] += t * (upper[c] - mean[c]);
                }
            }
            out.push(if mean[3] < alpha_floor {
                [0.0; 4]
            } else {
                mean.map(|v| v as f32)
            });
        }
        job.report((y + 1) as f64 / h as f64, 6)?;
    }
    Ok(out)
}
