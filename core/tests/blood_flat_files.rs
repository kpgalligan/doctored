//! The flat files' small kernels against the Rust they replaced: which CMYK TIFFs the flat open reads, its gray and CMYK samples, a JPEG's pixels
//! and density, kept CMYK's samples, what a flat save loses of its pixels, Quick Mask's strokes and a PSD record's label.

use doctored_core::pixels::RgbaImage;
use image::{DynamicImage, GrayAlphaImage, ImageBuffer};

use doctored_core::blood::{probe_codecs, probe_flat_open as live};
use doctored_core::icc_transform::Curve;

use crate::open_profile_oracle as old;
use crate::random_bits::Random;
use crate::selection_paint_oracle as paint;
use crate::tiff_inputs::{self, Field, Form};

// ------------------------------------------------------------- the CMYK TIFF gate --

/// The directory of a CMYK TIFF, mostly one the gate reads, its strips or tiles never decoded.
fn directory(r: &mut Random, form: Form) -> Vec<Field> {
    let odd = |r: &mut Random, n: usize| r.below(n) == 0;
    let (w, h) = match r.below(14) {
        0 => (0, 5),
        1 => (10_000, 10_000),
        2 => (10_001, 10_000),
        3 => (8192, 8192),
        4 => (8193, 8192),
        5 => (65_535, 65_537),
        _ => (1 + r.below(900) as u32, 1 + r.below(900) as u32),
    };
    let bits = [8, 16, 8, 16, 8, 16, 8, 16, 8, 16, 32, 1][r.below(12)];
    let extras: Vec<u16> = (0..[0, 1, 1, 2, 3][r.below(5)])
        .map(|_| [0, 1, 2, 1, 2, 7][r.below(6)])
        .collect();
    let samples = if odd(r, 15) {
        [0, 3, 5, 56, 57, 200][r.below(6)]
    } else {
        4 + extras.len() as u16
    };
    let planar = if odd(r, 20) {
        [0, 3][r.below(2)]
    } else {
        1 + r.below(2) as u16
    };
    let mut out = vec![
        form.longs(256, &[w]),
        form.longs(257, &[h]),
        form.shorts(258, &vec![bits; usize::from(samples).max(1)]),
        form.shorts(259, &[1]),
        form.shorts(262, &[if odd(r, 40) { 2 } else { 5 }]),
        form.shorts(277, &[samples]),
    ];
    if !odd(r, 6) {
        out.push(form.shorts(284, &[planar]));
    }
    if !extras.is_empty() {
        out.push(form.shorts(338, &extras));
    }
    let planes = if planar == 2 { u32::from(samples) } else { 1 };
    let count = |r: &mut Random, whole: u32| -> usize {
        let whole = whole.saturating_mul(planes).clamp(1, 4000) as usize;
        if odd(r, 20) {
            whole + r.below(3)
        } else {
            whole
        }
    };
    // A strip or tile of the image's own size, or one past what the decode leaves beside it.
    let bytes = |r: &mut Random| {
        let all = u64::from(w) * u64::from(h) * 4 * u64::from(bits / 8).max(1);
        let beside = (512u64 << 20).saturating_sub(all) as u32;
        if r.below(300) == 0 {
            beside.saturating_add(r.below(2) as u32)
        } else {
            64
        }
    };
    let tiled = r.below(3) == 0;
    if tiled {
        let (tw, th) = (
            [16, 64, 256, 1008, 0][r.below(if tiled { 4 } else { 5 })],
            [16, 256, 1008][r.below(3)],
        );
        let n = if tw > 0 && th > 0 {
            w.div_ceil(tw).saturating_mul(h.div_ceil(th))
        } else {
            1
        };
        let n = count(r, n);
        out.push(form.longs(322, &[tw]));
        out.push(form.longs(323, &[th]));
        out.push(form.longs(324, &vec![16; n]));
        out.push(form.longs(325, &(0..n).map(|_| bytes(r)).collect::<Vec<_>>()));
    }
    if !tiled || odd(r, 30) {
        let rows = [1, 16, 100, h, h.saturating_add(9), 0, u32::MAX][r.below(7)];
        let n = count(r, h.div_ceil(rows.clamp(1, h.max(1))));
        if !odd(r, 8) {
            out.push(form.longs(278, &[rows]));
        }
        out.push(form.longs(273, &vec![16; n]));
        out.push(form.longs(279, &(0..n).map(|_| bytes(r)).collect::<Vec<_>>()));
    }
    out.sort_by_key(|f| f.0);
    out
}

