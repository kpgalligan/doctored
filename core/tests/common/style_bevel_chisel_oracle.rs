//! The Rust kernel `blood/style_bevel_chisel.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::style_bevel_smooth_oracle::pair_width;
use crate::style_plane_ops_oracle::{blur_reach, sigma_for_size};
use doctored_core::style::{BevelStyle, BevelTechnique};

/// `style_fx_bevel_emboss`'s.
pub const CHISEL_SOFT_RATIO: f32 = 0.1;

pub const CHISEL_HARD_DELTA: f32 = 0.86;

pub const CHISEL_SOFT_DELTA: f32 = 0.48;

pub fn chisel_law_applies(style: BevelStyle, technique: BevelTechnique) -> bool {
    match (style, technique) {
        (_, BevelTechnique::Smooth) => false,
        (BevelStyle::InnerBevel, BevelTechnique::ChiselHard) => false,
        (BevelStyle::InnerBevel, BevelTechnique::ChiselSoft) => false,
        (BevelStyle::OuterBevel, BevelTechnique::ChiselHard) => false,
        (BevelStyle::OuterBevel, BevelTechnique::ChiselSoft) => false,
        (BevelStyle::Emboss, BevelTechnique::ChiselHard) => false,
        (BevelStyle::Emboss, BevelTechnique::ChiselSoft) => false,
        (BevelStyle::PillowEmboss, BevelTechnique::ChiselHard) => true,
        (BevelStyle::PillowEmboss, BevelTechnique::ChiselSoft) => true,
    }
}

pub fn facet_size(style: BevelStyle, size: f32) -> f32 {
    match style {
        BevelStyle::InnerBevel | BevelStyle::OuterBevel => size,
        BevelStyle::Emboss | BevelStyle::PillowEmboss => size / 2.0,
    }
}

pub fn facet_gain(style: BevelStyle, technique: BevelTechnique, size: f32, depth: f32) -> f32 {
    let width = pair_width(facet_size(style, size));
    if width == 0 {
        return 0.0;
    }
    let delta = match technique {
        BevelTechnique::ChiselSoft => CHISEL_SOFT_DELTA,
        BevelTechnique::Smooth | BevelTechnique::ChiselHard => CHISEL_HARD_DELTA,
    };
    let w_f = width as f32;
    let k = (w_f - delta) / (2.0 * w_f);
    let per_side = match style {
        BevelStyle::InnerBevel | BevelStyle::OuterBevel => 1.0,
        BevelStyle::Emboss | BevelStyle::PillowEmboss => 2.0,
    };
    k * depth * w_f * per_side
}

pub fn facet_height_with_job(
    signed: &[f32],
    w: u32,
    style: BevelStyle,
    size: f32,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    let s_f = facet_size(style, size);
    let ramp = |d: f32| {
        if s_f.is_finite() && s_f > 0.0 {
            (d / s_f).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    let mut out = Vec::with_capacity(signed.len());
    for row in signed.chunks((w as usize).max(1)) {
        job.check()?;
        for &s in row {
            let inside = if s > 0.0 { ramp(s + 0.5) } else { 0.0 };
            let outside = if s < 0.0 { ramp(0.5 - s) } else { 0.0 };
            out.push(match style {
                BevelStyle::InnerBevel => inside,
                BevelStyle::OuterBevel => 1.0 - outside,
                BevelStyle::Emboss | BevelStyle::PillowEmboss => (1.0 + inside - outside) / 2.0,
            });
        }
    }
    Ok(out)
}

pub fn chisel_law_reach(
    style: BevelStyle,
    technique: BevelTechnique,
    size: f32,
    soften: f32,
) -> u32 {
    let s_f = facet_size(style, size);
    let clamp = if s_f.is_finite() {
        (s_f.max(0.0).ceil() as u32).saturating_add(1)
    } else {
        0
    };
    let soft = match technique {
        BevelTechnique::ChiselSoft => blur_reach(sigma_for_size(size * CHISEL_SOFT_RATIO)),
        BevelTechnique::Smooth | BevelTechnique::ChiselHard => 0,
    };
    clamp
        .saturating_add(soft)
        .saturating_add(pair_width(soften).saturating_sub(1))
        .saturating_add(1)
}
