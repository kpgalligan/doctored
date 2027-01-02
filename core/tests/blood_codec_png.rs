//! PNG behind the codec crate, both ways: each call and the core's safe form of it against the `png` and `image` crates called directly, as
//! the core called them before batch 4b-3. Every number, sample and sentence, and what comes first; a reader or a writer that moves
//! little at a time, fails or panics; and a gray JPEG, which the same calls read.

use std::borrow::Cow;
use std::io::{BufRead, Cursor, Error, ErrorKind, Seek, SeekFrom, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};

use doctored_codecs as c;
use doctored_core::blood::probe_png::{
    hash, own_limits, picture_told, png_into, png_told, Read, Wanted, Written, MOST, PICTURE_PNG,
};
use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::codecs::png::{CompressionType, FilterType, PngDecoder, PngEncoder};
use image::{ColorType, DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, Limits};

use crate::png_forms::{self as forms, exif, spoil};
use crate::random_bits::Random;

/// A panic of the library's, or of the reader's or writer's, as a line.
pub fn caught(run: impl FnOnce() -> String) -> String {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| "panicked".into())
}

/// `run` with no panic printed.
pub fn quiet(run: impl FnOnce()) {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let ran = catch_unwind(AssertUnwindSafe(run));
    std::panic::set_hook(hook);
    if let Err(panic) = ran {
        std::panic::resume_unwind(panic);
    }
}

fn refused(why: impl std::fmt::Display) -> String {
    format!("refused: {why}")
}

fn icc() -> Vec<u8> {
    doctored_core::icc::IccProfile::srgb().bytes().to_vec()
}

fn kind(colour: png::ColorType) -> u32 {
    match colour {
        png::ColorType::Grayscale => c::GRAY,
        png::ColorType::GrayscaleAlpha => c::GRAY_ALPHA,
        png::ColorType::Rgb => c::RGB,
        png::ColorType::Rgba => c::RGB_ALPHA,
        png::ColorType::Indexed => c::PALETTE,
    }
}

/// What the `png` crate says to what [`png_told`] asks, in its order.
fn png_expected(from: impl BufRead + Seek, limit: usize, read: Read) -> Vec<String> {
    let opened = catch_unwind(AssertUnwindSafe(|| {
        png::Decoder::new_with_limits(from, png::Limits { bytes: limit }).read_info()
    }));
    let mut png = match opened {
        Ok(Ok(png)) => png,
        Ok(Err(why)) => return vec![refused(why)],
        Err(_) => return vec!["panicked".into()],
    };
    let info = png.info();
    let line = png.output_line_size(info.width).unwrap();
    let bytes = png.output_buffer_size().unwrap();
    let (w, h, interlaced) = (info.width, info.height, u32::from(info.interlaced));
    let (colour, bits) = (kind(info.color_type), info.bit_depth as u8);
    let mut out = vec![format!(
        "{w} {h} {colour} {bits} {interlaced} {line} {bytes}"
    )];
    if bytes > MOST || line > MOST {
        return out;
    }
    let (count, more) = match read {
        Read::Rows(more) => (usize::MAX, more),
        Read::Whole(count) => (count, 0),
    };
    let room = line.saturating_add_signed(more);
    let mut ended = 0;
    for _ in 0..count {
        let said = caught(|| match png.next_row() {
            Ok(Some(row)) if row.data().len() <= room => format!("1 {}", hash(row.data())),
            Ok(Some(row)) => format!("1 {} long", row.data().len()),
            Ok(None) => format!("0 {}", hash(&[])),
            Err(why) => refused(why),
        });
        ended += usize::from(!said.starts_with('1'));
        out.push(said);
        if ended == 2 || out.len() > 5000 {
            return out;
        }
    }
    let mut into = vec![0xA5; bytes];
    out.push(caught(|| match png.next_frame(&mut into) {
        Ok(f) => format!("{} {} {} {}", f.width, f.height, f.line_size, hash(&into)),
        Err(why) => refused(why),
    }));
    out
}

