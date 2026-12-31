//! KERNEL: one STYLED CMYK record onto an ink row (#1, the styles batch) —
//! a raster, an isolated group or an adjustment carrying
//! layer effects, a Blend If, knockout or Blend Interior Effects as Group,
//! composited into one row of straight f32 ink by `cmyk_stack` (its adapter
//! is `cmyk_style`).
//!
//! Nothing here is new pixel math. The MASTER COPIES are the RGB styled
//! paths, restated on the row and on ink, statement for statement:
//! `style_composite::composite_direct_into` / `composite_package_into` (the
//! order, the package, the inside band — `replace_under_band_sample`),
//! `style_knockout::composite_interior_unit_into` (D3's unit, D6's grouped
//! interiors) and its typed twin `precision_style_knockout`. The ink
//! substitutions are the CMYK document's decisions: a contribution, the
//! layer's pixels and a finished buffer meet the row through
//! `cmyk_composite::over_mode` (a blend mode on `L = 1 − ink`, Photoshop
//! take1's E-L for every effect), a contribution's effective alpha is
//! `style_composite::contribution_alpha`, the premultiplied mix is
//! `style_composite::mix_premultiplied_planes` on five planes, a gradient's
//! ink is `GradientSampler::color_with` over the stops' INK (G-INK)
//! and a Blend If weight is `style_blend_if::source_weight_ink` (the rule
//! fitted to Photoshop, on the codes of the document's depth: `code_max`).
//!
//! The order inside one record (D3), per row:
//!
//! 1. the Blend If UNDERLYING: the row as it stood before anything of the
//!    record drew (the record's own Below effects are not under it);
//! 2. the Below contributions onto the row, each with its own mode and
//!    `sa = contribution_alpha × opacity`;
//! 3. `B0` under an inside band: the row after the Below group, or under a
//!    knockout the backdrop the record punches to; and `T0` under an Inner
//!    Shadow, the row after the Below group itself (never the knockout's
//!    backdrop), unless the record is in Dissolve or an adjustment;
//! 4. the INTERIOR UNIT: with no knockout and nothing grouped, the pixels
//!    straight onto the row through the record's mode at `alpha × mask ×
//!    fill × weight × opacity` (a clip base: its pixels and members into a
//!    buffer, each member with the footprint frozen (`clip_unit`), then the buffer through
//!    the mode). Under a knockout or grouped interiors (D3, D6), the unit
//!    `U` (pixels at Normal, members, grouped contributions with the alpha
//!    restored) meets `B0` once: `K = over_mode(B0, U, q, M)`, `q =
//!    fill·min(1, U.a / s)`, `out = mix(row, K, s·opacity)`, `s = alpha ×
//!    mask` — with `B0 = row` this IS step 4's plain statement;
//! 5. the remaining Interior contributions, the inside band REPLACING what
//!    lies under it (`lerp(X, over(B0, band), band/shape)`) and the Inner
//!    Shadow composited inside the record on its partial-alpha ring
//!    (`style_inside_layer`, the master, on five planes: `X = T0 + (row −
//!    T0) / a`, the row becoming `row + a · (over(X, ink) − X)`).
//!
//! At layer opacity < 1 with planes and a mode other than Dissolve the record
//! is the PACKAGE: steps 1–5 at opacity 1 on a copy of the row, mixed back at
//! the opacity over the window the record can touch.
//!
//! A styled ADJUSTMENT ([`StyledInk::tone`] set) has no pixels: its shape is
//! the opaque frame under its mask (S-MASK), and step 4 is its INTERIOR —
//! `precision_style_adjustment::Adjusted16::interior_into` (the master,
//! with `style_adjustment`'s byte twin) statement for statement on ink: each
//! sample with alpha adjusted in place by `cmyk_composite::tone_mix_mode` at
//! `k = mask × fill × weight × scale`, alpha kept, This Layer reading the
//! adjusted ink (POST: after the Below group). With clip members the unit
//! holds the members only, frozen to the footprint, laid over each adjusted
//! sample and mixed back at the opacity. A routed pass (knockout or grouped)
//! composites the row after the Below group adjusted at `k = 1` under Normal,
//! at its own alpha (`Adjusted16::interior_frame`).
//!
//! Each step's loop over the row is Blood's (`blood/cmyk_style_row.blood`), and so are the colours. The order of the steps
//! is here: between two of them the record's clip members, its adjustment and its pixels, a document's, are asked for.

