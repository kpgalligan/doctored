//! The lossless JPEG XL encoder, `zune-jpegxl`'s "simple" one.

use zune_jpeg::zune_core::bit_depth::BitDepth;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::EncoderOptions;
use zune_jpegxl::JxlSimpleEncoder;

use crate::{bytes, guarded, lent, refused, DrcBytes, DONE};

/// Encodes `samples`, 8 bits each, of `width` × `height` pixels of `channels` (1 gray, 2 gray and alpha, 3 RGB, 4 RGBA)
/// as a bare codestream in `out`. The library's error has no `Display`; its text is the `Debug` one, with its line end.
#[no_mangle]
pub unsafe extern "C" fn drc_jxl_encode(
    samples: *const u8,
    len: usize,
    width: usize,
    height: usize,
    channels: u32,
    out: *mut DrcBytes,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let space = match channels {
            1 => ColorSpace::Luma,
            2 => ColorSpace::LumaA,
            3 => ColorSpace::RGB,
            4 => ColorSpace::RGBA,
            _ => ColorSpace::Unknown,
        };
        let options = EncoderOptions::new(width, height, space, BitDepth::Eight);
        let mut stream = Vec::new();
        match JxlSimpleEncoder::new(unsafe { lent(samples, len) }, options).encode(&mut stream) {
            Ok(_) => {
                unsafe { bytes::give(out, stream) };
                DONE
            }
            Err(e) => unsafe { refused(error, format!("{e:?}")) },
        }
    })
}
