//! The compositing kernels beside `blend.blood` against the Rust they replaced, bit for bit: the
//! special Fills, Fade, the opacity byte, the clip unit, CMYK compositing and the spot overprint
//! (`common/<module>_oracle.rs`), over seeded pixels that mix codes, real values and edges.

use doctored_core::blood::probe::blend::{self as blend, BlendMode, Table};
use doctored_core::blood::probe::composite as live;
use doctored_core::blood::probe::composite::{clip_unit, cmyk, opacity};
use doctored_core::spot_overprint as spot;

use crate::blend_oracle;
use crate::clip_unit_oracle as clip_oracle;
use crate::cmyk_composite_oracle as cmyk_oracle;
use crate::fade_oracle;
use crate::opacity_byte_oracle as opacity_oracle;
use crate::random_bits::{bit, bits, Random, EDGES};
use crate::spot_overprint_oracle as spot_oracle;
use crate::{blend_fill_oracle, blend_float_oracle, lab_blend_replaced_oracle};

fn modes() -> impl Iterator<Item = BlendMode> {
    (0..=27).map(|code| BlendMode::from_c(code).unwrap())
}

fn position(random: &mut Random) -> (i64, i64) {
    (random.next() as i64 >> 40, random.next() as i64 >> 40)
}

#[test]
fn every_special_fill_matches() {
    let mut random = Random(40);
    let grids = (
        lab_blend_replaced_oracle::LabGrid::Eight,
        lab_blend_replaced_oracle::LabGrid::Sixteen,
    );
    let mut special = 0;
    for mode in modes() {
        let fills = EDGES.into_iter().chain((0..60).map(|n| n as f32 / 59.0));
        for fill in fills.collect::<Vec<_>>() {
            for (got, want) in [
                (
                    live::fill_blend(mode, fill, false),
                    blend_fill_oracle::fill_blend(mode, fill, false),
                ),
                (
                    live::fill_blend(mode, fill, true),
                    blend_fill_oracle::fill_blend(mode, fill, true),
                ),
                (
                    live::fill_blend_byte(mode, fill, true),
                    blend_fill_oracle::fill_blend_byte(mode, fill, true),
                ),
                (
                    live::fill_blend_byte(mode, fill, false),
                    blend_fill_oracle::fill_blend_byte(mode, fill, false),
                ),
                (
                    live::FillBlend::special(mode, fill, Table::Lab8),
                    lab_blend_replaced_oracle::lab_fill_blend(mode, fill, grids.0),
                ),
                (
                    live::FillBlend::special(mode, fill, Table::Lab16),
                    lab_blend_replaced_oracle::lab_fill_blend(mode, fill, grids.1),
                ),
            ] {
                assert_eq!(got.is_some(), want.is_some(), "{mode:?} at {fill:?}");
                let Some((got, want)) = got.zip(want) else {
                    continue;
                };
                special += 1;
                for _ in 0..60 {
                    let (px, cs) = (random.components::<4>(), random.components::<3>());
                    let sa = random.component();
                    let (mut a, mut b) = (px, px);
                    got.composite(&mut a, &cs, sa);
                    want.composite(&mut b, &cs, sa);
                    assert_eq!(
                        bits(a),
                        bits(b),
                        "{mode:?} at {fill:?}: {px:?} {cs:?} {sa:?}"
                    );
                }
            }
        }
    }
    assert!(special > 1_000, "only {special} fills were special");
}

#[test]
fn a_faded_pixel_matches_in_every_mode() {
    let mut random = Random(41);
    let mut kinds = vec![(
        live::FadeBlend::Replace,
        fade_oracle::FadeBlend::Replace,
        "Replace".to_string(),
    )];
    for mode in modes() {
        kinds.push((
            live::FadeBlend::Mode(blend::blend_kind(mode)),
            fade_oracle::FadeBlend::Mode(blend_oracle::blend_kind(mode)),
            format!("{mode:?}"),
        ));
        kinds.push((
            live::FadeBlend::Mode(blend::BlendKind::of(mode, Table::Float)),
            fade_oracle::FadeBlend::Mode(blend_float_oracle::blend_kind_at(mode, true)),
            format!("{mode:?} float"),
        ));
    }
    for (kind, reference, name) in kinds {
        for round in 0..6_000 {
            let mut before: [f32; 4] = random.components();
            let mut after: [f32; 4] = random.components();
            match round % 6 {
                0 => after = before,
                1 => after[3] = 0.0,
                2 => (before[3], after[3]) = (0.0, 0.0),
                _ => {}
            }
            let weight = [0.0, 1.0, random.unit()][round % 3];
            let (opacity, frozen, xy) = (random.component(), round % 2 == 0, position(&mut random));
            let got = live::fade_pixel(before, after, &kind, weight, opacity, frozen, xy);
            let want =
                fade_oracle::fade_pixel(before, after, &reference, weight, opacity, frozen, xy);
            assert_eq!(
                bits(got),
                bits(want),
                "{name} {before:?} {after:?} {weight:?} {opacity:?}"
            );
        }
    }
}

