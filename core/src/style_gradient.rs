//! The ONE gradient implementation the stroke's gradient fill and the
//! gradient overlay share: the box a fill spans (`gradient_box`), the
//! per-pixel parameter `t` with the box's trigonometry done once
//! (`GradientSampler`), and the colour and opacity at `t`
//! (`gradient_color`). Boxes and samples are in LAYER coordinates; the
//! plane model that maps them is `style_render`'s.
//!
//! Two options only a layer effect's gradient carries: a Shape Burst
//! stroke's or a gradient glow's `t` is READ from the effect's own
//! [`BurstField`] (`style_stroke_fill`, `style_glow_gradient`), which ignores
//! the box and the angle; and Dither
//! adds `(dissolve_threshold(⌊x⌋, ⌊y⌋) − 0.5) / dither_divisor` to `t` before
//! the clamp and Reverse — `adjust_map`'s rule, half a code of the depth the
//! ink is resolved at (255 on byte and 8-bit CMYK documents, 65535 at 16 and
//! 32 bits and on 16-bit CMYK; [`GradientSampler::with_dither_divisor`]).
//!
//! # Linear, Angle, Reflected and Radial, identified
//!
//! A Linear, Angle, Reflected or Radial fill reads the measured kernel,
//! ramp and geometry together ([`GradientSampler::color_with`],
//! [`GradientSampler::t`]): the Classic ramp (`gradient_field::classic_color`,
//! its module doc), the pixel's TOP-LEFT CORNER as the sample point, Linear's
//! extent `E` the length of the line through the box centre at the angle
//! inside the box, Reflected the Linear coordinate folded (`|2u / E|`, the
//! same `E`), and Angle's sweep CLOCKWISE on screen from the angle. Radial
//! measures from the INTEGER centre `(bx + ⌊bw/2⌋, by + ⌊bh/2⌋)` to the
//! pixel's integer coordinate (its top-left corner; on an even box that is
//! the corner from the box centre, on an odd one the pixel centre from the
//! box centre), over a radius that is the integer vector `(⌊R |cos a|⌋, ⌊R
//! |sin a|⌋)` of the line-in-box radius `R = E / 2`, its length the radius.
//! A Shape Burst stroke reads the Classic ramp too, of its own field's `t`
//! (`style_stroke_fill`, its module doc). Diamond and a glow's
//! field keep the linear ramp, and Diamond the geometry below, until theirs
//! is identified.
//!
//! Smoothness (`GradientFill::smoothness`): where the Classic ramp
//! applies, the colour is the linear and Classic ramps blended by the
//! fraction `k` (`gradient_field::smooth_color`, its module doc); at 1, the
//! default, the Classic path is taken untouched. Diamond and a glow's field
//! stay linear at any Smoothness; opacity stays linear everywhere. A
//! Gradient Fill LAYER holds the Classic term to each segment's bracketing
//! stops ([`fill_bound`], `gradient_field`'s "The bracket bound": the
//! confirm take's `f_n4_i100` rows, 1.0 / 0.010 codes where the unbounded
//! spline is 4.0 / 0.15), set by `artwork_render` and `cmyk_artwork_render`
//! through [`GradientSampler::with_classic_bound`]; the Gradient Overlay,
//! the Stroke's gradient and the glows keep it unbounded (unmeasured).
//!
//! Midpoints (`GradientStop::midpoint` and `opacity_midpoint`): between
//! stops `i` and `i + 1` the colour reads the segment fraction remapped
//! through stop `i`'s colour midpoint and the opacity through its opacity
//! midpoint (`gradient_field::midpoint_fraction`, its module doc), whatever
//! the style and ramp. At 50 % (the default) the fraction is untouched. A
//! glow's gradient and a legacy Gradient Map (no `method`) reset every
//! midpoint to 50 % when parsed (`style_json::glow_gradient`,
//! `adjust_map::GradientMap::parse`); a `method: classic` map keeps them and
//! takes the bracket-bounded ramp (`gradient_field::ClassicBound`).
//!
//! Why: `scripts/photoshop-probe/gradient_identify_673_fit.py
//! --judge-style-split` on one identification take (Photoshop 26.10.0, 254
//! cases): the 54 Linear identify rows meet 1.0 / 0.24 codes and the 52
//! Angle rows 1.0 / 0.46 outside the seam (today's 9.10 and 133.9 mean of
//! row means); every existing Linear and Angle row fell (fill-layers-672 GL8
//! 24 / 13.0 → 10 / 3.70, GA8 outside its seam 203 / 114.9 → 7 / 2.49, the
//! effects-578 Gradient Overlay 17.4 / 1.22 → 0.5 / 0.033, Stroke Gradient
//! `gl_o` 13.5 / 6.59 → 0.5 / 0.27), and every other style's rows stayed
//! byte-equal. Reflected by its `--judge-phase2` (ship rule (ii), the
//! controller's phase-2 ruling): 46 of its 48 identify rows meet 2 / 0.5
//! (the two misses 2.0 / 0.51 at 135° and scale 50, where today's was 16 /
//! 4.40), and every existing Reflected row fell (fill-layers-672 GF8 44 /
//! 20.55 → 20 / 5.84, style-parity-v1x b13_04 51.3 / 19.6 → 37.0 / 13.3,
//! b61_04 13.2 / 8.18 → 6.7 / 2.95). Radial by its `--judge-rint` on a
//! second take (402 cases, 216 Radial ones on six boxes, odd and even; ship
//! rule (ii), the controller's RULING-1 on take 2): every existing Radial
//! row fell (fill-layers-672 GR8 77 / 23.86 → 7 / 1.90, style-parity-v1x
//! b13_03 14.7 / 4.27 → 0.51 / 0.21, b61_03 171.9 / 85.5 → 0.51 / 0.053,
//! Stroke Gradient `gr_o` 17.97 / 10.27 → 0.53 / 0.23), all 48 take-1 rows
//! and the 132 take-2 rows outside its two named bins meet 2 / 0.5 (worst
//! 1.0 / 0.047); the misses are the bins, a radius component exactly on an
//! integer and odd boxes at scale 150. The Shape Burst by its
//! `--judge-phase3` on the same take (ship rule (ii)): every existing
//! Stroke Gradient Shape Burst row fell (`sb_c` 17.19 / 14.33 → 1.21 /
//! 0.50, `sb_o` 4.69 / 2.88 → 1.44 / 0.78), its numbers in
//! `style_stroke_fill`. Diamond's described extent (`trunc`, as Radial)
//! KEEPS: 108 of its 144 held-out rows meet 2 / 0.5, worst 8 / 2.26. The fit
//! runner's docstring holds every table.
//!
//! The geometry, `t` and the ramps are Blood's (`blood/style_gradient.blood`); a fill, its stops and the field an effect
//! attached are held here.

