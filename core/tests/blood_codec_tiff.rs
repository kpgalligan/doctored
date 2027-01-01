//! TIFF reading behind the codec crate: every call and the core's safe form of each against the `tiff` crate called directly, as the core
//! called it before batch 4b-4. Every number, sample and sentence, and what comes first; a reader that gives little at a time, fails or panics.

use std::io::{Cursor, Error, ErrorKind, Read, Seek, SeekFrom};
use std::panic::{catch_unwind, AssertUnwindSafe};

use doctored_codecs as c;
use doctored_core::blood::probe_codecs::{tiff_told, TiffAsked};
use tiff::decoder::{ChunkType, Decoder, DecodingResult, Limits};
use tiff::tags::Tag;
use tiff::ColorType;

use crate::random_bits::Random;
use crate::tiff_forms;
use crate::tiff_inputs::spoil;

fn hash(bytes: &[u8]) -> String {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in bytes {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}/{}", bytes.len())
}

/// A panic of the library's, or of the reader's, as a line.
fn caught(run: impl FnOnce() -> String) -> String {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| "panicked".into())
}

fn said<T: std::fmt::Debug>(answer: Result<T, impl std::fmt::Display>) -> String {
    match answer {
        Ok(value) => format!("{value:?}"),
        Err(why) => format!("refused: {why}"),
    }
}

/// The library's samples as the core keeps them.
fn kept(samples: DecodingResult) -> String {
    let mut samples = samples;
    let kind = match samples {
        DecodingResult::U8(_) => "u8",
        DecodingResult::U16(_) => "u16",
        DecodingResult::F16(_) => "f16",
        DecodingResult::F32(_) => "f32",
        _ => return "other".into(),
    };
    format!("{kind} {}", hash(samples.as_buffer(0).as_bytes()))
}

const TAGS: [u16; 12] = [
    256, 258, 273, 282, 305, 324, 325, 338, 339, 34675, 50000, 320,
];

/// What the library says to what [`tiff_told`] asks, in its order.
fn expected<R: Read + Seek>(reader: R, asked: &TiffAsked) -> Vec<String> {
    let mut out = Vec::new();
    let opened = catch_unwind(AssertUnwindSafe(|| Decoder::new(reader)));
    let mut tiff = match opened {
        Ok(Ok(tiff)) => tiff,
        Ok(Err(why)) => return vec![format!("refused: {why}")],
        Err(_) => return vec!["panicked".into()],
    };
    let mut say = |tiff: &mut Decoder<R>, ask: &dyn Fn(&mut Decoder<R>) -> String| {
        out.push(caught(|| ask(tiff)));
    };
    say(&mut tiff, &|t| said(t.dimensions()));
    say(&mut tiff, &|t| {
        said(t.colortype().map(|c| (c.bit_depth(), c.num_samples())))
    });
    if let Some([decoding, intermediate, value]) = asked.limits {
        let mut limits = Limits::default();
        limits.decoding_buffer_size = decoding;
        limits.intermediate_buffer_size = intermediate;
        limits.ifd_value_size = value;
        tiff = tiff.with_limits(limits);
    }
    for tag in asked.tags {
        let tag = Tag::from_u16_exhaustive(*tag);
        say(&mut tiff, &|t| {
            let entry = t.image_ifd().find_entry(tag);
            format!("{:?}", entry.map(|e| (e.field_type().to_u16(), e.count())))
        });
        say(&mut tiff, &|t| {
            let one = t.find_tag_unsigned::<u16>(tag);
            said(one.map(|v| v.into_iter().map(u64::from).collect::<Vec<_>>()))
        });
        say(&mut tiff, &|t| {
            let all = t.find_tag_unsigned_vec::<u16>(tag);
            said(all.map(|v| v.into_iter().flatten().map(u64::from).collect::<Vec<_>>()))
        });
        say(&mut tiff, &|t| {
            let mut into = [0xA5; 20];
            let read = t.image_ifd().find_tag_bytes(tag, &mut into, 0);
            said(read.map(|n| (n.unwrap_or(0), into)))
        });
        say(&mut tiff, &|t| said(t.get_tag_u8_vec(tag)));
    }
    say(&mut tiff, &|t| {
        let count = match t.get_chunk_type() {
            ChunkType::Strip => t.strip_count(),
            ChunkType::Tile => t.tile_count(),
        };
        said(count)
    });
    for chunk in [0, 1, 7] {
        say(&mut tiff, &|t| said(t.read_chunk(chunk).map(kept)));
    }
    say(&mut tiff, &|t| said(t.read_image().map(kept)));
    say(&mut tiff, &|t| {
        let mut all = DecodingResult::I8(Vec::new());
        let read = t.read_image_to_buffer(&mut all);
        let held = all.as_buffer(0).as_bytes().len();
        said(read.map(|layout| (kept(all), held >= layout.complete_len)))
    });
    out
}

