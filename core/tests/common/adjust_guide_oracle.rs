//! The Rust kernel `blood/adjust_guide.blood` replaced, kept as its oracle: the core's own code as it stood, with
//! the plan's `GuideWork` and `style_plane_ops`' `sigma_for_size`.

use crate::adjust_math_oracle::luma;
use crate::gaussian_plane_oracle::{feather, nearest_odd, Scalar};
use crate::job_oracle::{Job, JobContext};
use crate::plane_blur_oracle::{bytes_with_job, downsample_factor, feather_radius, reduced_sigma};

pub struct GuidePlane {
    plane: Storage,
    w: u32,
    h: u32,
    factor: u32,
}

enum Storage {
    Bytes(Vec<u8>),
    Floats(Vec<f32>),
}
impl Storage {
    fn raw(&self, i: usize) -> f32 {
        match self {
            Self::Bytes(v) => f32::from(v[i]),
            Self::Floats(v) => v[i],
        }
    }
    fn divisor(&self) -> f32 {
        match self {
            Self::Bytes(_) => 255.0,
            Self::Floats(_) => 1.0,
        }
    }
}
impl GuidePlane {
    pub fn at(&self, x: u32, y: u32) -> f32 {
        let row = self.w as usize;
        if self.factor == 1 {
            let i = (y as usize) * row + (x as usize);
            return self.plane.raw(i) / self.plane.divisor();
        }
        let f = self.factor as f32;
        let (x0, x1, fx) = cell((x as f32 + 0.5) / f - 0.5, self.w);
        let (y0, y1, fy) = cell((y as f32 + 0.5) / f - 0.5, self.h);
        let at = |cx: usize, cy: usize| self.plane.raw(cy * row + cx);
        let top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * fx;
        let bottom = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * fx;
        (top + (bottom - top) * fy) / self.plane.divisor()
    }
}

fn cell(t: f32, n: u32) -> (usize, usize, f32) {
    let last = n.saturating_sub(1) as usize;
    if !t.is_finite() || t <= 0.0 {
        return (0, 0, 0.0);
    }
    let floor = t.floor();
    let i = floor as usize;
    if i >= last {
        return (last, last, 0.0);
    }
    (i, i + 1, t - floor)
}