use crate::blend::BlendMode;
use crate::blood;
use crate::clip_unit::{unit_fill, ClipStep};
use crate::cmyk_adjust::CmykAdjustment;
use crate::cmyk_composite::InkPixel;
use crate::pattern_tile::{InkSampler, Placed};
use crate::style_blend_if::{ranges, RangeRecord};
use crate::style_composite::{outer_half, Landing, ShapePlane};
use crate::style_effects::EffectKind;
use crate::style_gradient::{GradientSampler, Numbers, Stop};
use crate::style_inside_layer::inside_layer_applies;
use crate::style_knockout::is_grouped_interior;
use crate::style_model::{BlendIf, Knockout};
use crate::style_render::{Contribution, RenderedEffects, Shape};

/// Transparent: what a knockout punches to with no backdrop (D4).
const TRANSPARENT: InkPixel = [0.0; 5];

/// One contribution's colour in INK, resolved once per render: a solid ink,
/// a gradient's sampler with one ink per stop, or a pattern's placed ink
/// level (`cmyk_style::effect_inks`).
#[derive(Clone)]
pub(crate) enum InkColor {
    Solid([f32; 4]),
    Gradient(GradientSampler, Vec<[f32; 4]>),
    Pattern(InkSampler),
}

/// An [`InkColor`] as Blood takes it, each part it lacks empty.
struct Paint<'a> {
    solid: [f32; 4],
    sampler: Vec<Numbers>,
    field: &'a [u16],
    stops: Vec<Stop>,
    level: Vec<Placed>,
    texels: &'a [f32],
}

impl<'a> From<&'a InkColor> for Paint<'a> {
    fn from(ink: &'a InkColor) -> Self {
        let mut paint = Paint {
            solid: [0.0; 4],
            sampler: Vec::new(),
            field: &[],
            stops: Vec::new(),
            level: Vec::new(),
            texels: &[],
        };
        match ink {
            InkColor::Solid(ink) => paint.solid = *ink,
            InkColor::Gradient(sampler, stops) => {
                paint.sampler = sampler.numbers().to_vec();
                paint.field = sampler.field();
                paint.stops = Stop::colored(&sampler.fill, |i| stops[i]);
            }
            InkColor::Pattern(sampler) => {
                paint.level = vec![sampler.placed()];
                paint.texels = sampler.level.premultiplied.as_flattened();
            }
        }
        paint
    }
}

/// A styled CMYK adjustment's interior: its tone at the document's depth.
pub(crate) struct InkTone {
    pub kernel: CmykAdjustment,
    /// 8 or 16, the depth `CmykAdjustment::apply` reads.
    pub depth_bits: u32,
}

/// One styled record as the row compositor reads it. `below` and
/// `interior` are parallel to `planes`' two lists.
pub(crate) struct StyledInk {
    pub planes: Option<RenderedEffects>,
    pub below: Vec<InkColor>,
    pub interior: Vec<InkColor>,
    /// Fill Opacity, sanitized.
    pub fill: f32,
    /// What a Below stroke band divides by (`contribution_alpha`, #2): the
    /// adapter's `style_composite::occluding_fill`.
    pub occluding_fill: f32,
    /// Layer opacity, sanitized.
    pub opacity: f32,
    pub mode: BlendMode,
    pub blend_if: Option<BlendIf>,
    pub knockout: Knockout,
    /// D6: Blend Interior Effects as Group with a grouped contribution
    /// rendered (`style_knockout::grouped_interior`).
    pub grouped: bool,
    /// The document's code range, 255 at 8 bits and 65535 at 16: the codes a
    /// Blend If ramp reads (`style_blend_if::source_weight_ink`).
    pub code_max: f32,
    /// A styled adjustment's interior (module doc); `None` for a raster or a
    /// group.
    pub tone: Option<InkTone>,
}

