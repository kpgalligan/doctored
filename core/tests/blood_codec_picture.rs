//! The flat open and save behind the codec crate, and the `image` crate's resize and blur: each against that crate called directly, as the
//! core called it before batch 4b-7. Every format, colour type and orientation, what is asked of the reader and given to the writer and
//! in what order; files cut and spoilt; limits; a reader or a writer that moves little at a time, fails or panics.

use std::io::{BufRead, Cursor, Read, Seek, SeekFrom};
use std::panic::{catch_unwind, AssertUnwindSafe};

use doctored_codecs as c;
use doctored_core::blood::probe_picture as live;
use doctored_core::blood::probe_picture::Asked;
use doctored_core::blood::probe_writing::Side;
use doctored_core::icc::IccProfile;
use doctored_core::metadata::Resolution;
use doctored_core::pixels::{FilterType, GrayImage, Orientation, RgbaImage};
use doctored_core::precision_image::PrecisionImage;
use image::{
    ColorType, DynamicImage, ExtendedColorType, ImageBuffer, ImageDecoder, ImageEncoder,
    ImageFormat, Limits,
};

use crate::blood_codec_png::{caught, quiet, Calls, End, Halting, ENDS};
use crate::cmyk_jpeg_builder::{cmyk_jpeg, CmykJpeg};
use crate::dr_image_oracle::{self as old, Attached};
use crate::random_bits::Random;
use crate::writing_sink::{Odd, Sink};

// ---- the files --------------------------------------------------------------

fn samples(random: &mut Random, count: usize) -> Vec<u8> {
    (0..count)
        .map(|i| match i / 23 % 3 {
            0 => random.next() as u8,
            1 => (i * 5) as u8,
            _ => 200,
        })
        .collect()
}

fn picture(random: &mut Random, (w, h): (u32, u32), colour: ColorType) -> DynamicImage {
    let n = w as usize * h as usize;
    let many = |random: &mut Random, each: usize| samples(random, n * each);
    let wide = |random: &mut Random, each: usize| -> Vec<u16> {
        (0..n * each).map(|_| random.next() as u16).collect()
    };
    let floats = |random: &mut Random, each: usize| -> Vec<f32> {
        (0..n * each).map(|_| random.unit() * 1.5 - 0.2).collect()
    };
    macro_rules! of {
        ($kind:ident, $data:expr) => {
            DynamicImage::$kind(ImageBuffer::from_raw(w, h, $data).unwrap())
        };
    }
    match colour {
        ColorType::L8 => of!(ImageLuma8, many(random, 1)),
        ColorType::La8 => of!(ImageLumaA8, many(random, 2)),
        ColorType::Rgb8 => of!(ImageRgb8, many(random, 3)),
        ColorType::Rgba8 => of!(ImageRgba8, many(random, 4)),
        ColorType::L16 => of!(ImageLuma16, wide(random, 1)),
        ColorType::La16 => of!(ImageLumaA16, wide(random, 2)),
        ColorType::Rgb16 => of!(ImageRgb16, wide(random, 3)),
        ColorType::Rgba16 => of!(ImageRgba16, wide(random, 4)),
        ColorType::Rgb32F => of!(ImageRgb32F, floats(random, 3)),
        ColorType::Rgba32F => of!(ImageRgba32F, floats(random, 4)),
        other => panic!("{other:?}"),
    }
}

const COLOURS: [ColorType; 10] = [
    ColorType::L8,
    ColorType::La8,
    ColorType::Rgb8,
    ColorType::Rgba8,
    ColorType::L16,
    ColorType::La16,
    ColorType::Rgb16,
    ColorType::Rgba16,
    ColorType::Rgb32F,
    ColorType::Rgba32F,
];
const WRITTEN: [ImageFormat; 13] = [
    ImageFormat::Png,
    ImageFormat::Jpeg,
    ImageFormat::Gif,
    ImageFormat::WebP,
    ImageFormat::Tiff,
    ImageFormat::Bmp,
    ImageFormat::Ico,
    ImageFormat::Tga,
    ImageFormat::Pnm,
    ImageFormat::Qoi,
    ImageFormat::Farbfeld,
    ImageFormat::Hdr,
    ImageFormat::OpenExr,
];

