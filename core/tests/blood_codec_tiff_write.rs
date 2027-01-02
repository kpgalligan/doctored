//! TIFF writing behind the codec crate: random files, made by its calls and by the `tiff` crate called directly, as the core called it
//! before batch 4b-5. Every write and seek, offset and sentence, for each kind of picture at the sizes its strips turn on, in order and
//! with a writer that takes little, refuses for good or once, or panics. What the core writes with them is `blood_tiff_write.rs`'s.

use std::ffi::c_void;
use std::io::{ErrorKind, Seek, SeekFrom, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};

use doctored_codecs as c;
use tiff::encoder::colortype::{self, ColorType};
use tiff::encoder::{Compression, DirectoryEncoder, TiffEncoder, TiffKindStandard, TiffValue};
use tiff::tags::{PhotometricInterpretation, SampleFormat, Tag, Type};
use tiff::{Directory, TiffResult};

use crate::random_bits::Random;
use crate::writing_sink::{Odd, Sink};

/// One thing asked of a writer, in an order that makes a file.
#[derive(Debug)]
enum Ask {
    Directory(bool),
    /// Tags, types and values, put in together.
    Fields(Vec<(u16, u16, Vec<u8>)>),
    Data(Vec<u8>),
    End,
    Picture(Picture, Vec<(u16, u16, Vec<u8>)>),
}

#[derive(Debug)]
struct Picture {
    size: (u32, u32),
    /// Its place in [`KINDS`].
    kind: usize,
    /// Its samples' bytes, which may be too few.
    samples: Vec<u32>,
    len: usize,
}

/// Photometric interpretation, sample type and samples a pixel.
const KINDS: [(u32, u32, u32); 22] = [
    (1, c::U8, 1),
    (1, c::U8, 2),
    (2, c::U8, 4),
    (3, c::U8, 1),
    (3, c::U8, 2),
    (5, c::U8, 4),
    (8, c::U8, 3),
    (8, c::U8, 4),
    (1, c::U16, 1),
    (1, c::U16, 2),
    (2, c::U16, 4),
    (5, c::U16, 4),
    (8, c::U16, 3),
    (8, c::U16, 4),
    (1, c::F16, 1),
    (1, c::F16, 2),
    (2, c::F16, 3),
    (2, c::F16, 4),
    (1, c::F32, 1),
    (1, c::F32, 2),
    (2, c::F32, 3),
    (2, c::F32, 4),
];

fn width(sample: u32) -> usize {
    match sample {
        c::U8 => 1,
        c::F32 => 4,
        _ => 2,
    }
}

// ---- through the crate ------------------------------------------------------

unsafe extern "C" fn write(
    context: *mut c_void,
    data: *const u8,
    len: usize,
    taken: *mut usize,
    failure: *mut c::DrcFailure,
) -> u32 {
    let data = if len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(data, len) }
    };
    let sink = unsafe { &mut *context.cast::<Sink>() };
    told(failure, || sink.write(data), |n| unsafe { taken.write(n) })
}

unsafe extern "C" fn flush(context: *mut c_void, failure: *mut c::DrcFailure) -> u32 {
    let sink = unsafe { &mut *context.cast::<Sink>() };
    told(failure, || sink.flush(), |()| ())
}

unsafe extern "C" fn seek(
    context: *mut c_void,
    from: u32,
    by: i64,
    at: *mut u64,
    failure: *mut c::DrcFailure,
) -> u32 {
    assert_eq!(from, c::FROM_START);
    let sink = unsafe { &mut *context.cast::<Sink>() };
    let to = SeekFrom::Start(by as u64);
    told(failure, || sink.seek(to), |now| unsafe { at.write(now) })
}

fn told<T>(
    failure: *mut c::DrcFailure,
    call: impl FnOnce() -> std::io::Result<T>,
    done: impl FnOnce(T),
) -> u32 {
    match call() {
        Ok(value) => {
            done(value);
            c::DONE
        }
        Err(e) => {
            let (kind, why) = (e.kind(), e.to_string());
            unsafe {
                if kind == ErrorKind::Interrupted {
                    (*failure).kind = c::INTERRUPTED;
                }
                c::drc_bytes_put(why.as_ptr(), why.len(), &mut (*failure).text);
            }
            c::REFUSED
        }
    }
}

