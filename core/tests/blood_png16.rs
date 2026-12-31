//! The 16-bit PNG framing of `blood/precision_png.blood` and `blood/precision_png_rows.blood` against the Rust it replaced
//! (`common/precision_png_oracle.rs`): headers, chunk walks, sizes, and native payloads written and read whole.

use std::ops::Range;

use doctored_core::blood::probe_codecs::{self as live, Puts};
use doctored_core::icc::IccProfile;
use doctored_core::precision_image::PrecisionImage;

use crate::gray_fixture::chunk;
use crate::job_oracle::{controlled, same_job, Job, JobContext};
use crate::kernel_parity::same_run;
use crate::precision_png_oracle as oracle;
use crate::random_bits::Random;

const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

pub fn pixels(random: &mut Random, count: usize) -> Vec<[u16; 4]> {
    let kind = random.below(3);
    let pixel = |random: &mut Random| match kind {
        0 => [0x0102, 0xFF00, 0x00FF, 0xFFFF],
        1 => {
            std::array::from_fn(|_| [0, 1, 255, 256, 257, 0x7FFF, 0x8000, 0xFFFF][random.below(8)])
        }
        _ => std::array::from_fn(|_| random.next() as u16),
    };
    (0..count).map(|_| pixel(random)).collect()
}

fn ihdr(width: u32, height: u32, rest: [u8; 5]) -> Vec<u8> {
    let data = [&width.to_be_bytes()[..], &height.to_be_bytes(), &rest].concat();
    chunk(b"IHDR", &data)
}

fn same_header(bytes: &[u8]) -> [bool; 2] {
    [false, true].map(|native| {
        let got = live::png_header(bytes, native);
        assert_eq!(got, oracle::png_header(bytes, native), "{bytes:?} {native}");
        got.is_ok()
    })
}

#[test]
fn headers_are_read_the_same() {
    let whole = [&SIGNATURE[..], &ihdr(7, 9, [16, 6, 0, 0, 0]), &[1; 9]].concat();
    for end in 0..=whole.len() {
        assert_eq!(same_header(&whole[..end]), [end >= 33; 2]);
    }
    // Every value of every byte, with the CRC it had and with its own.
    for at in 0..33 {
        for value in 0..=255 {
            let mut bytes = whole.clone();
            bytes[at] = value;
            same_header(&bytes);
            let crc = crc32fast::hash(&bytes[12..29]).to_be_bytes();
            bytes[29..33].copy_from_slice(&crc);
            same_header(&bytes);
        }
    }
    let mut random = Random(4501);
    let mut read = [0; 2];
    for _ in 0..200_000 {
        let mut side = || match random.below(4) {
            0 => [0, 1, 10_000, 10_001, 100_000_000, 100_000_001, u32::MAX][random.below(7)],
            1 => random.next() as u32,
            _ => 1 + random.below(20_000) as u32,
        };
        let (width, height) = (side(), side());
        let rest = [
            [16, 16, 16, 16, 16, 16, 8, 1][random.below(8)],
            [0, 2, 4, 6, 6, 6, 3, 1][random.below(8)],
            [0, 0, 0, 0, 0, 0, 0, 1][random.below(8)],
            [0, 0, 0, 0, 0, 0, 0, 1][random.below(8)],
            [0, 0, 0, 0, 1, 1, 2, 255][random.below(8)],
        ];
        let made = same_header(&[&SIGNATURE[..], &ihdr(width, height, rest)].concat());
        for (count, ok) in read.iter_mut().zip(made) {
            *count += usize::from(ok);
        }
    }
    assert!(read[0] > 10_000 && read[1] > 4000, "{read:?}");
}