/// Two blocks of a DXT1 or a DXT5 picture, 8 by 4.
fn dds(random: &mut Random, five: bool) -> Vec<u8> {
    let mut out = b"DDS ".to_vec();
    let name = u32::from_le_bytes(if five { *b"DXT5" } else { *b"DXT1" });
    let header = [&[124, 0x1007, 4, 8][..], &[0; 14], &[32, 4, name]].concat();
    let caps = [0, 0, 0, 0, 0, 0x1000, 0, 0, 0, 0];
    out.extend(header.iter().chain(&caps).flat_map(|v| v.to_le_bytes()));
    out.extend(samples(random, if five { 32 } else { 16 }));
    out
}

/// A picture of two frames, the first smaller than the screen.
fn animation(random: &mut Random) -> Vec<u8> {
    let mut out = Vec::new();
    let mut gif = gif::Encoder::new(&mut out, 9, 7, &[1, 2, 3, 250, 251, 252]).unwrap();
    for (width, height, left) in [(4, 3, 2), (9, 7, 0)] {
        let buffer = (0..width * height)
            .map(|_| random.below(2) as u8)
            .collect::<Vec<u8>>();
        gif.write_frame(&gif::Frame {
            width,
            height,
            left,
            top: 1 - left / 2,
            transparent: Some(1),
            buffer: buffer.into(),
            ..gif::Frame::default()
        })
        .unwrap();
    }
    drop(gif);
    out
}

/// An EXIF packet that states `orientation`.
fn exif(orientation: u8) -> Vec<u8> {
    let mut out = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
    out.extend([orientation, 0, 0, 0, 0, 0, 0, 0]);
    out
}

/// Every format and colour type the crate writes, some with an orientation and a profile, and some it only reads. `false` from `each`
/// is no more of them.
fn forms(random: &mut Random, size: (u32, u32), mut each: impl FnMut(&str, bool, Vec<u8>)) {
    for format in WRITTEN {
        for colour in COLOURS {
            let image = picture(random, size, colour);
            let mut out = Cursor::new(Vec::new());
            // Most have no room for some of them.
            if image.write_to(&mut out, format).is_ok() {
                let name = format!("{format:?} of {colour:?}");
                each(&name, format == ImageFormat::Tiff, out.into_inner());
            }
        }
    }
    for turn in 0..=9 {
        let rgb = picture(random, size, ColorType::Rgb8);
        let data = rgb.as_bytes();
        let mut out = Vec::new();
        let mut jpeg = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80);
        jpeg.set_exif_metadata(exif(turn)).unwrap();
        jpeg.set_icc_profile(vec![turn; 70]).unwrap();
        let kind = ExtendedColorType::Rgb8;
        jpeg.write_image(data, size.0, size.1, kind).unwrap();
        each(&format!("Jpeg turned {turn}"), false, out);
        let mut out = Vec::new();
        let mut webp = image::codecs::webp::WebPEncoder::new_lossless(&mut out);
        webp.set_exif_metadata(exif(turn)).unwrap();
        webp.set_icc_profile(vec![turn; 70]).unwrap();
        webp.write_image(data, size.0, size.1, kind).unwrap();
        each(&format!("WebP turned {turn}"), false, out);
    }
    each("DXT1", false, dds(random, false));
    each("DXT5", false, dds(random, true));
    each("an animation", false, animation(random));
    let inks = cmyk_jpeg(16, 9, [10, 200, 90, 30], &CmykJpeg::default());
    each("a CMYK JPEG", false, inks);
    each("text", false, b"no picture at all".to_vec());
    each("", false, Vec::new());
}

// ---- opening ------------------------------------------------------------------

/// A reader that notes each call, and lends little at a time where `most` is small.
struct Noted<'a> {
    file: Cursor<&'a [u8]>,
    most: usize,
    calls: &'a mut Vec<(char, usize)>,
}

impl Read for Noted<'_> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        self.calls.push(('r', into.len()));
        let most = into.len().min(self.most);
        self.file.read(&mut into[..most])
    }
}

impl BufRead for Noted<'_> {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        self.calls.push(('f', 0));
        let held = self.file.fill_buf()?;
        Ok(&held[..held.len().min(self.most)])
    }

    fn consume(&mut self, count: usize) {
        self.calls.push(('c', count));
        self.file.consume(count);
    }
}

impl Seek for Noted<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let at = self.file.seek(to)?;
        self.calls.push(('s', at as usize));
        Ok(at)
    }
}