fn said(mut error: c::DrcBytes) -> String {
    let mut out = vec![0; error.len];
    unsafe {
        c::drc_bytes_get(&error, 0, out.as_mut_ptr(), out.len());
        c::drc_bytes_free(&mut error);
    }
    String::from_utf8(out).unwrap()
}

/// What each call answers, to the first that refuses; the handle is then freed.
fn through(asks: &[Ask], deflate: bool, sink: &mut Sink) -> Vec<String> {
    let calls = c::DrcSink {
        context: std::ptr::from_mut(sink).cast(),
        write,
        flush,
        seek,
    };
    let mut out = Vec::new();
    let (mut at, mut error) = (0, c::DrcBytes::default());
    let e = &mut error;
    unsafe {
        let t = c::drc_tiff_write_new(&calls, if deflate { 8 } else { 1 });
        let mut done = c::drc_tiff_write_header(t, e) == c::DONE;
        let fields = |put: &[(u16, u16, Vec<u8>)], e: &mut c::DrcBytes| {
            let each = put.iter().map(|(tag, kind, v)| c::DrcTiffField {
                tag: *tag,
                kind: *kind,
                len: v.len(),
            });
            let each: Vec<_> = each.collect();
            let values: Vec<u8> = put.iter().flat_map(|f| f.2.clone()).collect();
            let (data, len) = (values.as_ptr(), values.len());
            c::drc_tiff_write_fields(t, each.as_ptr(), each.len(), data, len, e) == c::DONE
        };
        for ask in asks {
            if !done {
                break;
            }
            out.push(at.to_string());
            done = match ask {
                Ask::Directory(image) => {
                    c::drc_tiff_write_directory(t, (*image).into(), e) == c::DONE
                }
                Ask::Fields(put) => fields(put, e),
                Ask::Data(data) => {
                    c::drc_tiff_write_data(t, data.as_ptr(), data.len(), &mut at, e) == c::DONE
                }
                Ask::End => c::drc_tiff_write_end(t, &mut at, e) == c::DONE,
                Ask::Picture(of, put) => {
                    let ((w, h), (photometric, sample, count)) = (of.size, KINDS[of.kind]);
                    let data = of.samples.as_ptr().cast();
                    c::drc_tiff_write_picture(t, w, h, photometric, sample, count, e) == c::DONE
                        && fields(put, e)
                        && c::drc_tiff_write_samples(t, data, of.len, e) == c::DONE
                }
            };
        }
        out.push(at.to_string());
        out.push(if done { "done".into() } else { said(error) });
        c::drc_tiff_write_free(t);
    }
    out
}

// ---- and directly -----------------------------------------------------------

macro_rules! own {
    ($($name:ident: $inner:ty, $what:ident, $format:ident, $bits:literal, $count:literal;)*) => {$(
        struct $name;
        impl ColorType for $name {
            type Inner = $inner;
            const TIFF_VALUE: PhotometricInterpretation = PhotometricInterpretation::$what;
            const BITS_PER_SAMPLE: &'static [u16] = &[$bits; $count];
            const SAMPLE_FORMAT: &'static [SampleFormat] = &[SampleFormat::$format; $count];
            fn horizontal_predict(_: &[$inner], _: &mut Vec<$inner>) {
                unreachable!()
            }
        }
    )*};
}
own! {
    GrayA8: u8, BlackIsZero, Uint, 8, 2;
    Palette8: u8, RGBPalette, Uint, 8, 1;
    PaletteA8: u8, RGBPalette, Uint, 8, 2;
    Lab8: u8, CIELab, Uint, 8, 3;
    LabA8: u8, CIELab, Uint, 8, 4;
    GrayA16: u16, BlackIsZero, Uint, 16, 2;
    Lab16: u16, CIELab, Uint, 16, 3;
    LabA16: u16, CIELab, Uint, 16, 4;
    Gray16F: u16, BlackIsZero, IEEEFP, 16, 1;
    GrayA16F: u16, BlackIsZero, IEEEFP, 16, 2;
    Rgb16F: u16, RGB, IEEEFP, 16, 3;
    Rgba16F: u16, RGB, IEEEFP, 16, 4;
    GrayA32F: f32, BlackIsZero, IEEEFP, 32, 2;
}