/// What the `image` crate says to what [`picture_told`] asks of `open`'s decoder.
fn picture_expected<D: ImageDecoder>(
    open: impl FnOnce(Limits) -> image::ImageResult<(D, bool)>,
    (width, height, most): (u32, u32, u64),
    wanted: Wanted,
) -> Vec<String> {
    let mut limits = Limits::no_limits();
    limits.max_image_width = Some(width);
    limits.max_image_height = Some(height);
    limits.max_alloc = Some(most);
    let (mut decoder, animated) = match catch_unwind(AssertUnwindSafe(|| open(limits.clone()))) {
        Ok(Ok(opened)) => opened,
        Ok(Err(why)) => return vec![refused(why)],
        Err(_) => return vec!["panicked".into()],
    };
    let (w, h) = decoder.dimensions();
    let (colour, sample) = match decoder.color_type() {
        ColorType::L8 => (c::GRAY, c::U8),
        ColorType::La8 => (c::GRAY_ALPHA, c::U8),
        ColorType::Rgb8 => (c::RGB, c::U8),
        ColorType::Rgba8 => (c::RGB_ALPHA, c::U8),
        ColorType::L16 => (c::GRAY, c::U16),
        ColorType::La16 => (c::GRAY_ALPHA, c::U16),
        ColorType::Rgb16 => (c::RGB, c::U16),
        ColorType::Rgba16 => (c::RGB_ALPHA, c::U16),
        other => panic!("{other:?}"),
    };
    let (animated, total) = (u32::from(animated), decoder.total_bytes());
    let mut out = vec![format!("{w} {h} {colour} {sample} {animated} {total}")];
    out.push(caught(|| match decoder.icc_profile() {
        Ok(icc) => format!("{:?}", icc.map(|icc| hash(&icc))),
        Err(why) => refused(why),
    }));
    out.push(caught(|| match decoder.orientation() {
        Ok(found) => found.to_exif().to_string(),
        Err(why) => refused(why),
    }));
    if wanted == Wanted::Samples && total > MOST as u64 {
        return out;
    }
    out.push(caught(|| {
        let made = || -> image::ImageResult<Vec<u8>> {
            if wanted == Wanted::Samples {
                let mut into = vec![0xA5; total as usize];
                decoder.read_image(&mut into)?;
                return Ok(into);
            }
            limits.reserve(total)?;
            decoder.set_limits(limits)?;
            let image = DynamicImage::from_decoder(decoder)?;
            Ok(match wanted {
                Wanted::Rgba8 => image.to_rgba8().into_raw(),
                _ => image.to_luma8().into_raw(),
            })
        };
        made().map_or_else(refused, |bytes| hash(&bytes))
    }));
    out
}

fn of_png<R: BufRead + Seek>(
    from: R,
) -> impl FnOnce(Limits) -> image::ImageResult<(PngDecoder<R>, bool)> {
    |limits| {
        let png = PngDecoder::with_limits(from, limits)?;
        let animated = png.is_apng()?;
        Ok((png, animated))
    }
}

type Limited = (u32, u32, u64);
const WANTED: [Wanted; 3] = [Wanted::Samples, Wanted::Rgba8, Wanted::Gray8];
const NO_READER: Option<Cursor<&[u8]>> = None;

/// Both forms of `bytes`, lent whole, and what was said of it.
fn same(name: &str, bytes: &[u8], limits: Limited, read: Read, wanted: Wanted) -> [Vec<String>; 2] {
    let rows = png_told(Some(bytes), NO_READER, limits.2 as usize, read);
    let whole = png_expected(Cursor::new(bytes), limits.2 as usize, read);
    assert_eq!(rows, whole, "{name} {limits:?} {read:?}");
    let picture = picture_told(PICTURE_PNG, Some(bytes), NO_READER, limits, wanted);
    let whole = picture_expected(of_png(Cursor::new(bytes)), limits, wanted);
    assert_eq!(picture, whole, "{name} {limits:?} {wanted:?}");
    [rows, picture]
}