use std::sync::Arc;

use crate::blood;
use crate::gradient_field::{self, ClassicBound};
use crate::style::{GradientFill, GradientStyle};
use crate::style_render::{unit_color, RenderContext, Shape};

/// A per-pixel `t` read instead of the box: a Shape Burst stroke's
/// (`style_stroke_fill`) or a gradient glow's (`style_glow_gradient`) —
/// `t × 65535` over a `w × h` grid whose pixel (0, 0) sits at LAYER pixel
/// `origin`. Built once per effect and shared by its contributions (a Center
/// stroke's two halves read the same field); a pixel off the grid reads 0.
pub(crate) struct BurstField {
    pub origin: (i64, i64),
    pub w: u32,
    pub h: u32,
    pub t: Arc<[u16]>,
}

/// A layer on its canvas, as Blood's `gradient_box` reads it; `bounds` only where `bounded` is 1.
#[repr(C)]
pub(crate) struct Placement {
    bounds: [i64; 4],
    bounded: u32,
    layer: [u32; 2],
    canvas: [u32; 2],
    offset: [i32; 2],
}

/// The box a `GradientFill` spans, in LAYER coordinates `(x, y, w, h)`:
/// with `align_with_layer` the bounding box of the layer's non-transparent
/// pixels (`Shape::bounds` — module doc; the buffer rect when there are
/// none), so a Move drag keeps the cached plane; else the canvas rect,
/// `(-offset.x, -offset.y, canvas.w, canvas.h)`, so the gradient stays put
/// on the canvas while the layer moves. The ONE mapping the stroke's
/// gradient fill and the gradient overlay share.
pub(crate) fn gradient_box(
    fill: &GradientFill,
    shape: &Shape,
    ctx: &RenderContext,
) -> (f32, f32, f32, f32) {
    let bounds = shape.bounds.unwrap_or_default();
    let on = Placement {
        bounds: bounds.into(),
        bounded: shape.bounds.is_some().into(),
        layer: [shape.lw, shape.lh],
        canvas: ctx.canvas.into(),
        offset: ctx.layer_offset.into(),
    };
    let mut out = [0.0; 4];
    blood::gradient_box(fill.align_with_layer, &[on], &mut out);
    out.into()
}