fn kind_of(colour: ColorType) -> (u32, u32) {
    match colour {
        ColorType::L8 => (c::GRAY, c::U8),
        ColorType::La8 => (c::GRAY_ALPHA, c::U8),
        ColorType::Rgb8 => (c::RGB, c::U8),
        ColorType::Rgba8 => (c::RGB_ALPHA, c::U8),
        ColorType::L16 => (c::GRAY, c::U16),
        ColorType::La16 => (c::GRAY_ALPHA, c::U16),
        ColorType::Rgb16 => (c::RGB, c::U16),
        ColorType::Rgba16 => (c::RGB_ALPHA, c::U16),
        ColorType::Rgb32F => (c::RGB, c::F32),
        ColorType::Rgba32F => (c::RGB_ALPHA, c::F32),
        other => panic!("{other:?}"),
    }
}

type Limited = (u32, u32, u64);
const OWN: Limited = (u32::MAX, u32::MAX, 512 << 20);

/// What `live::flat_told` tells, by the crate itself.
fn expected<'a>(
    reader: impl BufRead + Seek + 'a,
    (width, height, most): Limited,
    asked: Asked,
) -> (Vec<String>, Vec<u8>) {
    let mut limits = Limits::no_limits();
    limits.max_image_width = Some(width);
    limits.max_image_height = Some(height);
    limits.max_alloc = Some(most);
    let opened = catch_unwind(AssertUnwindSafe(|| {
        old::flat_decoder(reader, asked.tiff, limits, "a file")
    }));
    let mut decoder = match opened {
        Ok(Ok(decoder)) => decoder,
        Ok(Err(why)) => return (vec![why], Vec::new()),
        Err(_) => return (vec!["panicked".into()], Vec::new()),
    };
    let ((w, h), (kind, sample)) = (decoder.dimensions(), kind_of(decoder.color_type()));
    let mut out = vec![format!("{w} {h} {kind} {sample}")];
    let mut stated = 1;
    out.push(caught(|| match decoder.orientation() {
        Ok(found) => {
            stated = found.to_exif();
            stated.to_string()
        }
        Err(why) => why.to_string(),
    }));
    out.push(caught(|| {
        let told = |icc| format!("{icc:?}");
        decoder.icc_profile().map_or_else(|e| e.to_string(), told)
    }));
    let turn = Orientation::from_exif(asked.orientation.unwrap_or(stated));
    let turn = turn.unwrap_or(Orientation::NoTransforms);
    let mut samples = Vec::new();
    out.push(caught(|| {
        match old::decoded(decoder, asked.most, "a file") {
            Ok(image) => {
                let mut image = old::straightened(image, asked.associated);
                image.apply_orientation(old::theirs(turn));
                let made = image.to_rgba8();
                let (w, h) = made.dimensions();
                samples = made.into_raw();
                format!("{w} {h} room {}", samples.capacity())
            }
            Err(why) => why,
        }
    }));
    (out, samples)
}

/// The working limit of these opens: a spoilt header may state any size, and one past this is refused.
const WORKING: u64 = 32 << 20;

/// Both of a file read so much at a time; whether it opened. Each call of the reader is the same one.
fn same(name: &str, bytes: &[u8], most: usize, limits: Limited, asked: Asked) -> bool {
    let (mut ours, mut theirs) = (Vec::new(), Vec::new());
    let noted = |calls| Noted {
        file: Cursor::new(bytes),
        most,
        calls,
    };
    let got = live::flat_told(noted(&mut ours), limits, asked);
    let want = expected(noted(&mut theirs), limits, asked);
    assert_eq!(got.0, want.0, "{name} {limits:?} {asked:?}");
    assert!(got.1 == want.1, "the samples of {name} {asked:?}");
    assert!(ours == theirs, "the reads of {name} {most} {asked:?}");
    !got.1.is_empty()
}

fn plain(tiff: bool) -> Asked {
    Asked {
        tiff,
        associated: false,
        orientation: None,
        keep: false,
        most: WORKING,
    }
}

#[test]
fn every_form_opens_the_same() {
    let mut random = Random(4701);
    let (mut told, mut opened) = (0, 0);
    forms(&mut random, (61, 43), |name, tiff, bytes| {
        for most in [usize::MAX, 64 * 1024, 100, 7] {
            opened += usize::from(same(name, &bytes, most, OWN, plain(tiff)));
            told += 1;
        }
        for turn in 1..=8 {
            for associated in [false, true] {
                let asked = Asked {
                    tiff,
                    associated,
                    orientation: Some(turn),
                    keep: turn % 2 == 0,
                    most: WORKING,
                };
                same(name, &bytes, usize::MAX, OWN, asked);
            }
        }
        // A file called what it is not.
        same(name, &bytes, usize::MAX, OWN, plain(!tiff));
    });
    assert!(opened > 280 && opened < told, "{opened} of {told}");
}

