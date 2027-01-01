//! What opens as gray and what its samples become (`blood/gray_io.blood`, `blood/gray16_import.blood`), against the Rust they
//! replaced (`common/gray_io_oracle.rs`, `common/gray16_import_oracle.rs`).

use std::io::{self, Cursor, Read};

use doctored_core::blood::probe_codecs as live;
use doctored_core::blood::probe_files::iccp_profile;
use doctored_core::blood::probe_icc;
use doctored_core::gray16_import::GrayInterpretation;
use doctored_core::icc_transform::Curve;
use doctored_core::job_control::DrJobControl;

use crate::codec_inputs;
use crate::gray16_import_oracle as import;
use crate::gray_fixture::chunk;
use crate::gray_io_oracle as oracle;
use crate::icc_inputs;
use crate::job_oracle::JobContext;
use crate::kernel_parity::same_run;
use crate::pixel_orientation_oracle as orientation;
use crate::random_bits::Random;
use crate::tiff_inputs;

const LIMIT: u64 = 1 << 31;

/// Curves of every kind a Gray profile holds, and the plain one.
fn curves(random: &mut Random, count: usize) -> Vec<Curve> {
    let mut out = vec![
        Curve::Identity,
        Curve::Gamma(2.2),
        Curve::Gamma(1.0),
        Curve::Gamma(0.45),
    ];
    while out.len() < count {
        out.extend(probe_icc::curve(&icc_inputs::curve(random)));
    }
    out
}

#[test]
fn gray_codes_become_the_same_pixels() {
    let mut random = Random(4540);
    let all: Vec<u16> = (0..=u16::MAX).collect();
    let mut differ = 0;
    let encoder = live::srgb_encoder();
    let interpretations = curves(&mut random, 60)
        .into_iter()
        .map(GrayInterpretation::GrayProfile);
    for (round, means) in interpretations
        .chain([GrayInterpretation::SrgbCodes])
        .enumerate()
    {
        for channels in [1, 2] {
            let live =
                |control: &DrJobControl| live::gray_to_rgba16(&all, channels, &means, control);
            let want =
                |job: JobContext| import::gray_to_rgba16(&all, channels, &means, &encoder, job);
            let made = same_run(&mut random, &format!("{round} {means:?}"), live, want).unwrap();
            differ += usize::from(made[1000][0] != 1000 * u16::from(channels));
        }
        if let GrayInterpretation::GrayProfile(curve) = &means {
            for i in 0..3000 {
                let x = match i % 3 {
                    0 => f64::from(random.next() as u16) / 65535.0,
                    1 => f64::from(random.unit()),
                    _ => f64::from_bits(random.next()),
                };
                let (got, want) = (
                    live::encoded_gray(curve, &encoder, x),
                    import::encoded_gray(curve, &encoder, x),
                );
                assert_eq!(got.to_bits(), want.to_bits(), "{curve:?} at {x}");
            }
        }
    }
    assert!(differ > 80, "{differ}");
    // Samples that are no whole pixels, and channels no gray image has.
    for channels in 0..=5 {
        for count in 0..7 {
            let means = GrayInterpretation::SrgbCodes;
            let live = |control: &DrJobControl| {
                live::gray_to_rgba16(&all[..count], channels, &means, control)
            };
            same_run(
                &mut random,
                &format!("{count} at {channels}"),
                live,
                |job| import::gray_to_rgba16(&all[..count], channels, &means, &encoder, job),
            );
        }
    }
}

/// Reads one byte at a time, or refuses past `good`.
struct Slow<'a> {
    bytes: Cursor<&'a [u8]>,
    good: usize,
}

impl Read for Slow<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.good == 0 {
            return Err(io::Error::other("gone"));
        }
        self.good -= 1;
        let most = out.len().min(3);
        self.bytes.read(&mut out[..most])
    }
}