/// One stop as Blood reads it: [`crate::style::GradientStop`] with its colour in the caller's unit, up to four
/// components.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Stop {
    position: f32,
    opacity: f32,
    midpoint: f32,
    opacity_midpoint: f32,
    color: [f32; 4],
}

impl Stop {
    /// `fill`'s stop `i` with the colour `color`.
    fn of<const N: usize>(fill: &GradientFill, i: usize, color: [f32; N]) -> Self {
        const { assert!(N <= 4) };
        let stop = &fill.stops[i];
        let mut wide = [0.0; 4];
        wide[..N].copy_from_slice(&color);
        Stop {
            position: stop.position,
            opacity: stop.opacity,
            midpoint: stop.midpoint,
            opacity_midpoint: stop.opacity_midpoint,
            color: wide,
        }
    }

    /// Every stop of `fill`, stop `i` with the colour `color_of(i)`.
    pub(crate) fn colored<const N: usize>(
        fill: &GradientFill,
        color_of: impl Fn(usize) -> [f32; N],
    ) -> Vec<Stop> {
        (0..fill.stops.len())
            .map(|i| Stop::of(fill, i, color_of(i)))
            .collect()
    }

    /// Every stop of `fill`, its colour the authored one.
    pub(crate) fn authored(fill: &GradientFill) -> Vec<Stop> {
        Stop::colored(fill, |i| unit_color(fill.stops[i].color))
    }
}

/// A sampler's numbers as Blood holds them (`blood/style_gradient.blood`'s `Sampler`).
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Numbers {
    style: u32,
    reverse: u32,
    dither: u32,
    /// Where the Classic term runs (module doc, Smoothness): 0 `Unbounded`
    /// from [`GradientSampler::new`], 1 `Bracket` through
    /// [`GradientSampler::with_classic_bound`] on a Gradient Fill layer only.
    bracket: u32,
    /// Half a code of the depth the ink is resolved at: 255 from
    /// [`GradientSampler::new`], 65535 through [`GradientSampler::with_dither_divisor`].
    dither_divisor: f32,
    smoothness: f32,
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
    burst: u32,
    field_w: u32,
    field_h: u32,
    pad: u32,
    field_origin: [i64; 2],
}

/// A gradient fill over one box, with the per-box trigonometry done once:
/// `PlaneColor::Gradient` samples it per pixel on every composite, and a
/// sine and cosine per pixel would be most of that cost on a large layer.
#[derive(Clone)]
pub(crate) struct GradientSampler {
    pub fill: GradientFill,
    numbers: Numbers,
    /// A Shape Burst stroke's or a gradient glow's field
    /// ([`Self::with_burst`]); `None` otherwise.
    burst: Option<Arc<BurstField>>,
}

impl GradientSampler {
    /// `fill` over the box `(bx, by, bw, bh)`.
    pub(crate) fn new(fill: &GradientFill, bx: f32, by: f32, bw: f32, bh: f32) -> Self {
        let mut numbers = Numbers::default();
        blood::gradient_sampler(
            fill.style as u32,
            fill.angle,
            fill.scale,
            &[bx, by, bw, bh],
            &mut numbers,
        );
        numbers.dither = fill.dither.into();
        GradientSampler {
            fill: fill.clone(),
            numbers,
            burst: None,
        }
    }

    /// The field this sampler reads, as Blood takes it: nothing without one.
    pub(crate) fn field(&self) -> &[u16] {
        self.burst.as_deref().map_or(&[], |field| &field.t)
    }

