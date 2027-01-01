//! A TIFF read: its tags by number, its strips and tiles, its samples into the caller's buffers. The `tiff` crate.

use std::io::Cursor;

use ::tiff::decoder::{BufferLayoutPreference, ChunkType, Decoder, DecodingSampleType, Limits};
use ::tiff::tags::{SampleFormat, Tag};
use ::tiff::{ColorType, TiffError, TiffResult, TiffUnsupportedError};

use crate::source::From;
use crate::{
    bytes, freed, guarded, handle, lent, lent_mut, refused, DrcBytes, DrcSource, BANDS, CMYK,
    CMYK_ALPHA, DONE, F16, F32, F64, GRAY, GRAY_ALPHA, I16, I32, I64, I8, OTHER, RGB, RGB_ALPHA,
    U16, U32, U64, U8, YCBCR,
};

/// A TIFF at one of its images, the first when it is opened.
pub struct DrcTiff {
    /// None only while its limits change hands.
    decoder: Option<Decoder<From>>,
    limits: Limits,
    /// The numbers [`drc_tiff_numbers`] found, until they are copied.
    numbers: Vec<u64>,
}

impl DrcTiff {
    fn decoder(&mut self) -> &mut Decoder<From> {
        self.decoder.as_mut().expect("a TIFF's decoder")
    }
}

/// A call about the image, and a refusal's text told.
///
/// # Safety
/// `tiff` is a handle that is not freed, and `error` as [`refused`]'s.
unsafe fn told(
    tiff: *mut DrcTiff,
    error: *mut DrcBytes,
    call: impl FnOnce(&mut DrcTiff) -> TiffResult<()>,
) -> u32 {
    guarded(|| match call(unsafe { &mut *tiff }) {
        Ok(()) => DONE,
        Err(e) => unsafe { refused(error, e) },
    })
}

unsafe fn opened(from: From, out: *mut *mut DrcTiff, error: *mut DrcBytes) -> u32 {
    guarded(|| match Decoder::new(from) {
        Ok(decoder) => {
            let tiff = DrcTiff {
                decoder: Some(decoder),
                limits: Limits::default(),
                numbers: Vec::new(),
            };
            unsafe { out.write(handle(tiff)) };
            DONE
        }
        Err(e) => unsafe { refused(error, e) },
    })
}

/// Reads the header and first directory of the TIFF `data`, which the handle keeps until it is freed, under the library's
/// own limits ([`DrcTiffLimits`]'s default).
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_open(
    data: *const u8,
    len: usize,
    out: *mut *mut DrcTiff,
    error: *mut DrcBytes,
) -> u32 {
    unsafe { opened(From::Lent(Cursor::new(lent(data, len))), out, error) }
}

/// The same through `source`, which is at the file's first byte and whose context has to outlast the handle.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_open_from(
    source: *const DrcSource,
    out: *mut *mut DrcTiff,
    error: *mut DrcBytes,
) -> u32 {
    unsafe { opened(From::Called(*source), out, error) }
}

#[no_mangle]
pub unsafe extern "C" fn drc_tiff_free(tiff: *mut DrcTiff) {
    unsafe { freed(tiff) };
}

/// The library's limits, in bytes: of a whole image's or chunk's samples, and of a tag's values as the library holds them, 32
/// bytes each; of a strip or tile as the file holds it; and of a tag's values, which `tiff` 0.11.3 has and looks at nowhere.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrcTiffLimits {
    pub decoding: usize,
    pub intermediate: usize,
    pub value: usize,
}

impl Default for DrcTiffLimits {
    fn default() -> Self {
        let own = Limits::default();
        Self {
            decoding: own.decoding_buffer_size,
            intermediate: own.intermediate_buffer_size,
            value: own.ifd_value_size,
        }
    }
}

/// The limits from here on.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_limit(tiff: *mut DrcTiff, limits: *const DrcTiffLimits) {
    let (tiff, given) = unsafe { (&mut *tiff, *limits) };
    tiff.limits.decoding_buffer_size = given.decoding;
    tiff.limits.intermediate_buffer_size = given.intermediate;
    tiff.limits.ifd_value_size = given.value;
    let limits = tiff.limits.clone();
    tiff.decoder = tiff.decoder.take().map(|d| d.with_limits(limits));
}

/// The image: whether it is cut into tiles, not strips, and whether another image follows.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrcTiffInfo {
    pub width: u32,
    pub height: u32,
    pub tiled: u32,
    pub more: u32,
}

#[no_mangle]
pub unsafe extern "C" fn drc_tiff_info(
    tiff: *mut DrcTiff,
    out: *mut DrcTiffInfo,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(tiff, error, |tiff| {
            let decoder = tiff.decoder();
            let (width, height) = decoder.dimensions()?;
            out.write(DrcTiffInfo {
                width,
                height,
                tiled: (decoder.get_chunk_type() == ChunkType::Tile).into(),
                more: decoder.more_images().into(),
            });
            Ok(())
        })
    }
}

