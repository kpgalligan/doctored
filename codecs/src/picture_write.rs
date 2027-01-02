//! Picture files written by the `image` crate's encoders: PNG, JPEG, BMP, GIF and lossless WebP, each of samples in one piece.

use ::image::codecs::bmp::BmpEncoder;
use ::image::codecs::gif::GifEncoder;
use ::image::codecs::jpeg::{JpegEncoder, PixelDensity, PixelDensityUnit};
use ::image::codecs::png::{CompressionType, FilterType, PngEncoder};
use ::image::codecs::webp::WebPEncoder;
use ::image::{ExtendedColorType, ImageEncoder, ImageError, ImageResult};

use crate::picture::{BMP, GIF, JPEG, WEBP};
use crate::{
    guarded, lent, refused, DrcBytes, DrcPngForm, DrcSink, DONE, GRAY, GRAY_ALPHA, RGB, RGB_ALPHA,
};

/// Gives an encoder a profile and an EXIF packet, each where there is one: an empty one is one.
fn with(
    encoder: &mut impl ImageEncoder,
    icc: Option<&[u8]>,
    exif: Option<&[u8]>,
) -> ImageResult<()> {
    if let Some(icc) = icc {
        encoder
            .set_icc_profile(icc.to_vec())
            .map_err(ImageError::Unsupported)?;
    }
    if let Some(exif) = exif {
        encoder
            .set_exif_metadata(exif.to_vec())
            .map_err(ImageError::Unsupported)?;
    }
    Ok(())
}

/// A file's settings: its size, what a pixel is ([`GRAY`] and its like), and what the format has room for. `stated` has bit 0 for a
/// profile, bit 1 for an EXIF packet and bit 2 for `density`, pixels to the inch across and down. A JPEG has all three and a `quality`
/// of 1 to 100, a WebP the first two, and a GIF's `quality` is the speed its palette is chosen at, 1 (the best) to 30.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct DrcPictureForm {
    pub width: u32,
    pub height: u32,
    pub kind: u32,
    pub quality: u32,
    pub density: [u32; 2],
    pub stated: u32,
}

/// Writes `data`, 8-bit samples, as a file of `format` into `sink`, which is not flushed: a [`JPEG`] of gray or RGB, a [`BMP`], a [`GIF`]
/// of a palette it chooses itself, or a lossless [`WEBP`].
#[no_mangle]
pub unsafe extern "C" fn drc_picture_write(
    format: u32,
    form: *const DrcPictureForm,
    data: *const u8,
    len: usize,
    icc: *const u8,
    icc_len: usize,
    exif: *const u8,
    exif_len: usize,
    sink: *const DrcSink,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let (form, data, sink) = unsafe { (*form, lent(data, len), *sink) };
        let (icc, exif) = unsafe { (lent(icc, icc_len), lent(exif, exif_len)) };
        let stated = |bit: u32| form.stated & bit != 0;
        let (icc, exif) = (stated(1).then_some(icc), stated(2).then_some(exif));
        let colour = match form.kind {
            GRAY => ExtendedColorType::L8,
            RGB => ExtendedColorType::Rgb8,
            RGB_ALPHA => ExtendedColorType::Rgba8,
            kind => panic!("no picture is written here of samples of kind {kind}"),
        };
        let (width, height) = (form.width, form.height);
        let write = || -> ImageResult<()> {
            match format {
                JPEG => {
                    let quality = u8::try_from(form.quality).expect("a quality of 1 to 100");
                    let mut encoder = JpegEncoder::new_with_quality(sink, quality);
                    with(&mut encoder, icc, exif)?;
                    if stated(4) {
                        let density = form
                            .density
                            .map(|n| u16::try_from(n).expect("a density of 16 bits"));
                        encoder.set_pixel_density(PixelDensity {
                            density: density.into(),
                            unit: PixelDensityUnit::Inches,
                        });
                    }
                    encoder.write_image(data, width, height, colour)
                }
                BMP => BmpEncoder::new(&mut { sink }).write_image(data, width, height, colour),
                GIF => {
                    let speed = i32::try_from(form.quality).expect("a speed of 1 to 30");
                    GifEncoder::new_with_speed(sink, speed).encode(data, width, height, colour)
                }
                WEBP => {
                    let mut encoder = WebPEncoder::new_lossless(sink);
                    with(&mut encoder, icc, exif)?;
                    encoder.write_image(data, width, height, colour)
                }
                other => panic!("no picture of format {other} is written here"),
            }
        };
        match write() {
            Ok(()) => DONE,
            Err(e) => unsafe { refused(error, e) },
        }
    })
}

/// Writes `data`, 8-bit samples or 16-bit ones in the machine's byte order, as a PNG into `sink`: at the library's own
/// compression and filter, or with `stored` not 0 neither compressed nor filtered. `form`'s palette and alphas stay unread,
/// and an empty profile or EXIF packet is none. The library looks at no failure in writing the last chunk, nor flushes.
#[no_mangle]
pub unsafe extern "C" fn drc_png_write(
    form: *const DrcPngForm,
    stored: u32,
    data: *const u8,
    len: usize,
    sink: *const DrcSink,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let (form, data, sink) = unsafe { (*form, lent(data, len), *sink) };
        let colour = match (form.kind, form.bits) {
            (GRAY, 8) => ExtendedColorType::L8,
            (GRAY_ALPHA, 8) => ExtendedColorType::La8,
            (RGB, 8) => ExtendedColorType::Rgb8,
            (RGB_ALPHA, 8) => ExtendedColorType::Rgba8,
            (GRAY, 16) => ExtendedColorType::L16,
            (GRAY_ALPHA, 16) => ExtendedColorType::La16,
            (RGB, 16) => ExtendedColorType::Rgb16,
            (RGB_ALPHA, 16) => ExtendedColorType::Rgba16,
            (kind, bits) => panic!("no PNG is written here of {bits}-bit samples of kind {kind}"),
        };
        let write = || -> ImageResult<()> {
            let mut encoder = if stored == 0 {
                PngEncoder::new(sink)
            } else {
                let (none, plain) = (CompressionType::Uncompressed, FilterType::NoFilter);
                PngEncoder::new_with_quality(sink, none, plain)
            };
            // SAFETY: the caller's buffers, lent for the call.
            let (icc, exif) = unsafe { (form.icc.get(), form.exif.get()) };
            with(&mut encoder, icc, exif)?;
            encoder.write_image(data, form.width, form.height, colour)
        };
        match write() {
            Ok(()) => DONE,
            Err(e) => unsafe { refused(error, e) },
        }
    })
}