fn same_layout(file: &[u8], tally: &mut [usize; 2]) {
    let want = tiff::decoder::Decoder::new(std::io::Cursor::new(file))
        .map_err(|e| e.to_string())
        .and_then(|mut decoder| old::cmyk_tiff_layout(&mut decoder, "a file"))
        .map(|l| {
            let alpha = match l.alpha {
                None => 0,
                Some(old::AlphaKind::Associated) => 1,
                Some(old::AlphaKind::Unassociated) => 2,
            };
            (
                (l.width, l.height),
                l.bytes,
                l.samples,
                l.planar,
                alpha,
                l.extras,
            )
        });
    tally[usize::from(want.is_err())] += 1;
    assert_eq!(live::cmyk_layout(file), want);
}

#[test]
fn a_cmyk_tiff_is_gated_as_it_was() {
    let mut r = Random(41_711);
    let mut tally = [0; 2];
    for _ in 0..25_000 {
        let form = Form {
            little: r.below(2) == 0,
            big: r.below(5) == 0,
        };
        let mut file = form.file(&[7; 64], &[directory(&mut r, form)]);
        same_layout(&file, &mut tally);
        for _ in 0..3 {
            let i = 8 + r.below(file.len() - 8);
            let was = std::mem::replace(&mut file[i], [0, 1, 2, 255, r.next() as u8][r.below(5)]);
            same_layout(&file, &mut tally);
            file[i] = was;
        }
        let end = r.below(file.len());
        same_layout(&file[..end], &mut tally);
    }
    assert!(tally[0] > 15_000 && tally[1] > 15_000, "{tally:?}");
    for bytes in [0, 1, (512 << 20) - 1, 512 << 20, (512 << 20) + 1, u64::MAX] {
        let want = old::image_tiff_limits(bytes);
        let want = [
            want.decoding_buffer_size,
            want.intermediate_buffer_size,
            want.ifd_value_size,
        ];
        assert_eq!(live::tiff_limits(bytes), want);
    }
}

// ------------------------------------------------------------- the samples --

