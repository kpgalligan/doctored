//! OpenEXR and Radiance behind the codec crate, and the halves in Blood: each file's plan, samples and sentences, and each file
//! written, against the Rust that called the libraries itself before batch 4b-6 (`common/exr_float_oracle.rs`,
//! `common/radiance_hdr_oracle.rs`).

use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};

use doctored_core::blood::probe_float as live;
use doctored_core::tiff_float::FloatSampleType::{self, F16, F32};
use doctored_core::{exr_float, radiance_hdr};
use exr::prelude::Compression;

use crate::exr_builder::{self as builder, Part};
use crate::exr_float_oracle as want;
use crate::exr_forms::{self as forms, float, COMPRESSIONS};
use crate::radiance_hdr_oracle as want_hdr;
use crate::random_bits::Random;
use crate::tiff_inputs::spoil;
use crate::writing_sink::{Odd, Sink};

const PRIMARIES: [[f32; 2]; 4] = [[0.64, 0.33], [0.3, 0.6], [0.15, 0.06], [0.3127, 0.329]];

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|v| v.to_bits()).collect()
}

/// A plan with its floats as their bits, which `{:?}` tells apart but for a NaN's.
fn plan_bits(aspect: f32, stated: Option<[[f32; 2]; 4]>) -> (u32, Option<Vec<u32>>) {
    (aspect.to_bits(), stated.map(|c| bits(c.as_flattened())))
}

macro_rules! plan {
    ($p:expr) => {{
        let p = $p;
        let floats = plan_bits(p.pixel_aspect, p.chromaticities);
        let sizes = (p.width, p.height, p.canvas, p.offset, p.scratch_bytes);
        (sizes, p.alpha, p.part, p.parts, p.part_name.clone(), floats)
    }};
}

/// The most a decode of a spoilt file may cost here.
const LIMIT: u64 = 1 << 23;

/// Both answers about one file, which are the same. Where several of a file's blocks are broken, the library tells of the one its
/// threads come to first, so its own answer changes from run to run: then it has to give the live one within a few.
fn same_exr(file: &[u8], case: &str) -> Result<u64, String> {
    assert_eq!(exr_float::is_exr(file), want::is_exr(file), "{case}");
    let got = exr_float::inspect(file, "a file").map(|p| plan!(&p));
    let wanted = want::inspect(file, "a file").map(|p| plan!(&p));
    assert_eq!(got, wanted, "{case}");
    for limit in [LIMIT, got.as_ref().map_or(1, |p| p.0 .4 - 1)] {
        let got = exr_float::decode(file, "a file", limit);
        let got = got.map(|i| (plan!(&i.plan), bits(&i.samples), i.non_finite));
        let again = || {
            let wanted = want::decode(file, "a file", limit);
            wanted.map(|i| (plan!(&i.plan), bits(&i.samples), i.non_finite))
        };
        let same = (0..200).any(|_| again() == got);
        assert!(same, "{case}, within {limit}: {:?}", got.map(|g| g.2));
        if limit == LIMIT {
            got?;
        }
    }
    Ok(got.map_or(0, |p| p.0 .4))
}

fn size(random: &mut Random) -> (usize, usize) {
    let sides = [1, 2, 3, 5, 8, 15, 16, 17, 31, 33, 40];
    (sides[random.below(11)], sides[random.below(11)])
}

#[test]
fn every_form_of_openexr_reads_the_same() {
    let mut random = Random(4601);
    let (mut read, mut colourless) = (0, 0);
    for round in 0..1600 {
        let size = size(&mut random);
        let compression = COMPRESSIONS[round % COMPRESSIONS.len()];
        let file = forms::file(&mut random, size, compression);
        match same_exr(&file, &format!("{round}: {size:?} {compression:?}")) {
            Ok(_) => read += 1,
            Err(why) => colourless += u32::from(why.contains("no part has R, G and B")),
        }
    }
    assert!(
        read > 1100 && colourless > 100,
        "{read} read, {colourless} without"
    );
}

