//! A PNG as its file holds it, by the `png` crate alone: its rows or its whole picture, no sample converted, and one written of
//! samples at any depth. `picture.rs` has the forms the `image` crate makes of one.

use std::borrow::Cow;

use ::png::{BitDepth, ColorType, Decoder, Encoder, EncodingError, Info, Limits, Reader};

use crate::source::From;
use crate::{
    freed, guarded, handle, lent, lent_mut, refused, DrcBytes, DrcLent, DrcSink, DrcSource, DONE,
    GRAY, GRAY_ALPHA, PALETTE, RGB, RGB_ALPHA,
};

/// A PNG whose chunks before the image data are read.
pub struct DrcPng(Reader<From>);

/// What the header says: the size, [`GRAY`] and its like, the bits of a sample, whether the rows are interlaced; and the bytes
/// of a whole row and of the whole picture, a row's last byte filled up where samples are smaller.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrcPngInfo {
    pub width: u32,
    pub height: u32,
    pub kind: u32,
    pub bits: u32,
    pub interlaced: u32,
    pub line: usize,
    pub bytes: usize,
}

/// Opens the PNG `data`, or where `source` is not NULL what it reads from where it is; the handle keeps either until it is
/// freed. `limit` is the most bytes the library may hold beside what it is lent: for a row, a profile, a text.
#[no_mangle]
pub unsafe extern "C" fn drc_png_open(
    data: *const u8,
    len: usize,
    source: *const DrcSource,
    limit: usize,
    out: *mut *mut DrcPng,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let from = unsafe { From::new(data, len, source) };
        match Decoder::new_with_limits(from, Limits { bytes: limit }).read_info() {
            Ok(reader) => {
                unsafe { out.write(handle(DrcPng(reader))) };
                DONE
            }
            Err(e) => unsafe { refused(error, e) },
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn drc_png_info(png: *mut DrcPng, out: *mut DrcPngInfo) -> u32 {
    guarded(|| {
        let reader = unsafe { &(*png).0 };
        let size = line(reader).zip(reader.output_buffer_size());
        let (line, bytes) = size.expect("the library refused a size past memory's");
        let found = reader.info();
        let info = DrcPngInfo {
            width: found.width,
            height: found.height,
            kind: match found.color_type {
                ColorType::Grayscale => GRAY,
                ColorType::GrayscaleAlpha => GRAY_ALPHA,
                ColorType::Rgb => RGB,
                ColorType::Rgba => RGB_ALPHA,
                ColorType::Indexed => PALETTE,
            },
            bits: found.bit_depth as u32,
            interlaced: found.interlaced.into(),
            line,
            bytes,
        };
        unsafe { out.write(info) };
        DONE
    })
}

fn line(reader: &Reader<From>) -> Option<usize> {
    reader.output_line_size(reader.info().width)
}

#[no_mangle]
pub unsafe extern "C" fn drc_png_free(png: *mut DrcPng) {
    unsafe { freed(png) };
}

/// Decodes the next row into `into`, its samples big-endian, and says in `found` whether there was one: after the last, what is
/// left of the image data is read and checked, and there is none. `count` is the row's bytes. One that is longer than `into` is
/// decoded and not handed over. An interlaced picture's rows are those of its seven passes.
#[no_mangle]
pub unsafe extern "C" fn drc_png_row(
    png: *mut DrcPng,
    into: *mut u8,
    len: usize,
    found: *mut u32,
    count: *mut usize,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let (reader, into) = unsafe { (&mut (*png).0, lent_mut(into, len)) };
        // Straight into the buffer where every row is as long as the picture is wide.
        let plain = !reader.info().interlaced;
        let read = match line(reader) {
            Some(line) if plain && line <= into.len() => {
                reader.read_row(into).map(|row| row.map(|_| line))
            }
            _ => reader.next_row().map(|row| {
                row.map(|row| {
                    let row = row.data();
                    if let Some(into) = into.get_mut(..row.len()) {
                        into.copy_from_slice(row);
                    }
                    row.len()
                })
            }),
        };
        match read {
            Ok(row) => {
                unsafe {
                    found.write(row.is_some().into());
                    count.write(row.unwrap_or(0));
                }
                DONE
            }
            Err(e) => unsafe { refused(error, e) },
        }
    })
}

/// A picture decoded: its size and the bytes of its rows. An animation's is its first frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrcPngFrame {
    pub width: u32,
    pub height: u32,
    pub line: usize,
}

/// Decodes the whole picture into `into`, which has room for [`DrcPngInfo`]'s `bytes`, its passes put together.
#[no_mangle]
pub unsafe extern "C" fn drc_png_frame(
    png: *mut DrcPng,
    into: *mut u8,
    len: usize,
    out: *mut DrcPngFrame,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let (reader, into) = unsafe { (&mut (*png).0, lent_mut(into, len)) };
        match reader.next_frame(into) {
            Ok(frame) => {
                unsafe {
                    out.write(DrcPngFrame {
                        width: frame.width,
                        height: frame.height,
                        line: frame.line_size,
                    });
                }
                DONE
            }
            Err(e) => unsafe { refused(error, e) },
        }
    })
}

/// What a PNG to write is: its size, its kind ([`GRAY`] and its like) and the bits of a sample, and the chunks the library
/// makes, each where its buffer is not NULL: PLTE, tRNS, iCCP (the profile, which the library deflates) and eXIf.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct DrcPngForm {
    pub width: u32,
    pub height: u32,
    pub kind: u32,
    pub bits: u32,
    pub palette: DrcLent,
    pub alphas: DrcLent,
    pub icc: DrcLent,
    pub exif: DrcLent,
}

impl DrcPngForm {
    pub(crate) fn depth(&self) -> (ColorType, BitDepth) {
        let kind = match self.kind {
            GRAY => ColorType::Grayscale,
            GRAY_ALPHA => ColorType::GrayscaleAlpha,
            RGB => ColorType::Rgb,
            RGB_ALPHA => ColorType::Rgba,
            PALETTE => ColorType::Indexed,
            other => panic!("no PNG has samples of kind {other}"),
        };
        let bits = u8::try_from(self.bits).ok().and_then(BitDepth::from_u8);
        (kind, bits.expect("a PNG's bits"))
    }
}

/// Writes `data`, whole rows of `form`'s samples, big-endian, each row's last byte filled up, as a PNG into `sink`, at the
/// library's own compression and filter, and flushes it. A writer that fails at any byte refuses, the last chunk's included.
#[no_mangle]
pub unsafe extern "C" fn drc_png_encode(
    form: *const DrcPngForm,
    data: *const u8,
    len: usize,
    sink: *const DrcSink,
    error: *mut DrcBytes,
) -> u32 {
    guarded(|| {
        let (form, data, sink) = unsafe { (*form, lent(data, len), *sink) };
        let mut info = Info::with_size(form.width, form.height);
        (info.color_type, info.bit_depth) = form.depth();
        // SAFETY: the caller's buffers, lent for the call.
        unsafe {
            info.palette = form.palette.get().map(Cow::Borrowed);
            info.trns = form.alphas.get().map(Cow::Borrowed);
            info.icc_profile = form.icc.get().map(Cow::Borrowed);
            info.exif_metadata = form.exif.get().map(Cow::Borrowed);
        }
        let write = || -> Result<(), EncodingError> {
            let mut writer = Encoder::with_info(sink, info)?.write_header()?;
            writer.write_image_data(data)?;
            writer.finish()
        };
        match write() {
            Ok(()) => DONE,
            Err(e) => unsafe { refused(error, e) },
        }
    })
}
