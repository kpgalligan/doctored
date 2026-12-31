//! The Rust kernel `blood/style_fx_outer_glow.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::style_contour_oracle::{
    below_cap_table, below_lut, map_plane_with_job, BELOW_CAP_OUTER_GLOW,
};
use crate::style_glow_gradient_oracle::{
    ramp_field_with_job, GlowCap, GLOW_CAP_BEFORE_CONTOUR, GLOW_RAMP_SITE_AFTER_CONTOUR,
};
use crate::style_matte_oracle::{law_applies, law_byte, law_matte_with_job, LawBand, OUTER_GLOW};
use crate::style_noise_oracle::apply_noise_below_with_job;
use crate::style_plane_ops_oracle::{dilate_plane_with_job, multiply_planes};
use crate::style_shape_oracle::{
    ramp_color, slot_color, Contribution, Placement, RenderContext, Shape,
};
use doctored_core::style::{EffectKind, GlowFill, OuterGlow};

pub const LAW_BAND: LawBand = LawBand::AntiAliased;

pub fn render(
    fx: &OuterGlow,
    shape: &Shape,
    _ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<Vec<Contribution>, String> {
    if fx.opacity.is_nan() || fx.opacity <= 0.0 || fx.size.is_nan() || fx.size <= 0.0 {
        return Ok(Vec::new());
    }
    let gradient = fx.fill_type == GlowFill::Gradient;
    let law = law_applies(fx.size, fx.spread);
    // The Range: in the law's plane (`min(1, B / r)`), or the contour's
    // Divide in today's kernel (module doc, Contour and Range).
    let range = (!law).then_some(fx.range);
    let lut = below_lut(&fx.contour, fx.anti_aliased, range, BELOW_CAP_OUTER_GLOW);
    job.check()?;
    let (mut plane, unmapped) = if law {
        law_plane(fx, shape, gradient, job)?
    } else {
        let mut plane = shape.coverage.clone();
        let (dilate, sigma) = OUTER_GLOW.split(fx.size, fx.spread);
        job.check()?;
        dilate_plane_with_job(&mut plane, shape.w, shape.h, dilate, job)?;
        job.check()?;
        OUTER_GLOW.blur_with_job(&mut plane, shape.w, shape.h, sigma, job)?;
        // A Gradient glow keeps the unmapped plane when the pass below
        // changes it and the ramp reads it (its site or its cap;
        // `style_glow_gradient`). Dropped before the knock-out's inverted
        // plane is made, so it adds nothing to the effect's peak.
        let unmapped = (gradient
            && (!GLOW_RAMP_SITE_AFTER_CONTOUR || GLOW_CAP_BEFORE_CONTOUR)
            && (fx.noise > 0.0 || lut.is_some()))
        .then(|| plane.clone());
        (plane, unmapped)
    };
    if fx.noise > 0.0 {
        job.check()?;
        let cap = below_cap_table(range, BELOW_CAP_OUTER_GLOW);
        apply_noise_below_with_job(
            &mut plane,
            shape.w,
            shape.origin,
            fx.noise,
            EffectKind::OuterGlow as u64,
            lut.as_ref(),
            &cap,
            job,
        )?;
    } else if let Some(lut) = lut {
        job.check()?;
        map_plane_with_job(&mut plane, shape.w, &lut, None, job)?;
    }
    let ramp = if gradient {
        job.check()?;
        let unmapped = unmapped.as_deref();
        Some(ramp_field_with_job(
            &mut plane,
            unmapped.filter(|_| !GLOW_RAMP_SITE_AFTER_CONTOUR),
            shape.w,
            shape.origin,
            &fx.gradient,
            fx.jitter,
            EffectKind::OuterGlow as u64,
            Some(GlowCap {
                k: BELOW_CAP_OUTER_GLOW,
                plane: unmapped.filter(|_| GLOW_CAP_BEFORE_CONTOUR),
            }),
            job,
        )?)
    } else {
        None
    };
    drop(unmapped);
    job.check()?;
    let inverted = shape.inverted();
    job.check()?;
    multiply_planes(&mut plane, &inverted);
    let mut out = Contribution::solid(
        EffectKind::OuterGlow,
        plane,
        slot_color(fx.color, fx.linear),
        fx.blend,
        fx.opacity,
        Placement::Below,
    );
    if let Some(t) = ramp {
        out.color = ramp_color(&fx.gradient, shape.origin, shape.w, shape.h, t);
    }
    Ok(vec![out])
}

fn law_plane(
    fx: &OuterGlow,
    shape: &Shape,
    gradient: bool,
    job: JobContext<'_>,
) -> Result<(Vec<u8>, Option<Vec<u8>>), String> {
    let b = law_matte_with_job(
        &shape.coverage,
        shape.w,
        shape.h,
        fx.size,
        fx.spread,
        LAW_BAND,
        job,
    )?;
    let r = if fx.range.is_finite() {
        f64::from(fx.range).clamp(0.01, 1.0)
    } else {
        1.0
    };
    job.check()?;
    let unmapped = gradient.then(|| b.iter().map(|&v| law_byte((v / 0.5).min(1.0))).collect());
    job.check()?;
    let plane = b.iter().map(|&v| law_byte((v / r).min(1.0))).collect();
    Ok((plane, unmapped))
}