/// The layer's own pixel at a canvas position: `(ink, alpha, mask
/// coverage)`, `None` outside the layer.
pub(crate) type PixelAt<'a> = dyn Fn(i64, i64) -> Option<([f32; 4], f32, f32)> + 'a;

/// A styled clip base's members: `(count, render)`, `render(i, row)`
/// composites member `i` onto the unit row (its own knockout environment is
/// the caller's, D4); the kernel clamps the row to the footprint after each.
pub(crate) type MembersRow<'a> = Option<(usize, &'a mut dyn FnMut(usize, &mut [InkPixel]))>;

/// The row cursor every pass shares.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct RowAt {
    y: i64,
    x0: i64,
    /// Canvas columns between buffer indices (1 but for a reduced-resolution
    /// region render, `cmyk_stack::CmykStack::row_strided`).
    step: i64,
    origin: [i32; 2],
}

/// [`PixelAt`]'s answer for one sample of the row, as Blood takes it; `present` 0 for `None`.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct LayerPixel {
    ink: [f32; 4],
    alpha: f32,
    coverage: f32,
    present: u32,
}

/// What every pass of one record over one row reads.
struct Pass<'a> {
    at: [RowAt; 1],
    styled: &'a StyledInk,
    /// The knockout backdrop row; nothing for a transparent one.
    b0: &'a [InkPixel],
    /// The record's own pixels along the row.
    pixels: Vec<LayerPixel>,
    ranges: &'a [RangeRecord],
}

/// Composites `styled` onto `acc` (canvas row `y`, columns `x0 + k·step`), the
/// record's pixels read through `pixel`; `b0` is the knockout backdrop row
/// (`None` = transparent) the record punches to under `Knockout::Shallow` or
/// `Deep`; `origin` is the canvas pixel of the record's layer pixel (0, 0).
/// `scratch` holds the row buffers (module doc).
#[allow(clippy::too_many_arguments)]
pub(crate) fn composite_styled_row(
    acc: &mut [InkPixel],
    b0: Option<&[InkPixel]>,
    y: i64,
    x0: i64,
    step: i64,
    origin: (i32, i32),
    styled: &StyledInk,
    pixel: &PixelAt<'_>,
    members: MembersRow<'_>,
    scratch: &mut Vec<InkPixel>,
) {
    let n = acc.len();
    if n == 0 {
        return;
    }
    let step = step.max(1);
    let pixels = (0..n)
        .map(|k| match pixel(x0 + k as i64 * step, y) {
            Some((ink, alpha, coverage)) => LayerPixel {
                ink,
                alpha,
                coverage,
                present: 1,
            },
            None => LayerPixel::default(),
        })
        .collect();
    let blend_if = styled.blend_if.as_ref().map(ranges);
    let pass = Pass {
        at: [RowAt {
            y,
            x0,
            step,
            origin: origin.into(),
        }],
        styled,
        b0: b0.unwrap_or(&[]),
        pixels,
        ranges: blend_if.as_ref().map_or(&[], |(of, count)| &of[..*count]),
    };
    scratch.clear();
    scratch.resize(n * 6, TRANSPARENT);
    let (package, rest) = scratch.split_at_mut(n);
    match styled.planes.as_ref() {
        Some(planes) if styled.opacity < 1.0 && styled.mode != BlendMode::Dissolve => {
            package.copy_from_slice(acc);
            direct(package, pass, 1.0, members, rest);
            // Over the window the record can touch (`style_composite::affected_window`).
            let shifts: Vec<[i32; 2]> = planes.below.iter().map(|c| c.shift.into()).collect();
            let at = RowAt {
                y,
                x0,
                step,
                origin: origin.into(),
            };
            let on = [(&planes.shape).into()];
            blood::ink_land_package(acc, package, &[at], &on, &shifts, styled.opacity);
        }
        _ => direct(acc, pass, styled.opacity, members, rest),
    }
}

