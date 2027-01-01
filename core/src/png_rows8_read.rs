//! The banded 8-bit native reader (13C-2b): a byte layer plane, channel
//! plane or embedded 8-bit source stored in the writer's form is decoded row
//! by row through png's own row reader (`png::Reader::next_row`,
//! `Transformations::IDENTITY`) straight into 256×256 tiles
//! (`TilePlane::from_rows_with_job`), and a raw mask record is read one row
//! at a time from its span. So an open holds one PNG row, png's small
//! unfiltering window and one tile band beside the decoded tiles, instead of
//! the decoder's whole-plane buffer and the file it was read from.
//!
//! **The master copy** of the shape is `precision_png_rows::decode_native_png`
//! (the RGBA16 reader: limits, identity transformations, the header re-check,
//! `next_row` into the plane, the truncated, row-length and extra-row
//! refusals). This is its twin because the samples and colour types differ:
//! an 8-bit row is copied straight into `[u8; 4]` or `u8` samples, where a
//! 16-bit one is big-endian pairs, and a gray plane is colour type 0.
//!
//! **The writer's form** ([`writer_form`]) is what `png_rows8` writes, and
//! what `image`'s `PngEncoder` wrote before it: 8 bits, colour type 6 (RGBA)
//! or 0 (gray), not interlaced, and no chunk but IHDR, IDAT and IEND. Any
//! other stored PNG (an RGB, 16-bit, gray-alpha, interlaced or annotated one
//! from an older or another writer) is the caller's to decode whole, as the
//! reader always did.
//!
//! **A short IDAT length** ([`Form::ShortIdat`]). Releases 0.4.5 to 0.4.10
//! wrote an IDAT length 65,535 bytes too small when a plane took the stored
//! form and its filtered rows, `(channels·w + 1)·h` bytes, filled whole
//! 65,535-byte blocks: the length is one block short and everything else, the
//! record's own length included, is right. Such a plane is recognised from
//! all of it (`short_idat` of `blood/png_rows8_read.blood`) and its rows are read straight out of the
//! stored blocks. Anything that differs in one of those facts is read, and
//! refused, as it always was; a sound plane costs no further read. Those
//! releases' 8-bit flat PNGs have the same short length, behind whatever
//! chunks precede the IDAT: [`mend_flat_png`] puts the true one into the
//! bytes a flat open read, before anything decodes them.
//!
//! Errors are bare sentences; each caller adds its plane's prefix.
//! [`band_scratch8`] is what one plane holds beside its tiles, the 8-bit
//! reopen plan's transient (`drdc_reopen_plan`).
//!
//! The walks that tell the form and mend a flat PNG, and what a row takes of a stored block, are Blood's
//! (`blood/png_rows8_read.blood`), a chunk's head or a block a read.

use std::io::Read;

use crate::blood;
use crate::blood_host::{Hosted, Stored};
use crate::cancel_io::Polled;
use crate::job_control::JobContext;
use crate::native_stream::Payload;
use crate::png_rows8::Png8;
use crate::tile_store::{Sample, TilePlane};

/// The bytes before a writer's-form PNG's first stored block: the signature, IHDR, the IDAT's length and type and the zlib header.
const STREAM_HEAD_BYTES: usize = 33 + 8 + 2;

/// How a PNG in the writer's form is stored (module doc).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    /// A sound PNG, decoded by `png`.
    Sound,
    /// Stored blocks behind an IDAT length one block short.
    ShortIdat,
}

/// The banded reader's transient for one plane `width` pixels wide with
/// `channels` samples a pixel (`blood/png_rows8_read.blood`). Also png's own allocation
/// limit for the decode.
pub(crate) fn band_scratch8(width: u32, channels: u8) -> u64 {
    let mut out = 0;
    blood::png_band_scratch(width, channels.into(), &mut out);
    out
}

