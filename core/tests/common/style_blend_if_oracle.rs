//! The Rust kernel `blood/style_blend_if.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::blend_oracle::lum;
use doctored_core::style::{BlendIf, BlendIfChannel, BlendIfRange, FULL_RAMP};

pub fn source_weight(blend_if: &BlendIf, source: [f32; 3], backdrop: [f32; 4]) -> f32 {
    product(blend_if, |range| {
        let this = ramp_weight(
            channel_value(range.channel, source, 255.0),
            range.this_layer,
        );
        let under = ramp_weight(
            channel_value(
                range.channel,
                [backdrop[0], backdrop[1], backdrop[2]],
                255.0,
            ),
            range.underlying,
        );
        this * under
    })
}

pub fn product(blend_if: &BlendIf, weight: impl Fn(BlendIfRange) -> f32) -> f32 {
    let mut out = weight(blend_if.primary());
    for range in blend_if.extra.iter().flatten() {
        out *= weight(*range);
    }
    out
}

pub fn source_weight_16(blend_if: &BlendIf, source: [f32; 3], backdrop: [f32; 3]) -> f32 {
    let knees = |ramp: [u8; 4]| ramp.map(|k| f32::from(k) * 257.0);
    product(blend_if, |range| {
        let this = ramp_weight_at(
            channel_value(range.channel, source, 65535.0),
            knees(range.this_layer),
        );
        let under = ramp_weight_at(
            channel_value(range.channel, backdrop, 65535.0),
            knees(range.underlying),
        );
        this * under
    })
}

pub fn source_weight_float(blend_if: &BlendIf, source: [f32; 3], backdrop: [f32; 3]) -> f32 {
    product(blend_if, |range| {
        float_side(range.channel, source, range.this_layer)
            * float_side(range.channel, backdrop, range.underlying)
    })
}

pub const FLOAT_KNEE_EXTENSION: f32 = 65535.0 / 32768.0;

pub fn float_side(channel: BlendIfChannel, rgb: [f32; 3], ramp: [u8; 4]) -> f32 {
    if ramp == FULL_RAMP {
        return 1.0;
    }
    let [lo0, lo1, hi0, hi1] = ramp.map(|k| f32::from(k) * 257.0);
    ramp_weight_at(
        channel_unit(channel, rgb) * 65535.0,
        [
            lo0 - FLOAT_KNEE_EXTENSION,
            lo1,
            hi0,
            hi1 + FLOAT_KNEE_EXTENSION,
        ],
    )
}

pub fn ramp_weight(v: f32, ramp: [u8; 4]) -> f32 {
    ramp_weight_at(v, ramp.map(f32::from))
}

pub fn ramp_weight_at(v: f32, knees: [f32; 4]) -> f32 {
    let [lo0, lo1, hi0, hi1] = knees;
    if v < lo0 {
        0.0
    } else if v < lo1 {
        // Reached only with lo0 <= v < lo1, so lo1 - lo0 > 0.
        (v - lo0) / (lo1 - lo0)
    } else if v <= hi0 {
        1.0
    } else if v <= hi1 {
        // Reached only with hi0 < v <= hi1, so hi1 - hi0 > 0.
        (hi1 - v) / (hi1 - hi0)
    } else {
        0.0
    }
}

pub fn channel_value(channel: BlendIfChannel, rgb: [f32; 3], scale: f32) -> f32 {
    (channel_unit(channel, rgb) * scale)
        .round()
        .clamp(0.0, scale)
}

pub fn channel_unit(channel: BlendIfChannel, rgb: [f32; 3]) -> f32 {
    match channel {
        BlendIfChannel::Gray
        | BlendIfChannel::Cyan
        | BlendIfChannel::Magenta
        | BlendIfChannel::Yellow
        | BlendIfChannel::Black => lum(rgb),
        BlendIfChannel::Red => rgb[0],
        BlendIfChannel::Green => rgb[1],
        BlendIfChannel::Blue => rgb[2],
    }
}

pub fn source_weight_ink(
    blend_if: &BlendIf,
    source: [f32; 4],
    backdrop: [f32; 4],
    code_max: f32,
) -> f32 {
    let scale = code_max / 255.0;
    product(blend_if, |range| {
        let shift = ink_knee_shift(range.channel);
        let knees = |ramp: [u8; 4]| [0, 1, 2, 3].map(|i| (f32::from(ramp[i]) + shift[i]) * scale);
        ramp_weight_at(
            ink_channel_value(range.channel, source, code_max),
            knees(range.this_layer),
        ) * ramp_weight_at(
            ink_channel_value(range.channel, backdrop, code_max),
            knees(range.underlying),
        )
    })
}

pub fn ink_knee_shift(channel: BlendIfChannel) -> [f32; 4] {
    match channel {
        BlendIfChannel::Yellow => [-0.5, -0.5, 0.5, 0.5],
        BlendIfChannel::Gray
        | BlendIfChannel::Cyan
        | BlendIfChannel::Magenta
        | BlendIfChannel::Black
        | BlendIfChannel::Red
        | BlendIfChannel::Green
        | BlendIfChannel::Blue => [-1.0, 0.0, 0.0, 1.0],
    }
}

pub fn ink_channel_value(channel: BlendIfChannel, ink: [f32; 4], code_max: f32) -> f32 {
    let code = |v: f32| (v.clamp(0.0, 1.0) * code_max).round();
    let plate = match channel {
        BlendIfChannel::Cyan => Some(0),
        BlendIfChannel::Magenta => Some(1),
        BlendIfChannel::Yellow => Some(2),
        BlendIfChannel::Black => Some(3),
        BlendIfChannel::Gray
        | BlendIfChannel::Red
        | BlendIfChannel::Green
        | BlendIfChannel::Blue => None,
    };
    match plate {
        Some(p) => code_max - code(ink[p]),
        None => {
            let q = ink.map(|v| code(v) / code_max);
            let paper = 1.0 - q[3];
            channel_value(
                channel,
                [
                    (1.0 - q[0]) * paper,
                    (1.0 - q[1]) * paper,
                    (1.0 - q[2]) * paper,
                ],
                code_max,
            )
        }
    }
}
