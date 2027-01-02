//! A picture file by the `image` crate's decoders: its samples at 8 or 16 bits, a palette and smaller samples widened, and
//! its conversion to 8-bit RGBA or gray. And a PNG by its encoder.

use ::image::codecs::jpeg::JpegDecoder;
use ::image::codecs::png::{CompressionType, FilterType, PngDecoder, PngEncoder};
use ::image::{
    ColorType, DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageError,
    ImageResult, Limits,
};

use crate::source::From;
use crate::{
    bytes, freed, guarded, handle, lent, lent_mut, refused, DrcBytes, DrcPngForm, DrcSink,
    DrcSource, DONE, F32, GRAY, GRAY_ALPHA, RGB, RGB_ALPHA, U16, U8,
};

/// A file's format.
pub const PNG: u32 = 1;
pub const JPEG: u32 = 2;

/// A picture whose header is read, then its samples.
pub struct DrcPicture {
    state: State,
    limits: Limits,
    info: DrcPictureInfo,
}

enum State {
    Opened(Box<dyn ImageDecoder>),
    Decoded(DynamicImage),
    /// Its samples are with the caller, or a call has failed.
    Spent,
}

impl DrcPicture {
    /// The decoder, for a call before the samples are decoded.
    fn decoder(&mut self) -> &mut dyn ImageDecoder {
        let State::Opened(decoder) = &mut self.state else {
            panic!("a picture is decoded once")
        };
        decoder.as_mut()
    }

    fn take(&mut self) -> Box<dyn ImageDecoder> {
        let State::Opened(decoder) = std::mem::replace(&mut self.state, State::Spent) else {
            panic!("a picture is decoded once")
        };
        decoder
    }
}

/// The library's limits: the widest and the highest picture, and the bytes a decoder may hold, or a whole decoded picture. A
/// number's largest value is no limit.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrcPictureLimits {
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
}

impl DrcPictureLimits {
    pub const NONE: Self = Self {
        width: u32::MAX,
        height: u32::MAX,
        bytes: u64::MAX,
    };
}

impl Default for DrcPictureLimits {
    fn default() -> Self {
        let own = Limits::default();
        Self {
            width: own.max_image_width.unwrap_or(u32::MAX),
            height: own.max_image_height.unwrap_or(u32::MAX),
            bytes: own.max_alloc.unwrap_or(u64::MAX),
        }
    }
}

/// What the header says: the size; what a pixel is as the library hands it over ([`GRAY`] and its like) and its samples'
/// type ([`U8`] and its like); whether a PNG is an animation; and the bytes of the whole picture so.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrcPictureInfo {
    pub width: u32,
    pub height: u32,
    pub kind: u32,
    pub sample: u32,
    pub animated: u32,
    pub bytes: u64,
}