pub fn tone_plane(w: u32, h: u32, radius: f32, rgba_at: &dyn Fn(usize) -> [f32; 4]) -> GuidePlane {
    tone_plane_with_job(w, h, radius, rgba_at, JobContext::new(&Job::default()))
        .expect("uncancellable guide")
}
pub fn tone_plane_with_job(
    w: u32,
    h: u32,
    radius: f32,
    rgba_at: &dyn Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<GuidePlane, String> {
    build::<u8>(w, h, radius, rgba_at, job)
}
pub fn precision_plane(
    w: u32,
    h: u32,
    radius: f32,
    rgba_at: &dyn Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<GuidePlane, String> {
    build::<f32>(w, h, radius, rgba_at, job)
}
trait GuideSample: Scalar {
    fn coverage(v: f32) -> Self;
    fn storage(v: Vec<Self>) -> Storage;
    fn blur(v: &mut [Self], w: u32, h: u32, sigma: f32, job: JobContext<'_>) -> Result<(), String>;
}
impl GuideSample for u8 {
    fn coverage(v: f32) -> Self {
        (v.clamp(0.0, 1.0) * 255.0).round() as u8
    }
    fn storage(v: Vec<Self>) -> Storage {
        Storage::Bytes(v)
    }
    fn blur(v: &mut [Self], w: u32, h: u32, sigma: f32, job: JobContext<'_>) -> Result<(), String> {
        bytes_with_job(v, w, h, sigma, job)
    }
}
impl GuideSample for f32 {
    fn coverage(v: f32) -> Self {
        v.clamp(0.0, 1.0)
    }
    fn storage(v: Vec<Self>) -> Storage {
        Storage::Floats(v)
    }
    fn blur(v: &mut [Self], w: u32, h: u32, sigma: f32, job: JobContext<'_>) -> Result<(), String> {
        if sigma <= 0.0 {
            return Ok(());
        }
        feather(v, w, h, feather_radius(sigma), job)
    }
}
fn build<T: GuideSample>(
    w: u32,
    h: u32,
    radius: f32,
    rgba_at: &dyn Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<GuidePlane, String> {
    let sigma = sigma_for_size(radius);
    let factor = downsample_factor(sigma);
    let (gw, gh) = (w.div_ceil(factor).max(1), h.div_ceil(factor).max(1));
    let cells = (gw as usize) * (gh as usize);
    let mut weighted_plane = vec![T::coverage(0.0); cells];
    let mut coverage_plane = vec![T::coverage(0.0); cells];
    // Reused as the output plane: it starts as each cell's own mean luma,
    // which is the fallback where the blurred coverage is zero.
    let mut plane = vec![T::coverage(0.0); cells];
    let byte = T::coverage;
    if factor == 1 {
        // The grid IS the image: no cell arithmetic, one pass, straight to
        // the bytes. This is the path every small radius takes, and it is
        // pixel-for-pixel what the guide has always been.
        for i in 0..cells {
            job.every(i)?;
            let px = rgba_at(i);
            let l = luma([px[0], px[1], px[2]]).clamp(0.0, 1.0);
            let a = px[3].clamp(0.0, 1.0);
            plane[i] = byte(l);
            coverage_plane[i] = byte(a);
            weighted_plane[i] = byte(l * a);
        }
    } else {
        let mut weighted = vec![0f32; cells];
        let mut coverage = vec![0f32; cells];
        let mut lumas = vec![0f32; cells];
        // One RUN of a cell's pixels at a time — a cell is `factor`
        // consecutive pixels of a row — so the three sums live in registers
        // across the run and the grid is touched once per run, not once per
        // pixel.
        for y in 0..h {
            job.check()?;
            let row = (y / factor) as usize * gw as usize;
            let base = (y as usize) * (w as usize);
            for cx in 0..gw {
                let (x0, x1) = (cx * factor, ((cx + 1) * factor).min(w));
                let (mut sum_w, mut sum_c, mut sum_l) = (0.0f32, 0.0f32, 0.0f32);
                for x in x0..x1 {
                    job.every(base + x as usize)?;
                    let px = rgba_at(base + x as usize);
                    let l = luma([px[0], px[1], px[2]]).clamp(0.0, 1.0);
                    let a = px[3].clamp(0.0, 1.0);
                    sum_w += l * a;
                    sum_c += a;
                    sum_l += l;
                }
                let c = row + cx as usize;
                weighted[c] += sum_w;
                coverage[c] += sum_c;
                lumas[c] += sum_l;
            }
        }
        // The cell's pixel count, arithmetically: the last row and column
        // are ragged when the dimensions are not a multiple of the factor.
        let span = |i: u32, limit: u32| (((i + 1) * factor).min(limit) - i * factor) as f32;
        for c in 0..cells {
            job.every(c)?;
            let (cx, cy) = ((c % gw as usize) as u32, (c / gw as usize) as u32);
            let n = (span(cx, w) * span(cy, h)).max(1.0);
            weighted_plane[c] = byte(weighted[c] / n);
            coverage_plane[c] = byte(coverage[c] / n);
            plane[c] = byte(lumas[c] / n);
        }
    }
    let grid_sigma = if factor == 1 {
        sigma
    } else {
        reduced_sigma(sigma, factor)
    };
    let r = GuideWork::of(w, h, radius).blur_ranges();
    T::blur(
        &mut weighted_plane,
        gw,
        gh,
        grid_sigma,
        job.range(r[0].0, r[0].1),
    )?;
    T::blur(
        &mut coverage_plane,
        gw,
        gh,
        grid_sigma,
        job.range(r[1].0, r[1].1),
    )?;
    for c in 0..cells {
        job.every(c)?;
        if coverage_plane[c].raw() > 0.0 {
            plane[c] = byte(weighted_plane[c].raw() / coverage_plane[c].raw());
        }
    }
    job.check()?;
    Ok(GuidePlane {
        plane: T::storage(plane),
        w: gw,
        h: gh,
        factor,
    })
}

pub struct GuideWork {
    pub pixels: u64,
    pub cells: u64,
    pub taps: u64,
}
impl GuideWork {
    pub fn of(w: u32, h: u32, radius: f32) -> GuideWork {
        let sigma = sigma_for_size(radius);
        let factor = downsample_factor(sigma);
        let cells = u64::from(w.div_ceil(factor).max(1))
            .saturating_mul(u64::from(h.div_ceil(factor).max(1)));
        let grid_sigma = if factor == 1 {
            sigma
        } else {
            reduced_sigma(sigma, factor)
        };
        let taps = if grid_sigma <= 0.0 {
            0
        } else {
            u64::from(nearest_odd(feather_radius(grid_sigma) * 2.0 + 1.0).max(3))
        };
        GuideWork {
            pixels: u64::from(w).saturating_mul(u64::from(h)),
            cells,
            taps,
        }
    }
    pub fn total(&self) -> u64 {
        self.pixels.saturating_add(
            self.cells
                .saturating_mul(self.taps.saturating_mul(4).saturating_add(2)),
        )
    }
    pub fn blur_ranges(&self) -> [(f64, f64); 2] {
        let t = self.total().max(1) as f64;
        let first = self.pixels.saturating_add(self.cells);
        let blur = self.cells.saturating_mul(self.taps).saturating_mul(2);
        let second = first.saturating_add(blur);
        let end = self.total().saturating_sub(self.cells);
        [
            (first as f64 / t, second as f64 / t),
            (second as f64 / t, end as f64 / t),
        ]
    }
}

pub fn sigma_for_size(size_px: f32) -> f32 {
    if size_px.is_finite() {
        (size_px / 2.0).max(0.0)
    } else {
        0.0
    }
}