    /// The numbers under the fill as it stands, which a cached plane's re-stamp
    /// replaces whole (`style_reuse::regraded`).
    pub(crate) fn numbers(&self) -> [Numbers; 1] {
        [Numbers {
            style: self.fill.style as u32,
            reverse: self.fill.reverse.into(),
            smoothness: self.fill.smoothness,
            ..self.numbers
        }]
    }

    /// This sampler with its Classic term held by `bound` (module doc,
    /// Smoothness): the Gradient Fill layer's `artwork_render` and
    /// `cmyk_artwork_render` pass [`fill_bound`]'s, every other caller keeps
    /// [`Self::new`]'s `Unbounded`.
    pub(crate) fn with_classic_bound(mut self, bound: ClassicBound) -> Self {
        self.numbers.bracket = (bound == ClassicBound::Bracket).into();
        self
    }

    /// This sampler reading an effect's `field` (module doc).
    pub(crate) fn with_burst(mut self, field: Arc<BurstField>) -> Self {
        self.numbers.burst = 1;
        self.numbers.field_w = field.w;
        self.numbers.field_h = field.h;
        self.numbers.field_origin = field.origin.into();
        self.burst = Some(field);
        self
    }

    /// The field this sampler reads, if any (the cache inventory
    /// records it, `resources_cache`).
    pub(crate) fn burst(&self) -> Option<&Arc<BurstField>> {
        self.burst.as_ref()
    }

    /// This sampler dithering by half a code of `divisor` (module doc): set
    /// where the ink is resolved, never stored in a cached plane.
    pub(crate) fn with_dither_divisor(mut self, divisor: f32) -> Self {
        self.numbers.dither_divisor = divisor;
        self
    }

    /// This sampler with every stop colour mapped through `f` — how an
    /// AUTHORED gradient reaches the document's colour space at composite
    /// time (`style_composite`). Only the stops change: the box, the angle
    /// and the trigonometry are geometry, so the clone is a stop list.
    ///
    /// Mapping the STOPS rather than each sampled colour means the ramp is
    /// interpolated in the document's space, which is the space everything
    /// else about the effect is composited in, and costs one conversion per
    /// stop instead of one per pixel.
    pub(crate) fn mapping_colors(&self, f: impl Fn([u8; 3]) -> [u8; 3]) -> Self {
        let mut out = self.clone();
        for stop in &mut out.fill.stops {
            stop.color = f(stop.color);
        }
        out
    }

    /// The gradient parameter `t` in [0, 1] at `(x, y)` (a pixel centre in
    /// the box's coordinates). With centre `c`, angle `a` and `u`/`v` the
    /// coordinates rotated by `a`: diamond `2 (|u| + |v|) / (max(bw, bh)
    /// scale)`. Linear, Reflected, Angle and Radial sample the pixel's
    /// top-left corner, `(x - 0.5, y - 0.5)` (module doc), `u` its projection:
    /// radial `2 |p - ci| / radial_extent` from the integer centre `ci`
    /// (Blood's `radial_extent`); linear `0.5 + u / line_extent`; reflected
    /// `|2u / line_extent|`; angle `((a - atan2(-(y - cy), x - cx)) mod 2pi)
    /// / 2pi`, clockwise on screen from `a`. So at angle 0 a linear gradient
    /// runs left to right, at 90 bottom to top (y-down).
    /// An attached field ([`Self::with_burst`]) is read at `(⌊x⌋, ⌊y⌋)`
    /// whatever the style; Shape Burst without one reads 0. Dither then adds its
    /// threshold (module doc). Clamped, then `1 - t` when `reverse`.
    pub(crate) fn t(&self, x: f32, y: f32) -> f32 {
        let mut out = 0.0;
        blood::gradient_t(&self.numbers(), self.field(), x, y, &mut out);
        out
    }

    /// The colours of pixels from `(lx, ly)` on along the row, `step` apart, each at its centre, `color_of` the stops': [`Self::color_with`] of [`Self::t`],
    /// in one call.
    pub(crate) fn run(
        &self,
        lx: i64,
        ly: i64,
        step: i64,
        color_of: impl Fn(usize) -> [f32; 3],
        out: &mut [[f32; 3]],
    ) {
        let stops = Stop::colored(&self.fill, color_of);
        blood::gradient_sampler_row(&self.numbers(), &stops, self.field(), lx, ly, step, out);
    }

