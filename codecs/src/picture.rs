//! A picture file by the `image` crate's decoders, of every format it reads here: what its first bytes say it is, its samples
//! at 8 or 16 bits or as floats, a palette and smaller samples widened, turned as they are, and their conversion to 8-bit RGBA or
//! gray. `picture_write.rs` has its encoders.

use ::image::codecs::jpeg::JpegDecoder;
use ::image::codecs::png::PngDecoder;
use ::image::metadata::Orientation;
use ::image::{
    ColorType, DynamicImage, ImageDecoder, ImageFormat, ImageReader, ImageResult, Limits,
};

use crate::source::From;
use crate::{
    bytes, freed, guarded, handle, lent, lent_mut, refused, DrcBytes, DrcSource, DONE, F32, GRAY,
    GRAY_ALPHA, RGB, RGB_ALPHA, U16, U8,
};

/// A file's format. [`UNKNOWN`] is one whose first bytes say nothing, which the library refuses to open.
pub const UNKNOWN: u32 = 0;
pub const PNG: u32 = 1;
pub const JPEG: u32 = 2;
pub const GIF: u32 = 3;
pub const WEBP: u32 = 4;
pub const TIFF: u32 = 5;
pub const BMP: u32 = 6;
pub const ICO: u32 = 7;
pub const DDS: u32 = 8;
pub const TGA: u32 = 9;
pub const PNM: u32 = 10;
pub const QOI: u32 = 11;
pub const FARBFELD: u32 = 12;
pub const RADIANCE: u32 = 13;
pub const OPEN_EXR: u32 = 14;
/// Known by its first bytes, and refused.
pub const AVIF: u32 = 15;

const FORMATS: [(u32, ImageFormat); 15] = [
    (PNG, ImageFormat::Png),
    (JPEG, ImageFormat::Jpeg),
    (GIF, ImageFormat::Gif),
    (WEBP, ImageFormat::WebP),
    (TIFF, ImageFormat::Tiff),
    (BMP, ImageFormat::Bmp),
    (ICO, ImageFormat::Ico),
    (DDS, ImageFormat::Dds),
    (TGA, ImageFormat::Tga),
    (PNM, ImageFormat::Pnm),
    (QOI, ImageFormat::Qoi),
    (FARBFELD, ImageFormat::Farbfeld),
    (RADIANCE, ImageFormat::Hdr),
    (OPEN_EXR, ImageFormat::OpenExr),
    (AVIF, ImageFormat::Avif),
];

/// A picture file, then its decoder once its header is read, then its samples.
pub struct DrcPicture {
    state: State,
    limits: Limits,
    info: DrcPictureInfo,
}

enum State {
    Closed(From),
    Opened(Box<dyn ImageDecoder>),
    Decoded(DynamicImage),
    /// Its samples are with the caller, or a call has failed.
    Spent,
}

/// A decoded picture's samples, where they lie.
enum Samples<'a> {
    U8(&'a mut [u8]),
    U16(&'a mut [u16]),
    /// Floats, which no caller reads.
    Other,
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

    fn decoded(&mut self) -> &mut DynamicImage {
        let State::Decoded(image) = &mut self.state else {
            panic!("no picture is decoded")
        };
        image
    }

    fn samples(&mut self) -> Samples<'_> {
        use DynamicImage::*;
        match self.decoded() {
            ImageLuma8(image) => Samples::U8(image),
            ImageLumaA8(image) => Samples::U8(image),
            ImageRgb8(image) => Samples::U8(image),
            ImageRgba8(image) => Samples::U8(image),
            ImageLuma16(image) => Samples::U16(image),
            ImageLumaA16(image) => Samples::U16(image),
            ImageRgb16(image) => Samples::U16(image),
            ImageRgba16(image) => Samples::U16(image),
            _ => Samples::Other,
        }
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
        // It takes its limits after its header is read, and has none but the size's.
        JPEG => {
            let mut jpeg = JpegDecoder::new(from)?;
            jpeg.set_limits(limits)?;
            Box::new(jpeg)
        }
        _ => {
            let mut reader = ImageReader::new(from);
            if let Some((_, format)) = FORMATS.iter().find(|(number, _)| *number == format) {
                reader.set_format(*format);
            }
            reader.limits(limits);
            Box::new(reader.into_decoder()?)
        }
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

/// The file `data`, or where `source` is not NULL what it reads from where it is; the handle keeps either until its samples are
/// decoded or it is freed. Nothing is read yet.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_new(
    data: *const u8,
    len: usize,
    source: *const DrcSource,
) -> *mut DrcPicture {
    handle(DrcPicture {
        state: State::Closed(unsafe { From::new(data, len, source) }),
        limits: Limits::no_limits(),
        info: DrcPictureInfo::default(),
    })
}

/// The format the file's first 16 bytes say it has, [`UNKNOWN`] when they say none. The reader is where it was after it. A refusal is
/// the reader's own.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_sniff(
    picture: *mut DrcPicture,
    out: *mut u32,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(picture, error, |picture| {
            let State::Closed(from) = &mut picture.state else {
                panic!("a picture is opened once")
            };
            let found = ImageReader::new(from).with_guessed_format()?.format();
            let known = FORMATS.iter().find(|(_, format)| Some(*format) == found);
            assert!(known.is_some() || found.is_none(), "a new format");
            out.write(known.map_or(UNKNOWN, |(number, _)| *number));
            Ok(())
        })
    }
}