/// Steps 1–5 of the module doc straight onto `t` at `opacity`.
fn direct(
    t: &mut [InkPixel],
    mut pass: Pass<'_>,
    opacity: f32,
    members: MembersRow<'_>,
    scratch: &mut [InkPixel],
) {
    let (styled, n) = (pass.styled, t.len());
    let (under, rest) = scratch.split_at_mut(n);
    let (band_b0, rest) = rest.split_at_mut(n);
    let (ring_t0, rest) = rest.split_at_mut(n);
    let (unit, alphas) = rest.split_at_mut(n);
    let punched = styled.knockout != Knockout::None;
    // 1. The Blend If underlying.
    if styled.blend_if.is_some() {
        under.copy_from_slice(t);
    }
    // 2. Below.
    if let Some(planes) = styled.planes.as_ref() {
        for (c, ink) in planes.below.iter().zip(&styled.below) {
            pass.contribution(t, &planes.shape, c, ink, c.opacity * opacity, Onto::Row);
        }
    }
    // 3. B0 under the inside bands (one row, shared by every stacked band).
    let bands = styled
        .planes
        .as_ref()
        .map(|p| p.inside_bands())
        .unwrap_or_default();
    if !bands.is_empty() {
        blood::ink_backdrop_row(t, punched, pass.b0, band_b0);
    }
    // ... and T0 under the Inner Shadow's ring, the row itself.
    let inside = inside_layer_applies(styled.mode, styled.tone.is_some())
        && styled
            .planes
            .as_ref()
            .is_some_and(|p| p.interior.iter().any(|c| c.kind == EffectKind::InnerShadow));
    if inside {
        ring_t0.copy_from_slice(t);
    }
    // 4. The interior unit.
    let routed = punched || styled.grouped;
    if let Some(tone) = styled.tone.as_ref() {
        if routed {
            // The row after the Below group adjusted at `k = 1` under Normal,
            // at its own alpha (`Adjusted16::interior_frame`).
            let adjusted = adjusted_inks(t, &[], tone, (1.0, 1.0), false);
            blood::ink_routed_pixels(t, &adjusted, &mut pass.pixels);
            unit_pass(t, &pass, opacity, members, under, unit, alphas);
        } else {
            tone_interior(t, &pass, tone, opacity, members, under, unit);
        }
    } else if routed {
        unit_pass(t, &pass, opacity, members, under, unit, alphas);
    } else if let Some((count, render)) = members {
        // CL3 (`clip_unit::unit_fill`): an opened unit takes the base at
        // Fill 1 and lands with the Fill.
        let (fill_in, fill_out) = unit_fill(styled.fill, count > 0);
        unit.fill(TRANSPARENT);
        pass.pixels_row(unit, fill_in, under, BlendMode::Normal, 1.0);
        pass.clip_members(unit, count, render);
        let mode = styled.mode.to_c();
        blood::ink_land_unit(t, &pass.at, unit, fill_out, opacity, mode);
    } else {
        pass.pixels_row(t, styled.fill, under, styled.mode, opacity);
    }
    // 5. The remaining interior contributions.
    if let Some(planes) = styled.planes.as_ref() {
        for (j, (c, ink)) in planes.interior.iter().zip(&styled.interior).enumerate() {
            if styled.grouped && is_grouped_interior(c.kind) {
                continue;
            }
            let onto = if bands.contains(&j) {
                Onto::Band {
                    b0: band_b0,
                    outer: outer_half(planes, c, styled.knockout),
                }
            } else if inside && c.kind == EffectKind::InnerShadow {
                Onto::Inside { t0: ring_t0 }
            } else {
                Onto::Row
            };
            pass.contribution(t, &planes.shape, c, ink, c.opacity * opacity, onto);
        }
    }
}

