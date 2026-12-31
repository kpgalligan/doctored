//! The Rust kernel `blood/style_fx_stroke.blood` replaced, kept as its oracle: the core's own code as it stood.

use std::sync::Arc;

use crate::job_oracle::JobContext;
use crate::style_aa_band_oracle::has_partial;
use crate::style_fx_pattern_overlay_oracle::apply_tile_alpha;
use crate::style_gradient_oracle::{gradient_color, BurstField, GradientSampler};
use crate::style_plane_ops_oracle::inside_stroke_band;
use crate::style_shape_oracle::{
    burst_field, slot_color, Contribution, Part, PatternSampler, Placement, PlaneColor,
    RenderContext, Shape,
};
use crate::style_stroke_distance_oracle::{inside_corner_band, outside_corner_band};
use crate::style_stroke_fill_oracle::stroke_box;
use doctored_core::style::{EffectKind, Stroke, StrokeFill, StrokePosition};

pub fn render(
    fx: &Stroke,
    shape: &Shape,
    ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<Vec<Contribution>, String> {
    if fx.opacity.is_nan() || fx.opacity < 0.0 || !fx.size.is_finite() || fx.size <= 0.0 {
        return Ok(Vec::new());
    }
    // Whether a Below band would draw anything (module doc of `render`).
    let lit = fx.opacity > 0.0;
    // A Shape Burst fill's field, once per stroke (module doc).
    let burst = burst_field(fx, shape, job)?;
    // A Pattern fill's placed level, once per stroke (module doc), so Center's
    // two halves share one level and the plan charges it once.
    let pattern =
        (fx.fill_type == StrokeFill::Pattern).then(|| ctx.painted_sampler(&fx.pattern_fill));
    let mut out = Vec::with_capacity(2);
    match fx.position {
        StrokePosition::Outside if !lit => {}
        StrokePosition::Outside => {
            let band = outside_corner_band(&shape.coverage, shape.w, shape.h, fx.size, job)?;
            out.extend(contribution(
                fx,
                shape,
                ctx,
                band,
                Placement::Below,
                burst.clone(),
                pattern.clone(),
                job,
            )?);
        }
        StrokePosition::Inside => {
            let band = inner_band(fx.position, shape, fx.size, job)?;
            out.extend(contribution(
                fx,
                shape,
                ctx,
                band,
                Placement::Interior,
                burst.clone(),
                pattern.clone(),
                job,
            )?);
        }
        StrokePosition::Center => {
            // Half the width on each side of the contour (module doc).
            let half = fx.size / 2.0;
            if lit {
                let band = outside_corner_band(&shape.coverage, shape.w, shape.h, half, job)?;
                out.extend(contribution(
                    fx,
                    shape,
                    ctx,
                    band,
                    Placement::Below,
                    burst.clone(),
                    pattern.clone(),
                    job,
                )?);
            }
            let band = inner_band(fx.position, shape, half, job)?;
            out.extend(contribution(
                fx,
                shape,
                ctx,
                band,
                Placement::Interior,
                burst.clone(),
                pattern.clone(),
                job,
            )?);
        }
    }
    Ok(out)
}

fn inner_band(
    position: StrokePosition,
    shape: &Shape,
    n: f32,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    if position == StrokePosition::Center || has_partial(&shape.coverage) {
        return inside_corner_band(&shape.coverage, shape.w, shape.h, n, job);
    }
    inside_stroke_band(&shape.coverage, shape.w, shape.h, n, job)
}

#[allow(clippy::too_many_arguments)]
fn contribution(
    fx: &Stroke,
    shape: &Shape,
    ctx: &RenderContext,
    mut band: Vec<u8>,
    placement: Placement,
    burst: Option<Arc<BurstField>>,
    pattern: Option<PatternSampler>,
    job: JobContext<'_>,
) -> Result<Option<Contribution>, String> {
    job.check()?;
    if band.iter().all(|&v| v == 0) {
        return Ok(None);
    }
    let color = match fx.fill_type {
        StrokeFill::Color => slot_color(fx.color, fx.linear),
        StrokeFill::Gradient => {
            if fx.gradient.stops.is_empty() {
                // The parser requires two stops; a direct construction with
                // none has no colour to draw.
                return Ok(None);
            }
            gradient_fill(fx, shape, ctx, &mut band, burst, job)?
        }
        StrokeFill::Pattern => {
            let Some(sampler) = pattern else {
                return Ok(None);
            };
            // The band over the whole plane: an outside band reaches past the
            // layer rect (`apply_tile_alpha`'s rect holds every nonzero byte).
            apply_tile_alpha(&sampler, &mut band, shape, (0, 0, shape.w, shape.h), job)?;
            PlaneColor::Pattern(sampler)
        }
    };
    Ok(Some(Contribution {
        kind: EffectKind::Stroke,
        part: Part::Main,
        coverage: band,
        color,
        blend: fx.blend,
        opacity: fx.opacity,
        placement,
        shift: (0, 0),
        knocked_out_by_shape: false,
        instance: 0,
    }))
}

fn gradient_fill(
    fx: &Stroke,
    shape: &Shape,
    ctx: &RenderContext,
    band: &mut [u8],
    burst: Option<Arc<BurstField>>,
    job: JobContext<'_>,
) -> Result<PlaneColor, String> {
    let fill = &fx.gradient;
    let (bx, by, bw, bh) = stroke_box(fill, (fx.position, fx.size), &shape.placed(), &ctx.placed());
    let mut sampler = GradientSampler::new(fill, bx, by, bw, bh);
    if let Some(field) = burst {
        sampler = sampler.with_burst(field);
    }
    for y in 0..shape.h {
        job.check()?;
        for x in 0..shape.w {
            let i = shape.idx(x, y);
            let cov = band[i];
            if cov == 0 {
                continue;
            }
            let lx = (i64::from(x) + shape.origin.0) as f32 + 0.5;
            let ly = (i64::from(y) + shape.origin.1) as f32 + 0.5;
            let (_, a) = gradient_color(fill, sampler.t(lx, ly));
            let a = if a.is_finite() {
                a.clamp(0.0, 1.0)
            } else {
                0.0
            };
            band[i] = (f32::from(cov) * a).round() as u8;
        }
    }
    Ok(PlaneColor::Gradient(sampler))
}