/// A gray file both ways: what it is, and its head, its profile and its samples. Answers what it is.
fn same(random: &mut Random, bytes: &[u8]) -> Option<i32> {
    let case = || bytes.escape_ascii().to_string();
    let source = live::gray_source(bytes);
    assert_eq!(
        source,
        oracle::gray_source(bytes).map(|s| s as i32),
        "{}",
        case()
    );
    let head = doctored_core::blood::probe_files::png_head(bytes);
    assert_eq!(head, oracle::png_head(bytes), "{}", case());
    let want = oracle::png_head_from(&mut Cursor::new(bytes));
    assert_eq!(live::png_head_from(Cursor::new(bytes)), want, "{}", case());
    let slow = Slow {
        bytes: Cursor::new(bytes),
        good: random.below(60),
    };
    let again = Slow {
        bytes: Cursor::new(bytes),
        ..slow
    };
    let (mut slow, got) = (slow, live::png_head_from(again));
    assert_eq!(got, oracle::png_head_from(&mut slow), "{}", case());
    assert_eq!(
        live::jpeg_frame(bytes),
        oracle::jpeg_frame(bytes),
        "{}",
        case()
    );
    let icc = live::gray_tiff_icc(bytes);
    assert_eq!(icc, oracle::tiff_icc(Cursor::new(bytes)), "{}", case());

    let kind = source?;
    let theirs = match kind {
        1 => oracle::GraySource::Png,
        2 => oracle::GraySource::Tiff,
        _ => oracle::GraySource::Jpeg,
    };
    let live = |control: &DrJobControl| live::gray_samples(bytes, kind, LIMIT, control);
    let want = |job: JobContext| {
        let made = oracle::decode_samples(bytes, theirs, "a file", LIMIT, 0, job)?;
        Ok((made.samples, made.channels, made.stored, made.depth as u16))
    };
    let (samples, channels, stored, _) = same_run(random, &case(), live, want)?;
    let size = [stored.0 as usize, stored.1 as usize];
    if samples.len() == size[0] * size[1] * channels {
        let turn = random.below(10) as u8;
        let decoded = oracle::GraySamples {
            samples,
            channels,
            stored,
            depth: oracle::GrayDepth::Eight,
        };
        let (upright, want) = oracle::upright(&decoded, turn);
        assert_eq!(
            (upright.0 as usize, upright.1 as usize),
            orientation::dimensions(size[0], size[1], turn)
        );
        let rows = (0..upright.1 as usize).flat_map(|y| {
            live::gray_row(
                &decoded.samples,
                channels,
                size,
                turn,
                y,
                upright.0 as usize,
            )
        });
        assert!(rows.eq(want), "{}", case());
    }
    source
}

#[test]
fn gray_files_are_told_and_read_the_same() {
    let mut random = Random(4541);
    let mut found = [0; 4];
    for round in 0..9000 {
        let size = (1 + random.below(7) as u32, 1 + random.below(7) as u32);
        let depth = [8, 16][random.below(2)];
        let whole = match round % 3 {
            0 => codec_inputs::png(&mut random, size, depth, true),
            1 => codec_inputs::tiff(&mut random, size, depth.into(), true),
            _ => codec_inputs::jpeg(&mut random, size),
        };
        found[same(&mut random, &whole).unwrap_or(0) as usize] += 1;
        for _ in 0..5 {
            let mut bytes = whole.clone();
            tiff_inputs::spoil(&mut random, &mut bytes);
            found[same(&mut random, &bytes).unwrap_or(0) as usize] += 1;
        }
        if round % 300 < 3 {
            for end in 0..whole.len() {
                found[same(&mut random, &whole[..end]).unwrap_or(0) as usize] += 1;
            }
        }
    }
    assert!(found.iter().all(|&n| n > 3000), "{found:?}");
}

#[test]
fn a_larger_gray_file_polls_the_same() {
    let mut random = Random(4542);
    let mut read = 0;
    for round in 0..80 {
        let size = [(97, 131), (4096, 3), (4095, 2), (1, 8193)][random.below(4)];
        let depth = [8, 16][random.below(2)];
        let whole = match round % 4 {
            0 => codec_inputs::png(&mut random, size, depth, true),
            _ => codec_inputs::tiff(&mut random, size, depth.into(), true),
        };
        read += usize::from(same(&mut random, &whole).is_some());
    }
    assert!(read > 40, "{read}");
}

/// The frames of a JPEG's segments in any order, with the marker bytes a walk looks at.
#[test]
fn a_jpegs_frame_is_found_the_same() {
    let mut random = Random(4543);
    let mut found = 0;
    for _ in 0..300_000 {
        let mut bytes = vec![0xFF, 0xD8];
        for _ in 0..random.below(5) {
            bytes.extend(std::iter::repeat_n(0xFF, 1 + random.below(20) / 17));
            let marker = [
                0xE0,
                0xE1,
                0xFE,
                0xDB,
                0xC4,
                0xC8,
                0xCC,
                0x01,
                0xD0,
                0xD7,
                0xC0,
                0xC2,
                0xCF,
                0xD9,
                0xDA,
                random.next() as u8,
            ][random.below(16)];
            bytes.push(marker);
            if matches!(marker, 0x01 | 0xD0..=0xD7) {
                continue;
            }
            let body = random.below(9);
            let stated = if random.below(12) == 0 {
                random.below(4)
            } else {
                body + 2
            };
            bytes.extend((stated as u16).to_be_bytes());
            bytes.extend((0..body).map(|_| random.next() as u8));
        }
        bytes.truncate(bytes.len() - [0, 0, 1, 3][random.below(4)].min(bytes.len()));
        let got = live::jpeg_frame(&bytes);
        assert_eq!(got, oracle::jpeg_frame(&bytes), "{bytes:?}");
        found += usize::from(got.is_some());
    }
    assert!(found > 30_000, "{found}");
}