/// Files the library does not write, by hand: bits that no conversion may touch, a part that is deep, channels that are subsampled.
fn by_hand(random: &mut Random) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let floats: Vec<f32> = (0..7 * 4 * 4).map(|_| float(random)).collect();
    let halves: Vec<u16> = (0..7 * 4 * 4).map(|_| random.next() as u16).collect();
    let mut part = Part::new(
        7,
        4,
        builder::float_channels(&["R", "G", "B", "A"], &floats),
    );
    part.chromaticities = Some(PRIMARIES);
    part.data_window = (-3, 9, 7, 4);
    let half = Part::new(7, 4, builder::half_channels(&["A", "R", "G", "B"], &halves));
    let mut deep = part.clone();
    deep.deep = true;
    deep.name = Some("deep");
    let mut out = vec![
        builder::file(&[part.clone()]),
        builder::file(std::slice::from_ref(&half)),
        builder::file(&[half, part.clone()]),
        builder::file(&[deep.clone()]),
        builder::file(&[deep, part]),
    ];
    // Windows at the ends of 32 bits and past each other, which the library passes or refuses.
    let mut windows = Vec::new();
    for data in [i32::MIN, -1_073_000_000, 0, 1_073_000_000, i32::MAX - 9] {
        for display in [i32::MIN, -1_073_000_000, 0, 1_073_000_000, i32::MAX - 9] {
            let mut part = Part::new(
                2,
                2,
                builder::float_channels(&["R", "G", "B"], &floats[..12]),
            );
            part.data_window = (data, 0, 2, 2);
            part.display_window = (display, 0, 2, 2);
            windows.push(builder::file(&[part.clone()]));
            part.data_window = (0, data, 2, 2);
            part.display_window = (0, display, 2, 2);
            windows.push(builder::file(&[part]));
        }
    }
    // Each of the 32-bit sampling rates of the channel list: 2, 0 and -1.
    let list = out[0].windows(7).position(|w| w == b"chlist\0").unwrap() + 11;
    for channel in 0..4 {
        for at in [10, 14] {
            for rate in [2i32, 0, -1] {
                let mut file = out[0].clone();
                file[list + channel * 18 + at..][..4].copy_from_slice(&rate.to_le_bytes());
                out.push(file);
            }
        }
    }
    (out, windows)
}

#[test]
fn openexr_files_made_by_hand_read_the_same() {
    let mut far = 0;
    let mut random = Random(4602);
    for round in 0..40 {
        let (files, windows) = by_hand(&mut random);
        for (k, file) in windows.iter().enumerate() {
            let answer = same_exr(file, &format!("{round}, window {k}"));
            far += usize::from(answer.is_ok());
        }
        for (k, file) in files.iter().enumerate() {
            let answer = same_exr(file, &format!("{round}, {k}"));
            let why = answer.err().unwrap_or_default();
            match k {
                0..=2 => assert_eq!(why, "", "{k}"),
                3 => assert!(why.contains("only deep data"), "{why}"),
                4 => assert!(why.contains("mixes deep parts"), "{why}"),
                _ => assert!(why.contains("decode for a file: "), "{k}: {why}"),
            }
        }
    }
    assert_eq!(far, 40 * 18, "windows that are read");
}

/// Small files for what follows, one of each compression.
fn small(random: &mut Random) -> Vec<Vec<u8>> {
    let of = |(k, compression): (usize, &Compression)| {
        let whole = |file: &Vec<u8>| same_exr(file, "whole").is_ok();
        let mut files = (0..).map(|_| forms::file(random, (3 + k % 3, 5), *compression));
        files.find(whole).unwrap()
    };
    COMPRESSIONS.iter().enumerate().map(of).collect()
}

#[test]
fn a_cut_openexr_file_is_refused_the_same() {
    for (k, file) in small(&mut Random(4603)).iter().enumerate() {
        for cut in 0..file.len() {
            let _ = same_exr(&file[..cut], &format!("{k}, cut at {cut}"));
        }
    }
}

