//! The Rust kernel `blood/sampling_presence.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::filter_kernels_oracle::{applied_in, SampleRange};
use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_dehaze_oracle::{airlight, dehaze_in, unit_rgb, veil};
use crate::sampling_denoise_oracle::{guided_bounded_in, opponent};

pub const REFERENCE_SIDE: f64 = 2048.0;
const FINE_RADIUS: f64 = 1.0;
const MID_RADIUS: f64 = 6.0;
const COARSE_RADIUS: f64 = 40.0;
const HAZE_RADIUS: f64 = 24.0;
pub const RADIUS_LIMIT: u32 = 192;
const BASE_EPSILON_LEVEL: f64 = 0.05;
const TEXTURE_GAIN: f64 = 1.0;
const CLARITY_GAIN: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Presence {
    pub texture: f64,
    pub clarity: f64,
    pub dehaze: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PresenceRadii {
    pub fine: u32,
    pub mid: u32,
    pub coarse: u32,
    pub haze: u32,
}

pub fn presence_radii(dimensions: (u32, u32)) -> PresenceRadii {
    let unit = f64::from(dimensions.0.max(dimensions.1)) / REFERENCE_SIDE;
    let scaled = |radius: f64| (radius * unit).round() as u32;
    let fine = scaled(FINE_RADIUS).max(1);
    let mid = scaled(MID_RADIUS).max(fine + 1);
    let coarse = scaled(COARSE_RADIUS).max(mid + 1);
    PresenceRadii {
        fine: fine.min(RADIUS_LIMIT),
        mid: mid.min(RADIUS_LIMIT),
        coarse: coarse.min(RADIUS_LIMIT),
        haze: scaled(HAZE_RADIUS).clamp(2, RADIUS_LIMIT),
    }
}

fn sigma(radius: u32) -> f64 {
    (f64::from(radius) - 0.5) / 3.0
}

pub fn base_delta(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    radius: u32,
    epsilon_level: f64,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    base_delta_in(
        read,
        dimensions,
        radius,
        epsilon_level,
        &SampleRange::Unit,
        job,
    )
}

pub fn base_delta_in(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    radius: u32,
    epsilon_level: f64,
    range: &SampleRange,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let plane = guided_bounded_in(
        dimensions.0,
        dimensions.1,
        sigma(radius),
        epsilon_level,
        true,
        false,
        range,
        read,
        job,
    )?;
    let mut out: Vec<f32> = reserved_vec(plane.len())?;
    for (i, sample) in plane.iter().enumerate() {
        job.every(i)?;
        out.push(sample[0]);
    }
    Ok(out)
}

pub fn texture(fine: f32, mid: f32, amount: f64) -> f64 {
    amount / 100.0 * TEXTURE_GAIN * (f64::from(fine) - f64::from(mid))
}

pub fn clarity(mid: f32, coarse: f32, luma: f64, amount: f64) -> f64 {
    let y = luma.clamp(0.0, 1.0);
    amount / 100.0 * CLARITY_GAIN * 4.0 * y * (1.0 - y) * (f64::from(mid) - f64::from(coarse))
}

impl Presence {
    pub fn identity(&self) -> bool {
        self.texture == 0.0 && self.clarity == 0.0 && self.dehaze == 0.0
    }

    pub fn passes(&self, radii: PresenceRadii) -> [Option<u32>; 4] {
        let (texture, clarity) = (self.texture != 0.0, self.clarity != 0.0);
        [
            (self.dehaze > 0.0).then_some(radii.haze),
            texture.then_some(radii.fine),
            (texture || clarity).then_some(radii.mid),
            clarity.then_some(radii.coarse),
        ]
    }

    pub fn plane_in(
        &self,
        read: impl Fn(usize) -> [f32; 4],
        dimensions: (u32, u32),
        range: &SampleRange,
        job: JobContext<'_>,
    ) -> Result<Vec<[f32; 4]>, String> {
        let n = dimensions.0 as usize * dimensions.1 as usize;
        let [haze, fine, mid, coarse] = self.passes(presence_radii(dimensions));
        let stages = [haze, fine, mid, coarse].iter().flatten().count() + 1;
        let mut stage = 0_usize;
        let mut share = || {
            let range = job.range(
                stage as f64 / stages as f64,
                (stage + 1) as f64 / stages as f64,
            );
            stage += 1;
            range
        };
        let amount = self.dehaze;
        // No visible pixel has no airlight, and nothing to dehaze either.
        // Rule D: the haze estimate reads RGB clamped to 0…1, which is the
        // sample itself at `Unit`.
        let clipped = |i: usize| unit_rgb(read(i));
        let light = if amount != 0.0 {
            airlight(clipped, n, job)?
        } else {
            None
        };
        let veiled = match (light, haze) {
            (Some(light), Some(radius)) => Some(veil(clipped, dimensions, light, radius, share())?),
            (None, Some(_)) => {
                share();
                None
            }
            _ => None,
        };
        let hazed = |i: usize| match light {
            Some(light) => dehaze_in(
                read(i),
                light,
                veiled.as_ref().map_or(0.0, |v| v[i]),
                amount,
                range,
            ),
            None => read(i),
        };
        let mut base = |radius: Option<u32>| {
            radius
                .map(|r| base_delta_in(hazed, dimensions, r, BASE_EPSILON_LEVEL, range, share()))
                .transpose()
        };
        let fine = base(fine)?;
        let mid = base(mid)?;
        let coarse = base(coarse)?;
        let job = share();
        let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
        let mut out: Vec<[f32; 4]> = reserved_vec(n)?;
        for row in 0..h {
            for i in row * w..(row + 1) * w {
                job.every(i)?;
                let sample = hazed(i);
                if sample[3] <= 0.0 || mid.is_none() {
                    out.push(sample);
                    continue;
                }
                let mut delta = 0.0_f64;
                if let (Some(fine), Some(mid)) = (&fine, &mid) {
                    delta += texture(fine[i], mid[i], self.texture);
                }
                if let (Some(mid), Some(coarse)) = (&mid, &coarse) {
                    delta += clarity(mid[i], coarse[i], opponent(sample).0, self.clarity);
                }
                out.push(applied_in(sample, delta, 0.0, 0.0, range));
            }
            job.report((row + 1) as f64 / h as f64, 6)?;
        }
        Ok(out)
    }
}
