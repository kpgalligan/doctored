//! The samples of a layered export made in `blood/psd_export_planes.blood` against the Rust they replaced
//! (`common/psd_export_{encode,modes}_oracle.rs`): the matte over every 8-bit pair and a dense sweep at 16 bits, every code of each depth,
//! every channel, composite and strip of each mode, and floats with every edge.

use std::sync::Arc;

use doctored_core::blood::probe_psd_export::{self as live, Form};
use doctored_core::icc::IccProfile;
use doctored_core::pixels::RgbaImage;
use doctored_core::precision_image::PrecisionImage;

use crate::psd_export_encode_oracle as old;
use crate::psd_export_modes_oracle::{self as modes, Depth};
use crate::random_bits::{Random, EDGES};

const FORMS: [Form; 5] = [
    Form::Rgb16,
    Form::Gray { eight: false },
    Form::Gray { eight: true },
    Form::Lab { eight: false },
    Form::Lab { eight: true },
];

fn profile() -> Arc<IccProfile> {
    IccProfile::srgb()
}

fn image16(width: u32, pixels: Vec<[u16; 4]>) -> PrecisionImage {
    let height = pixels.len() as u32 / width;
    PrecisionImage::from_rgba16(width, height, pixels, profile(), None).unwrap()
}

fn image32(width: u32, pixels: Vec<[f32; 4]>) -> PrecisionImage {
    let height = pixels.len() as u32 / width;
    PrecisionImage::from_rgba32_extended(width, height, pixels, profile(), None).unwrap()
}

/// Every form's planes of a 16-bit image, and its strip rows.
fn same16(image: &PrecisionImage) {
    let size @ (w, h) = image.dimensions();
    for form in FORMS {
        for large in [false, true] {
            let want = match form {
                Form::Rgb16 => modes::channels16(image, large),
                Form::Gray { eight } => modes::channels_gray(image, Depth { eight }, large),
                Form::Lab { eight } => modes::channels_lab(image, Depth { eight }, large),
            };
            assert!(live::channels(image, form, large) == want, "{form:?}");
        }
        let want = match form {
            Form::Rgb16 => old::composite_planes16(image, w, h).map(Vec::from),
            Form::Gray { eight } => {
                modes::composite_plane_gray(image, w, h, Depth { eight }).map(|p| vec![p])
            }
            Form::Lab { eight } => modes::composite_planes_lab(image, w, h, Depth { eight }),
        };
        assert!(live::composite(image, size, form) == want, "{form:?}");
        assert!(live::composite(image, (w + 1, h), form).is_err());
    }
    for large in [false, true] {
        let want = old::flattened_planes16(image, w, h, large);
        assert!(live::flattened16(image, size, large) == want);
    }
    for eight in [false, true] {
        for y in 0..h {
            let mut want = Vec::new();
            modes::strip_row_lab(image, w, Depth { eight }, y, &mut want).unwrap();
            assert!(live::lab_strip_row(image, eight, y) == Ok(want));
        }
    }
}

#[test]
fn every_8_bit_colour_and_alpha_mattes_the_same() {
    let image = RgbaImage::from_fn(256, 256, |c, a| {
        doctored_core::pixels::Rgba([c as u8, 255 - c as u8, (c * 7) as u8, a as u8])
    });
    assert!(live::composite8(&image) == old::composite_planes8(&image));
}

#[test]
fn a_dense_sweep_of_16_bit_pairs_mattes_the_same() {
    let mut r = Random(4151);
    // Every colour at alphas about each end, each byte's code and the middle.
    let mut alphas: Vec<u16> = vec![0, 1, 2, 127, 128, 32767, 32768, 65533, 65534, 65535];
    alphas.extend((0..22).map(|_| r.next() as u16));
    for alpha in alphas {
        let pixel = |c: u32| [c as u16, 65535 - c as u16, (c as u16).rotate_left(5), alpha];
        same16(&image16(256, (0..65536).map(pixel).collect()));
    }
    // Every alpha at colours the same.
    for color in [0, 1, 128, 32896, 65534, 65535] {
        let pixel = |a: u32| [color, r.next() as u16, color ^ 1, a as u16];
        same16(&image16(256, (0..65536).map(pixel).collect()));
    }
}

#[test]
fn images_of_every_width_are_split_the_same() {
    let mut r = Random(4152);
    for _ in 0..400 {
        let width = 1 + r.below(600) as u32;
        let count = width as usize * (1 + r.below(6));
        let flat = r.below(3) == 0;
        let pixel = [r.next() as u16; 4];
        let any = |_| {
            if flat {
                pixel
            } else {
                std::array::from_fn(|_| r.next() as u16)
            }
        };
        let pixels: Vec<[u16; 4]> = (0..count).map(any).collect();
        let words = pixels.iter().flatten().flat_map(|v| v.to_be_bytes());
        assert_eq!(live::strip16(&pixels), words.collect::<Vec<_>>());
        same16(&image16(width, pixels));
    }
    // Storage of the other kind has no planes.
    let float = image32(1, vec![[0.5; 4]]);
    for form in FORMS {
        assert!(live::channels(&float, form, false).is_none());
        assert!(live::composite(&float, (1, 1), form).is_err());
    }
    let words = image16(1, vec![[5; 4]]);
    for gray in [false, true] {
        assert!(live::channels32(&words, gray).is_none());
    }
    for which in 0..3 {
        let want = match which {
            0 => modes::append_composite32(&words, 1, 1, &mut Vec::new()),
            1 => modes::append_composite_gray32(&words, 1, 1, &mut Vec::new()),
            _ => modes::append_flat32(&words, 1, 1, &mut Vec::new()),
        };
        assert_eq!(live::append32(&words, (1, 1), which, &mut Vec::new()), want);
    }
}

