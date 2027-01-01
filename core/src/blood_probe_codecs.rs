//! The 16-bit PNG and TIFF codec, the gray files and the typed clipboard, for `core/tests/blood_{png16,precision_codec,
//! gray_files,clipboard}.rs`: each through its own adapter under plain types.

use std::io::Read;
use std::sync::Arc;

use super::probe_writing::{Side, Stream};
use crate::float_document::ToneMap;
use crate::gray16_import::{self as gray16, GrayInterpretation};
use crate::gray_io::{self as gray, GraySource};
use crate::icc::IccProfile;
use crate::icc_transform::Curve;
use crate::job_control::{DrJobControl, JobContext};
use crate::native_stream::{NativeFile, NativeSink, Payload, Reader as NativeReader};
use crate::precision_codec::{self as codec, PrecisionFormat};
use crate::precision_image::PrecisionImage;
use crate::precision_png as png16;
use crate::precision_png_rows as rows16;
use crate::tile_store::TilePlane;

pub fn pixel_count(width: u32, height: u32) -> Result<usize, String> {
    crate::precision_image::pixel_count(width, height)
}

pub fn admit(retained: u64, scratch: u64, other: u64, limit: u64) -> Result<(), String> {
    crate::precision_image::admit(retained, scratch, other, limit)
}

pub fn single_image_capacity(dimensions: (u32, u32)) -> Result<(), String> {
    crate::native_sources::single_image_capacity(dimensions, 16)
}

pub fn orientation(
    (x, y): (usize, usize),
    (w, h): (usize, usize),
    orientation: u8,
) -> ((usize, usize), (usize, usize)) {
    use crate::pixel_orientation::{dimensions, source};
    (
        dimensions(w, h, orientation),
        source(x, y, w, h, orientation),
    )
}

/// A stored tone map's code and white, read back.
pub fn tone_map(code: u32, white: f32) -> Result<(u32, u32), String> {
    ToneMap::from_code(code, white).map(tone_words)
}

/// A map's code and its white's bits.
pub fn tone_words(map: ToneMap) -> (u32, u32) {
    (map.code(), map.white().to_bits())
}

// ------------------------------------------------------------ 16-bit PNG --

pub fn png_header(bytes: &[u8], native: bool) -> Result<((u32, u32), u8), String> {
    png16::png_header(bytes, native)
}

pub fn png_contract(bytes: &[u8], has_icc: bool, gray: bool) -> Result<(), String> {
    png16::png_profile_contract(bytes, has_icc, gray)
}

/// A native PNG's length, then what is held beside one decoded whole, decoded by rows and written.
pub fn png_sizes(dimensions: (u32, u32)) -> Result<[u64; 4], String> {
    Ok([
        png16::native_png_encoded_bound(dimensions)?,
        codec::native_png_decode_scratch(dimensions)?,
        rows16::native_png_band_scratch(dimensions)?,
        codec::native_png_encode_scratch(dimensions)?,
    ])
}

/// A sink in memory that keeps the length of each put and may refuse from one of them on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Puts {
    pub bytes: Vec<u8>,
    pub lengths: Vec<usize>,
    /// The puts that succeed; none for all.
    pub good: Option<usize>,
    /// Whether it has room.
    pub full: bool,
}

