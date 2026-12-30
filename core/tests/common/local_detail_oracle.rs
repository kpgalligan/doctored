//! The Rust kernel `blood/local_detail.blood` replaced, kept as its oracle: the core's own code as it stood with `precision_sampling`'s `visible_range` and `sampling_denoise`'s `halves`.

use crate::filter_kernels_oracle::{evaluated_in, FilterKind, SampleRange};
use crate::filter_neighborhood_oracle::{neighborhood_plane_in, Neighborhood};
use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_oracle::ColorRange;
use crate::sampling_smart_sharpen_oracle::{
    SharpenRemove, SmartSharpen, TonalFade, NOISE_LEVEL_AT_FULL,
};

pub const SHARPEN_RADIUS: f64 = 1.0;
pub const SHARPEN_AMOUNT_AT_FULL: f64 = 150.0;
pub const SOFTEN_RADIUS_AT_FULL: f64 = 3.0;
pub const NOISE_RADIUS: f64 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LocalDetail {
    pub sharpness: f64,
    pub noise_reduction: f64,
}

impl LocalDetail {
    pub fn validate(&self) -> Result<(), String> {
        let within = |v: f64, low: f64, high: f64| v.is_finite() && (low..=high).contains(&v);
        if !within(self.sharpness, -100.0, 100.0) || !within(self.noise_reduction, 0.0, 100.0) {
            return Err(
                "invalid local detail: sharpness is -100 to 100, noise reduction 0 to 100".into(),
            );
        }
        Ok(())
    }

    pub fn identity(&self) -> bool {
        self.sharpness == 0.0 && self.noise_reduction == 0.0
    }

    pub fn denoise(&self) -> Option<(Neighborhood, FilterKind)> {
        (self.noise_reduction > 0.0).then(|| {
            let luminance = self.noise_reduction / 100.0 * NOISE_LEVEL_AT_FULL;
            let (luma, chroma) = halves(luminance, 0.0, 0.0);
            (
                Neighborhood::Denoise {
                    sigma: NOISE_RADIUS,
                    luminance,
                    luma,
                    chroma,
                },
                FilterKind::ReduceNoise {
                    luminance,
                    detail: 0.0,
                    color: 0.0,
                },
            )
        })
    }

    pub fn sharpen(&self) -> Option<SmartSharpen> {
        let off = TonalFade {
            fade: 0.0,
            tonal_width: 0.0,
            radius: 0,
        };
        (self.sharpness > 0.0).then_some(SmartSharpen {
            amount: self.sharpness / 100.0 * SHARPEN_AMOUNT_AT_FULL,
            radius: SHARPEN_RADIUS,
            noise: 0.0,
            remove: SharpenRemove::Gaussian,
            angle: 0.0,
            shadows: off,
            highlights: off,
        })
    }

    pub fn soften(&self) -> Option<Neighborhood> {
        (self.sharpness < 0.0).then(|| Neighborhood::Gaussian {
            sigma: -self.sharpness / 100.0 * SOFTEN_RADIUS_AT_FULL,
        })
    }

    pub fn plane_in(
        &self,
        read: impl Fn(usize) -> [f32; 4],
        dimensions: (u32, u32),
        range: &SampleRange,
        job: JobContext<'_>,
    ) -> Result<Vec<[f32; 4]>, String> {
        let n = dimensions.0 as usize * dimensions.1 as usize;
        let denoise = self.denoise();
        let split = if denoise.is_some() && self.sharpness != 0.0 {
            0.5
        } else if denoise.is_some() {
            1.0
        } else {
            0.0
        };
        let denoised = match denoise {
            Some((neighborhood, kind)) => {
                let part = job.range(0.0, split);
                let mut plane = neighborhood_plane_in(
                    neighborhood,
                    dimensions,
                    range,
                    &read,
                    part.range(0.0, 0.9),
                )?;
                let combine = part.range(0.9, 1.0);
                for (i, out) in plane.iter_mut().enumerate() {
                    combine.every(i)?;
                    *out = evaluated_in(kind, read(i), *out, range);
                }
                Some(plane)
            }
            None => None,
        };
        let source = |i: usize| match &denoised {
            Some(plane) => plane[i],
            None => read(i),
        };
        let job = job.range(split, 1.0);
        // At `Extended` the sharpen or soften reads the denoised plane, so
        // its visible range is that plane's (the range a float filter on the
        // denoised layer would measure), not the caller's: Reduce Noise can
        // move a component past what `read` held, and the Unsharp combine
        // clamps its low-pass to the range it is given.
        let range = match (range, &denoised) {
            (SampleRange::Extended { .. }, Some(plane)) => SampleRange::Extended {
                visible: visible_range(plane.iter().copied(), job)?,
            },
            _ => *range,
        };
        let range = &range;
        if let Some(sharpen) = self.sharpen() {
            return sharpen.plane_in(source, dimensions, range, job);
        }
        if let Some(soften) = self.soften() {
            let mut plane =
                neighborhood_plane_in(soften, dimensions, range, source, job.range(0.0, 0.9))?;
            let combine = job.range(0.9, 1.0);
            for (i, out) in plane.iter_mut().enumerate() {
                combine.every(i)?;
                *out = evaluated_in(FilterKind::GaussianBlur, source(i), *out, range);
            }
            return Ok(plane);
        }
        match denoised {
            Some(plane) => Ok(plane),
            None => {
                let mut out = reserved_vec(n)?;
                for i in 0..n {
                    job.every(i)?;
                    out.push(read(i));
                }
                Ok(out)
            }
        }
    }
}

pub fn visible_range(
    pixels: impl IntoIterator<Item = [f32; 4]>,
    job: JobContext<'_>,
) -> Result<ColorRange, String> {
    let mut range: Option<ColorRange> = None;
    for (i, pixel) in pixels.into_iter().enumerate() {
        job.every(i)?;
        if pixel[3] <= 0.0 {
            continue;
        }
        let r = range.get_or_insert(ColorRange {
            min: [pixel[0], pixel[1], pixel[2]],
            max: [pixel[0], pixel[1], pixel[2]],
        });
        for ((min, max), &value) in r.min.iter_mut().zip(&mut r.max).zip(&pixel[..3]) {
            *min = min.min(value);
            *max = max.max(value);
        }
    }
    Ok(range.unwrap_or(ColorRange {
        min: [0.0; 3],
        max: [0.0; 3],
    }))
}

pub fn halves(luminance: f64, detail: f64, color: f64) -> (bool, bool) {
    (luminance > 0.0 && detail < 1.0, color > 0.0)
}
