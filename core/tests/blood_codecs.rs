//! The codec crate (`../codecs`): its calls and the core's safe forms of them against the libraries called directly, as the core called
//! them before Phase 4b. Every file, sample, sentence, and write into a failing writer.

use std::io::{Cursor, Error, ErrorKind, Seek, SeekFrom, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};

use doctored_codecs as c;
use doctored_core::blood::probe_codecs as live;
use zune_jpeg::zune_core::bit_depth::BitDepth;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::{DecoderOptions, EncoderOptions};

use crate::cmyk_jpeg_builder::{cmyk_jpeg, CmykJpeg};
use crate::inflate_oracle as oracle;
use crate::random_bits::Random;

fn below(r: &mut Random, n: usize) -> usize {
    (r.next() as usize) % n
}

/// Bytes of one of five kinds: noise, runs, zeros, mostly zeros, four letters.
fn bytes(r: &mut Random, n: usize) -> Vec<u8> {
    let kind = below(r, 5);
    (0..n)
        .map(|i| match kind {
            0 => r.next() as u8,
            1 => (i / 7) as u8,
            2 => 0,
            3 if below(r, 9) > 0 => 0,
            3 => r.next() as u8,
            _ => b"ab e"[below(r, 4)],
        })
        .collect()
}

/// One to three small damages.
fn spoil(r: &mut Random, b: &mut Vec<u8>) {
    for _ in 0..1 + below(r, 3) {
        if b.is_empty() {
            return;
        }
        let at = below(r, b.len());
        match below(r, 6) {
            0 => b.truncate(at),
            1 => b[at] ^= 1 << below(r, 8),
            2 => b.insert(at, r.next() as u8),
            3 => drop(b.remove(at)),
            4 => b.push(r.next() as u8),
            _ => b[at] = r.next() as u8,
        }
    }
}

/// `drc_inflate`'s answer, how far it came and what it wrote.
fn inflated(stream: &[u8], out: usize, framing: u32) -> (u32, usize, usize, Vec<u8>) {
    let (mut text, mut read, mut written) = (vec![0xA5; out], 0, 0);
    let (data, len, to) = (stream.as_ptr(), stream.len(), text.as_mut_ptr());
    // SAFETY: live slices, and values to fill.
    let answer = unsafe { c::drc_inflate(data, len, to, out, framing, &mut read, &mut written) };
    (answer, read, written, text)
}

/// The same by miniz_oxide's own call.
fn inflated_directly(stream: &[u8], out: usize, framing: u32) -> (u32, usize, usize, Vec<u8>) {
    use miniz_oxide::inflate::core::{decompress, inflate_flags as flag, DecompressorOxide};
    use miniz_oxide::inflate::TINFLStatus;
    let mut text = vec![0xA5; out];
    let header = [0, flag::TINFL_FLAG_PARSE_ZLIB_HEADER][framing as usize];
    let flags = header | flag::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    let mut state = DecompressorOxide::new();
    let (status, read, written) = decompress(&mut state, stream, &mut text, 0, flags);
    let answer = match status {
        TINFLStatus::Done => c::DONE,
        TINFLStatus::HasMoreOutput => c::MORE,
        _ => c::REFUSED,
    };
    (answer, read, written, text)
}

fn grown(stream: &[u8], limit: usize) -> (u32, usize, Option<Vec<u8>>) {
    let (mut read, mut out) = (0, c::DrcBytes::default());
    let (data, len) = (stream.as_ptr(), stream.len());
    // SAFETY: a live slice and values to fill; the bytes are copied before they are given back.
    unsafe {
        let answer = c::drc_inflate_grown(data, len, limit, c::ZLIB, &mut read, &mut out);
        let text = (answer == c::DONE).then(|| {
            if out.len == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(out.data as *const u8, out.len).to_vec()
            }
        });
        c::drc_bytes_free(&mut out);
        assert_eq!(out, c::DrcBytes::default());
        c::drc_bytes_free(&mut out);
        (answer, read, text)
    }
}

