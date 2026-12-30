//! The Rust kernel `blood/layer_detail.blood` replaced, kept as its oracle: the core's own code as it stood.

use doctored_core::blood::probe::blend::BlendMode;

use crate::blend_oracle::BlendKind;
use crate::plane_scale_offset_oracle::PlaneBlend;
use crate::sampling_linear_oracle::LinearCodes;

pub fn float_subtract() -> Option<fn(f32, f32) -> f32> {
    match crate::blend_float_oracle::blend_kind_at(BlendMode::Subtract, true) {
        BlendKind::Separable(subtract) => Some(subtract),
        _ => None,
    }
}

pub fn difference(subtract: fn(f32, f32) -> f32, t: [f32; 4], s: [f32; 4]) -> [f32; 4] {
    [
        subtract(t[0], s[0]),
        subtract(t[1], s[1]),
        subtract(t[2], s[2]),
        t[3],
    ]
}

pub fn decoded_blend() -> Result<PlaneBlend, &'static str> {
    PlaneBlend::new(BlendMode::Subtract, 2.0, 0.5)
}

pub fn decoded<C: LinearCodes<u16> + ?Sized>(
    blend: PlaneBlend,
    codes: &C,
    t: [u16; 4],
    s: [u16; 4],
) -> [u16; 4] {
    let detail = blend.triple(
        codes.linear([t[0], t[1], t[2]]),
        codes.linear([s[0], s[1], s[2]]),
        1.0,
        (0, 0),
    );
    let out = codes.codes(detail);
    [out[0], out[1], out[2], t[3]]
}
