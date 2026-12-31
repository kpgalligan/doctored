//! The Rust kernel `blood/style_fx_drop_shadow.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::style_contour_oracle::{
    below_cap_table, below_lut, map_plane_with_job, BELOW_CAP_DROP_SHADOW,
};
use crate::style_matte_oracle::{
    law_applies, law_byte, law_matte_with_job, LawBand, Matte, MatteRange,
};
use crate::style_noise_oracle::apply_noise_below_with_job;
use crate::style_plane_ops_oracle::{dilate_plane_with_job, light_offset};
use crate::style_shape_oracle::{slot_color, Contribution, Part, Placement, RenderContext, Shape};
use doctored_core::style::{DropShadow, EffectKind};

pub const LAW_BAND: LawBand = LawBand::AntiAliased;

pub const MATTE: Matte = Matte {
    ratio: 0.4,
    range: MatteRange::None,
    gamma: 1.0,
};

pub fn render(
    fx: &DropShadow,
    shape: &Shape,
    ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<Vec<Contribution>, String> {
    if fx.opacity.is_nan() || fx.opacity <= 0.0 {
        return Ok(Vec::new());
    }
    job.check()?;
    let mut plane = if law_applies(fx.size, fx.spread) {
        let m = law_matte_with_job(
            &shape.coverage,
            shape.w,
            shape.h,
            fx.size,
            fx.spread,
            LAW_BAND,
            job,
        )?;
        job.check()?;
        m.iter().map(|&v| law_byte(v)).collect()
    } else {
        let mut plane = shape.coverage.clone();
        let (dilate, sigma) = MATTE.split(fx.size, fx.spread);
        job.check()?;
        dilate_plane_with_job(&mut plane, shape.w, shape.h, dilate, job)?;
        job.check()?;
        MATTE.blur_with_job(&mut plane, shape.w, shape.h, sigma, job)?;
        plane
    };
    let lut = below_lut(&fx.contour, fx.anti_aliased, None, BELOW_CAP_DROP_SHADOW);
    if fx.noise > 0.0 {
        job.check()?;
        let cap = below_cap_table(None, BELOW_CAP_DROP_SHADOW);
        apply_noise_below_with_job(
            &mut plane,
            shape.w,
            shape.origin,
            fx.noise,
            EffectKind::DropShadow as u64,
            lut.as_ref(),
            &cap,
            job,
        )?;
    } else if let Some(lut) = lut {
        job.check()?;
        map_plane_with_job(&mut plane, shape.w, &lut, None, job)?;
    }
    Ok(vec![Contribution {
        kind: EffectKind::DropShadow,
        part: Part::Main,
        coverage: plane,
        color: slot_color(fx.color, fx.linear),
        blend: fx.blend,
        opacity: fx.opacity,
        placement: Placement::Below,
        shift: light_offset(fx.resolved_angle(ctx.light), fx.distance),
        knocked_out_by_shape: fx.layer_knocks_out,
        instance: 0,
    }])
}