/// The writer's form `png` is in for `channels` (4: RGBA, colour type 6; 1:
/// gray, colour type 0): the PNG signature, an IHDR of bit depth 8, that
/// colour type, compression 0, filter 0 and interlace 0, and a chunk walk
/// that meets nothing but IHDR, IDAT and IEND and ends at the span's end, or
/// an IDAT the walk finds `short_idat`. Anything else, a malformed head or
/// chunk walk included, is `Ok(None)`, and the caller decodes the PNG whole.
/// `Err` when the span cannot be read, or when `job` is cancelled.
///
/// The walk reads one chunk head at a time, and a span of very many empty
/// chunks (only a hand-made file holds one: the writer emits three) would
/// be one long unpolled stretch, so it polls `job` once every
/// `job_control::EVERY_INTERVAL` (4096) chunks, through `JobContext::every`
/// counted from the first chunk: the writer's three never reach the
/// interval, so a native open of the writer's planes keeps its checkpoint
/// count. (The 16-bit reader's walk, `precision_png_rows::decode_native_png`
/// over `payload_chunks`, polls at every chunk.)
pub(crate) fn writer_form(
    png: &Payload<'_>,
    channels: u8,
    job: JobContext<'_>,
) -> Result<Option<Form>, String> {
    let read = |at: u64, out: &mut [u8]| png.read_at(at, out);
    let hosted = Hosted::<Stored>::new(&read);
    let mut out = 0;
    let context = hosted.context();
    let answer = blood::png_writer_form(png.len(), channels, &mut out, context, blood::host(&job));
    hosted.settle(answer)?;
    Ok(match out {
        1 => Some(Form::Sound),
        2 => Some(Form::ShortIdat),
        _ => None,
    })
}

/// The true length of a flat 8-bit PNG's IDAT written over a short one
/// (module doc): `bytes` is the whole file, and only the four bytes of that
/// length change; where they are is Blood's to say (`mend_flat`). `Err` only when `job` is cancelled
/// (polled as [`writer_form`]'s walk).
pub(crate) fn mend_flat_png(bytes: &mut [u8], job: JobContext<'_>) -> Result<(), String> {
    let (mut at, mut size) = (0, 0);
    {
        let png = Payload::Bytes(bytes);
        let read = |at: u64, out: &mut [u8]| png.read_at(at, out);
        let hosted = Hosted::<Stored>::new(&read);
        let context = hosted.context();
        let answer =
            blood::png_mend_flat(png.len(), &mut at, &mut size, context, blood::host(&job));
        hosted.settle(answer)?;
    }
    if size != 0 {
        bytes[at as usize..][..4].copy_from_slice(&size.to_be_bytes());
    }
    Ok(())
}

/// Decodes a writer's-form RGBA8 PNG of `dimensions` into a tiled plane, row
/// by row (module doc). Nothing is shared between tiles, as a decoded layer
/// plane never was.
pub(crate) fn decode_rgba8(
    png: &Payload<'_>,
    form: Form,
    dimensions: (u32, u32),
    job: JobContext<'_>,
) -> Result<TilePlane<[u8; 4]>, String> {
    decode(png, form, dimensions, 4, false, job, |data, row| {
        row.copy_from_slice(data.as_chunks::<4>().0);
    })
}

/// Decodes a writer's-form gray PNG of `dimensions` into a tiled plane, row
/// by row (module doc). A uniform tile is shared, so a uniform channel stays
/// a few tiles, as `GrayRaster::new` keeps one.
pub(crate) fn decode_gray8(
    png: &Payload<'_>,
    form: Form,
    dimensions: (u32, u32),
    job: JobContext<'_>,
) -> Result<TilePlane<u8>, String> {
    decode(png, form, dimensions, 1, true, job, |data, row| {
        row.copy_from_slice(data);
    })
}

/// A raw mask span (`w·h` bytes, row 0 first) as a tiled plane, one
/// `read_at` per row, a uniform tile shared as [`decode_gray8`] shares one.
/// The caller guarantees `w·h ≤ MAX_PIXELS`: the tile store refuses a larger
/// plane.
pub(crate) fn raw_gray8(
    raw: &Payload<'_>,
    (width, height): (u32, u32),
    job: JobContext<'_>,
) -> Result<TilePlane<u8>, String> {
    if raw.len() != u64::from(width) * u64::from(height) {
        return Err("raw mask length differs from its dimensions".into());
    }
    TilePlane::from_rows_shared_with_job(
        width,
        height,
        |y, row| raw.read_at(u64::from(y) * u64::from(width), row),
        job,
    )
}