#[test]
fn a_spoilt_openexr_file_is_read_the_same() {
    let mut random = Random(4604);
    let files = small(&mut random);
    let refused = (0..4000).filter(|round| {
        let mut file = files[round % files.len()].clone();
        spoil(&mut random, &mut file);
        same_exr(&file, &format!("round {round}")).is_err()
    });
    let refused = refused.count();
    assert!((1000..3900).contains(&refused), "{refused} refused");
}

/// Every byte of a small file. One of these makes the library decode a block that lies past the picture it is of.
#[test]
fn each_byte_of_an_openexr_file_spoilt_reads_the_same() {
    let mut read = 0;
    for (k, file) in small(&mut Random(99)).iter().enumerate() {
        for at in 0..file.len() {
            let mut file = file.clone();
            file[at] = 255;
            read += u32::from(same_exr(&file, &format!("{k}, at {at}")).is_ok());
        }
    }
    assert!(read > 2000, "{read} read");
}

fn pixels(random: &mut Random, count: usize) -> Vec<f32> {
    (0..count).map(|_| float(random)).collect()
}

/// One OpenEXR file made both ways into like sinks: its answer, its bytes and every call made on the sink.
fn same_written(size: (u32, u32), rgba: &[f32], samples: FloatSampleType, sink: &Sink) -> Sink {
    let case = format!("{size:?} {samples:?} {:?} {:?}", sink.odd, sink.good);
    let (mut a, mut b) = (sink.clone(), sink.clone());
    let text =
        |panic: Box<dyn std::any::Any + Send>| panic.downcast_ref::<&str>().map(|s| s.to_string());
    let made = catch_unwind(AssertUnwindSafe(|| {
        live::exr_into(&mut a, size, rgba, samples, PRIMARIES)
    }));
    let wanted = catch_unwind(AssertUnwindSafe(|| {
        want::encode(size.0, size.1, rgba, samples, PRIMARIES, &mut b)
    }));
    assert_eq!(made.map_err(text), wanted.map_err(text), "{case}");
    assert!(a == b, "{case}: the sinks differ");
    a
}

#[test]
fn openexr_files_are_written_the_same() {
    let mut random = Random(4605);
    for round in 0..260 {
        let (w, h) = size(&mut random);
        let (w, h) = if round % 20 == 0 {
            (w * 23, h * 9)
        } else {
            (w, h)
        };
        let rgba = pixels(&mut random, w * h * 4);
        let size = (w as u32, h as u32);
        for samples in [F32, F16] {
            let short = [0, 0, 1, 7][random.below(4)];
            let made = same_written(
                size,
                &rgba,
                samples,
                &Sink {
                    short,
                    ..Sink::default()
                },
            );
            let whole = exr_float::encode(size.0, size.1, &rgba, samples, PRIMARIES).unwrap();
            assert!(whole == made.bytes, "{size:?}");
            same_exr(&whole, "read back").unwrap();
        }
    }
    // Two sides whose product passes 64 bits are left to the library.
    for (w, h, n) in [
        (0, 1, 0),
        (1, 0, 0),
        (2, 2, 15),
        (2, 2, 17),
        (1 << 31, 1 << 31, 0),
    ] {
        let samples = vec![0.0; n];
        let why = exr_float::encode(w, h, &samples, F32, PRIMARIES).unwrap_err();
        let mut out = Cursor::new(Vec::new());
        let wanted = want::encode(w, h, &samples, F32, PRIMARIES, &mut out);
        assert_eq!(Err(why), wanted);
    }
}

#[test]
fn a_writer_that_fails_ends_an_openexr_file_the_same() {
    let mut random = Random(4606);
    let (w, h) = (9, 40);
    let rgba = pixels(&mut random, w * h * 4);
    let size = (w as u32, h as u32);
    let calls = same_written(size, &rgba, F16, &Sink::default()).calls.len();
    for at in 0..=calls + 1 {
        same_written(size, &rgba, F32, &Sink::failing(at));
        for odd in [Odd::Refuses, Odd::Interrupted, Odd::Full, Odd::Panics] {
            let odd = Some((at, odd));
            let samples = [F16, F32][at % 2];
            same_written(
                size,
                &rgba,
                samples,
                &Sink {
                    odd,
                    ..Sink::default()
                },
            );
        }
    }
}