type Fields<'a, 'b> = DirectoryEncoder<'a, &'b mut Sink, TiffKindStandard>;

fn put(tags: &mut Fields<'_, '_>, fields: &[(u16, u16, Vec<u8>)]) -> TiffResult<()> {
    let mut directory = Directory::empty();
    for (tag, kind, value) in fields {
        let entry = tags.write_entry_bytes(Type::from_u16(*kind).unwrap(), value)?;
        directory.extend([(Tag::from_u16_exhaustive(*tag), entry)]);
    }
    tags.extend_from(&directory);
    Ok(())
}

fn picture<C: ColorType>(
    encoder: &mut TiffEncoder<&mut Sink>,
    of: &Picture,
    fields: &[(u16, u16, Vec<u8>)],
) -> TiffResult<()>
where
    [C::Inner]: TiffValue,
{
    let mut image = encoder.new_image::<C>(of.size.0, of.size.1)?;
    put(image.encoder(), fields)?;
    let bytes = unsafe { std::slice::from_raw_parts(of.samples.as_ptr().cast::<u8>(), of.len) };
    // SAFETY: numbers, every bit pattern of which is one.
    image.write_data(unsafe { bytes.align_to().1 })
}

fn directly(asks: &[Ask], deflate: bool, sink: &mut Sink) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = 0;
    let run = || -> TiffResult<()> {
        let mut encoder = TiffEncoder::new(sink)?;
        if deflate {
            encoder = encoder.with_compression(Compression::Deflate(Default::default()));
        }
        let mut asks = asks.iter();
        while let Some(ask) = asks.next() {
            out.push(at.to_string());
            match ask {
                Ask::Directory(image) => {
                    let mut tags = if *image {
                        encoder.image_directory()?
                    } else {
                        encoder.extra_directory()?
                    };
                    for ask in asks.by_ref() {
                        out.push(at.to_string());
                        match ask {
                            Ask::Fields(fields) => put(&mut tags, fields)?,
                            Ask::Data(data) => {
                                at = u32::try_from(tags.write_data(data.as_slice())?)?;
                            }
                            _ => break,
                        }
                    }
                    at = tags.finish_with_offsets()?.offset;
                }
                Ask::Picture(of, put) => {
                    let write = [
                        picture::<colortype::Gray8>,
                        picture::<GrayA8>,
                        picture::<colortype::RGBA8>,
                        picture::<Palette8>,
                        picture::<PaletteA8>,
                        picture::<colortype::CMYK8>,
                        picture::<Lab8>,
                        picture::<LabA8>,
                        picture::<colortype::Gray16>,
                        picture::<GrayA16>,
                        picture::<colortype::RGBA16>,
                        picture::<colortype::CMYK16>,
                        picture::<Lab16>,
                        picture::<LabA16>,
                        picture::<Gray16F>,
                        picture::<GrayA16F>,
                        picture::<Rgb16F>,
                        picture::<Rgba16F>,
                        picture::<colortype::Gray32Float>,
                        picture::<GrayA32F>,
                        picture::<colortype::RGB32Float>,
                        picture::<colortype::RGBA32Float>,
                    ][of.kind];
                    write(&mut encoder, of, put)?;
                }
                _ => unreachable!("{ask:?}"),
            }
        }
        Ok(())
    };
    let answer = run();
    out.push(at.to_string());
    out.push(match answer {
        Ok(()) => "done".into(),
        Err(why) => why.to_string(),
    });
    out
}

fn same(asks: &[Ask], deflate: bool, sink: &Sink) -> (Vec<String>, Sink) {
    let (mut got, mut want) = (sink.clone(), sink.clone());
    let answer = through(asks, deflate, &mut got);
    assert_eq!(answer, directly(asks, deflate, &mut want));
    assert!(got == want, "{answer:?}");
    (answer, got)
}

