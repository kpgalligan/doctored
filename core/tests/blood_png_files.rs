//! The PNG kernels in `blood/` against the Rust they replaced (`common/<module>_oracle.rs`): a bare declaration's numbers,
//! every row filter, the chunk walks, and whole files against `image`'s encoder.

use doctored_core::blood::probe_files as live;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};

use crate::bitmap_codec_oracle as bitmap;
use crate::flat_png_oracle as flat;
use crate::job_oracle::controlled;
use crate::kernel_parity::same_run;
use crate::png_declared_oracle as declared;
use crate::png_rows8_oracle as rows8;
use crate::png_rows8_read_oracle as read8;
use crate::random_bits::Random;

const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// A chunk, its CRC zeros: no walk reads one.
fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let length = (data.len() as u32).to_be_bytes();
    [&length[..], kind, data, &[0; 4]].concat()
}

fn bytes(random: &mut Random, count: usize) -> Vec<u8> {
    (0..count).map(|_| random.next() as u8).collect()
}

/// A declaration's numbers as bits.
type DeclaredBits = (Option<u64>, Option<[u32; 8]>);

/// A bit's difference in an `f64` or an `f32` shows.
fn declared_bits(
    made: Result<Option<live::Declared>, String>,
) -> Result<Option<DeclaredBits>, String> {
    let made = made?;
    let bits = |c: [[f32; 2]; 4]| std::array::from_fn(|i| c[i / 2][i % 2].to_bits());
    Ok(made.map(|(gamma, c)| (gamma.map(f64::to_bits), c.map(bits))))
}

fn same_declaration(png: &[u8], case: &str) -> Result<Option<live::Declared>, String> {
    let mut answer = Ok(None);
    for gray in [true, false] {
        let got = live::declared(png, gray);
        let want = declared::declared(png, gray);
        // The profile whole, its name's digits among it.
        let profile = want.clone().ok().flatten().and_then(|d| match gray {
            true => d.gamma.map(declared::gray_blob),
            false => Some(declared::rgb_blob(&d)),
        });
        let made = live::declared_profile(png, gray);
        assert_eq!(made, profile, "{case}, gray {gray}: the profile");
        let want = want.map(|d| d.map(|d| (d.gamma, d.chromaticities)));
        assert_eq!(
            declared_bits(got.clone()),
            declared_bits(want),
            "{case}, gray {gray}"
        );
        answer = got;
    }
    answer
}

fn gama(file: u32) -> Vec<u8> {
    chunk(b"gAMA", &file.to_be_bytes())
}

/// White, red, green and blue, as `cHRM` holds them.
fn chrm(values: [u32; 8]) -> Vec<u8> {
    chunk(b"cHRM", &values.map(u32::to_be_bytes).concat())
}

const REC709: [u32; 8] = [31270, 32900, 64000, 33000, 30000, 60000, 15000, 6000];

#[test]
fn every_gamma_reads_the_same() {
    // The usable range's two ends lie at 10,000 and 1,000,000, and each of its values has a name of its own.
    let files = (0..1_000_100).chain((1_000_100..1_100_000).step_by(37));
    let ends = [u32::MAX, u32::MAX - 1, 1 << 31];
    let mut usable = 0;
    for file in files.chain(ends) {
        let png = [&SIGNATURE[..], &gama(file)].concat();
        let made = same_declaration(&png, &format!("gAMA {file}"));
        if let Ok(Some((Some(gamma), _))) = made {
            usable += 1;
            assert_eq!(
                live::gamma_fixed(gamma),
                declared::gamma_fixed(gamma),
                "{gamma}"
            );
        }
    }
    assert!(usable > 990_000, "{usable}");
    let edges = [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        1e9,
        -1e9,
        -0.0,
        2.5 / 65536.0,
    ];
    for gamma in edges {
        assert_eq!(
            live::gamma_fixed(gamma),
            declared::gamma_fixed(gamma),
            "{gamma}"
        );
    }
}

#[test]
fn primaries_and_their_columns_match() {
    let mut random = Random(3620);
    let (mut made, mut refused) = (0, 0);
    for round in 0..60_000 {
        let mut values = REC709;
        let kind = random.below(5);
        for v in &mut values {
            match kind {
                0 => *v = random.below(100_001) as u32,
                1 => *v = v.wrapping_add(random.below(9) as u32).wrapping_sub(4),
                2 if random.below(4) == 0 => {
                    *v = [0, 1, 100_000, u32::MAX, 1 << 31][random.below(5)];
                }
                3 => *v = random.below(4) as u32 * 20_000,
                4 => *v = random.next() as u32,
                _ => {}
            }
        }
        let png = [&SIGNATURE[..], &chrm(values)].concat();
        let case = format!("{round}: cHRM {values:?}");
        match same_declaration(&png, &case) {
            Ok(Some((_, Some(c)))) => {
                made += 1;
                assert_eq!(live::columns(&c), declared::adapted_columns(&c), "{case}");
            }
            _ => refused += 1,
        }
        // Coordinates no file states.
        let odd: [[f32; 2]; 4] = std::array::from_fn(|_| random.components());
        assert_eq!(
            live::columns(&odd),
            declared::adapted_columns(&odd),
            "{odd:?}"
        );
    }
    assert!(made > 10_000 && refused > 5000, "{made}, {refused}");
}

