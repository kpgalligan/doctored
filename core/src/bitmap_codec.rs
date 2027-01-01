//! The 1-bit files of a Bitmap document (#1 Bitmap phase 1c, KERNEL):
//! which PNG, TIFF and BMP files hold one packed plane ([`facts`], header
//! work only), their decode to `bitmap_method`'s plane ([`decode`]: MSB
//! first, 1 white, pad bits 0, every format), the PNG and BMP encoders and
//! the polarity flip PSD and the inverted file sources need
//! (`designs/bitmap-mode.md`). `bitmap_io` owns the open,
//! `bitmap_export` the kept export, `bitmap_psd` the PSD/PSB colour mode 0
//! files and `tiff_encode::encode_bilevel` the TIFF writer.
//!
//! # Which files
//!
//! * **PNG** — IHDR colour type 0 at bit depth 1, no `acTL` and no `tRNS`
//!   (a Bitmap document holds no alpha, so such a file keeps today's open,
//!   with its transparency). An `iCCP` must be a profile a Gray document
//!   takes (`gray_document::GrayPolicy::new` at 8 bits); an `sRGB` chunk is
//!   sGray; `gAMA` and `cHRM` are ignored. A row is `ceil(w/8)` bytes, 1
//!   white (PNG §7.2), so the rows are the plane as they stand.
//! * **TIFF** — a classic TIFF whose first directory holds Photometric 0
//!   (WhiteIsZero) or 1 (BlackIsZero) as a SHORT, one sample of 1 bit,
//!   SampleFormat absent or 1, PlanarConfiguration 1, FillOrder (266)
//!   absent or 1, no ExtraSamples, a Compression in
//!   `tiff_directory.decodes` of `blood/` and an ICC that is absent or Gray as
//!   above. The `tiff` crate (0.11.3) inverts WhiteIsZero samples itself and
//!   ignores FillOrder, so a WhiteIsZero file is decoded through the shared
//!   `Overlay` with Photometric patched to 1 (`indexed_tiff`'s patch) and
//!   inverted ONCE here by [`flip_polarity`].
//! * **BMP** — `BM`, a DIB header of 40, 108 or 124 bytes, one plane, 1 bpp,
//!   BI_RGB, 0 or 2 colours used and two palette entries that are exactly
//!   black and white, in either order; a white-first palette makes a bit 0
//!   white, so its rows are inverted by [`flip_polarity`]. Rows are padded
//!   to four bytes and stored bottom-up unless the height is negative. The
//!   header's pixels per metre are the resolution.
//!
//! Every other file answers `None` and keeps today's open: a palette PNG
//! stays Indexed, a 1-bit BMP of other colours stays RGB.
//!
//! # Pad bits
//!
//! A row's bits past the width are unspecified in every source (PNG §7.2,
//! BMP rows), and the plane holds them 0 (`BitmapPolicy::new` refuses a set
//! one), so [`decode`] ends every format with [`clear_pad_bits`], the ONE
//! pad-bit clear, which [`flip_polarity`] calls after it inverts.
//!
//! The headers both ways, a BMP's rows and the pad bits are Blood's (`blood/bitmap_codec.blood`); the codecs, a
//! profile's check and the stream a file is written through are here.

use std::borrow::Cow;
use std::io::{Cursor, Write};

use crate::bitmap_method::stride;
use crate::blood;
use crate::blood_host::reading;
use crate::cancel_io::{settle, Polled};
use crate::dr_image::Format;
use crate::gray_document::{GrayDepth, GrayPolicy};
use crate::job_control::JobContext;
use crate::metadata::{Resolution, PNG_SIGNATURE};
use crate::metadata_write::EncodeSidecar;
use crate::tiff_directory::{bytes_reader, Directory, Overlay};

/// `dr_path_bitmap_source`'s answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BitmapSource {
    Png = 1,
    Tiff = 2,
    Bmp = 3,
}

/// What the header walk learnt of a 1-bit file (module doc).
#[derive(Clone, Debug)]
pub(crate) struct BitmapFacts {
    pub(crate) source: BitmapSource,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// The PNG `iCCP` or TIFF ICC, a Gray profile; never for a BMP.
    pub(crate) icc: Option<Vec<u8>>,
    /// A PNG `sRGB` chunk (sGray).
    pub(crate) srgb: bool,
    /// The stored bits are the plane's inverse: a WhiteIsZero TIFF or a
    /// white-first BMP palette.
    pub(crate) white_is_zero: bool,
    /// A BMP's pixels per metre (x, y), both positive.
    pub(crate) ppm: Option<(u32, u32)>,
}

/// The BMP headers read: the file header, the largest DIB header and the
/// two-entry palette.
pub(crate) const BMP_HEAD_BYTES: usize = 14 + 124 + 8;