/// A PNG's chunks, those a profile's contract looks for among them.
pub fn head(random: &mut Random) -> Vec<u8> {
    let mut out = [&SIGNATURE[..], &ihdr(3, 2, [16, 2, 0, 0, 0])].concat();
    for _ in 0..random.below(6) {
        let short: Vec<u8> = (0..random.below(6)).map(|_| random.next() as u8).collect();
        let rec709 = [31270u32, 32900, 64000, 33000, 30000, 60000, 15000, 6000];
        out.extend(match random.below(18) {
            0..=2 => chunk(
                b"gAMA",
                &[45_455u32, 0, 100_000, 5][random.below(4)].to_be_bytes(),
            ),
            3 | 4 => chunk(b"cHRM", &rec709.map(u32::to_be_bytes).concat()),
            5 => chunk(b"gAMA", &short),
            6 => chunk(b"cHRM", &short),
            7 | 8 => chunk(b"sRGB", &[0]),
            9..=11 => chunk(b"iCCP", &short),
            12 => chunk([b"cICP", b"mDCV", b"cLLI"][random.below(3)], &short),
            13 => chunk(b"IDAT", &short),
            14 => chunk(b"IEND", &[]),
            _ => chunk(b"tEXt", &short),
        });
    }
    out.extend(chunk(b"IDAT", &[1, 2, 3]));
    out.extend(chunk(b"IEND", &[]));
    out
}

#[test]
fn the_chunks_beside_a_profile_are_judged_the_same() {
    let mut random = Random(4502);
    let mut said = std::collections::BTreeMap::<String, usize>::new();
    let mut same = |bytes: &[u8]| {
        for form in 0..4 {
            let (has_icc, gray) = (form & 1 != 0, form & 2 != 0);
            let got = live::png_contract(bytes, has_icc, gray);
            let want = oracle::png_profile_contract(bytes, has_icc, gray);
            assert_eq!(got, want, "{:?} {form}", bytes.escape_ascii().to_string());
            *said.entry(got.err().unwrap_or_default()).or_default() += 1;
        }
    };
    for round in 0..60_000 {
        let whole = head(&mut random);
        same(&whole);
        for _ in 0..3 {
            let mut bytes = whole.clone();
            for _ in 0..1 + random.below(3) {
                let at = random.below(bytes.len());
                bytes[at] = [0, 1, 255, random.next() as u8][random.below(4)];
            }
            same(&bytes);
        }
        if round % 200 == 0 {
            for end in 0..whole.len() {
                same(&whole[..end]);
            }
        }
    }
    for part in [
        "",
        "truncated",
        "HDR/CICP",
        "could not be decoded",
        "gAMA chunk is 0",
        "cHRM chunk is",
    ] {
        let heard: usize = said
            .iter()
            .filter(|(why, _)| why.contains(part))
            .map(|(_, n)| n)
            .sum();
        assert!(heard > 500, "{part}: {heard}");
    }
    assert!(said[""] > 50_000);
}

fn sizes_of(dimensions: (u32, u32)) -> Result<[u64; 4], String> {
    Ok([
        oracle::native_png_encoded_bound(dimensions)?,
        oracle::native_png_decode_scratch(dimensions)?,
        oracle::native_png_band_scratch(dimensions)?,
        oracle::native_png_encode_scratch(dimensions)?,
    ])
}

#[test]
fn a_payloads_sizes_are_the_same_up_to_the_pixel_limit() {
    let mut random = Random(4503);
    let mut dimensions = vec![
        (0, 0),
        (0, 5),
        (5, 0),
        (1, 1),
        (1, 100_000_000),
        (100_000_000, 1),
        (100_000_001, 1),
        (10_000, 10_000),
        (10_000, 10_001),
        (u32::MAX, u32::MAX),
    ];
    for _ in 0..200_000 {
        let bits = random.below(27);
        let width = 1 + random.below(1 << bits) as u32;
        let most = 100_000_000 / width as usize + 2;
        dimensions.push((width, random.below(most) as u32));
    }
    let mut refused = 0;
    for size in dimensions {
        let got = live::png_sizes(size);
        assert_eq!(got, sizes_of(size), "{size:?}");
        let count = live::pixel_count(size.0, size.1);
        assert_eq!(count, oracle::pixel_count(size.0, size.1), "{size:?}");
        refused += usize::from(got.is_err());
    }
    assert!(refused > 5, "{refused}");
}