impl Puts {
    pub fn put(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.lengths.push(bytes.len());
        if self.good.is_some_and(|good| self.lengths.len() > good) {
            return Err(format!("the disk is full at put {}", self.lengths.len()));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
}

impl NativeSink for Puts {
    fn position(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn put(&mut self, bytes: &[u8]) -> Result<(), String> {
        Puts::put(self, bytes)
    }
    fn reserve(&mut self, _additional: usize) -> bool {
        !self.full
    }
}

pub fn put_native_png(
    out: &mut Puts,
    image: &PrecisionImage,
    bound: u64,
    control: &DrJobControl,
) -> Result<(), String> {
    png16::put_native_png(out, image, bound, JobContext::new(control))
}

pub fn idat_final(held: usize, at_end: bool) -> usize {
    let mut count = 0;
    super::idat_final(held, at_end, &mut count);
    count
}

pub fn idat_place(base: u64, end: u64, start: u64, by: i64) -> Option<u64> {
    let (mut at, mut found) = (0, false);
    super::idat_place(base, end, start, by, &mut at, &mut found);
    found.then_some(at)
}

pub fn native_png_pixels(
    png: &[u8],
    dimensions: (u32, u32),
    control: &DrJobControl,
) -> Result<Vec<[u16; 4]>, String> {
    let job = JobContext::new(control);
    rows16::decode_native_png(&Payload::Bytes(png), dimensions, IccProfile::srgb(), job)?
        .to_rgba16()
}

/// The same of the file at `path`, whose bytes past `at` are the PNG.
pub fn native_png_file(
    path: &str,
    at: usize,
    dimensions: (u32, u32),
) -> Result<Vec<[u16; 4]>, String> {
    let file = NativeFile::open(path, 1 << 31, 0)?;
    let mut reader = NativeReader::over_file(&file);
    reader.take_payload(at as u64)?;
    let png = reader.take_payload(reader.remaining() as u64)?;
    rows16::decode_native_png(&png, dimensions, IccProfile::srgb(), JobContext::NONE)?.to_rgba16()
}

/// Tiles a plane whose rows cost nothing: the checkpoints the tiles take.
pub fn tiled(dimensions: (u32, u32), control: &DrJobControl) -> Result<(), String> {
    let job = JobContext::new(control);
    let row = |_: u32, _: &mut [[u16; 4]]| Ok(());
    TilePlane::from_rows_with_job(dimensions.0, dimensions.1, row, job).map(|_| ())
}

// --------------------------------------------------------- PNG and TIFF --

pub fn gray_interpretation(
    icc: Option<&[u8]>,
    label: &str,
) -> Result<(GrayInterpretation, String), String> {
    codec::gray_interpretation(icc, label)
}

pub fn spots_accounted(bytes: &[u8]) -> bool {
    crate::tiff_spot::tiff_spot_extras_accounted(bytes)
}

pub fn encode_scratch(dimensions: (u32, u32)) -> Result<u64, String> {
    codec::encode_dimensions_scratch(dimensions)
}

pub fn encode(
    image: &PrecisionImage,
    mut sink: &mut dyn Stream,
    format: PrecisionFormat,
    side: &Side,
    control: &DrJobControl,
) -> Result<(), String> {
    let job = JobContext::new(control);
    codec::encode(image, &mut sink, format, &side.sidecar(), job)
}

// ------------------------------------------------------------------ gray --

pub fn srgb_encoder() -> crate::icc_transform::PrecisionToneEncoder {
    gray16::srgb_encoder().expect("sRGB encodes")
}

pub fn gray_to_rgba16(
    samples: &[u16],
    channels: u8,
    interpretation: &GrayInterpretation,
    control: &DrJobControl,
) -> Result<Vec<[u16; 4]>, String> {
    let encoder = srgb_encoder();
    let job = JobContext::new(control);
    gray16::gray_to_rgba16(samples, channels, interpretation, &encoder, job)
}

pub fn encoded_gray(
    curve: &Curve,
    encoder: &crate::icc_transform::PrecisionToneEncoder,
    x: f64,
) -> f64 {
    let (record, tones) = curve.lent();
    let ([r, g, b], [r_starts, g_starts, b_starts]) = encoder.lent();
    let mut out = 0.0;
    crate::blood::encoded_gray(
        &[record],
        tones,
        r,
        g,
        b,
        r_starts,
        g_starts,
        b_starts,
        x,
        &mut out,
    );
    out
}

/// 1 for a PNG, 2 for a TIFF, 3 for a JPEG.
pub fn gray_source(bytes: &[u8]) -> Option<i32> {
    gray::gray_source(bytes).map(|source| source as i32)
}

pub fn embedded_icc(bytes: &[u8]) -> Option<Vec<u8>> {
    crate::dr_image::embedded_icc(bytes)
}

/// A JPEG's first frame: its precision and its components.
pub fn jpeg_frame(bytes: &[u8]) -> Option<(u8, u8)> {
    let (mut frame, mut found) = ([0; 2], false);
    super::jpeg_frame(bytes, &mut frame, &mut found);
    found.then_some(frame.into())
}

pub fn png_head_from(mut reader: impl Read) -> Option<Vec<u8>> {
    gray::png_head_from(&mut reader)
}

pub fn gray_tiff_icc(bytes: &[u8]) -> Option<Option<Vec<u8>>> {
    gray::tiff_icc(crate::codecs::Tiff::open(bytes).ok()?)
}

/// The same through a reader, which may fail or panic.
pub fn gray_tiff_icc_from(reader: impl std::io::Read + std::io::Seek) -> Option<Option<Vec<u8>>> {
    gray::tiff_icc(crate::codecs::Tiff::read(reader).ok()?)
}

pub fn gray_scratch(dimensions: (u32, u32), encoded: u64) -> Result<u64, String> {
    gray::open_scratch(dimensions.0, dimensions.1, encoded)
}

/// A decoded gray file: its samples, how many a pixel, its stored size and its depth.
pub type GrayDecoded = (Vec<u16>, usize, (u32, u32), u16);

pub fn gray_samples(
    bytes: &[u8],
    source: i32,
    limit: u64,
    control: &DrJobControl,
) -> Result<GrayDecoded, String> {
    let source = match source {
        1 => GraySource::Png,
        2 => GraySource::Tiff,
        _ => GraySource::Jpeg,
    };
    let job = JobContext::new(control);
    let made = gray::decode_samples(bytes, source, "a file", limit, 0, job)?;
    let depth = made.depth.bits() as u16;
    Ok((made.samples, made.channels, made.stored, depth))
}

pub fn gray_row(
    samples: &[u16],
    channels: usize,
    size: [usize; 2],
    orientation: u8,
    y: usize,
    width: usize,
) -> Vec<[u16; 4]> {
    let mut row = vec![[7; 4]; width];
    super::gray_row(samples, channels, &size, orientation, y, &mut row);
    row
}

/// A profile read as an image's own.
pub fn profile(icc: &[u8]) -> Option<Arc<IccProfile>> {
    IccProfile::parse(icc).map(Arc::new)
}

// ---- the codec crate (`codecs`) --------------------------------------------

pub use crate::codecs::{crc32, deflate, jxl_encode, stored_size};

/// A GIF into a writer that may fail or panic (`codecs::Lent`).
pub fn gif_into(
    size: (u16, u16),
    palette: &[u8],
    transparent: Option<u8>,
    indices: &[u8],
    to: &mut impl std::io::Write,
) -> Result<(), String> {
    crate::codecs::gif_encode(size, palette, transparent, indices, to)
}

/// A GIF's first frame: its size and its indices.
pub fn gif_frame(bytes: &[u8], limit: u64) -> Result<Option<(u16, u16, Vec<u8>)>, String> {
    let gif = crate::codecs::Gif::open(bytes, limit)?;
    Ok(gif.frame().map(|(w, h, indices)| (w, h, indices.to_vec())))
}

/// A stored-only stream of `rows` into a writer that may fail or panic.
pub fn stored_into(
    rows: &[&[u8]],
    to: &mut (impl std::io::Write + std::io::Seek),
) -> Result<(), String> {
    let lent = crate::codecs::Lent::new(to);
    let mut stream = crate::codecs::Stored::new(&lent)?;
    for row in rows {
        stream.write(row)?;
    }
    stream.finish()
}

/// What [`tiff_told`] asks of a TIFF: its limits (decoding, intermediate, value), none for the library's, and some tags.
pub struct TiffAsked<'a> {
    pub limits: Option<[usize; 3]>,
    pub tags: &'a [u16],
}

/// Each answer of `codecs::Tiff` about `bytes`, or what `reader` reads, as a line; a panic is one too.
pub fn tiff_told<'a>(
    bytes: Option<&'a [u8]>,
    reader: Option<impl std::io::Read + std::io::Seek + 'a>,
    asked: &TiffAsked<'_>,
) -> Vec<String> {
    use crate::codecs::{Samples, Tiff, TiffLimits};
    use std::panic::{catch_unwind, AssertUnwindSafe};
    fn said<T: std::fmt::Debug>(answer: Result<T, String>) -> String {
        match answer {
            Ok(value) => format!("{value:?}"),
            Err(why) => format!("refused: {why}"),
        }
    }
    fn kept(samples: Samples) -> String {
        let words = |v: Vec<u16>| v.iter().flat_map(|n| n.to_ne_bytes()).collect();
        let (kind, bytes): (_, Vec<u8>) = match samples {
            Samples::U8(v) => ("u8", v),
            Samples::U16(v) => ("u16", words(v)),
            Samples::F16(v) => ("f16", words(v)),
            Samples::F32(v) => ("f32", v.iter().flat_map(|n| n.to_ne_bytes()).collect()),
            Samples::Other => return "other".into(),
        };
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for b in &bytes {
            h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
        }
        format!("{kind} {h:016x}/{}", bytes.len())
    }
    let opened = catch_unwind(AssertUnwindSafe(|| match (bytes, reader) {
        (Some(bytes), _) => Tiff::open(bytes),
        (None, Some(reader)) => Tiff::read(reader),
        _ => Err("nothing to read".into()),
    }));
    let mut tiff = match opened {
        Ok(Ok(tiff)) => tiff,
        Ok(Err(why)) => return vec![format!("refused: {why}")],
        Err(_) => return vec!["panicked".into()],
    };
    let mut out = Vec::new();
    let mut say = |tiff: &mut Tiff<'a>, ask: &dyn Fn(&mut Tiff<'a>) -> String| {
        let answer = catch_unwind(AssertUnwindSafe(|| ask(tiff)));
        out.push(answer.unwrap_or_else(|_| "panicked".into()));
    };
    say(&mut tiff, &|t| said(t.dimensions()));
    say(&mut tiff, &|t| {
        said(t.colour().map(|c| (c.bits as u8, c.samples as u16)))
    });
    if let Some([decoding, intermediate, value]) = asked.limits {
        tiff.limit(TiffLimits {
            decoding,
            intermediate,
            value,
        });
    }
    for &tag in asked.tags {
        say(&mut tiff, &|t| format!("{:?}", t.entry(tag)));
        say(&mut tiff, &|t| said(t.numbers(tag, false)));
        say(&mut tiff, &|t| said(t.numbers(tag, true)));
        say(&mut tiff, &|t| {
            let mut into = [0xA5; 20];
            let read = t.bytes(tag, &mut into);
            said(read.map(|n| (n, into)))
        });
        say(&mut tiff, &|t| said(t.octets(tag)));
    }
    say(&mut tiff, &|t| said(t.chunks()));
    for chunk in [0, 1, 7] {
        say(&mut tiff, &|t| said(t.chunk(chunk).map(kept)));
    }
    say(&mut tiff, &|t| said(t.image().map(kept)));
    say(&mut tiff, &|t| {
        said(
            t.all_planes()
                .map(|(samples, whole)| (kept(samples), whole)),
        )
    });
    out
}

