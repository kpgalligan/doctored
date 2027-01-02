//! The image files, for `core/tests/blood_{png,tiff,image}_files.rs`: each through its own adapter under plain types.

use crate::bitmap_codec;
use crate::blood;
use crate::blood_host::reading;
use crate::exr_float::Chromaticities;
use crate::job_control::{DrJobControl, JobContext};
use crate::metadata::Resolution;
use crate::native_stream::{NativeSink, Payload};
use crate::png_declared;
use crate::png_rows8::{self, Png8};
use crate::tiff_directory::{bytes_reader, Directory, Overlay};
use crate::tiff_layer_block;
use crate::tiff_layers::{self, ByteOrder};
use crate::tiff_pages;
use crate::tiff_spot_samples::{self as spot, TiffSpotLayout};

pub const MAX_LAYER_PIXELS: u64 = crate::drdc::MAX_DRDC_TOTAL_LAYER_PIXELS;
pub const MAX_BLOB_LEN: u64 = crate::drdc::MAX_DRDC_BLOB_LEN as u64;

pub fn iccp_profile(data: &[u8]) -> Option<Vec<u8>> {
    crate::gray_io::iccp_profile(data)
}

pub fn png_head(bytes: &[u8]) -> Option<&[u8]> {
    crate::gray_io::png_head(bytes)
}

pub fn png_chunk_data(head: &[u8]) -> Vec<(&[u8], &[u8])> {
    crate::gray_io::png_chunk_data(head)
}

pub fn encode_jxl(pixels: &crate::pixels::RgbaImage) -> Result<Vec<u8>, String> {
    crate::jxl_encode::encode_rgba8(pixels)
}

/// Whether `icc` is a profile a Gray document takes.
pub fn gray_icc(icc: &[u8]) -> bool {
    use crate::gray_document::{GrayDepth, GrayPolicy};
    GrayPolicy::new(icc, GrayDepth::Eight).is_ok()
}

// -------------------------------------------------------------------- PNG --

/// A declaration: the decode exponent and the chromaticities.
pub type Declared = (Option<f64>, Option<Chromaticities>);

pub fn declared(png: &[u8], gray: bool) -> Result<Option<Declared>, String> {
    let made = png_declared::declared(png, gray)?;
    Ok(made.map(|d| (d.gamma, d.chromaticities)))
}

pub fn columns(chromaticities: &Chromaticities) -> Option<([[i32; 3]; 3], [i32; 9])> {
    let (mut columns, mut chad, mut found) = ([[7; 3]; 3], [7; 9], false);
    blood::png_columns(chromaticities, &mut columns, &mut chad, &mut found);
    found.then_some((columns, chad))
}

/// The profile a PNG's bare declaration describes.
pub fn declared_profile(png: &[u8], gray: bool) -> Option<Vec<u8>> {
    png_declared::profile(png, gray)
}

pub fn gamma_fixed(gamma: f64) -> i32 {
    let mut out = 0;
    blood::png_gamma_fixed(gamma, &mut out);
    out
}

/// The filter chosen for a row, and the row through it.
pub fn adaptive_filter(bpp: usize, previous: &[u8], current: &[u8]) -> (u8, Vec<u8>) {
    let mut out = vec![9; current.len()];
    let kind = png_rows8::adaptive_filter(bpp, previous, current, &mut out);
    (kind, out)
}

/// A sink that cannot rewrite: the tile pool's.
struct Stream(Vec<u8>);

impl NativeSink for Stream {
    fn position(&self) -> u64 {
        self.0.len() as u64
    }
    fn put(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.0.extend_from_slice(bytes);
        Ok(())
    }
    fn rewrites(&self) -> bool {
        false
    }
}