#[test]
fn a_native_payload_is_written_the_same() {
    let mut random = Random(4504);
    let widths = [1, 2, 3, 5, 31, 255, 256, 257, 511, 513, 700];
    let mut windows = 0;
    for round in 0..160 {
        // Up to about 2 MB, so the window commits many times.
        let width = widths[random.below(widths.len())];
        let height = 1 + random.below(if round % 4 == 0 { 400 } else { 12 }) as u32;
        let size = (width, height);
        let samples = pixels(&mut random, (width * height) as usize);
        let image =
            PrecisionImage::from_rgba16(width, height, samples.clone(), IccProfile::srgb(), None);
        let image = image.unwrap();
        let start = Puts {
            bytes: vec![5; random.below(40)],
            ..Puts::default()
        };
        let need = start.bytes.len() as u64 + 8 + oracle::native_png_encoded_bound(size).unwrap();
        for bound in [u64::MAX, need, need - 1, 0] {
            let live = |control: &_| {
                let mut out = start.clone();
                let made = live::put_native_png(&mut out, &image, bound, control);
                Ok((made, out))
            };
            let want = |job: JobContext| {
                let mut out = start.clone();
                let made = oracle::put_native_png(&mut out, &samples, size, bound, job);
                Ok((made, out))
            };
            let (made, out) =
                same_run(&mut random, &format!("{size:?} {bound}"), live, want).unwrap();
            assert_eq!(made.is_ok(), bound >= need);
            if made.is_err() {
                assert_eq!(out, start);
                continue;
            }
            assert_eq!(out.bytes.len() as u64, need);
            windows += usize::from(out.lengths.len() > 12);
            if bound == need {
                // Every put that may fail, and no room.
                let sinks = (0..=out.lengths.len()).map(|good| (Some(good), false));
                for (good, full) in sinks.chain([(None, true)]) {
                    let sink = Puts {
                        good,
                        full,
                        ..start.clone()
                    };
                    let (mut got, mut wanted) = (sink.clone(), sink);
                    let (made, control) = controlled(0, |control| {
                        live::put_native_png(&mut got, &image, bound, control)
                    });
                    let job = Job::default();
                    let context = JobContext::new(&job);
                    let want = oracle::put_native_png(&mut wanted, &samples, size, bound, context);
                    assert_eq!(made, want, "{size:?} {good:?}");
                    same_job(&control, &job, "a failing sink");
                    assert!(got == wanted, "{size:?} {good:?}");
                }
                let back = live::native_png_pixels(
                    &out.bytes[start.bytes.len() + 8..],
                    size,
                    &Default::default(),
                );
                assert!(back.unwrap() == samples);
            }
        }
    }
    assert!(windows > 20, "{windows}");
}

#[test]
fn the_window_keeps_and_seeks_the_same() {
    let mut random = Random(4505);
    let edges = [0, 1, 131_080, 196_607, 196_608, 196_609, 262_144];
    for _ in 0..200_000 {
        let held = if random.below(2) == 0 {
            edges[random.below(edges.len())]
        } else {
            random.below(300_000)
        };
        for at_end in [false, true] {
            let want = if at_end && held >= 192 * 1024 {
                held - 2 * 65_540
            } else {
                0
            };
            assert_eq!(live::idat_final(held, at_end), want);
        }
        let mut place = || match random.below(4) {
            0 => u64::MAX - random.below(3) as u64,
            1 => random.below(3) as u64,
            _ => random.below(1_000_000) as u64,
        };
        let (a, b, start) = (place(), place(), place());
        let within: Range<u64> = a.min(b)..a.max(b);
        let by = match random.below(5) {
            0 => [i64::MIN, i64::MAX, 0, -1, 1][random.below(5)],
            1 => within.start.wrapping_sub(start) as i64,
            2 => within.end.wrapping_sub(start) as i64,
            _ => random.below(2_000_000) as i64 - 1_000_000,
        };
        let want = start
            .checked_add_signed(by)
            .filter(|at| (within.start..=within.end).contains(at));
        let got = live::idat_place(within.start, within.end, start, by);
        assert_eq!(got, want, "{within:?} {start} {by}");
    }
}

