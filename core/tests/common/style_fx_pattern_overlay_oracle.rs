//! The Rust kernel `blood/style_fx_pattern_overlay.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::style_shape_oracle::{
    Contribution, Part, PatternSampler, Placement, PlaneColor, RenderContext, Shape,
};
use doctored_core::style::{EffectKind, PatternOverlay};

pub fn render(
    fx: &PatternOverlay,
    shape: &Shape,
    ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<Vec<Contribution>, String> {
    if fx.opacity.is_nan() || fx.opacity <= 0.0 {
        return Ok(Vec::new());
    }
    job.check()?;
    if shape.coverage.iter().all(|&c| c == 0) {
        return Ok(Vec::new());
    }
    let sampler = ctx.painted_sampler(&fx.fill);
    job.check()?;
    let mut coverage = shape.coverage.clone();
    apply_tile_alpha(&sampler, &mut coverage, shape, shape.layer_rect(), job)?;
    Ok(vec![Contribution {
        kind: EffectKind::PatternOverlay,
        part: Part::Main,
        coverage,
        color: PlaneColor::Pattern(sampler),
        blend: fx.blend,
        opacity: fx.opacity,
        placement: Placement::Interior,
        shift: (0, 0),
        knocked_out_by_shape: false,
        instance: 0,
    }])
}

pub fn apply_tile_alpha(
    sampler: &PatternSampler,
    coverage: &mut [u8],
    shape: &Shape,
    rect: (u32, u32, u32, u32),
    job: JobContext<'_>,
) -> Result<(), String> {
    let (x0, y0, x1, y1) = rect;
    for y in y0..y1 {
        job.check()?;
        for x in x0..x1 {
            let i = shape.idx(x, y);
            let cov = coverage[i];
            if cov == 0 {
                continue;
            }
            let lx = i64::from(x) + shape.origin.0;
            let ly = i64::from(y) + shape.origin.1;
            let a = sampler.at(lx, ly)[3];
            coverage[i] = (f32::from(cov) * a).round() as u8;
        }
    }
    Ok(())
}