#[test]
fn a_heads_cap_and_a_profiles_name_are_the_same_from_both_sides() {
    const CAP: usize = 32 << 20;
    // 8 of the signature, and 12 around the chunk's data.
    for length in [CAP - 21, CAP - 20, CAP - 19] {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend(chunk(b"tEXt", &vec![b'a'; length]));
        bytes.extend(chunk(b"IDAT", &[1]));
        let got = live::png_head_from(Cursor::new(&bytes));
        assert_eq!(got.is_some(), length <= CAP - 20, "{length}");
        assert!(got == oracle::png_head_from(&mut Cursor::new(&bytes)));
    }
    let mut random = Random(4544);
    let stream = miniz_oxide::deflate::compress_to_vec_zlib(b"a profile", 6);
    for name in 0..100 {
        for method in [0, 1] {
            let mut data = vec![b'n'; name];
            data.extend([0, method]);
            data.extend(&stream);
            let want = oracle::iccp_profile(&data);
            assert_eq!(want.is_some(), (1..80).contains(&name) && method == 0);
            assert_eq!(iccp_profile(&data), want, "{name}");
            for end in 0..name + 4 {
                assert_eq!(
                    iccp_profile(&data[..end]),
                    oracle::iccp_profile(&data[..end])
                );
            }
        }
    }
    for _ in 0..100_000 {
        let size = (random.below(20_000) as u32, random.below(12_000) as u32);
        let encoded = random.next() >> (20 + random.below(44));
        let want = oracle::open_scratch(size.0, size.1, encoded);
        assert_eq!(live::gray_scratch(size, encoded), want);
    }
}

/// A tag that is no 16-bit number makes a gray TIFF none, where it did.
#[test]
fn a_gray_tiff_s_odd_tags_are_judged_the_same() {
    let mut random = Random(4442);
    let mut found = [0; 2];
    for form in tiff_inputs::FORMS {
        let fields = vec![
            form.longs(256, &[2]),
            form.longs(257, &[1]),
            form.shorts(258, &[8]),
            form.shorts(259, &[1]),
            form.shorts(262, &[1]),
            form.longs(273, &[16]),
            form.shorts(277, &[1]),
            form.longs(279, &[32]),
            form.shorts(339, &[1]),
        ];
        tiff_inputs::awkward(
            form,
            &fields,
            &[
                258, 259, 262, 277, 278, 284, 317, 322, 323, 324, 325, 338, 339,
            ],
            |fields| {
                let gray = same(&mut random, &form.file(&[7; 32], &[fields]));
                found[usize::from(gray.is_some())] += 1;
            },
        );
    }
    assert!(found.iter().all(|n| *n > 20), "{found:?}");
}

/// A reader that fails or panics at its `at`th call.
struct Halting {
    file: Cursor<Vec<u8>>,
    left: usize,
    panics: bool,
}

impl Halting {
    fn called(&mut self) -> io::Result<()> {
        self.left = self.left.saturating_sub(1);
        match (self.left, self.panics) {
            (0, true) => panic!("a reader's panic"),
            (0, false) => Err(io::Error::other("the disk is gone")),
            _ => Ok(()),
        }
    }
}

impl Read for Halting {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.called()?;
        self.file.read(into)
    }
}

impl io::Seek for Halting {
    fn seek(&mut self, to: io::SeekFrom) -> io::Result<u64> {
        self.called()?;
        self.file.seek(to)
    }
}

/// The header is walked in Blood, which asks the decoder, which asks the reader: its panic comes out whole.
#[test]
fn a_gray_tiff_s_reader_may_fail_or_panic_inside_the_walk() {
    let form = tiff_inputs::FORMS[1];
    let fields = vec![
        form.longs(256, &[2]),
        form.longs(257, &[1]),
        form.shorts(258, &[8]),
        form.shorts(259, &[1]),
        form.shorts(262, &[1]),
        form.longs(273, &[16]),
        form.shorts(277, &[1]),
        form.longs(279, &[2]),
        form.shorts(339, &[1; 5]),
    ];
    let bytes = form.file(&[7; 2], &[fields]);
    let told = |panics, left, live: bool| {
        let file = Cursor::new(bytes.clone());
        let reader = Halting { file, left, panics };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if live {
                live::gray_tiff_icc_from(reader)
            } else {
                oracle::tiff_icc(reader)
            }
        }))
        .map_err(|panic| panic.downcast_ref::<&str>().map(|why| why.to_string()))
    };
    let whole = told(false, usize::MAX, true);
    assert_eq!(whole, Ok(Some(None)));
    let mut ends = [0; 2];
    for left in 1..400 {
        for panics in [false, true] {
            let got = told(panics, left, true);
            assert_eq!(got, told(panics, left, false), "{left} {panics}");
            ends[usize::from(panics)] += usize::from(got != whole);
        }
    }
    // As many calls end a read as the whole takes, and some of them are the walk's own.
    assert!(
        ends[0] == ends[1] && (30..399).contains(&ends[0]),
        "{ends:?}"
    );
}