fn same(name: &str, bytes: &[u8], limits: Option<[usize; 3]>) -> Vec<String> {
    let asked = TiffAsked {
        limits,
        tags: &TAGS,
    };
    let told = tiff_told(Some(bytes), None::<Cursor<Vec<u8>>>, &asked);
    assert_eq!(told, expected(Cursor::new(bytes), &asked), "{name}");
    told
}

/// Three limits near what small files need.
fn limits(random: &mut Random) -> Option<[usize; 3]> {
    let near = |random: &mut Random| [0, 1, 100, 4000, 1 << 20, 1 << 24][random.below(6)];
    (random.below(3) != 0).then(|| [near(random), near(random), near(random)])
}

#[test]
fn every_form_is_told_as_the_library_tells_it() {
    let mut random = Random(4401);
    let (mut files, mut decoded) = (0, 0);
    tiff_forms::all(&mut random, 0, 1, |name, bytes| {
        let told = same(name, &bytes, None);
        files += 1;
        decoded += usize::from(!told[told.len() - 1].starts_with("refused"));
    });
    assert_eq!(files, 41 * 8 * 48);
    assert!(decoded > 5000, "{decoded}");
}

#[test]
fn each_limit_is_the_library_s_from_both_sides() {
    let mut random = Random(4402);
    let mut turns = [0; 3];
    tiff_forms::all(&mut random, 1, 23, |name, bytes| {
        let whole = same(name, &bytes, None);
        for which in 0..3 {
            // Where the limit starts to refuse, by halves, then one to each side of it.
            let told = |at: usize| {
                let mut limits = [usize::MAX / 64; 3];
                limits[which] = at;
                same(name, &bytes, Some(limits))
            };
            let full = told(1 << 20);
            let (mut low, mut high) = (0, 1 << 20);
            if told(0) == full {
                continue;
            }
            while high - low > 1 {
                let middle = (low + high) / 2;
                if told(middle) == full {
                    high = middle;
                } else {
                    low = middle;
                }
            }
            turns[which] += 1;
        }
        assert!(!whole.is_empty());
    });
    // The library has a limit for a tag's values and never looks at it.
    assert!(
        turns[0] > 300 && turns[1] > 300 && turns[2] == 0,
        "{turns:?}"
    );
}

#[test]
fn a_cut_or_spoilt_file_is_refused_in_the_same_words_at_the_same_place() {
    let mut random = Random(4403);
    let mut refused = 0;
    tiff_forms::all(&mut random, 5, 61, |name, bytes| {
        for end in 0..bytes.len().min(1500) {
            let end = bytes.len() - end;
            let told = same(&format!("{name} to {end}"), &bytes[..end - 1], None);
            refused += usize::from(told.len() == 1);
        }
    });
    assert!(refused > 3000, "{refused}");
    let mut random = Random(4404);
    let mut chosen = Random(4405);
    for take in 0..2 {
        tiff_forms::all(&mut random, take, 2, |name, bytes| {
            for round in 0..8 {
                let mut spoilt = bytes.clone();
                spoil(&mut chosen, &mut spoilt);
                let limits = limits(&mut chosen);
                same(&format!("{name} {round} {limits:?}"), &spoilt, limits);
            }
        });
    }
}

/// How a reader ends.
#[derive(Clone, Copy, Debug)]
enum End {
    Whole,
    Fails(ErrorKind),
    Panics,
}

/// A reader of at most `most` bytes a call, which ends as `end` says at its `at`th call, and goes on failing. An interrupted one fails once.
struct Halting {
    file: Cursor<Vec<u8>>,
    most: usize,
    calls: usize,
    at: usize,
    end: End,
}

impl Halting {
    fn called(&mut self) -> std::io::Result<()> {
        self.calls += 1;
        match self.end {
            End::Fails(ErrorKind::Interrupted) if self.calls != self.at => Ok(()),
            End::Fails(kind) if self.calls >= self.at => Err(Error::new(kind, "the disk is gone")),
            End::Panics if self.calls == self.at => panic!("a reader's panic"),
            _ => Ok(()),
        }
    }
}

impl Read for Halting {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        self.called()?;
        let most = into.len().min(self.most);
        self.file.read(&mut into[..most])
    }
}

impl Seek for Halting {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.called()?;
        self.file.seek(to)
    }
}