/// The bytes before a written BMP's rows: its two headers and its palette.
const BMP_WRITTEN_HEAD_BYTES: usize = 14 + 40 + 8;

/// A 1-bit PNG's facts as Blood finds them: `icc` is where its `iCCP` chunk's data starts and its length, when `has_icc`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct PngFacts {
    icc: [u64; 2],
    width: u32,
    height: u32,
    has_icc: u32,
    srgb: u32,
}

/// A 1-bit TIFF's facts as Blood finds them: `icc` is where its profile starts and its length, when `has_icc`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TiffFacts {
    icc: [u64; 2],
    width: u32,
    height: u32,
    has_icc: u32,
    white_is_zero: u32,
}

/// Where a BMP's rows are and its facts: the pixel data's offset, a stored row's bytes
/// (padded to four), whether the rows run top-down, whether the palette is white first, and its pixels per metre, both
/// positive or both 0.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct BmpHead {
    offset: u64,
    line: u64,
    width: u32,
    height: u32,
    top_down: u32,
    white_first: u32,
    ppm: [u32; 2],
}

/// Whether `icc` is a profile a Gray document takes (module doc).
fn gray_icc(icc: &[u8]) -> bool {
    GrayPolicy::new(icc, GrayDepth::Eight).is_ok()
}

/// Which 1-bit file `bytes` is and what its header says (module doc);
/// `None` for every other file.
pub(crate) fn facts(bytes: &[u8]) -> Option<BitmapFacts> {
    if bytes.starts_with(&PNG_SIGNATURE) {
        return png_facts(crate::gray_io::png_head(bytes)?);
    }
    if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        return tiff_facts(&mut bytes_reader(bytes));
    }
    if bytes.starts_with(b"BM") {
        return bmp_head(bytes).map(|(_, facts)| facts);
    }
    None
}

/// The facts of a PNG head (its signature and every chunk before the first
/// IDAT) when it is a 1-bit gray PNG (module doc).
pub(crate) fn png_facts(head: &[u8]) -> Option<BitmapFacts> {
    let (mut facts, mut found) = ([PngFacts::default()], false);
    blood::bitmap_png_facts(head, &mut facts, &mut found);
    let [facts] = facts;
    if !found {
        return None;
    }
    let icc = if facts.has_icc != 0 {
        let [start, length] = facts.icc.map(|v| v as usize);
        let icc = crate::gray_io::iccp_profile(&head[start..start + length])?;
        if !gray_icc(&icc) {
            return None;
        }
        Some(icc)
    } else {
        None
    };
    Some(BitmapFacts {
        source: BitmapSource::Png,
        width: facts.width,
        height: facts.height,
        icc,
        srgb: facts.srgb != 0,
        white_is_zero: false,
        ppm: None,
    })
}

/// The facts of the TIFF the bytes `read` serves when it is a 1-bit gray
/// TIFF (module doc), header work only.
pub(crate) fn tiff_facts(
    read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>,
) -> Option<BitmapFacts> {
    let (mut facts, mut found) = ([TiffFacts::default()], false);
    reading(&mut *read, |context| {
        blood::bitmap_tiff_facts(&mut facts, &mut found, context)
    });
    let [facts] = facts;
    if !found {
        return None;
    }
    let icc = if facts.has_icc != 0 {
        let bytes = read(facts.icc[0], facts.icc[1] as usize)?;
        if !gray_icc(&bytes) {
            return None;
        }
        Some(bytes)
    } else {
        None
    };
    Some(BitmapFacts {
        source: BitmapSource::Tiff,
        width: facts.width,
        height: facts.height,
        icc,
        srgb: false,
        white_is_zero: facts.white_is_zero != 0,
        ppm: None,
    })
}

/// A BMP head's rows and facts when it is a 1-bit black-and-white BMP
/// (module doc); `head` is at least the file and DIB headers and the
/// palette.
fn bmp_head(head: &[u8]) -> Option<(BmpHead, BitmapFacts)> {
    let (mut record, mut found) = ([BmpHead::default()], false);
    blood::bitmap_bmp_head(head, &mut record, &mut found);
    let [record] = record;
    let [x, y] = record.ppm;
    let facts = BitmapFacts {
        source: BitmapSource::Bmp,
        width: record.width,
        height: record.height,
        icc: None,
        srgb: false,
        white_is_zero: record.white_first != 0,
        ppm: (x > 0).then_some((x, y)),
    };
    found.then_some((record, facts))
}

/// The facts of a BMP head read from a file (`bitmap_io::bitmap_source_at`).
pub(crate) fn bmp_facts(head: &[u8]) -> Option<BitmapFacts> {
    bmp_head(head).map(|(_, facts)| facts)
}