/// The inks of the samples `tone` reaches, adjusted, in the row's order (Blood's `tone_inks`, which says which they are);
/// `(fill, opacity)` are the pass's.
fn adjusted_inks(
    t: &[InkPixel],
    pixels: &[LayerPixel],
    tone: &InkTone,
    (fill, opacity): (f32, f32),
    members: bool,
) -> Vec<[f32; 4]> {
    let (mut inks, mut count) = (vec![[0.0; 4]; t.len()], 0);
    blood::ink_tone_inks(t, pixels, fill, opacity, members, &mut inks, &mut count);
    inks.truncate(count);
    tone.kernel.apply_run(&mut inks, tone.depth_bits);
    inks
}

/// Step 4 of a styled ADJUSTMENT (module doc):
/// `precision_style_adjustment::Adjusted16::interior_into`, the master, on
/// ink — each sample with alpha adjusted in place by `tone_mix_mode` at `k =
/// mask × fill × weight × scale`, alpha kept, the weight reading the adjusted
/// ink against the underlying row. Without `members` `scale` is `opacity`;
/// with them it is 1, the unit (the members only, frozen to the footprint)
/// is laid over each adjusted sample through the mode and the result mixes
/// back toward the sample before the step at `opacity`.
fn tone_interior(
    t: &mut [InkPixel],
    pass: &Pass<'_>,
    tone: &InkTone,
    opacity: f32,
    members: MembersRow<'_>,
    under: &[InkPixel],
    unit: &mut [InkPixel],
) {
    let styled = pass.styled;
    let has_members = members.is_some();
    if let Some((count, render)) = members {
        // No base pixels in it.
        unit.fill(TRANSPARENT);
        pass.clip_members(unit, count, render);
    }
    let adjusted = adjusted_inks(t, &pass.pixels, tone, (styled.fill, opacity), has_members);
    blood::ink_tone_interior(
        t,
        &pass.at,
        &pass.pixels,
        &adjusted,
        pass.ranges,
        under,
        styled.code_max,
        styled.fill,
        opacity,
        styled.mode.to_c(),
        if has_members { unit } else { &[] },
    );
}

/// D3's unit pass (`style_knockout::composite_interior_unit_into`, the
/// master): the pixels at Normal into `unit` (fill 1 when grouped, D6, or
/// opened by a visible member over a record's own pixels, `clip_unit`'s
/// CL3; a toned frame keeps its Fill),
/// the clip members onto it with its alpha frozen relative to the footprint
/// (`clip_unit`, #2), the grouped contributions with
/// the unit's alpha restored after each, then per pixel `K =
/// over_mode(B0, U, q, M)` mixed into `t` by the shape × opacity.
fn unit_pass(
    t: &mut [InkPixel],
    pass: &Pass<'_>,
    opacity: f32,
    members: MembersRow<'_>,
    under: &[InkPixel],
    unit: &mut [InkPixel],
    alphas: &mut [InkPixel],
) {
    let styled = pass.styled;
    // D6 and CL3 (`clip_unit::unit_fill`): with the grouped interiors or a
    // visible member over the record's own pixels inside the unit the pixels
    // enter at Fill 1 and the Fill is paid once by the whole unit. An
    // adjustment's toned frame is outside CL3.
    let opened = styled.grouped
        || (styled.tone.is_none() && members.as_ref().is_some_and(|(count, _)| *count > 0));
    let (fill_in, fill_out) = unit_fill(styled.fill, opened);
    unit.fill(TRANSPARENT);
    pass.pixels_row(unit, fill_in, under, BlendMode::Normal, 1.0);
    if let Some((count, render)) = members {
        pass.clip_members(unit, count, render);
    }
    if styled.grouped {
        alphas.copy_from_slice(unit);
        if let Some(planes) = styled.planes.as_ref() {
            for (c, ink) in planes.interior.iter().zip(&styled.interior) {
                if !is_grouped_interior(c.kind) {
                    continue;
                }
                pass.contribution(unit, &planes.shape, c, ink, c.opacity, Onto::Unit);
                blood::ink_restore_alphas(unit, alphas);
            }
        }
    }
    blood::ink_land_routed(
        t,
        &pass.at,
        &pass.pixels,
        unit,
        styled.knockout != Knockout::None,
        pass.b0,
        fill_out,
        opacity,
        styled.mode.to_c(),
    );
}