/// The caller's pixels end the codec's call where they panic: nothing is asked of them or written after it.
#[test]
fn pixels_that_panic_end_the_call() {
    let (w, h) = (6usize, 50usize);
    let size = (w as u32, h as u32);
    let of = |x: usize, y: usize| (y * w + x) as f32;
    let give = |x: usize, y: usize, into: &mut [f32]| {
        for (i, pixel) in into.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *pixel = [of(x + i, y); 4];
        }
    };
    let mut whole = Sink::default();
    live::exr_given(&mut whole, size, give).unwrap();
    for bad in [0, 1, 15, 16, 33, 49] {
        let asked = AtomicUsize::new(0);
        let give = |x: usize, y: usize, into: &mut [f32]| {
            asked.fetch_add(1, Ordering::Relaxed);
            assert!(y != bad, "row {y} is not there");
            give(x, y, into);
        };
        let mut out = Sink::default();
        let call = AssertUnwindSafe(|| live::exr_given(&mut out, size, give));
        let panic = catch_unwind(call).unwrap_err();
        let said = panic.downcast_ref::<String>().unwrap();
        assert_eq!(*said, format!("row {bad} is not there"));
        assert_eq!(asked.into_inner(), bad + 1);
        assert!(out.calls.len() < whole.calls.len(), "row {bad}");
    }
    let file = whole.bytes;
    let mut seen = vec![0; h];
    live::exr_taken(&file, size, |x, y, run| {
        assert_eq!(run.len(), w);
        seen[y] += 1;
        for (i, pixel) in run.iter().enumerate() {
            assert_eq!(*pixel, [of(x + i, y); 4]);
        }
    })
    .unwrap();
    assert_eq!(seen, vec![1; h]);
    for bad in [0, 20, 49] {
        let mut gone = false;
        let store = |_: usize, y: usize, _: &[[f32; 4]]| {
            assert!(!gone, "another run");
            gone = y == bad;
            assert!(y != bad, "no room for row {y}");
        };
        let call = AssertUnwindSafe(|| live::exr_taken(&file, size, store));
        let panic = catch_unwind(call).unwrap_err();
        let said = panic.downcast_ref::<String>().unwrap();
        assert_eq!(*said, format!("no room for row {bad}"));
    }
    // A caller with room for another size is given nothing.
    let why = live::exr_taken(&file, (5, 50), |_, _, _| panic!("a run")).unwrap_err();
    let differs = "OpenEXR decode for a file: sample count differs from the declared dimensions";
    assert_eq!(why, differs);
}

#[test]
fn several_threads_write_and_read_at_once() {
    std::thread::scope(|scope| {
        for thread in 0..4 {
            scope.spawn(move || {
                let mut random = Random(4610 + thread);
                for _ in 0..12 {
                    let (w, h) = (20 + random.below(90), 20 + random.below(90));
                    let rgba = pixels(&mut random, w * h * 4);
                    let sink = Sink {
                        odd: Some((1 + random.below(40), Odd::Panics)),
                        ..Sink::default()
                    };
                    same_written((w as u32, h as u32), &rgba, F16, &sink);
                    let made = same_written((w as u32, h as u32), &rgba, F32, &Sink::default());
                    same_exr(&made.bytes, "from a thread").unwrap();
                }
            });
        }
    });
}

// ------------------------------------------------------------------ Radiance --

