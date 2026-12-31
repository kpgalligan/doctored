//! The Rust kernel `blood/style_fx_inner_shadow.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::style_contour_oracle::{effect_lut, map_plane_with_job, read_lut};
use crate::style_matte_oracle::{
    law_applies, law_byte, law_matte_with_job, LawBand, Matte, MatteRange,
};
use crate::style_noise_oracle::{apply_noise_with_job, NOISE_AFTER_CONTOUR};
use crate::style_plane_ops_oracle::{
    dilate_plane_with_job, light_offset, multiply_planes, shift_plane,
};
use crate::style_shape_oracle::{slot_color, Contribution, Placement, RenderContext, Shape};
use doctored_core::style::{EffectKind, InnerShadow};

pub const LAW_BAND: LawBand = LawBand::AntiAliased;

const CONTOUR_UNROUNDED: bool = true;

pub const MATTE: Matte = Matte {
    ratio: 0.4,
    range: MatteRange::None,
    gamma: 1.0,
};

pub fn render(
    fx: &InnerShadow,
    shape: &Shape,
    ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<Vec<Contribution>, String> {
    if fx.opacity.is_nan() || fx.opacity <= 0.0 {
        return Ok(Vec::new());
    }
    job.check()?;
    let lut = effect_lut(&fx.contour, fx.anti_aliased, None);
    let mut plane = shape.inverted();
    // The shift's fill and whether the contour still has to run after the
    // shift: under the law with a contour (`CONTOUR_UNROUNDED`) the matte is
    // mapped here, so beyond the plane is `C(255)` and no pass follows. This
    // runs the contour before the noise, which assumes `NOISE_AFTER_CONTOUR`.
    let mut fill = 255u8;
    let mut mapped = false;
    if law_applies(fx.size, fx.choke) {
        let m = law_matte_with_job(&plane, shape.w, shape.h, fx.size, fx.choke, LAW_BAND, job)?;
        job.check()?;
        plane = match lut.as_ref().filter(|_| CONTOUR_UNROUNDED) {
            Some(lut) => {
                fill = lut[255];
                mapped = true;
                m.into_iter()
                    .map(|v| law_byte(read_lut(lut, 255.0 * v) / 255.0))
                    .collect()
            }
            None => m.iter().map(|&v| law_byte(v)).collect(),
        };
    } else {
        let (dilate, sigma) = MATTE.split(fx.size, fx.choke);
        job.check()?;
        dilate_plane_with_job(&mut plane, shape.w, shape.h, dilate, job)?;
        job.check()?;
        MATTE.blur_with_job(&mut plane, shape.w, shape.h, sigma, job)?;
    }
    let (dx, dy) = light_offset(fx.resolved_angle(ctx.light), fx.distance);
    // `shift_plane` allocates a second plane; at distance 0 (or an angle
    // whose rounded offset is zero) the shifted plane would be a copy.
    if (dx, dy) != (0, 0) {
        job.check()?;
        // Fill 255 (or `C(255)` once mapped): beyond the plane is outside
        // the shape, hence shadow (module doc, step 2).
        plane = shift_plane(&plane, shape.w, shape.h, dx, dy, fill);
    }
    let stream = EffectKind::InnerShadow as u64;
    let noise = |plane: &mut Vec<u8>| {
        apply_noise_with_job(plane, shape.w, shape.origin, fx.noise, stream, job)
    };
    if !NOISE_AFTER_CONTOUR {
        noise(&mut plane)?;
    }
    if let Some(lut) = lut.filter(|_| !mapped) {
        job.check()?;
        map_plane_with_job(&mut plane, shape.w, &lut, None, job)?;
    }
    if NOISE_AFTER_CONTOUR {
        noise(&mut plane)?;
    }
    job.check()?;
    multiply_planes(&mut plane, &shape.coverage);
    job.check()?;
    // An empty plane would cost the compositor a full pass over the shape
    // for nothing; the scan is one byte per pixel against a blur that was
    // dozens of taps per pixel.
    if plane.iter().all(|&v| v == 0) {
        return Ok(Vec::new());
    }
    Ok(vec![Contribution::solid(
        EffectKind::InnerShadow,
        plane,
        slot_color(fx.color, fx.linear),
        fx.blend,
        fx.opacity,
        Placement::Interior,
    )])
}
