//! A picture made larger or smaller, and blurred, by the `image` crate's own arithmetic.

use std::cell::{Cell, RefCell};

use ::image::imageops::{self, FilterType};
use ::image::{GenericImageView, ImageBuffer, Luma, Pixel, Rgba};

use crate::{bytes, guarded, lent, DrcBytes, DrcRuns, DONE, GRAY, REFUSED, RGB_ALPHA};

/// A resize's filter.
pub const NEAREST: u32 = 0;
pub const TRIANGLE: u32 = 1;
pub const CATMULL_ROM: u32 = 2;
pub const GAUSSIAN: u32 = 3;
pub const LANCZOS3: u32 = 4;

fn filter_of(number: u32) -> FilterType {
    match number {
        NEAREST => FilterType::Nearest,
        TRIANGLE => FilterType::Triangle,
        CATMULL_ROM => FilterType::CatmullRom,
        GAUSSIAN => FilterType::Gaussian,
        LANCZOS3 => FilterType::Lanczos3,
        other => panic!("no filter {other}"),
    }
}

/// A picture of bytes where the caller has them.
fn picture<P: Pixel<Subpixel = u8>>(
    data: &[u8],
    (width, height): (u32, u32),
) -> ImageBuffer<P, &[u8]> {
    ImageBuffer::from_raw(width, height, data).expect("as many samples as the picture has")
}

/// `data`, 8-bit samples of `kind` ([`GRAY`] or [`RGB_ALPHA`]), resized to `to_width` by `to_height` and handed over. `data` may be
/// longer than the picture.
#[no_mangle]
pub unsafe extern "C" fn drc_resize8(
    kind: u32,
    data: *const u8,
    len: usize,
    width: u32,
    height: u32,
    to_width: u32,
    to_height: u32,
    filter: u32,
    out: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let (data, from, filter) = (
            unsafe { lent(data, len) },
            (width, height),
            filter_of(filter),
        );
        let made = match kind {
            GRAY => {
                let source = picture::<Luma<u8>>(data, from);
                imageops::resize(&source, to_width, to_height, filter).into_raw()
            }
            RGB_ALPHA => {
                let source = picture::<Rgba<u8>>(data, from);
                imageops::resize(&source, to_width, to_height, filter).into_raw()
            }
            other => panic!("no resize of samples of kind {other}"),
        };
        unsafe { bytes::give(out, made) };
        DONE
    })
}

/// `data`, 8-bit RGBA, blurred by a Gaussian of `sigma`, each channel for itself, and handed over.
#[no_mangle]
pub unsafe extern "C" fn drc_blur8(
    data: *const u8,
    len: usize,
    width: u32,
    height: u32,
    sigma: f32,
    out: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let source = picture::<Rgba<u8>>(unsafe { lent(data, len) }, (width, height));
        unsafe { bytes::give(out, imageops::blur(&source, sigma).into_raw()) };
        DONE
    })
}

/// A caller's pixels as the library reads them, one row held at a time.
struct Asked<'a> {
    runs: &'a DrcRuns,
    size: (u32, u32),
    /// The row held, and its pixels.
    row: RefCell<(Option<u32>, Vec<[f32; 4]>)>,
    refused: Cell<bool>,
}

impl GenericImageView for Asked<'_> {
    type Pixel = Rgba<f32>;

    fn dimensions(&self) -> (u32, u32) {
        self.size
    }

    fn get_pixel(&self, x: u32, y: u32) -> Self::Pixel {
        let mut held = self.row.borrow_mut();
        let (at, row) = &mut *held;
        if *at != Some(y) {
            // Once one is refused, none is asked for again.
            let samples = row.as_mut_ptr().cast();
            if self.refused.get() || !self.runs.row(y as usize, row.len(), samples) {
                self.refused.set(true);
            }
            *at = Some(y);
        }
        Rgba(row[x as usize])
    }
}

/// A picture of `width` by `height`, 4 floats a pixel, blurred by a Gaussian of `sigma`, each channel for itself. `from` is asked for its
/// whole rows from the top down, and `to` is then given the blurred ones. [`REFUSED`] where either refused one.
#[no_mangle]
pub unsafe extern "C" fn drc_blur(
    width: u32,
    height: u32,
    sigma: f32,
    from: *const DrcRuns,
    to: *const DrcRuns,
) -> u32 {
    guarded(|| {
        let (runs, to) = unsafe { (&*from, &*to) };
        let source = Asked {
            runs,
            size: (width, height),
            row: RefCell::new((None, vec![[0.0; 4]; width as usize])),
            refused: Cell::new(false),
        };
        let mut made = imageops::blur(&source, sigma);
        if source.refused.get() {
            return REFUSED;
        }
        let line = width as usize * 4;
        for (y, row) in made.chunks_exact_mut(line.max(1)).enumerate() {
            if !to.row(y, width as usize, row.as_mut_ptr().cast()) {
                return REFUSED;
            }
        }
        DONE
    })
}
