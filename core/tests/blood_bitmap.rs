//! Bitmap mode's methods and the Gray working spaces in `blood/` against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit: every gray under every method, the halftone's sine, cosine and threshold in
//! binary64, every error a diffusion carries, the packing and the averages, and the two Gray curves over every code.

use doctored_core::blood::probe_colour::{self as live, BitmapMethod, Halftone, Rule};

use crate::bitmap_method_oracle::{
    self as want, Binarizer, DiffusionRule, HalftoneRule, Method, Screen, SpotShape, ThresholdTile,
};
use crate::blend_oracle::luma_code;
use crate::gray_working_oracle::GrayWorkingSpace;
use crate::indexed_palette_oracle::{code8, prepare};
use crate::kernel_parity::wide_bits;
use crate::random_bits::{bit64, bits64, Random, EDGES};

const SHAPES: [SpotShape; 6] = [
    SpotShape::Round,
    SpotShape::Ellipse,
    SpotShape::Line,
    SpotShape::Square,
    SpotShape::Cross,
    SpotShape::Diamond,
];

fn grays(random: &mut Random, count: usize) -> Vec<u8> {
    (0..count).map(|_| random.next() as u8).collect()
}

fn screen_of(h: &Halftone) -> Screen {
    Screen {
        frequency: h.frequency,
        angle: h.angle,
        shape: SHAPES[h.shape],
        ppi: h.ppi,
    }
}

fn rule_of(h: &Halftone) -> HalftoneRule {
    HalftoneRule {
        area: h.area,
        turn: h.turn,
        centred: h.centred,
    }
}

/// A number a request may hold, or any at all.
fn number(random: &mut Random, most: f64) -> f64 {
    match random.below(12) {
        0 => f64::from(EDGES[random.below(EDGES.len())]),
        1 => f64::from_bits(random.next()),
        2..=6 => (random.below(most as usize * 4) as f64) / 4.0,
        _ => f64::from(random.unit()) * most,
    }
}

fn halftone(random: &mut Random) -> Halftone {
    let ppi = number(random, 1200.0);
    Halftone {
        frequency: number(random, 999.0),
        angle: number(random, 360.0) - [0.0, 180.0][random.below(2)],
        shape: random.below(6),
        ppi: (
            ppi,
            if random.below(3) > 0 {
                ppi
            } else {
                number(random, 1200.0)
            },
        ),
        area: random.below(2) == 0,
        turn: [-1.0, 1.0][random.below(2)],
        centred: random.below(2) == 0,
    }
}

#[test]
fn every_gray_under_every_method_matches() {
    let mut random = Random(3500);
    let mut whites = 0;
    for round in 0..600 {
        let width = 1 + random.below(300);
        let height = 1 + random.below(12);
        let mut gray = grays(&mut random, width * height);
        if round % 4 == 0 {
            // Every gray at every column of a table's row.
            gray = (0..2048 * 8).map(|i| (i / 8) as u8).collect();
        }
        let width = if round % 4 == 0 { 2048 } else { width };
        let sides = [
            [1, 1],
            [0, 3],
            [3, 0],
            [random.below(40) as u32, random.below(40) as u32],
        ][random.below(4)];
        let texels = (sides[0] * sides[1]) as usize;
        // A tile may hold fewer texels than its sides say.
        let texels = [texels, texels, texels.saturating_sub(5)][random.below(3)];
        let tile = grays(&mut random, texels);
        let h = Halftone {
            area: true,
            turn: -1.0,
            centred: false,
            ..halftone(&mut random)
        };
        let (method, oracle) = match round % 5 {
            0 => (BitmapMethod::Threshold, Method::Threshold),
            1 => (BitmapMethod::Pattern, Method::Pattern),
            2 => (BitmapMethod::Diffusion, Method::Diffusion),
            3 => (BitmapMethod::Halftone(h), Method::Halftone(screen_of(&h))),
            _ => (
                BitmapMethod::Custom(sides[0], sides[1], tile.clone()),
                Method::Custom(ThresholdTile {
                    width: sides[0],
                    height: sides[1],
                    gray: tile.into(),
                }),
            ),
        };
        let mut binarizer = Binarizer::new(oracle, width as u32).unwrap();
        let mut bits = vec![9; gray.len()];
        let rows = gray.chunks(width).zip(bits.chunks_mut(width));
        for (y, (row, out)) in rows.enumerate() {
            binarizer.row(y as u32, row, out);
        }
        let got = live::binarize(&method, width as u32, &gray);
        assert_eq!(got, bits, "{round}: {method:?}, {width} wide");
        whites += bits.iter().filter(|&&b| b == 1).count();
    }
    assert!(whites > 100_000, "{whites}");
}