/// A fast stream of `rows`, taken whenever `at_least` bytes are pending.
pub fn fast_taken(rows: &[&[u8]], at_least: usize) -> Result<Vec<Vec<u8>>, String> {
    let Ok(mut stream) = crate::codecs::Fast::new(64) else {
        return Err("no stream".into());
    };
    let mut pieces = Vec::new();
    for row in rows {
        stream.write(row)?;
        if stream.pending().len() >= at_least {
            pieces.push(stream.pending().to_vec());
            stream.clear();
        }
    }
    stream.finish()?;
    pieces.push(stream.pending().to_vec());
    Ok(pieces)
}

/// A JPEG's components, its space's code, and its size and samples once decoded.
#[derive(Debug, PartialEq)]
pub struct JpegPlanes {
    pub components: u32,
    pub space: u32,
    pub header: (usize, usize),
    pub decoded: Result<(usize, usize, Vec<u8>), String>,
}

pub fn jpeg_planes(bytes: &[u8]) -> Result<JpegPlanes, String> {
    let mut jpeg = crate::codecs::Jpeg::open(bytes)?;
    let info = jpeg.info;
    let samples = jpeg.samples();
    Ok(JpegPlanes {
        components: info.components,
        space: info.space,
        header: (info.width, info.height),
        decoded: samples.map(|samples| (jpeg.info.width, jpeg.info.height, samples)),
    })
}
