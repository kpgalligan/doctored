//! What a layer style puts on an accumulator, a plane or a run in one call of `blood/composite_style.blood`, and what `blood/style_walk.blood` is told of a styled
//! layer: its style's numbers ([`Dressed`]), its effects ([`Drawn`], [`Effects`]) and their inks. `style_composite`, `style_inside_layer` and
//! `style_knockout` have the rules and the order.

use std::marker::PhantomData;
use std::sync::Arc;

use crate::block::Block;
use crate::blood;
use crate::blood_host::{hosted, lent_mut, Hosted};
use crate::clip_unit::ClipStep;
use crate::composite_region::Samples;
use crate::composite_walk::{Walk, Window};
use crate::job_control::{JobContext, CANCELLED};
use crate::style_composite::{BandBackdrop, Landing, ShapePlane};
use crate::style_render::{Contribution, Ink, InkDecode, PlaneColor, Shape, StyleColors};

/// A styled layer as its host dressed it. `pixels` is its raster's block; `adjusting` the context of the walk that holds its adjustment, made over the window
/// `over`, 0 for a layer with pixels.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Dressed {
    pub pixels: u64,
    pub adjusting: u64,
    pub over: Window,
    pub plane: ShapePlane,
    pub offset: [i32; 2],
    pub blend: i32,
    pub fill: f32,
    pub knockout: u32,
    pub as_group: u32,
    pub below: u32,
}

/// One effect of it.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Drawn {
    plane: u64,
    land: Landing,
    opacity: f32,
    code: i32,
    color: [f32; 3],
    inked: u32,
    instance: u32,
    fits: u32,
}

/// The buffers a styled layer composites with (`style_walk.blood`'s `Rooms`).
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Rooms {
    pub strip: u64,
    pub ground: u64,
    pub seen: u64,
    pub bands: u64,
    pub rings: u64,
    pub made: u64,
    pub alone: u64,
    pub alphas: u64,
    pub cover: u64,
}

/// A style's planes where Blood reads them: a picture of each, while it lends them, and a record of each effect.
pub(crate) struct Effects<'a> {
    shape: Block,
    /// What `drawn` names.
    _planes: Vec<Block>,
    pub drawn: Vec<Drawn>,
    lent: PhantomData<&'a [u8]>,
}

impl<'a> Effects<'a> {
    /// `effects` over `shape`, each with its ink as it goes onto the accumulator, where it is drawn.
    pub(crate) fn of(
        shape: &'a Shape,
        effects: impl Iterator<Item = &'a Contribution>,
        inks: &[Ink],
        decode: InkDecode<'_>,
    ) -> Self {
        let picture = |plane: &'a [u8], size: (u32, u32)| {
            Block::lending(Arc::new(plane), (size.0, size.1, 1), |plane| plane)
                .expect("could not allocate a style's picture")
        };
        let (mut planes, mut drawn) = (Vec::new(), Vec::new());
        for (i, c) in effects.enumerate() {
            // One that is not the shape's size lands nowhere; its picture is whatever there is of it, in one row.
            let fits = c.coverage.len() == shape.coverage.len();
            let size = match fits {
                true => (shape.w, shape.h),
                false => (c.coverage.len() as u32, 1),
            };
            let plane = picture(&c.coverage, size);
            let ink = inks.get(i);
            let color = ink.map_or(Some([0.0; 3]), |ink| solid(ink, decode));
            drawn.push(Drawn {
                plane: plane.number(),
                land: c.into(),
                opacity: c.opacity,
                code: ink.map_or(0, |ink| ink.kind.code()),
                color: color.unwrap_or_default(),
                inked: color.is_none().into(),
                instance: c.instance.into(),
                fits: fits.into(),
            });
            planes.push(plane);
        }
        Effects {
            shape: picture(&shape.coverage, (shape.w, shape.h)),
            _planes: planes,
            drawn,
            lent: PhantomData,
        }
    }

    /// The shape's block.
    pub(crate) fn shape(&self) -> u64 {
        self.shape.number()
    }
}

/// The colour `ink` has everywhere, if it has one, in the accumulator's numbers.
fn solid(ink: &Ink, decode: InkDecode<'_>) -> Option<[f32; 3]> {
    match ink.color {
        PlaneColor::Solid(_) | PlaneColor::Wide(_) => Some(decode.apply(ink.color.at(0, 0))),
        _ => None,
    }
}

/// `ink` at layer pixels from `(x, y)` on along their row, `step` apart, in the accumulator's numbers.
pub(crate) fn tell(
    ink: &Ink,
    decode: InkDecode<'_>,
    (x, y, step): (i64, i64, i64),
    out: &mut [[f32; 3]],
) {
    ink.color.run(x, y, step, out);
    for rgb in out {
        *rgb = decode.apply(*rgb);
    }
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
    id: u32,
}

/// A pixel a [`BandBackdrop`] kept, by its index in the accumulator.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Kept {
    pub at: u32,
    pub px: [f32; 4],
}

impl Kept {
    /// Room for `most` of them, which no memory is touched for before they are kept: what a [`Kept`] is, in numbers.
    pub(crate) fn room(most: u64) -> Vec<[u32; 5]> {
        vec![[0; 5]; most as usize]
    }

    pub(crate) fn of(room: &[[u32; 5]]) -> &[Kept] {
        // SAFETY: a `Kept` is an index and four floats, `repr(C)`: five numbers of 32 bits, aligned as one, and any bits are one.
        unsafe { std::slice::from_raw_parts(room.as_ptr().cast(), room.len()) }
    }

    pub(crate) fn of_mut(room: &mut [[u32; 5]]) -> &mut [Kept] {
        // SAFETY: as `of`'s.
        unsafe { std::slice::from_raw_parts_mut(room.as_mut_ptr().cast(), room.len()) }
    }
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
    let solid = solid(ink, decode);
    let tell = |_: u32, at: (i64, i64, i64), out: &mut [[f32; 3]]| tell(ink, decode, at, out);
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
        id: 0,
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

/// The accumulator's pixels `rect` (`x0, y0, x1, y1`) by the adjustment `walk` holds, made over the window `over`, as they would be stored
/// (`style_adjustment::framed`).
pub(crate) fn interior_codes(
    acc: &[[f32; 4]],
    (on, over): (Window, Window),
    walk: &Walk<'_>,
    rect: [i64; 4],
) -> Result<Vec<[u8; 4]>, String> {
    let [x0, y0, x1, y1] = rect;
    let mut codes = vec![[0; 4]; ((x1 - x0) * (y1 - y0)) as usize];
    walk.run(|context, decode, thresh, job| {
        let out = codes.as_flattened_mut();
        blood::style_interior_codes(acc, &[on, over], &rect, decode, thresh, out, context, job)
    })?;
    Ok(codes)
}

/// The ink of an effect, by its name for it, at layer pixels from `(x, y)` on along their row, a step apart.
pub(crate) type Inks<'a> = dyn Fn(u32, (i64, i64, i64), &mut [[f32; 3]]) + 'a;

/// `blood/composite_style.blood`'s service function of the same name; 1, or 0 when the closure panicked. SAFETY: the context is [`landed`]'s or a styled composite's, for its call, and
/// Blood lends the slice for this one.
#[no_mangle]
extern "C" fn drb_host_style_inks(
    context: u64,
    id: u32,
    x: i64,
    y: i64,
    step: i64,
    out: *mut [f32; 3],
    len: usize,
) -> i32 {
    let (host, out) = unsafe { (hosted::<Inks<'_>>(context), lent_mut(out, len)) };
    host.call(|tell| {
        tell(id, (x, y, step), out);
        Ok(())
    })
}