/// Reads the header of the file as one of `format`, under `limits`.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_open(
    picture: *mut DrcPicture,
    format: u32,
    limits: *const DrcPictureLimits,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(picture, error, |picture| {
            let given = *limits;
            picture.limits.max_image_width = Some(given.width);
            picture.limits.max_image_height = Some(given.height);
            picture.limits.max_alloc = Some(given.bytes);
            let State::Closed(from) = std::mem::replace(&mut picture.state, State::Spent) else {
                panic!("a picture is opened once")
            };
            let (decoder, info) = opened(format, from, picture.limits.clone())?;
            (picture.state, picture.info) = (State::Opened(decoder), info);
            Ok(())
        })
    }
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

/// Decodes the samples into a buffer of the library's, for the calls below. `limit` is the most bytes the picture and its decoder
/// may take together, and a picture past it is refused before its buffer is made. A limit of the largest number is none, and leaves
/// the decoder what it was opened with. The decoder is gone, and the file is not read again.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_decode(
    picture: *mut DrcPicture,
    limit: u64,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(picture, error, |picture| {
            let mut decoder = picture.take();
            if limit != u64::MAX {
                let mut limits = picture.limits.clone();
                limits.max_alloc = Some(limit);
                limits.reserve(decoder.total_bytes())?;
                decoder.set_limits(limits)?;
            }
            picture.state = State::Decoded(DynamicImage::from_decoder(decoder)?);
            Ok(())
        })
    }
}

/// Copies `len` of the decoded picture's 8-bit samples, from the one at `at`, into `into`. They are all in it.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_get8(
    picture: *mut DrcPicture,
    at: usize,
    into: *mut u8,
    len: usize,
) -> u32 {
    guarded(|| {
        let (picture, into) = unsafe { (&mut *picture, lent_mut(into, len)) };
        let Samples::U8(samples) = picture.samples() else {
            panic!("the samples are not bytes")
        };
        into.copy_from_slice(&samples[at..][..len]);
        DONE
    })
}

/// [`drc_picture_get8`] of 16-bit samples.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_get16(
    picture: *mut DrcPicture,
    at: usize,
    into: *mut u16,
    len: usize,
) -> u32 {
    guarded(|| {
        let Samples::U16(samples) = (unsafe { (*picture).samples() }) else {
            panic!("the samples are not 16-bit")
        };
        let samples = &samples[at..][..len];
        // SAFETY: room for `len` samples, lent for the call.
        unsafe { std::ptr::copy_nonoverlapping(samples.as_ptr(), into, len) };
        DONE
    })
}

/// Puts `from` over as many of the decoded picture's 8-bit samples, from the one at `at`.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_put8(
    picture: *mut DrcPicture,
    at: usize,
    from: *const u8,
    len: usize,
) -> u32 {
    guarded(|| {
        let (picture, from) = unsafe { (&mut *picture, lent(from, len)) };
        let Samples::U8(samples) = picture.samples() else {
            panic!("the samples are not bytes")
        };
        samples[at..][..len].copy_from_slice(from);
        DONE
    })
}

/// [`drc_picture_put8`] of 16-bit samples.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_put16(
    picture: *mut DrcPicture,
    at: usize,
    from: *const u16,
    len: usize,
) -> u32 {
    guarded(|| {
        let Samples::U16(samples) = (unsafe { (*picture).samples() }) else {
            panic!("the samples are not 16-bit")
        };
        let samples = &mut samples[at..][..len];
        // SAFETY: `len` samples, lent for the call.
        unsafe { std::ptr::copy_nonoverlapping(from, samples.as_mut_ptr(), len) };
        DONE
    })
}

/// Turns the decoded picture, as it is, by an EXIF orientation from 1 to 8: a quarter turn into a second buffer, after which the first
/// is gone, anything else in place. `width` and `height` are then the picture's.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_turn(
    picture: *mut DrcPicture,
    orientation: u32,
    width: *mut u32,
    height: *mut u32,
) -> u32 {
    guarded(|| {
        let image = unsafe { (*picture).decoded() };
        let turn = u8::try_from(orientation)
            .ok()
            .and_then(Orientation::from_exif);
        image.apply_orientation(turn.expect("an EXIF orientation"));
        unsafe {
            width.write(image.width());
            height.write(image.height());
        }
        DONE
    })
}

/// A copy of the decoded picture as 8-bit RGBA, by the library's conversion, handed over. The picture stays as it is.
#[no_mangle]
pub unsafe extern "C" fn drc_picture_copied(picture: *mut DrcPicture, out: *mut DrcBytes) -> u32 {
    guarded(|| {
        unsafe { bytes::give(out, (*picture).decoded().to_rgba8().into_raw()) };
        DONE
    })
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