/// Goes on to the next image and reads its directory.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_next(tiff: *mut DrcTiff, error: *mut DrcBytes) -> u32 {
    unsafe { told(tiff, error, |tiff| tiff.decoder().next_image()) }
}

/// What a pixel is: [`GRAY`] and its like, the bits of a sample, and how many samples.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrcTiffColour {
    pub kind: u32,
    pub bits: u32,
    pub samples: u32,
}

/// The image's colour type, and in `name`, unless it is NULL, what the library calls it.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_colour(
    tiff: *mut DrcTiff,
    out: *mut DrcTiffColour,
    name: *mut DrcBytes,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(tiff, error, |tiff| {
            let colour = tiff.decoder().colortype()?;
            out.write(DrcTiffColour {
                kind: match colour {
                    ColorType::Gray(_) => GRAY,
                    ColorType::GrayA(_) => GRAY_ALPHA,
                    ColorType::RGB(_) => RGB,
                    ColorType::RGBA(_) => RGB_ALPHA,
                    ColorType::CMYK(_) => CMYK,
                    ColorType::CMYKA(_) => CMYK_ALPHA,
                    ColorType::YCbCr(_) => YCBCR,
                    ColorType::Multiband { .. } => BANDS,
                    _ => OTHER,
                },
                bits: colour.bit_depth().into(),
                samples: colour.num_samples().into(),
            });
            if !name.is_null() {
                bytes::give(name, format!("{colour:?}").into_bytes());
            }
            Ok(())
        })
    }
}

// ---- tags -------------------------------------------------------------------

/// A tag of the image's directory: its field type's code and how many values it has. 0 and 0 when there is none.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_entry(
    tiff: *mut DrcTiff,
    tag: u16,
    kind: *mut u16,
    count: *mut u64,
) -> u32 {
    guarded(|| {
        let ifd = unsafe { &mut *tiff }.decoder().image_ifd();
        let entry = ifd.find_entry(Tag::from_u16_exhaustive(tag));
        unsafe {
            kind.write(entry.as_ref().map_or(0, |e| e.field_type().to_u16()));
            count.write(entry.as_ref().map_or(0, |e| e.count()));
        }
        DONE
    })
}

fn numbers<T: TryFrom<u64> + Into<u64>>(
    decoder: &mut Decoder<From>,
    tag: u16,
    all: bool,
) -> TiffResult<Vec<u64>> {
    let tag = Tag::from_u16_exhaustive(tag);
    if !all {
        let one = decoder.find_tag_unsigned::<T>(tag)?;
        return Ok(one.into_iter().map(T::into).collect());
    }
    let values = decoder.find_tag_unsigned_vec::<T>(tag)?.unwrap_or_default();
    Ok(values.into_iter().map(T::into).collect())
}

/// Reads a tag's one number, or with `all` not 0 every one of its list, and refuses one that is no unsigned number of `bits`
/// bits: 16, 32 or 64. `count` is how many there are, 0 for an absent tag. The handle has them for [`drc_tiff_kept`], until
/// this is asked again.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_numbers(
    tiff: *mut DrcTiff,
    tag: u16,
    bits: u32,
    all: u32,
    count: *mut u64,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(tiff, error, |tiff| {
            tiff.numbers = Vec::new();
            let (decoder, all) = (tiff.decoder(), all != 0);
            let found = match bits {
                16 => numbers::<u16>(decoder, tag, all)?,
                32 => numbers::<u32>(decoder, tag, all)?,
                _ => numbers::<u64>(decoder, tag, all)?,
            };
            count.write(found.len() as u64);
            tiff.numbers = found;
            Ok(())
        })
    }
}

/// Copies `len` of the numbers [`drc_tiff_numbers`] found, from the one at `at`. Once the last of them is copied, the
/// handle has them no more.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_kept(
    tiff: *mut DrcTiff,
    at: usize,
    out: *mut u64,
    len: usize,
) -> u32 {
    guarded(|| {
        let tiff = unsafe { &mut *tiff };
        let numbers = &tiff.numbers[at..][..len];
        unsafe { std::ptr::copy_nonoverlapping(numbers.as_ptr(), out, len) };
        if at + len == tiff.numbers.len() {
            tiff.numbers = Vec::new();
        }
        DONE
    })
}

/// A tag's bytes as the file has them, whatever its type (a text, rationals, a profile), from its byte `at` into `into`, as
/// many as there are and it has room for. `read` is how many, 0 for an absent tag.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_bytes(
    tiff: *mut DrcTiff,
    tag: u16,
    at: u64,
    into: *mut u8,
    len: usize,
    read: *mut usize,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(tiff, error, |tiff| {
            let tag = Tag::from_u16_exhaustive(tag);
            let mut ifd = tiff.decoder().image_ifd();
            let found = ifd.find_tag_bytes(tag, lent_mut(into, len), at)?;
            read.write(found.unwrap_or(0));
            Ok(())
        })
    }
}