#[test]
fn each_limit_refuses_from_the_same_number_on() {
    let mut random = Random(4702);
    let mut refused = [0; 3];
    forms(&mut random, (21, 13), |name, tiff, bytes| {
        for n in [1, 12, 13, 14, 20, 21, 22, 23, 40] {
            let asked = plain(tiff);
            let across = same(name, &bytes, 999, (n, u32::MAX, OWN.2), asked);
            let down = same(name, &bytes, 999, (u32::MAX, n, OWN.2), asked);
            refused[0] += usize::from(!across);
            refused[1] += usize::from(!down);
        }
        let size = 21 * 13;
        for most in [
            0,
            1,
            size,
            3 * size - 1,
            3 * size,
            4 * size,
            9 * size,
            1 << 20,
        ] {
            for near in [0, 1, 200] {
                let limits = (u32::MAX, u32::MAX, most + near);
                refused[2] += usize::from(!same(name, &bytes, 999, limits, plain(tiff)));
            }
        }
    });
    assert!(refused.iter().all(|n| *n > 250), "{refused:?}");
}

/// The working limit refuses a picture whose samples and RGBA8 ones are past it, in the crate's words and with nothing more read, and opens
/// it from the byte on that holds both.
#[test]
fn the_working_limit_refuses_from_the_same_byte_on() {
    const PAST: &str = "failed to decode a file: Memory limit exceeded";
    let mut random = Random(4708);
    let mut opened = 0;
    forms(&mut random, (23, 9), |name, tiff, bytes| {
        let open = old::flat_decoder(Cursor::new(&bytes), tiff, Limits::default(), "");
        let Ok(decoder) = open else { return };
        let (w, h) = decoder.dimensions();
        let need = decoder.total_bytes() + 4 * u64::from(w) * u64::from(h);
        for most in [0, need / 2, need - 1, need, need + 1] {
            let asked = Asked {
                most,
                ..plain(tiff)
            };
            let fits = same(name, &bytes, 999, OWN, asked);
            let said = live::flat_told(Cursor::new(&bytes), OWN, asked).0;
            assert_eq!(said[3] == PAST, most < need, "{name} {most}: {said:?}");
            opened += usize::from(fits);
        }
    });
    assert!(opened > 80, "{opened}");
    // Sums that stop at the largest number: what no limit refuses, the crate does, since no buffer is that long.
    let farbfeld = |w: u32, h: u32| {
        let side = [w.to_be_bytes(), h.to_be_bytes()].concat();
        [b"farbfeld".to_vec(), side, vec![0; 8]].concat()
    };
    for (w, h) in [(1 << 31, 3 << 28), (1 << 30, 1 << 30)] {
        for most in [WORKING, 1 << 62, u64::MAX - 1, u64::MAX] {
            let asked = Asked {
                most,
                ..plain(false)
            };
            let file = farbfeld(w, h);
            assert!(!same("farbfeld", &file, 999, OWN, asked));
            let said = live::flat_told(Cursor::new(&file), OWN, asked).0;
            assert_eq!(said.last().unwrap(), PAST, "{w} {h} {most}");
        }
    }
}

#[test]
fn a_file_cut_anywhere_is_refused_the_same() {
    let mut random = Random(4703);
    let mut cuts = 0;
    forms(&mut random, (5, 4), |name, tiff, bytes| {
        for end in 0..bytes.len().min(900) {
            let name = format!("{name} cut at {end}");
            same(
                &name,
                &bytes[..end],
                [usize::MAX, 50][end % 2],
                OWN,
                plain(tiff),
            );
            cuts += 1;
        }
    });
    assert!(cuts > 15_000, "{cuts}");
}

#[test]
fn a_file_with_any_byte_spoilt_is_read_the_same() {
    let mut random = Random(4704);
    let mut spoilt = 0;
    quiet(|| {
        forms(&mut random, (5, 4), |name, tiff, bytes| {
            for at in 0..bytes.len().min(700) {
                for value in [0, 0xFF, bytes[at] ^ 1, bytes[at].wrapping_add(16)] {
                    let mut file = bytes.clone();
                    file[at] = value;
                    let name = format!("{name}, {at} is {value}");
                    same(&name, &file, usize::MAX, OWN, plain(tiff));
                    spoilt += 1;
                }
            }
        });
    });
    assert!(spoilt > 60_000, "{spoilt}");
}

