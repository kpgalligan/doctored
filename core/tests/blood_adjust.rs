//! The adjustment kernels in `blood/adjust_*.blood`, `vibrance_law.blood` and `oklab.blood` against
//! the Rust they replaced (`common/<module>_oracle.rs`), bit for bit, over seeded settings and
//! pixels that mix codes, real values and edges. `blood_levels.rs` has Levels.

use doctored_core::blood::probe::adjust as live;

use crate::random_bits::{bit, bits, Random, EDGES};
use crate::{
    adjust_color_balance_oracle, adjust_color_oracle, adjust_hue_saturation_oracle,
    adjust_math_oracle, adjust_mix_oracle, adjust_replace_color_oracle, adjust_tone_oracle,
    adjust_white_balance_oracle, oklab_oracle,
};

/// A slider in `[lo, hi]`: an end, 0, a whole hundredth or any value.
fn slider(random: &mut Random, lo: f32, hi: f32) -> f32 {
    match random.below(8) {
        0 => lo,
        1 => hi,
        2 | 3 => 0.0f32.clamp(lo, hi),
        4 | 5 => {
            let steps = ((hi - lo) * 100.0) as usize;
            lo + random.below(steps + 1) as f32 / 100.0
        }
        _ => lo + (hi - lo) * random.unit(),
    }
}

/// [`bits`] in f64, every NaN as one.
fn wide(v: [f64; 3]) -> [u64; 3] {
    v.map(|v| if v.is_nan() { f64::NAN } else { v }.to_bits())
}

fn triple(random: &mut Random) -> [f64; 3] {
    random.components::<3>().map(f64::from)
}

fn codes(random: &mut Random) -> [u8; 3] {
    std::array::from_fn(|_| random.next() as u8)
}

#[test]
fn the_shared_pixel_math_matches() {
    let mut random = Random(50);
    let drawn = (0..200_000).map(|_| random.component());
    let codes = (0..=65535u32).map(|c| c as f32 / 65535.0);
    for v in codes.chain(EDGES).chain(drawn) {
        let (got, want) = (
            live::srgb_to_linear(v),
            adjust_math_oracle::srgb_to_linear(v),
        );
        assert_eq!(bit(got), bit(want), "{v:?}");
        let (got, want) = (
            live::linear_to_srgb(v),
            adjust_math_oracle::linear_to_srgb(v),
        );
        assert_eq!(bit(got), bit(want), "{v:?}");
    }
    let mut random = Random(51);
    for _ in 0..200_000 {
        let rgb: [f32; 3] = random.components();
        let (level, levels) = (random.component(), 2 + random.below(63) as u32);
        assert_eq!(bit(live::luma(rgb)), bit(adjust_math_oracle::luma(rgb)));
        assert_eq!(
            bits(live::rgb_to_hsl(rgb)),
            bits(adjust_math_oracle::rgb_to_hsl(rgb)),
            "{rgb:?}"
        );
        let hsl = [rgb[0] * 720.0 - 360.0, rgb[1], rgb[2]];
        assert_eq!(
            bits(live::hsl_to_rgb(hsl)),
            bits(adjust_math_oracle::hsl_to_rgb(hsl)),
            "{hsl:?}"
        );
        for top in [1, 255, 65535] {
            assert_eq!(
                bit(live::threshold(rgb, level, top)),
                bit(adjust_math_oracle::threshold(rgb, level, top)),
                "{rgb:?} at {level:?} of {top}"
            );
            assert_eq!(
                bit(live::posterize(rgb[0], levels, top)),
                bit(adjust_math_oracle::posterize(rgb[0], levels, top)),
                "{:?} to {levels} of {top}",
                rgb[0]
            );
        }
        let (got, want) = (live::decompose(rgb), adjust_math_oracle::decompose(rgb));
        assert_eq!(
            (got.primary, got.secondary),
            (want.primary, want.secondary),
            "{rgb:?}"
        );
        assert_eq!(
            bits([got.neutral, got.primary_amount, got.secondary_amount]),
            bits([want.neutral, want.primary_amount, want.secondary_amount]),
            "{rgb:?}"
        );
        assert_eq!(
            bits(live::linear_to_oklab(rgb)),
            bits(oklab_oracle::linear_to_oklab(rgb)),
            "{rgb:?}"
        );
        assert_eq!(
            bits(live::oklab_to_linear(rgb)),
            bits(oklab_oracle::oklab_to_linear(rgb)),
            "{rgb:?}"
        );
    }
}