#[test]
fn a_screens_threshold_matches_in_binary64() {
    let mut random = Random(3501);
    let orders: Vec<Vec<f64>> = SHAPES
        .iter()
        .map(|&shape| want::spot_order(shape).unwrap())
        .collect();
    for (shape, order) in orders.iter().enumerate() {
        assert_eq!(
            wide_bits(live::spot_order(shape)),
            wide_bits(order.clone()),
            "shape {shape}"
        );
    }
    // The angles a sine joined to its cosine answers another last bit for are about one in 600.
    for round in 0..400_000 {
        let h = halftone(&mut random);
        let spots = if h.area { &orders[h.shape][..] } else { &[] };
        let (x, y) = (random.below(20_000), random.below(20_000) as u32);
        let numbers = want::halftone_numbers(&rule_of(&h), &screen_of(&h), spots, x, y);
        assert_eq!(
            bits64(h.numbers(spots, x, y)),
            bits64(numbers),
            "{round}: {h:?} at {x}, {y}"
        );
    }
    for tenth in 0..=3600 {
        for (shape, order) in orders.iter().enumerate() {
            let h = Halftone {
                frequency: 53.0,
                angle: f64::from(tenth) / 10.0,
                shape,
                ppi: (300.0, 300.0),
                area: true,
                turn: -1.0,
                centred: false,
            };
            let gray: Vec<u8> = (0..64).map(|i| (i * 4 + tenth) as u8).collect();
            let mut bits = vec![9; 64];
            let y = tenth as u32 % 97;
            want::halftone_row(&rule_of(&h), &screen_of(&h), order, y, &gray, &mut bits);
            assert_eq!(h.row(order, y, &gray), bits, "{h:?}, row {y}");
        }
    }
}

#[test]
fn every_error_a_diffusion_carries_matches() {
    const RULES: [Rule; 5] = [
        // The shipped one, Floyd–Steinberg, Jarvis, Judice and Ninke, one that reaches far ahead, and none.
        Rule {
            divisor: 4,
            taps: &[(1, 0, 2), (-1, 1, 1), (0, 1, 1)],
            serpentine: true,
            clamp: false,
            white_at: 128.0,
        },
        Rule {
            divisor: 16,
            taps: &[(1, 0, 7), (-1, 1, 3), (0, 1, 5), (1, 1, 1)],
            serpentine: false,
            clamp: true,
            white_at: 127.5,
        },
        Rule {
            divisor: 48,
            taps: &[
                (1, 0, 7),
                (2, 0, 5),
                (-2, 1, 3),
                (-1, 1, 5),
                (0, 1, 7),
                (1, 1, 5),
                (2, 1, 3),
                (-2, 2, 1),
                (-1, 2, 3),
                (0, 2, 5),
                (1, 2, 3),
                (2, 2, 1),
            ],
            serpentine: true,
            clamp: false,
            white_at: 128.0,
        },
        Rule {
            divisor: 3,
            taps: &[(9, 0, 1), (-9, 3, 2)],
            serpentine: true,
            clamp: true,
            white_at: 200.25,
        },
        Rule {
            divisor: 1,
            taps: &[],
            serpentine: false,
            clamp: false,
            white_at: 0.0,
        },
    ];
    let mut random = Random(3502);
    for round in 0..1500 {
        let rule = RULES[random.below(RULES.len())];
        let width = 1 + random.below(90);
        // The error rows may be longer or shorter than the image's.
        let line = [width, width, width + 7, width / 2 + 1][random.below(4)];
        let count = width * (1 + random.below(20));
        let gray = grays(&mut random, count);
        let oracle = DiffusionRule {
            divisor: rule.divisor,
            taps: rule.taps,
            serpentine: rule.serpentine,
            clamp: rule.clamp,
            white_at: rule.white_at,
        };
        let mut errors = want::error_rows(oracle.rows(), line).unwrap();
        let (bits, after) = live::diffuse(&rule, line, width, &gray);
        for (y, row) in gray.chunks(width).enumerate() {
            let mut out = vec![9; row.len()];
            want::diffuse_row(&oracle, &mut errors, y as u32, row, &mut out);
            let case = format!("{round}: {rule:?}, {width} wide, {line} a line, row {y}");
            assert_eq!(bits[y * width..][..row.len()], out, "{case}");
            assert_eq!(
                wide_bits(after[y].clone()),
                wide_bits(errors.concat()),
                "{case}: errors"
            );
        }
    }
}