fn sound(told: &[String]) -> bool {
    !told.iter().any(|line| line.starts_with("refused"))
}

const PLENTY: Limited = (u32::MAX, u32::MAX, 1 << 26);

#[test]
fn every_form_is_read_the_same() {
    let mut random = Random(4301);
    let (mut told, mut whole) = (0, 0);
    forms::all(&mut random, (40, 1), &icc(), |name, bytes| {
        for read in [Read::Rows(0), Read::Rows(3), Read::Rows(-1), Read::Whole(0)] {
            for wanted in WANTED {
                let [rows, picture] = same(name, &bytes, PLENTY, read, wanted);
                whole += usize::from(sound(&rows) && sound(&picture));
                told += 1;
            }
        }
        // Some rows by themselves, then the rest.
        for count in [1, 3] {
            same(name, &bytes, PLENTY, Read::Whole(count), Wanted::Samples);
        }
    });
    assert!(whole * 10 > told * 7, "{whole} of {told}");
}

#[test]
fn each_limit_refuses_from_the_same_number_on() {
    let mut random = Random(4302);
    let mut turned = [0; 3];
    forms::all(&mut random, (6, 1), &icc(), |name, bytes| {
        let [_, free] = same(name, &bytes, PLENTY, Read::Whole(0), Wanted::Rgba8);
        if !sound(&free) {
            return;
        }
        // The least of each that the file is read with.
        let read = |limits| {
            sound(&picture_told(
                PICTURE_PNG,
                Some(&bytes),
                NO_READER,
                limits,
                Wanted::Rgba8,
            ))
        };
        let least = |limits: &dyn Fn(u64) -> Limited| {
            let (mut low, mut high) = (0, PLENTY.2);
            while high - low > 1 {
                let middle = low + (high - low) / 2;
                if read(limits(middle)) {
                    high = middle;
                } else {
                    low = middle;
                }
            }
            high
        };
        let by: [&dyn Fn(u64) -> Limited; 3] = [
            &|n| (n as u32, u32::MAX, PLENTY.2),
            &|n| (u32::MAX, n as u32, PLENTY.2),
            &|n| (u32::MAX, u32::MAX, n),
        ];
        for (limits, turned) in by.iter().zip(&mut turned) {
            let turn = least(limits);
            for at in turn.saturating_sub(2)..turn + 2 {
                for (read, wanted) in [(Read::Rows(0), WANTED[0]), (Read::Whole(0), WANTED[2])] {
                    same(name, &bytes, limits(at), read, wanted);
                }
            }
            *turned += 1;
        }
    });
    assert!(turned.iter().all(|n| *n > 120), "{turned:?}");
    let own = Limits::default();
    assert_eq!((own.max_image_width, own.max_image_height), (None, None));
    assert_eq!(own_limits(), (u32::MAX, u32::MAX, own.max_alloc.unwrap()));
}

/// What a test does to a file, in every way or so many times.
fn read_some(random: &mut Random) -> (Limited, Read, Wanted) {
    let limits = match random.below(6) {
        0 => (30, 30, 1 << 26),
        1 => (u32::MAX, u32::MAX, 1 + random.below(200_000) as u64),
        _ => PLENTY,
    };
    let read = [Read::Rows(0), Read::Whole(0), Read::Whole(2)][random.below(3)];
    (limits, read, WANTED[random.below(3)])
}

#[test]
fn a_file_cut_anywhere_is_refused_the_same() {
    let mut random = Random(4303);
    let mut cuts = 0;
    forms::all(&mut random, (3, 1), &[7; 200], |name, bytes| {
        if bytes.len() > 1500 {
            return;
        }
        for end in 0..bytes.len() {
            let (limits, read, wanted) = (
                [PLENTY][0],
                [Read::Rows(0), Read::Whole(0)][end % 2],
                WANTED[end % 3],
            );
            same(
                &format!("{name} cut at {end}"),
                &bytes[..end],
                limits,
                read,
                wanted,
            );
            cuts += 1;
        }
    });
    assert!(cuts > 15_000, "{cuts}");
}

