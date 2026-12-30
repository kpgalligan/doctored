//! The Rust kernel `blood/sampling_develop_filter.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::adjust_color_oracle::Vibrance;
use crate::adjust_guide_oracle::{precision_plane, GuidePlane};
use crate::adjust_levels_oracle::{Levels, LevelsStage};
use crate::adjust_mix_oracle::brightness_contrast_modern;
use crate::adjust_tone_oracle::{Exposure, ShadowsHighlights};
use crate::adjust_white_balance_oracle::WhiteBalance;
use crate::filter_kernels_oracle::SampleRange;
use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_presence_oracle::{Presence, REFERENCE_SIDE};

const NEUTRAL_KELVIN: f64 = 6504.0;
const MIRED: f64 = 1.0e6;
const CONTRAST_STOPS: f32 = 1.5;
const ENDPOINT_SPAN: f64 = 0.2;
const TONE_RADIUS: f64 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DevelopFilter {
    pub temperature: f64,
    pub tint: f64,
    pub exposure: f64,
    pub contrast: f64,
    pub highlights: f64,
    pub shadows: f64,
    pub whites: f64,
    pub blacks: f64,
    pub texture: f64,
    pub clarity: f64,
    pub dehaze: f64,
    pub vibrance: f64,
    pub saturation: f64,
}

struct Stages {
    white_balance: Option<WhiteBalance>,
    exposure: Option<Exposure>,
    contrast: Option<f32>,
    tone: Option<ShadowsHighlights>,
    levels: Option<Levels>,
    vibrance: Option<Vibrance>,
}

#[derive(Clone)]
pub struct LinearFront {
    white_balance: Option<WhiteBalance>,
    exposure: Option<Exposure>,
}

impl LinearFront {
    pub fn identity(&self) -> bool {
        self.white_balance.is_none() && self.exposure.is_none()
    }

    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        if self.identity() {
            return rgb;
        }
        let mut v = rgb.map(f64::from);
        if let Some(op) = &self.white_balance {
            v = op.apply_linear(v);
        }
        if let Some(op) = &self.exposure {
            v = op.apply_linear(v);
        }
        v.map(|x| x as f32)
    }
}

impl Stages {
    fn front(&self, rgb: [f32; 3]) -> [f32; 3] {
        let mut rgb = rgb;
        if let Some(op) = &self.white_balance {
            rgb = op.apply(rgb);
        }
        if let Some(op) = &self.exposure {
            rgb = op.apply(rgb);
        }
        if let Some(power) = self.contrast {
            rgb = brightness_contrast_modern(rgb, 1.0, power, 1.0);
        }
        rgb
    }

    fn back(&self, rgb: [f32; 3], guide: f32, extended: bool) -> [f32; 3] {
        let mut rgb = rgb;
        if let Some(op) = &self.tone {
            rgb = if extended {
                op.apply_float(rgb, guide)
            } else {
                op.apply(rgb, guide)
            };
        }
        if let Some(op) = &self.levels {
            rgb = if extended {
                op.apply_float(rgb)
            } else {
                op.apply(rgb)
            };
        }
        rgb
    }

    fn finish(&self, rgb: [f32; 3]) -> [f32; 3] {
        match &self.vibrance {
            Some(op) => op.apply(rgb),
            None => rgb,
        }
    }
}

impl DevelopFilter {
    pub fn identity(&self) -> bool {
        self.controls().iter().all(|v| *v == 0.0)
    }

    fn controls(&self) -> [f64; 13] {
        [
            self.temperature,
            self.tint,
            self.exposure,
            self.contrast,
            self.highlights,
            self.shadows,
            self.whites,
            self.blacks,
            self.texture,
            self.clarity,
            self.dehaze,
            self.vibrance,
            self.saturation,
        ]
    }

    fn presence(&self) -> Presence {
        Presence {
            texture: self.texture,
            clarity: self.clarity,
            dehaze: self.dehaze,
        }
    }

