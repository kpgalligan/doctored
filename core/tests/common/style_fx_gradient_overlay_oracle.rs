//! The Rust kernel `blood/style_fx_gradient_overlay.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::style_gradient_oracle::{gradient_box, gradient_color, GradientSampler};
use crate::style_shape_oracle::{Contribution, Part, Placement, PlaneColor, RenderContext, Shape};
use doctored_core::style::{EffectKind, GradientOverlay};

pub fn render(
    fx: &GradientOverlay,
    shape: &Shape,
    ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<Vec<Contribution>, String> {
    if fx.opacity.is_nan() || fx.opacity <= 0.0 || fx.gradient.stops.is_empty() {
        return Ok(Vec::new());
    }
    job.check()?;
    if shape.coverage.iter().all(|&c| c == 0) {
        return Ok(Vec::new());
    }
    let (bx, by, bw, bh) = gradient_box(&fx.gradient, &shape.placed(), &ctx.placed());
    let sampler = GradientSampler::new(&fx.gradient, bx, by, bw, bh);
    job.check()?;
    let mut coverage = vec![0u8; shape.coverage.len()];
    let (x0, y0, x1, y1) = shape.layer_rect();
    for y in y0..y1 {
        job.check()?;
        for x in x0..x1 {
            let i = shape.idx(x, y);
            let cov = shape.coverage[i];
            if cov == 0 {
                continue;
            }
            let lx = (i64::from(x) + shape.origin.0) as f32 + 0.5;
            let ly = (i64::from(y) + shape.origin.1) as f32 + 0.5;
            let (_, a) = gradient_color(&fx.gradient, sampler.t(lx, ly));
            let a = if a.is_finite() {
                a.clamp(0.0, 1.0)
            } else {
                0.0
            };
            coverage[i] = (f32::from(cov) * a).round() as u8;
        }
    }
    Ok(vec![Contribution {
        kind: EffectKind::GradientOverlay,
        part: Part::Main,
        coverage,
        color: PlaneColor::Gradient(sampler),
        blend: fx.blend,
        opacity: fx.opacity,
        placement: Placement::Interior,
        shift: (0, 0),
        knocked_out_by_shape: false,
        instance: 0,
    }])
}