    /// The straight colour and opacity of this sampler's fill at `t`, stop
    /// `i`'s colour read from `color_of(i)` (`N` components, as
    /// [`gradient_color_with`]): the Classic ramp's colour
    /// (`gradient_field::classic_color`) where the style is identified
    /// (module doc), blended toward the linear one by the fill's Smoothness
    /// (`gradient_field::smooth_color`), else [`gradient_color_with`]'s
    /// linear one at any Smoothness. The opacity
    /// is linear in both. Every renderer's colour of a box gradient goes
    /// through here, under the sampler's bound ([`Self::with_classic_bound`]:
    /// a Gradient Fill layer's [`fill_bound`], every other caller unbounded);
    /// a fill's opacity and a legacy Gradient Map read
    /// [`gradient_color_with`] directly, and a `method: classic` or
    /// `"perceptual"` map `gradient_field::smooth_color` with its bracket
    /// bound.
    pub(crate) fn color_with<const N: usize>(
        &self,
        t: f32,
        color_of: impl Fn(usize) -> [f32; N],
    ) -> ([f32; N], f32) {
        shade(&self.fill, color_of, |stops, color, opacity| {
            blood::gradient_sampler_color(&self.numbers(), stops, t, color, opacity);
        })
    }
}

/// The colour and opacity `read` finds on `fill`'s stops, coloured by `color_of`, which is asked for each of them.
fn shade<const N: usize>(
    fill: &GradientFill,
    color_of: impl Fn(usize) -> [f32; N],
    read: impl FnOnce(&[Stop], &mut [f32], &mut f32),
) -> ([f32; N], f32) {
    let (mut color, mut opacity) = ([0.0; 4], 0.0);
    let stop = |i| Stop::of(fill, i, color_of(i));
    gradient_field::gathered(fill.stops.len(), Stop::default(), stop, |stops| {
        read(stops, &mut color, &mut opacity);
    });
    (std::array::from_fn(|c| color[c]), opacity)
}

/// The Classic bound a Gradient Fill LAYER of `style` takes (module doc,
/// Smoothness; `gradient_field`'s "The bracket bound"), the ONE home of the
/// choice: `Bracket` for Linear, Radial, Angle and Reflected, `Unbounded` for
/// Diamond (whose ramp stays linear) and the Shape Burst (a stroke's only).
pub(crate) fn fill_bound(style: GradientStyle) -> ClassicBound {
    let mut bracket = false;
    blood::gradient_fill_bound(style as u32, &mut bracket);
    if bracket {
        ClassicBound::Bracket
    } else {
        ClassicBound::Unbounded
    }
}

/// The straight RGB and opacity of `fill` at `t`: linear between the two
/// bracketing stops (stops are sorted by position; of two at the same
/// position the later one wins past it) at the fraction remapped through the
/// left stop's colour and opacity midpoints (module doc), clamped to the end
/// stops.
pub(crate) fn gradient_color(fill: &GradientFill, t: f32) -> ([f32; 3], f32) {
    gradient_color_with(fill, t, |i| unit_color(fill.stops[i].color))
}

/// [`gradient_color`] with stop `i`'s colour read from `color_of(i)` — the ONE
/// interpolation, which a 32-bit float document runs over its stops already
/// carried into LINEAR light (`style_float`: measured against
/// Photoshop, a 32-bit gradient interpolates between linear stops) and a
/// CMYK document over its stops' INK, four components (#1,
/// `cmyk_style_row`; take1's G-INK). Generic over the component count `N`;
/// `N = 3` is the RGB arithmetic statement for statement.
pub(crate) fn gradient_color_with<const N: usize>(
    fill: &GradientFill,
    t: f32,
    color_of: impl Fn(usize) -> [f32; N],
) -> ([f32; N], f32) {
    shade(fill, color_of, |stops, color, opacity| {
        blood::gradient_color(stops, t, color, opacity);
    })
}