/// `samples` as a PNG of `channels` through a sink that rewrites, or one that does not.
pub fn put_png8(
    (width, height): (u32, u32),
    channels: u8,
    samples: &[u8],
    rewrites: bool,
    control: &DrJobControl,
) -> Result<Vec<u8>, String> {
    let png = Png8 {
        width,
        height,
        channels,
        after_ihdr: &[],
        before_iend: &[],
    };
    let mut rows = |y: u32, row: &mut [u8]| {
        let start = y as usize * row.len();
        row.copy_from_slice(&samples[start..start + row.len()]);
        Ok(())
    };
    let job = JobContext::new(control);
    if rewrites {
        let mut out = Vec::new();
        png_rows8::put_png8(&mut out, &png, &mut rows, job)?;
        Ok(out)
    } else {
        let mut out = Stream(Vec::new());
        png_rows8::put_png8(&mut out, &png, &mut rows, job)?;
        Ok(out.0)
    }
}

/// 0 for none, 1 for a sound PNG, 2 for one behind a short IDAT length.
pub fn writer_form(png: &[u8], channels: u8, control: &DrJobControl) -> Result<u32, String> {
    let job = JobContext::new(control);
    let form = crate::png_rows8_read::writer_form(&Payload::Bytes(png), channels, job)?;
    Ok(form.map_or(0, |form| form as u32 + 1))
}

/// The file with the length its flat PNG's IDAT should have.
pub fn mended(png: &[u8], control: &DrJobControl) -> Result<Vec<u8>, String> {
    let mut png = png.to_vec();
    crate::png_rows8_read::mend_flat_png(&mut png, JobContext::new(control))?;
    Ok(png)
}

pub fn stored_zlib_bytes(raw: u64) -> Option<u64> {
    crate::precision_png::stored_zlib_bytes(raw)
}

pub fn band_scratch8(width: u32, channels: u8) -> u64 {
    crate::png_rows8_read::band_scratch8(width, channels)
}

/// The rows of a plane of `size`, decoded as a sound PNG or, `short`, read out of its stored blocks, whatever the file's form is.
pub fn plane_rows8(
    png: &[u8],
    short: bool,
    size: (u32, u32),
    channels: u8,
) -> Result<Vec<u8>, String> {
    use crate::png_rows8_read::{decode_gray8, decode_rgba8, Form};
    let form = if short { Form::ShortIdat } else { Form::Sound };
    let (png, job) = (&Payload::Bytes(png), JobContext::NONE);
    if channels == 4 {
        let plane = decode_rgba8(png, form, size, job)?;
        return Ok(plane.to_contiguous(None)?.into_flattened());
    }
    decode_gray8(png, form, size, job)?.to_contiguous(None)
}

pub fn stored_opened(
    held: &[u8],
    length: u64,
    size: (u32, u32),
    channels: u8,
) -> Result<(), String> {
    crate::png_rows8_read::stored_opened(held, length, size, channels)
}

/// Rows of these lengths out of full stored blocks, one after another.
pub fn stored_rows(blocks: &[u8], rows: &[usize]) -> Result<Vec<Vec<u8>>, String> {
    crate::png_rows8_read::stored_rows(blocks, rows)
}

/// The walk of a PNG its file says is `length` bytes, over the bytes there are.
pub fn writer_form_of(png: &[u8], length: u64) -> Result<u32, String> {
    let read = |at: u64, out: &mut [u8]| Payload::Bytes(png).read_at(at, out);
    let hosted = crate::blood_host::Hosted::<crate::blood_host::Stored>::new(&read);
    let mut out = 0;
    let answer = blood::png_writer_form(length, 4, &mut out, hosted.context(), 0);
    hosted.settle(answer).map(|_| out)
}

pub fn around(probe: &[u8]) -> Option<[usize; 4]> {
    let (mut out, mut found) = ([0; 4], false);
    blood::png_around(probe, &mut out, &mut found);
    found.then_some(out)
}

// ------------------------------------------------------------------- TIFF --

/// A span of a file, or `None`.
pub type Reader<'a> = dyn FnMut(u64, usize) -> Option<Vec<u8>> + 'a;

/// What a directory answers for one tag: its entry's type, count, place and value; its scalar; its SHORTs.
pub type TagFacts = (
    Option<(u16, u32, u64, [u8; 4])>,
    Option<u32>,
    Option<Option<Vec<(u16, u64)>>>,
);

