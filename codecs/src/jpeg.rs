//! A JPEG's own planes, converted to nothing: `zune-jpeg`, set as `image` sets it.

use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

use crate::{bytes, freed, guarded, handle, lent, refused, DrcBytes, DONE};

/// What a JPEG's samples are.
pub const OTHER: u32 = 0;
pub const GRAY: u32 = 1;
pub const YCBCR: u32 = 2;
pub const RGB: u32 = 3;
pub const CMYK: u32 = 4;
pub const YCCK: u32 = 5;

/// A JPEG whose header is read.
pub struct DrcJpeg(JpegDecoder<ZCursor<&'static [u8]>>);

/// What its header says: the samples' space, or [`OTHER`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct DrcJpegInfo {
    pub width: usize,
    pub height: usize,
    pub components: u32,
    pub space: u32,
}

/// Lenient, and no cap on a side: `image` 0.25's `JpegDecoder::new`, so that one reads what the other does.
fn options() -> DecoderOptions {
    DecoderOptions::default()
        .set_strict_mode(false)
        .set_max_width(usize::MAX)
        .set_max_height(usize::MAX)
}

fn stated(decoder: &JpegDecoder<ZCursor<&'static [u8]>>) -> DrcJpegInfo {
    let (width, height) = decoder.dimensions().unwrap_or_default();
    DrcJpegInfo {
        width,
        height,
        components: decoder.info().map_or(0, |info| info.components.into()),
        space: match decoder.input_colorspace() {
            Some(ColorSpace::Luma) => GRAY,
            Some(ColorSpace::YCbCr) => YCBCR,
            Some(ColorSpace::RGB) => RGB,
            Some(ColorSpace::CMYK) => CMYK,
            Some(ColorSpace::YCCK) => YCCK,
            _ => OTHER,
        },
    }
}

/// Reads the header of the JPEG `data`, which the handle keeps until it is freed, and decodes nothing.
#[no_mangle]
pub unsafe extern "C" fn drc_jpeg_open(
    data: *const u8,
    len: usize,
    info: *mut DrcJpegInfo,
    out: *mut *mut DrcJpeg,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let data = ZCursor::new(unsafe { lent(data, len) });
        let mut decoder = JpegDecoder::new_with_options(data, options());
        if let Err(e) = decoder.decode_headers() {
            return unsafe { refused(error, e) };
        }
        unsafe {
            info.write(stated(&decoder));
            out.write(handle(DrcJpeg(decoder)));
        }
        DONE
    })
}

/// Decodes it, once: its samples as the file holds them, row by row, in `out`, and what it then says of itself in `info`.
#[no_mangle]
pub unsafe extern "C" fn drc_jpeg_samples(
    jpeg: *mut DrcJpeg,
    info: *mut DrcJpegInfo,
    out: *mut DrcBytes,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let decoder = &mut unsafe { &mut *jpeg }.0;
        // Output = input: zune then copies the raw planes and converts
        // nothing.
        if let Some(space) = decoder.input_colorspace() {
            decoder.set_options(options().jpeg_set_out_colorspace(space));
        }
        match decoder.decode() {
            Ok(samples) => {
                unsafe {
                    info.write(stated(decoder));
                    bytes::give(out, samples);
                }
                DONE
            }
            Err(e) => unsafe { refused(error, e) },
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn drc_jpeg_free(jpeg: *mut DrcJpeg) {
    unsafe { freed(jpeg) };
}