#[test]
fn streams_inflate_as_the_library_inflates_them() {
    let mut r = Random(0x4B01);
    let mut ended = [0; 6];
    for round in 0..30_000 {
        let size = [0, 1, 7, 300, 300, 5000][below(&mut r, 6)];
        let text = bytes(&mut r, size);
        let framing = (r.next() & 1) as u32;
        let level = below(&mut r, 11) as u8;
        let mut stream = live::deflate(&text, level, framing);
        let want = match framing {
            c::RAW => oracle::deflate_raw(&text, level),
            _ => oracle::deflate_zlib(&text, level),
        };
        assert_eq!(stream, want, "round {round}");
        assert_eq!(stream.capacity(), want.capacity(), "round {round}");
        if round % 3 > 0 {
            spoil(&mut r, &mut stream);
        }
        let out = match below(&mut r, 4) {
            0 => below(&mut r, text.len() + 2),
            1 => text.len() + below(&mut r, 40),
            _ => text.len(),
        };
        let got = inflated(&stream, out, framing);
        let want = inflated_directly(&stream, out, framing);
        assert_eq!(got, want, "round {round}");
        ended[got.0 as usize] += 1;
        let limit = [0, 1, text.len().saturating_sub(1), text.len(), 1 << 20][below(&mut r, 5)];
        let want = oracle::inflate_zlib_bounded(&stream, limit);
        let (answer, read, made) = grown(&stream, limit);
        match want {
            Ok(text) => assert_eq!((answer, read, made), (c::DONE, stream.len(), Some(text))),
            Err(e) if e.contains("trailing") => assert!(answer == c::DONE && read < stream.len()),
            Err(e) if e.contains("limit") => assert_eq!((answer, made), (c::MORE, None)),
            Err(_) => assert_eq!((answer, made), (c::REFUSED, None), "round {round}"),
        }
    }
    for status in [c::DONE, c::REFUSED, c::MORE] {
        assert!(ended[status as usize] > 500, "{ended:?}");
    }
}

#[test]
fn a_stream_is_cut_at_every_length() {
    let mut r = Random(0x4B02);
    let text = bytes(&mut r, 700);
    for framing in [c::RAW, c::ZLIB] {
        let stream = live::deflate(&text, 6, framing);
        for end in 0..=stream.len() {
            for out in [0, 699, 700, 701] {
                let cut = &stream[..end];
                let want = inflated_directly(cut, out, framing);
                assert_eq!(inflated(cut, out, framing), want, "{end} into {out}");
            }
        }
    }
}

#[test]
fn a_checksum_goes_on_from_any_cut() {
    let mut r = Random(0x4B03);
    for _ in 0..2_000 {
        let size = below(&mut r, 3_000);
        let text = bytes(&mut r, size);
        let want = crc32fast::hash(&text);
        let (head, tail) = text.split_at(below(&mut r, size + 1));
        assert_eq!(live::crc32(0, &text), want);
        assert_eq!(live::crc32(live::crc32(0, head), tail), want);
    }
}

#[test]
fn blood_inflates_a_profile_and_keeps_to_its_end_and_its_limit() {
    let mut r = Random(0x4B0A);
    let cap = 16 * 1024 * 1024;
    let read = |stream: &[u8]| {
        let chunk = [b"name\0\0", stream].concat();
        doctored_core::blood::probe_files::iccp_profile(&chunk)
    };
    for round in 0..3_000 {
        let size = [0, 5, 900, 4_000][below(&mut r, 4)];
        let text = bytes(&mut r, size);
        let mut stream = live::deflate(&text, 6, c::ZLIB);
        match round % 4 {
            0 => {}
            1 => stream.extend(bytes(&mut r, 1 + round % 3)),
            _ => spoil(&mut r, &mut stream),
        }
        let want = oracle::inflate_zlib_bounded(&stream, cap).ok();
        assert_eq!(read(&stream), want, "round {round}");
        assert!(round % 4 > 1 || want.is_some() == (round % 4 == 0));
    }
    for size in [cap - 1, cap, cap + 1] {
        let stream = live::deflate(&vec![7; size], 6, c::ZLIB);
        let want = oracle::inflate_zlib_bounded(&stream, cap).ok();
        assert_eq!(want.is_some(), size <= cap);
        assert!(read(&stream) == want, "{size}");
    }
}

