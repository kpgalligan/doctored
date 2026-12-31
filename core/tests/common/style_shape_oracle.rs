//! What the effects' oracles (`style_fx_*_oracle.rs`) take and answer: the shape, the context and the contributions of the
//! core's `style_render`, as far as a renderer reads or writes them.

use std::sync::Arc;

use doctored_core::blood::probe::blend::BlendMode;
use doctored_core::blood::probe::brush::TileLevel;
use doctored_core::blood::probe_effects::tile_sampler;
use doctored_core::style::{
    EffectKind, GlobalLight, GradientFill, GradientStyle, PatternFill, Stroke, StrokeFill,
};

use crate::job_oracle::JobContext;
use crate::pattern_tile_oracle::sample;
use crate::style_gradient_oracle::{self as gradient, BurstField, GradientSampler};
use crate::style_stroke_fill_oracle::burst_t;

pub struct Shape {
    pub lw: u32,
    pub lh: u32,
    pub w: u32,
    pub h: u32,
    pub origin: (i64, i64),
    pub coverage: Vec<u8>,
    pub bounds: Option<(i64, i64, i64, i64)>,
}

impl Shape {
    pub fn idx(&self, x: u32, y: u32) -> usize {
        y as usize * self.w as usize + x as usize
    }

    pub fn at(&self, x: i64, y: i64) -> u8 {
        if x < 0 || y < 0 || x >= i64::from(self.w) || y >= i64::from(self.h) {
            return 0;
        }
        self.coverage[self.idx(x as u32, y as u32)]
    }

    pub fn inverted(&self) -> Vec<u8> {
        self.coverage.iter().map(|&v| 255 - v).collect()
    }

    pub fn layer_rect(&self) -> (u32, u32, u32, u32) {
        let clamp = |v: i64, hi: u32| v.clamp(0, i64::from(hi)) as u32;
        (
            clamp(-self.origin.0, self.w),
            clamp(-self.origin.1, self.h),
            clamp(i64::from(self.lw) - self.origin.0, self.w),
            clamp(i64::from(self.lh) - self.origin.1, self.h),
        )
    }

    pub fn placed(&self) -> gradient::Shape {
        gradient::Shape {
            lw: self.lw,
            lh: self.lh,
            bounds: self.bounds,
        }
    }
}

pub struct RenderContext {
    pub light: GlobalLight,
    pub canvas: (u32, u32),
    pub layer_offset: (i32, i32),
}

impl RenderContext {
    pub fn placed(&self) -> gradient::RenderContext {
        gradient::RenderContext {
            canvas: self.canvas,
            layer_offset: self.layer_offset,
        }
    }

    pub fn painted_sampler(&self, fill: &PatternFill) -> PatternSampler {
        PatternSampler::of(fill, self.layer_offset, false)
    }

    pub fn raster_sampler(&self, fill: &PatternFill) -> PatternSampler {
        PatternSampler::of(fill, self.layer_offset, true)
    }
}

/// A placed tile, its level built by the core (`pattern_tile`'s pyramid is Rust still) and sampled by the oracle.
#[derive(Clone)]
pub struct PatternSampler {
    pub level: Arc<TileLevel>,
    pub origin: (f64, f64),
}

impl PatternSampler {
    fn of(fill: &PatternFill, layer_offset: (i32, i32), raster: bool) -> Self {
        let built = tile_sampler(fill, layer_offset, raster);
        PatternSampler {
            level: built.level,
            origin: built.origin,
        }
    }

    pub fn at(&self, lx: i64, ly: i64) -> [f32; 4] {
        sample(&self.level, self.origin, lx as f64, ly as f64, false)
    }
}

#[derive(Clone)]
pub enum PlaneColor {
    /// A slot's own colour, which no kernel reads.
    Solid,
    Gradient(GradientSampler),
    Pattern(PatternSampler),
}

impl PlaneColor {
    pub fn at(&self, lx: i64, ly: i64) -> [f32; 3] {
        match self {
            PlaneColor::Solid => [0.0; 3],
            PlaneColor::Gradient(sampler) => {
                let t = sampler.t(lx as f32 + 0.5, ly as f32 + 0.5);
                let color = |i: usize| gradient::unit_color(sampler.fill.stops[i].color);
                sampler.color_with(t, color).0
            }
            PlaneColor::Pattern(sampler) => {
                let p = sampler.at(lx, ly);
                [p[0], p[1], p[2]]
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Below,
    Interior,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Main,
    Highlight,
    Shadow,
}

#[derive(Clone)]
pub struct Contribution {
    pub kind: EffectKind,
    pub part: Part,
    pub coverage: Vec<u8>,
    pub color: PlaneColor,
    pub blend: BlendMode,
    pub opacity: f32,
    pub placement: Placement,
    pub shift: (i32, i32),
    pub knocked_out_by_shape: bool,
    pub instance: u8,
}

impl Contribution {
    pub fn solid(
        kind: EffectKind,
        coverage: Vec<u8>,
        color: PlaneColor,
        blend: BlendMode,
        opacity: f32,
        placement: Placement,
    ) -> Self {
        Contribution {
            kind,
            part: Part::Main,
            coverage,
            color,
            blend,
            opacity,
            placement,
            shift: (0, 0),
            knocked_out_by_shape: false,
            instance: 0,
        }
    }
}

pub fn slot_color(_color: [u8; 3], _linear: Option<[f32; 3]>) -> PlaneColor {
    PlaneColor::Solid
}

pub fn ramp_color(
    fill: &GradientFill,
    origin: (i64, i64),
    w: u32,
    h: u32,
    t: Vec<u16>,
) -> PlaneColor {
    let field = Arc::new(BurstField {
        origin,
        w,
        h,
        t: Arc::from(t),
    });
    PlaneColor::Gradient(GradientSampler::new(fill, 0.0, 0.0, 1.0, 1.0).with_burst(field))
}

pub fn burst_field(
    fx: &Stroke,
    shape: &Shape,
    job: JobContext<'_>,
) -> Result<Option<Arc<BurstField>>, String> {
    if fx.fill_type != StrokeFill::Gradient || fx.gradient.style != GradientStyle::ShapeBurst {
        return Ok(None);
    }
    let t = burst_t(
        &shape.coverage,
        shape.w,
        shape.h,
        fx.position,
        fx.size,
        fx.gradient.scale,
        job,
    )?;
    Ok(Some(Arc::new(BurstField {
        origin: shape.origin,
        w: shape.w,
        h: shape.h,
        t: Arc::from(t),
    })))
}

pub fn typed_coverage_byte(a16: f32, coverage: f32) -> u8 {
    (a16 * coverage / 257.0).round().clamp(0.0, 255.0) as u8
}

pub const MIN_RENDER_ALPHA: f32 = 1.0 / 79_228_162_514_264_337_593_543_950_336.0;

pub fn checked_alpha(alpha: f32, opacity: f32, coverage: f32) -> Result<f32, String> {
    if alpha == 0.0 || opacity == 0.0 || coverage == 0.0 {
        return Ok(0.0);
    }
    let effective = alpha * opacity * coverage;
    if !effective.is_finite() || effective < MIN_RENDER_ALPHA {
        return Err(
            "precision prototype effective alpha is below the supported 2^-96 arithmetic floor"
                .into(),
        );
    }
    Ok(effective)
}