#[test]
fn a_reader_may_give_little_fail_or_panic() {
    let mut random = Random(4406);
    let mut ends = [0; 3];
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let run = catch_unwind(AssertUnwindSafe(|| {
        tiff_forms::all(&mut random, 3, 97, |name, bytes| {
            let asked = TiffAsked {
                limits: None,
                tags: &TAGS[..4],
            };
            let reader = |most, at, end| Halting {
                file: Cursor::new(bytes.clone()),
                most,
                calls: 0,
                at,
                end,
            };
            // How much comes at once can decide what the library makes of a broken stream, so the two read alike.
            for most in [1, 7, usize::MAX] {
                let told = tiff_told(None, Some(reader(most, 0, End::Whole)), &asked);
                assert_eq!(
                    told,
                    expected(reader(most, 0, End::Whole), &asked),
                    "{name}"
                );
            }
            for at in (1..60).chain([100, 200, 400]) {
                for end in [
                    End::Fails(ErrorKind::Other),
                    End::Fails(ErrorKind::UnexpectedEof),
                    End::Fails(ErrorKind::Interrupted),
                ] {
                    let told = tiff_told(None, Some(reader(usize::MAX, at, end)), &asked);
                    let whole = expected(reader(usize::MAX, at, end), &asked);
                    assert_eq!(told, whole, "{name} {at} {end:?}");
                    ends[0] += usize::from(told.iter().any(|t| t == "refused: the disk is gone"));
                }
                // The library is left where its reader panicked, and the crate's handle after that is only freed: the first
                // panic is where both stop.
                let first = |told: Vec<String>| {
                    let panicked = told.iter().position(|t| t == "panicked");
                    told[..panicked.map_or(told.len(), |p| p + 1)].to_vec()
                };
                let told = first(tiff_told(
                    None,
                    Some(reader(usize::MAX, at, End::Panics)),
                    &asked,
                ));
                let whole = first(expected(reader(usize::MAX, at, End::Panics), &asked));
                assert_eq!(told, whole, "{name} {at}");
                ends[1] += usize::from(told[told.len() - 1] == "panicked");
            }
        });
    }));
    std::panic::set_hook(hook);
    if let Err(panic) = run {
        std::panic::resume_unwind(panic);
    }
    assert!(ends[0] > 1000 && ends[1] > 1000, "{ends:?}");
}

/// A handle straight from the C interface.
struct Held(*mut c::DrcTiff);

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: opened below, freed once.
        unsafe { c::drc_tiff_free(self.0) };
    }
}

fn open(bytes: &[u8]) -> Option<Held> {
    let mut held = std::ptr::null_mut();
    // SAFETY: a live slice that outlives the handle, and a value to fill.
    let answer =
        unsafe { c::drc_tiff_open(bytes.as_ptr(), bytes.len(), &mut held, std::ptr::null_mut()) };
    (answer == c::DONE).then_some(Held(held))
}

fn text(mut bytes: c::DrcBytes) -> String {
    let mut out = vec![0; bytes.len];
    // SAFETY: a buffer the crate handed over, given back once.
    unsafe {
        c::drc_bytes_get(&bytes, 0, out.as_mut_ptr(), out.len());
        c::drc_bytes_free(&mut bytes);
    }
    String::from_utf8(out).unwrap()
}

/// A call's refusal in the crate's own words.
fn asked<T>(value: T, call: impl FnOnce(&mut T, &mut c::DrcBytes) -> u32) -> Result<T, String> {
    let (mut value, mut error) = (value, c::DrcBytes::default());
    match call(&mut value, &mut error) {
        c::DONE => Ok(value),
        c::REFUSED => Err(text(error)),
        answer => panic!("status {answer}"),
    }
}

fn kind(colour: ColorType) -> u32 {
    match colour {
        ColorType::Gray(_) => c::GRAY,
        ColorType::RGB(_) => c::RGB,
        ColorType::RGBA(_) => c::RGB_ALPHA,
        ColorType::CMYK(_) => c::CMYK,
        ColorType::CMYKA(_) => c::CMYK_ALPHA,
        ColorType::YCbCr(_) => c::YCBCR,
        ColorType::Multiband { .. } => c::BANDS,
        ColorType::Lab(_) => c::OTHER,
        other => panic!("a colour the forms lack: {other:?}"),
    }
}