/// What a writer does when it is called.
#[derive(Clone, Copy)]
enum Fault {
    None,
    /// Takes a few bytes at a time.
    Short,
    /// Asks now and then to be tried again.
    Interrupted,
    /// Fails from a call on.
    Fails(usize, ErrorKind),
    /// Takes nothing from a call on.
    Full(usize),
}

struct Faulty {
    to: Cursor<Vec<u8>>,
    fault: Fault,
    calls: Vec<String>,
}

impl Faulty {
    fn new(fault: Fault) -> Self {
        let (to, calls) = (Cursor::new(Vec::new()), Vec::new());
        Faulty { to, fault, calls }
    }
}

impl Write for Faulty {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let n = self.calls.len();
        self.calls.push(format!("write {}", data.len()));
        match self.fault {
            Fault::Short => self.to.write(&data[..data.len().min(1 + n % 3000)]),
            Fault::Interrupted if n % 3 == 1 => Err(ErrorKind::Interrupted.into()),
            Fault::Fails(from, kind) if n >= from => Err(Error::new(kind, "the disk is full")),
            Fault::Full(from) if n >= from => Ok(0),
            _ => self.to.write(data),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.calls.push("flush".into());
        Ok(())
    }
}

impl Seek for Faulty {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.calls.push(format!("{to:?}"));
        self.to.seek(to)
    }
}

fn fault(r: &mut Random) -> Fault {
    let kinds = [
        ErrorKind::Other,
        ErrorKind::UnexpectedEof,
        ErrorKind::StorageFull,
    ];
    match below(r, 5) {
        0 => Fault::None,
        1 => Fault::Short,
        2 => Fault::Interrupted,
        3 => Fault::Full(below(r, 12)),
        _ => Fault::Fails(below(r, 12), kinds[below(r, 3)]),
    }
}

/// A call that may panic, as a library's last write does.
fn caught<T>(call: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(call)).ok()
}

/// Up to `most` rows, each as long as one of `sizes`.
fn rows(r: &mut Random, most: usize, sizes: &[usize]) -> Vec<Vec<u8>> {
    (0..below(r, most + 1))
        .map(|_| {
            let size = sizes[below(r, sizes.len())];
            bytes(r, size)
        })
        .collect()
}

#[test]
fn a_stored_stream_makes_the_same_calls_of_its_writer() {
    let mut r = Random(0x4B04);
    let mut panicked = 0;
    for round in 0..1_500 {
        let held = rows(&mut r, 5, &[0, 1, 400, 65_535, 70_000]);
        let rows: Vec<&[u8]> = held.iter().map(Vec::as_slice).collect();
        let fault = fault(&mut r);
        let (mut to, mut want_to) = (Faulty::new(fault), Faulty::new(fault));
        let want = caught(|| -> std::io::Result<()> {
            let mut stream = fdeflate::StoredOnlyCompressor::new(&mut want_to)?;
            for row in &rows {
                stream.write_data(row)?;
            }
            stream.finish().map(drop)
        });
        let got = caught(|| live::stored_into(&rows, &mut to));
        let want = want.map(|made| made.map_err(|e| e.to_string()));
        assert_eq!(got, want, "round {round}");
        assert_eq!(to.calls, want_to.calls, "round {round}");
        assert!(to.to.get_ref() == want_to.to.get_ref(), "round {round}");
        panicked += usize::from(got.is_none());
        if got == Some(Ok(())) {
            let raw: usize = rows.iter().map(|row| row.len()).sum();
            let size = live::stored_size(raw);
            let said = fdeflate::StoredOnlyCompressor::<()>::compressed_size(raw);
            assert_eq!(size, said, "round {round}");
            // The library's count leaves out the last block when that is full.
            let full = if raw > 0 && raw.is_multiple_of(65_535) {
                65_535
            } else {
                0
            };
            assert_eq!(to.to.get_ref().len(), size + full, "round {round}");
        }
    }
    assert!(panicked > 10, "{panicked}");
}

