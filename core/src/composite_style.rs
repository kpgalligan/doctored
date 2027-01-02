//! What a layer style puts on an accumulator, a plane in one call of `blood/composite_style.blood`: the records its loops read, and the ink of an effect told
//! a run at a time. `style_composite`, `style_inside_layer` and `style_knockout` have the rules and the order.

use crate::blood;
use crate::blood_host::{hosted, lent_mut, Hosted};
use crate::clip_unit::ClipStep;
use crate::composite_region::Samples;
use crate::composite_walk::{Walk, Window};
use crate::doc::{GrayRaster, Layer};
use crate::doc_evaluation::ByteTransfer;
use crate::job_control::{JobContext, CANCELLED};
use crate::style::BlendIf;
use crate::style_blend_if;
use crate::style_composite::{BackdropSnapshot, BandBackdrop, Landing, ShapePlane};
use crate::style_render::{Contribution, Ink, InkDecode, PlaneColor, Shape, StyleColors};

/// A layer's pixels under its style.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Body {
    offset: [i32; 2],
    mode: i32,
    fill: f32,
    joint: f32,
    opacity: f32,
    under: [i64; 4],
}

/// One effect's plane where it lands.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Laid {
    shape: ShapePlane,
    rel: [i32; 2],
    land: Landing,
    outer: Landing,
    scale: f32,
    occluding_fill: f32,
    code: i32,
    color: [f32; 3],
    inked: u32,
    way: u32,
    clamp: u32,
}

/// A pixel a [`BandBackdrop`] kept, by its index in the accumulator.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Kept {
    pub at: u32,
    pub px: [f32; 4],
}

/// A routed style's finished unit.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Routed {
    pub offset: [i32; 2],
    pub code: i32,
    pub fill: f32,
    pub opacity: f32,
    /// Whether the knockout shows `backdrop` rather than what the accumulator has.
    pub from: u32,
}

/// The interior of a styled adjustment.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Interior {
    offset: [i32; 2],
    code: i32,
    joint: f32,
    opacity: f32,
    clipped: u32,
    shift: [u32; 2],
    under: [i64; 4],
}

/// [`Way`]'s places, as Blood has them.
pub(crate) const OVER: u32 = 0;
pub(crate) const INSIDE: u32 = 1;
pub(crate) const BAND: u32 = 2;

/// How an effect's plane lands.
#[derive(Clone, Copy)]
pub(crate) enum Way<'a> {
    /// A contribution.
    Over,
    /// An inside shadow over what its ring lay on, clamped below 32-bit float.
    Inside(&'a BandBackdrop, bool),
    /// An inside band in place of what lies under it, beside a Center stroke's outer half.
    Band(&'a BandBackdrop, Option<&'a Contribution>),
}

fn answered(answer: i32) -> Result<(), String> {
    if answer == blood::CANCELLED {
        return Err(CANCELLED.into());
    }
    Ok(())
}

/// The layer's own pixels (`style_composite::composite_pixels_into`), whose `fill` is the Fill as it composites and `joint` that Fill and `opacity` as one
/// weight.
#[allow(clippy::too_many_arguments)]
pub(crate) fn body(
    acc: &mut [[f32; 4]],
    on: Window,
    layer: &Layer,
    mode: crate::blend::BlendMode,
    (fill, joint, opacity): (f32, f32, f32),
    blend_if: Option<(&BlendIf, Option<&BackdropSnapshot>)>,
    transfer: Option<&ByteTransfer>,
    job: JobContext<'_>,
) -> Result<(), String> {
    let mask = layer.active_mask();
    let (decode, thresh) = transfer.map_or((&[][..], &[][..]), ByteTransfer::lent);
    let (ranges, count) =
        blend_if.map_or_else(Default::default, |(b, _)| style_blend_if::ranges(b));
    let snapshot = blend_if.and_then(|(_, snapshot)| snapshot);
    let (under, px) = snapshot.map_or(([0; 4], &[][..]), BackdropSnapshot::lent);
    let body = Body {
        offset: layer.offset.into(),
        mode: mode.to_c(),
        fill,
        joint,
        opacity,
        under,
    };
    answered(blood::style_body(
        acc,
        &[on],
        layer.pixels.number(),
        mask.as_ref().map_or(0, GrayRaster::number),
        &[body],
        &ranges[..count],
        px,
        decode,
        thresh,
        blood::host(&job),
    ))
}

