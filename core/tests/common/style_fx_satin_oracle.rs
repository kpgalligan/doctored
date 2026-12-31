//! The Rust kernel `blood/style_fx_satin.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::style_contour_oracle::{effect_lut, map_plane_with_job};
use crate::style_matte_oracle::{
    law_applies, law_byte, law_matte_with_job, law_reach, LawBand, Matte, MatteRange,
};
use crate::style_plane_ops_oracle::{
    blur_reach, invert_plane, light_offset, multiply_planes, shift_plane,
};
use crate::style_shape_oracle::{slot_color, Contribution, Placement, RenderContext, Shape};
use doctored_core::style::{EffectKind, Satin};

pub const MATTE: Matte = Matte {
    ratio: 0.4,
    range: MatteRange::None,
    gamma: 1.0,
};

const SATIN_COMBINE_ABS: bool = true;

const CONTOUR_PER_COPY: bool = true;

pub fn satin_law_applies(size: f32) -> bool {
    law_applies(size, 0.0)
}

pub fn satin_reach(size: f32, distance: f32) -> u32 {
    let shift = distance.max(0.0).ceil() as u32;
    let matte = if satin_law_applies(size) {
        law_reach(size, 0.0)
    } else {
        blur_reach(satin_sigma(size))
    };
    matte.saturating_add(shift)
}

pub fn satin_sigma(size: f32) -> f32 {
    if satin_law_applies(size) {
        0.0
    } else {
        MATTE.split(size, 0.0).1
    }
}

fn matte_with_job(
    coverage: &[u8],
    w: u32,
    h: u32,
    size: f32,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    if satin_law_applies(size) {
        let m = law_matte_with_job(coverage, w, h, size, 0.0, LawBand::AntiAliased, job)?;
        job.check()?;
        return Ok(m.iter().map(|&v| law_byte(v)).collect());
    }
    let mut soft = coverage.to_vec();
    job.check()?;
    MATTE.blur_with_job(&mut soft, w, h, satin_sigma(size), job)?;
    Ok(soft)
}

pub fn render(
    fx: &Satin,
    shape: &Shape,
    _ctx: &RenderContext,
    job: JobContext<'_>,
) -> Result<Vec<Contribution>, String> {
    if fx.opacity.is_nan() || fx.opacity <= 0.0 {
        return Ok(Vec::new());
    }
    job.check()?;
    let soft = matte_with_job(&shape.coverage, shape.w, shape.h, fx.size, job)?;
    let (dx, dy) = light_offset(fx.angle, fx.distance);
    job.check()?;
    let mut a = shift_plane(&soft, shape.w, shape.h, dx, dy, 0);
    job.check()?;
    // `saturating_neg`: `light_offset` clamps to the i32 range, and
    // `-i32::MIN` would overflow for a directly constructed absurd distance.
    let mut b = shift_plane(
        &soft,
        shape.w,
        shape.h,
        dx.saturating_neg(),
        dy.saturating_neg(),
        0,
    );
    drop(soft);
    let lut = effect_lut(&fx.contour, fx.anti_aliased, None);
    if let (Some(lut), true) = (&lut, CONTOUR_PER_COPY) {
        map_plane_with_job(&mut a, shape.w, lut, None, job)?;
        map_plane_with_job(&mut b, shape.w, lut, None, job)?;
    }
    // Row by row (`chunks`, so a ragged tail is still visited): the same
    // pairs in the same order as one whole-plane zip.
    let row = (shape.w as usize).max(1);
    let mut plane: Vec<u8> = Vec::with_capacity(a.len().min(b.len()));
    for (ra, rb) in a.chunks(row).zip(b.chunks(row)) {
        job.check()?;
        plane.extend(ra.iter().zip(rb).map(|(&a, &b)| {
            if SATIN_COMBINE_ABS {
                abs_xor(a, b)
            } else {
                soft_xor(a, b)
            }
        }));
    }
    if let (Some(lut), false) = (&lut, CONTOUR_PER_COPY) {
        map_plane_with_job(&mut plane, shape.w, lut, None, job)?;
    }
    if fx.invert {
        job.check()?;
        invert_plane(&mut plane);
    }
    job.check()?;
    multiply_planes(&mut plane, &shape.coverage);
    Ok(vec![Contribution::solid(
        EffectKind::Satin,
        plane,
        slot_color(fx.color, fx.linear),
        fx.blend,
        fx.opacity,
        Placement::Interior,
    )])
}

fn soft_xor(a: u8, b: u8) -> u8 {
    let (a, b) = (u32::from(a), u32::from(b));
    (((a + b) * 255 - 2 * a * b + 127) / 255) as u8
}

fn abs_xor(a: u8, b: u8) -> u8 {
    a.abs_diff(b)
}
