//! The Rust kernel `blood/cmyk_adjust_ink.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::adjust_hue_saturation_oracle::HueSaturation;
use crate::adjust_math_oracle::luma;
use crate::adjust_mix_oracle::SelectiveColor;
use crate::adjust_replace_color_oracle::falloff;
use crate::gradient_field_oracle::{midpoint_fraction, segment, smooth_color, ClassicBound};

pub fn ink_tone(ink: [f32; 4]) -> f32 {
    luma([1.0 - ink[0], 1.0 - ink[1], 1.0 - ink[2]]) * (1.0 - ink[3])
}

pub struct InkMixer {
    pub rows: [[f32; 5]; 4],
}

impl InkMixer {
    pub fn apply(&self, ink: [f32; 4]) -> [f32; 4] {
        self.rows.map(|r| {
            (r[0] * ink[0] + r[1] * ink[1] + r[2] * ink[2] + r[3] * ink[3] + r[4]).clamp(0.0, 1.0)
        })
    }

    pub fn is_identity(&self) -> bool {
        self.rows.iter().enumerate().all(|(o, r)| {
            r.iter()
                .enumerate()
                .all(|(j, v)| *v == if j == o { 1.0 } else { 0.0 })
        })
    }
}

pub struct InkSelective {
    pub kernel: SelectiveColor,
}

impl InkSelective {
    pub fn apply(&self, ink: [f32; 4]) -> [f32; 4] {
        let weights = self
            .kernel
            .weights([1.0 - ink[0], 1.0 - ink[1], 1.0 - ink[2]]);
        self.kernel.nudged(ink, weights)
    }
}

pub struct InkThreshold {
    pub level: f32,
}

impl InkThreshold {
    pub fn apply(&self, ink: [f32; 4]) -> [f32; 4] {
        if ink_tone(ink) >= self.level {
            [0.0; 4]
        } else {
            [0.0, 0.0, 0.0, 1.0]
        }
    }

    pub fn is_identity(&self) -> bool {
        false
    }
}

#[derive(Clone, Copy)]
pub struct InkStop {
    pub position: f32,
    pub ink: [f32; 4],
    pub opacity: f32,
    pub midpoint: f32,
    pub opacity_midpoint: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MapMethod {
    Classic,
}

pub struct InkGradientMap {
    pub stops: Vec<InkStop>,
    pub reverse: bool,
    pub smoothness: f32,
    pub method: Option<MapMethod>,
}

impl InkGradientMap {
    pub fn apply(&self, ink: [f32; 4]) -> [f32; 4] {
        let mut t = ink_tone(ink).clamp(0.0, 1.0);
        if self.reverse {
            t = 1.0 - t;
        }
        let Some((i, j, f)) = segment(self.stops.len(), t, |i| self.stops[i].position) else {
            return ink;
        };
        let (a, b) = (self.stops[i], self.stops[j]);
        let Some(MapMethod::Classic) = self.method else {
            let opacity = (a.opacity + (b.opacity - a.opacity) * f).clamp(0.0, 1.0);
            return std::array::from_fn(|p| {
                let mapped = a.ink[p] + (b.ink[p] - a.ink[p]) * f;
                ink[p] + (mapped - ink[p]) * opacity
            });
        };
        let fo = if i == j {
            f
        } else {
            midpoint_fraction(f, a.opacity_midpoint)
        };
        let opacity = (a.opacity + (b.opacity - a.opacity) * fo).clamp(0.0, 1.0);
        let stops = &self.stops;
        let mapped = smooth_color::<4>(
            stops.len(),
            t,
            self.smoothness,
            ClassicBound::Bracket,
            |s| stops[s].position,
            |s| stops[s].midpoint,
            |s| stops[s].ink,
        );
        std::array::from_fn(|p| ink[p] + (mapped[p] - ink[p]) * opacity)
    }

    pub fn is_identity(&self) -> bool {
        self.stops.iter().all(|s| s.opacity == 0.0)
    }
}

pub struct InkReplaceColor {
    pub inks: Vec<[f32; 4]>,
    pub fuzziness: f32,
    pub edit: HueSaturation,
}

impl InkReplaceColor {
    pub fn weight(&self, ink: [f32; 4]) -> f32 {
        let code = ink.map(|v| v * 255.0);
        let d = self
            .inks
            .iter()
            .map(|c| {
                (0..4)
                    .map(|p| (code[p] - c[p]) * (code[p] - c[p]))
                    .sum::<f32>()
                    .sqrt()
            })
            .fold(f32::INFINITY, f32::min);
        falloff(d, self.fuzziness)
    }

    pub fn apply(&self, ink: [f32; 4]) -> [f32; 4] {
        let w = self.weight(ink);
        if w <= 0.0 {
            return ink;
        }
        let rgb = self.edit.apply([1.0 - ink[0], 1.0 - ink[1], 1.0 - ink[2]]);
        let edited = [1.0 - rgb[0], 1.0 - rgb[1], 1.0 - rgb[2], ink[3]];
        if w >= 1.0 {
            return edited;
        }
        std::array::from_fn(|p| ink[p] + w * (edited[p] - ink[p]))
    }

    pub fn is_identity(&self) -> bool {
        self.edit.is_identity()
    }
}