/// `tiff_directory.shorts`: `Some(None)` for a tag that is absent, `None` for one that is no such array or cannot be read.
fn shorts(
    of: &Directory,
    tag: u16,
    max: u32,
    read: &mut Reader,
) -> Option<Option<Vec<(u16, u64)>>> {
    let mut values = vec![0; max as usize];
    let (mut count, mut start) = (0, 0);
    let answer = reading(read, |context| {
        let big = of.big.into();
        blood::tiff_shorts(
            big,
            &of.entries,
            tag,
            max,
            &mut values,
            &mut count,
            &mut start,
            context,
        )
    });
    match answer {
        blood::DONE => {
            values.truncate(count);
            let at = (0..).map(|i| start + i * 2);
            Some(Some(values.into_iter().zip(at).collect()))
        }
        3 => Some(None),
        _ => None,
    }
}

/// The first directory's facts for each of `tags`, a SHORT array of at most `max`.
pub fn directory(read: &mut Reader, tags: &[u16], max: u32) -> Option<Vec<TagFacts>> {
    let found = Directory::first(read)?;
    let facts = |&tag: &u16| {
        let entry = found.entry(tag).map(|e| (e.kind, e.count, e.at, e.value));
        (entry, found.scalar(tag), shorts(&found, tag, max, read))
    };
    Some(tags.iter().map(facts).collect())
}

/// `bytes` through an overlay of `patches`, read `step` bytes at a time from `from` on.
pub fn overlaid(bytes: &[u8], patches: &[(u64, Vec<u8>)], from: u64, step: usize) -> Vec<u8> {
    use std::io::{Read, Seek, SeekFrom};
    let mut stream = Overlay::new(bytes, patches);
    stream.seek(SeekFrom::Start(from)).expect("a cursor seeks");
    let (mut out, mut buffer) = (Vec::new(), vec![0; step]);
    loop {
        let n = stream.read(&mut buffer).expect("a cursor reads");
        if n == 0 {
            return out;
        }
        out.extend_from_slice(&buffer[..n]);
    }
}

/// A layered TIFF: whether it is little-endian, its size, depth and colour mode, its layer information, blocks,
/// resources, profile and strip, and its resolution.
#[derive(Clone, Debug, PartialEq)]
pub struct Layers<'a> {
    pub little: bool,
    pub size: (u32, u32),
    pub model: (u16, u16),
    pub parts: [Option<&'a [u8]>; 5],
    pub resolution: Option<[f32; 2]>,
}

pub fn layers(bytes: &[u8]) -> Option<Layers<'_>> {
    let (order, found) = tiff_layers::locate_ordered(bytes)?;
    Some(Layers {
        little: order == ByteOrder::Little,
        size: (found.width, found.height),
        model: (found.depth, found.color),
        parts: [
            Some(found.info),
            Some(found.blocks),
            Some(found.resources),
            found.icc,
            found.strip,
        ],
        resolution: found.resolution.map(|r| [r.x, r.y]),
    })
}

/// Whether the file at `path` is a layered TIFF, and whether it holds a layer block with layers.
pub fn layered_file(path: &str) -> (bool, bool) {
    (
        tiff_layers::has_layers(path),
        tiff_layer_block::has_layer_block(path),
    )
}

/// `has_layers` and `has_layer_block` of a file in memory, through `read`.
pub fn layered(read: &mut Reader, size: u64) -> (bool, bool) {
    let (mut layers, mut block) = (false, false);
    crate::blood_host::reading(&mut *read, |c| blood::tiff_has_layers(size, &mut layers, c));
    crate::blood_host::reading(&mut *read, |c| blood::tiff_has_layer_block(&mut block, c));
    (layers, block)
}

/// A directory: each entry's tag, type, count, value field and data, and its link.
pub type Ifd = (Vec<(u16, u16, u64, usize, Option<[usize; 2]>)>, usize);

