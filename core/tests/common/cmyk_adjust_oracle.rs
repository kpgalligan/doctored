//! The Rust kernel `blood/cmyk_adjust.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::adjust_curve_maps_oracle::{read_map_table, STAGE_NODES};
use crate::adjust_curves_oracle::Spline;
use crate::adjust_hue_saturation_oracle as hue;
use crate::adjust_levels_oracle::LevelsStage;

/// A parsed Hue/Saturation, and whether it colorizes.
pub struct HueSaturation {
    pub kernel: hue::HueSaturation,
    pub colorizes: bool,
}

impl HueSaturation {
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        self.kernel.apply(rgb)
    }

    pub fn is_identity(&self) -> bool {
        self.kernel.is_identity()
    }
}

/// An op of the first three, parsed.
pub enum CmykAdjustment {
    Levels {
        master: LevelsStage,
        inks: [LevelsStage; 4],
    },
    Curves {
        master: Option<Spline>,
        inks: [Option<Spline>; 4],
    },
    CurveMaps {
        maps: Box<[[u8; 256]; 5]>,
        stages: Box<[[u16; STAGE_NODES + 1]; 4]>,
    },
    HueSaturation(HueSaturation),
}

pub fn hue_saturation_on_ink(kernel: &HueSaturation, ink: [f32; 4]) -> [f32; 4] {
    let [c, m, y, k] = ink;
    if !kernel.colorizes {
        let out = kernel.apply([1.0 - c, 1.0 - m, 1.0 - y]);
        return [1.0 - out[0], 1.0 - out[1], 1.0 - out[2], k];
    }
    let paper = 1.0 - k;
    let out = kernel.apply([(1.0 - c) * paper, (1.0 - m) * paper, (1.0 - y) * paper]);
    let k_out = (1.0 - out[0].max(out[1]).max(out[2])).clamp(0.0, 1.0);
    let room = 1.0 - k_out;
    let plate = |v: f32| {
        if room <= 0.0 {
            0.0
        } else {
            ((1.0 - v - k_out) / room).clamp(0.0, 1.0)
        }
    };
    [plate(out[0]), plate(out[1]), plate(out[2]), k_out]
}

pub fn straight(spline: &Spline) -> bool {
    spline.points.first() == Some(&(0.0, 0.0))
        && spline.points.last() == Some(&(255.0, 255.0))
        && spline.points.iter().all(|p| p.0 == p.1)
}

impl CmykAdjustment {
    pub fn apply(&self, ink: [f32; 4], depth_bits: u32) -> [f32; 4] {
        match self {
            Self::HueSaturation(kernel) => hue_saturation_on_ink(kernel, ink),
            Self::CurveMaps { maps, stages } => std::array::from_fn(|p| {
                if depth_bits <= 8 {
                    let index = (ink[p].clamp(0.0, 1.0) * 255.0).round() as usize;
                    f32::from(maps[0][usize::from(maps[1 + p][index])]) / 255.0
                } else {
                    read_map_table(&stages[p], ink[p])
                }
            }),
            Self::Levels { master, inks } => {
                let master = (!master.is_identity()).then_some(master);
                std::array::from_fn(|c| {
                    let mut l = 1.0 - ink[c];
                    if !inks[c].is_identity() {
                        l = inks[c].apply(l);
                    }
                    if let Some(stage) = master {
                        l = stage.apply(l);
                    }
                    1.0 - l
                })
            }
            Self::Curves { master, inks } => std::array::from_fn(|c| {
                let mut x = f64::from(ink[c]) * 255.0;
                if let Some(spline) = &inks[c] {
                    x = spline.value(x);
                }
                if let Some(spline) = master {
                    x = spline.value(x);
                }
                (x / 255.0) as f32
            }),
        }
    }

    pub fn is_identity(&self) -> bool {
        match self {
            Self::Levels { master, inks } => {
                master.is_identity() && inks.iter().all(LevelsStage::is_identity)
            }
            Self::Curves { master, inks } => std::iter::once(master)
                .chain(inks.iter())
                .all(|curve| curve.as_ref().is_none_or(straight)),
            Self::CurveMaps { maps, .. } => maps
                .iter()
                .all(|map| map.iter().enumerate().all(|(i, &v)| usize::from(v) == i)),
            Self::HueSaturation(kernel) => kernel.is_identity(),
        }
    }
}