impl DrcPictureInfo {
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

fn opened(
    format: u32,
    from: From,
    limits: Limits,
) -> ImageResult<(Box<dyn ImageDecoder>, DrcPictureInfo)> {
    let mut animated = false;
    let decoder: Box<dyn ImageDecoder> = match format {
        PNG => {
            let png = PngDecoder::with_limits(from, limits)?;
            animated = png.is_apng()?;
            Box::new(png)
        }
        // The JPEG decoder takes its limits after its header is read, and nobody here asks it for any.
        JPEG => Box::new(JpegDecoder::new(from)?),
        other => panic!("no picture of format {other} is read here"),
    };
    let (kind, sample) = match decoder.color_type() {
        ColorType::L8 => (GRAY, U8),
        ColorType::La8 => (GRAY_ALPHA, U8),
        ColorType::Rgb8 => (RGB, U8),
        ColorType::Rgba8 => (RGB_ALPHA, U8),
        ColorType::L16 => (GRAY, U16),
        ColorType::La16 => (GRAY_ALPHA, U16),
        ColorType::Rgb16 => (RGB, U16),
        ColorType::Rgba16 => (RGB_ALPHA, U16),
        ColorType::Rgb32F => (RGB, F32),
        ColorType::Rgba32F => (RGB_ALPHA, F32),
        other => panic!("the image library's new colour type {other:?}"),
    };
    let (width, height) = decoder.dimensions();
    let info = DrcPictureInfo {
        width,
        height,
        kind,
        sample,
        animated: animated.into(),
        bytes: decoder.total_bytes(),
    };
    Ok((decoder, info))
}

/// Opens the file `data`, or where `source` is not NULL what it reads from where it is; the handle keeps either until its
/// samples are decoded or it is freed.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_open(
    format: u32,
    data: *const u8,
    len: usize,
    source: *const DrcSource,
    limits: *const DrcPictureLimits,
    out: *mut *mut DrcPicture,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let (from, given) = unsafe { (From::new(data, len, source), *limits) };
        let mut limits = Limits::no_limits();
        limits.max_image_width = Some(given.width);
        limits.max_image_height = Some(given.height);
        limits.max_alloc = Some(given.bytes);
        match opened(format, from, limits.clone()) {
            Ok((decoder, info)) => {
                let picture = DrcPicture {
                    state: State::Opened(decoder),
                    limits,
                    info,
                };
                unsafe { out.write(handle(picture)) };
                DONE
            }
            Err(e) => unsafe { refused(error, e) },
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn drc_picture_info(picture: *mut DrcPicture, out: *mut DrcPictureInfo) {
    unsafe { out.write((*picture).info) };
}

#[no_mangle]
pub unsafe extern "C" fn drc_picture_free(picture: *mut DrcPicture) {
    unsafe { freed(picture) };
}

/// A call about the picture, and a refusal's text told.
///
/// # Safety
/// `picture` is a handle that is not freed, and `error` as [`refused`]'s.
unsafe fn told(
    picture: *mut DrcPicture,
    error: *mut DrcBytes,
    call: impl FnOnce(&mut DrcPicture) -> ImageResult<()>,
) -> u32 {
    guarded(|| match call(unsafe { &mut *picture }) {
        Ok(()) => DONE,
        Err(e) => unsafe { refused(error, e) },
    })
}

/// The profile the file holds, handed over; `out` stays as it is when there is none.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_icc(
    picture: *mut DrcPicture,
    out: *mut DrcBytes,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(picture, error, |picture| {
            if let Some(icc) = picture.decoder().icc_profile()? {
                bytes::give(out, icc);
            }
            Ok(())
        })
    }
}

/// The orientation the file's EXIF packet states, as EXIF numbers it; 1 without one.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_orientation(
    picture: *mut DrcPicture,
    out: *mut u32,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(picture, error, |picture| {
            out.write(picture.decoder().orientation()?.to_exif().into());
            Ok(())
        })
    }
}

/// Decodes the samples into `into`, in the machine's byte order; it is exactly as long as [`DrcPictureInfo`] says. The handle has
/// nothing more to answer, and its decoder is gone.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_samples(
    picture: *mut DrcPicture,
    into: *mut u8,
    len: usize,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(picture, error, |picture| {
            picture.take().read_image(lent_mut(into, len))
        })
    }
}

/// Decodes the samples into a buffer of the library's, refused where it is past the limit, for [`drc_picture_as`]. The decoder
/// is gone, and the file is not read again.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_decode(picture: *mut DrcPicture, error: *mut DrcBytes) -> u32 {
    unsafe {
        told(picture, error, |picture| {
            let mut decoder = picture.take();
            let mut limits = picture.limits.clone();
            limits.reserve(decoder.total_bytes())?;
            decoder.set_limits(limits)?;
            picture.state = State::Decoded(DynamicImage::from_decoder(decoder)?);
            Ok(())
        })
    }
}

/// Hands over the picture [`drc_picture_decode`] decoded as 8-bit samples of `kind`, [`RGB_ALPHA`] or [`GRAY`]: the decoded
/// buffer itself where it is that already, else the library's conversion, after which the decoded one is gone.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_as(
    picture: *mut DrcPicture,
    kind: u32,
    out: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let picture = unsafe { &mut *picture };
        let State::Decoded(image) = std::mem::replace(&mut picture.state, State::Spent) else {
            panic!("no picture is decoded")
        };
        let samples = match kind {
            RGB_ALPHA => image.into_rgba8().into_raw(),
            GRAY => image.into_luma8().into_raw(),
            other => panic!("no conversion to samples of kind {other}"),
        };
        unsafe { bytes::give(out, samples) };
        DONE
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
            encoder.write_image(data, form.width, form.height, colour)
        };
        match write() {
            Ok(()) => DONE,
            Err(e) => unsafe { refused(error, e) },
        }
    })
}