/// A stream's header (its order, its form and its first directory), and the directory at `at`.
pub fn view(bytes: &[u8], whole: bool, at: usize) -> Option<((bool, bool, usize), Option<Ifd>)> {
    let (mut form, mut ifd0, mut found) = (0, 0, false);
    blood::tiff_header(bytes, whole.into(), &mut form, &mut ifd0, &mut found);
    if !found {
        return None;
    }
    // As many as a directory may have.
    let mut entries = vec![crate::tiff_view::Entry::default(); 1000];
    let (mut count, mut link) = (0, 0);
    blood::tiff_ifd(
        bytes,
        form,
        at,
        &mut entries,
        &mut count,
        &mut link,
        &mut found,
    );
    entries.truncate(count);
    let entry = |e: &crate::tiff_view::Entry| {
        let (mut start, mut end, mut found) = (0, 0, false);
        let one = std::slice::from_ref(e);
        blood::tiff_data_range(bytes, form, one, &mut start, &mut end, &mut found);
        let data = found.then_some([start, end]);
        (e.tag, e.kind, e.count, e.field, data)
    };
    let ifd = found.then(|| (entries.iter().map(entry).collect(), link));
    Some(((form & 1 != 0, form & 2 != 0, ifd0), ifd))
}

/// What a TIFF's pages say: how many, which open, whether the first image is page 1, each page's size, and the notes.
#[derive(Clone, Debug, PartialEq)]
pub struct Pages {
    pub count: usize,
    pub admitted: Vec<usize>,
    pub first: bool,
    pub sizes: Vec<(u32, u32)>,
    pub notes: Vec<String>,
    /// The file as each page's open reads it.
    pub patched: Vec<Vec<u8>>,
}

/// `bytes`' pages; the patched file of page 1 and of up to `most` others. The bytes come back as they were.
pub fn pages(bytes: &mut [u8], most: usize) -> Option<Pages> {
    let pages = tiff_pages::read(bytes)?;
    let numbers = 1..=pages.count();
    Some(Pages {
        count: pages.count(),
        admitted: pages.admitted().to_vec(),
        first: pages.first_image_is_page_one(),
        sizes: numbers.clone().map(|n| pages.size(n)).collect(),
        notes: pages.notes(),
        patched: numbers
            .take(most + 1)
            .map(|n| tiff_pages::with_page(bytes, &pages, n, <[u8]>::to_vec))
            .collect(),
    })
}

/// A spot layout's fields in their order.
pub type SpotLayout = ([u32; 2], [usize; 3], Option<u16>, [bool; 3]);

/// A flat TIFF's spot layout, whether its chunks are held, whether its planes decode, and the planes `saved`.
pub type SpotFacts = (
    SpotLayout,
    Result<(), String>,
    Result<(), String>,
    Result<Vec<Vec<u16>>, String>,
);

pub fn spot(bytes: &[u8], saved: &[usize], decode: bool) -> Option<SpotFacts> {
    let (mut record, mut found, mut held) = ([spot::LayoutRecord::default()], false, true);
    blood::spot_layout(bytes, &mut record, &mut found);
    if !found {
        return None;
    }
    blood::spot_chunks_held(bytes, &record, &mut held);
    let layout = TiffSpotLayout::from_record(record[0]);
    let skipped = || Err("not decoded".to_string());
    Some((
        (
            [layout.width, layout.height],
            [layout.colour, layout.bytes, layout.samples],
            layout.transparency,
            [layout.planar, layout.upright, layout.compression_read],
        ),
        if held {
            Ok(())
        } else {
            Err("the file ends inside its image data".into())
        },
        if decode {
            spot::saved_planes_decode(bytes, &layout, saved)
        } else {
            skipped().map(|(): ()| ())
        },
        if decode {
            spot::read_saved_planes(bytes, &layout, saved)
        } else {
            skipped().map(|(): ()| Vec::new())
        },
    ))
}