#[test]
fn vibrance_matches_in_every_stage() {
    let mut random = Random(52);
    for _ in 0..3_000 {
        let (v, s) = (
            slider(&mut random, -1.0, 1.0),
            slider(&mut random, -1.0, 1.0),
        );
        let (got, want) = (
            live::Vibrance::new(v, s),
            adjust_color_oracle::Vibrance::new(v, s),
        );
        assert_eq!(got.is_identity(), want.is_identity());
        for _ in 0..60 {
            let rgb: [f32; 3] = random.components();
            let case = format!("{v:?} {s:?} on {rgb:?}");
            assert_eq!(bits(got.apply(rgb)), bits(want.apply(rgb)), "{case}");
            assert_eq!(
                bits(got.vibrance_srgb(rgb)),
                bits(want.vibrance_srgb(rgb)),
                "{case}"
            );
            assert_eq!(
                bits(got.vibrance_linear(rgb)),
                bits(want.vibrance_linear(rgb)),
                "{case}"
            );
            assert_eq!(
                bits(got.saturation_linear(rgb)),
                bits(want.saturation_linear(rgb)),
                "{case}"
            );
        }
    }
}

#[test]
fn color_balance_matches_at_every_depth() {
    let mut random = Random(53);
    for round in 0..3_000 {
        let mut amounts = [[0.0; 3]; 3];
        for v in amounts.as_flattened_mut() {
            *v = f64::from(slider(&mut random, -1.0, 1.0));
        }
        let preserve = round % 2 == 0;
        let got = live::ColorBalance::new(amounts, preserve);
        let want = adjust_color_balance_oracle::ColorBalance::new(amounts, preserve);
        assert_eq!(got.is_identity(), want.is_identity());
        for _ in 0..60 {
            let rgb: [f32; 3] = random.components();
            let case = format!("{amounts:?} {preserve} on {rgb:?}");
            assert_eq!(bits(got.apply(rgb)), bits(want.apply(rgb)), "{case}");
            assert_eq!(
                bits(got.apply_float(rgb)),
                bits(want.apply_float(rgb)),
                "float {case}"
            );
        }
        let (n, d) = (random.next() as i64 >> 34, 1 + random.below(100_000) as i64);
        assert_eq!(
            live::round_ratio(n, d),
            adjust_color_balance_oracle::round_ratio(n, d)
        );
    }
}

#[test]
fn white_balance_matches() {
    let mut random = Random(54);
    let seams = [1667.0, 2222.0, 4000.0, 6504.0, 7000.0, 25000.0];
    for round in 0..20_000 {
        let temperature = match round % 3 {
            0 => seams[random.below(6)] + random.below(5) as f32 - 2.0,
            _ => slider(&mut random, 1667.0, 25000.0),
        };
        let tint = slider(&mut random, -150.0, 150.0);
        let got = live::WhiteBalance::new(temperature, tint);
        let want = adjust_white_balance_oracle::WhiteBalance::new(temperature, tint);
        let case = format!("{temperature} K, tint {tint}");
        assert_eq!(got.is_identity(), want.is_identity(), "{case}");
        for _ in 0..6 {
            let rgb: [f32; 3] = random.components();
            assert_eq!(
                bits(got.apply(rgb)),
                bits(want.apply(rgb)),
                "{case} {rgb:?}"
            );
            let rgb = triple(&mut random);
            assert_eq!(
                wide(got.apply_linear(rgb)),
                wide(want.apply_linear(rgb)),
                "{case} {rgb:?}"
            );
        }
        let (a, b) = (triple(&mut random), triple(&mut random));
        assert_eq!(
            live::bradford(a, b).map(wide),
            adjust_white_balance_oracle::bradford(a, b).map(wide)
        );
        let (m, n) = ([a, b, triple(&mut random)], [b, triple(&mut random), a]);
        assert_eq!(
            live::mat_mul(m, n).map(wide),
            adjust_white_balance_oracle::mat_mul(m, n).map(wide)
        );
        assert_eq!(
            wide(live::mat_vec(m, b)),
            wide(adjust_white_balance_oracle::mat_vec(m, b))
        );
    }
}