    fn reads_guide(&self) -> bool {
        self.highlights != 0.0 || self.shadows != 0.0
    }

    fn finishes(&self) -> bool {
        self.vibrance != 0.0 || self.saturation != 0.0
    }

    pub fn tone_radius(dimensions: (u32, u32)) -> f32 {
        let unit = f64::from(dimensions.0.max(dimensions.1)) / REFERENCE_SIDE;
        (TONE_RADIUS * unit).clamp(1.0, 1000.0) as f32
    }

    fn kelvin(t: f64) -> f64 {
        if t == 0.0 {
            NEUTRAL_KELVIN
        } else {
            MIRED / (MIRED / NEUTRAL_KELVIN - t)
        }
    }

    fn white_balance(&self) -> Result<Option<WhiteBalance>, String> {
        if self.temperature == 0.0 && self.tint == 0.0 {
            return Ok(None);
        }
        Ok(Some(WhiteBalance::new(
            Self::kelvin(self.temperature) as f32,
            self.tint as f32,
        )))
    }

    fn exposure_stage(&self) -> Option<Exposure> {
        (self.exposure != 0.0).then(|| Exposure::gain_only(self.exposure as f32))
    }

    pub fn split_float(&self) -> (DevelopFilter, DevelopFilter, DevelopFilter) {
        let zero = DevelopFilter {
            temperature: 0.0,
            tint: 0.0,
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            texture: 0.0,
            clarity: 0.0,
            dehaze: 0.0,
            vibrance: 0.0,
            saturation: 0.0,
        };
        let linear = DevelopFilter {
            temperature: self.temperature,
            tint: self.tint,
            exposure: self.exposure,
            ..zero
        };
        let display = DevelopFilter {
            temperature: 0.0,
            tint: 0.0,
            exposure: 0.0,
            vibrance: 0.0,
            saturation: 0.0,
            ..*self
        };
        let finish = DevelopFilter {
            vibrance: self.vibrance,
            saturation: self.saturation,
            ..zero
        };
        (linear, display, finish)
    }

    pub fn finish_op(&self) -> Result<Option<Vibrance>, String> {
        if !self.finishes() {
            return Ok(None);
        }
        Ok(Some(Vibrance::new(
            (self.vibrance / 100.0) as f32,
            (self.saturation / 100.0) as f32,
        )))
    }

    pub fn linear_front(&self) -> Result<LinearFront, String> {
        Ok(LinearFront {
            white_balance: self.white_balance()?,
            exposure: self.exposure_stage(),
        })
    }

    fn stages(&self, dimensions: (u32, u32)) -> Result<Stages, String> {
        let refused = |stage: &str| format!("develop_filter could not build its {stage} stage");
        let white_balance = self.white_balance()?;
        let exposure = self.exposure_stage();
        let contrast =
            (self.contrast != 0.0).then(|| (CONTRAST_STOPS * self.contrast as f32 / 100.0).exp2());
        // The negative side stops at half (module doc), inside `sliders`.
        let tone = self
            .reads_guide()
            .then(|| sliders(self.shadows, self.highlights, Self::tone_radius(dimensions)));
        let levels = if self.whites != 0.0 || self.blacks != 0.0 {
            // `black`, `white`, gamma, `output_black`, `output_white`.
            let mut ends = [0.0, 1.0, 1.0, 0.0, 1.0];
            let identity = LevelsStage::from_params(ends).expect("the identity");
            let (white, black) = (self.whites / 100.0, self.blacks / 100.0);
            if white >= 0.0 {
                ends[1] = 1.0 - ENDPOINT_SPAN * white;
            } else {
                ends[4] = 1.0 + ENDPOINT_SPAN * white;
            }
            if black <= 0.0 {
                ends[0] = -ENDPOINT_SPAN * black;
            } else {
                ends[3] = ENDPOINT_SPAN * black;
            }
            let master =
                LevelsStage::from_params(ends).ok_or_else(|| refused("whites and blacks"))?;
            let mut levels = Levels::from_stages([identity; 3], master);
            levels.use_precision();
            Some(levels)
        } else {
            None
        };
        let vibrance = self.finish_op()?;
        Ok(Stages {
            white_balance,
            exposure,
            contrast,
            tone,
            levels,
            vibrance,
        })
    }

