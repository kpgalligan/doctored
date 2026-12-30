//! The Rust kernel `blood/sampling_lens.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::adjust_tone_oracle::Exposure;
use crate::filter_kernels_oracle::SampleRange;
use crate::job_oracle::{reserved_vec, JobContext};
use crate::lens_model_oracle::{
    radial_map, radial_monotone, vignette_radius, vignette_stops, LensProfile,
};
use crate::sampling_oracle::Kernel;
use crate::sampling_walk_oracle::map_into;

pub const DISTORTION_K1_PER_UNIT: f64 = 0.0008;
pub const CHROMATIC_SCALE_PER_UNIT: f64 = 0.00002;
pub const PERSPECTIVE_PER_UNIT: f64 = 0.004;
pub const VIGNETTE_STOPS_PER_UNIT: f64 = 0.02;
const OUTSIDE: [f64; 2] = [-1e9, -1e9];
pub const SCALE_MIN: f64 = 50.0;
pub const SCALE_MAX: f64 = 150.0;
const FILL_SLACK: f64 = 1e-9;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LensCorrection {
    pub distortion: f64,
    pub chromatic_red_cyan: f64,
    pub chromatic_blue_yellow: f64,
    pub vignette_amount: f64,
    pub vignette_midpoint: f64,
    pub vertical_perspective: f64,
    pub horizontal_perspective: f64,
    pub angle: f64,
    pub scale: f64,
    pub auto_scale: bool,
    pub profile: Option<LensProfile>,
}

pub type Gain<'a> = Option<&'a dyn Fn([f32; 3], f32) -> [f32; 3]>;

impl LensCorrection {
    fn active_profile(&self) -> Option<&LensProfile> {
        self.profile.as_ref().filter(|p| !p.neutral())
    }

    fn profile_geometry(&self) -> bool {
        self.active_profile()
            .is_some_and(|p| p.distortion.is_some() || p.tca.is_some())
    }

    pub fn profile_vignetting(&self) -> bool {
        self.active_profile()
            .is_some_and(|p| p.vignetting.is_some())
    }

    fn vignettes(&self) -> bool {
        self.vignette_amount != 0.0 || self.profile_vignetting()
    }

    fn geometry_identity(&self) -> bool {
        self.manual_geometry_identity() && !self.profile_geometry()
    }

    fn manual_geometry_identity(&self) -> bool {
        self.distortion == 0.0
            && self.chromatic_red_cyan == 0.0
            && self.chromatic_blue_yellow == 0.0
            && self.vertical_perspective == 0.0
            && self.horizontal_perspective == 0.0
            && self.angle == 0.0
            && (self.auto_scale || self.scale == 100.0)
    }

    pub fn identity(&self) -> bool {
        self.geometry_identity() && !self.vignettes()
    }

    fn passes(&self) -> u64 {
        if self.geometry_identity() {
            0
        } else if self.chromatic_red_cyan == 0.0
            && self.chromatic_blue_yellow == 0.0
            && self.active_profile().is_none_or(|p| p.tca.is_none())
        {
            1
        } else {
            3
        }
    }

    pub fn source_point(
        &self,
        dimensions: (u32, u32),
        x: f64,
        y: f64,
        channel: usize,
    ) -> Option<[f64; 2]> {
        if !self.profile_geometry() {
            return self.manual_point(dimensions, x, y, channel);
        }
        let point = if self.manual_geometry_identity() {
            [x, y]
        } else {
            self.manual_point(dimensions, x, y, channel)?
        };
        self.active_profile()?.source(dimensions, point, channel)
    }

    fn manual_point(
        &self,
        dimensions: (u32, u32),
        x: f64,
        y: f64,
        channel: usize,
    ) -> Option<[f64; 2]> {
        let (w, h) = (f64::from(dimensions.0), f64::from(dimensions.1));
        let c = [w / 2.0, h / 2.0];
        let radius = w.max(h) / 2.0;
        let s = self.scale / 100.0;
        let n = [(x - c[0]) / radius / s, (y - c[1]) / radius / s];
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let n = [n[0] * cos - n[1] * sin, n[0] * sin + n[1] * cos];
        let d = 1.0
            + self.horizontal_perspective * PERSPECTIVE_PER_UNIT * n[0]
            + self.vertical_perspective * PERSPECTIVE_PER_UNIT * n[1];
        if d.is_nan() || d <= 0.0 {
            return None;
        }
        let n = [n[0] / d, n[1] / d];
        let radial = [-self.distortion * DISTORTION_K1_PER_UNIT, 0.0, 0.0];
        if !radial_monotone(n[0] * n[0] + n[1] * n[1], radial) {
            return None;
        }
        let lateral = match channel {
            0 => 1.0 + self.chromatic_red_cyan * CHROMATIC_SCALE_PER_UNIT,
            2 => 1.0 + self.chromatic_blue_yellow * CHROMATIC_SCALE_PER_UNIT,
            _ => 1.0,
        };
        let point = [c[0] + radius * n[0], c[1] + radius * n[1]];
        Some(radial_map(c, radius, point, radial, lateral))
    }

