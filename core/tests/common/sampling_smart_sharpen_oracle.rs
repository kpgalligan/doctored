//! The Rust kernel `blood/sampling_smart_sharpen.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::filter_kernels_oracle::{applied_in, evaluated_in, FilterKind, SampleRange};
use crate::filter_neighborhood_oracle::{neighborhood_plane_in, Neighborhood};
use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_box_oracle::BoxRows;
use crate::sampling_disc_oracle::{disc_plane, DiscWeight};
use crate::sampling_motion_oracle::motion_plane;
use crate::sampling_presence_oracle::base_delta_in;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharpenRemove {
    Gaussian,
    Lens,
    Motion,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TonalFade {
    pub fade: f64,
    pub tonal_width: f64,
    pub radius: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmartSharpen {
    pub amount: f64,
    pub radius: f64,
    pub noise: f64,
    pub remove: SharpenRemove,
    pub angle: f64,
    pub shadows: TonalFade,
    pub highlights: TonalFade,
}

pub const LENS_OVERSHOOT: f64 = 2.0 / 255.0;
const NOISE_RADIUS: u32 = 2;
pub const NOISE_LEVEL_AT_FULL: f64 = 0.1;

pub fn motion_distance(radius: f64) -> u32 {
    ((2.0 * radius).round() as u32).max(1)
}

pub fn lens_reach(radius: f64) -> u32 {
    (radius.ceil() as u32).max(1)
}

fn fade_term(section: &TonalFade, ramp: f64) -> f64 {
    let (f, t) = (section.fade / 100.0, section.tonal_width / 100.0);
    if f == 0.0 || t == 0.0 {
        return 1.0;
    }
    1.0 - f * ramp.clamp(0.0, 1.0)
}

pub fn fade_weight(
    shadows: &TonalFade,
    highlights: &TonalFade,
    shadow_luma: f64,
    highlight_luma: f64,
) -> f64 {
    let ts = shadows.tonal_width / 100.0;
    let th = highlights.tonal_width / 100.0;
    let s = if ts > 0.0 {
        1.0 - shadow_luma / ts
    } else {
        0.0
    };
    let h = if th > 0.0 {
        1.0 - (1.0 - highlight_luma) / th
    } else {
        0.0
    };
    fade_term(shadows, s) * fade_term(highlights, h)
}

fn active(section: &TonalFade) -> Option<u32> {
    (section.fade > 0.0 && section.tonal_width > 0.0).then_some(section.radius)
}

fn unit_luma(p: [f32; 4]) -> f64 {
    (f64::from(0.2126_f32) * f64::from(p[0])
        + f64::from(0.7152_f32) * f64::from(p[1])
        + f64::from(0.0722_f32) * f64::from(p[2]))
    .clamp(0.0, 1.0)
}

fn tone_plane(
    base: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    radius: u32,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let r = radius as usize;
    let mut weighted = BoxRows::new(w, h, r)?;
    let mut weights = BoxRows::new(w, h, r)?;
    let mut out: Vec<f32> = reserved_vec(w * h)?;
    for _ in 0..h {
        weighted.push(
            |i| {
                let p = base(i);
                f64::from(p[3]) * unit_luma(p)
            },
            job,
        )?;
        weights.push(|i| f64::from(base(i)[3]), job)?;
        while weighted.ready() {
            let (sum, alpha) = (weighted.emit(job)?, weights.emit(job)?);
            for x in 0..w {
                // A window of no visible pixel (or only the sliding sums'
                // rounding residue) reads 0; the clamp absorbs the residue.
                out.push(if alpha[x] > 0.0 {
                    (sum[x] / alpha[x]).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                });
            }
            job.report(out.len() as f64 / (w * h) as f64, 6)?;
        }
    }
    Ok(out)
}

impl SmartSharpen {
    fn tones(&self) -> [Option<u32>; 2] {
        [active(&self.shadows), active(&self.highlights)]
    }

    pub fn plane_in(
        &self,
        read: impl Fn(usize) -> [f32; 4],
        dimensions: (u32, u32),
        range: &SampleRange,
        job: JobContext<'_>,
    ) -> Result<Vec<[f32; 4]>, String> {
        let tones = self.tones();
        let stages = usize::from(self.noise > 0.0) + tones.iter().flatten().count() + 2;
        let mut stage = 0_usize;
        let mut share = || {
            let part = job.range(
                stage as f64 / stages as f64,
                (stage + 1) as f64 / stages as f64,
            );
            stage += 1;
            part
        };
        let delta = if self.noise > 0.0 {
            Some(base_delta_in(
                &read,
                dimensions,
                NOISE_RADIUS,
                self.noise / 100.0 * NOISE_LEVEL_AT_FULL,
                range,
                share(),
            )?)
        } else {
            None
        };
        // Reduce Noise's own combine at detail 0 and colour 0: a pixel with
        // alpha 0 is left as read.
        let base = |i: usize| -> [f32; 4] {
            let p = read(i);
            match &delta {
                Some(dy) if p[3] > 0.0 => applied_in(p, f64::from(dy[i]), 0.0, 0.0, range),
                _ => p,
            }
        };
        let mut tone = |radius: Option<u32>| {
            radius
                .map(|r| tone_plane(base, dimensions, r, share()))
                .transpose()
        };
        let shadow = tone(tones[0])?;
        let highlight = tone(tones[1])?;
        let job_low = share();
        let mut low = match self.remove {
            SharpenRemove::Gaussian => neighborhood_plane_in(
                Neighborhood::Gaussian { sigma: self.radius },
                dimensions,
                range,
                base,
                job_low,
            )?,
            SharpenRemove::Lens => disc_plane(
                base,
                dimensions,
                |_, _| self.radius,
                lens_reach(self.radius),
                DiscWeight::Even,
                range.alpha_floor(),
                job_low,
            )?,
            SharpenRemove::Motion => motion_plane(
                base,
                dimensions,
                self.angle,
                motion_distance(self.radius),
                range,
                job_low,
            )?,
        };
        let job = share();
        let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
        let lens = self.remove == SharpenRemove::Lens;
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                job.every(i)?;
                let source = read(i);
                if source[3] <= 0.0 {
                    low[i] = source;
                    continue;
                }
                let d = base(i);
                let weight = fade_weight(
                    &self.shadows,
                    &self.highlights,
                    shadow.as_ref().map_or(0.0, |l| f64::from(l[i])),
                    highlight.as_ref().map_or(0.0, |l| f64::from(l[i])),
                );
                let kind = FilterKind::UnsharpMask {
                    amount: self.amount / 100.0 * weight,
                    threshold: 0.0,
                };
                let mut out = evaluated_in(kind, d, low[i], range);
                if lens {
                    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
                    for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                        for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                            let p = base(yy * w + xx);
                            if p[3] <= 0.0 {
                                continue;
                            }
                            for c in 0..3 {
                                lo[c] = lo[c].min(f64::from(p[c]));
                                hi[c] = hi[c].max(f64::from(p[c]));
                            }
                        }
                    }
                    for c in 0..3 {
                        // Defensive: the window holds its own opaque pixel, so
                        // its range inverts only if every sample is NaN, which
                        // float sanitizing keeps out; `clamp` would panic on it.
                        if lo[c] <= hi[c] {
                            out[c] = f64::from(out[c])
                                .clamp(lo[c] - LENS_OVERSHOOT, hi[c] + LENS_OVERSHOOT)
                                as f32;
                        }
                    }
                }
                low[i] = out;
            }
            job.report((y + 1) as f64 / h as f64, 6)?;
        }
        Ok(low)
    }
}