#[test]
fn exposure_and_shadows_highlights_match() {
    let mut random = Random(55);
    for _ in 0..4_000 {
        let (stops, offset, gamma) = (
            slider(&mut random, -20.0, 20.0),
            slider(&mut random, -0.5, 0.5),
            slider(&mut random, 0.01, 9.99),
        );
        let got = live::Exposure::new(stops, offset, gamma);
        let want = adjust_tone_oracle::Exposure::new(stops, offset, gamma);
        let numbers = [
            slider(&mut random, -0.5, 1.0),
            slider(&mut random, 0.01, 1.0),
            slider(&mut random, -0.5, 1.0),
            slider(&mut random, 0.01, 1.0),
            30.0,
            slider(&mut random, -1.0, 1.0),
            slider(&mut random, -1.0, 1.0),
        ];
        let tone = live::ShadowsHighlights::new(numbers);
        let reference = adjust_tone_oracle::ShadowsHighlights::new(numbers);
        for _ in 0..50 {
            let (rgb, guide) = (random.components::<3>(), random.component());
            let case = format!("{stops} {offset} {gamma} on {rgb:?}");
            assert_eq!(bits(got.apply(rgb)), bits(want.apply(rgb)), "{case}");
            let linear = triple(&mut random);
            assert_eq!(
                wide(got.apply_linear(linear)),
                wide(want.apply_linear(linear)),
                "{case} {linear:?}"
            );
            let case = format!("{numbers:?} on {rgb:?} at {guide:?}");
            assert_eq!(
                bits(tone.apply(rgb, guide)),
                bits(reference.apply(rgb, guide)),
                "{case}"
            );
            assert_eq!(
                bits(tone.apply_float(rgb, guide)),
                bits(reference.apply_float(rgb, guide)),
                "float {case}"
            );
        }
    }
}

#[test]
fn black_and_white_matches_in_its_three_forms() {
    let mut random = Random(56);
    for round in 0..4_000 {
        let weights = std::array::from_fn(|_| slider(&mut random, -2.0, 3.0));
        let (tint, color) = (round % 4 != 0, codes(&mut random));
        let mut got = live::BlackAndWhite::new(weights, tint, color);
        let mut want = adjust_mix_oracle::BlackAndWhite::new(weights, tint, color);
        for form in ["8-bit", "16-bit"] {
            for _ in 0..40 {
                let rgb: [f32; 3] = random.components();
                let case = format!("{form} {weights:?} {tint} {color:?} on {rgb:?}");
                assert_eq!(bits(got.apply(rgb)), bits(want.apply(rgb)), "{case}");
                assert_eq!(
                    bits(got.apply_float(rgb)),
                    bits(want.apply_float(rgb)),
                    "float {case}"
                );
                assert_eq!(
                    bit(got.gray_unclamped(rgb)),
                    bit(want.gray_unclamped(rgb)),
                    "{case}"
                );
            }
            got.use_precision();
            want.use_precision();
        }
    }
}