#[test]
fn a_fast_stream_is_the_library_s_whenever_it_is_taken() {
    let mut r = Random(0x4B05);
    for round in 0..3_000 {
        let held = rows(&mut r, 8, &[0, 1, 9, 77, 400, 899]);
        let rows: Vec<&[u8]> = held.iter().map(Vec::as_slice).collect();
        let mut stream = fdeflate::Compressor::new(Vec::new()).unwrap();
        for row in &rows {
            stream.write_data(row).unwrap();
        }
        let want = stream.finish().unwrap();
        let at_least = [0, 1, 60, 500, usize::MAX][below(&mut r, 5)];
        let pieces = live::fast_taken(&rows, at_least).unwrap();
        assert!(pieces.concat() == want, "round {round}");
    }
}

/// An indexed picture: its size, its palette and its indices.
fn indexed(r: &mut Random) -> ((u16, u16), Vec<u8>, Vec<u8>) {
    let (w, h) = (1 + below(r, 70), 1 + below(r, 70));
    let colours = [2, 4, 8, 16, 32, 64, 128, 256][below(r, 8)];
    let palette: Vec<u8> = (0..3 * colours).map(|_| r.next() as u8).collect();
    let indices = bytes(r, w * h);
    let indices = indices.iter().map(|i| (usize::from(*i) % colours) as u8);
    ((w as u16, h as u16), palette, indices.collect())
}

#[test]
fn a_gif_is_written_by_the_same_calls() {
    let mut r = Random(0x4B06);
    let mut failed = 0;
    for round in 0..3_000 {
        let ((w, h), palette, mut indices) = indexed(&mut r);
        let clear = (below(&mut r, 2) == 0).then(|| r.next() as u8);
        if below(&mut r, 20) == 0 {
            indices.pop();
        }
        let fault = fault(&mut r);
        let (mut to, mut want_to) = (Faulty::new(fault), Faulty::new(fault));
        let want = caught(|| -> Result<(), gif::EncodingError> {
            let mut encoder = gif::Encoder::new(&mut want_to, w, h, &palette)?;
            encoder.write_frame(&gif::Frame {
                width: w,
                height: h,
                transparent: clear,
                buffer: (&indices[..]).into(),
                ..Default::default()
            })?;
            encoder.into_inner().map(drop)
        });
        let got = caught(|| live::gif_into((w, h), &palette, clear, &indices, &mut to));
        let want = want.map(|made| made.map_err(|e| e.to_string()));
        failed += usize::from(matches!(got, Some(Err(_))));
        assert_eq!(got, want, "round {round}");
        assert_eq!(to.calls, want_to.calls, "round {round}");
        assert!(to.to.get_ref() == want_to.to.get_ref(), "round {round}");
    }
    assert!(failed > 300, "{failed}");
}

/// A GIF's first frame by the library's own calls.
fn gif_directly(bytes: &[u8], limit: u64) -> Result<Option<(u16, u16, Vec<u8>)>, String> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::Indexed);
    options.set_memory_limit(gif::MemoryLimit::Bytes(limit.try_into().unwrap()));
    let read = options.read_info(Cursor::new(bytes));
    let mut decoder = read.map_err(|e| e.to_string())?;
    let frame = decoder.read_next_frame().map_err(|e| e.to_string())?;
    Ok(frame.map(|f| (f.width, f.height, f.buffer.to_vec())))
}

