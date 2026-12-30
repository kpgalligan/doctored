//! The Rust kernel `blood/fade.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::blend_oracle::{composite_source_into, gate_source_into, BlendKind};

/// How the mode turns `after` into the faded target: Normal replaces, every
/// other mode composites through its kind.
#[derive(Clone, Copy)]
pub enum FadeBlend {
    Replace,
    Mode(BlendKind),
}

/// One faded pixel, straight RGBA in unit range (colour may exceed it at
/// float). `weight` and `opacity` are in [0, 1]; `canvas_xy` keeps
/// Dissolve's dither canvas-absolute. The module doc states the rule.
pub fn fade_pixel(
    before: [f32; 4],
    after: [f32; 4],
    blend: &FadeBlend,
    weight: f32,
    opacity: f32,
    frozen_alpha: bool,
    canvas_xy: (i64, i64),
) -> [f32; 4] {
    if before[3] <= 0.0 && after[3] <= 0.0 {
        return after;
    }
    // An unchanged pixel the step did not touch stays bit for bit: the lerp
    // of a value with itself can round one ulp away at f32.
    if weight <= 0.0 && before == after {
        return after;
    }
    let target = match blend {
        FadeBlend::Replace => after,
        // A transparent source composites to the backdrop unchanged.
        FadeBlend::Mode(_) if after[3] <= 0.0 => before,
        FadeBlend::Mode(kind) => {
            let mut acc = [before];
            composite_source_into(
                &mut acc,
                0,
                [after[0], after[1], after[2]],
                after[3],
                *kind,
                canvas_xy,
            );
            acc[0]
        }
    };
    let mut weighted = after;
    gate_source_into(&mut weighted, target, weight);
    let mut out = before;
    gate_source_into(&mut out, weighted, opacity);
    if frozen_alpha {
        out[3] = after[3];
    }
    out
}