fn same_radiance(file: &[u8], case: &str) -> Result<(), String> {
    let plan =
        |p: [u32; 2], e: Option<f32>, c: Option<[f32; 3]>, s: u64, x: Option<[[f32; 2]; 4]>| {
            let c = c.map(|c| bits(&c));
            (
                p,
                e.map(f32::to_bits),
                c,
                s,
                x.map(|x| bits(x.as_flattened())),
            )
        };
    macro_rules! of {
        ($p:expr) => {{
            let p = $p;
            plan(
                [p.width, p.height],
                p.exposure,
                p.color_correction,
                p.scratch_bytes,
                p.primaries,
            )
        }};
    }
    let got = radiance_hdr::inspect(file, "a file").map(|p| of!(p));
    let wanted = want_hdr::inspect(file, "a file").map(|p| of!(p));
    assert_eq!(got, wanted, "{case}");
    let mut answer = Ok(());
    for limit in [got.map_or(1, |p| p.3 - 1), LIMIT] {
        let got = radiance_hdr::decode(file, "a file", limit).map(|(p, s)| (of!(p), bits(&s)));
        let wanted = want_hdr::decode(file, "a file", limit).map(|(p, s)| (of!(p), bits(&s)));
        assert!(
            got == wanted,
            "{case}, within {limit}: {:?} {:?}",
            got.err(),
            wanted.err()
        );
        answer = got.map(drop);
    }
    answer
}

/// A file by hand: its rows flat, in the old runs or in the new ones, and now and then a row that says something else.
fn radiance(random: &mut Random, (w, h): (usize, usize)) -> Vec<u8> {
    let first = ["#?RADIANCE", "#?RGBE"][random.below(2)];
    let mut out = format!("{first}\n").into_bytes();
    let numbers = [
        "1.5",
        "0",
        "-2",
        "1e30",
        "1e-40",
        "x",
        "",
        "2 3 4",
        "0.5 1e9 7",
    ];
    for _ in 0..random.below(4) {
        let key = ["EXPOSURE", "COLORCORR", "PIXASPECT", "SOFTWARE", "GAMMA"][random.below(5)];
        out.extend(format!("{key}={}\n", numbers[random.below(9)]).bytes());
    }
    if random.below(2) == 0 {
        out.extend_from_slice(b"FORMAT=32-bit_rle_rgbe\n");
    }
    let turned = [
        "+Y 4 +X 9",
        "-Y 4 -X 9",
        "+X 9 -Y 4",
        "-Y x +X 9",
        "-Y 4 +X 9 z",
    ];
    let line = match random.below(20) {
        0 => turned[random.below(5)].to_string(),
        _ => format!("-Y {h} +X {w}"),
    };
    out.extend(format!("\n{line}\n").bytes());
    for _ in 0..h {
        match random.below(4) {
            0 => (0..w * 4).for_each(|_| out.push(random.next() as u8)),
            1 => {
                // The old runs: a pixel of three ones repeats the last one, the count's next byte with each that follows.
                let mut left = w;
                while left > 0 {
                    let run = if left == w {
                        0
                    } else {
                        random.below(4).min(left)
                    };
                    if run > 0 {
                        out.extend_from_slice(&[1, 1, 1, run as u8]);
                        left -= run;
                    } else {
                        (0..4).for_each(|_| out.push(2 + random.below(250) as u8));
                        left -= 1;
                    }
                }
            }
            _ => {
                out.extend_from_slice(&[2, 2, (w >> 8) as u8, w as u8]);
                for _ in 0..4 {
                    let mut left = w;
                    while left > 0 {
                        let run = 1 + random.below(left.min(127));
                        if random.below(2) == 0 {
                            out.extend_from_slice(&[128 + run as u8, random.next() as u8]);
                        } else {
                            out.push(run as u8);
                            (0..run).for_each(|_| out.push(random.next() as u8));
                        }
                        left -= run;
                    }
                }
            }
        }
    }
    out
}

#[test]
fn radiance_files_read_the_same() {
    let mut random = Random(4607);
    let (mut read, mut refused) = (0, 0);
    for round in 0..6000 {
        let (w, h) = (1 + random.below(40), 1 + random.below(6));
        let mut file = radiance(&mut random, (w, h));
        if round % 3 == 0 {
            spoil(&mut random, &mut file);
        }
        match same_radiance(&file, &format!("round {round}")) {
            Ok(()) => read += 1,
            Err(_) => refused += 1,
        }
    }
    assert!(
        read > 1500 && refused > 1000,
        "{read} read, {refused} refused"
    );
    for _ in 0..12 {
        let file = radiance(&mut random, (11, 2));
        for cut in 0..file.len() {
            let _ = same_radiance(&file[..cut], &format!("cut at {cut}"));
        }
    }
}

