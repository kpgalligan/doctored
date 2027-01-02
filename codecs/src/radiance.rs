//! Radiance RGBE (`.hdr`), both ways, by the `image` crate's decoder and encoder.

use std::io::Cursor;

use ::image::codecs::hdr::{HdrDecoder, HdrEncoder};
use ::image::{ExtendedColorType, ImageDecoder, ImageEncoder};

use crate::{freed, guarded, handle, lent, lent_mut, refused, DrcBytes, DrcSink, DONE};

/// A file and, once it is opened, its decoder.
pub struct DrcRadiance {
    file: &'static [u8],
    decoder: Option<HdrDecoder<Cursor<&'static [u8]>>>,
}

/// What a header says: the size, and the products of its `EXPOSURE=` and its `COLORCORR=` lines, which the decoder applies to
/// nothing. `stated` has bit 0 for the one and bit 1 for the other.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrcRadianceInfo {
    pub width: u32,
    pub height: u32,
    pub stated: u32,
    pub exposure: f32,
    pub correction: [f32; 3],
}

/// The file `data`, which has to outlast the handle. Nothing is read yet.
#[no_mangle]
pub unsafe extern "C" fn drc_radiance_new(data: *const u8, len: usize) -> *mut DrcRadiance {
    let file = unsafe { lent(data, len) };
    handle(DrcRadiance {
        file,
        decoder: None,
    })
}

#[no_mangle]
pub unsafe extern "C" fn drc_radiance_free(radiance: *mut DrcRadiance) {
    unsafe { freed(radiance) };
}

/// Reads the header. With `strict` not 0 the file has to begin with the library's signature and hold nothing in its header that
/// the library does not know; without, it may begin with any line.
#[no_mangle]
pub unsafe extern "C" fn drc_radiance_open(
    radiance: *mut DrcRadiance,
    strict: u32,
    out: *mut DrcRadianceInfo,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let radiance = unsafe { &mut *radiance };
        let file = Cursor::new(radiance.file);
        let opened = if strict != 0 {
            HdrDecoder::new(file)
        } else {
            HdrDecoder::new_nonstrict(file)
        };
        match opened {
            Ok(decoder) => {
                let meta = decoder.metadata();
                let correction = meta.color_correction.map(|(r, g, b)| [r, g, b]);
                let stated =
                    u32::from(meta.exposure.is_some()) | u32::from(correction.is_some()) << 1;
                let told = DrcRadianceInfo {
                    width: meta.width,
                    height: meta.height,
                    stated,
                    exposure: meta.exposure.unwrap_or_default(),
                    correction: correction.unwrap_or_default(),
                };
                unsafe { out.write(told) };
                radiance.decoder = Some(decoder);
                DONE
            }
            Err(e) => unsafe { refused(error, e) },
        }
    })
}

/// Decodes the opened file's pixels into `into`, which has room for exactly those: 3 floats each, in the machine's byte order.
/// The decoder is gone after it.
#[no_mangle]
pub unsafe extern "C" fn drc_radiance_samples(
    radiance: *mut DrcRadiance,
    into: *mut u8,
    len: usize,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let (radiance, into) = unsafe { (&mut *radiance, lent_mut(into, len)) };
        let decoder = radiance.decoder.take().expect("an opened Radiance file");
        match decoder.read_image(into) {
            Ok(()) => DONE,
            Err(e) => unsafe { refused(error, e) },
        }
    })
}

/// Writes `data`, 3 floats a pixel in the machine's byte order, as a file into `sink`, which is not flushed: the library's own header,
/// and each row run-length coded where it is 8 to 32768 pixels wide.
#[no_mangle]
pub unsafe extern "C" fn drc_radiance_write(
    width: u32,
    height: u32,
    data: *const u8,
    len: usize,
    sink: *const DrcSink,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let (data, sink) = unsafe { (lent(data, len), *sink) };
        match HdrEncoder::new(sink).write_image(data, width, height, ExtendedColorType::Rgb32F) {
            Ok(()) => DONE,
            Err(e) => unsafe { refused(error, e) },
        }
    })
}