#[test]
fn every_code_of_a_mask_or_an_ink_is_stored_the_same() {
    let all: Vec<u16> = (0..=65535).collect();
    for eight in [false, true] {
        let depth = Depth { eight };
        let (mut plain, mut inverted) = (Vec::new(), Vec::new());
        for &v in &all {
            depth.push(&mut plain, v);
            depth.push_inverted(&mut inverted, v);
        }
        assert!(live::codes(&all, eight, false) == plain);
        assert!(live::codes(&all, eight, true) == inverted);
        let inks: Vec<[u16; 5]> = (0..65536u32)
            .map(|v| [0u32, 13, 977, 32768, 4099].map(|k| (v ^ k) as u16))
            .collect();
        assert!(live::ink_planes(&inks, eight) == modes::ink_planes(&inks, depth));
    }
    assert!(live::mask32(&all) == modes::mask_plane32(all.iter().copied()));
}

#[test]
fn composited_inks_are_stored_the_same_over_every_edge() {
    let mut r = Random(4153);
    let mut rows = Vec::new();
    for a in EDGES {
        for b in EDGES {
            rows.push([a, b, b, a, 1.0]);
            rows.push([a, 0.5, 0.25, 1.0, b]);
        }
    }
    rows.extend((0..400_000).map(|_| r.components::<5>()));
    for eight in [false, true] {
        for tiff in [false, true] {
            let want = modes::ink_composite(&rows, Depth { eight }, tiff);
            assert!(
                live::ink_composite(&rows, eight, tiff) == want,
                "{eight} {tiff}"
            );
        }
    }
}

/// What a float image may hold: finite colours to ±65504 and an alpha in [0, 1].
fn storable(pixel: [f32; 4]) -> bool {
    pixel[..3].iter().all(|v| v.abs() <= 65504.0) && (0.0..=1.0).contains(&pixel[3])
}

#[test]
fn float_images_are_split_and_matted_the_same() {
    let mut r = Random(4154);
    let mut pixels = Vec::new();
    for c in EDGES {
        for a in EDGES {
            pixels.push([c, a, 0.5, a]);
            pixels.push([c, a, -c, r.unit()]);
        }
    }
    pixels.extend((0..600_000).map(|_| r.components::<4>()));
    pixels.extend((0..600_000).map(|_| std::array::from_fn(|_| f32::from_bits(r.next() as u32))));
    pixels.retain(|p| storable(*p));
    pixels.truncate(pixels.len() / 31 * 31);
    assert!(pixels.len() > 200_000);
    let image = image32(31, pixels);
    let size @ (w, h) = image.dimensions();
    assert!(live::channels32(&image, false) == modes::channels32(&image));
    assert!(live::channels32(&image, true) == modes::channels_gray32(&image));
    for which in 0..3 {
        let (mut got, mut want) = (vec![9], vec![9]);
        live::append32(&image, size, which, &mut got).unwrap();
        match which {
            0 => modes::append_composite32(&image, w, h, &mut want).unwrap(),
            1 => modes::append_composite_gray32(&image, w, h, &mut want).unwrap(),
            _ => modes::append_flat32(&image, w, h, &mut want).unwrap(),
        }
        assert!(got == want, "{which}");
        assert!(live::append32(&image, (w, h + 1), which, &mut got).is_err());
    }
}

/// Samples no image holds, straight to the kernel. Any NaN a matte makes equals any other (which one an operation on two answers is the
/// compiler's choice); a stored sample keeps every bit, a NaN's too.
#[test]
fn a_float_run_is_the_same_over_every_bit_pattern() {
    let mut r = Random(4155);
    let mut run = Vec::new();
    for c in EDGES {
        for a in EDGES {
            run.push([c, a, 0.5, a]);
        }
    }
    run.extend((0..600_000).map(|_| std::array::from_fn(|_| f32::from_bits(r.next() as u32))));
    for component in 0..4 {
        let stored = run.iter().flat_map(|p| p[component].to_be_bytes());
        assert!(live::plane32(&run, component, false) == stored.collect::<Vec<_>>());
        let got = live::plane32(&run, component, true);
        for (pixel, got) in run.iter().zip(got.as_chunks::<4>().0) {
            let (c, a) = (f64::from(pixel[component]), f64::from(pixel[3]));
            let want = if component == 3 {
                pixel[3]
            } else {
                (c * a + (1.0 - a)) as f32
            };
            let got = f32::from_be_bytes(*got);
            let same = got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan());
            assert!(same, "{component} of {pixel:?}: {got} for {want}");
        }
    }
}