/// A PNG of `pixels` by `image`'s encoder: filtered and deflated.
fn deflated(pixels: &[[u16; 4]], (width, height): (u32, u32)) -> Vec<u8> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    let bytes: Vec<u8> = pixels
        .iter()
        .flatten()
        .flat_map(|v| v.to_ne_bytes())
        .collect();
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(&bytes, width, height, image::ExtendedColorType::Rgba16)
        .unwrap();
    out
}

#[test]
fn a_native_payload_is_read_the_same() {
    let mut random = Random(4506);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("plane");
    let mut read = 0;
    for round in 0..500 {
        let size = (1 + random.below(20) as u32, 1 + random.below(20) as u32);
        let size = match round % 50 {
            0 => (300, 270),
            1 => (4097, 3),
            _ => size,
        };
        let samples = pixels(&mut random, (size.0 * size.1) as usize);
        let mut whole = deflated(&samples, size);
        if random.below(8) == 0 {
            // A chunk that is no pixels, before the data or after it.
            let at = if random.below(2) == 0 {
                33
            } else {
                whole.len() - 12
            };
            whole.splice(at..at, chunk(b"tEXt", b"a\0b"));
        }
        let same = |random: &mut Random, png: &[u8], stated: (u32, u32)| {
            let case = format!("{size:?} as {stated:?}, {} bytes", png.len());
            let live = |control: &_| live::native_png_pixels(png, stated, control);
            // A span shorter than a header is the stream's to refuse.
            if png.len() < 33 {
                assert!(live(&Default::default()).is_err());
                return None;
            }
            same_run(random, &case, live, |job| {
                oracle::decode_native_png(png, stated, job)
            })
        };
        if let Some(back) = same(&mut random, &whole, size) {
            assert!(back == samples);
            read += 1;
            let before = random.below(50);
            std::fs::write(&path, [&vec![7; before][..], &whole].concat()).unwrap();
            let file = live::native_png_file(path.to_str().unwrap(), before, size);
            assert!(file.unwrap() == samples);
        }
        assert!(same(&mut random, &whole, (size.1 + 1, size.0)).is_none());
        for _ in 0..30 {
            let mut bytes = whole.clone();
            for _ in 0..1 + random.below(2) {
                let at = random.below(bytes.len());
                bytes[at] = [0, 1, 255, random.next() as u8][random.below(4)];
            }
            same(&mut random, &bytes, size);
        }
        if round % 25 == 2 {
            for end in 0..whole.len() {
                same(&mut random, &whole[..end], size);
            }
        }
    }
    assert!(read > 350, "{read}");
}

#[test]
fn a_planes_tiles_poll_as_the_oracle_says() {
    for size in [(1, 1), (300, 255), (300, 256), (300, 257), (3, 1025)] {
        let (made, control) = controlled(0, |control| live::tiled(size, control));
        made.unwrap();
        assert_eq!(control.checkpoints(), u64::from(size.1.div_ceil(256)));
    }
}

#[test]
fn an_orientation_is_the_same_permutation() {
    use crate::pixel_orientation_oracle as theirs;
    for turn in 0..=255u8 {
        for (w, h) in [(1, 1), (1, 7), (6, 1), (4, 3), (5, 9)] {
            let upright = theirs::dimensions(w, h, turn);
            for y in 0..upright.1 {
                for x in 0..upright.0 {
                    let want = (upright, theirs::source(x, y, w, h, turn));
                    assert_eq!(live::orientation((x, y), (w, h), turn), want);
                }
            }
        }
    }
}