#[test]
fn the_opacity_byte_and_the_clip_unit_match() {
    let mut random = Random(42);
    let steps = [
        (clip_unit::ClipStep::Open, clip_oracle::ClipStep::Open),
        (clip_unit::ClipStep::Settle, clip_oracle::ClipStep::Settle),
        (clip_unit::ClipStep::Close, clip_oracle::ClipStep::Close),
    ];
    let percents = (0..=1000).map(|n| n as f32 / 1000.0);
    let drawn = (0..100_000).map(|_| random.component());
    let values: Vec<f32> = percents.chain(EDGES).chain(drawn).collect();
    for (i, &v) in values.iter().enumerate() {
        let w = values[(i * 7 + 3) % values.len()];
        assert_eq!(opacity::code(v), opacity_oracle::code(v), "{v:?}");
        assert_eq!(
            bit(opacity::quantized(v)),
            bit(opacity_oracle::quantized(v)),
            "{v:?}"
        );
        for float in [false, true] {
            assert_eq!(
                bit(opacity::composite(v, float)),
                bit(opacity_oracle::composite(v, float)),
                "{v:?}"
            );
            assert_eq!(
                bit(opacity::joint(v, w, float)),
                bit(opacity_oracle::joint(v, w, float)),
                "{v:?} {w:?}"
            );
            let (got, want) = (
                clip_unit::unit_fill(v, float),
                clip_oracle::unit_fill(v, float),
            );
            assert_eq!(bits([got.0, got.1]), bits([want.0, want.1]));
        }
        for (step, reference) in steps {
            assert_eq!(
                bit(clip_unit::clip_alpha(v, w, step)),
                bit(clip_oracle::clip_alpha(v, w, reference)),
                "{v:?} {w:?}"
            );
        }
    }
    for (step, reference) in steps {
        let mut got: Vec<[f32; 5]> = (0..500).map(|_| random.components()).collect();
        // Longer and shorter than the pixels: both stop at the shorter.
        for len in [500, 420, 530] {
            let footprint: Vec<f32> = (0..len).map(|_| random.component()).collect();
            let mut want = got.clone();
            clip_unit::clip_pass(&mut got, &footprint, step);
            clip_oracle::clip_pass(&mut want, &footprint, reference);
            assert!(got.iter().zip(&want).all(|(a, b)| bits(*a) == bits(*b)));
        }
    }
}

#[test]
fn the_ink_codes_match_on_every_code() {
    for value in 0..=u16::MAX {
        assert_eq!(bit(cmyk::unit(value)), bit(cmyk_oracle::unit(value)));
        let v = f32::from(value) / 65535.0;
        assert_eq!(cmyk::code(v), cmyk_oracle::code(v), "{v:?}");
    }
    let mut random = Random(43);
    for _ in 0..100_000 {
        let pixel: [f32; 5] = random.components();
        assert_eq!(cmyk::codes(pixel), cmyk_oracle::codes(pixel), "{pixel:?}");
        assert_eq!(
            bits(cmyk::on_paper(pixel)),
            bits(cmyk_oracle::on_paper(pixel)),
            "{pixel:?}"
        );
    }
}

fn sample(random: &mut Random) -> [u16; 5] {
    let mut sample = std::array::from_fn(|_| random.next() as u16);
    if random.below(5) == 0 {
        sample[4] = [0, 65535][random.below(2)];
    }
    sample
}