/// A file whose decoded samples are `image`'s.
fn png(image: &DynamicImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn a_gray_file_opens_in_bytes_as_it_did() {
    let encoder = probe_codecs::srgb_encoder();
    let mut r = Random(41_712);
    let sampled = Curve::Sampled((0..700).map(|i| (i * i / 8) as u16).collect());
    for curve in [
        Curve::Identity,
        Curve::Gamma(1.8),
        Curve::Gamma(2.2),
        Curve::Gamma(0.4),
        sampled,
    ] {
        let code = |x: f64| old::gray_code(probe_codecs::encoded_gray(&curve, &encoder, x));
        let (w, h) = (256, 257);
        let n = (w * h) as usize;
        let bytes: Vec<u8> = (0..2 * n)
            .map(|i| {
                if i < 512 {
                    (i / 2) as u8
                } else {
                    r.next() as u8
                }
            })
            .collect();
        let wide: Vec<u16> = (0..2 * n)
            .map(|i| {
                if i % 2 == 0 {
                    (i / 2) as u16
                } else {
                    r.next() as u16
                }
            })
            .collect();
        let singles: Vec<u16> = wide.iter().step_by(2).copied().collect();
        let images = [
            DynamicImage::ImageLuma8(
                image::GrayImage::from_raw(w, h, bytes[..n].to_vec()).unwrap(),
            ),
            DynamicImage::ImageLumaA8(GrayAlphaImage::from_raw(w, h, bytes).unwrap()),
            DynamicImage::ImageLuma16(ImageBuffer::from_raw(w, h, singles).unwrap()),
            DynamicImage::ImageLumaA16(ImageBuffer::from_raw(w, h, wide).unwrap()),
        ];
        let tables = [255, 65535].map(|top| {
            (0..=top)
                .map(|g| code(f64::from(g) / f64::from(top)))
                .collect::<Vec<u8>>()
        });
        for image in images {
            let got = live::gray_to_srgb8(&png(&image), &curve).unwrap();
            let plain = image.to_rgba8();
            let place = |i: usize| match &image {
                DynamicImage::ImageLuma8(g) => tables[0][usize::from(g.as_raw()[i])],
                DynamicImage::ImageLumaA8(g) => tables[0][usize::from(g.as_raw()[2 * i])],
                DynamicImage::ImageLuma16(g) => tables[1][usize::from(g.as_raw()[i])],
                DynamicImage::ImageLumaA16(g) => tables[1][usize::from(g.as_raw()[2 * i])],
                _ => unreachable!(),
            };
            for (i, (got, plain)) in got.pixels().zip(plain.pixels()).enumerate() {
                let c = place(i);
                assert_eq!(got.0, [c, c, c, plain[3]], "{:?} pixel {i}", image.color());
            }
        }
    }
    let rgb = DynamicImage::ImageRgba8(image::RgbaImage::new(1, 1));
    assert_eq!(
        live::gray_to_srgb8(&png(&rgb), &Curve::Identity)
            .err()
            .as_deref(),
        Some("failed to decode a file: grayscale samples changed representation")
    );
}

#[test]
fn cmyk_samples_are_keyed_and_printed_as_they_were() {
    let mut r = Random(41_713);
    // Every code of each ink and of the alpha, then any.
    let ramps = (0..=65535u16).map(|v| [v, !v, v.rotate_left(5), v ^ 0x5A5A, v]);
    let any: Vec<[u16; 5]> = (0..100_000)
        .map(|_| std::array::from_fn(|_| r.next() as u16))
        .collect();
    let samples: Vec<[u16; 5]> = ramps.chain(any).collect();
    for run in samples.chunks(61) {
        for bytes in [1, 2] {
            let (keys, device, alpha) = live::cmyk_inks(run, bytes == 1);
            for (i, s) in run.iter().enumerate() {
                let (key, want, a) = old::ink(s, bytes);
                let bits = |v: [f64; 4]| v.map(f64::to_bits);
                assert_eq!(
                    (keys[i], bits(device[i]), alpha[i]),
                    (key, bits(want), a),
                    "{s:?} {bytes}"
                );
            }
        }
        for eight in [false, true] {
            let want: Vec<u16> = run
                .iter()
                .flat_map(|s| old::interleaved(s, eight))
                .collect();
            assert_eq!(live::interleaved(run, eight), want);
        }
        // The output sharpen's two pictures, and the ink they make again.
        let [inks, black] = live::ink_split(run);
        let want = |s: &[u16; 5]| [65535 - s[0], 65535 - s[1], 65535 - s[2], 65535];
        assert_eq!(inks, run.iter().map(want).collect::<Vec<_>>());
        let want = |s: &[u16; 5]| [65535 - s[3], 65535 - s[3], 65535 - s[3], 65535];
        assert_eq!(black, run.iter().map(want).collect::<Vec<_>>());
        // Pictures of any codes: black is the second sample, and every pixel is opaque.
        let (a, b): (Vec<[u16; 4]>, Vec<[u16; 4]>) = run
            .iter()
            .map(|s| ([s[0], s[1], s[2], s[4]], [s[4], s[3], s[0], s[1]]))
            .unzip();
        let want = |s: &[u16; 5]| {
            [
                65535 - s[0],
                65535 - s[1],
                65535 - s[2],
                65535 - s[3],
                65535,
            ]
        };
        assert_eq!(
            live::ink_joined(&a, &b),
            run.iter().map(want).collect::<Vec<_>>()
        );
        let ink: Vec<[u8; 4]> = run
            .iter()
            .map(|s| [0, 1, 2, 3].map(|c| (s[c] >> 8) as u8))
            .collect();
        let (keys, device, _) = live::jpeg_inks(&ink);
        for (i, s) in ink.iter().enumerate() {
            let want = s.map(|c| (f64::from(c) / 255.0).to_bits());
            assert_eq!(
                (keys[i], device[i].map(f64::to_bits)),
                (old::ink8_key(s), want)
            );
        }
    }
}

#[test]
fn a_jpegs_pixels_and_density_are_what_they_were() {
    // Every value at every alpha.
    let pixels: Vec<u8> = (0..=255u8)
        .flat_map(|a| (0..=255u8).flat_map(move |v| [v, 255 - v, v.rotate_left(3), a]))
        .collect();
    let image = RgbaImage::from_raw(256, 256, pixels).unwrap();
    let want: Vec<u8> = image.pixels().flat_map(|p| old::over_white(p.0)).collect();
    assert_eq!(live::over_white(&image), want);
    let mut r = Random(41_714);
    let mut densities = vec![
        0.0, 0.49, 0.5, 1.5, 2.5, 72.0, 65534.5, 65535.0, 65535.5, 1.0e9, -3.0,
    ];
    densities.extend([
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MIN_POSITIVE,
    ]);
    densities.extend((0..200_000).map(|_| f32::from_bits(r.next() as u32)));
    densities.extend((0..200_000).map(|_| r.unit() * 70_000.0));
    for ppi in densities {
        let other = r.unit() * 3000.0;
        assert_eq!(
            live::jfif_header([ppi, other]),
            old::jfif_header([ppi, other]),
            "{ppi}"
        );
    }
}

#[test]
fn a_flat_saves_scans_find_what_they_found() {
    let mut r = Random(41_715);
    let mut met = [0; 8];
    for _ in 0..200_000 {
        let n = r.below(9);
        let clear = r.below(3);
        let alpha = |r: &mut Random| match (clear, r.below(4)) {
            (0, _) | (_, 0) => u16::MAX,
            (1, _) => 0,
            _ => r.next() as u16,
        };
        let dark = r.below(3) == 0;
        let ink: Vec<[u16; 5]> = (0..n)
            .map(|_| {
                let a = alpha(&mut r);
                let c: [u16; 4] = std::array::from_fn(|_| {
                    if dark || r.below(3) > 0 {
                        0
                    } else {
                        r.next() as u16
                    }
                });
                [c[0], c[1], c[2], c[3], a]
            })
            .collect();
        let bytes: Vec<[u8; 4]> = ink
            .iter()
            .map(|p| [p[0] as u8, p[1] as u8, p[2] as u8, (p[4] >> 8) as u8])
            .collect();
        let codes: Vec<[u16; 4]> = ink.iter().map(|p| [p[0], p[1], p[2], p[4]]).collect();
        let floats: Vec<[f32; 4]> = ink
            .iter()
            .map(|p| {
                let v = |c: u16| {
                    if r.0.is_multiple_of(5) && c != 0 {
                        f32::from_bits(u32::from(c) << 16)
                    } else {
                        f32::from(c) / 65535.0
                    }
                };
                [
                    v(p[0]),
                    if p[1] == 0 { -0.0 } else { v(p[1]) },
                    v(p[2]),
                    v(p[4]),
                ]
            })
            .collect();
        let found = live::scan8(&bytes);
        met[found.iter().fold(0, |m, &f| 2 * m + usize::from(f))] += 1;
        assert_eq!(found, old::scan8(&bytes), "{bytes:?}");
        assert_eq!(live::scan16(&codes)[..2], old::scan16(&codes), "{codes:?}");
        assert_eq!(
            live::scan32(&floats)[..2],
            old::scan32(&floats),
            "{floats:?}"
        );
        assert_eq!(live::scan_ink(&ink)[..2], old::scan_ink(&ink), "{ink:?}");
    }
    assert!(met.iter().filter(|&&n| n > 1000).count() >= 4, "{met:?}");
}

// ------------------------------------------------------------- Quick Mask and labels --

#[test]
fn a_stroke_paints_a_selection_as_it_did() {
    let mut r = Random(41_716);
    for before in 0..=255 {
        for gray in (0..=255).step_by(5) {
            for alpha in (gray..=255).step_by(3) {
                assert_eq!(
                    live::paint_scalar(before, gray, alpha, 255),
                    paint::paint_scalar(before, gray, alpha, 255)
                );
            }
        }
    }
    let mut painted = [0; 2];
    for _ in 0..200_000 {
        let n = r.below(40);
        let mask: Vec<u8> = (0..n).map(|_| r.next() as u8).collect();
        let (before, alpha) = (r.next() & 0xFFFF, r.next() & 0xFFFF);
        let gray = r.next() % (alpha + 1);
        assert_eq!(
            live::paint_scalar(before, gray, alpha, 65535),
            paint::paint_scalar(before, gray, alpha, 65535)
        );
        let mut overlay: Vec<u8> = (0..n)
            .flat_map(|_| {
                let a = [0, 255, r.next() as u8][r.below(3)];
                [(r.next() % (u64::from(a) + 1)) as u8, 9, 9, a]
            })
            .collect();
        if r.below(6) == 0 && n > 0 {
            let i = 4 * r.below(n);
            overlay[i] = r.next() as u8;
        }
        if r.below(12) == 0 {
            overlay.push(0);
        }
        let scale = [255, 0, 128, r.next() as u8][r.below(4)];
        let (mut got, mut want) = (mask.clone(), mask.clone());
        let done = live::paint_overlay(&mut got, &overlay, scale);
        assert_eq!(
            (done, &got),
            (paint::paint_overlay(&mut want, &overlay, scale), &want)
        );
        painted[usize::from(done)] += 1;

        let (mut runs, mut left) = (Vec::new(), n);
        while left > 0 || r.below(9) == 0 {
            let take = (1 + r.below(left.max(1))).min(left.max(1)) + usize::from(r.below(40) == 0);
            left = left.saturating_sub(take);
            let a = r.next() as u8;
            let gray = if r.below(30) == 0 {
                r.next() as u8
            } else {
                (r.next() % (u64::from(a) + 1)) as u8
            };
            runs.extend((take as u32).to_le_bytes());
            runs.extend([gray, a]);
            if runs.len() > 200 {
                break;
            }
        }
        match r.below(20) {
            0 => runs.push(0),
            1 if !runs.is_empty() => {
                let i = r.below(runs.len());
                runs[i] = [0, 255][r.below(2)];
            }
            _ => {}
        }
        let (mut got, mut want) = (mask.clone(), mask);
        let done = live::paint_runs(&mut got, &runs);
        assert_eq!(
            (done, &got),
            (paint::paint_runs(&mut want, &runs), &want),
            "{runs:?}"
        );
        painted[usize::from(done)] += 1;
    }
    assert!(painted[0] > 20_000 && painted[1] > 200_000, "{painted:?}");
}

#[test]
fn a_label_is_written_as_it_was() {
    for label in 0..=255u8 {
        let want = (label != 0).then(|| (*b"lclr", vec![0, label, 0, 0, 0, 0, 0, 0]));
        assert_eq!(live::label_block(label), want);
    }
}

/// A tag that is not the number the gate reads, as the gate said it.
#[test]
fn a_cmyk_tiff_s_odd_tags_are_told_as_they_were() {
    let mut tally = [0; 2];
    for form in tiff_inputs::FORMS {
        let fields = vec![
            form.longs(256, &[2]),
            form.longs(257, &[1]),
            form.shorts(258, &[8, 8, 8, 8]),
            form.shorts(259, &[1]),
            form.shorts(262, &[5]),
            form.longs(273, &[16]),
            form.shorts(277, &[4]),
            form.longs(279, &[32]),
            form.shorts(339, &[1, 1, 1, 1]),
        ];
        tiff_inputs::awkward(
            form,
            &fields,
            &[
                258, 259, 262, 277, 278, 284, 317, 322, 323, 324, 325, 338, 339,
            ],
            |fields| {
                same_layout(&form.file(&[7; 32], &[fields]), &mut tally);
            },
        );
    }
    assert!(tally.iter().all(|n| *n > 20), "{tally:?}");
}