/// A plane of `out` samples from raw ones, or `None` when they are too few.
pub fn spot_plane(
    raw: Result<&[u8], &[u16]>,
    samples: usize,
    sample: usize,
    count: usize,
) -> Option<Vec<u16>> {
    let mut out = vec![9; count];
    let answer = match raw {
        Ok(raw) => blood::spot_plane8(raw, samples, sample, &mut out),
        Err(raw) => blood::spot_plane16(raw, samples, sample, &mut out),
    };
    (answer == blood::DONE).then_some(out)
}

pub fn spot_stored8(run: &[u8], depth: u16) -> Vec<u16> {
    let mut out = vec![3];
    spot::stored_run8(run, depth, &mut out);
    out.split_off(1)
}

pub fn spot_stored16(run: &[u16], depth: u16) -> Vec<u16> {
    let mut out = vec![3];
    spot::stored_run16(run, depth, &mut out);
    out.split_off(1)
}

// ------------------------------------------------------------------ Bitmap --

/// A 1-bit file's facts: its source, its size, its profile, its `sRGB` chunk, its polarity and its pixels per metre.
pub type BitmapFacts = (
    i32,
    (u32, u32),
    Option<Vec<u8>>,
    bool,
    bool,
    Option<(u32, u32)>,
);

/// Which 1-bit file `bytes` is, and its plane.
pub fn bitmap(bytes: &[u8], path: &str) -> Option<(BitmapFacts, Result<Vec<u8>, String>)> {
    let f = bitmap_codec::facts(bytes)?;
    let plane = bitmap_codec::decode(bytes, &f, path);
    Some((
        (
            f.source as i32,
            (f.width, f.height),
            f.icc,
            f.srgb,
            f.white_is_zero,
            f.ppm,
        ),
        plane,
    ))
}

/// A 1-bit TIFF's size, profile and polarity.
pub type BitmapTiff = ((u32, u32), Option<Vec<u8>>, bool);

/// The same facts of a TIFF through a reader.
pub fn bitmap_tiff(read: &mut Reader) -> Option<BitmapTiff> {
    let f = bitmap_codec::tiff_facts(read)?;
    Some(((f.width, f.height), f.icc, f.white_is_zero))
}

pub fn clear_pad_bits(packed: &mut [u8], width: u32) {
    bitmap_codec::clear_pad_bits(packed, width);
}

pub fn flip_polarity(packed: &[u8], width: u32) -> Vec<u8> {
    bitmap_codec::flip_polarity(packed, width)
}

pub fn ppm_resolution(ppm: (u32, u32)) -> Resolution {
    bitmap_codec::ppm_resolution(ppm)
}

/// One number of `ppm_resolution` before it is made sane.
pub fn ppi(ppm: u32) -> f32 {
    let mut out = 0.0;
    blood::bitmap_ppi(ppm, &mut out);
    out
}

pub fn encode_bmp(packed: &[u8], dims: (u32, u32), ppi: Resolution) -> Result<Vec<u8>, String> {
    bitmap_codec::encode_bmp(packed, dims, ppi, JobContext::NONE)
}

/// A written BMP's stored row and length, or its refusal's code; and its head.
pub fn bmp_layout(width: u32, height: u32) -> Result<(usize, u32), i32> {
    let (mut line, mut total) = (0, 0);
    match blood::bitmap_bmp_layout(width, height, &mut line, &mut total) {
        blood::DONE => Ok((line, total)),
        refusal => Err(refusal),
    }
}

// ---------------------------------------------------------------- samples --

pub fn non_finite(samples: &[f32]) -> u64 {
    let mut out = 0;
    blood::non_finite(samples, &mut out);
    out
}

/// [`bytes_reader`], which logs what is asked of it.
pub fn logged<'a>(
    bytes: &'a [u8],
    log: &'a mut Vec<(u64, usize)>,
) -> impl FnMut(u64, usize) -> Option<Vec<u8>> + 'a {
    let mut read = bytes_reader(bytes);
    move |offset, length| {
        log.push((offset, length));
        read(offset, length)
    }
}