#[test]
fn a_file_with_any_byte_spoilt_is_read_the_same() {
    let mut random = Random(4304);
    let mut chosen = Random(4305);
    forms::all(&mut random, (1, 1), &[7; 200], |name, bytes| {
        if bytes.len() > 900 {
            return;
        }
        for at in 0..bytes.len() {
            for value in [0, 0xFF, bytes[at] ^ 1, bytes[at].wrapping_add(16)] {
                let mut spoilt = bytes.clone();
                spoilt[at] = value;
                let (limits, read, wanted) = read_some(&mut chosen);
                same(
                    &format!("{name}, {at} is {value}"),
                    &spoilt,
                    limits,
                    read,
                    wanted,
                );
            }
        }
    });
}

#[test]
fn spoilt_files_are_read_the_same() {
    let mut random = Random(4306);
    let mut chosen = Random(4307);
    let (mut sentences, mut held) = (std::collections::BTreeSet::new(), 0);
    forms::all(&mut random, (40, 1), &icc(), |name, bytes| {
        for round in 0..40 {
            let mut spoilt = bytes.clone();
            spoil(&mut chosen, &mut spoilt);
            let (limits, read, wanted) = read_some(&mut chosen);
            let told = same(&format!("{name} {round}"), &spoilt, limits, read, wanted);
            held += usize::from(sound(&told[1]));
            let refusals = told.into_iter().flatten();
            sentences.extend(refusals.filter(|line| line.starts_with("refused")));
        }
    });
    assert!(
        sentences.len() > 60 && held > 5000,
        "{} {held}",
        sentences.len()
    );
}

/// How a reader or a writer ends.
#[derive(Clone, Copy, Debug)]
pub enum End {
    Whole,
    Fails(ErrorKind),
    Panics,
}

pub const ENDS: [End; 3] = [
    End::Fails(ErrorKind::Other),
    End::Fails(ErrorKind::UnexpectedEof),
    End::Fails(ErrorKind::Interrupted),
];

/// When a reader's or a writer's calls stop: at the `at`th, and from then on. An interrupted one fails once.
#[derive(Clone, Copy)]
pub struct Calls {
    made: usize,
    at: usize,
    end: End,
}

impl Calls {
    pub fn until(at: usize, end: End) -> Self {
        Self { made: 0, at, end }
    }

    fn called(&mut self) -> std::io::Result<()> {
        self.made += 1;
        match self.end {
            End::Fails(ErrorKind::Interrupted) if self.made != self.at => Ok(()),
            End::Fails(kind) if self.made >= self.at => Err(Error::new(kind, "the disk is gone")),
            End::Panics if self.made == self.at => panic!("a panic of the caller's"),
            _ => Ok(()),
        }
    }
}

/// A reader of at most `most` bytes at a time.
pub struct Halting<'a> {
    pub file: Cursor<&'a [u8]>,
    pub most: usize,
    pub calls: Calls,
}

impl std::io::Read for Halting<'_> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        self.calls.called()?;
        let most = into.len().min(self.most);
        self.file.read(&mut into[..most])
    }
}

impl BufRead for Halting<'_> {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        self.calls.called()?;
        let held = self.file.fill_buf()?;
        Ok(&held[..held.len().min(self.most)])
    }

    fn consume(&mut self, count: usize) {
        // A panic here has no failed call to come back with.
        if self.calls.at == 7 && matches!(self.calls.end, End::Panics) && self.calls.made == 5 {
            panic!("a panic while nothing is read");
        }
        self.file.consume(count);
    }
}

impl Seek for Halting<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.file.seek(to)
    }
}