/// A tag's list of bytes, handed over. Refuses an absent tag, one of another type and one past the limit.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_octets(
    tiff: *mut DrcTiff,
    tag: u16,
    out: *mut DrcBytes,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(tiff, error, |tiff| {
            let tag = Tag::from_u16_exhaustive(tag);
            bytes::give(out, tiff.decoder().get_tag_u8_vec(tag)?);
            Ok(())
        })
    }
}

// ---- samples ----------------------------------------------------------------

/// The buffer samples need: their type ([`U8`] and its like), its bytes, and the bytes all of the image's planes take, which
/// is more than `len` when only the first plane is to be read.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrcTiffLayout {
    pub kind: u32,
    pub len: usize,
    pub complete: usize,
}

/// The layout for `bytes` of the library's samples, as its `to_result_buffer` has it, refused past the limit.
fn layout(
    tiff: &mut DrcTiff,
    of: &BufferLayoutPreference,
    bytes: usize,
) -> TiffResult<DrcTiffLayout> {
    let (kind, size) = match of.sample_type {
        Some(DecodingSampleType::U8) => (U8, 1),
        Some(DecodingSampleType::U16) => (U16, 2),
        Some(DecodingSampleType::U32) => (U32, 4),
        Some(DecodingSampleType::U64) => (U64, 8),
        Some(DecodingSampleType::F16) => (F16, 2),
        Some(DecodingSampleType::F32) => (F32, 4),
        Some(DecodingSampleType::F64) => (F64, 8),
        Some(DecodingSampleType::I8) => (I8, 1),
        Some(DecodingSampleType::I16) => (I16, 2),
        Some(DecodingSampleType::I32) => (I32, 4),
        Some(DecodingSampleType::I64) => (I64, 8),
        // The sentences the library has for these where it makes the buffer itself.
        _ => {
            let why = match of.sample_format {
                SampleFormat::Uint | SampleFormat::Int | SampleFormat::IEEEFP => {
                    let bits = tiff.decoder().colortype()?.bit_depth();
                    TiffUnsupportedError::UnsupportedSampleDepth(bits)
                }
                other => TiffUnsupportedError::UnsupportedSampleFormat(vec![other]),
            };
            return Err(why.into());
        }
    };
    let count = bytes.div_ceil(size);
    if count > tiff.limits.decoding_buffer_size / size {
        return Err(TiffError::LimitsExceeded);
    }
    let (len, complete) = (count * size, of.complete_len);
    Ok(DrcTiffLayout {
        kind,
        len,
        complete,
    })
}

/// The buffer the image needs: of its first plane, or with `planes` not 0 of all of them, where the limit allows that many.
/// A chunky image is one plane.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_image_layout(
    tiff: *mut DrcTiff,
    planes: u32,
    out: *mut DrcTiffLayout,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(tiff, error, |tiff| {
            let of = tiff.decoder().image_buffer_layout()?;
            let all = planes != 0 && of.complete_len <= tiff.limits.decoding_buffer_size;
            let bytes = if all { of.complete_len } else { of.len };
            out.write(layout(tiff, &of, bytes)?);
            Ok(())
        })
    }
}

/// Decodes the image, as many of its planes as `into` has room for, in the machine's byte order.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_image(
    tiff: *mut DrcTiff,
    into: *mut u8,
    len: usize,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(tiff, error, |tiff| {
            tiff.decoder().read_image_bytes(lent_mut(into, len))
        })
    }
}

/// How many strips or tiles the image has.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_chunks(
    tiff: *mut DrcTiff,
    count: *mut u32,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(tiff, error, |tiff| {
            let decoder = tiff.decoder();
            count.write(match decoder.get_chunk_type() {
                ChunkType::Strip => decoder.strip_count()?,
                ChunkType::Tile => decoder.tile_count()?,
            });
            Ok(())
        })
    }
}

/// The buffer a strip or tile needs, one plane of it where the image has several.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_chunk_layout(
    tiff: *mut DrcTiff,
    chunk: u32,
    out: *mut DrcTiffLayout,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(tiff, error, |tiff| {
            let of = tiff.decoder().image_chunk_buffer_layout(chunk)?;
            out.write(layout(tiff, &of, of.len)?);
            Ok(())
        })
    }
}

/// Decodes one strip or tile into `into`, which has at least its layout's length.
#[no_mangle]
pub unsafe extern "C" fn drc_tiff_chunk(
    tiff: *mut DrcTiff,
    chunk: u32,
    into: *mut u8,
    len: usize,
    error: *mut DrcBytes,
) -> u32 {
    unsafe {
        told(tiff, error, |tiff| {
            tiff.decoder().read_chunk_bytes(chunk, lent_mut(into, len))
        })
    }
}
