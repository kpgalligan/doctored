//! doctored-codecs: the third-party codecs behind one C interface, for the Rust core while it lasts and for its Blood
//! half (`blood/codecs.blood` declares what Blood calls). Decisions: `designs/blood-port-codecs.md`.
//!
//! **What crosses.** Buffers, numbers and handles. No library type does, and nothing here knows a document, a file's
//! rules or a sentence of Doctored's: a caller says what to read, write and allow, and decides what an answer means.
//!
//! **Answers.** Each call that can fail answers a status:
//!
//! - [`DONE`];
//! - [`PANICKED`] (0): the library panicked, and the panic stopped here. Nothing was handed over; a handle it happened
//!   to may only be freed. The caller answers it as it answers a panic of its own;
//! - [`REFUSED`]: the library's own text is in `error`, unchanged, where the call has one;
//! - [`NO_ROOM`]: memory the call was asked to set aside could not be had;
//! - [`MORE`]: the lent buffer is full and the stream goes on.
//!
//! **Buffers.** A pointer with a length is lent for the call and never kept, unless the call says a handle keeps it.
//! What has a length nobody knows beforehand is handed over once as [`DrcBytes`], the library's own buffer and no copy,
//! and goes back with [`drc_bytes_free`]. NULL with a length of 0 is an empty buffer.
//!
//! **A caller's writer** is a [`DrcSink`]: its calls with a context. It may take less than it is offered, and its
//! failure is the library's `io::Error`, with its text, so a cancel stops a codec where a failed write would. **A
//! caller's reader** is a [`DrcSource`], by the same rules. **A caller's pixels** are [`DrcRuns`], a run of a row at a time,
//! for a library that asks for them one by one.
//!
//! No call may be made with a pointer to anything but what it names; each function's own text says the rest.

#![allow(clippy::missing_safety_doc)] // One rule for every call: the last sentence above.

mod bytes;
mod exr;
mod flate;
mod gif;
mod jpeg;
mod jxl;
mod picture;
mod picture_write;
mod png;
mod png_stream;
mod radiance;
mod resample;
mod sink;
mod source;
mod tiff;
mod tiff_write;

pub use bytes::{drc_bytes_free, drc_bytes_get, drc_bytes_put, DrcBytes};
pub use exr::{
    drc_exr_channel, drc_exr_check, drc_exr_free, drc_exr_headers, drc_exr_name, drc_exr_new,
    drc_exr_part, drc_exr_rgba, drc_exr_write, DrcExr, DrcExrPart, DrcRuns,
};
pub use flate::{drc_crc32, drc_deflate, drc_inflate, drc_inflate_grown, RAW, ZLIB};
pub use gif::{drc_gif_encode, drc_gif_free, drc_gif_open, DrcFrame, DrcGif};
pub use jpeg::{drc_jpeg_free, drc_jpeg_open, drc_jpeg_samples, DrcJpeg, DrcJpegInfo};
pub use jxl::drc_jxl_encode;
pub use picture::{
    drc_picture_as, drc_picture_copied, drc_picture_decode, drc_picture_free, drc_picture_get16,
    drc_picture_get8, drc_picture_icc, drc_picture_info, drc_picture_new, drc_picture_open,
    drc_picture_orientation, drc_picture_put16, drc_picture_put8, drc_picture_samples,
    drc_picture_sniff, drc_picture_turn, DrcPicture, DrcPictureInfo, DrcPictureLimits, BMP, GIF,
    JPEG, PNG, TIFF, UNKNOWN, WEBP,
};
pub use picture_write::{drc_picture_write, drc_png_write, DrcPictureForm};
pub use png::{
    drc_png_encode, drc_png_frame, drc_png_free, drc_png_info, drc_png_open, drc_png_row, DrcPng,
    DrcPngForm, DrcPngFrame, DrcPngInfo,
};
pub use png_stream::{
    drc_fast_clear, drc_fast_finish, drc_fast_free, drc_fast_new, drc_fast_pending, drc_fast_write,
    drc_stored_finish, drc_stored_free, drc_stored_new, drc_stored_size, drc_stored_write, DrcFast,
    DrcStored,
};
pub use radiance::{
    drc_radiance_free, drc_radiance_new, drc_radiance_open, drc_radiance_samples,
    drc_radiance_write, DrcRadiance, DrcRadianceInfo,
};
pub use resample::{
    drc_blur, drc_blur8, drc_resize8, CATMULL_ROM, GAUSSIAN, LANCZOS3, NEAREST, TRIANGLE,
};
pub use sink::{
    DrcFailure, DrcSeek, DrcSink, END_OF_FILE, FROM_END, FROM_HERE, FROM_START, INTERRUPTED,
};
pub use source::DrcSource;
pub use tiff::{
    drc_tiff_bytes, drc_tiff_chunk, drc_tiff_chunk_layout, drc_tiff_chunks, drc_tiff_colour,
    drc_tiff_entry, drc_tiff_free, drc_tiff_image, drc_tiff_image_layout, drc_tiff_info,
    drc_tiff_kept, drc_tiff_limit, drc_tiff_numbers, drc_tiff_octets, drc_tiff_open,
    drc_tiff_open_from, DrcTiff, DrcTiffColour, DrcTiffInfo, DrcTiffLayout, DrcTiffLimits,
};
pub use tiff_write::{
    drc_tiff_write_data, drc_tiff_write_directory, drc_tiff_write_end, drc_tiff_write_fields,
    drc_tiff_write_free, drc_tiff_write_header, drc_tiff_write_new, drc_tiff_write_picture,
    drc_tiff_write_samples, DrcTiffField, DrcTiffWriter,
};