/// Up to the first panic, after which a library is as its reader left it and the crate's handle is only freed.
fn first(mut told: Vec<String>) -> Vec<String> {
    if let Some(at) = told.iter().position(|line| line == "panicked") {
        told.truncate(at + 1);
    }
    told
}

#[test]
fn a_reader_may_give_little_fail_or_panic() {
    let mut random = Random(4308);
    let (mut gone, mut panics) = (0, 0);
    quiet(|| {
        forms::all(&mut random, (4, 1), &icc(), |name, bytes| {
            let reader = |most, at, end| Halting {
                file: Cursor::new(&bytes),
                most,
                calls: Calls::until(at, end),
            };
            let mut both = |most, at, end| {
                let read = [Read::Rows(0), Read::Whole(0)][at % 2];
                let bytes = PLENTY.2 as usize;
                let told = first(png_told(None, Some(reader(most, at, end)), bytes, read));
                let whole = first(png_expected(reader(most, at, end), bytes, read));
                assert_eq!(told, whole, "{name} {most} {at} {end:?}");
                let wanted = WANTED[at % 3];
                let given = Some(reader(most, at, end));
                let picture = first(picture_told(PICTURE_PNG, None, given, PLENTY, wanted));
                let whole = of_png(reader(most, at, end));
                let whole = first(picture_expected(whole, PLENTY, wanted));
                assert_eq!(picture, whole, "{name} {most} {at} {end:?} {wanted:?}");
                for last in [told.last(), picture.last()] {
                    gone += usize::from(last.unwrap().ends_with("the disk is gone"));
                    panics += usize::from(last.unwrap() == "panicked");
                }
            };
            // How much comes at once can decide what the library makes of a broken stream, so the two read alike.
            for most in [1, 7, 300] {
                both(most, 0, End::Whole);
            }
            for at in (1..40).chain([60, 100]) {
                for end in ENDS {
                    both(40, at, end);
                }
                both(usize::MAX, at, End::Panics);
                both(40, at, End::Panics);
            }
        });
    });
    assert!(gone > 5000 && panics > 3000, "{gone} {panics}");
}

/// What a writer has of a file, moved at most `most` bytes at a time.
struct Taking {
    file: Vec<u8>,
    sizes: Vec<usize>,
    flushed: usize,
    most: usize,
    calls: Calls,
}

impl Taking {
    fn new(most: usize, at: usize, end: End) -> Self {
        Self {
            file: Vec::new(),
            sizes: Vec::new(),
            flushed: 0,
            most,
            calls: Calls::until(at, end),
        }
    }

    fn had(self) -> (Vec<u8>, Vec<usize>, usize) {
        (self.file, self.sizes, self.flushed)
    }
}

impl Write for Taking {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.calls.called()?;
        let count = data.len().min(self.most);
        self.file.extend_from_slice(&data[..count]);
        self.sizes.push(data.len());
        Ok(count)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.calls.called()?;
        self.flushed += 1;
        Ok(())
    }
}

/// The `png` crate's own writing of what `png_into` is given.
fn encoded(form: &Written<'_>, colour: u8, data: &[u8], to: &mut Taking) -> String {
    caught(|| {
        let mut info = png::Info::with_size(form.size.0, form.size.1);
        info.color_type = png::ColorType::from_u8(colour).unwrap();
        info.bit_depth = png::BitDepth::from_u8(form.bits as u8).unwrap();
        info.palette = form.palette.map(Cow::Borrowed);
        info.trns = form.alphas.map(Cow::Borrowed);
        info.icc_profile = form.icc.map(Cow::Borrowed);
        info.exif_metadata = form.exif.map(Cow::Borrowed);
        let write = || -> Result<(), png::EncodingError> {
            let mut writer = png::Encoder::with_info(to, info)?.write_header()?;
            writer.write_image_data(data)?;
            writer.finish()
        };
        write().map_or_else(refused, |()| "written".into())
    })
}