#[test]
fn spoilt_files_are_read_the_same() {
    let (mut random, mut chosen) = (Random(4705), Random(4706));
    let (mut opened, mut told) = (0, 0);
    quiet(|| {
        forms(&mut random, (19, 14), |name, tiff, bytes| {
            for round in 0..if bytes.is_empty() { 0 } else { 250 } {
                let mut file = bytes.clone();
                for _ in 0..1 + chosen.below(3) {
                    let near = [file.len(), file.len().min(90)][chosen.below(2)];
                    let at = chosen.below(near);
                    match chosen.below(4) {
                        0 => file[at] = chosen.next() as u8,
                        1 => file[at] ^= 1 << chosen.below(8),
                        2 => file.truncate(at.max(1)),
                        _ => file.insert(at, chosen.next() as u8),
                    }
                }
                let limits = match chosen.below(5) {
                    0 => (u32::MAX, u32::MAX, chosen.below(9000) as u64),
                    _ => OWN,
                };
                let asked = Asked {
                    tiff,
                    associated: chosen.below(3) == 0,
                    orientation: None,
                    keep: chosen.below(2) == 0,
                    most: [WORKING, chosen.below(4000) as u64][usize::from(chosen.below(5) == 0)],
                };
                let most = [usize::MAX, 33][chosen.below(2)];
                let name = format!("{name} {round}");
                opened += usize::from(same(&name, &file, most, limits, asked));
                told += 1;
            }
        });
    });
    assert!(opened > 4000 && told > 18_000, "{opened} of {told}");
}

/// A reader that stops at any of its first calls: the failure's words, or its panic going on.
#[test]
fn a_reader_that_stops_stops_the_open() {
    let mut random = Random(4707);
    let (mut failed, mut panicked) = (0, 0);
    quiet(|| {
        forms(&mut random, (9, 6), |name, tiff, bytes| {
            for at in (1..14).chain([20, 40, 80]) {
                for end in ENDS {
                    for most in [usize::MAX, 20] {
                        let halting = || Halting {
                            file: Cursor::new(&bytes[..]),
                            most,
                            calls: Calls::until(at, end),
                        };
                        let got = live::flat_told(halting(), OWN, plain(tiff));
                        let want = expected(halting(), OWN, plain(tiff));
                        assert_eq!(got, want, "{name} {at} {end:?}");
                        failed += usize::from(got.0.last().unwrap().contains("the disk is gone"));
                    }
                }
                let panicking = || Halting {
                    file: Cursor::new(&bytes[..]),
                    most: 64,
                    calls: Calls::until(at, End::Panics),
                };
                let got = live::flat_told(panicking(), OWN, plain(tiff)).0;
                let want = expected(panicking(), OWN, plain(tiff)).0;
                // After the first panic the crate's decoder would go on with what the panic left, and ours is asked no more.
                let first = want.iter().position(|line| line == "panicked");
                let upto = first.map_or(want.len(), |at| at + 1).min(got.len());
                assert_eq!(got[..upto], want[..upto], "{name} {at}");
                panicked += usize::from(first.is_some());
            }
        });
    });
    assert!(failed > 1500 && panicked > 500, "{failed} {panicked}");
}

// ---- writing ------------------------------------------------------------------

type Attachment = (Option<Vec<u8>>, Option<Vec<u8>>, Option<[f32; 2]>);

fn attachments() -> Vec<Attachment> {
    let density = |x, y| Some([x, y]);
    vec![
        (None, None, None),
        (Some(vec![9; 300]), None, density(300.0, 150.4)),
        (None, Some(exif(6)), None),
        (None, Some(exif(1)), density(0.2, 29_999.5)),
        (Some(vec![7; 66_000]), Some(exif(3)), density(72.0, 72.0)),
        (Some(Vec::new()), Some(Vec::new()), None),
        (
            Some(vec![1; 65_519]),
            Some(vec![2; 65_600]),
            density(1e9, -4.0),
        ),
        (Some(vec![1; 17 << 20]), None, None),
    ]
}

fn side((icc, exif, dpi): &Attachment) -> (Side, Attached<'_>) {
    let ours = Side {
        icc: icc.clone(),
        exif: exif.clone(),
        xmp: None,
        jpeg_xmp: Vec::new(),
        iptc: None,
        dpi: dpi.map(|[x, y]| Resolution { x, y }),
        spots: None,
        paths: Vec::new(),
    };
    let theirs = Attached {
        icc: icc.as_deref(),
        exif: exif.as_deref(),
        dpi: *dpi,
    };
    (ours, theirs)
}