pub const PANICKED: u32 = 0;
pub const DONE: u32 = 1;
pub const REFUSED: u32 = 3;
pub const NO_ROOM: u32 = 4;
pub const MORE: u32 = 5;

/// What a picture's samples are of; the three after [`YCCK`] have an alpha as well, and [`BANDS`] are samples nothing names.
pub const OTHER: u32 = 0;
pub const GRAY: u32 = 1;
pub const YCBCR: u32 = 2;
pub const RGB: u32 = 3;
pub const CMYK: u32 = 4;
pub const YCCK: u32 = 5;
pub const GRAY_ALPHA: u32 = 6;
pub const RGB_ALPHA: u32 = 7;
pub const CMYK_ALPHA: u32 = 8;
pub const BANDS: u32 = 9;
pub const PALETTE: u32 = 10;

/// A sample's type, in the machine's byte order. [`F16`]'s is the 16 bits of a half.
pub const U8: u32 = 1;
pub const U16: u32 = 2;
pub const U32: u32 = 3;
pub const U64: u32 = 4;
pub const F16: u32 = 5;
pub const F32: u32 = 6;
pub const F64: u32 = 7;
pub const I8: u32 = 8;
pub const I16: u32 = 9;
pub const I32: u32 = 10;
pub const I64: u32 = 11;

/// A call's body, its panic stopped here.
fn guarded(call: impl FnOnce() -> u32) -> u32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(call)).unwrap_or(PANICKED)
}

/// A lent buffer.
///
/// # Safety
/// `data` is good for `len` bytes, or `len` is 0.
unsafe fn lent<'a>(data: *const u8, len: usize) -> &'a [u8] {
    if len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(data, len) }
    }
}

/// A buffer a caller lends with others, inside a struct. NULL is none, which an empty one is not.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct DrcLent {
    pub data: *const u8,
    pub len: usize,
}

impl DrcLent {
    /// # Safety
    /// As [`lent`]'s.
    unsafe fn get<'a>(&self) -> Option<&'a [u8]> {
        (!self.data.is_null()).then(|| unsafe { lent(self.data, self.len) })
    }
}

/// A buffer lent to be written.
///
/// # Safety
/// As [`lent`]'s, and nothing else reads or writes it.
unsafe fn lent_mut<'a>(data: *mut u8, len: usize) -> &'a mut [u8] {
    if len == 0 {
        &mut []
    } else {
        unsafe { std::slice::from_raw_parts_mut(data, len) }
    }
}

/// A new handle.
fn handle<T>(value: T) -> *mut T {
    Box::into_raw(Box::new(value))
}

/// Frees a handle; NULL is none.
///
/// # Safety
/// `held` is one [`handle`] made, not freed before.
unsafe fn freed<T>(held: *mut T) {
    if !held.is_null() {
        // A library's destructor may panic too; there is nobody to tell.
        guarded(|| {
            drop(unsafe { Box::from_raw(held) });
            DONE
        });
    }
}

/// Puts a refusal's text in `error` and answers it.
///
/// # Safety
/// `error` is NULL or good for a write.
unsafe fn refused(error: *mut DrcBytes, text: impl std::fmt::Display) -> u32 {
    unsafe { bytes::give(error, text.to_string().into_bytes()) };
    REFUSED
}
