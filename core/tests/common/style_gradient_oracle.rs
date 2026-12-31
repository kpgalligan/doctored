//! The Rust kernel `blood/style_gradient.blood` replaced, kept as its oracle: the core's own code as it stood.

use std::sync::Arc;

use doctored_core::style::{GradientFill, GradientStyle};

pub struct BurstField {
    pub origin: (i64, i64),
    pub w: u32,
    pub h: u32,
    pub t: Arc<[u16]>,
}

impl BurstField {
    fn at(&self, lx: i64, ly: i64) -> f32 {
        let (x, y) = (lx - self.origin.0, ly - self.origin.1);
        if x < 0 || y < 0 || x >= i64::from(self.w) || y >= i64::from(self.h) {
            return 0.0;
        }
        self.t
            .get(y as usize * self.w as usize + x as usize)
            .map_or(0.0, |&v| f32::from(v) / 65535.0)
    }
}

pub fn gradient_box(
    fill: &GradientFill,
    shape: &Shape,
    ctx: &RenderContext,
) -> (f32, f32, f32, f32) {
    if fill.align_with_layer {
        match shape.bounds {
            Some((x0, y0, x1, y1)) => (x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32),
            None => (0.0, 0.0, shape.lw as f32, shape.lh as f32),
        }
    } else {
        (
            -(ctx.layer_offset.0 as f32),
            -(ctx.layer_offset.1 as f32),
            ctx.canvas.0 as f32,
            ctx.canvas.1 as f32,
        )
    }
}

/// What `gradient_box` reads of a shape and its context.
pub struct Shape {
    pub lw: u32,
    pub lh: u32,
    pub bounds: Option<(i64, i64, i64, i64)>,
}

pub struct RenderContext {
    pub canvas: (u32, u32),
    pub layer_offset: (i32, i32),
}

pub fn unit_color(color: [u8; 3]) -> [f32; 3] {
    color.map(|v| f32::from(v) / 255.0)
}

#[derive(Clone)]
pub struct GradientSampler {
    pub fill: GradientFill,
    angle: f32,
    sin_a: f32,
    cos_a: f32,
    cx: f32,
    cy: f32,
    line_extent: f32,
    major: f32,
    rcx: f32,
    rcy: f32,
    radial_extent: f32,
    burst: Option<Arc<BurstField>>,
    dither: bool,
    dither_divisor: f32,
    bound: crate::gradient_field_oracle::ClassicBound,
}

impl GradientSampler {
    pub fn new(fill: &GradientFill, bx: f32, by: f32, bw: f32, bh: f32) -> Self {
        let angle = fill.angle.to_radians();
        let (sin_a, cos_a) = angle.sin_cos();
        let scale = if fill.scale.is_finite() {
            fill.scale.max(1e-6)
        } else {
            1.0
        };
        GradientSampler {
            fill: fill.clone(),
            angle,
            sin_a,
            cos_a,
            cx: bx + bw / 2.0,
            cy: by + bh / 2.0,
            line_extent: (bw / cos_a.abs()).min(bh / sin_a.abs()) * scale,
            major: bw.max(bh) * scale,
            rcx: bx + (bw / 2.0).floor(),
            rcy: by + (bh / 2.0).floor(),
            radial_extent: radial_extent(fill.angle, bw, bh, scale),
            burst: None,
            dither: fill.dither,
            dither_divisor: 255.0,
            bound: crate::gradient_field_oracle::ClassicBound::Unbounded,
        }
    }

    pub fn with_classic_bound(mut self, bound: crate::gradient_field_oracle::ClassicBound) -> Self {
        self.bound = bound;
        self
    }

    pub fn with_burst(mut self, field: Arc<BurstField>) -> Self {
        self.burst = Some(field);
        self
    }

    pub fn burst(&self) -> Option<&Arc<BurstField>> {
        self.burst.as_ref()
    }

    pub fn with_dither_divisor(mut self, divisor: f32) -> Self {
        self.dither_divisor = divisor;
        self
    }

    pub fn mapping_colors(&self, f: impl Fn([u8; 3]) -> [u8; 3]) -> Self {
        let mut out = self.clone();
        for stop in &mut out.fill.stops {
            stop.color = f(stop.color);
        }
        out
    }