/// What Blood is told of `c`'s landing (`laid` and `laid_run`): `land` is the call, given the record, an outer half's plane and the context that tells the ink.
#[allow(clippy::too_many_arguments)]
fn landed(
    shape: &Shape,
    c: &Contribution,
    ink: &Ink,
    decode: InkDecode<'_>,
    rel: (i32, i32),
    (way, outer, clamp): (u32, Option<&Contribution>, bool),
    (scale, occluding_fill): (f32, f32),
    land: impl FnOnce(&[Laid], &[u8], u64) -> i32,
) -> Result<(), String> {
    let solid = match ink.color {
        PlaneColor::Solid(_) | PlaneColor::Wide(_) => Some(decode.apply(ink.color.at(0, 0))),
        _ => None,
    };
    let tell = |x: i64, y: i64, step: i64, out: &mut [[f32; 3]]| {
        ink.color.run(x, y, step, out);
        for rgb in out {
            *rgb = decode.apply(*rgb);
        }
    };
    let record = Laid {
        shape: shape.into(),
        rel: rel.into(),
        land: c.into(),
        outer: outer.map(Landing::from).unwrap_or_default(),
        scale,
        occluding_fill,
        code: ink.kind.code(),
        color: solid.unwrap_or_default(),
        inked: solid.is_none().into(),
        way,
        clamp: clamp.into(),
    };
    let half = outer.map_or(&[][..], |outer| &outer.coverage);
    let host = Hosted::<Inks<'_>>::new(&tell);
    let answer = land(&[record], half, host.context());
    host.settle(answer).map(drop)
}

/// The contribution `c` onto `acc` at `scale`, its ink in `colors`. The caller has seen that its plane is the shape's and that it draws.
#[allow(clippy::too_many_arguments)]
pub(crate) fn laid(
    acc: &mut [[f32; 4]],
    on: Window,
    rel: (i32, i32),
    shape: &Shape,
    c: &Contribution,
    way: Way<'_>,
    scale: f32,
    occluding_fill: f32,
    colors: StyleColors<'_>,
    job: JobContext<'_>,
) -> Result<(), String> {
    let (ink, decode) = (c.ink(colors), colors.decode());
    let (kept, way) = match way {
        Way::Over => (&[][..], (OVER, None, false)),
        Way::Inside(t0, clamp) => (t0.kept(), (INSIDE, None, clamp)),
        Way::Band(b0, outer) => (b0.kept(), (BAND, outer, false)),
    };
    let weights = (scale, occluding_fill);
    let land = |record: &[Laid], half: &[u8], context| {
        let job = blood::host(&job);
        blood::style_laid(
            acc,
            &[on],
            record,
            &shape.coverage,
            &c.coverage,
            half,
            kept,
            context,
            job,
        )
    };
    landed(shape, c, &ink, decode, rel, way, weights, land)
}

/// [`laid`] onto a run of a region's samples (`composite_region`), which all lie on the plane, from its pixel `place` on. `way` is one of [`OVER`], [`INSIDE`] and
/// [`BAND`], beside a band's outer half; `was` has what the last two read, a pixel a sample.
#[allow(clippy::too_many_arguments)]
pub(crate) fn laid_run(
    acc: &mut [[f32; 4]],
    on: Samples,
    place: [i64; 2],
    shape: &Shape,
    c: &Contribution,
    (ink, decode): (&Ink, InkDecode<'_>),
    (way, outer, was): (u32, Option<&Contribution>, &[[f32; 4]]),
    scale: f32,
    occluding_fill: f32,
) -> Result<(), String> {
    let ((x, y), step) = (on.origin, on.step);
    let weights = (scale, occluding_fill);
    let land = |record: &[Laid], half: &[u8], context| {
        blood::region_laid(
            acc,
            record,
            &shape.coverage,
            &c.coverage,
            half,
            was,
            &place,
            x,
            y,
            step,
            context,
        )
    };
    let way = (way, outer, way == INSIDE);
    landed(shape, c, ink, decode, (0, 0), way, weights, land)
}

/// `clip_unit::clip_alpha` over a unit's buffer by the shape plane at `rel`.
pub(crate) fn clip(
    buf: &mut [[f32; 4]],
    acc_w: u32,
    rel: (i32, i32),
    shape: &Shape,
    step: ClipStep,
    job: JobContext<'_>,
) -> Result<(), String> {
    let x = i64::from(rel.0) + shape.origin.0;
    let y = i64::from(rel.1) + shape.origin.1;
    let (on, width) = ([shape.into()], acc_w as usize);
    let job = blood::host(&job);
    answered(blood::style_clip(
        buf,
        width,
        &on,
        &shape.coverage,
        x,
        y,
        step as i32,
        job,
    ))
}

/// A routed style's finished `unit` onto `acc`, under it `backdrop` where the knockout shows one.
#[allow(clippy::too_many_arguments)]
pub(crate) fn routed(
    acc: &mut [[f32; 4]],
    on: Window,
    unit: &[[f32; 4]],
    backdrop: &[[f32; 4]],
    layer: &Layer,
    routed: Routed,
    job: JobContext<'_>,
) -> Result<(), String> {
    let mask = layer.active_mask();
    let (pixels, mask) = (
        layer.pixels.number(),
        mask.as_ref().map_or(0, GrayRaster::number),
    );
    let job = blood::host(&job);
    answered(blood::style_routed(
        acc,
        &[on],
        unit,
        backdrop,
        pixels,
        mask,
        &[routed],
        job,
    ))
}

/// A strip of a package, `width` wide, back onto `acc` from `(left, top)` on, by `opacity`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn package(
    acc: &mut [[f32; 4]],
    acc_w: u32,
    strip: &[[f32; 4]],
    width: usize,
    (left, top): (usize, usize),
    opacity: f32,
    job: JobContext<'_>,
) -> Result<(), String> {
    let (acc_w, job) = (acc_w as usize, blood::host(&job));
    answered(blood::style_package(
        acc, acc_w, strip, width, left, top, opacity, job,
    ))
}