    pub fn plane_in(
        &self,
        read: impl Fn(usize) -> [f32; 4],
        dimensions: (u32, u32),
        range: &SampleRange,
        job: JobContext<'_>,
    ) -> Result<Vec<[f32; 4]>, String> {
        let extended = matches!(range, SampleRange::Extended { .. });
        if extended {
            if self.temperature != 0.0 || self.tint != 0.0 || self.exposure != 0.0 {
                return Err(
                    "develop_filter white balance and exposure run on linear light, before the display encoding"
                        .into(),
                );
            }
            if self.finishes() {
                return Err(
                    "develop_filter vibrance and saturation run on linear light, after the display decode"
                        .into(),
                );
            }
        }
        let stages = self.stages(dimensions)?;
        let n = dimensions.0 as usize * dimensions.1 as usize;
        let presence = self.presence();
        let finish_after = !presence.identity() && self.finishes();
        let count = 1
            + usize::from(stages.tone.is_some())
            + usize::from(!presence.identity())
            + usize::from(finish_after);
        let mut stage = 0_usize;
        let mut share = || {
            let range = job.range(
                stage as f64 / count as f64,
                (stage + 1) as f64 / count as f64,
            );
            stage += 1;
            range
        };
        let front = |i: usize| {
            let p = read(i);
            let rgb = stages.front([p[0], p[1], p[2]]);
            [rgb[0], rgb[1], rgb[2], p[3]]
        };
        let guide: Option<GuidePlane> = match &stages.tone {
            Some(_) => Some(precision_plane(
                dimensions.0,
                dimensions.1,
                Self::tone_radius(dimensions),
                &front,
                share(),
            )?),
            None => None,
        };
        let toned_job = share();
        let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
        let mut toned: Vec<[f32; 4]> = reserved_vec(n)?;
        for row in 0..h {
            for i in row * w..(row + 1) * w {
                toned_job.every(i)?;
                let p = read(i);
                if p[3] <= 0.0 {
                    toned.push(p);
                    continue;
                }
                let f = front(i);
                let at = guide
                    .as_ref()
                    .map_or(0.0, |g| g.at((i - row * w) as u32, row as u32));
                let mut rgb = stages.back([f[0], f[1], f[2]], at, extended);
                if presence.identity() {
                    rgb = stages.finish(rgb);
                }
                toned.push([rgb[0], rgb[1], rgb[2], p[3]]);
            }
            toned_job.report((row + 1) as f64 / h as f64, 6)?;
        }
        drop(guide);
        if presence.identity() {
            return Ok(toned);
        }
        let mut out = presence.plane_in(|i| toned[i], dimensions, range, share())?;
        drop(toned);
        if !finish_after {
            return Ok(out);
        }
        let finish_job = share();
        for (row, pixels) in out.chunks_mut(w).enumerate() {
            for (x, p) in pixels.iter_mut().enumerate() {
                finish_job.every(row * w + x)?;
                if p[3] <= 0.0 {
                    continue;
                }
                let rgb = stages.finish([p[0], p[1], p[2]]);
                *p = [rgb[0], rgb[1], rgb[2], p[3]];
            }
            finish_job.report((row + 1) as f64 / h as f64, 6)?;
        }
        Ok(out)
    }
}

/// `adjust_tone`'s, on its own numbers.
fn sliders(shadows: f64, highlights: f64, radius: f32) -> ShadowsHighlights {
    let s = shadows / 100.0;
    let h = -highlights / 100.0;
    let shadow = if s < 0.0 { s / 2.0 } else { s };
    let highlight = if h < 0.0 { h / 2.0 } else { h };
    ShadowsHighlights::new([shadow as f32, 0.5, highlight as f32, 0.5, radius, 0.0, 0.0])
}
