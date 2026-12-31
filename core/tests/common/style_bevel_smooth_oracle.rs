//! The Rust kernel `blood/style_bevel_smooth.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::sampling_box_oracle::{box_pair, box_sum};
use crate::style_texture_oracle::{shade, texture_slope, TEXTURE_STENCIL};
use doctored_core::style::{BevelStyle, BevelTechnique};

pub const SMOOTH_GAIN: f32 = 1.0;

pub const CUT_ALTITUDE: f32 = 45.0;

pub const CUT_MEMBER: u8 = 128;

pub fn outside_cut(
    style: BevelStyle,
    technique: BevelTechnique,
    size: f32,
    altitude: f32,
) -> Option<u32> {
    let cut = technique == BevelTechnique::Smooth
        && style == BevelStyle::OuterBevel
        && altitude.is_finite()
        && altitude >= CUT_ALTITUDE;
    if !cut {
        return None;
    }
    law_width(style, size).checked_sub(1)
}

pub fn cut_outside_with_job(
    d: Vec<f32>,
    coverage: &[u8],
    w: u32,
    h: u32,
    n_out: u32,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    job.check()?;
    let members = box_sum(
        |i| f64::from(u8::from(coverage[i] >= CUT_MEMBER)),
        w as usize,
        h as usize,
        n_out as usize,
        job,
    )?;
    let row = (w as usize).max(1);
    let mut out = Vec::with_capacity(d.len());
    for ((shading, cover), count) in d
        .chunks(row)
        .zip(coverage.chunks(row))
        .zip(members.chunks(row))
    {
        job.check()?;
        out.extend(shading.iter().zip(cover).zip(count).map(|((&v, &c), &n)| {
            if c < CUT_MEMBER && n == 0.0 {
                0.0
            } else {
                v
            }
        }));
    }
    Ok(out)
}

pub fn applies(style: BevelStyle, technique: BevelTechnique) -> bool {
    technique == BevelTechnique::Smooth
        && match style {
            BevelStyle::InnerBevel => true,
            BevelStyle::OuterBevel => true,
            BevelStyle::Emboss => true,
            BevelStyle::PillowEmboss => true,
        }
}

pub fn law_width(style: BevelStyle, size: f32) -> u32 {
    match style {
        BevelStyle::InnerBevel | BevelStyle::OuterBevel => pair_width(size),
        BevelStyle::Emboss | BevelStyle::PillowEmboss => pair_width(size / 2.0),
    }
}

pub fn pair_width(v: f32) -> u32 {
    if !v.is_finite() || v <= 0.0 {
        return 0;
    }
    let s = (f64::from(v) + 0.5).floor().max(1.0) as u32;
    if s == 1 {
        2
    } else {
        s
    }
}

pub fn smooth_reach(style: BevelStyle, size: f32, soften: f32) -> u32 {
    law_width(style, size)
        .saturating_add(1)
        .saturating_add(pair_width(soften).saturating_sub(1))
}

pub fn smooth_height_with_job(
    coverage: &[u8],
    w: u32,
    h: u32,
    style: BevelStyle,
    size: f32,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let width = law_width(style, size);
    job.check()?;
    if width == 0 {
        return Ok(vec![0.0; coverage.len()]);
    }
    let pair = box_pair(
        |i| f64::from(coverage[i]) / 255.0,
        w as usize,
        h as usize,
        width,
        job,
    )?;
    narrowed_with_job(&pair, w, job)
}

pub fn pillow_height(height: &[f32], coverage: &[u8]) -> Vec<f32> {
    height
        .iter()
        .zip(coverage)
        .map(|(&h, &c)| {
            let (h, a) = (f64::from(h), f64::from(c) / 255.0);
            (h * a + (1.0 - h) * (1.0 - a)) as f32
        })
        .collect()
}

pub fn narrowed_with_job(plane: &[f64], w: u32, job: JobContext<'_>) -> Result<Vec<f32>, String> {
    let mut out = Vec::with_capacity(plane.len());
    for row in plane.chunks((w as usize).max(1)) {
        job.check()?;
        out.extend(row.iter().map(|&v| v as f32));
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub fn smooth_shade_with_job(
    height: &[f32],
    texture: Option<(&[f32], f32)>,
    w: u32,
    h: u32,
    gain: f32,
    light: (f32, f32, f32),
    down: bool,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let (wi, hi) = (i64::from(w), i64::from(h));
    let at = |x: i64, y: i64| -> f32 {
        let (x, y) = (x.clamp(0, wi - 1), y.clamp(0, hi - 1));
        height[(y * wi + x) as usize]
    };
    let half = gain / 2.0;
    let sign = if down { -1.0 } else { 1.0 };
    let mut out = Vec::with_capacity(height.len());
    for y in 0..hi {
        job.check()?;
        for x in 0..wi {
            let mut hx = (at(x + 1, y) - at(x - 1, y)) * half;
            let mut hy = (at(x, y + 1) - at(x, y - 1)) * half;
            if let Some((t, tgain)) = texture {
                let (tx, ty) = texture_slope(t, w, h, x, y, TEXTURE_STENCIL, tgain);
                hx += tx;
                hy += ty;
            }
            out.push(shade(hx * sign, hy * sign, light));
        }
    }
    Ok(out)
}

pub fn soften_shading_with_job(
    d: Vec<f32>,
    w: u32,
    h: u32,
    soften: f32,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let width = pair_width(soften);
    if width == 0 {
        return Ok(d);
    }
    job.check()?;
    let pair = box_pair(|i| f64::from(d[i]), w as usize, h as usize, width, job)?;
    drop(d);
    narrowed_with_job(&pair, w, job)
}