/// A BMP's pixels per metre as the resolution in pixels per inch.
pub(crate) fn ppm_resolution((x, y): (u32, u32)) -> Resolution {
    let ppi = |ppm: u32| {
        let mut out = 0.0;
        blood::bitmap_ppi(ppm, &mut out);
        out
    };
    Resolution {
        x: ppi(x),
        y: ppi(y),
    }
    .sane()
}

/// Zeroes each `stride(width)`-byte row's bits past `width`, IN PLACE on
/// the caller-owned plane: the one pad-bit clear (module doc).
pub(crate) fn clear_pad_bits(packed: &mut [u8], width: u32) {
    blood::bitmap_clear_pad_bits(packed, width);
}

/// Every bit of a `width`-wide plane inverted, then its pad bits cleared:
/// PSD's polarity (1 black) both ways, and an inverted file source's rows.
pub(crate) fn flip_polarity(packed: &[u8], width: u32) -> Vec<u8> {
    let mut out = packed.to_vec();
    blood::bitmap_flip_polarity(&mut out, width);
    out
}

/// The packed plane of a file [`facts`] answered for (module doc): MSB
/// first, 1 white, pad bits 0.
pub(crate) fn decode(bytes: &[u8], facts: &BitmapFacts, path: &str) -> Result<Vec<u8>, String> {
    let fail = |what: &str| format!("failed to decode {path}: {what}");
    let line = stride(facts.width);
    let size = line
        .checked_mul(facts.height as usize)
        .ok_or_else(|| fail("the image is too large"))?;
    let mut packed = match facts.source {
        BitmapSource::Png => png_rows(bytes, facts, line, path)?,
        BitmapSource::Tiff => tiff_rows(bytes, facts, size, path)?,
        BitmapSource::Bmp => bmp_rows(bytes, line, size, path)?,
    };
    if packed.len() != size {
        return Err(fail("the sample count differs from the dimensions"));
    }
    if facts.white_is_zero {
        return Ok(flip_polarity(&packed, facts.width));
    }
    clear_pad_bits(&mut packed, facts.width);
    Ok(packed)
}

/// A 1-bit gray PNG's rows, which are the plane's rows.
fn png_rows(bytes: &[u8], facts: &BitmapFacts, line: usize, path: &str) -> Result<Vec<u8>, String> {
    let fail = |what: String| format!("failed to decode {path}: {what}");
    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: usize::MAX / 2,
        },
    );
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(|e| fail(e.to_string()))?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| fail("the image is too large".into()))?;
    let mut raw = crate::precision_image::reserved_vec(size)?;
    raw.resize(size, 0u8);
    let info = reader
        .next_frame(&mut raw)
        .map_err(|e| fail(e.to_string()))?;
    if (info.width, info.height) != (facts.width, facts.height) || info.line_size < line {
        return Err(fail("the decoded size differs from the header".into()));
    }
    if info.line_size == line {
        raw.truncate(line * facts.height as usize);
        return Ok(raw);
    }
    let mut out = crate::precision_image::reserved_vec(line * facts.height as usize)?;
    for row in raw.chunks_exact(info.line_size).take(facts.height as usize) {
        out.extend_from_slice(&row[..line]);
    }
    Ok(out)
}

/// A 1-bit gray TIFF's rows, Photometric patched to 1 when it is 0 (module
/// doc).
fn tiff_rows(
    bytes: &[u8],
    facts: &BitmapFacts,
    size: usize,
    path: &str,
) -> Result<Vec<u8>, String> {
    let fail = |what: String| format!("failed to decode {path}: {what}");
    let found = Directory::first(&mut bytes_reader(bytes))
        .ok_or_else(|| fail("the TIFF directory cannot be read".into()))?;
    let photometric = found
        .entry(262)
        .ok_or_else(|| fail("the TIFF has no photometric interpretation".into()))?;
    let patches = if facts.white_is_zero {
        vec![(photometric.at, found.short_bytes(1))]
    } else {
        Vec::new()
    };
    let decoder = tiff::decoder::Decoder::new(Overlay::new(bytes, &patches))
        .map_err(|e| fail(e.to_string()))?;
    let mut limits = tiff::decoder::Limits::default();
    limits.decoding_buffer_size = size.max(crate::drdc::MAX_DRDC_BLOB_LEN as usize);
    limits.ifd_value_size = crate::drdc::MAX_DRDC_BLOB_LEN as usize;
    let mut decoder = decoder.with_limits(limits);
    let stored = decoder.dimensions().map_err(|e| fail(e.to_string()))?;
    if stored != (facts.width, facts.height) {
        return Err(fail("the directory's dimensions disagree".into()));
    }
    let mut raw = match decoder.read_image().map_err(|e| fail(e.to_string()))? {
        tiff::decoder::DecodingResult::U8(raw) => raw,
        _ => return Err(fail("the TIFF's samples are not 1-bit".into())),
    };
    if raw.len() < size {
        return Err(fail("the sample count differs from the dimensions".into()));
    }
    raw.truncate(size);
    Ok(raw)
}

