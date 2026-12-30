//! The Rust kernel `blood/sampling_denoise.blood` replaced, kept as its oracle: the core's own code as it stood (its `applied_in` is in `filter_kernels_oracle.rs`).

use crate::filter_kernels_oracle::SampleRange;
use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_box_oracle::BoxRows;

pub const CHROMA_RADIUS_FACTOR: usize = 4;
pub const CHROMA_RADIUS_LIMIT: usize = 256;
const CHROMA_GUIDE_EPSILON: f64 = (4.0 / 255.0) * (4.0 / 255.0);
const CHROMA_SLOPE_LIMIT: f64 = 4.0;

const WR: f64 = 0.2126_f32 as f64;
const WG: f64 = 0.7152_f32 as f64;
const WB: f64 = 0.0722_f32 as f64;

pub fn radii(sigma: f64) -> (usize, usize) {
    let luma = ((3.0 * sigma).ceil() as usize).max(1);
    (
        luma,
        luma.saturating_mul(CHROMA_RADIUS_FACTOR)
            .min(CHROMA_RADIUS_LIMIT),
    )
}

pub fn opponent(sample: [f32; 4]) -> (f64, f64, f64) {
    let (r, g, b) = (
        f64::from(sample[0]),
        f64::from(sample[1]),
        f64::from(sample[2]),
    );
    let y = WR * r + WG * g + WB * b;
    (y, b - y, r - y)
}

#[allow(clippy::too_many_arguments)]
pub fn guided_bounded_in(
    width: u32,
    height: u32,
    sigma: f64,
    luminance: f64,
    luma: bool,
    chroma: bool,
    range: &SampleRange,
    read: impl Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let (w, h) = (width as usize, height as usize);
    let n = w * h;
    let (luma_radius, chroma_radius) = radii(sigma);
    let mut out: Vec<[f32; 4]> = reserved_vec(n)?;
    for index in 0..n {
        job.every(index)?;
        out.push([0.0, 0.0, 0.0, read(index)[3]]);
    }
    if !luma && !chroma {
        return Ok(out);
    }
    let split = match (luma, chroma) {
        (true, true) => 0.5,
        (true, false) => 1.0,
        _ => 0.0,
    };
    let plane = Plane { w, h, read: &read };
    if luma {
        plane.luma(
            &mut out,
            luma_radius,
            luminance,
            range,
            job.range(0.0, split),
        )?;
    }
    if chroma {
        plane.chroma(&mut out, chroma_radius, job.range(split, 1.0))?;
    }
    Ok(out)
}

struct Plane<'a, F: Fn(usize) -> [f32; 4]> {
    w: usize,
    h: usize,
    read: &'a F,
}

