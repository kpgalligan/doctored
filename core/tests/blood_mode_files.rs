//! The flat files of Bitmap, Lab, CMYK and Duotone (`blood/{bitmap_io,lab_tiff_read,cmyk_tiff_read,cmyk_source,cmyk_io,cmyk_jpeg,
//! duotone_files}.blood`) against the Rust they replaced (`common/*_oracle.rs`): which files open, over whole ones, cut at every length,
//! every byte spoilt and at random; every form of their samples; what is written; and the plans and refusals.

use std::io::Cursor;

use doctored_core::blood::probe_modes::{self as live, Lab};
use doctored_core::pixels::Orientation;
use tiff::decoder::DecodingResult;

use crate::cmyk_jpeg_oracle::{self as old_jpeg, ColorSpace};
use crate::cmyk_tiff_read_oracle::{self as old_tiff, AlphaKind, CmykTiffLayout};
use crate::duotone_files_oracle::{self as old_duotone, Block};
use crate::job_oracle::{controlled, same_job, Job, JobContext};
use crate::lab_encode_oracle::LabFileEncoding;
use crate::lab_tiff_read_oracle::{self as old_lab, LabTiff};
use crate::random_bits::Random;
use crate::tiff_directory_oracle as directory;
use crate::tiff_inputs::{self, Form};
use crate::{bitmap_io_oracle, bitmap_method_oracle, cmyk_io_oracle, cmyk_source_oracle};

fn pick<T: Copy>(r: &mut Random, from: &[T]) -> T {
    from[r.below(from.len())]
}

const SIDES: [u32; 8] = [0, 1, 7, 9_999, 10_000, 10_001, 100_000_000, u32::MAX];

// ---------------------------------------------------------------- Bitmap --

#[test]
fn a_packed_plane_is_turned_the_same_with_the_same_checks() {
    let mut r = Random(4210);
    for (w, h) in [
        (1, 1),
        (8, 3),
        (9, 17),
        (31, 2),
        (1, 9000),
        (4097, 2),
        (640, 9),
    ] {
        let stride = bitmap_method_oracle::stride(w);
        // Pad bits too, which the turn must not carry.
        let stored: Vec<u8> = (0..stride * h as usize).map(|_| r.next() as u8).collect();
        for orientation in 1..=8 {
            for refuse_at in [0, 1, 3] {
                let job = Job::refusing(refuse_at);
                let context = JobContext::new(&job);
                let want = bitmap_io_oracle::oriented(stored.clone(), (w, h), orientation, context);
                let (got, control) = controlled(refuse_at, |control| {
                    live::bitmap_turned(stored.clone(), (w, h), orientation, control)
                });
                assert!(got == want, "{w} {h} {orientation} {refuse_at}");
                same_job(&control, &job, "turned");
            }
        }
    }
    for w in SIDES {
        for h in SIDES {
            let encoded = r.next() >> (8 + r.below(50));
            assert_eq!(
                live::bitmap_scratch(w, h, encoded),
                bitmap_io_oracle::open_scratch(w, h, encoded)
            );
        }
    }
}

// ------------------------------------------------------------------- Lab --

/// A flat Lab TIFF, or nearly one.
fn lab_file(r: &mut Random) -> Vec<u8> {
    let form = Form {
        little: r.below(2) == 0,
        big: r.below(40) == 0,
    };
    let odd = |r: &mut Random| r.below(14) == 0;
    let extra = pick(r, &[0u16, 0, 1, 2]);
    let samples = if extra == 0 { 3 } else { 4 };
    let depth = pick(r, &[8u16, 16]);
    let photometric = if odd(r) { 2 } else { pick(r, &[8, 9]) };
    let mut fields = vec![
        form.longs(256, &[1 + r.below(70_000) as u32]),
        form.longs(257, &[1 + r.below(70_000) as u32]),
        if odd(r) {
            form.longs(262, &[photometric.into()])
        } else {
            form.shorts(262, &[photometric])
        },
        form.shorts(277, &[if odd(r) { 5 } else { samples }]),
        form.shorts(259, &[pick(r, &[1, 1, 5, 8, 32773, 7])]),
    ];
    let mut bits = vec![depth; samples.into()];
    if odd(r) {
        let at = r.below(bits.len());
        bits[at] = pick(r, &[8, 16, 1]);
    }
    fields.push(form.shorts(258, &bits));
    if extra != 0 || odd(r) {
        let kind = if odd(r) { 0 } else { extra };
        fields.push(form.shorts(338, &[kind, 1][..if odd(r) { 2 } else { 1 }]));
    }
    match r.below(6) {
        0 => fields.push(form.shorts(339, &[1, 2, 2, 1][..samples.into()])),
        1 => fields.push(form.shorts(339, &vec![1; 1 + r.below(64)])),
        2 => {
            let any: Vec<u16> = (0..1 + r.below(5)).map(|_| 1 + r.below(2) as u16).collect();
            fields.push(form.shorts(339, &any));
        }
        3 if odd(r) => fields.push(form.shorts(339, &[1; 65])),
        _ => {}
    }
    if r.below(3) == 0 {
        fields.push(form.shorts(284, &[if odd(r) { 2 } else { 1 }]));
    }
    fields.sort_by_key(|field| field.0);
    form.file(&[], &[fields])
}