#[test]
fn a_gif_is_read_or_refused_alike() {
    let mut r = Random(0x4B07);
    let mut refused = 0;
    for round in 0..4_000 {
        let (size, palette, indices) = indexed(&mut r);
        let mut file = Vec::new();
        live::gif_into(size, &palette, None, &indices, &mut file).unwrap();
        let limit = indices.len() as u64;
        let whole = Some((size.0, size.1, indices));
        assert_eq!(live::gif_frame(&file, limit).unwrap(), whole);
        if round < 20 {
            for end in 0..file.len() {
                let cut = &file[..end];
                assert_eq!(live::gif_frame(cut, limit), gif_directly(cut, limit));
            }
        }
        for _ in 0..10 {
            let mut bad = file.clone();
            spoil(&mut r, &mut bad);
            let limit = [1, limit.max(2) - 1, limit, limit * 4][below(&mut r, 4)];
            let want = gif_directly(&bad, limit);
            refused += usize::from(want.is_err());
            assert_eq!(live::gif_frame(&bad, limit), want, "round {round}");
        }
    }
    assert!(refused > 2_000, "{refused}");
}

/// A JPEG's planes by the library's own calls.
fn jpeg_directly(bytes: &[u8]) -> Result<live::JpegPlanes, String> {
    let options = || {
        DecoderOptions::default()
            .set_strict_mode(false)
            .set_max_width(usize::MAX)
            .set_max_height(usize::MAX)
    };
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options());
    decoder.decode_headers().map_err(|e| e.to_string())?;
    let space = decoder.input_colorspace().unwrap();
    let header = decoder.dimensions().unwrap();
    let components = decoder.info().unwrap().components.into();
    decoder.set_options(options().jpeg_set_out_colorspace(space));
    let samples = decoder.decode().map_err(|e| e.to_string());
    Ok(live::JpegPlanes {
        components,
        space: match space {
            ColorSpace::Luma => c::GRAY,
            ColorSpace::YCbCr => c::YCBCR,
            ColorSpace::RGB => c::RGB,
            ColorSpace::CMYK => c::CMYK,
            ColorSpace::YCCK => c::YCCK,
            _ => c::OTHER,
        },
        header,
        decoded: samples.map(|samples| {
            let (w, h) = decoder.dimensions().unwrap();
            (w, h, samples)
        }),
    })
}

/// A JPEG of `image`'s encoder's, in gray or in colour.
fn plain_jpeg(r: &mut Random, (w, h): (u16, u16), gray: bool) -> Vec<u8> {
    let (size, kind) = if gray {
        (1, image::ExtendedColorType::L8)
    } else {
        (3, image::ExtendedColorType::Rgb8)
    };
    let raw = bytes(r, size * usize::from(w) * usize::from(h));
    let mut file = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 80)
        .encode(&raw, w.into(), h.into(), kind)
        .unwrap();
    file
}

#[test]
fn a_jpeg_s_planes_are_read_or_refused_alike() {
    let mut r = Random(0x4B08);
    let (mut refused, mut decoded, mut spaces) = (0, 0, [0; 6]);
    for round in 0..3_000 {
        let size = (1 + below(&mut r, 60) as u16, 1 + below(&mut r, 60) as u16);
        let whole = if round % 4 == 0 {
            plain_jpeg(&mut r, size, round % 8 == 0)
        } else {
            let extra = CmykJpeg {
                adobe_transform: [None, Some(0), Some(2)][below(&mut r, 3)],
                ..Default::default()
            };
            cmyk_jpeg(size.0, size.1, (r.next() as u32).to_le_bytes(), &extra)
        };
        for k in 0..8 {
            let mut file = whole.clone();
            if k > 0 {
                spoil(&mut r, &mut file);
            }
            let want = caught(|| jpeg_directly(&file));
            let got = caught(|| live::jpeg_planes(&file));
            assert_eq!(got, want, "round {round}");
            match want {
                Some(Ok(planes)) => {
                    spaces[planes.space as usize] += 1;
                    decoded += usize::from(planes.decoded.is_ok());
                }
                _ => refused += 1,
            }
        }
    }
    assert!(refused > 500 && decoded > 5_000, "{refused} {decoded}");
    let met = spaces[1..].iter().filter(|n| **n > 100).count();
    assert!(met >= 4, "{spaces:?}");
}