#[test]
fn photo_filter_matches() {
    let mut random = Random(57);
    for round in 0..100_000 {
        let (color, density) = (random.components(), slider(&mut random, 0.0, 1.0));
        let got = live::PhotoFilter::new(color, density, round % 3 > 0);
        let want = adjust_mix_oracle::PhotoFilter::new(color, density, round % 3 > 0);
        let (xyz, ratio) = (triple(&mut random), triple(&mut random));
        assert_eq!(
            wide(got.multiply_xyz(xyz, ratio)),
            wide(want.multiply_xyz(xyz, ratio))
        );
        assert_eq!(
            wide(got.filter_native_xyz(xyz, ratio)),
            wide(want.filter_native_xyz(xyz, ratio)),
            "{xyz:?} {ratio:?}"
        );
        let (a, b) = (random.components(), random.components());
        assert_eq!(
            bits(got.preserve_encoded(a, b)),
            bits(want.preserve_encoded(a, b)),
            "{a:?} {b:?}"
        );
        let (a, b) = (codes(&mut random), codes(&mut random));
        assert_eq!(
            got.preserve_codes(a, b),
            want.preserve_codes(a, b),
            "{a:?} {b:?}"
        );
    }
}

#[test]
fn channel_mixer_selective_color_and_brightness_contrast_match() {
    let mut random = Random(58);
    for round in 0..20_000 {
        let mut rows = [[0.0; 4]; 3];
        for v in rows.as_flattened_mut() {
            *v = f64::from(slider(&mut random, -2.0, 2.0));
        }
        let mixer = live::ChannelMixer::new(rows);
        let mixer_oracle = adjust_mix_oracle::ChannelMixer::new(rows);
        let mut ranges = [[0.0; 4]; 9];
        for v in ranges.as_flattened_mut() {
            *v = slider(&mut random, -1.0, 1.0);
        }
        let selective = live::SelectiveColor::new(ranges, round % 2 == 0);
        let selective_oracle = adjust_mix_oracle::SelectiveColor::new(ranges, round % 2 == 0);
        for _ in 0..8 {
            let rgb: [f32; 3] = random.components();
            assert_eq!(bits(mixer.apply(rgb)), bits(mixer_oracle.apply(rgb)));
            assert_eq!(
                bits(mixer.apply_float(rgb)),
                bits(mixer_oracle.apply_float(rgb))
            );
            let case = format!("{ranges:?} on {rgb:?}");
            assert_eq!(
                bits(selective.apply(rgb)),
                bits(selective_oracle.apply(rgb)),
                "{case}"
            );
            let (weights, ink) = (selective.weights(rgb), random.components());
            assert_eq!(bits(weights), bits(selective_oracle.weights(rgb)), "{case}");
            assert_eq!(
                bits(selective.nudged(ink, weights)),
                bits(selective_oracle.nudged(ink, weights)),
                "{case} ink {ink:?}"
            );
            let [a, b] = [
                slider(&mut random, -1.0, 1.0),
                slider(&mut random, -1.0, 1.0),
            ]
            .map(|v| (1.5 * v).exp2());
            let scale = slider(&mut random, 0.0, 2.0);
            assert_eq!(
                bits(live::brightness_contrast_modern(rgb, a, b, scale)),
                bits(adjust_mix_oracle::brightness_contrast_modern(
                    rgb, a, b, scale
                )),
                "{rgb:?} {a} {b} {scale}"
            );
            assert_eq!(
                bits(live::brightness_contrast_saturation(rgb, a - 1.0, b, scale)),
                bits(adjust_mix_oracle::brightness_contrast_saturation(
                    rgb,
                    a - 1.0,
                    b,
                    scale
                )),
                "{rgb:?} {a} {b} {scale}"
            );
        }
        let value = f64::from(random.component());
        assert_eq!(
            bit(live::truncate_1024(value)),
            bit(adjust_mix_oracle::truncate_1024(value))
        );
    }
}

type HuePair = (
    live::HueSaturation,
    adjust_hue_saturation_oracle::HueSaturation,
    String,
);