fn encoding(of: u32) -> LabFileEncoding {
    [
        LabFileEncoding::Psd,
        LabFileEncoding::CieLab,
        LabFileEncoding::IccLab,
    ][of as usize]
}

/// Both answers for a whole file, and its reads, which are the same.
fn same_lab(bytes: &[u8]) -> bool {
    let logged = |log: &mut Vec<(u64, usize)>, offset: u64, length: usize| {
        log.push((offset, length));
        directory::bytes_reader(bytes)(offset, length)
    };
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let want = old_lab::walk(&mut |at, n| logged(&mut a, at, n));
    let got = live::lab_tiff(&mut |at, n| logged(&mut b, at, n));
    let told = want.map(|header| {
        let of = header.tiff;
        Lab {
            size: (of.width, of.height),
            bits: of.bits,
            encoding: of.encoding as u32,
            alpha: of.alpha,
            associated: of.associated,
            patches: header.patches,
        }
    });
    assert_eq!((&got, b), (&told, a), "{}", bytes.escape_ascii());
    told.is_some()
}

#[test]
fn a_lab_tiff_opens_or_not_the_same() {
    let (mut r, mut opened) = (Random(4211), 0);
    for _ in 0..40_000 {
        opened += usize::from(same_lab(&lab_file(&mut r)));
    }
    assert!(opened > 10_000, "{opened}");
    opened = 0;
    for _ in 0..30_000 {
        let bytes = lab_file(&mut r);
        for _ in 0..8 {
            let mut spoilt = bytes.clone();
            tiff_inputs::spoil(&mut r, &mut spoilt);
            opened += usize::from(same_lab(&spoilt));
        }
    }
    assert!(opened > 10_000, "{opened}");
    for _ in 0..60 {
        let bytes = lab_file(&mut r);
        for length in 0..bytes.len() {
            same_lab(&bytes[..length]);
        }
        let mut spoilt = bytes.clone();
        for at in 0..bytes.len() {
            for value in 0..=255 {
                spoilt[at] = value;
                same_lab(&spoilt);
            }
            spoilt[at] = bytes[at];
        }
    }
}