/// And the `image` crate's.
fn written(form: &Written<'_>, stored: bool, data: &[u8], to: &mut Taking) -> String {
    let colour = match (form.kind, form.bits) {
        (c::GRAY, 8) => ExtendedColorType::L8,
        (c::GRAY_ALPHA, 8) => ExtendedColorType::La8,
        (c::RGB, 8) => ExtendedColorType::Rgb8,
        (c::RGB_ALPHA, 8) => ExtendedColorType::Rgba8,
        (c::GRAY, _) => ExtendedColorType::L16,
        (c::GRAY_ALPHA, _) => ExtendedColorType::La16,
        (c::RGB, _) => ExtendedColorType::Rgb16,
        _ => ExtendedColorType::Rgba16,
    };
    caught(|| {
        let mut encoder = if stored {
            let none = CompressionType::Uncompressed;
            PngEncoder::new_with_quality(to, none, FilterType::NoFilter)
        } else {
            PngEncoder::new(to)
        };
        if let Some(icc) = form.icc {
            encoder.set_icc_profile(icc.to_vec()).unwrap();
        }
        if let Some(exif) = form.exif {
            encoder.set_exif_metadata(exif.to_vec()).unwrap();
        }
        let made = encoder.write_image(data, form.size.0, form.size.1, colour);
        made.map_or_else(refused, |()| "written".into())
    })
}

#[test]
fn what_is_written_is_the_same_byte_for_byte() {
    let mut random = Random(4309);
    let (icc, packet) = (icc(), exif(6));
    let (mut files, mut stopped) = (0, 0);
    quiet(|| {
        for round in 0..900 {
            let (colour, bits) = forms::KINDS[round % 15];
            let size = match random.below(12) {
                // Past one IDAT's and one stored block's bytes.
                0 => (150 + random.below(200), 200 + random.below(100)),
                1 => (0, 3),
                2 => (3, 0),
                _ => (1 + random.below(40), 1 + random.below(30)),
            };
            let shape = forms::Form {
                size,
                kind: (colour, bits),
                interlaced: false,
            };
            let rows = if size.0 * size.1 == 0 {
                Vec::new()
            } else {
                shape.rows(&mut random, &[0])
            };
            let line = rows.len() / size.1.max(1);
            let unfiltered = rows.chunks(line.max(1)).flat_map(|row| &row[1..]);
            let mut data: Vec<u8> = unfiltered.copied().collect();
            if random.below(12) == 0 {
                // Not a whole picture: a refusal of one library and a panic of the other.
                data.truncate(random.below(data.len() + 1));
            }
            let palette: Vec<u8> = (0..3 << bits.min(8)).map(|n| n as u8).collect();
            let alphas = vec![9; 1 + random.below(1 << bits.min(8))];
            let some = |random: &mut Random, of| match random.below(5) {
                0 => Some(&[][..]),
                1 | 2 => Some(of),
                _ => None,
            };
            let form = Written {
                size: (size.0 as u32, size.1 as u32),
                kind: kind(png::ColorType::from_u8(colour).unwrap()),
                bits: bits.into(),
                // A palette PNG without one is refused.
                palette: (colour == 3 && random.below(9) > 0).then_some(&palette),
                alphas: (colour == 3)
                    .then_some(&alphas[..])
                    .filter(|_| random.below(2) == 0),
                icc: some(&mut random, &icc),
                exif: some(&mut random, &packet),
            };
            let ways = [None, Some(false), Some(true)];
            for stored in ways
                .into_iter()
                .filter(|way| way.is_none() || (bits >= 8 && colour != 3))
            {
                let mut both = |most, at, end| {
                    let (mut to, mut library) =
                        (Taking::new(most, at, end), Taking::new(most, at, end));
                    let said = png_into(&form, stored, &data, &mut to);
                    let whole = match stored {
                        None => encoded(&form, colour, &data, &mut library),
                        Some(stored) => written(&form, stored, &data, &mut library),
                    };
                    let name =
                        format!("{round} {size:?} {colour} {bits} {stored:?} {most} {at} {end:?}");
                    assert_eq!(said, whole, "{name}");
                    // A library goes on writing as a panic unwinds through it, and the crate's writer, which has panicked, takes nothing.
                    let (made, library) = (to.had(), library.had());
                    if matches!(end, End::Panics) && said == "panicked" {
                        assert!(library.0.starts_with(&made.0), "{name}");
                    } else {
                        assert!(made == library, "{name}");
                    }
                    files += usize::from(said == "written");
                    stopped += usize::from(said != "written");
                };
                both(usize::MAX, 0, End::Whole);
                both(100, 0, End::Whole);
                for at in [1, 2, 3, 5, 9, 14, 22, 40] {
                    both(4000, at, ENDS[at % 3]);
                    both(4000, at, End::Panics);
                }
            }
        }
    });
    assert!(files > 5000 && stopped > 10_000, "{files} {stopped}");
}