#[test]
fn a_jpeg_xl_codestream_and_its_refusals_are_the_library_s() {
    let mut r = Random(0x4B09);
    let spaces = [
        ColorSpace::Unknown,
        ColorSpace::Luma,
        ColorSpace::LumaA,
        ColorSpace::RGB,
        ColorSpace::RGBA,
    ];
    let mut refused = 0;
    for round in 0..600 {
        let (w, h) = (below(&mut r, 90) as u32, below(&mut r, 90) as u32);
        let channels = below(&mut r, 5);
        let size = (w * h) as usize * channels + usize::from(below(&mut r, 10) == 0);
        let samples = bytes(&mut r, size);
        let space = spaces[channels];
        let options = EncoderOptions::new(w as usize, h as usize, space, BitDepth::Eight);
        let want = caught(|| {
            let mut out = Vec::new();
            zune_jpegxl::JxlSimpleEncoder::new(&samples, options)
                .encode(&mut out)
                .map_err(|e| format!("{e:?}"))?;
            Ok(out)
        });
        refused += usize::from(matches!(want, Some(Err(_))));
        let got = caught(|| live::jxl_encode(&samples, w, h, channels as u32));
        assert_eq!(got, want, "round {round}");
    }
    assert!(refused > 50, "{refused}");
}

/// A writer that panics at a call: the calls it takes, and those it met.
struct Panics(usize, usize);

impl Write for Panics {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.1 += 1;
        assert!(self.1 <= self.0, "the writer's own panic");
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Seek for Panics {
    fn seek(&mut self, _: SeekFrom) -> std::io::Result<u64> {
        Ok(0)
    }
}

/// What a call that has to panic says.
fn said(call: impl FnOnce() -> Result<(), String>) -> String {
    let panic = catch_unwind(AssertUnwindSafe(call)).expect_err("it goes on");
    let text = panic.downcast_ref::<&str>().expect("a literal");
    text.to_string()
}

#[test]
fn a_writer_s_panic_goes_on_as_it_was_and_is_met_once() {
    for at in 0..4 {
        let mut to = Panics(at, 0);
        let why = said(|| live::gif_into((1, 1), &[0; 6], None, &[0], &mut to));
        assert_eq!((why.as_str(), to.1), ("the writer's own panic", at + 1));
        let mut to = Panics(at, 0);
        let why = said(|| live::stored_into(&[&[1, 2, 3]], &mut to));
        assert_eq!((why.as_str(), to.1), ("the writer's own panic", at + 1));
    }
}

#[test]
fn empty_buffers_and_no_handle_are_taken() {
    let (mut out, null) = (c::DrcBytes::default(), std::ptr::null());
    // SAFETY: NULL with a length of 0, NULL handles, and values to fill.
    unsafe {
        assert_eq!(c::drc_crc32(7, null, 0), 7);
        assert_eq!(c::drc_deflate(null, 0, 6, c::RAW, &mut out), c::DONE);
        assert!(out.len > 0 && out.data != 0);
        c::drc_bytes_free(&mut out);
        let error = std::ptr::null_mut();
        let (mut info, mut jpeg) = (c::DrcJpegInfo::default(), std::ptr::null_mut());
        // A text nobody asks for is not made.
        let answer = c::drc_jpeg_open(null, 0, &mut info, &mut jpeg, error);
        assert_eq!((answer, jpeg.is_null()), (c::REFUSED, true));
        let mut fast = std::ptr::null_mut();
        let answer = c::drc_fast_new(usize::MAX, &mut fast, error);
        assert_eq!((answer, fast.is_null()), (c::NO_ROOM, true));
        c::drc_fast_free(fast);
        c::drc_stored_free(std::ptr::null_mut());
        c::drc_gif_free(std::ptr::null_mut());
        c::drc_jpeg_free(jpeg);
        c::drc_bytes_free(std::ptr::null_mut());
    }
}