// ---- what is asked ----------------------------------------------------------

fn some_fields(random: &mut Random) -> Vec<(u16, u16, Vec<u8>)> {
    let mut one = |_| {
        let (tag, kind) = (random.next() as u16, 1 + random.below(18) as u16);
        let (kind, width) = match kind {
            1 | 2 | 6 | 7 => (kind, 1),
            3 | 8 => (kind, 2),
            4 | 9 | 11 | 13 => (kind, 4),
            5 | 10 | 12 | 16 | 17 | 18 => (kind, 8),
            _ => (1, 1),
        };
        let count = [0, 1, 2, 3, 4, 5, 40][random.below(7)];
        // Now and then a length that is no whole number of them.
        let odd = usize::from(random.below(60) == 0);
        let value = (0..count * width + odd).map(|i| i as u8);
        (tag, kind, value.collect())
    };
    (0..4).map(&mut one).collect()
}

fn a_picture(random: &mut Random, kind: usize, size: (u32, u32)) -> Picture {
    let (_, sample, count) = KINDS[kind];
    let len = size.0 as usize * size.1 as usize * count as usize * width(sample);
    let samples = (0..len.div_ceil(4)).map(|i| match i % 3 {
        0 => random.next() as u32,
        _ => i as u32 / 100,
    });
    Picture {
        size,
        kind,
        samples: samples.collect(),
        len,
    }
}

fn asks(random: &mut Random, round: usize) -> Vec<Ask> {
    let mut out = Vec::new();
    for _ in 0..random.below(4) {
        let image = random.below(3) == 0;
        out.push(Ask::Directory(image));
        for _ in 0..random.below(4) {
            out.push(match random.below(3) {
                0 => Ask::Data(vec![5; random.below(30)]),
                _ => Ask::Fields(some_fields(random)),
            });
        }
        out.push(Ask::End);
    }
    for i in 0..random.below(3) {
        let size = (1 + random.below(9) as u32, 1 + random.below(9) as u32);
        let mut of = a_picture(random, (round + i) % 22, size);
        match random.below(40) {
            0 => of.size.0 = 0,
            // Fewer samples than pixels.
            1 => of.len = 0,
            _ => {}
        }
        out.push(Ask::Picture(of, some_fields(random)));
    }
    out
}

#[test]
fn a_tiff_is_written_as_the_library_writes_it() {
    let mut random = Random(4450);
    let (mut refused, mut ends) = (0, std::collections::BTreeSet::new());
    for round in 0..6000 {
        let (asks, deflate) = (asks(&mut random, round), random.below(2) == 0);
        let (answer, whole) = same(&asks, deflate, &Sink::default());
        ends.insert(
            answer
                .last()
                .unwrap()
                .split(' ')
                .take(2)
                .collect::<String>(),
        );
        if round % 40 != 0 {
            continue;
        }
        for short in [1, 3] {
            let sink = Sink {
                short,
                ..Sink::default()
            };
            assert!(same(&asks, deflate, &sink).1.bytes == whole.bytes || deflate);
        }
        for at in 0..whole.calls.len() {
            let _ = same(&asks, deflate, &Sink::failing(at));
            for odd in [Odd::Refuses, Odd::Interrupted, Odd::Full] {
                let sink = Sink {
                    odd: Some((at + 1, odd)),
                    ..Sink::default()
                };
                let (answer, _) = same(&asks, deflate, &sink);
                refused += usize::from(answer.last().unwrap() != "done");
            }
        }
    }
    assert!(refused > 3000, "{refused}");
    // Done, no dimensions, a value that is no whole number of its type, and too few samples.
    assert!(ends.len() >= 4, "{ends:?}");
}

