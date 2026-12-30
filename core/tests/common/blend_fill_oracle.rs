//! The Rust kernel `blood/blend_fill.blood` replaced, kept as its oracle: the core's own code as it
//! stood.

use doctored_core::blood::probe::blend::BlendMode;

use crate::blend_oracle::{
    b_addition, b_color_burn, b_color_dodge, b_linear_burn, b_linear_light, b_linear_light8,
    b_vivid_light, b_vivid_light8, composite_blended, composite_blended_split,
};

/// One pixel pass's special Fill (module doc).
#[derive(Clone, Copy)]
pub struct FillBlend {
    /// `B(cb, n + fill · (cs − n))`: `(cb, cs, fill)`. RGB's five run per
    /// channel; a Lab document's (`lab_blend::fill_in`) fold the triple.
    pub f: fn([f32; 3], [f32; 3], f32) -> [f32; 3],
    /// The layer's Fill, in (0, 1).
    pub fill: f32,
    /// Form Fb (`composite_blended_split`); false is the plain W3C step.
    pub split: bool,
}

fn color_burn(cb: [f32; 3], cs: [f32; 3], fill: f32) -> [f32; 3] {
    [0, 1, 2].map(|k| b_color_burn(cb[k], 1.0 + fill * (cs[k] - 1.0)))
}

fn linear_burn(cb: [f32; 3], cs: [f32; 3], fill: f32) -> [f32; 3] {
    [0, 1, 2].map(|k| b_linear_burn(cb[k], 1.0 + fill * (cs[k] - 1.0)))
}

fn color_dodge(cb: [f32; 3], cs: [f32; 3], fill: f32) -> [f32; 3] {
    [0, 1, 2].map(|k| b_color_dodge(cb[k], fill * cs[k]))
}

fn linear_dodge(cb: [f32; 3], cs: [f32; 3], fill: f32) -> [f32; 3] {
    [0, 1, 2].map(|k| b_addition(cb[k], fill * cs[k]))
}

fn vivid_light(cb: [f32; 3], cs: [f32; 3], fill: f32) -> [f32; 3] {
    [0, 1, 2].map(|k| b_vivid_light(cb[k], 0.5 + fill * (cs[k] - 0.5)))
}

fn linear_light(cb: [f32; 3], cs: [f32; 3], fill: f32) -> [f32; 3] {
    [0, 1, 2].map(|k| b_linear_light(cb[k], 0.5 + fill * (cs[k] - 0.5)))
}

/// Code 128 as a straight component: the neutral of the 8-bit code kinds.
const NEUTRAL8: f32 = 128.0 / 255.0;

fn vivid_light8(cb: [f32; 3], cs: [f32; 3], fill: f32) -> [f32; 3] {
    [0, 1, 2].map(|k| b_vivid_light8(cb[k], NEUTRAL8 + fill * (cs[k] - NEUTRAL8)))
}

fn linear_light8(cb: [f32; 3], cs: [f32; 3], fill: f32) -> [f32; 3] {
    [0, 1, 2].map(|k| b_linear_light8(cb[k], NEUTRAL8 + fill * (cs[k] - NEUTRAL8)))
}

/// The special Fill of `mode` at `fill`: `Some` only for the six modes of
/// the module doc at a Fill below 1 in a scene that is not 32-bit float.
pub fn fill_blend(mode: BlendMode, fill: f32, float: bool) -> Option<FillBlend> {
    if float || fill.is_nan() || fill >= 1.0 {
        return None;
    }
    let f: fn([f32; 3], [f32; 3], f32) -> [f32; 3] = match mode {
        BlendMode::ColorBurn => color_burn,
        BlendMode::LinearBurn => linear_burn,
        BlendMode::ColorDodge => color_dodge,
        BlendMode::Addition => linear_dodge,
        BlendMode::VividLight => vivid_light,
        BlendMode::LinearLight => linear_light,
        _ => return None,
    };
    Some(FillBlend {
        f,
        fill,
        split: true,
    })
}

/// The byte pixel pass's special Fill: `encoded` (no linear-light transfer)
/// gives Vivid Light and Linear Light their code kinds on `128/255 + fill ·
/// (cs − 128/255)`; everything else, and `!encoded`, is
/// [`fill_blend`]`(mode, fill, false)`.
pub fn fill_blend_byte(mode: BlendMode, fill: f32, encoded: bool) -> Option<FillBlend> {
    let special = fill_blend(mode, fill, false)?;
    if !encoded {
        return Some(special);
    }
    let f: fn([f32; 3], [f32; 3], f32) -> [f32; 3] = match mode {
        BlendMode::VividLight => vivid_light8,
        BlendMode::LinearLight => linear_light8,
        _ => return Some(special),
    };
    Some(FillBlend { f, ..special })
}

impl FillBlend {
    /// `B(cb, n + fill · (cs − n))`.
    pub fn blend(&self, cb: [f32; 3], cs: [f32; 3]) -> [f32; 3] {
        (self.f)(cb, cs, self.fill)
    }

    /// One source pixel `cs` at `sa` (alpha × coverage × weight × opacity,
    /// WITHOUT the Fill) onto the straight pixel `dst` (`[r, g, b, a]`).
    pub fn composite(&self, dst: &mut [f32], cs: &[f32; 3], sa: f32) {
        let blended = self.blend([dst[0], dst[1], dst[2]], *cs);
        if self.split {
            composite_blended_split(dst, cs, &blended, sa * self.fill, sa);
        } else {
            composite_blended(dst, cs, &blended, sa);
        }
    }
}