impl<F: Fn(usize) -> [f32; 4]> Plane<'_, F> {
    fn alpha(&self, index: usize) -> f64 {
        f64::from((self.read)(index)[3])
    }

    fn guide(&self, index: usize) -> f64 {
        opponent((self.read)(index)).0
    }

    fn component(&self, index: usize, channel: usize) -> f64 {
        let (_, u, v) = opponent((self.read)(index));
        if channel == 1 {
            u
        } else {
            v
        }
    }

    fn delay(&self, r: usize) -> Result<(Vec<f64>, usize), String> {
        let rows = r.saturating_add(1).min(self.h);
        let mut ring: Vec<f64> = reserved_vec(rows * self.w)?;
        ring.resize(rows * self.w, 0.0);
        Ok((ring, rows))
    }

    fn row(&self) -> Result<Vec<f64>, String> {
        let mut row: Vec<f64> = reserved_vec(self.w)?;
        row.resize(self.w, 0.0);
        Ok(row)
    }

    fn luma(
        &self,
        out: &mut [[f32; 4]],
        r: usize,
        luminance: f64,
        range: &SampleRange,
        job: JobContext<'_>,
    ) -> Result<(), String> {
        let (w, h) = (self.w, self.h);
        let mut s0 = BoxRows::new(w, h, r)?;
        let mut s1 = BoxRows::new(w, h, r)?;
        let mut s2 = BoxRows::new(w, h, r)?;
        let mut slope_bar = BoxRows::new(w, h, r)?;
        let mut offset_bar = BoxRows::new(w, h, r)?;
        let (mut weights, delay) = self.delay(r)?;
        let mut slope = self.row()?;
        let mut offset = self.row()?;
        let epsilon = luminance * luminance;
        let (mut regressed, mut written) = (0usize, 0usize);
        for _ in 0..h {
            s0.push(|i| self.alpha(i), job)?;
            s1.push(|i| self.alpha(i) * self.guide(i), job)?;
            s2.push(
                |i| {
                    let value = self.guide(i);
                    self.alpha(i) * value * value
                },
                job,
            )?;
            while s0.ready() {
                let at = (regressed % delay) * w;
                weights[at..at + w].copy_from_slice(s0.emit(job)?);
                let (sum1, sum2) = (s1.emit(job)?, s2.emit(job)?);
                for x in 0..w {
                    job.every(x)?;
                    let weight = weights[at + x];
                    if weight <= 0.0 {
                        slope[x] = 1.0;
                        offset[x] = 0.0;
                        continue;
                    }
                    let mean = sum1[x] / weight;
                    let variance = (sum2[x] / weight - mean * mean).max(0.0);
                    // Zero variance means the window has no detail to keep,
                    // so the model is the mean alone. The branch is not an
                    // optimization: a `luminance` small enough to square to
                    // zero is admissible in [0,0.25], and on a flat window
                    // that would make this 0/0 — one NaN then poisons the
                    // running box accumulator for the rest of its row and
                    // every row below it, and an in-range parameter would make
                    // the document unrenderable rather than merely unfiltered.
                    let a = if variance > 0.0 {
                        variance / (variance + epsilon)
                    } else {
                        0.0
                    };
                    slope[x] = a;
                    offset[x] = mean * (1.0 - a);
                }
                let base = regressed * w;
                slope_bar.push(|i| self.alpha(i) * slope[i - base], job)?;
                offset_bar.push(|i| self.alpha(i) * offset[i - base], job)?;
                regressed += 1;
                while slope_bar.ready() {
                    let (sb, ob) = (slope_bar.emit(job)?, offset_bar.emit(job)?);
                    let at = (written % delay) * w;
                    for x in 0..w {
                        job.every(x)?;
                        let weight = weights[at + x];
                        if weight <= 0.0 {
                            continue;
                        }
                        let index = written * w + x;
                        let value = self.guide(index);
                        let smoothed = range.color((sb[x] * value + ob[x]) / weight);
                        out[index][0] = (smoothed - value) as f32;
                    }
                    written += 1;
                    job.report(written as f64 / h as f64, 6)?;
                }
            }
        }
        Ok(())
    }

    fn chroma(&self, out: &mut [[f32; 4]], r: usize, job: JobContext<'_>) -> Result<(), String> {
        let (w, h) = (self.w, self.h);
        let mut c0 = BoxRows::new(w, h, r)?;
        let mut cy = BoxRows::new(w, h, r)?;
        let mut cyy = BoxRows::new(w, h, r)?;
        // Per channel (U, V): the alpha-weighted component and its product
        // with the guide.
        let mut sc = [BoxRows::new(w, h, r)?, BoxRows::new(w, h, r)?];
        let mut syc = [BoxRows::new(w, h, r)?, BoxRows::new(w, h, r)?];
        let mut slope_bar = [BoxRows::new(w, h, r)?, BoxRows::new(w, h, r)?];
        let mut offset_bar = [BoxRows::new(w, h, r)?, BoxRows::new(w, h, r)?];
        let (mut weights, delay) = self.delay(r)?;
        let mut mean = self.row()?;
        let mut variance = self.row()?;
        let mut slope = [self.row()?, self.row()?];
        let mut offset = [self.row()?, self.row()?];
        let (mut regressed, mut written) = (0usize, 0usize);
        for _ in 0..h {
            c0.push(|i| self.alpha(i), job)?;
            cy.push(|i| self.alpha(i) * self.guide(i), job)?;
            cyy.push(
                |i| {
                    let value = self.guide(i);
                    self.alpha(i) * value * value
                },
                job,
            )?;
            for (k, channel) in [1usize, 2].into_iter().enumerate() {
                sc[k].push(|i| self.alpha(i) * self.component(i, channel), job)?;
                syc[k].push(
                    |i| self.alpha(i) * self.guide(i) * self.component(i, channel),
                    job,
                )?;
            }
            while c0.ready() {
                let at = (regressed % delay) * w;
                weights[at..at + w].copy_from_slice(c0.emit(job)?);
                let (sum_y, sum_yy) = (cy.emit(job)?, cyy.emit(job)?);
                for x in 0..w {
                    job.every(x)?;
                    let weight = weights[at + x];
                    let m = if weight > 0.0 { sum_y[x] / weight } else { 0.0 };
                    variance[x] = if weight > 0.0 {
                        (sum_yy[x] / weight - m * m).max(0.0)
                    } else {
                        0.0
                    };
                    mean[x] = m;
                }
                for k in 0..2 {
                    let (sum_c, sum_yc) = (sc[k].emit(job)?, syc[k].emit(job)?);
                    for x in 0..w {
                        job.every(x)?;
                        let weight = weights[at + x];
                        if weight <= 0.0 {
                            slope[k][x] = 0.0;
                            offset[k][x] = 0.0;
                            continue;
                        }
                        let component_mean = sum_c[x] / weight;
                        let covariance = sum_yc[x] / weight - mean[x] * component_mean;
                        let a = (covariance / (variance[x] + CHROMA_GUIDE_EPSILON))
                            .clamp(-CHROMA_SLOPE_LIMIT, CHROMA_SLOPE_LIMIT);
                        slope[k][x] = a;
                        offset[k][x] = component_mean - a * mean[x];
                    }
                }
                let base = regressed * w;
                for k in 0..2 {
                    let (sl, of) = (&slope[k], &offset[k]);
                    slope_bar[k].push(|i| self.alpha(i) * sl[i - base], job)?;
                    offset_bar[k].push(|i| self.alpha(i) * of[i - base], job)?;
                }
                regressed += 1;
                while slope_bar[0].ready() {
                    let at = (written % delay) * w;
                    for (k, channel) in [1usize, 2].into_iter().enumerate() {
                        let (sb, ob) = (slope_bar[k].emit(job)?, offset_bar[k].emit(job)?);
                        for x in 0..w {
                            job.every(x)?;
                            let weight = weights[at + x];
                            if weight <= 0.0 {
                                continue;
                            }
                            let index = written * w + x;
                            let smoothed = (sb[x] * self.guide(index) + ob[x]) / weight;
                            out[index][channel] =
                                (smoothed - self.component(index, channel)) as f32;
                        }
                    }
                    written += 1;
                    job.report(written as f64 / h as f64, 6)?;
                }
            }
        }
        Ok(())
    }
}