/// A styled adjustment's interior (`style_adjustment::Adjusted::interior_into`) by the adjustment `walk` holds, whose window holds `on`. `weights` are the
/// Fill and its scale as one, and the opacity a clipped run's `members` are mixed in by.
#[allow(clippy::too_many_arguments)]
pub(crate) fn interior(
    acc: &mut [[f32; 4]],
    on: Window,
    walk: &Walk<'_>,
    shape: &Layer,
    code: i32,
    (joint, opacity): (f32, f32),
    blend_if: Option<(&BlendIf, Option<&BackdropSnapshot>)>,
    members: Option<&[[f32; 4]]>,
) -> Result<(), String> {
    let mask = shape.active_mask();
    let (ranges, count) =
        blend_if.map_or_else(Default::default, |(b, _)| style_blend_if::ranges(b));
    let snapshot = blend_if.and_then(|(_, snapshot)| snapshot);
    let (under, px) = snapshot.map_or(([0; 4], &[][..]), BackdropSnapshot::lent);
    let of = Interior {
        offset: shape.offset.into(),
        code,
        joint,
        opacity,
        clipped: members.is_some().into(),
        shift: walk.shift(on.origin.into()),
        under,
    };
    walk.run(|context, decode, thresh, job| {
        blood::style_interior(
            acc,
            &[on],
            shape.pixels.number(),
            mask.as_ref().map_or(0, GrayRaster::number),
            &[of],
            &ranges[..count],
            px,
            members.unwrap_or_default(),
            decode,
            thresh,
            context,
            job,
        )
    })
}

/// The accumulator's pixels `rect` (`x0, y0, x1, y1`) by the adjustment `walk` holds, as they would be stored (`Adjusted::interior_layer`).
pub(crate) fn interior_codes(
    acc: &[[f32; 4]],
    on: Window,
    walk: &Walk<'_>,
    rect: [i64; 4],
) -> Result<Vec<[u8; 4]>, String> {
    let [x0, y0, x1, y1] = rect;
    let mut codes = vec![[0; 4]; ((x1 - x0) * (y1 - y0)) as usize];
    let [x, y] = walk.shift(on.origin.into());
    walk.run(|context, decode, thresh, job| {
        let out = codes.as_flattened_mut();
        blood::style_interior_codes(acc, &[on], &rect, x, y, decode, thresh, out, context, job)
    })?;
    Ok(codes)
}

/// An effect's ink at layer pixels from `(x, y)` on along their row, a step apart.
type Inks<'a> = dyn Fn(i64, i64, i64, &mut [[f32; 3]]) + 'a;

/// `blood/composite_style.blood`'s service function of the same name; 1, or 0 when the closure panicked. SAFETY: the context is [`landed`]'s, for its call, and
/// Blood lends the slice for this one.
#[no_mangle]
extern "C" fn drb_host_style_inks(
    context: u64,
    x: i64,
    y: i64,
    step: i64,
    out: *mut [f32; 3],
    len: usize,
) -> i32 {
    let (host, out) = unsafe { (hosted::<Inks<'_>>(context), lent_mut(out, len)) };
    host.call(|tell| {
        tell(x, y, step, out);
        Ok(())
    })
}