/// Both files of one picture into sinks like `sink`; whether it was written.
fn same_file(
    format: Option<i32>,
    (w, h): (u32, u32),
    data: &[u8],
    quality: u8,
    attached: &Attachment,
    sink: &Sink,
) -> bool {
    let (ours, theirs) = side(attached);
    let (mut a, mut b) = (sink.clone(), sink.clone());
    let told = |made: Result<(), String>| made.map_or_else(|why| why, |()| "written".into());
    let (got, want) = match format {
        Some(format) => {
            let image = RgbaImage::from_raw(w, h, data.to_vec()).unwrap();
            (
                caught(|| told(live::written(format, &image, quality, &ours, &mut a))),
                caught(|| told(old::encode_into(&image, &mut b, format, quality, theirs))),
            )
        }
        None => (
            caught(|| told(live::gray_jpeg(data, (w, h), quality, &ours, &mut a))),
            caught(|| told(old::gray_jpeg(data, (w, h), quality, theirs, &mut b))),
        ),
    };
    let name = format!("{format:?} {w}x{h} {quality}, calls {}", a.calls.len());
    assert_eq!(got, want, "{name}");
    if matches!(sink.odd, Some((_, Odd::Panics))) {
        // A writer that panicked is asked for nothing more, where the GIF encoder that unwound still wrote its last byte.
        assert!(b.bytes.starts_with(&a.bytes), "the bytes of {name}");
    } else {
        assert!(a.bytes == b.bytes, "the bytes of {name}");
        assert!(a.calls == b.calls, "the calls of {name}");
    }
    got == "written"
}

const FILES: [(Option<i32>, usize); 5] = [
    (Some(1), 4),
    (Some(3), 4),
    (Some(4), 4),
    (Some(5), 4),
    (None, 1),
];

#[test]
fn every_file_is_written_the_same() {
    let mut random = Random(4709);
    let mut written = 0;
    let sizes = [(1, 1), (1, 9), (17, 1), (16, 16), (61, 43), (300, 211)];
    for (format, channels) in FILES {
        for size in sizes {
            let n = size.0 as usize * size.1 as usize;
            for attached in &attachments() {
                let data = samples(&mut random, n * channels);
                for quality in [0, 1, 50, 92, 100, 255] {
                    if quality > 0 && matches!(format, Some(3..=5)) {
                        continue;
                    }
                    let sink = Sink::default();
                    written +=
                        usize::from(same_file(format, size, &data, quality, attached, &sink));
                }
            }
        }
        // No picture, and one past what a GIF or a JPEG states.
        for size in [(0, 0), (0, 4), (4, 0), (65_536, 1), (1, 65_535)] {
            let data = vec![3; size.0 as usize * size.1 as usize * channels];
            let none = (None, None, None);
            same_file(format, size, &data, 80, &none, &Sink::default());
        }
    }
    assert!(written > 450, "{written}");
}

/// A sink that takes little, and one that fails for good, once, or panics at any call.
#[test]
fn a_writer_that_stops_stops_the_file() {
    let mut random = Random(4710);
    let mut stopped = 0;
    quiet(|| {
        for (format, channels) in FILES {
            let (size, all) = ((11, 9), attachments());
            let data = samples(&mut random, 99 * channels);
            for attached in &all[..5] {
                let quality = 70;
                let mut whole = Sink::default();
                let (ours, _) = side(attached);
                let image = |data: &[u8]| RgbaImage::from_raw(11, 9, data.to_vec());
                match format {
                    Some(format) => {
                        let image = image(&data).unwrap();
                        live::written(format, &image, quality, &ours, &mut whole).unwrap();
                    }
                    None => live::gray_jpeg(&data, size, quality, &ours, &mut whole).unwrap(),
                }
                for short in [1, 5, 1000] {
                    let sink = Sink {
                        short,
                        ..Sink::default()
                    };
                    assert!(same_file(format, size, &data, quality, attached, &sink));
                }
                let calls = whole.calls.len();
                for at in (0..calls + 2).filter(|at| calls < 400 || at % 7 == 0 || *at < 60) {
                    same_file(format, size, &data, quality, attached, &Sink::failing(at));
                    for odd in [Odd::Refuses, Odd::Interrupted, Odd::Full, Odd::Panics] {
                        let sink = Sink {
                            odd: Some((at, odd)),
                            ..Sink::default()
                        };
                        let whole = same_file(format, size, &data, quality, attached, &sink);
                        stopped += usize::from(!whole);
                    }
                }
            }
        }
    });
    assert!(stopped > 3000, "{stopped}");
}