#[test]
fn a_gray_jpeg_is_read_the_same() {
    let mut random = Random(4310);
    let mut read = 0;
    for round in 0..400 {
        let (w, h) = (1 + random.below(50), 1 + random.below(50));
        let colour = [ExtendedColorType::L8, ExtendedColorType::Rgb8][round % 2];
        let count = w * h * [1, 3][round % 2];
        let data: Vec<u8> = (0..count)
            .map(|n| (n / 9) as u8 ^ (random.next() as u8 & 7))
            .collect();
        let mut jpeg = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut jpeg, 1 + random.below(100) as u8);
        if round % 3 == 0 {
            encoder.set_icc_profile(icc()).unwrap();
            encoder.set_exif_metadata(exif(3)).unwrap();
        }
        encoder
            .write_image(&data, w as u32, h as u32, colour)
            .unwrap();
        for spoiling in 0..20 {
            let mut bytes = jpeg.clone();
            for _ in 0..spoiling.min(3) {
                let at = random.below(bytes.len());
                match random.below(6) {
                    0 => bytes.truncate(at.max(1)),
                    _ => bytes[at] = random.next() as u8,
                }
            }
            for wanted in WANTED {
                let told = picture_told(c::JPEG, Some(&bytes), NO_READER, PLENTY, wanted);
                let open = |_| JpegDecoder::new(Cursor::new(&bytes)).map(|jpeg| (jpeg, false));
                let whole = picture_expected(open, PLENTY, wanted);
                assert_eq!(told, whole, "{round} {spoiling} {wanted:?}");
                read += usize::from(sound(&told));
            }
        }
    }
    assert!(read > 2000, "{read}");
}

#[test]
fn no_file_is_no_fault() {
    // SAFETY: NULL is no handle, an empty file has no bytes to point to, and values to fill.
    unsafe {
        c::drc_png_free(std::ptr::null_mut());
        c::drc_picture_free(std::ptr::null_mut());
        let (mut held, mut error) = (std::ptr::null_mut(), c::DrcBytes::default());
        let (none, file) = (std::ptr::null(), std::ptr::null());
        let answer = c::drc_png_open(file, 0, none, 1 << 20, &mut held, &mut error);
        assert_eq!((answer, held.is_null()), (c::REFUSED, true));
        c::drc_bytes_free(&mut error);
        let limits = c::DrcPictureLimits::NONE;
        for format in [c::PNG, c::JPEG, c::UNKNOWN] {
            let held = c::drc_picture_new(file, 0, none);
            let answer = c::drc_picture_open(held, format, &limits, std::ptr::null_mut());
            assert_eq!(answer, c::REFUSED);
            // A file that was refused is not opened again, nor one that is closed decoded.
            let again = c::drc_picture_open(held, format, &limits, std::ptr::null_mut());
            assert_eq!(again, c::PANICKED);
            let decoded = c::drc_picture_decode(held, u64::MAX, std::ptr::null_mut());
            assert_eq!(decoded, c::PANICKED);
            c::drc_picture_free(held);
        }
    }
}
