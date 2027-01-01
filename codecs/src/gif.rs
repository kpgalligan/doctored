//! A GIF's palette indices, verbatim, both ways: the `gif` crate.

use std::borrow::Cow;
use std::io::Cursor;
use std::num::NonZeroU64;

use ::gif::{ColorOutput, DecodeOptions, Decoder, Encoder, Frame, MemoryLimit};

use crate::{freed, guarded, handle, lent, refused, DrcBytes, DrcSink, DONE};

/// Writes a GIF of one frame, `indices` of `width` × `height` into `palette` (RGB triples), its `transparent` index or −1,
/// to `sink`, which the caller flushes.
#[no_mangle]
pub unsafe extern "C" fn drc_gif_encode(
    width: u16,
    height: u16,
    palette: *const u8,
    palette_len: usize,
    transparent: i32,
    indices: *const u8,
    indices_len: usize,
    sink: *const DrcSink,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let (palette, indices) =
            unsafe { (lent(palette, palette_len), lent(indices, indices_len)) };
        let written = Encoder::new(unsafe { *sink }, width, height, palette).and_then(|mut gif| {
            gif.write_frame(&Frame {
                width,
                height,
                transparent: u8::try_from(transparent).ok(),
                buffer: Cow::Borrowed(indices),
                ..Default::default()
            })?;
            gif.into_inner()
        });
        match written {
            Ok(_) => DONE,
            Err(e) => unsafe { refused(error, e) },
        }
    })
}

/// A GIF being read, its first frame decoded.
pub struct DrcGif {
    /// The frame is its own.
    _decoder: Decoder<Cursor<&'static [u8]>>,
}

/// A frame's size and its indices, which are the handle's. `found` is 0 when the file holds no frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct DrcFrame {
    pub data: usize,
    pub len: usize,
    pub width: u16,
    pub height: u16,
    pub found: u32,
}

/// Reads the first frame of the GIF `data`, which the handle keeps until it is freed, holding at most `limit` bytes of
/// samples (at least 1).
#[no_mangle]
pub unsafe extern "C" fn drc_gif_open(
    data: *const u8,
    len: usize,
    limit: u64,
    frame: *mut DrcFrame,
    out: *mut *mut DrcGif,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let mut options = DecodeOptions::new();
        options.set_color_output(ColorOutput::Indexed);
        let limit = NonZeroU64::new(limit).unwrap_or(NonZeroU64::MIN);
        options.set_memory_limit(MemoryLimit::Bytes(limit));
        let read = options
            .read_info(Cursor::new(unsafe { lent(data, len) }))
            .and_then(|mut decoder| {
                let found = decoder.read_next_frame()?.map(|read| DrcFrame {
                    data: read.buffer.as_ptr() as usize,
                    len: read.buffer.len(),
                    width: read.width,
                    height: read.height,
                    found: 1,
                });
                Ok((decoder, found.unwrap_or_default()))
            });
        match read {
            Ok((decoder, found)) => {
                unsafe {
                    frame.write(found);
                    out.write(handle(DrcGif { _decoder: decoder }));
                }
                DONE
            }
            Err(e) => unsafe { refused(error, e) },
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn drc_gif_free(gif: *mut DrcGif) {
    unsafe { freed(gif) };
}
