//! The Rust kernel `blood/style_inside_layer.blood` replaced, kept as its oracle: the core's own code as it stood, its shape and its ink as plain numbers.

use crate::blend_oracle::{composite_source_into, BlendKind};
use doctored_core::blood::probe::blend::BlendMode;

const SHADOW_INSIDE_LAYER: bool = true;

pub fn inside_layer_applies(mode: BlendMode, adjusted: bool) -> bool {
    SHADOW_INSIDE_LAYER && mode != BlendMode::Dissolve && !adjusted
}

pub fn inside_layer_weights(s: u8, cov: u8, scale: f32) -> Option<(f32, f32)> {
    if s == 0 || s == 255 || cov == 0 {
        return None;
    }
    let s = f32::from(s);
    Some((s / 255.0, (f32::from(cov) / s).min(1.0) * scale))
}

pub fn open_inside<const N: usize>(t0: [f32; N], now: [f32; N], a: f32, clamp: bool) -> [f32; N] {
    let k = N - 1;
    let alpha = t0[k] + (now[k] - t0[k]) / a;
    if alpha <= 0.0 {
        return [0.0; N];
    }
    let mut out = [0.0f32; N];
    for c in 0..k {
        let b = t0[c] * t0[k];
        let v = (b + (now[c] * now[k] - b) / a) / alpha;
        out[c] = if clamp { v.clamp(0.0, 1.0) } else { v };
    }
    out[k] = alpha.min(1.0);
    out
}

pub fn land_inside<const N: usize>(
    now: [f32; N],
    open: [f32; N],
    shadowed: [f32; N],
    a: f32,
    clamp: bool,
) -> [f32; N] {
    let k = N - 1;
    let alpha = now[k] + a * (shadowed[k] - open[k]);
    if alpha <= 0.0 {
        return [0.0; N];
    }
    let mut out = [0.0f32; N];
    for c in 0..k {
        let v = (now[c] * now[k] + a * (shadowed[c] * shadowed[k] - open[c] * open[k])) / alpha;
        out[c] = if clamp { v.clamp(0.0, 1.0) } else { v };
    }
    out[k] = alpha.min(1.0);
    out
}

/// The ring's branch of `composite_inside_layer_sample`.
#[allow(clippy::too_many_arguments)]
pub fn shadow_inside(
    target: &mut [[f32; 4]],
    ti: usize,
    t0: [f32; 4],
    (a, sa): (f32, f32),
    cs: [f32; 3],
    kind: BlendKind,
    clamp: bool,
    canvas_xy: (i64, i64),
) {
    let now = target[ti];
    let open = open_inside(t0, now, a, clamp);
    let mut shadowed = [open];
    composite_source_into(&mut shadowed, 0, cs, sa, kind, canvas_xy);
    target[ti] = land_inside(now, open, shadowed[0], a, clamp);
}
