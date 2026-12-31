//! The Rust kernel `blood/style_fx_color_overlay.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::style_shape_oracle::{slot_color, Contribution, Placement, RenderContext, Shape};
use doctored_core::style::{ColorOverlay, EffectKind};

pub fn render(
    fx: &ColorOverlay,
    shape: &Shape,
    _ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<Vec<Contribution>, String> {
    if fx.opacity.is_nan() || fx.opacity <= 0.0 {
        return Ok(Vec::new());
    }
    job.check()?;
    if shape.coverage.iter().all(|&c| c == 0) {
        return Ok(Vec::new());
    }
    job.check()?;
    Ok(vec![Contribution::solid(
        EffectKind::ColorOverlay,
        shape.coverage.clone(),
        slot_color(fx.color, fx.linear),
        fx.blend,
        fx.opacity,
        Placement::Interior,
    )])
}
