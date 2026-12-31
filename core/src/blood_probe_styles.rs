//! The layer styles' planes, for `core/tests/blood_{style_planes,style_gradient,style_bevel}.rs`: each under plain types,
//! with a job as its control, and what an answer hides.

use std::sync::Arc;

use crate::blend::BlendKind;
use crate::blood;
use crate::gradient_field::ClassicBound;
use crate::job_control::{DrJobControl, JobContext};
use crate::pattern_tile::PatternSampler;
use crate::style::{
    BevelStyle, BevelTechnique, BlendIf, Contour, GlobalLight, GradientFill, GradientStyle,
    StrokePosition,
};
use crate::style_gradient::{self, BurstField, GradientSampler, Stop};
use crate::style_matte::{self, LawBand, Matte, MatteRange};
use crate::style_render::{RenderContext, Shape};
use crate::{style_bevel_chisel as chisel, style_bevel_smooth as smooth};
use crate::{style_blend_if, style_inside_layer};
use crate::{style_plane_ops as planes, style_stroke_fill};

type Size = (u32, u32);

/// [`Matte`]'s ratio, whether its range is Scale, and its γ.
pub type Member = (f32, bool, f32);

pub fn blur_reach(sigma: f32) -> u32 {
    planes::blur_reach(sigma)
}

pub fn spread_split(size: f32, spread: f32) -> (f32, f32) {
    planes::spread_split(size, spread)
}

pub fn light_offset(angle: f32, distance: f32) -> (i32, i32) {
    planes::light_offset(angle, distance)
}

/// The plane dilated by `px`, or eroded.
pub fn grow(
    plane: &[u8],
    size: Size,
    px: f32,
    outward: bool,
    control: &DrJobControl,
) -> Result<Vec<u8>, String> {
    let (mut out, job) = (plane.to_vec(), JobContext::new(control));
    let host = blood::host(&job);
    blood::finished(blood::grow_plane(
        &mut out, size.0, size.1, px, outward, host,
    ))?;
    Ok(out)
}

pub fn shift(plane: &[u8], size: Size, by: (i32, i32), fill: u8) -> Vec<u8> {
    let mut out = vec![0; plane.len()];
    blood::shift_plane(plane, size.0, size.1, by.0, by.1, fill, &mut out);
    out
}

/// `a` less `b`, and `a` inverted.
pub fn subtract_invert(a: &[u8], b: &[u8]) -> [Vec<u8>; 2] {
    let mut out = [a.to_vec(), a.to_vec()];
    blood::subtract_planes(&mut out[0], b);
    blood::invert_plane(&mut out[1]);
    out
}

pub fn stroke_band(
    coverage: &[u8],
    (w, h): Size,
    px: f32,
    outside: bool,
    control: &DrJobControl,
) -> Result<Vec<u8>, String> {
    let job = JobContext::new(control);
    if outside {
        planes::outside_stroke_band(coverage, w, h, px, job)
    } else {
        planes::inside_stroke_band(coverage, w, h, px, job)
    }
}

pub fn has_partial(u: &[u8]) -> bool {
    let mut out = false;
    blood::has_partial(u, &mut out);
    out
}

/// The anti-aliased band's two terms.
pub fn aa_band(
    u: &[u8],
    (w, h): Size,
    n: f32,
    control: &DrJobControl,
) -> Result<[Vec<u8>; 2], String> {
    let [mut full, mut partial] = [vec![0; u.len()], vec![0; u.len()]];
    let job = JobContext::new(control);
    let host = blood::host(&job);
    match blood::aa_band(u, w, h, n, &mut full, &mut partial, host) {
        3 => return Err("internal error: anti-aliased band plane size".into()),
        answer => blood::finished(answer)?,
    }
    Ok([full, partial])
}

/// Whether the law applies, its band and width, and its reach.
pub fn law(size: f32, choke: f32) -> (bool, (u32, u32), u32) {
    (
        style_matte::law_applies(size, choke),
        style_matte::law_split(size, choke),
        style_matte::law_reach(size, choke),
    )
}

pub fn law_matte(
    u: &[u8],
    (w, h): Size,
    (size, spread): (f32, f32),
    binarized: bool,
    control: &DrJobControl,
) -> Result<Vec<f64>, String> {
    let band = if binarized {
        LawBand::Binarized
    } else {
        LawBand::AntiAliased
    };
    style_matte::law_matte_with_job(u, w, h, size, spread, band, JobContext::new(control))
}