/// A PNG's chunks before its data, those a walk looks for among them.
fn head(random: &mut Random) -> Vec<u8> {
    let mut out = SIGNATURE.to_vec();
    let ihdr = [0, 0, 0, 9, 0, 0, 0, 3, 1, 0, 0, 0, 0];
    out.extend(chunk(b"IHDR", &ihdr));
    for _ in 0..random.below(5) {
        let short = random.below(6);
        let data = bytes(random, short);
        out.extend(match random.below(13) {
            0 | 1 => gama([45_455, 0, 100_000, 5, 9_999_999][random.below(5)]),
            2 | 3 => chrm(REC709),
            4 => chunk(b"gAMA", &data),
            5 => chunk(b"cHRM", &data),
            6 => chunk(b"sRGB", &[0]),
            7 => chunk(b"iCCP", &data),
            8 => chunk(b"tRNS", &data),
            9 => chunk(b"acTL", &data),
            10 => chunk(b"IDAT", &data),
            11 => chunk(b"IEND", &[]),
            _ => chunk(b"tEXt", &data),
        });
    }
    out.extend(chunk(b"IDAT", &[1, 2, 3]));
    out.extend(chunk(b"IEND", &[]));
    out
}

/// Every walk of a PNG's chunks, both ways.
fn same_walks(png: &[u8], case: &str) {
    let _ = same_declaration(png, case);
    let chunks = live::png_chunk_data(png);
    assert_eq!(chunks, bitmap::png_chunk_data(png), "{case}: chunks");
    let around = live::around(png);
    assert_eq!(around, flat::around(png).ok(), "{case}: around the data");
    for channels in [4, 1] {
        let (got, _) = controlled(0, |control| live::writer_form(png, channels, control));
        let job = crate::job_oracle::Job::default();
        let want = read8::writer_form(png, channels, crate::job_oracle::JobContext::new(&job));
        let want = want.map(|form| form.map_or(0, |form| form as u32 + 1));
        assert_eq!(got, want, "{case}: the writer's form at {channels}");
    }
}

#[test]
fn every_walk_of_a_heads_chunks_matches() {
    let mut random = Random(3621);
    for round in 0..300 {
        let whole = head(&mut random);
        for end in 0..=whole.len() {
            same_walks(&whole[..end], &format!("{round}: cut at {end}"));
        }
    }
    for round in 0..150_000 {
        let mut png = head(&mut random);
        for _ in 0..1 + random.below(2) {
            let at = random.below(png.len() - 4);
            match random.below(5) {
                0 => png[at] = random.next() as u8,
                1 => png[at] ^= 1 << random.below(8),
                2 => png.truncate(at + 4),
                _ => {
                    let left = (png.len() - at) as u32;
                    let near = |less: u32| left.saturating_sub(less);
                    let lengths = [0, 1, left, near(4), near(8), near(12), u32::MAX, 1 << 31];
                    let length = lengths[random.below(8)];
                    png[at..at + 4].copy_from_slice(&length.to_be_bytes());
                }
            }
            if png.len() < 5 {
                break;
            }
        }
        same_walks(&png, &format!("{round}: spoilt"));
    }
}

/// `image`'s PNG of `raw`, the bytes the row encoder keeps.
fn encoded(raw: &[u8], (w, h): (u32, u32), channels: u8) -> Vec<u8> {
    let colour = if channels == 4 {
        ExtendedColorType::Rgba8
    } else {
        ExtendedColorType::L8
    };
    let mut out = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(raw, w, h, colour)
        .expect("a PNG");
    out
}