/// The row decode both PNG planes share: png's reader over the span through
/// `cancel_io::Polled`, limited to [`band_scratch8`], the header checked
/// against the form and `dimensions` the caller preflighted, each row handed
/// to `unpack`, then the end of the frame. A [`Form::ShortIdat`] plane's rows
/// come from [`decode_stored`] instead.
fn decode<S: Sample>(
    png: &Payload<'_>,
    form: Form,
    (width, height): (u32, u32),
    channels: u8,
    share: bool,
    job: JobContext<'_>,
    unpack: impl Fn(&[u8], &mut [S]),
) -> Result<TilePlane<S>, String> {
    job.check()?;
    if form == Form::ShortIdat {
        return decode_stored(png, (width, height), channels, share, job, unpack);
    }
    let limit = usize::try_from(band_scratch8(width, channels))
        .map_err(|_| "PNG exceeds the decoder limit")?;
    let mut decoder =
        png::Decoder::new_with_limits(Polled::new(png.reader(), job), png::Limits { bytes: limit });
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let info = reader.info();
    let colour = if channels == 4 {
        png::ColorType::Rgba
    } else {
        png::ColorType::Grayscale
    };
    if info.interlaced
        || (info.width, info.height) != (width, height)
        || info.bit_depth != png::BitDepth::Eight
        || info.color_type != colour
    {
        return Err("PNG header changed after preflight".into());
    }
    job.check()?;
    let row_bytes = usize::from(channels) * width as usize;
    let fill = |_: u32, row: &mut [S]| -> Result<(), String> {
        let data = reader
            .next_row()
            .map_err(|e| e.to_string())?
            .ok_or("PNG is truncated")?
            .data();
        if data.len() != row_bytes {
            return Err("PNG row length differs".into());
        }
        unpack(data, row);
        Ok(())
    };
    let plane = tiled((width, height), share, job, fill)?;
    // The end of the frame: png advances over the rest of the image data,
    // checking its CRCs, as its whole-frame read does.
    if reader.next_row().map_err(|e| e.to_string())?.is_some() {
        return Err("PNG has extra rows".into());
    }
    job.check()?;
    Ok(plane)
}

/// The tiles of the rows `fill` answers, a uniform tile shared with `share`.
fn tiled<S: Sample>(
    (width, height): (u32, u32),
    share: bool,
    job: JobContext<'_>,
    fill: impl FnMut(u32, &mut [S]) -> Result<(), String>,
) -> Result<TilePlane<S>, String> {
    if share {
        TilePlane::from_rows_shared_with_job(width, height, fill, job)
    } else {
        TilePlane::from_rows_with_job(width, height, fill, job)
    }
}

/// The rows of a [`Form::ShortIdat`] plane: the stored blocks read in order,
/// each row's filter byte (0, which `short_idat` checked) and the block
/// headers stepped over. Holds one row beside the reader.
fn decode_stored<S: Sample>(
    png: &Payload<'_>,
    (width, height): (u32, u32),
    channels: u8,
    share: bool,
    job: JobContext<'_>,
    unpack: impl Fn(&[u8], &mut [S]),
) -> Result<TilePlane<S>, String> {
    let row_bytes = usize::from(channels) * width as usize;
    let form = Png8 {
        width,
        height,
        channels,
        after_ihdr: &[],
        before_iend: &[],
    };
    if form.length(form.stored_len()?) != png.len() {
        return Err("PNG header changed after preflight".into());
    }
    let mut line = Vec::new();
    line.try_reserve_exact(row_bytes + 1)
        .map_err(|_| "could not allocate native input")?;
    line.resize(row_bytes + 1, 0_u8);
    let mut blocks = StoredBlocks {
        input: Polled::new(png.reader(), job),
        left: 0,
    };
    // Up to the first block: the PNG's head and the zlib header.
    blocks
        .input
        .read_exact(&mut [0_u8; STREAM_HEAD_BYTES])
        .map_err(|e| e.to_string())?;
    let plane = tiled((width, height), share, job, |_, row: &mut [S]| {
        blocks.fill(&mut line).map_err(|e| e.to_string())?;
        unpack(&line[1..], row);
        Ok(())
    })?;
    job.check()?;
    Ok(plane)
}

/// The data of full stored blocks, one after another.
struct StoredBlocks<R> {
    input: R,
    /// What is left of the block at hand.
    left: usize,
}

impl<R: Read> StoredBlocks<R> {
    fn fill(&mut self, mut out: &mut [u8]) -> std::io::Result<()> {
        while !out.is_empty() {
            let (mut header, mut take) = (0, 0);
            blood::png_stored_step(&mut self.left, out.len(), &mut header, &mut take);
            self.input.read_exact(&mut [0_u8; 8][..header])?;
            let (run, rest) = out.split_at_mut(take);
            self.input.read_exact(run)?;
            out = rest;
        }
        Ok(())
    }
}

/// The rows of `lengths` that `StoredBlocks` reads out of `blocks`: the parity test's.
pub(crate) fn stored_rows(blocks: &[u8], lengths: &[usize]) -> std::io::Result<Vec<Vec<u8>>> {
    let mut blocks = StoredBlocks {
        input: blocks,
        left: 0,
    };
    let read = |&length| {
        let mut row = vec![0; length];
        blocks.fill(&mut row).map(|()| row)
    };
    lengths.iter().map(read).collect()
}