pub fn law_bytes(m: &[f64]) -> Vec<u8> {
    let mut out = vec![0; m.len()];
    blood::law_bytes(m, &mut out);
    out
}

fn matte((ratio, scaled, gamma): Member) -> Matte {
    let range = if scaled {
        MatteRange::Scale
    } else {
        MatteRange::None
    };
    Matte {
        ratio,
        range,
        gamma,
    }
}

pub fn matte_split(member: Member, size: f32, spread: f32) -> (f32, f32) {
    matte(member).split(size, spread)
}

pub fn matte_blur(
    member: Member,
    plane: &[u8],
    (w, h): Size,
    sigma: f32,
    control: &DrJobControl,
) -> Result<Vec<u8>, String> {
    let mut out = plane.to_vec();
    let ((ratio, scaled, gamma), mut len) = (member, 0);
    blood::matte_field_len(ratio, scaled, gamma, sigma, plane.len(), &mut len);
    let (mut field, job) = (vec![0.0; len], JobContext::new(control));
    let host = blood::host(&job);
    blood::finished(blood::matte_blur(
        ratio, scaled, gamma, &mut out, w, h, sigma, &mut field, host,
    ))?;
    Ok(out)
}

/// The grain of a layer pixel, and what it makes of `v`.
pub fn noise_value(v: u8, amount: f32, stream: u64, at: (i64, i64)) -> (f32, u8) {
    let (mut unit, mut out) = (0.0, 0);
    blood::noise_value(v, amount, stream, at.0, at.1, &mut unit, &mut out);
    (unit, out)
}

/// The noise pass, or with `below` (a contour's table and the cap) the fused one.
#[allow(clippy::type_complexity)]
pub fn noise(
    plane: &[u8],
    w: u32,
    origin: (i64, i64),
    (amount, stream): (f32, u64),
    below: Option<(Option<&[u8; 256]>, &[u8; 256])>,
    control: &DrJobControl,
) -> Result<Vec<u8>, String> {
    let (mut out, job) = (plane.to_vec(), JobContext::new(control));
    let (map, cap): (&[u8], &[u8]) = match below {
        None => (&[], &[]),
        Some((map, cap)) => (map.map_or(&[], |map| map), cap),
    };
    let ((x, y), host) = (origin, blood::host(&job));
    blood::finished(blood::apply_noise(
        &mut out, w, x, y, amount, stream, map, cap, host,
    ))?;
    Ok(out)
}

pub fn texture_heights(
    sampler: &PatternSampler,
    (w, h): Size,
    origin: (i64, i64),
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    let mut out = vec![0.0; w as usize * h as usize];
    let (placed, (x, y)) = ([sampler.placed()], origin);
    let texels = sampler.level.premultiplied.as_flattened();
    let job = JobContext::new(control);
    let host = blood::host(&job);
    blood::finished(blood::texture_heights(
        &placed, texels, w, h, x, y, &mut out, host,
    ))?;
    Ok(out)
}

pub fn mask_heights(t: &[f32], mask: &[u8]) -> Vec<f32> {
    let mut out = t.to_vec();
    blood::mask_heights(&mut out, mask);
    out
}

pub fn texture_gain(depth: f32, invert: bool, bevel_depth: f32, size: f32) -> f32 {
    let mut out = 0.0;
    blood::texture_gain(depth, invert, bevel_depth, size, &mut out);
    out
}

pub fn texture_slope(t: &[f32], (w, h): Size, at: (i64, i64), k: i64, gain: f32) -> (f32, f32) {
    let mut out = [0.0; 2];
    blood::texture_slope(t, w, h, at.0, at.1, k, gain, &mut out);
    out.into()
}

pub fn texture_shade(hx: f32, hy: f32, light: (f32, f32, f32)) -> f32 {
    let mut out = 0.0;
    blood::texture_shade(hx, hy, &<[f32; 3]>::from(light), &mut out);
    out
}

/// What a contour's tables are asked for.
#[derive(Clone, Copy, Debug)]
pub enum Table {
    Interior,
    Below(f64),
    Bevel,
}

pub fn contour_table(contour: &Contour, range: Option<f32>, table: Table) -> Option<[u8; 256]> {
    let (contour, range) = ([contour.into()], range.unwrap_or(f32::NAN));
    let (mut lut, mut found) = ([0; 256], false);
    match table {
        Table::Interior => {
            blood::contour_effect_lut(&contour, range, 0.0, &mut lut, &mut found);
        }
        Table::Below(cap) => {
            blood::contour_effect_lut(&contour, range, cap, &mut lut, &mut found);
        }
        Table::Bevel => {
            blood::contour_bevel_lut(&contour, range, &mut lut, &mut found);
        }
    }
    found.then_some(lut)
}