/// One op both ways: a third Colorize, half with bands, and often a single slider moved.
fn hue_saturation(random: &mut Random) -> HuePair {
    let mut master = [
        slider(random, -180.0, 180.0),
        slider(random, -1.0, 1.0),
        slider(random, -1.0, 1.0),
    ];
    if random.below(2) == 0 {
        let kept = random.below(3);
        for (i, v) in master.iter_mut().enumerate() {
            if i != kept {
                *v = 0.0;
            }
        }
    }
    let colorize = (random.below(3) == 0).then(|| {
        [
            slider(random, 0.0, 359.99),
            slider(random, 0.0, 1.0),
            slider(random, -1.0, 1.0),
        ]
    });
    let banded = random.below(2) == 0;
    let bands = std::array::from_fn(|i| {
        let mut band = [0.0, 0.0, 0.0, 60.0 * i as f32, 15.0, 30.0];
        if banded && random.below(2) == 0 {
            band = [
                slider(random, -180.0, 180.0),
                slider(random, -1.0, 1.0),
                slider(random, -1.0, 1.0),
                slider(random, 0.0, 359.99),
                slider(random, 0.0, 180.0),
                slider(random, 0.0, 180.0),
            ];
        }
        band
    });
    (
        live::HueSaturation::new(master, colorize, bands),
        adjust_hue_saturation_oracle::HueSaturation::new(master, colorize, bands),
        format!("{master:?} {colorize:?} {bands:?}"),
    )
}

#[test]
fn hue_saturation_matches_with_its_bands_and_colorize() {
    let mut random = Random(59);
    for _ in 0..1_500 {
        let (got, want, case) = hue_saturation(&mut random);
        assert_eq!(got.is_identity(), want.is_identity(), "{case}");
        assert!(
            got.table()
                .iter()
                .map(|v| bit(*v))
                .eq(want.table().iter().map(|v| bit(*v))),
            "table of {case}"
        );
        // Its room counts in a CMYK layer and in the parse memo.
        assert_eq!(got.table().capacity(), want.table().capacity(), "{case}");
        for _ in 0..100 {
            let rgb: [f32; 3] = random.components();
            assert_eq!(
                bits(got.apply(rgb)),
                bits(want.apply(rgb)),
                "{case} on {rgb:?}"
            );
            assert_eq!(
                got.apply_float(rgb).map(bits),
                want.apply_float(rgb).map(bits),
                "float {case} on {rgb:?}"
            );
        }
    }
}

#[test]
fn replace_color_matches() {
    let mut random = Random(60);
    for _ in 0..1_500 {
        let (edit, edit_oracle, case) = hue_saturation(&mut random);
        let count = 1 + random.below(8);
        let colors: Vec<[f32; 3]> = (0..count)
            .map(|_| codes(&mut random).map(f32::from))
            .collect();
        let fuzziness = slider(&mut random, 0.0, 200.0);
        let got = live::ReplaceColor::new(colors.clone(), fuzziness, edit);
        let want =
            adjust_replace_color_oracle::ReplaceColor::new(colors.clone(), fuzziness, edit_oracle);
        for i in 0..60 {
            // One in three is a listed colour, or close to it.
            let mut rgb: [f32; 3] = random.components();
            if i % 3 == 0 {
                rgb = colors[random.below(count)].map(|c| (c + random.below(3) as f32) / 255.0);
            }
            let case = format!("{colors:?} within {fuzziness} of {rgb:?}, {case}");
            assert_eq!(bit(got.weight(rgb)), bit(want.weight(rgb)), "{case}");
            assert_eq!(bits(got.apply(rgb)), bits(want.apply(rgb)), "{case}");
        }
        let distance = random.component() * 255.0;
        assert_eq!(
            bit(live::falloff(distance, fuzziness)),
            bit(adjust_replace_color_oracle::falloff(distance, fuzziness))
        );
    }
}