#[test]
fn radiance_files_are_written_the_same() {
    let mut random = Random(4608);
    let same = |size: (u32, u32), rgb: &[f32], sink: &Sink| {
        let (mut a, mut b) = (sink.clone(), sink.clone());
        let made = catch_unwind(AssertUnwindSafe(|| live::radiance_into(&mut a, size, rgb)));
        let pixels: Vec<image::Rgb<f32>> = rgb
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| image::Rgb(*p))
            .collect();
        let wanted = catch_unwind(AssertUnwindSafe(|| {
            let encoder = image::codecs::hdr::HdrEncoder::new(&mut b);
            let made = encoder.encode(&pixels, size.0 as usize, size.1 as usize);
            made.map_err(|e| format!("Radiance HDR encode failed: {e}"))
        }));
        assert_eq!(
            made.map_err(drop),
            wanted.map_err(drop),
            "{size:?} {:?}",
            sink.odd
        );
        assert!(a == b, "{size:?} {:?}: the sinks differ", sink.odd);
        a
    };
    for round in 0..500 {
        let (w, h) = (
            [1, 7, 8, 9, 127, 128, 129, 300][round % 8],
            1 + random.below(5),
        );
        let mut rgb = pixels(&mut random, w * h * 3);
        if random.below(2) == 0 {
            rgb.chunks_mut(21).for_each(|run| run.fill(run[0]));
        }
        let size = (w as u32, h as u32);
        let short = [0, 1, 5][random.below(3)];
        same(
            size,
            &rgb,
            &Sink {
                short,
                ..Sink::default()
            },
        );
        let file = radiance_hdr::encode(size.0, size.1, &rgb, PRIMARIES).unwrap();
        let wanted = want_hdr::encode(size.0, size.1, &rgb, PRIMARIES).unwrap();
        assert!(file == wanted, "{size:?}");
        same_radiance(&file, "read back").unwrap();
    }
    let rgb = pixels(&mut random, 10 * 3 * 3);
    let calls = same((10, 3), &rgb, &Sink::default()).calls.len();
    for at in 0..=calls + 1 {
        same((10, 3), &rgb, &Sink::failing(at));
        for odd in [Odd::Refuses, Odd::Interrupted, Odd::Full, Odd::Panics] {
            let odd = Some((at, odd));
            same(
                (10, 3),
                &rgb,
                &Sink {
                    odd,
                    ..Sink::default()
                },
            );
        }
    }
    // The widest row that is coded, and the first that is not.
    for w in [32_768, 32_769] {
        let rgb = pixels(&mut random, w * 3);
        let file = radiance_hdr::encode(w as u32, 1, &rgb, PRIMARIES).unwrap();
        assert!(file == want_hdr::encode(w as u32, 1, &rgb, PRIMARIES).unwrap());
    }
}

// -------------------------------------------------------------------- halves --

/// The bits themselves, a NaN's payload too: they go into files.
#[test]
fn halves_are_the_half_crates() {
    let halves: Vec<u16> = (0..=u16::MAX).collect();
    let mut floats = vec![0.0; halves.len()];
    live::halves_widened(&halves, &mut floats);
    for (half, float) in halves.iter().zip(&floats) {
        let wanted = half::f16::from_bits(*half).to_f32();
        assert_eq!(float.to_bits(), wanted.to_bits(), "{half:#06x}");
    }
    // Every half and the ties between them with their neighbours, and floats all over; every float there is was compared once.
    let mut random = Random(4609);
    let edges = floats
        .iter()
        .flat_map(|v| (0..3).map(|d| v.to_bits().wrapping_add(d * 0xFFF + (d == 2) as u32)));
    let all = (0..3_000_000).map(|_| random.next() as u32);
    let samples: Vec<f32> = edges.chain(all).map(f32::from_bits).collect();
    let mut made = vec![0; samples.len()];
    live::halves_of(&samples, &mut made);
    for (float, half) in samples.iter().zip(made) {
        let wanted = half::f16::from_f32(*float).to_bits();
        assert_eq!(half, wanted, "{:#010x}", float.to_bits());
    }
}
