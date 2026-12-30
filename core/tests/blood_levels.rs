//! `blood/adjust_levels.blood` and the toe in `blood/adjust_color_balance.blood` against the Rust
//! they replaced (`common/adjust_levels_oracle.rs`), bit for bit. The powers are the system's
//! (`blood/libm.blood`), so the two must also call the same ones.

use doctored_core::blood::probe::levels as live;

use crate::adjust_levels_oracle as oracle;
use crate::random_bits::{bit, bits, Random, EDGES};

/// The five numbers of a stage, mostly ones `parse` takes, and as often codes as not.
fn params(random: &mut Random) -> [f64; 5] {
    let unit = |random: &mut Random| match random.below(8) {
        0 => 0.0,
        1 => 1.0,
        2..=4 => random.below(256) as f64 / 255.0,
        5 => f64::from(random.component()),
        _ => f64::from(random.unit()),
    };
    let (a, b) = (unit(random), unit(random));
    let gamma = match random.below(8) {
        0 => 1.0,
        1 => [0.1, 10.0, 0.099, 10.01, 2.0, f64::NAN][random.below(6)],
        2 | 3 => (10 + random.below(990)) as f64 / 100.0,
        4 | 5 => 0.1 + f64::from(random.unit()),
        _ => 1.0 + 9.0 * f64::from(random.unit()),
    };
    let input = if random.below(4) == 0 {
        [0.0, 1.0]
    } else {
        [a.min(b), a.max(b)]
    };
    [input[0], input[1], gamma, unit(random), unit(random)]
}

/// A stage both parse, or `None` when both refuse.
fn stages(params: [f64; 5]) -> Option<(live::LevelsStage, oracle::LevelsStage)> {
    let got = live::LevelsStage::from_params(params);
    let want = oracle::LevelsStage::from_params(params);
    assert_eq!(got.is_some(), want.is_some(), "{params:?}");
    got.zip(want)
}

#[test]
fn the_toe_matches() {
    let mut random = Random(20);
    let drawn: Vec<f64> = (0..20_000)
        .map(|_| 1.0 + 9.0 * f64::from(random.unit()))
        .collect();
    let steps = (0..=1000).map(|n| f64::from(n) / 100.0);
    let edges = EDGES.map(f64::from);
    for gamma in steps.chain(edges).chain(drawn) {
        let (got, want) = (live::Toe::new(gamma), oracle::Toe::new(gamma));
        assert_eq!(got.is_some(), want.is_some(), "{gamma:?}");
        let Some((got, want)) = got.zip(want) else {
            continue;
        };
        let inside = (0..40).map(|n| f64::from(n) / 300.0);
        for y in inside.chain(edges).chain([f64::from(random.unit())]) {
            assert_eq!(
                got.value(y).map(f64::to_bits),
                want.value(y).map(f64::to_bits),
                "gamma {gamma:?} at {y:?}"
            );
        }
    }
}

#[test]
fn the_curve_matches_with_and_without_a_toe() {
    let mut random = Random(21);
    for _ in 0..200_000 {
        let gamma = 0.1 + 9.9 * random.unit();
        let (t, inv) = (random.component(), 1.0 / gamma);
        let toes = (
            live::Toe::new(f64::from(gamma)),
            oracle::Toe::new(f64::from(gamma)),
        );
        for (got, want) in [
            (
                live::stage_curve(t, inv, toes.0.as_ref()),
                oracle::stage_curve(t, inv, toes.1.as_ref()),
            ),
            (
                live::stage_curve(t, inv, None),
                oracle::stage_curve(t, inv, None),
            ),
        ] {
            assert_eq!(bit(got), bit(want), "{t:?} gamma {gamma:?}");
        }
    }
}

#[test]
fn a_stage_matches_in_every_form() {
    let mut random = Random(22);
    let mut taken = 0;
    for _ in 0..4_000 {
        let params = params(&mut random);
        let Some((got, want)) = stages(params) else {
            continue;
        };
        taken += 1;
        assert_eq!(got.is_identity(), want.is_identity(), "{params:?}");
        let codes = (0..=255).map(|c| c as f32 / 255.0);
        let drawn: [f32; 32] = random.components();
        for v in codes.chain(EDGES).chain(drawn) {
            for (form, got, want) in [
                ("16-bit", got.apply(v), want.apply(v)),
                ("8-bit", got.apply8(v), want.apply8(v)),
            ] {
                assert_eq!(
                    bit(got),
                    bit(want),
                    "{form} {params:?} at {v:?}: {got:?}, not {want:?}"
                );
            }
        }
    }
    assert!(taken > 1_000, "only {taken} stages were in range");
}

#[test]
fn the_input_half_refuses_and_matches_the_same() {
    let mut random = Random(23);
    for round in 0..100_000 {
        let [black, white] = random.components();
        let gamma = if round % 2 == 0 {
            random.component()
        } else {
            0.05 + 10.0 * random.unit()
        };
        let got = live::LevelsStage::input(black, white, gamma);
        let want = oracle::LevelsStage::input(black, white, gamma);
        assert_eq!(
            got.is_some(),
            want.is_some(),
            "{black:?} {white:?} {gamma:?}"
        );
        if let Some((got, want)) = got.zip(want) {
            let v = random.component();
            assert_eq!(bit(got.apply(v)), bit(want.apply(v)));
            assert_eq!(bit(got.apply8(v)), bit(want.apply8(v)));
        }
    }
}

#[test]
fn a_whole_levels_matches_at_8_16_and_32_bits() {
    let mut random = Random(24);
    let mut taken = 0;
    while taken < 1_500 {
        // One stage in three is the identity, which both must skip.
        let mut draw = || {
            let identity = random.below(3) == 0;
            let params = params(&mut random);
            stages(if identity {
                [0.0, 1.0, 1.0, 0.0, 1.0]
            } else {
                params
            })
        };
        let (Some(r), Some(g), Some(b), Some(m)) = (draw(), draw(), draw(), draw()) else {
            continue;
        };
        taken += 1;
        let mut got = live::Levels::from_stages([r.0, g.0, b.0, m.0]);
        let mut want = oracle::Levels::from_stages([r.1, g.1, b.1], m.1);
        let pixels: Vec<[f32; 3]> = (0..200).map(|_| random.components()).collect();
        for &rgb in &pixels {
            assert_eq!(bits(got.apply(rgb)), bits(want.apply(rgb)), "8-bit {rgb:?}");
            assert_eq!(
                bits(got.apply_float(rgb)),
                bits(want.apply_float(rgb)),
                "32-bit {rgb:?}"
            );
        }
        got.use_precision();
        want.use_precision();
        for &rgb in &pixels {
            assert_eq!(
                bits(got.apply(rgb)),
                bits(want.apply(rgb)),
                "16-bit {rgb:?}"
            );
        }
    }
}