/// A 1-bit BMP's rows, top row first, each cut to the plane's stride.
fn bmp_rows(bytes: &[u8], line: usize, size: usize, path: &str) -> Result<Vec<u8>, String> {
    let fail = |what: &str| format!("failed to decode {path}: {what}");
    let (head, _) = bmp_head(bytes).ok_or_else(|| fail("the BMP header cannot be read"))?;
    if blood::bitmap_bmp_end(bytes.len(), &[head]) != blood::DONE {
        return Err(fail("the pixel data is truncated"));
    }
    let mut out = crate::precision_image::reserved_vec(size)?;
    out.resize(size, 0);
    blood::bitmap_bmp_rows(bytes, &[head], line, &mut out);
    Ok(out)
}

/// The plane as a 1-bit gray PNG (colour type 0, depth 1, 1 white: the
/// plane's own rows). The ICC (`iCCP`) and EXIF (`eXIf`) go through the
/// `png` encoder's own chunks; XMP, `pHYs` and IPTC are spliced by the
/// injector a Gray PNG uses (`gray_encode::injector`), as
/// `indexed_encode::encode_png` does.
pub(crate) fn encode_png(
    packed: &[u8],
    dims: (u32, u32),
    side: &EncodeSidecar<'_>,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    if packed.len() as u64 != stride(dims.0) as u64 * u64::from(dims.1) {
        return Err("encoding failed: the Bitmap plane does not match the dimensions".into());
    }
    let mut info = png::Info::with_size(dims.0, dims.1);
    info.color_type = png::ColorType::Grayscale;
    info.bit_depth = png::BitDepth::One;
    info.icc_profile = side.icc.map(|icc| Cow::Owned(icc.to_vec()));
    info.exif_metadata = side.exif.clone().map(Cow::Owned);
    let mut injected = crate::gray_encode::injector(Format::Png, side);
    let fail = |e: png::EncodingError| format!("encoding failed: {e}");
    let written = (|| {
        let encoder =
            png::Encoder::with_info(Polled::new(&mut injected, job), info).map_err(fail)?;
        let mut writer = encoder.write_header().map_err(fail)?;
        writer.write_image_data(packed).map_err(fail)?;
        writer.finish().map_err(fail)
    })();
    settle(job, written)?;
    Ok(injected.finish()?.into_inner())
}

/// The plane as a 1 bpp BMP: a 14-byte file header, a 40-byte
/// BITMAPINFOHEADER (BI_RGB, two colours, the resolution in pixels per
/// metre), the palette black then white (so a bit 1 is white, the plane's
/// own polarity) and the rows bottom-up, each padded to four bytes. A BMP
/// carries no profile and no metadata. The rows are written through
/// `cancel_io::Polled`, polling `job` as they move.
pub(crate) fn encode_bmp(
    packed: &[u8],
    dims: (u32, u32),
    resolution: Resolution,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    let line = stride(dims.0);
    let height = dims.1 as usize;
    if packed.len() as u64 != line as u64 * u64::from(dims.1) {
        return Err("encoding failed: the Bitmap plane does not match the dimensions".into());
    }
    let (mut padded, mut total) = (0, 0);
    match blood::bitmap_bmp_layout(dims.0, dims.1, &mut padded, &mut total) {
        blood::DONE => {}
        3 => {
            return Err("encoding failed: a BMP is at most 2147483647 pixels a side".into());
        }
        _ => return Err("encoding failed: a BMP file is at most 4 GiB".into()),
    }
    let resolution = resolution.sane();
    let mut out: Vec<u8> = crate::precision_image::reserved_vec(total as usize)?;
    out.resize(BMP_WRITTEN_HEAD_BYTES, 0);
    let ppi = [resolution.x, resolution.y];
    blood::bitmap_bmp_header(dims.0, dims.1, &ppi, &mut out);
    let mut sink = Polled::new(out, job);
    let pad = [0u8; 4];
    let rows = (|| -> std::io::Result<()> {
        for y in (0..height).rev() {
            sink.write_all(&packed[y * line..(y + 1) * line])?;
            sink.write_all(&pad[..padded - line])?;
        }
        Ok(())
    })();
    settle(job, rows.map_err(|e| format!("encoding failed: {e}")))?;
    Ok(sink.into_inner())
}
