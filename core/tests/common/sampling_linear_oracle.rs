//! The Rust kernel `blood/sampling_linear.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::sampling_oracle::{accumulate_extended, straight_extended, ColorRange, Unorm};

pub trait LinearCodes<T: Unorm> {
    fn linear(&self, codes: [T; 3]) -> [f32; 3];
    fn codes(&self, linear: [f32; 3]) -> [T; 3];
}

const UNIT: ColorRange = ColorRange {
    min: [0.0; 3],
    max: [1.0; 3],
};

fn linear_sample<T: Unorm>(px: [T; 4], codes: &(impl LinearCodes<T> + ?Sized)) -> [f32; 4] {
    let rgb = codes.linear([px[0], px[1], px[2]]);
    [rgb[0], rgb[1], rgb[2], px[3].raw() / T::MAX]
}

pub fn accumulate_linear<T: Unorm>(
    acc: &mut [f32; 4],
    px: [T; 4],
    weight: f32,
    codes: &(impl LinearCodes<T> + ?Sized),
) {
    accumulate_extended(acc, &linear_sample(px, codes), weight);
}

pub fn straight_linear<T: Unorm>(acc: [f32; 4], codes: &(impl LinearCodes<T> + ?Sized)) -> [T; 4] {
    let straight = straight_extended(acc, &UNIT);
    let alpha = T::quantize(straight[3] * T::MAX);
    if alpha == T::default() {
        return [T::default(); 4];
    }
    let rgb = codes.codes([straight[0], straight[1], straight[2]]);
    [rgb[0], rgb[1], rgb[2], alpha]
}