// ---- resizing and blurring ------------------------------------------------------

const FILTERS: [(FilterType, image::imageops::FilterType); 5] = {
    use image::imageops::FilterType as Theirs;
    [
        (FilterType::Nearest, Theirs::Nearest),
        (FilterType::Triangle, Theirs::Triangle),
        (FilterType::CatmullRom, Theirs::CatmullRom),
        (FilterType::Gaussian, Theirs::Gaussian),
        (FilterType::Lanczos3, Theirs::Lanczos3),
    ]
};

#[test]
fn a_resize_is_the_crates() {
    let mut random = Random(4711);
    let sizes = [(1, 1), (1, 13), (16, 1), (7, 5), (64, 41), (200, 3)];
    for from in sizes.into_iter().chain([(0, 0), (0, 5)]) {
        let n = from.0 as usize * from.1 as usize;
        // A buffer longer than its picture is read as far as the picture goes.
        for longer in [0, 9] {
            let (rgba, gray) = (
                samples(&mut random, 4 * n + longer),
                samples(&mut random, n + longer),
            );
            for to in sizes {
                for (ours, theirs) in FILTERS {
                    let name = format!("{from:?} to {to:?} by {ours:?}");
                    let image = RgbaImage::from_raw(from.0, from.1, rgba.clone()).unwrap();
                    let got = live::resize(&image, to.0, to.1, ours);
                    let image: ImageBuffer<image::Rgba<u8>, _> =
                        ImageBuffer::from_raw(from.0, from.1, rgba.clone()).unwrap();
                    let want = image::imageops::resize(&image, to.0, to.1, theirs);
                    assert_eq!(got.dimensions(), to, "{name}");
                    assert!(got.as_raw() == want.as_raw(), "{name}");
                    assert_eq!(got.as_raw().capacity(), want.as_raw().capacity(), "{name}");
                    let image = GrayImage::from_raw(from.0, from.1, gray.clone()).unwrap();
                    let got = live::resize_gray(&image, to.0, to.1, ours);
                    let image: ImageBuffer<image::Luma<u8>, _> =
                        ImageBuffer::from_raw(from.0, from.1, gray.clone()).unwrap();
                    let want = image::imageops::resize(&image, to.0, to.1, theirs);
                    assert!(got.as_raw() == want.as_raw(), "gray {name}");
                    assert_eq!(got.as_raw().capacity(), want.as_raw().capacity(), "{name}");
                }
            }
        }
    }
}

const SIGMAS: [f32; 12] = [
    1.0e-3, 0.05, 0.3, 0.5, 0.8, 1.0, 1.7, 2.5, 3.3, 3.99, 5.0, 12.0,
];

#[test]
fn a_blur_is_the_crates() {
    let mut random = Random(4712);
    for (w, h) in [(1u32, 1u32), (1, 9), (8, 1), (5, 4), (40, 31), (150, 20)] {
        let data = samples(&mut random, w as usize * h as usize * 4);
        let floats: Vec<[f32; 4]> = (0..w * h)
            .map(|_| std::array::from_fn(|_| random.unit() * 2.0 - 0.5))
            .collect();
        for sigma in SIGMAS {
            let image: ImageBuffer<image::Rgba<u8>, _> =
                ImageBuffer::from_raw(w, h, data.as_slice()).unwrap();
            let want = image::imageops::blur(&image, sigma).into_raw();
            assert!(live::blur8(&data, (w, h), sigma) == want, "{w}x{h} {sigma}");
            let image: ImageBuffer<image::Rgba<f32>, _> =
                ImageBuffer::from_raw(w, h, floats.as_flattened()).unwrap();
            let want = image::imageops::blur(&image, sigma).into_raw();
            let asked = std::sync::Mutex::new(Vec::new());
            let (mut got, mut given) = (Vec::new(), Vec::new());
            live::blurred(
                (w, h),
                sigma,
                |y, row| {
                    asked.lock().unwrap().push(y);
                    let at = y * w as usize;
                    row.copy_from_slice(floats[at..at + w as usize].as_flattened());
                },
                |y, row| {
                    given.push(y);
                    got.extend_from_slice(row);
                },
            );
            let bits = |v: &[f32]| v.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
            assert!(bits(got.as_flattened()) == bits(&want), "{w}x{h} {sigma}");
            // Each row once, from the top, and only then the blurred ones.
            let rows: Vec<usize> = (0..h as usize).collect();
            assert_eq!((asked.into_inner().unwrap(), given), (rows.clone(), rows));
        }
    }
}

