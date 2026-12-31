//! Crop past the canvas: the window rule and the Background
//! pad, as free functions over rectangles and sample slices. A kernel: it
//! names no document type; `doc_crop_extend` is its byte and typed adapter.
//!
//! Every rectangle is `(x, y, width, height)` in CANVAS space. A straighten
//! window may lie anywhere [`window_fits`] admits: its edges inside the
//! signed 32-bit range (so `-x` never wraps), its size inside the pixel
//! limit, and the saved channels inside their budget at the window's size.
//!
//! The Background (Default) fill pads the qualifying record 0 to
//! [`pad_rect`] with the background colour BEFORE the op runs, so the turned
//! crop resamples a plane that already holds the colour where the old canvas
//! had none: its corners are the colour exactly and its edge is the filter
//! over the padded plane, as measured in Photoshop (take1's R5 corners are
//! the colour).
//!
//! The pad's rectangle and its copy are `blood/crop_background.blood`'s. The window rule stays here: it is
//! two of the document's own limits and their refusals.

use crate::blood;
use crate::cmyk_image::CmykSample;
use crate::doc::MAX_PIXELS;
use crate::precision_geometry::{
    CROP_CHANNELS_DO_NOT_FIT, CROP_PAD_TOO_LARGE, CROP_WINDOW_OUT_OF_RANGE,
};
use crate::puppet_mesh::Place;

/// Whether a straighten window `(x, y, w, h)` with `channels` saved channels
/// may be cropped to: [`CROP_WINDOW_OUT_OF_RANGE`] when `x` or `y` is
/// `i32::MIN` or a far edge passes `i32::MAX`, then the pixel limit
/// (`pixel_count`'s own sentence, a zero size included), then
/// [`CROP_CHANNELS_DO_NOT_FIT`] when the channels break their budget at the
/// window's size.
pub(crate) fn window_fits(x: i32, y: i32, w: u32, h: u32, channels: usize) -> Result<(), String> {
    let max = i64::from(i32::MAX);
    if x == i32::MIN
        || y == i32::MIN
        || i64::from(x) + i64::from(w) > max
        || i64::from(y) + i64::from(h) > max
    {
        return Err(CROP_WINDOW_OUT_OF_RANGE.into());
    }
    crate::precision_image::pixel_count(w, h)?;
    if !crate::doc_channel::channels_fit_at(w, h, channels) {
        return Err(CROP_CHANNELS_DO_NOT_FIT.into());
    }
    Ok(())
}

/// The rectangle a qualifying Background is padded to before a straighten
/// whose `matrix` turns the canvas and whose `window` becomes the new
/// canvas: the bounding box of `extent` and the window mapped back through
/// `matrix`'s inverse (floored and ceiled outward), that mapped part grown by
/// `PAD_REACH` unless `matrix` is the identity. `Ok(None)` when it lies
/// inside `extent` (nothing to pad). [`CROP_PAD_TOO_LARGE`] when its size
/// fails the pixel limit or its origin or far edge leaves `i32`; a singular
/// matrix answers the typed op's own sentence.
pub(crate) fn pad_rect(
    extent: (i64, i64, u32, u32),
    matrix: [f64; 6],
    window: (i64, i64, u32, u32),
) -> Result<Option<(i64, i64, u32, u32)>, String> {
    let (mut out, mut found) = (Place::default(), false);
    let (extent, window) = ([extent.into()], [window.into()]);
    match blood::pad_rect(&extent, &matrix, &window, MAX_PIXELS, &mut out, &mut found) {
        3 => Err("typed affine matrix is singular".into()),
        4 => Err(CROP_PAD_TOO_LARGE.into()),
        _ => Ok(found.then(|| out.rect())),
    }
}

/// A stored pixel Blood pads a plane of.
pub(crate) trait Padded: Copy {
    /// Copies the plane into the filled `out`; `rects` are its own and `out`'s.
    fn pad(src: &[Self], rects: &[Place; 2], out: &mut [Self]);
}

macro_rules! padded_samples {
    ($($sample:ty: $export:ident),*) => {
        $(impl Padded for $sample {
            fn pad(src: &[Self], rects: &[Place; 2], out: &mut [Self]) {
                blood::$export(src, rects, out);
            }
        })*
    };
}

padded_samples!([u8; 4]: pad_u8, [u16; 4]: pad_u16, [f32; 4]: pad_f32, CmykSample: pad_cmyk);

/// `src` (row-major, `extent.2 × extent.3`) placed at its offset inside
/// `to`, with `fill` everywhere else in `to`. `to` must contain `extent`.
pub(crate) fn padded<P: Padded>(
    src: &[P],
    extent: (i64, i64, u32, u32),
    to: (i64, i64, u32, u32),
    fill: P,
) -> Result<Vec<P>, String> {
    let (rects, mut fits) = ([extent.into(), to.into()], false);
    blood::pad_fits(src.len(), &rects, &mut fits);
    if !fits {
        return Err("the background pad must contain the layer".into());
    }
    let count = (to.2 as usize)
        .checked_mul(to.3 as usize)
        .ok_or(CROP_PAD_TOO_LARGE)?;
    let mut out = crate::precision_image::filled(count, fill)?;
    P::pad(src, &rects, &mut out);
    Ok(out)
}