#[test]
fn an_edited_pixel_goes_back_as_it_did() {
    let mut random = Random(3503);
    for background in [false, true] {
        for gray in 0..=255 {
            for alpha in 0..=255 {
                assert_eq!(
                    live::white_over(gray, alpha, background),
                    want::white_over(gray, alpha, background),
                    "{gray} at {alpha} over {background}"
                );
            }
        }
        let pixels: Vec<[u16; 4]> = (0..=65535)
            .flat_map(|v: u16| [(v, random.next() as u16), (random.next() as u16, v)])
            .map(|(gray, alpha)| [gray, 7, 0, alpha])
            .collect();
        let bits: Vec<u8> = pixels
            .iter()
            .map(|p| u8::from(want::white_over(code8(p[0]), code8(p[3]), background)))
            .collect();
        assert_eq!(live::white_over_row(&pixels, background), bits);
    }
}

#[test]
fn a_row_packs_and_unpacks_as_it_did() {
    let mut random = Random(3504);
    for round in 0..4000 {
        let bits: Vec<u8> = (0..random.below(70))
            .map(|_| [0, 0, 1, 255][random.below(4)])
            .collect();
        let mut got = vec![0xA5; random.below(12)];
        let mut packed = got.clone();
        want::pack_row(&bits, &mut packed);
        live::pack_row(&bits, &mut got);
        assert_eq!(got, packed, "{round}: {bits:?}");
        // Past the row's end every pixel is black.
        let count = 8 * packed.len() + 20;
        let (each, row) = live::whites(&packed, count);
        let whites: Vec<bool> = (0..count).map(|x| want::is_white(&packed, x)).collect();
        assert_eq!(each, whites, "{round}");
        assert_eq!(row.iter().map(|&b| b == 1).collect::<Vec<_>>(), whites);
        assert!(row.iter().all(|&b| b < 2));
    }
}

#[test]
fn a_size_ratio_averages_as_it_did() {
    let mut random = Random(3505);
    for round in 0..3000 {
        let size = (1 + random.below(100) as u32, 1 + random.below(60) as u32);
        let line = want::stride(size.0);
        let mut packed = grays(&mut random, line * size.1 as usize);
        if random.below(3) == 0 {
            packed.fill(0xFF);
        }
        let ratio = [random.below(17) as u32, random.below(70) as u32, u32::MAX][random.below(3)];
        let (w, h) = want::ratio_dimensions(size.0, size.1, ratio);
        // Rows and pixels past the canvas too.
        let rows = (0..h + 2).chain([u32::MAX]);
        for y in rows {
            let count = w as usize + random.below(3);
            let mut row = vec![9; count];
            want::block_average_row(&packed, size.0, size.1, ratio, y, &mut row);
            let got = live::block_average_row(&packed, size, ratio, y, count);
            assert_eq!(got, row, "{round}: {size:?} by {ratio}, row {y}");
        }
    }
}

#[test]
fn a_patterns_threshold_map_matches() {
    let mut random = Random(3506);
    let mut rgba: Vec<u8> = (0..=255u8)
        .flat_map(|v| (0..=255u8).flat_map(move |a| [v, v ^ 0x5A, 255 - v, a]))
        .collect();
    rgba.extend(grays(&mut random, 4 * 200_000));
    let gray: Vec<u8> = rgba
        .chunks(4)
        .map(|t| {
            let [r, g, b] = prepare([t[0], t[1], t[2], t[3]], false, None).unwrap_or([255; 3]);
            let wide = |c: u8| u16::from(c) * 257;
            code8(luma_code([wide(r), wide(g), wide(b), 65535]))
        })
        .collect();
    assert_eq!(live::threshold_tile(&rgba), gray);
}

#[test]
fn a_gray_spaces_two_curves_match() {
    let mut random = Random(3507);
    let any: Vec<f64> = (0..250_000)
        .flat_map(|_| [random.next(), random.next()])
        .flat_map(|v| [f64::from_bits(v), v as f64 / u64::MAX as f64])
        .chain(EDGES.map(f64::from))
        .chain((0..=65535).map(|code| f64::from(code) / 65535.0))
        .chain((0..4096).map(|i| f64::from(i) / 4095.0))
        .chain([
            0.0031308,
            0.0031308f64.next_up(),
            0.04045,
            0.04045f64.next_up(),
        ])
        .collect();
    for (at, space) in GrayWorkingSpace::ALL.into_iter().enumerate() {
        for &v in &any {
            let numbers = [space.gray(v), space.linear(v), space.exponent()];
            assert_eq!(
                live::gray_space(at, v).map(bit64),
                numbers.map(bit64),
                "{space:?} at {v:?}"
            );
        }
    }
}

#[test]
fn a_gray_pngs_samples_are_the_bytes_they_were() {
    let samples: Vec<u16> = (0..=65535).collect();
    let bytes: Vec<u8> = samples.iter().flat_map(|v| v.to_ne_bytes()).collect();
    assert_eq!(live::native_bytes(&samples), bytes);
}