    pub fn fill_scale(&self, dimensions: (u32, u32)) -> u32 {
        // Every trial runs with Auto Scale OFF: `manual_geometry_identity`
        // treats Scale as 100 while `auto_scale` is set, so a trial that kept
        // the flag would skip the manual stage whenever the other sliders are
        // 0 and a profile moves points, and every trial would be Scale 100.
        let trial = |s: u32| LensCorrection {
            scale: f64::from(s),
            auto_scale: false,
            ..*self
        };
        if dimensions.0 == 0 || dimensions.1 == 0 || trial(100).geometry_identity() {
            return 100;
        }
        let (min, max) = (SCALE_MIN as u32, SCALE_MAX as u32);
        if !trial(max).fills(dimensions) {
            return max;
        }
        // `lo` is never tested (one below the range); `hi` always fills.
        let (mut lo, mut hi) = (min - 1, max);
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if trial(mid).fills(dimensions) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        hi
    }

    fn fills(&self, dimensions: (u32, u32)) -> bool {
        let (w, h) = (f64::from(dimensions.0), f64::from(dimensions.1));
        let channels: &[usize] = if self.passes() == 3 { &[1, 0, 2] } else { &[1] };
        let (x_range, y_range) = (
            0.5 - FILL_SLACK..=w - 0.5 + FILL_SLACK,
            0.5 - FILL_SLACK..=h - 0.5 + FILL_SLACK,
        );
        let inside = |x: f64, y: f64| {
            channels.iter().all(|&channel| {
                self.source_point(dimensions, x, y, channel)
                    .is_some_and(|[sx, sy]| x_range.contains(&sx) && y_range.contains(&sy))
            })
        };
        (0..dimensions.0).all(|i| {
            let x = f64::from(i) + 0.5;
            inside(x, 0.5) && inside(x, h - 0.5)
        }) && (0..dimensions.1).all(|j| {
            let y = f64::from(j) + 0.5;
            inside(0.5, y) && inside(w - 0.5, y)
        })
    }

    pub fn resolved(&self, dimensions: (u32, u32)) -> LensCorrection {
        if !self.auto_scale {
            return *self;
        }
        LensCorrection {
            scale: f64::from(self.fill_scale(dimensions)),
            auto_scale: false,
            ..*self
        }
    }