pub fn contour_cap(range: Option<f32>, cap: f64) -> [u8; 256] {
    let mut out = [0; 256];
    blood::contour_below_cap(range.unwrap_or(f32::NAN), cap, &mut out);
    out
}

/// The curve before a table rounds it.
pub fn contour_values(contour: &Contour) -> [f64; 256] {
    let mut out = [0.0; 256];
    blood::contour_values(&[contour.into()], &mut out);
    out
}

pub fn map_plane(
    plane: &[u8],
    w: u32,
    lut: &[u8; 256],
    support: Option<&[u8]>,
    control: &DrJobControl,
) -> Result<Vec<u8>, String> {
    let mut out = plane.to_vec();
    let job = JobContext::new(control);
    let (supported, host) = (support.is_some(), blood::host(&job));
    let support = support.unwrap_or(&[]);
    blood::finished(blood::contour_map_plane(
        &mut out, w, lut, supported, support, host,
    ))?;
    Ok(out)
}

pub fn map_unit_plane(
    plane: &[f32],
    w: u32,
    lut: &[u8; 256],
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    let mut out = plane.to_vec();
    let job = JobContext::new(control);
    let host = blood::host(&job);
    blood::finished(blood::contour_map_unit_plane(&mut out, w, lut, host))?;
    Ok(out)
}

pub fn read_lut(lut: &[u8; 256], at: f64) -> f64 {
    let mut out = 0.0;
    blood::contour_read_lut(lut, at, &mut out);
    out
}

pub fn map_gloss(d: f32, lut: &[u8; 256]) -> f32 {
    let mut out = 0.0;
    blood::contour_map_gloss(d, lut, &mut out);
    out
}

/// A glow's or a Shape Burst's field: its origin, its size and its codes.
#[derive(Clone, Debug)]
pub struct Field {
    pub origin: (i64, i64),
    pub size: Size,
    pub t: Vec<u16>,
}

/// A gradient over a box, as the renderers hold it.
pub struct Sampler(pub(crate) GradientSampler);

impl Sampler {
    /// `bracketed` takes the bound of a Gradient Fill layer (`fill_bound`).
    pub fn new(
        fill: &GradientFill,
        area: (f32, f32, f32, f32),
        divisor: f32,
        bracketed: bool,
        field: Option<&Field>,
    ) -> Self {
        let mut sampler =
            GradientSampler::new(fill, area.0, area.1, area.2, area.3).with_dither_divisor(divisor);
        if bracketed {
            sampler = sampler.with_classic_bound(style_gradient::fill_bound(fill.style));
        }
        if let Some(field) = field {
            sampler = sampler.with_burst(Arc::new(BurstField {
                origin: field.origin,
                w: field.size.0,
                h: field.size.1,
                t: Arc::from(field.t.as_slice()),
            }));
        }
        Sampler(sampler)
    }

    pub fn t(&self, x: f32, y: f32) -> f32 {
        self.0.t(x, y)
    }

    pub fn color<const N: usize>(&self, t: f32, stops: &[[f32; 4]]) -> ([f32; N], f32) {
        self.0
            .color_with(t, |i| std::array::from_fn(|c| stops[i][c]))
    }
}

/// Whether a Gradient Fill layer of `style` takes the bracket bound.
pub fn fill_bracket(style: GradientStyle) -> bool {
    style_gradient::fill_bound(style) == ClassicBound::Bracket
}

pub fn gradient_color<const N: usize>(
    fill: &GradientFill,
    t: f32,
    stops: &[[f32; 4]],
) -> ([f32; N], f32) {
    style_gradient::gradient_color_with(fill, t, |i| std::array::from_fn(|c| stops[i][c]))
}

pub fn authored_color(fill: &GradientFill, t: f32) -> ([f32; 3], f32) {
    style_gradient::gradient_color(fill, t)
}

/// A layer's content bounds and size, the canvas and the layer's offset on it.
#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub bounds: Option<(i64, i64, i64, i64)>,
    pub layer: Size,
    pub canvas: Size,
    pub offset: (i32, i32),
}