#[test]
fn ink_composites_the_same_in_every_mode() {
    let mut random = Random(44);
    for mode in modes() {
        for round in 0..6_000 {
            let px: [f32; 5] = random.components();
            let src: [f32; 4] = random.components();
            let (sa, xy) = (random.component(), position(&mut random));
            let run = |edit: &dyn Fn(&mut [f32; 5])| {
                let mut out = px;
                edit(&mut out);
                bits(out)
            };
            let case = || format!("{mode:?} {px:?} {src:?} {sa:?}");
            assert_eq!(
                run(&|d| cmyk::over_mode(d, src, sa, mode, xy)),
                run(&|d| cmyk_oracle::over_mode(d, src, sa, mode, xy)),
                "{}",
                case()
            );
            assert_eq!(
                run(&|d| cmyk::over_mode_frozen(d, src, sa, mode, xy)),
                run(&|d| cmyk_oracle::over_mode_frozen(d, src, sa, mode, xy)),
                "frozen {}",
                case()
            );
            assert_eq!(
                run(&|d| cmyk::tone_mix_mode(d, src, sa, mode, xy)),
                run(&|d| cmyk_oracle::tone_mix_mode(d, src, sa, mode, xy)),
                "tone {}",
                case()
            );
            let mut after: [f32; 5] = random.components();
            match round % 5 {
                0 => after = px,
                1 => after[4] = 0.0,
                _ => {}
            }
            let (weight, frozen) = ([0.0, 1.0, random.unit()][round % 3], round % 2 == 0);
            assert_eq!(
                bits(cmyk::fade_ink(px, after, mode, weight, sa, frozen, xy)),
                bits(cmyk_oracle::fade_ink(
                    px, after, mode, weight, sa, frozen, xy
                )),
                "fade {} {after:?} {weight:?}",
                case()
            );
        }
    }
}

#[test]
fn the_unmoded_ink_steps_match() {
    let mut random = Random(45);
    for _ in 0..60_000 {
        let (px, evaluated) = (random.components::<5>(), random.components::<5>());
        let (src, t) = (random.components::<4>(), random.component());
        let (mut got, mut want) = (px, px);
        cmyk::over(&mut got, src, t);
        cmyk_oracle::over(&mut want, src, t);
        assert_eq!(bits(got), bits(want), "{px:?} {src:?} {t:?}");
        let (mut got, mut want) = (px, px);
        cmyk::gate(&mut got, evaluated, t);
        cmyk_oracle::gate(&mut want, evaluated, t);
        assert_eq!(bits(got), bits(want), "{px:?} {evaluated:?} {t:?}");
        let (before, after) = (sample(&mut random), sample(&mut random));
        assert_eq!(
            cmyk::frozen_sample(before, after),
            cmyk_oracle::frozen_sample(before, after)
        );
        let plate = random.below(4);
        assert_eq!(
            cmyk::plate_coverage(before, plate),
            cmyk_oracle::plate_coverage(before, plate)
        );
    }
    let mut got: Vec<[f32; 5]> = (0..900).map(|_| random.components()).collect();
    let mut want = got.clone();
    let run: Vec<[u16; 5]> = (0..800).map(|_| sample(&mut random)).collect();
    cmyk::over_row(&mut got, 57, &run, 0.63);
    cmyk_oracle::over_row(&mut want, 57, &run, 0.63);
    assert!(got.iter().zip(&want).all(|(a, b)| bits(*a) == bits(*b)));
}

#[test]
fn the_overprint_matches_on_every_arm() {
    let mut random = Random(46);
    for round in 0..200 {
        let n = random.below(300);
        let ink: [f32; 4] = random.components();
        let (rgb, solidity) = ([ink[0], ink[1], ink[2]], random.component());
        let short = usize::from(round % 20 == 0);

        let mut got: Vec<u8> = (0..n * 4).map(|_| random.next() as u8).collect();
        let mut want = got.clone();
        let coverage: Vec<u8> = (0..n + short).map(|_| random.next() as u8).collect();
        assert_eq!(
            spot::overprint_rgba8(&mut got, &coverage, rgb, solidity),
            spot_oracle::overprint_rgba8(&mut want, &coverage, rgb, solidity)
        );
        assert_eq!(got, want);

        let coverage: Vec<u16> = (0..n + short)
            .map(|_| random.next() as u16 & [0, 0xFFFF][random.below(2)])
            .collect();
        let mut got: Vec<u16> = (0..n * 4).map(|_| random.next() as u16).collect();
        let mut want = got.clone();
        assert_eq!(
            spot::overprint_rgba16(&mut got, &coverage, rgb, solidity),
            spot_oracle::overprint_rgba16(&mut want, &coverage, rgb, solidity)
        );
        assert_eq!(got, want);

        let mut got: Vec<f32> = (0..n * 4).map(|_| random.component()).collect();
        let mut want = got.clone();
        assert_eq!(
            spot::overprint_rgba32f(&mut got, &coverage, rgb, solidity),
            spot_oracle::overprint_rgba32f(&mut want, &coverage, rgb, solidity)
        );
        assert!(got.iter().zip(&want).all(|(a, b)| bit(*a) == bit(*b)));

        let mut got: Vec<[u16; 5]> = (0..n).map(|_| sample(&mut random)).collect();
        let mut want = got.clone();
        assert_eq!(
            spot::overprint_cmyka16(&mut got, &coverage, ink, solidity),
            spot_oracle::overprint_cmyka16(&mut want, &coverage, ink, solidity)
        );
        assert_eq!(got, want);
    }
}