    pub fn plane_with_gain(
        &self,
        read: impl Fn(usize) -> [f32; 4],
        dimensions: (u32, u32),
        range: &SampleRange,
        job: JobContext<'_>,
        gain: Gain<'_>,
    ) -> Result<Vec<[f32; 4]>, String> {
        // Auto Scale resolves at the plane it runs on (a proxy at the
        // proxy's size), so the vignette and every depth run that lens.
        if self.auto_scale {
            return self
                .resolved(dimensions)
                .plane_with_gain(read, dimensions, range, job, gain);
        }
        let floor = range.alpha_floor();
        let n = dimensions.0 as usize * dimensions.1 as usize;
        let passes = self.passes();
        let stages = (passes + u64::from(self.vignettes())).max(1) as f64;
        let mut out: Vec<[f32; 4]> = reserved_vec(n)?;
        if passes == 0 {
            for i in 0..n {
                job.every(i)?;
                out.push(read(i));
            }
        } else {
            out.resize(n, [0.0; 4]);
        }
        let map = |channel: usize| {
            move |x: f64, y: f64, _: JobContext<'_>| -> Result<[f64; 2], String> {
                Ok(self
                    .source_point(dimensions, x, y, channel)
                    .unwrap_or(OUTSIDE))
            }
        };
        let premultiplied = |c: usize| {
            move |acc: &mut [f64; 2], p: [f32; 4], w: f64| {
                let alpha = f64::from(p[3]);
                acc[0] += f64::from(p[c]) * alpha * w;
                acc[1] += alpha * w;
            }
        };
        let unit = |v: f64| v.clamp(0.0, 1.0) as f32;
        if passes == 1 {
            map_into::<_, _, 4>(
                dimensions,
                dimensions,
                Kernel::Bicubic,
                map(1),
                &read,
                |acc, p, w| {
                    let alpha = f64::from(p[3]);
                    for c in 0..3 {
                        acc[c] += f64::from(p[c]) * alpha * w;
                    }
                    acc[3] += alpha * w;
                },
                |acc| {
                    if acc[3] < floor {
                        [0.0; 4]
                    } else {
                        [
                            range.resampled(0, acc[0] / acc[3]) as f32,
                            range.resampled(1, acc[1] / acc[3]) as f32,
                            range.resampled(2, acc[2] / acc[3]) as f32,
                            unit(acc[3]),
                        ]
                    }
                },
                |i, p| out[i] = p,
                job.range(0.0, 1.0 / stages),
            )?;
        } else if passes == 3 {
            // Green first: it carries the alpha, which the other two passes
            // leave alone.
            for (k, channel) in [1_usize, 0, 2].into_iter().enumerate() {
                map_into::<_, _, 2>(
                    dimensions,
                    dimensions,
                    Kernel::Bicubic,
                    map(channel),
                    &read,
                    premultiplied(channel),
                    |acc| acc,
                    |i, acc| {
                        if channel == 1 {
                            out[i][3] = unit(acc[1]);
                        }
                        out[i][channel] = if acc[1] < floor {
                            0.0
                        } else {
                            range.resampled(channel, acc[0] / acc[1]) as f32
                        };
                    },
                    job.range(k as f64 / stages, (k + 1) as f64 / stages),
                )?;
            }
            for (i, p) in out.iter_mut().enumerate() {
                job.every(i)?;
                if f64::from(p[3]) < floor {
                    *p = [0.0; 4];
                }
            }
        }
        if self.vignettes() {
            self.vignette(
                &mut out,
                dimensions,
                range,
                job.range(passes as f64 / stages, 1.0),
                gain,
            )?;
        }
        Ok(out)
    }

    fn vignette(
        &self,
        out: &mut [[f32; 4]],
        dimensions: (u32, u32),
        range: &SampleRange,
        job: JobContext<'_>,
        gain: Gain<'_>,
    ) -> Result<(), String> {
        let extended = matches!(range, SampleRange::Extended { .. });
        let (w, h) = dimensions;
        let c = [f64::from(w) / 2.0, f64::from(h) / 2.0];
        let radius = vignette_radius(c, w, h);
        let manual = self.vignette_amount != 0.0;
        let profile = self.active_profile().filter(|p| p.vignetting.is_some());
        let stops = self.vignette_amount * VIGNETTE_STOPS_PER_UNIT;
        let falloff = 4.0_f64.powf((self.vignette_midpoint - 50.0) / 50.0);
        let width = w as usize;
        if width == 0 {
            return Ok(());
        }
        for (row, line) in out.chunks_mut(width).enumerate() {
            for (column, p) in line.iter_mut().enumerate() {
                job.every(row * width + column)?;
                if p[3] <= 0.0 {
                    continue;
                }
                let (x, y) = (column as f64 + 0.5, row as f64 + 0.5);
                let mut total = 0.0;
                if manual && radius != 0.0 {
                    let Some(s) = self.manual_point(dimensions, x, y, 1) else {
                        continue;
                    };
                    let fraction = (s[0] - c[0]).hypot(s[1] - c[1]) / radius;
                    total = vignette_stops(stops, fraction, falloff);
                }
                if let Some(profile) = profile {
                    let Some(s) = self.source_point(dimensions, x, y, 1) else {
                        continue;
                    };
                    total += profile.vignette_stops(dimensions, s);
                }
                apply_vignette_stops(p, total as f32, extended, gain);
            }
            job.report((row + 1) as f64 / f64::from(h), 6)?;
        }
        Ok(())
    }
}

pub fn apply_vignette_stops(p: &mut [f32; 4], stops: f32, extended: bool, gain: Gain<'_>) {
    if stops == 0.0 {
        return;
    }
    if let Some(gain) = gain {
        let rgb = gain([p[0], p[1], p[2]], stops);
        for (channel, value) in p.iter_mut().zip(rgb) {
            *channel = value.clamp(0.0, 1.0);
        }
        return;
    }
    if extended {
        let gain = f64::from(stops).exp2();
        for channel in p.iter_mut().take(3) {
            *channel = (f64::from(*channel) * gain) as f32;
        }
        return;
    }
    let rgb = Exposure::gain_only(stops).apply([p[0], p[1], p[2]]);
    for (channel, value) in p.iter_mut().zip(rgb) {
        *channel = value.clamp(0.0, 1.0);
    }
}