/// The box of a gradient, and a stroke's at `position` and `size`.
pub fn gradient_boxes(
    fill: &GradientFill,
    placed: Placed,
    position: StrokePosition,
    size: f32,
) -> [(f32, f32, f32, f32); 2] {
    let shape = Shape {
        lw: placed.layer.0,
        lh: placed.layer.1,
        w: 0,
        h: 0,
        origin: (0, 0),
        coverage: Vec::new(),
        bounds: placed.bounds,
    };
    let context = RenderContext {
        light: GlobalLight::default(),
        canvas: placed.canvas,
        layer_offset: placed.offset,
        lab_tiles: false,
    };
    let stroke = crate::style::Stroke {
        position,
        size,
        ..Default::default()
    };
    [
        style_gradient::gradient_box(fill, &shape, &context),
        style_stroke_fill::stroke_box(fill, &stroke, &shape, &context),
    ]
}

/// A plane value's parameter at a layer pixel: scattered, then smoothed.
pub fn glow_t(fill: &GradientFill, v: u8, jitter: f32, stream: u64, at: (i64, i64)) -> (f32, f32) {
    let (mut t, mut smoothed) = (0.0, 0.0);
    let stops = Stop::authored(fill);
    blood::glow_t(v, jitter, stream, at.0, at.1, &stops, &mut t, &mut smoothed);
    (t, smoothed)
}

/// A glow's ramp over a plane: the coverage it leaves and its field.
#[derive(Clone, Copy)]
pub struct Glow<'a> {
    pub plane: &'a [u8],
    pub source: Option<&'a [u8]>,
    pub w: u32,
    pub origin: (i64, i64),
    pub jitter: f32,
    pub stream: u64,
    /// The cap's `k`, and the plane it reads.
    pub cap: Option<(f64, Option<&'a [u8]>)>,
}

pub fn glow_ramp(
    fill: &GradientFill,
    glow: Glow<'_>,
    control: &DrJobControl,
) -> Result<(Vec<u8>, Vec<u16>), String> {
    let mut plane = glow.plane.to_vec();
    let mut field = vec![0; plane.len()];
    let (k, cap_plane) = glow.cap.unwrap_or_default();
    let job = JobContext::new(control);
    blood::finished(blood::glow_ramp_field(
        &mut plane,
        glow.source.unwrap_or(&[]),
        glow.w,
        glow.origin.0,
        glow.origin.1,
        &Stop::authored(fill),
        glow.jitter,
        glow.stream,
        glow.cap.is_some(),
        k,
        cap_plane.unwrap_or(&[]),
        &mut field,
        blood::host(&job),
    ))?;
    Ok((plane, field))
}

pub fn burst_t(
    coverage: &[u8],
    (w, h): Size,
    position: StrokePosition,
    size: f32,
    control: &DrJobControl,
) -> Result<Vec<u16>, String> {
    let job = JobContext::new(control);
    style_stroke_fill::burst_t(coverage, w, h, position, size, 1.0, job)
}

/// The Shape Burst's `t` at a distance, before it is a code.
pub fn burst_law(position: StrokePosition, size: f32, distance: f32, inside: bool) -> f32 {
    let mut out = 0.0;
    blood::burst_law(position as u32, size, distance, inside, &mut out);
    out
}

/// The weights at 8, 16 and 32 bits.
pub fn blend_if(range: &BlendIf, source: [f32; 3], under: [f32; 4]) -> [f32; 3] {
    let backdrop = [under[0], under[1], under[2]];
    [
        style_blend_if::source_weight(range, source, under),
        style_blend_if::source_weight_16(range, source, backdrop),
        style_blend_if::source_weight_float(range, source, backdrop),
    ]
}

pub fn blend_if_ink(range: &BlendIf, source: [f32; 4], under: [f32; 4], code_max: f32) -> f32 {
    style_blend_if::source_weight_ink(range, source, under, code_max)
}

pub fn blend_if_ramp(v: f32, knees: [f32; 4]) -> f32 {
    let mut out = 0.0;
    blood::blend_if_ramp(v, &knees, &mut out);
    out
}

/// What a bevel's numbers are asked from.
#[derive(Clone, Copy, Debug)]
pub struct Bevel {
    pub style: BevelStyle,
    pub technique: BevelTechnique,
    pub size: f32,
    pub soften: f32,
    pub depth: f32,
    pub altitude: f32,
}

/// Everything a bevel's laws answer without a plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BevelNumbers {
    pub smooth: bool,
    pub chisel: bool,
    pub width: u32,
    pub soften_width: u32,
    pub smooth_reach: u32,
    pub chisel_reach: u32,
    pub cut: Option<u32>,
    /// The Chisel's gain, by its bits.
    pub gain: u32,
}