    pub fn t(&self, x: f32, y: f32) -> f32 {
        let dx = x - self.cx;
        let dy = y - self.cy;
        let u = dx * self.cos_a - dy * self.sin_a;
        let v = dx * self.sin_a + dy * self.cos_a;
        // The top-left corner (module doc), for Linear, Reflected and Angle;
        // Radial takes it from its own centre.
        let (cdx, cdy) = (dx - 0.5, dy - 0.5);
        let cu = cdx * self.cos_a - cdy * self.sin_a;
        let t = match (&self.burst, self.fill.style) {
            // An attached field wins whatever the style (a glow's gradient
            // keeps the default Linear, `style_glow_gradient`).
            (Some(field), _) => field.at(x.floor() as i64, y.floor() as i64),
            (None, GradientStyle::Linear) => 0.5 + cu / self.line_extent,
            (None, GradientStyle::Reflected) => (2.0 * cu / self.line_extent).abs(),
            (None, GradientStyle::Radial) => {
                // The corner from the INTEGER centre (module doc).
                let (rx, ry) = (x - 0.5 - self.rcx, y - 0.5 - self.rcy);
                2.0 * (rx * rx + ry * ry).sqrt() / self.radial_extent
            }
            (None, GradientStyle::Diamond) => 2.0 * (u.abs() + v.abs()) / self.major,
            (None, GradientStyle::Angle) => {
                let tau = std::f32::consts::TAU;
                (self.angle - (-cdy).atan2(cdx)).rem_euclid(tau) / tau
            }
            (None, GradientStyle::ShapeBurst) => 0.0,
        };
        let t = if self.dither {
            let threshold =
                crate::blend_oracle::dissolve_threshold(x.floor() as i64, y.floor() as i64);
            t + (threshold - 0.5) / self.dither_divisor
        } else {
            t
        };
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if self.fill.reverse {
            1.0 - t
        } else {
            t
        }
    }
}

impl GradientSampler {
    fn classic(&self) -> bool {
        if self.burst.is_some() {
            return self.fill.style == GradientStyle::ShapeBurst;
        }
        matches!(
            self.fill.style,
            GradientStyle::Linear
                | GradientStyle::Angle
                | GradientStyle::Reflected
                | GradientStyle::Radial
        )
    }

    pub fn color_with<const N: usize>(
        &self,
        t: f32,
        color_of: impl Fn(usize) -> [f32; N],
    ) -> ([f32; N], f32) {
        if !self.classic() {
            return gradient_color_with(&self.fill, t, color_of);
        }
        let stops = &self.fill.stops;
        // The opacity alone: no colour component is read.
        let (_, opacity) = gradient_color_with::<0>(&self.fill, t, |_| []);
        let color = crate::gradient_field_oracle::smooth_color(
            stops.len(),
            t,
            self.fill.smoothness,
            self.bound,
            |i| stops[i].position,
            |i| stops[i].midpoint,
            color_of,
        );
        (color, opacity)
    }
}

pub fn fill_bound(style: GradientStyle) -> crate::gradient_field_oracle::ClassicBound {
    use crate::gradient_field_oracle::ClassicBound;
    match style {
        GradientStyle::Linear
        | GradientStyle::Radial
        | GradientStyle::Angle
        | GradientStyle::Reflected => ClassicBound::Bracket,
        GradientStyle::Diamond | GradientStyle::ShapeBurst => ClassicBound::Unbounded,
    }
}

pub fn radial_extent(angle_degrees: f32, bw: f32, bh: f32, scale: f32) -> f32 {
    let a = f64::from(angle_degrees).to_radians();
    let (ca, sa) = (a.cos().abs(), a.sin().abs());
    let line = [(f64::from(bw), ca), (f64::from(bh), sa)]
        .into_iter()
        .filter(|&(_, c)| c > 1e-12)
        .map(|(b, c)| b / c)
        .fold(f64::INFINITY, f64::min)
        * f64::from(scale);
    let r = line / 2.0;
    let e = 2.0 * (r * ca).trunc().hypot((r * sa).trunc());
    if e.is_finite() && e > 0.0 {
        e as f32
    } else {
        1e-6
    }
}

pub fn gradient_color(fill: &GradientFill, t: f32) -> ([f32; 3], f32) {
    gradient_color_with(fill, t, |i| unit_color(fill.stops[i].color))
}

pub fn gradient_color_with<const N: usize>(
    fill: &GradientFill,
    t: f32,
    color_of: impl Fn(usize) -> [f32; N],
) -> ([f32; N], f32) {
    let stops = &fill.stops;
    // The bracket is `gradient_field::segment`'s, the one search of a stops
    // list; `(i, i, _)` is an end stop or NaN, returned untouched.
    let Some((i, j, f)) =
        crate::gradient_field_oracle::segment(stops.len(), t, |i| stops[i].position)
    else {
        return ([0.0; N], 0.0);
    };
    let at = |i: usize| (color_of(i), stops[i].opacity);
    if i == j {
        return at(i);
    }
    let (ca, oa) = at(i);
    let (cb, ob) = at(j);
    let fc = crate::gradient_field_oracle::midpoint_fraction(f, stops[i].midpoint);
    let fo = crate::gradient_field_oracle::midpoint_fraction(f, stops[i].opacity_midpoint);
    (
        std::array::from_fn(|c| ca[c] + (cb[c] - ca[c]) * fc),
        oa + (ob - oa) * fo,
    )
}