#[test]
fn lab_samples_become_the_same_codes() {
    let mut r = Random(4212);
    for of in [1u32, 2] {
        for (alpha, associated) in [(false, false), (true, false), (true, true)] {
            let facts = |bits: u16, size: (u32, u32)| {
                let live = Lab {
                    size,
                    bits,
                    encoding: of,
                    alpha,
                    associated,
                    patches: Vec::new(),
                };
                let old = LabTiff {
                    width: size.0,
                    height: size.1,
                    bits,
                    encoding: encoding(of),
                    alpha,
                    associated,
                };
                (live, old)
            };
            let samples = 3 + usize::from(alpha);
            // Every byte on every channel under every alpha.
            let mut bytes = Vec::new();
            for a in 0..=255u8 {
                for v in 0..=255u8 {
                    bytes.extend(&[v, v ^ 0x55, 255 - v, a][..samples]);
                }
            }
            // A decode that stops inside a pixel.
            bytes.extend(&[1, 2, 3][..r.below(3)]);
            let (live, old) = facts(8, (256, 256));
            assert_eq!(
                live::lab_codes8(&live, bytes.clone()),
                old_lab::codes8(old, bytes)
            );
            let words: Vec<u16> = (0..=65535u16)
                .flat_map(|v| {
                    let a = pick(&mut r, &[0, 1, 2, 255, 32768, 65534, 65535, v]);
                    [v, v.rotate_left(5), !v, a].into_iter().take(samples)
                })
                .collect();
            let (live, old) = facts(16, (256, 256));
            let codes = old_lab::codes16(old, words.clone());
            assert_eq!(live::lab_codes16(&live, words), codes);
            for (w, h) in [(1, 1), (5, 3), (2, 7)] {
                for orientation in 0..=9 {
                    let wide = if (5..=8).contains(&orientation) { h } else { w };
                    for y in 0..(w * h / wide) as u32 {
                        let (mut a, mut b) = (vec![[9; 4]; wide], vec![[7; 4]; wide]);
                        old_lab::row_of(&codes, samples, (w, h), orientation, y, &mut a);
                        live::lab_row(&codes, samples, (w, h), orientation, y, &mut b);
                        assert_eq!(a, b, "{w} {h} {orientation} {y}");
                    }
                }
            }
            for w in SIDES {
                for h in SIDES {
                    for bits in [8, 16] {
                        let encoded = r.next() >> (8 + r.below(50));
                        let (live, old) = facts(bits, (w, h));
                        assert_eq!(
                            live::lab_plan(&live, encoded),
                            old_lab::open_plan(&old, encoded)
                        );
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ CMYK --

/// A separated TIFF's directory, whose strips or tiles are one set a sample, or not.
fn separated(r: &mut Random) -> Vec<u8> {
    let form = Form {
        little: r.below(2) == 0,
        big: r.below(40) == 0,
    };
    let odd = |r: &mut Random| r.below(10) == 0;
    let (w, h) = (1 + r.below(90) as u32, 1 + r.below(90) as u32);
    let samples = 4 + r.below(3) as u32;
    let mut fields = vec![
        form.longs(256, &[w]),
        form.longs(257, &[if odd(r) { 0 } else { h }]),
        form.shorts(262, &[if odd(r) { 2 } else { 5 }]),
        form.shorts(277, &[samples as u16]),
        form.shorts(284, &[if odd(r) { 1 } else { 2 }]),
    ];
    let most = |n: u32, r: &mut Random| match r.below(5) {
        0 => n / samples,
        1 => n + 1,
        _ => n,
    };
    if r.below(2) == 0 {
        let rows = pick(r, &[1, 7, h, h + 5, u32::MAX, 0]);
        let count = h.div_ceil(rows.clamp(1, h)) * samples;
        let count = most(count, r);
        fields.push(form.longs(273, &vec![16; count as usize]));
        if rows != u32::MAX || odd(r) {
            fields.push(form.longs(278, &[rows]));
        }
    } else {
        let (tw, th) = (pick(r, &[16, 32, 100, 0]), pick(r, &[16, 32, 100]));
        let count = w.div_ceil(tw.max(1)) * h.div_ceil(th) * samples;
        let count = most(count, r);
        fields.push(form.longs(322, &[tw]));
        fields.push(form.shorts(323, &[th as u16]));
        fields.push(form.longs(324, &vec![16; count as usize]));
    }
    fields.sort_by_key(|field| field.0);
    form.file(&[], &[fields])
}

#[test]
fn a_planar_file_that_falls_short_is_found_the_same() {
    let (mut r, mut short) = (Random(4213), 0);
    let mut same = |bytes: &[u8]| {
        let want = old_tiff::planar_shortfall(bytes);
        assert_eq!(
            live::planar_shortfall(bytes),
            want,
            "{}",
            bytes.escape_ascii()
        );
        short += usize::from(want);
    };
    for round in 0..40_000 {
        let bytes = separated(&mut r);
        same(&bytes);
        for _ in 0..6 {
            let mut spoilt = bytes.clone();
            tiff_inputs::spoil(&mut r, &mut spoilt);
            same(&spoilt);
        }
        if round % 1000 == 0 {
            (0..bytes.len()).for_each(|length| same(&bytes[..length]));
            let mut spoilt = bytes.clone();
            for at in 0..bytes.len() {
                for value in [0, 1, 255, bytes[at] ^ 1, bytes[at] ^ 0x80] {
                    spoilt[at] = value;
                    same(&spoilt);
                }
                spoilt[at] = bytes[at];
            }
        }
    }
    assert!(short > 50_000, "{short}");
}

#[test]
fn every_form_of_cmyk_samples_is_read_the_same() {
    let mut r = Random(4214);
    let kinds = [
        None,
        Some(AlphaKind::Associated),
        Some(AlphaKind::Unassociated),
    ];
    for (code, alpha) in kinds.into_iter().enumerate() {
        for planar in [false, true] {
            let stride = if code == 0 { 4 } else { 5 };
            let layout = |size: (u32, u32), bytes: u64| CmykTiffLayout {
                width: size.0,
                height: size.1,
                bytes,
                samples: 4,
                planar,
                alpha,
                extras: 0,
            };
            // Every 8-bit ink under every alpha.
            let size = (256u32, 256u32);
            let pixel = |i: usize, c: usize| match c {
                4 => (i / 256) as u8,
                _ => (i as u8).wrapping_mul([1, 3, 5, 255][c]),
            };
            let count = 65536;
            let place = |at: usize| match planar {
                true => (at % count, at / count),
                false => (at / stride, at % stride),
            };
            let raw: Vec<u8> = (0..count * stride)
                .map(|at| pixel(place(at).0, place(at).1))
                .collect();
            let words: Vec<u16> = (0..count * stride)
                .map(|at| match place(at) {
                    (_, 4) => pick(&mut r, &[0, 1, 2, 255, 32768, 65534, 65535]),
                    (i, c) => (i as u16).wrapping_mul([1, 3, 5, 65535][c]),
                })
                .collect();
            for length in [raw.len(), raw.len() - 1, count * 4, 0] {
                let want = old_tiff::samples_of(
                    DecodingResult::U8(raw[..length].to_vec()),
                    "a.tif",
                    &layout(size, 1),
                );
                let got = live::cmyk_samples(Ok(&raw[..length]), size, planar, code as u32);
                assert!(got == want, "{code} {planar} {length}");
                let want = old_tiff::samples_of(
                    DecodingResult::U16(words[..length].to_vec()),
                    "a.tif",
                    &layout(size, 2),
                );
                let got = live::cmyk_samples(Err(&words[..length]), size, planar, code as u32);
                assert!(got == want, "{code} {planar} {length}");
            }
            for w in SIDES {
                for h in SIDES {
                    for bytes in [1, 2] {
                        let old = layout((w, h), bytes);
                        // Sizes past any image's, whose product the release build wrapped.
                        if u64::from(w) * u64::from(h) > u64::MAX / 10 {
                            continue;
                        }
                        assert_eq!(
                            live::cmyk_decoded((w, h), bytes, code as u32),
                            (old.decoded_bytes(), old.extra_decoded_bytes())
                        );
                    }
                }
            }
        }
    }
}

/// A JPEG's marker run, or nearly one.
fn jpeg(r: &mut Random) -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8];
    for _ in 0..r.below(7) {
        out.resize(out.len() + 1 + r.below(3) * r.below(2), 0xFF);
        let marker = pick(r, &[0xE0, 0xE2, 0xED, 0xC0, 0xDB, 0xFE, 0x01, 0xD0, 0xD7]);
        out.push(marker);
        if matches!(marker, 0x01 | 0xD0..=0xD7) {
            continue;
        }
        let length = pick(r, &[2, 3, 40, 700]);
        out.extend((length as u16).to_be_bytes());
        out.extend((2..length).map(|_| r.next() as u8));
    }
    match r.below(6) {
        0 => out.extend([0xFF, 0xD9]),
        1 => {}
        _ => {
            out.extend([0xFF, 0xDA, 0, 5, 1, 2, 3]);
            out.extend((0..r.below(40)).map(|_| r.next() as u8));
        }
    }
    out
}

#[test]
fn a_jpegs_header_is_read_the_same() {
    let (mut r, mut whole) = (Random(4215), 0);
    let mut same = |bytes: &[u8]| {
        let (mut a, mut b) = (Cursor::new(bytes), Cursor::new(bytes));
        let want = cmyk_source_oracle::jpeg_header(&mut a);
        assert!(
            live::jpeg_header(&mut b) == want,
            "{}",
            bytes.escape_ascii()
        );
        assert_eq!(a.position(), b.position());
        whole += usize::from(want.is_some());
    };
    for round in 0..60_000 {
        let bytes = jpeg(&mut r);
        same(&bytes);
        let mut spoilt = bytes.clone();
        for _ in 0..3 {
            let at = r.below(spoilt.len());
            spoilt[at] = pick(&mut r, &[0, 1, 2, 0xFF, 0xD9, 0xDA, 0xD8, 0x7F]);
            same(&spoilt);
        }
        if round % 400 == 0 && bytes.len() < 1500 {
            (0..bytes.len()).for_each(|length| same(&bytes[..length]));
            for at in 0..bytes.len() {
                let mut spoilt = bytes.clone();
                for value in 0..=255 {
                    spoilt[at] = value;
                    same(&spoilt);
                }
            }
        }
    }
    // The cap, from both sides: 32 MiB of segments and a last one that just fits, or does not.
    for last in [-1i64, 0, 1] {
        let mut bytes = vec![0xFF, 0xD8];
        let cap = 32usize << 20;
        while bytes.len() + 2 + 65535 + 1000 < cap {
            bytes.extend([0xFF, 0xE2, 0xFF, 0xFF]);
            bytes.resize(bytes.len() + 65533, 7);
        }
        let left = (cap - bytes.len() - 2) as i64 + last;
        for piece in [1000, left - 1000 - 2] {
            bytes.extend([0xFF, 0xE2]);
            bytes.extend((piece as u16).to_be_bytes());
            bytes.resize(bytes.len() + piece as usize - 2, 7);
        }
        bytes.extend([0xFF, 0xD9]);
        same(&bytes);
    }
    assert!(whole > 50_000, "{whole}");
}

#[test]
fn a_jpegs_samples_are_the_same_ink() {
    // Every luma and chroma, a plane of each at a time.
    for luma in 0..=255u8 {
        let mut raw = Vec::with_capacity(4 * 65536);
        for i in 0..65536u32 {
            raw.extend([luma, (i >> 8) as u8, i as u8, luma ^ (i as u8)]);
        }
        let mut want = raw.clone();
        old_jpeg::ink(&mut want, ColorSpace::Ycck, luma % 2 == 0);
        live::cmyk_jpeg_ink(&mut raw, 2);
        assert!(raw == want, "{luma}");
    }
    let raw: Vec<u8> = (0..1030u32).map(|i| (i * 7) as u8).collect();
    for adobe in [false, true] {
        let (mut want, mut got) = (raw.clone(), raw.clone());
        old_jpeg::ink(&mut want, ColorSpace::Cmyk, adobe);
        live::cmyk_jpeg_ink(&mut got, adobe.into());
        assert_eq!(got, want);
    }
    assert_eq!(live::cmyk_opaque(&raw), cmyk_io_oracle::opaque(&raw));
}

#[test]
fn cmyk_samples_are_turned_flattened_and_stored_the_same() {
    use Orientation::*;
    let mut r = Random(4216);
    for (w, h) in [(1u32, 1u32), (4, 3), (3, 8), (50, 41)] {
        let samples: Vec<[u16; 5]> = (0..w * h)
            .map(|_| std::array::from_fn(|_| r.next() as u16))
            .collect();
        for orientation in [
            NoTransforms,
            Rotate90,
            Rotate180,
            Rotate270,
            FlipHorizontal,
            FlipVertical,
            Rotate90FlipH,
            Rotate270FlipH,
        ] {
            assert_eq!(
                live::cmyk_turned(samples.clone(), (w, h), orientation),
                cmyk_io_oracle::oriented(samples.clone(), (w, h), orientation),
                "{w} {h} {orientation:?}"
            );
        }
    }
    for _ in 0..60 {
        let row: Vec<[f32; 5]> = (0..5000).map(|_| r.components()).collect();
        for eight in [false, true] {
            let want = cmyk_io_oracle::flat_row(&row, eight);
            assert!(live::cmyk_flat_row(&row, eight) == want);
        }
    }
    let codes: Vec<u16> = (0..=65535).collect();
    let bytes: Vec<u16> = codes.iter().map(|v| v & 0xFF).collect();
    for (samples, eight) in [(&codes, false), (&bytes, true)] {
        let want = cmyk_io_oracle::stored_planes(samples, (128, 128), eight);
        assert_eq!(live::cmyk_stored_planes(samples, eight).to_vec(), want);
    }
    let want: Vec<u8> = codes.iter().map(|v| *v as u8).collect();
    assert_eq!(live::cmyk_narrowed(&codes), want);
    for w in SIDES {
        for h in SIDES {
            let (encoded, extra) = (
                r.next() >> (8 + r.below(50)),
                r.next() >> (20 + r.below(40)),
            );
            assert_eq!(
                live::cmyk_scratch(w, h, encoded as usize, extra),
                cmyk_io_oracle::open_scratch(w, h, encoded as usize, extra)
            );
            let (pixels, per) = (r.below(100_000_001) as u64, pick(&mut r, &[24, 42]));
            assert_eq!(
                live::cmyk_save_scratch(pixels, w, per, extra),
                cmyk_io_oracle::save_scratch(pixels, w, per, extra)
            );
        }
    }
}

// --------------------------------------------------------------- Duotone --

/// A Grayscale writer's PSD as far as the Duotone framing looks, or nearly one.
fn gray_psd(r: &mut Random) -> Vec<u8> {
    let mut out = b"8BPS\0\x01\0\0\0\0\0\0\0\x01\0\0\0\x02\0\0\0\x03\0\x08\0\x01".to_vec();
    for most in [pick(r, &[0, 0, 0, 12]), 90] {
        let body: Vec<u8> = (0..r.below(most + 1)).map(|_| r.next() as u8).collect();
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
    }
    out.extend((0..r.below(60)).map(|_| r.next() as u8));
    out
}

#[test]
fn a_duotone_file_is_framed_or_refused_the_same() {
    let mut r = Random(4217);
    let mut said = std::collections::BTreeMap::<String, usize>::new();
    for _ in 0..60_000 {
        let mut gray = gray_psd(&mut r);
        if r.below(2) == 0 {
            tiff_inputs::spoil(&mut r, &mut gray);
        }
        let resources = (0..r.below(4))
            .map(|_| {
                let id = pick(&mut r, &[1014, 1017, 1018, 1063]);
                (id, (0..r.below(40)).map(|_| r.next() as u8).collect())
            })
            .collect();
        let block = Block {
            mode_data: (0..pick(&mut r, &[524, 0, 9, 600]))
                .map(|_| r.next() as u8)
                .collect(),
            resources,
        };
        let want = old_duotone::into_duotone_file(&gray, &block);
        let got = live::duotone_file(&gray, &block.mode_data, &block.resources);
        assert!(got == want, "{got:?}\n{want:?}\n{}", gray.escape_ascii());
        let why = want.err().unwrap_or_default();
        *said.entry(why).or_default() += 1;
    }
    let gray = gray_psd(&mut r);
    let block = Block {
        mode_data: vec![3; 524],
        resources: vec![(1014, vec![1, 2, 3])],
    };
    for length in 0..gray.len() {
        assert_eq!(
            live::duotone_file(&gray[..length], &block.mode_data, &block.resources),
            old_duotone::into_duotone_file(&gray[..length], &block)
        );
    }
    assert!(said.len() == 4 && said[""] > 30_000, "{said:?}");
    for color in 0..=12 {
        for tiff in [false, true] {
            let name = match color {
                0 => "Bitmap",
                1 => "Grayscale",
                2 => "Indexed",
                3 => "RGB",
                4 => "CMYK",
                7 => "Multichannel",
                8 => "Duotone",
                9 => "Lab",
                _ => "Unknown",
            };
            assert_eq!(
                live::duotone_container(tiff, color),
                old_duotone::container_refusal(tiff, color, name)
            );
        }
    }
    for length in [0, 524, 65_535, 65_536, 65_537, u64::MAX] {
        assert_eq!(
            live::ado_refusal("p/\u{e9}.ado", length),
            old_duotone::ado_refusal("p/\u{e9}.ado", length)
        );
    }
}

/// An image resource section past 32 bits, which no list of a file's own resources reaches but this one's lengths do.
#[test]
fn a_duotone_files_resources_past_32_bits_are_refused_the_same() {
    let mut gray = b"8BPS\0\x01\0\0\0\0\0\0\0\x01\0\0\0\x02\0\0\0\x03\0\x08\0\x01\0\0\0\0".to_vec();
    gray.extend(0u32.to_be_bytes());
    for length in [u32::MAX as usize - 13, u32::MAX as usize - 11, 1 << 32] {
        let block = Block {
            mode_data: vec![0; 524],
            // Zeroed memory is not touched until the file is made, which a refusal comes before.
            resources: vec![(1014, vec![0; length])],
        };
        let refused = match length {
            _ if length >> 32 > 0 => "a duotone resource is too large",
            _ if length + 12 + length % 2 > u32::MAX as usize => {
                "the Duotone file's image resources are too large"
            }
            _ => continue,
        };
        let got = live::duotone_file(&gray, &block.mode_data, &block.resources);
        assert_eq!(got.err().as_deref(), Some(refused));
    }
}