/// The Chisel's gain.
fn facet_gain(b: Bevel) -> f32 {
    let mut out = 0.0;
    blood::bevel_facet_gain(
        b.style as u32,
        b.technique as u32,
        b.size,
        b.depth,
        &mut out,
    );
    out
}

pub fn bevel_numbers(b: Bevel) -> BevelNumbers {
    BevelNumbers {
        smooth: smooth::applies(b.style, b.technique),
        chisel: chisel::chisel_law_applies(b.style, b.technique),
        width: smooth::law_width(b.style, b.size),
        soften_width: smooth::pair_width(b.soften),
        smooth_reach: smooth::smooth_reach(b.style, b.size, b.soften),
        chisel_reach: chisel::chisel_law_reach(b.style, b.technique, b.size, b.soften),
        cut: smooth::outside_cut(b.style, b.technique, b.size, b.altitude),
        gain: facet_gain(b).to_bits(),
    }
}

pub fn cut_outside(
    d: &[f32],
    coverage: &[u8],
    (w, h): Size,
    n_out: u32,
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    let job = JobContext::new(control);
    smooth::cut_outside_with_job(d.to_vec(), coverage, w, h, n_out, job)
}

pub fn smooth_height(
    coverage: &[u8],
    (w, h): Size,
    style: BevelStyle,
    size: f32,
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    smooth::smooth_height_with_job(coverage, w, h, style, size, JobContext::new(control))
}

pub fn pillow_height(height: &[f32], coverage: &[u8]) -> Vec<f32> {
    smooth::pillow_height(height, coverage)
}

/// A bevel's slope gain, its light and whether its direction is down.
pub type Lit = (f32, (f32, f32, f32), bool);

pub fn smooth_shade(
    height: &[f32],
    texture: Option<(&[f32], f32)>,
    (w, h): Size,
    (gain, light, down): Lit,
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    let job = JobContext::new(control);
    let (t, tgain) = texture.unwrap_or((&[], 0.0));
    let mut out = vec![0.0; w as usize * h as usize];
    blood::finished(blood::bevel_smooth_shade(
        height,
        t,
        tgain,
        w,
        h,
        gain,
        &<[f32; 3]>::from(light),
        down,
        &mut out,
        blood::host(&job),
    ))?;
    Ok(out)
}

pub fn soften_shading(
    d: &[f32],
    (w, h): Size,
    soften: f32,
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    smooth::soften_shading_with_job(d.to_vec(), w, h, soften, JobContext::new(control))
}

pub fn facet_height(
    signed: &[f32],
    w: u32,
    style: BevelStyle,
    size: f32,
    control: &DrJobControl,
) -> Result<Vec<f32>, String> {
    let (mut out, job) = (vec![0.0; signed.len()], JobContext::new(control));
    let host = blood::host(&job);
    blood::finished(blood::bevel_facet_height(
        signed,
        w,
        style as u32,
        size,
        &mut out,
        host,
    ))?;
    Ok(out)
}

pub fn inside_applies(mode: crate::blend::BlendMode, adjusted: bool) -> bool {
    style_inside_layer::inside_layer_applies(mode, adjusted)
}

/// `[a, sa]` of a run of pixels, `a` 0 off the ring.
pub fn inside_weights(shape: &[u8], coverage: &[u8], scale: f32) -> Vec<[f32; 2]> {
    let mut out = vec![[0.0; 2]; shape.len()];
    blood::inside_layer_weights(shape, coverage, scale, &mut out);
    out
}

pub fn open_inside<const N: usize>(t0: [f32; N], now: [f32; N], a: f32, clamp: bool) -> [f32; N] {
    style_inside_layer::open_inside(t0, now, a, clamp)
}

pub fn land_inside<const N: usize>(
    now: [f32; N],
    open: [f32; N],
    shadowed: [f32; N],
    a: f32,
    clamp: bool,
) -> [f32; N] {
    style_inside_layer::land_inside(now, open, shadowed, a, clamp)
}

/// One pixel of the ring; `on` is `[a, sa]`.
#[allow(clippy::too_many_arguments)]
pub fn shadow_inside(
    now: [f32; 4],
    t0: [f32; 4],
    on: [f32; 2],
    cs: [f32; 3],
    kind: BlendKind,
    clamp: bool,
    (x, y): (i64, i64),
) -> [f32; 4] {
    let mut out = [now];
    blood::shadow_inside(&mut out, &[t0], &on, &cs, kind.code(), clamp, x, y);
    out[0]
}