/// A strip is as many rows as make a megabyte: one row and no more, a strip and a row, several, and a row past it.
#[test]
fn every_picture_is_cut_into_the_same_strips() {
    let mut random = Random(4451);
    for (kind, (_, sample, count)) in KINDS.into_iter().enumerate() {
        let pixel = width(sample) as u32 * count;
        let wide = 1000 / pixel;
        let rows = 1_000_000_u32.div_ceil(wide * pixel);
        let sizes = [
            (wide, rows),
            (wide, rows + 1),
            (wide, rows - 1),
            (wide, 3 * rows + 7),
            (1_000_000 / pixel + 1, 2),
        ];
        for (i, size) in sizes.into_iter().enumerate() {
            let asks = [Ask::Picture(
                a_picture(&mut random, kind, size),
                some_fields(&mut random),
            )];
            let (_, file) = same(&asks, (kind + i) % 4 == 0, &Sink::default());
            assert!(file.calls.len() > 10);
        }
    }
}

/// What lies past a classic TIFF's offsets, or is longer, is refused as the library refuses a number that does not fit.
#[test]
fn data_past_a_classic_tiffs_offsets_is_refused_the_same() {
    /// Where it is, and nothing else.
    unsafe extern "C" fn skip(
        _: *mut c_void,
        _: *const u8,
        len: usize,
        taken: *mut usize,
        _: *mut c::DrcFailure,
    ) -> u32 {
        unsafe { taken.write(len) };
        c::DONE
    }
    let why = tiff::TiffError::from(u32::try_from(u64::MAX).unwrap_err()).to_string();
    let most = vec![0u8; (1 << 32) + 1];
    let mut sink = Sink::default();
    // (first, second): the second starts where the first and the header end.
    for (first, second, fits) in [
        (u32::MAX as usize - 8, 1, true),
        (u32::MAX as usize - 7, 1, false),
        (0, u32::MAX as usize, true),
        (0, u32::MAX as usize + 1, false),
    ] {
        let calls = c::DrcSink {
            context: std::ptr::from_mut(&mut sink).cast(),
            write: skip,
            flush,
            seek,
        };
        let (mut at, mut error) = (7, c::DrcBytes::default());
        let e = &mut error;
        unsafe {
            let t = c::drc_tiff_write_new(&calls, 1);
            assert_eq!(c::drc_tiff_write_header(t, e), c::DONE);
            assert_eq!(c::drc_tiff_write_directory(t, 1, e), c::DONE);
            let put = c::drc_tiff_write_data(t, most.as_ptr(), first, &mut at, e);
            assert_eq!((put, at), (c::DONE, 8));
            let put = c::drc_tiff_write_data(t, most.as_ptr(), second, &mut at, e);
            assert_eq!(put == c::DONE, fits, "{first} {second}");
            if fits {
                assert_eq!(at as usize, first + 8);
            } else {
                assert_eq!(said(error), why);
            }
            c::drc_tiff_write_free(t);
        }
    }
}

/// A panic of the library's, or a call that no order of calls allows, stops in the crate, and its handle can be freed.
#[test]
fn a_call_out_of_order_answers_that_it_panicked() {
    let mut sink = Sink::default();
    let calls = c::DrcSink {
        context: std::ptr::from_mut(&mut sink).cast(),
        write,
        flush,
        seek,
    };
    let (mut at, mut error) = (0, c::DrcBytes::default());
    let (none, e) = (std::ptr::null(), &mut error);
    let quiet = || unsafe {
        let t = c::drc_tiff_write_new(&calls, 1);
        let fields = std::ptr::null();
        let mut out = vec![
            c::drc_tiff_write_directory(t, 1, e),
            c::drc_tiff_write_end(t, &mut at, e),
            c::drc_tiff_write_header(t, e),
            c::drc_tiff_write_header(t, e),
            c::drc_tiff_write_data(t, none, 0, &mut at, e),
            c::drc_tiff_write_picture(t, 1, 1, 9, c::U8, 1, e),
            c::drc_tiff_write_directory(t, 1, e),
            c::drc_tiff_write_directory(t, 1, e),
            c::drc_tiff_write_samples(t, none, 0, e),
            c::drc_tiff_write_fields(t, fields, 0, none, 0, e),
        ];
        out.push(99);
        c::drc_tiff_write_free(t);
        out
    };
    let answers = catch_unwind(AssertUnwindSafe(quiet)).unwrap();
    assert_eq!(answers, [0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 99]);
}
