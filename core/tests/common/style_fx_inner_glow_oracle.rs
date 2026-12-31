//! The Rust kernel `blood/style_fx_inner_glow.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::style_contour_oracle::{effect_lut, map_plane_with_job};
use crate::style_glow_gradient_oracle::{ramp_field_with_job, GLOW_RAMP_SITE_AFTER_CONTOUR};
use crate::style_matte_oracle::{law_applies, law_byte, law_matte_with_job, LawBand};
use crate::style_noise_oracle::{apply_noise_with_job, NOISE_AFTER_CONTOUR};
use crate::style_plane_ops_oracle::{
    blur_plane_with_job, dilate_plane_with_job, erode_plane_with_job, multiply_planes, spread_split,
};
use crate::style_shape_oracle::{
    ramp_color, slot_color, Contribution, Placement, RenderContext, Shape,
};
use doctored_core::style::{EffectKind, GlowFill, GlowSource, InnerGlow};

pub fn render(
    fx: &InnerGlow,
    shape: &Shape,
    ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<Vec<Contribution>, String> {
    let _ = ctx;
    if fx.opacity.is_nan()
        || fx.opacity <= 0.0
        || (fx.source == GlowSource::Edge && (fx.size.is_nan() || fx.size <= 0.0))
    {
        return Ok(Vec::new());
    }
    if law_applies(fx.size, fx.choke) {
        let plane = law_plane(fx, shape, job)?;
        return finish(fx, shape, plane, None, job);
    }
    if full_choke_applies(fx.size, fx.choke, fx.source) {
        let plane = full_choke_plane(fx, shape, job)?;
        return finish(fx, shape, plane, None, job);
    }
    let (dilate, sigma) = spread_split(fx.size, fx.choke);
    let mut plane = match fx.source {
        GlowSource::Edge => {
            job.check()?;
            let mut plane = shape.inverted();
            job.check()?;
            dilate_plane_with_job(&mut plane, shape.w, shape.h, dilate, job)?;
            plane
        }
        GlowSource::Center => {
            job.check()?;
            let mut plane = shape.coverage.clone();
            job.check()?;
            erode_plane_with_job(&mut plane, shape.w, shape.h, dilate, job)?;
            plane
        }
    };
    job.check()?;
    blur_plane_with_job(&mut plane, shape.w, shape.h, sigma, job)?;
    finish(fx, shape, plane, Some(fx.range), job)
}

fn finish(
    fx: &InnerGlow,
    shape: &Shape,
    mut plane: Vec<u8>,
    range: Option<f32>,
    job: JobContext<'_>,
) -> Result<Vec<Contribution>, String> {
    let gradient = fx.fill_type == GlowFill::Gradient;
    let source = (gradient && !GLOW_RAMP_SITE_AFTER_CONTOUR).then(|| plane.clone());
    let stream = EffectKind::InnerGlow as u64;
    let noise = |plane: &mut Vec<u8>| {
        apply_noise_with_job(plane, shape.w, shape.origin, fx.noise, stream, job)
    };
    if !NOISE_AFTER_CONTOUR {
        noise(&mut plane)?;
    }
    if let Some(lut) = effect_lut(&fx.contour, fx.anti_aliased, range) {
        job.check()?;
        map_plane_with_job(&mut plane, shape.w, &lut, None, job)?;
    }
    if NOISE_AFTER_CONTOUR {
        noise(&mut plane)?;
    }
    let ramp = if gradient {
        job.check()?;
        Some(ramp_field_with_job(
            &mut plane,
            source.as_deref(),
            shape.w,
            shape.origin,
            &fx.gradient,
            fx.jitter,
            stream,
            None,
            job,
        )?)
    } else {
        None
    };
    job.check()?;
    multiply_planes(&mut plane, &shape.coverage);
    job.check()?;
    if plane.iter().all(|&v| v == 0) {
        return Ok(Vec::new());
    }
    let mut out = Contribution::solid(
        EffectKind::InnerGlow,
        plane,
        slot_color(fx.color, fx.linear),
        fx.blend,
        fx.opacity,
        Placement::Interior,
    );
    if let Some(t) = ramp {
        out.color = ramp_color(&fx.gradient, shape.origin, shape.w, shape.h, t);
    }
    Ok(vec![out])
}

fn aa_applies(law: bool, source: GlowSource) -> bool {
    law && matches!(source, GlowSource::Edge | GlowSource::Center)
}

fn law_plane(fx: &InnerGlow, shape: &Shape, job: JobContext<'_>) -> Result<Vec<u8>, String> {
    job.check()?;
    let inverted = shape.inverted();
    let band = if aa_applies(true, fx.source) {
        LawBand::AntiAliased
    } else {
        LawBand::Binarized
    };
    let b = law_matte_with_job(&inverted, shape.w, shape.h, fx.size, fx.choke, band, job)?;
    drop(inverted);
    let r = if fx.range.is_finite() {
        f64::from(fx.range).clamp(0.01, 1.0)
    } else {
        1.0
    };
    let center = fx.source == GlowSource::Center;
    job.check()?;
    Ok(b.iter()
        .map(|&v| {
            let e = (v / r).min(1.0);
            law_byte(if center { 1.0 - e } else { e })
        })
        .collect())
}

pub const FULL_CHOKE_CENTRE_LIMIT: f32 = 24.0;

pub fn full_choke_applies(size: f32, choke: f32, source: GlowSource) -> bool {
    let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
    !law_applies(size, choke)
        && size > 0.0
        && (source == GlowSource::Edge || size < FULL_CHOKE_CENTRE_LIMIT)
}

pub fn full_choke_reach(size: f32) -> u32 {
    let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
    (size.ceil() as u32).saturating_add(1)
}

fn full_choke_plane(fx: &InnerGlow, shape: &Shape, job: JobContext<'_>) -> Result<Vec<u8>, String> {
    let (dilate, _) = spread_split(fx.size, fx.choke);
    job.check()?;
    let mut band = shape.inverted();
    job.check()?;
    dilate_plane_with_job(&mut band, shape.w, shape.h, dilate, job)?;
    let r = if fx.range.is_finite() {
        f64::from(fx.range).clamp(0.01, 1.0)
    } else {
        0.5
    };
    let center = fx.source == GlowSource::Center;
    job.check()?;
    Ok(band
        .iter()
        .map(|&v| {
            let e = if v == 255 {
                1.0
            } else {
                (f64::from(v) / 255.0 / (2.0 * r)).min(1.0)
            };
            let g = if center { 1.0 - e } else { e };
            (255.0 * g + 0.5).floor().clamp(0.0, 255.0) as u8
        })
        .collect())
}
