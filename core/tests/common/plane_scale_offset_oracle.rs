//! The Rust kernel `blood/plane_scale_offset.blood` replaced, kept as its oracle: the core's own code as it stood, with `doc_plane`'s `blend_triple`.

use doctored_core::blood::probe::blend::BlendMode;

use crate::blend_oracle::{blend_kind, composite_blended, composite_source_into, BlendKind};

const SCALE_RANGE: std::ops::RangeInclusive<f32> = 1.0..=2.0;
const OFFSET_RANGE: std::ops::RangeInclusive<f32> = -1.0..=1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaledArithmetic {
    subtract: bool,
    scale: f32,
    offset: f32,
}

impl ScaledArithmetic {
    fn component(self, b: f32, s: f32) -> f32 {
        let sum = if self.subtract { b - s } else { b + s };
        (sum / self.scale + self.offset).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy)]
pub enum PlaneBlend {
    Table(BlendKind),
    Scaled(ScaledArithmetic),
}

impl PlaneBlend {
    pub fn new(mode: BlendMode, scale: f32, offset: f32) -> Result<Self, &'static str> {
        if !scale.is_finite() || !SCALE_RANGE.contains(&scale) {
            return Err("plane blend scale must be finite in [1,2]");
        }
        if !offset.is_finite() || !OFFSET_RANGE.contains(&offset) {
            return Err("plane blend offset must be finite in [-1,1]");
        }
        if scale == 1.0 && offset == 0.0 {
            return Ok(Self::Table(blend_kind(mode)));
        }
        let subtract = match mode {
            BlendMode::Addition => false,
            BlendMode::Subtract => true,
            _ => return Err("plane blend scale and offset apply to Add and Subtract only"),
        };
        Ok(Self::Scaled(ScaledArithmetic {
            subtract,
            scale,
            offset,
        }))
    }

    pub fn triple(self, b: [f32; 3], s: [f32; 3], opacity: f32, xy: (i64, i64)) -> [f32; 3] {
        match self {
            Self::Table(kind) => blend_triple(b, s, opacity, kind, xy),
            Self::Scaled(arithmetic) => {
                let blended: [f32; 3] = std::array::from_fn(|c| arithmetic.component(b[c], s[c]));
                let mut acc = [b[0], b[1], b[2], 1.0];
                composite_blended(&mut acc, &s, &blended, opacity);
                [acc[0], acc[1], acc[2]]
            }
        }
    }
}

pub fn blend_triple(
    b: [f32; 3],
    s: [f32; 3],
    opacity: f32,
    kind: BlendKind,
    xy: (i64, i64),
) -> [f32; 3] {
    let mut acc = [[b[0], b[1], b[2], 1.0]];
    composite_source_into(&mut acc, 0, s, opacity, kind, xy);
    [acc[0][0], acc[0][1], acc[0][2]]
}