#[test]
fn a_panic_over_a_row_goes_on_after_the_blur() {
    quiet(|| {
        for (asked, given) in [(3, 99), (0, 99), (99, 0), (99, 5)] {
            let (rows, mut handed) = (std::sync::Mutex::new(0), 0);
            let ran = catch_unwind(AssertUnwindSafe(|| {
                live::blurred(
                    (4, 8),
                    1.0,
                    |y, row| {
                        *rows.lock().unwrap() += 1;
                        assert!(y != asked, "the row asked for");
                        row.fill(0.5);
                    },
                    |y, _| {
                        handed += 1;
                        assert!(y != given, "the row given");
                    },
                );
            }));
            let panic = ran.expect_err("a panic");
            let said = panic.downcast_ref::<String>().cloned();
            let said = said.or_else(|| panic.downcast_ref::<&str>().map(|s| (*s).to_string()));
            let wanted = if asked < 99 {
                "the row asked for"
            } else {
                "the row given"
            };
            assert_eq!(said.as_deref(), Some(wanted));
            // None is asked for after the one that was not there, and none of a blur of what was not read is handed over.
            assert_eq!(handed, if asked < 8 { 0 } else { given + 1 });
            assert_eq!(
                rows.into_inner().unwrap_or_else(|e| e.into_inner()),
                8.min(asked + 1)
            );
        }
    });
}

#[test]
fn the_typed_sharpens_blur_is_the_crates_tile_by_tile() {
    let mut random = Random(4713);
    for (w, h) in [(1, 1), (300, 9), (40, 270), (200, 140)] {
        let pixels: Vec<[u16; 4]> = (0..w * h)
            .map(|i| {
                let [r, g, b, a] = std::array::from_fn(|_| random.next() as u16);
                [r, g, b, [u16::MAX, a, 0, 1][(i % 4) as usize]]
            })
            .collect();
        let float = |p: &[u16; 4]| p.map(|code| f32::from(code) / 65535.0);
        let floats: Vec<[f32; 4]> = pixels.iter().map(float).collect();
        let image = PrecisionImage::from_rgba16(w, h, pixels, IccProfile::srgb(), None).unwrap();
        for sigma in [0.05f32, 1.0, 2.5, 3.99] {
            let halo = (4.0 * sigma + 4.0).ceil() as u32;
            let got = live::sharpened_from(&image, sigma).unwrap();
            let want = old::blurred_in_tiles(&floats, (w, h), sigma, halo);
            let bits = |v: &[[f32; 4]]| v.iter().map(|p| p.map(f32::to_bits)).collect::<Vec<_>>();
            assert!(bits(&got) == bits(&want), "{w}x{h} {sigma}");
        }
    }
}

// ---- a profile's sentences --------------------------------------------------------

/// Equal texts with equal room, since a document keeps some.
fn same_text(got: String, want: String, name: &str) {
    assert_eq!(got, want, "{name}");
    assert_eq!(got.capacity(), want.capacity(), "the room of {got:?}");
}

#[test]
fn a_profile_is_decided_and_worded_as_it_was() {
    let long = "x".repeat(100_000);
    for name in [
        "",
        "sRGB",
        "Ünïcode “quoted”",
        "{name}",
        "\u{FFFD}\0",
        &long,
    ] {
        for space in ["GRAY", "CMYK", "Lab", "", "\0\0\0\0", "{}"] {
            for kind in 0..6 {
                for device in 0..3 {
                    for (able, from) in [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)] {
                        let profile = (kind, name, space, 16_777_217, device, able == 1);
                        let (action, got) = live::profile_decided(profile, from);
                        let (wanted, want) = old::decided(profile, from);
                        assert_eq!(action, wanted, "{kind} {device} {able} {from}");
                        same_text(got, want, space);
                    }
                }
            }
        }
        for kind in ["Gray", "CMYK"] {
            same_text(
                live::converted_sentence(name, kind),
                old::converted_sentence(name, kind),
                kind,
            );
        }
        let (got, want) = (live::untagged_cmyk_sentence, old::untagged_cmyk_sentence);
        same_text(got(Some(name)), want(Some(name)), name);
    }
    same_text(
        live::untagged_cmyk_sentence(None),
        old::untagged_cmyk_sentence(None),
        "none",
    );
}