#[test]
fn the_writers_form_is_told_the_same_at_every_poll() {
    let mut random = Random(3622);
    let mut told = [0; 2];
    for (channels, colour) in [(4u8, 6u8), (1, 0)] {
        for (w, h) in [(1, 1), (7, 5), (60, 40)] {
            let raw = bytes(&mut random, w * h * usize::from(channels));
            let png = encoded(&raw, (w as u32, h as u32), channels);
            for end in 0..=png.len().min(200) {
                same_walks(
                    &png[..end],
                    &format!("{w} × {h} at {channels}, cut at {end}"),
                );
            }
            same_walks(&png, "whole");
            // Every value of each byte of IHDR's length, type and data.
            for at in 8..33 {
                for v in 0..=255 {
                    let mut png = png.clone();
                    png[at] = v;
                    same_walks(&png, &format!("byte {at} is {v}"));
                    let (is, _) = controlled(0, |c| live::writer_form(&png, channels, c));
                    told[is.expect("bytes read") as usize] += 1;
                }
            }
        }
        // Empty chunks on both sides of one interval, of two and of none, so each poll can stop the walk.
        for count in [0, 1, 4092, 4093, 4094, 8190, 12_300] {
            let mut png = SIGNATURE.to_vec();
            png.extend(chunk(
                b"IHDR",
                &[0, 0, 0, 1, 0, 0, 0, 1, 8, colour, 0, 0, 0],
            ));
            png.extend(chunk(b"IDAT", &[]).repeat(count));
            png.extend(chunk(b"IEND", &[]));
            let whole = same_run(
                &mut random,
                &format!("{count} empty chunks"),
                |control| live::writer_form(&png, channels, control),
                |job| {
                    let form = read8::writer_form(&png, channels, job)?;
                    Ok(form.map_or(0, |form| form as u32 + 1))
                },
            );
            assert_eq!(whole, Some(1));
        }
    }
    assert!(told[0] > 10_000 && told[1] > 10_000, "{told:?}");
    // A file that ends before the length it was opened with is the read's own refusal.
    let png = encoded(&[7; 16], (2, 2), 4);
    let refusal = live::writer_form_of(&png[..40], png.len() as u64).expect_err("a short file");
    assert_eq!(refusal, "unexpected end of file");
    assert_eq!(live::writer_form_of(&png, png.len() as u64), Ok(1));
}

/// A row like none, some or all of the ones before it, or flat, or a ramp.
fn row(random: &mut Random, previous: &[u8]) -> Vec<u8> {
    let kind = random.below(8);
    let (flat, slope) = (random.next() as u8, random.below(7) as u8);
    let mut out = previous.to_vec();
    for (i, v) in out.iter_mut().enumerate() {
        match kind {
            0 => *v = random.next() as u8,
            1 => *v = v.wrapping_add(random.below(3) as u8),
            2 => *v = flat,
            3 => *v = (i as u8).wrapping_mul(slope).wrapping_add(flat),
            4 => *v = [0, 255, 128, 127, 1][random.below(5)],
            5 if random.below(9) == 0 => *v = random.next() as u8,
            6 => *v = 0,
            _ => {}
        }
    }
    out
}

#[test]
fn every_row_takes_the_same_filter() {
    let mut random = Random(3623);
    let mut chosen = [0; 5];
    for round in 0..60_000 {
        let bpp = [1, 4][random.below(2)];
        let length = bpp * (1 + random.below(40));
        let first = vec![0; length];
        let previous = row(&mut random, &first);
        let current = row(&mut random, &previous);
        let mut want = vec![5; length];
        let kind = rows8::adaptive_filter(bpp, &previous, &current, &mut want);
        let got = live::adaptive_filter(bpp, &previous, &current);
        assert_eq!(got, (kind, want), "{round}: {previous:?}, {current:?}");
        chosen[usize::from(kind)] += 1;
    }
    assert!(chosen[1..].iter().all(|&n| n > 2000), "{chosen:?}");
    // Every left, above and above-left byte in the one place that decides: a row of two gray pixels.
    for a in 0..=255u8 {
        for b in (0..=255u8).step_by(3) {
            for c in (0..=255u8).step_by(5) {
                let (previous, current) = ([c, b], [a, 77]);
                let mut want = vec![0; 2];
                let kind = rows8::adaptive_filter(1, &previous, &current, &mut want);
                let got = live::adaptive_filter(1, &previous, &current);
                assert_eq!(got, (kind, want), "{a}, {b}, {c}");
            }
        }
    }
}

#[test]
fn whole_files_are_the_image_crates() {
    let mut random = Random(3624);
    for round in 0..500 {
        let channels = [4u8, 1][random.below(2)];
        let (w, h) = (1 + random.below(90), 1 + random.below(24));
        let stride = w * usize::from(channels);
        let mut raw = vec![0; stride];
        for _ in 0..h {
            let last = raw[raw.len() - stride..].to_vec();
            raw.extend(row(&mut random, &last));
        }
        let raw = &raw[stride..];
        let size = (w as u32, h as u32);
        let want = encoded(raw, size, channels);
        for rewrites in [true, false] {
            let (got, _) = controlled(0, |c| live::put_png8(size, channels, raw, rewrites, c));
            assert!(
                got.as_ref() == Ok(&want),
                "{round}: {w} × {h} at {channels}, {rewrites}"
            );
        }
        let decoded = image::load_from_memory(&want).expect("a PNG").into_bytes();
        assert_eq!(decoded, raw, "{round}: read back");
    }
}