/// How a contribution meets the row.
enum Onto<'a> {
    /// Over it (`contribution_row`).
    Row,
    /// Over a grouped unit, which no layer lies over: the same, with nothing to divide by.
    Unit,
    /// Inside the record on its partial-alpha ring (`inside_layer_row`), `t0` the row after the Below group.
    Inside { t0: &'a [InkPixel] },
    /// In place of what lies under it (`replace_under_band_row`): its B0 and its `style_composite::outer_half`.
    Band {
        b0: &'a [InkPixel],
        outer: Option<&'a Contribution>,
    },
}

impl Pass<'_> {
    /// The record's pixels onto `t` through `mode` at `alpha × mask × fill ×
    /// weight × opacity` (Blood's `pixels_row`). The weight reads `under`.
    fn pixels_row(
        &self,
        t: &mut [InkPixel],
        fill: f32,
        under: &[InkPixel],
        mode: BlendMode,
        opacity: f32,
    ) {
        let code_max = self.styled.code_max;
        blood::ink_pixels_row(
            t,
            &self.at,
            &self.pixels,
            self.ranges,
            under,
            code_max,
            fill,
            opacity,
            mode.to_c(),
        );
    }

    /// The record's clip members onto `unit`, which `clip_unit` opens, settles after each and closes (#2).
    fn clip_members(
        &self,
        unit: &mut [InkPixel],
        count: usize,
        render: &mut dyn FnMut(usize, &mut [InkPixel]),
    ) {
        self.clip_footprint(unit, ClipStep::Open);
        for i in 0..count {
            render(i, unit);
            self.clip_footprint(unit, ClipStep::Settle);
        }
        self.clip_footprint(unit, ClipStep::Close);
    }

    /// `clip_unit`'s `step` against the footprint, the SHAPE
    /// (`style_composite::clip_pass_shape`, the master) — the planes' when
    /// rendered, else the record's own `alpha × mask` on the byte grid
    /// (`typed_coverage_byte`, the pad-0 shape).
    fn clip_footprint(&self, buf: &mut [InkPixel], step: ClipStep) {
        let shape = self.styled.planes.as_ref().map(|planes| &planes.shape);
        let on: Vec<ShapePlane> = shape.map(ShapePlane::from).into_iter().collect();
        let coverage = shape.map_or(&[][..], |shape| &shape.coverage);
        blood::ink_clip_footprint(buf, &self.at, &on, coverage, &self.pixels, step as i32);
    }

    /// One contribution of the planes over `shape` onto `t` at `scale` (Blood's `contribution_row` and its siblings).
    fn contribution(
        &self,
        t: &mut [InkPixel],
        shape: &Shape,
        c: &Contribution,
        ink: &InkColor,
        scale: f32,
        onto: Onto<'_>,
    ) {
        let mut occluding_fill = self.styled.occluding_fill;
        let (mut landings, mut half) = ([c.into(), Landing::default()], &[][..]);
        let (pass, beneath): (u32, &[InkPixel]) = match onto {
            Onto::Row => (0, &[]),
            Onto::Unit => {
                occluding_fill = 0.0;
                (0, &[])
            }
            Onto::Inside { t0 } => (1, t0),
            Onto::Band { b0, outer } => {
                if let Some(outer) = outer {
                    landings[1] = outer.into();
                    half = &outer.coverage;
                }
                (2, b0)
            }
        };
        let paint = Paint::from(ink);
        let [c0, m0, y0, k0] = paint.solid;
        blood::ink_contribution_row(
            pass,
            t,
            &self.at,
            &[shape.into()],
            &shape.coverage,
            &landings,
            &c.coverage,
            half,
            c.blend.to_c(),
            &[scale, occluding_fill, c0, m0, y0, k0],
            &paint.sampler,
            paint.field,
            &paint.stops,
            &paint.level,
            paint.texels,
            beneath,
        );
    }
}