#[test]
fn the_calls_only_blood_makes_and_the_next_image() {
    let mut random = Random(4407);
    let (mut many, mut more_than_16) = (0, 0);
    tiff_forms::all(&mut random, 2, 7, |name, bytes| {
        let (held, library) = (open(&bytes), Decoder::new(Cursor::new(&bytes)));
        let (Some(held), Ok(mut library)) = (held, library) else {
            assert!(open(&bytes).is_none() && Decoder::new(Cursor::new(&bytes)).is_err());
            return;
        };
        let t = held.0;
        for _ in 0..3 {
            // SAFETY of every call here: a handle not freed, live slices and values to fill.
            let info = asked(c::DrcTiffInfo::default(), |info, e| unsafe {
                c::drc_tiff_info(t, info, e)
            })
            .unwrap();
            let tiled = library.get_chunk_type() == ChunkType::Tile;
            let found = (info.width, info.height);
            assert_eq!(found, library.dimensions().unwrap(), "{name}");
            let found = (info.tiled != 0, info.more != 0);
            assert_eq!(found, (tiled, library.more_images()), "{name}");
            let blank = (c::DrcTiffColour::default(), c::DrcBytes::default());
            let colour = asked(blank, |(colour, called), e| unsafe {
                c::drc_tiff_colour(t, colour, called, e)
            });
            let colour = colour.map(|(colour, called)| {
                let bits = (colour.bits as u8, colour.samples as u16);
                (colour.kind, bits, text(called))
            });
            let whole = library.colortype().map(|c| {
                let bits = (c.bit_depth(), c.num_samples());
                (kind(c), bits, format!("{c:?}"))
            });
            assert_eq!(colour, whole.map_err(|e| e.to_string()), "{name}");
            for tag in TAGS {
                let number = Tag::from_u16_exhaustive(tag);
                for at in [1, 5, 30] {
                    let mut into = [0xA5; 7];
                    let read = asked(0, |read, e| unsafe {
                        let (data, len) = (into.as_mut_ptr(), into.len());
                        c::drc_tiff_bytes(t, tag, at, data, len, read, e)
                    });
                    let mut whole = [0xA5; 7];
                    let found = library.image_ifd().find_tag_bytes(number, &mut whole, at);
                    let found = found.map(|n| n.unwrap_or(0)).map_err(|e| e.to_string());
                    assert_eq!((read, into), (found, whole), "{name} {tag} {at}");
                }
                let counted = |bits, all| {
                    asked(0, |count, e| unsafe {
                        c::drc_tiff_numbers(t, tag, bits, all, count, e)
                    })
                    .map(|count| {
                        let mut out = vec![7; count as usize];
                        // In two parts, as a walk takes them.
                        let (first, rest) = out.split_at_mut(count as usize / 2);
                        let at = first.len();
                        unsafe {
                            let first = (first.as_mut_ptr(), first.len());
                            assert_eq!(c::drc_tiff_kept(t, 0, first.0, first.1), c::DONE);
                            let rest = (rest.as_mut_ptr(), rest.len());
                            assert_eq!(c::drc_tiff_kept(t, at, rest.0, rest.1), c::DONE);
                        }
                        out
                    })
                };
                macro_rules! library {
                    ($find:ident, $of:ty) => {
                        library
                            .$find::<$of>(number)
                            .map(|v| v.into_iter().collect::<Vec<_>>())
                            .map_err(|e| e.to_string())
                    };
                }
                let wide = |v: Result<Vec<u32>, String>| {
                    v.map(|v| v.into_iter().map(u64::from).collect::<Vec<_>>())
                };
                assert_eq!(
                    counted(32, 0),
                    wide(library!(find_tag_unsigned, u32)),
                    "{name}"
                );
                let all = library!(find_tag_unsigned_vec, u32).map(|v| v.concat());
                assert_eq!(counted(32, 1), wide(all), "{name}");
                assert_eq!(counted(64, 0), library!(find_tag_unsigned, u64), "{name}");
                let all = library!(find_tag_unsigned_vec, u64).map(|v| v.concat());
                more_than_16 +=
                    usize::from(all.as_ref().is_ok_and(|v| v.iter().any(|n| *n > 65535)));
                assert_eq!(counted(64, 1), all, "{name}");
            }
            let next = asked((), |(), e| unsafe { c::drc_tiff_next(t, e) });
            assert_eq!(
                next,
                library.next_image().map_err(|e| e.to_string()),
                "{name}"
            );
            if next.is_err() {
                break;
            }
            many += 1;
        }
    });
    assert!(many > 300 && more_than_16 > 0, "{many} {more_than_16}");
}

#[test]
fn empty_files_and_absent_tags_are_no_fault() {
    assert!(open(&[]).is_none());
    // SAFETY: NULL is no handle, and an empty file has no bytes to point to.
    unsafe {
        c::drc_tiff_free(std::ptr::null_mut());
        let (mut held, mut error) = (std::ptr::null_mut(), c::DrcBytes::default());
        let answer = c::drc_tiff_open(std::ptr::null(), 0, &mut held, &mut error);
        assert_eq!((answer, held.is_null()), (c::REFUSED, true));
        assert_eq!(text(error), "format error: TIFF signature not found");
    }
}
