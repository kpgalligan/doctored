//! The display encoding, Dodge and Burn's curves and the matrices of a profile and of file primaries in `blood/` against the
//! Rust they replaced (`common/<module>_oracle.rs`), bit for bit, under every built-in profile and one whose channels have
//! three curves. A profile's own curves and its encoder are the core's on both sides.
//!
//! `decode_changed` compares bits, so both sides are given the same three samples: no NaN in them is made alike.

use doctored_core::blood::probe_colour::{self as live, curves, Encoder, Model};
use doctored_core::icc::IccProfile;

use crate::display_encoding_oracle::{self as want, DisplayEncoding, DisplayRule};
use crate::random_bits::{bit, bits, bits64, Random, EDGES};
use crate::{
    doc_retouch_oracle as tone, float_primaries_oracle as primaries, icc_transform_oracle as icc,
};

/// The four built-in profiles, and sRGB with a gamma of its own on green and another on blue.
fn profiles() -> Vec<(Model, Encoder)> {
    let builtin = |which| {
        IccProfile::builtin_from_c(which)
            .expect("a built-in")
            .bytes()
            .to_vec()
    };
    let mut mixed = builtin(0);
    let count = u32::from_be_bytes(mixed[128..132].try_into().unwrap()) as usize;
    for (tag, gamma) in [(b"gTRC", 0x01CDu16), (b"bTRC", 0x0266)] {
        let at = (0..count)
            .map(|i| 132 + 12 * i)
            .find(|&at| &mixed[at..at + 4] == tag)
            .expect("the tag");
        let start = mixed.len() as u32;
        mixed.extend_from_slice(b"curv\0\0\0\0\0\0\0\x01");
        mixed.extend_from_slice(&gamma.to_be_bytes());
        mixed.extend_from_slice(&[0, 0]);
        mixed[at + 4..at + 8].copy_from_slice(&start.to_be_bytes());
        mixed[at + 8..at + 12].copy_from_slice(&14u32.to_be_bytes());
    }
    let length = mixed.len() as u32;
    mixed[..4].copy_from_slice(&length.to_be_bytes());
    let all: Vec<(Model, Encoder)> = (0..4)
        .map(builtin)
        .chain([mixed])
        .map(|bytes| curves(&bytes).expect("a model and an encoder"))
        .collect();
    let slopes = all[4].1.white_slope();
    assert!(
        slopes[0] != slopes[1] && slopes[1] != slopes[2],
        "{slopes:?}"
    );
    all
}

/// A float layer's component: a value of the display's range, light above white or below zero, an edge or any bits.
fn light(random: &mut Random) -> f32 {
    match random.below(10) {
        0 => EDGES[random.below(EDGES.len())],
        1 => f32::from_bits(random.next() as u32),
        2 | 3 => random.unit() * 5000.0,
        4 => -random.unit() * 3.0,
        5 => 1.0 + random.unit() * 1.0e-4,
        _ => random.unit(),
    }
}

fn pixel(random: &mut Random) -> [f32; 4] {
    std::array::from_fn(|_| light(random))
}

fn all_bits(row: &[[f32; 4]]) -> Vec<[u32; 4]> {
    row.iter().map(|p| bits(*p)).collect()
}

#[test]
fn e_and_d_match_over_every_kind_of_light() {
    let mut random = Random(3530);
    for (at, pair) in profiles().iter().enumerate() {
        let encoding = live::Display::new(&pair.0, &pair.1).unwrap();
        let oracle = DisplayEncoding::new(&pair.0, &pair.1).unwrap();
        for round in 0..3000 {
            let row: Vec<[f32; 4]> = (0..random.below(200)).map(|_| pixel(&mut random)).collect();
            let encoded: Vec<_> = row.iter().map(|p| oracle.encode(*p)).collect();
            let decoded: Vec<_> = row.iter().map(|p| oracle.decode(*p)).collect();
            let case = format!("profile {at}, {round}");
            assert_eq!(
                all_bits(&encoding.encode(row.clone())),
                all_bits(&encoded),
                "{case}"
            );
            assert_eq!(
                all_bits(&encoding.decode(row.clone())),
                all_bits(&decoded),
                "{case}"
            );
        }
        // Every 16-bit code, and binary32's powers above white.
        let row: Vec<[f32; 4]> = (0..=65535)
            .map(|v| f64::from(v) / 65535.0)
            .map(|v| [v as f32, -v as f32, (v * 11.0).exp2() as f32, 1.0])
            .collect();
        let encoded: Vec<_> = row.iter().map(|p| oracle.encode(*p)).collect();
        assert_eq!(
            all_bits(&encoding.encode(row.clone())),
            all_bits(&encoded),
            "profile {at}"
        );
        let decoded: Vec<_> = encoded.iter().map(|p| oracle.decode(*p)).collect();
        assert_eq!(
            all_bits(&encoding.decode(encoded)),
            all_bits(&decoded),
            "profile {at}"
        );
    }
}

#[test]
fn what_an_f32_hides_of_e_d_and_the_scaled_form_matches() {
    let mut random = Random(3537);
    for _ in 0..1_000_000 {
        let [r, g, b, magnitude] = pixel(&mut random);
        let given = [
            f64::from(magnitude.abs()),
            f64::from(random.component()),
            0.05 + f64::from(random.unit()) * 3.0,
        ];
        let decoded = std::array::from_fn(|_| f64::from(random.component()) * 0.99);
        assert_eq!(
            bits64(live::display_numbers(given, [r, g, b], decoded)),
            bits64(want::numbers(given, [r, g, b], decoded)),
            "{given:?}, {r:?}, {g:?}, {b:?} from {decoded:?}"
        );
    }
}

#[test]
fn a_component_a_filter_left_alone_keeps_its_bits() {
    let mut random = Random(3531);
    let mut kept = 0;
    for (at, pair) in profiles().iter().enumerate() {
        let encoding = live::Display::new(&pair.0, &pair.1).unwrap();
        let oracle = DisplayEncoding::new(&pair.0, &pair.1).unwrap();
        for round in 0..3000 {
            let linear: Vec<[f32; 4]> = (0..1 + random.below(150))
                .map(|_| pixel(&mut random))
                .collect();
            let code: Vec<[f32; 4]> = linear.iter().map(|p| oracle.encode(*p)).collect();
            let result: Vec<[f32; 4]> = code
                .iter()
                .map(|p| {
                    p.map(|v| match random.below(4) {
                        0 | 1 => v,
                        2 => f32::from_bits(v.to_bits() ^ 1),
                        _ => light(&mut random),
                    })
                })
                .collect();
            let changed: Vec<[f32; 4]> = (0..linear.len())
                .map(|i| oracle.decode_changed(linear[i], code[i], result[i]))
                .collect();
            let got = encoding.decode_changed(&linear, &code, result.clone());
            assert_eq!(all_bits(&got), all_bits(&changed), "profile {at}, {round}");
            for ((linear, code), result) in linear.iter().zip(&code).zip(&result) {
                for c in 0..3 {
                    kept += usize::from(code[c].to_bits() == result[c].to_bits());
                }
                let each = encoding.each(*linear, *code, *result);
                let one = [
                    oracle.encode(*linear),
                    oracle.decode(*linear),
                    oracle.decode_changed(*linear, *code, *result),
                ];
                assert_eq!(each.map(bits), one.map(bits), "profile {at}: {linear:?}");
            }
        }
    }
    assert!(kept > 500_000, "{kept}");
}

#[test]
fn an_adjustments_display_forms_match() {
    let mut random = Random(3532);
    let masters: [&dyn Fn([f32; 3]) -> [f32; 3]; 5] = [
        &|c| c,
        &|c| c.map(|v| (v * 4.0).round() / 4.0),
        &|c| {
            if c[0] + c[1] + c[2] > 1.4 {
                [1.0; 3]
            } else {
                [0.0; 3]
            }
        },
        &|c| [c[1] * 1.3 - 0.1, c[2] * 0.7, c[0] + 0.25],
        &|c| [f32::NAN, f32::INFINITY, -c[2]],
    ];
    for (at, pair) in profiles().iter().enumerate() {
        let encoding = live::Display::new(&pair.0, &pair.1).unwrap();
        for round in 0..60_000 {
            let [r, g, b, _] = pixel(&mut random);
            let rgb = [r, g, b];
            let master = masters[round % masters.len()];
            for (scaled, rule) in [(false, DisplayRule::Mapped), (true, DisplayRule::Scaled)] {
                let out = want::through_display(rule, rgb, &pair.1, &pair.0, master);
                let got = live::through_display(scaled, rgb, pair, master);
                assert_eq!(bits(got), bits(out), "profile {at}, {rule:?}: {rgb:?}");
                if scaled {
                    assert_eq!(bits(encoding.scaled(rgb, master)), bits(out));
                }
            }
        }
    }
}

#[test]
fn the_display_copy_and_the_extended_sample_match() {
    let mut random = Random(3533);
    for (at, pair) in profiles().iter().enumerate() {
        for _ in 0..300 {
            let row: Vec<[f32; 4]> = (0..random.below(300)).map(|_| pixel(&mut random)).collect();
            let codes: Vec<[u16; 4]> = row
                .iter()
                .map(|p| want::display_code(&pair.1, *p))
                .collect();
            assert_eq!(live::display_codes(&pair.1, &row), codes, "profile {at}");
        }
    }
    // A NaN of binary16 is any other.
    let half = |p: [u16; 4]| p.map(|v| if v & 0x7FFF > 0x7C00 { 0x7E00 } else { v });
    let check = |row: Vec<[f32; 4]>, gain: f32| {
        let samples = row.iter().map(|p| want::extended_display_sample(*p, gain));
        // The peak goes on from what it was, and keeps no alpha.
        let peak = |from: f32| {
            let light = samples.clone().flat_map(|[r, g, b, _]| [r, g, b]);
            light.fold(from, |peak, v| peak.max(half::f16::from_bits(v).to_f32()))
        };
        for from in [f32::NEG_INFINITY, -0.0, 3.5] {
            let (got, largest) = live::extended_samples(&row, gain, from);
            assert!(
                got.into_iter().map(half).eq(samples.clone().map(half)),
                "gain {gain:?}"
            );
            assert_eq!(largest.to_bits(), peak(from).to_bits(), "gain {gain:?}");
        }
        for pixel in row.iter().take(3000) {
            let (_, largest) = live::extended_samples(&[*pixel], gain, f32::NEG_INFINITY);
            let [r, g, b, _] = want::extended_display_sample(*pixel, gain);
            let of = |v| half::f16::from_bits(v).to_f32();
            let wanted = [r, g, b]
                .map(of)
                .into_iter()
                .fold(f32::NEG_INFINITY, f32::max);
            assert_eq!(largest.to_bits(), wanted.to_bits(), "{pixel:?}");
        }
    };
    // Every tie of binary16 and the values beside it.
    let ties: Vec<[f32; 4]> = (0..0x7C00u32)
        .map(|h| half_tie(h as u16))
        .map(|v| [v, f32::from_bits(v.to_bits() + 1), -v, 1.0])
        .chain((0..0x7C00u32).map(|h| [1.0, 1.0, 1.0, half_tie(h as u16)]))
        .collect();
    check(ties, 1.0);
    for _ in 0..3000 {
        let row = (0..100).map(|_| pixel(&mut random)).collect();
        let gain = [1.0, light(&mut random)][random.below(2)];
        check(row, gain);
    }
}

/// The value halfway between a binary16 and the next.
fn half_tie(h: u16) -> f32 {
    let of = |h: u16| {
        let (exponent, fraction) = (i32::from(h >> 10), f64::from(h & 0x3FF));
        if exponent == 0 {
            fraction * 2f64.powi(-24)
        } else {
            (1024.0 + fraction) * 2f64.powi(exponent - 25)
        }
    };
    ((of(h) + of(h + 1)) / 2.0) as f32
}

#[test]
fn dodge_and_burn_match_in_both_curves_and_on_light() {
    let mut random = Random(3534);
    let exposure = |random: &mut Random| match random.below(8) {
        0 => EDGES[random.below(EDGES.len())],
        1 => [0.0, 1.0][random.below(2)],
        _ => random.unit(),
    };
    for _ in 0..200_000 {
        let e = exposure(&mut random);
        let (range, burn) = (random.below(3) as u8, random.below(2) == 0);
        let values: Vec<f32> = (0..random.below(5)).map(|_| random.component()).collect();
        let mut group = values.clone();
        tone::protected(&mut group, e, range, burn);
        let plain: Vec<u32> = values
            .iter()
            .map(|&v| bit(tone::shaped(v, e, range, burn)))
            .collect();
        let of = |protect| live::toned((e, range, burn, protect), values.clone());
        let case = format!("{values:?} at {e:?}, range {range}, burned {burn}");
        assert_eq!(
            of(false).into_iter().map(bit).collect::<Vec<_>>(),
            plain,
            "{case}"
        );
        let group: Vec<u32> = group.into_iter().map(bit).collect();
        assert_eq!(
            of(true).into_iter().map(bit).collect::<Vec<_>>(),
            group,
            "{case}, protected"
        );
    }
    for (at, pair) in profiles().iter().enumerate() {
        for round in 0..400 {
            let e = exposure(&mut random);
            let given = (e, (round % 3) as u8, round % 2 == 0, round % 4 < 2);
            let rule = live::DodgeBurn::new(given, pair);
            let (model, encoder) = (pair.0.clone(), pair.1.clone());
            let oracle =
                want::DodgeBurnLinear::new(given.0, given.1, given.2, given.3, encoder, model);
            for _ in 0..150 {
                let mut p = pixel(&mut random);
                if random.below(8) == 0 {
                    p[3] = [0.0, -0.0][random.below(2)];
                }
                let rgb = [p[0], p[1], p[2]];
                let case = format!("profile {at}, {given:?}: {p:?}");
                assert_eq!(
                    bits64(rule.target(rgb)),
                    bits64(oracle.target(rgb)),
                    "{case}"
                );
                let coverage = f64::from(random.component());
                let mixed = oracle.mixed(p, coverage);
                assert_eq!(
                    bits(rule.mixed(p, coverage)),
                    bits(mixed),
                    "{case} by {coverage}"
                );
            }
        }
    }
}

/// A coordinate, a published one more often than any.
fn chromaticities(random: &mut Random) -> [[f32; 2]; 4] {
    let mut out = [primaries::REC709, primaries::DISPLAY_P3, primaries::BT2020][random.below(3)];
    for v in out.as_flattened_mut() {
        match random.below(20) {
            0 => *v = EDGES[random.below(EDGES.len())],
            1 => *v = f32::from_bits(random.next() as u32),
            2 => *v = random.unit(),
            3..=6 => *v += (random.unit() - 0.5) * 0.004,
            7 => *v += [0.002, -0.002, 0.001_999_9][random.below(3)],
            _ => {}
        }
    }
    if random.below(20) == 0 {
        // A line through three primaries is no basis.
        out[2] = std::array::from_fn(|k| (out[0][k] + out[1][k]) / 2.0);
    }
    out
}

fn rows(m: [[f64; 3]; 3]) -> [[u64; 3]; 3] {
    m.map(bits64)
}

#[test]
fn a_files_primaries_match_in_binary64() {
    let mut random = Random(3535);
    let (mut matched, mut converted, mut singular) = (0, 0, 0);
    for round in 0..300_000 {
        let (from, to) = (chromaticities(&mut random), chromaticities(&mut random));
        let same = primaries::matches(&from, &to);
        matched += usize::from(same);
        assert_eq!(
            doctored_core::float_primaries::matches(&from, &to),
            same,
            "{round}: {from:?}, {to:?}"
        );
        let made = primaries::rgb_to_xyz(&from).map(|(m, white)| (rows(m), bits64(white)));
        let got = live::rgb_to_xyz(&from).map(|(m, white)| (rows(m), bits64(white)));
        assert_eq!(got, made, "{round}: {from:?}");
        let row = primaries::luminance_row(&from).map(bits64);
        assert_eq!(
            doctored_core::float_primaries::luminance_row(&from).map(bits64),
            row
        );
        let matrix = primaries::conversion(&from, &to).map(rows);
        converted += usize::from(matrix.is_some());
        singular += usize::from(matrix.is_none());
        let got = doctored_core::float_primaries::conversion(&from, &to).map(rows);
        assert_eq!(got, matrix, "{round}: {from:?} to {to:?}");
    }
    assert!(
        matched > 1000 && converted > 100_000 && singular > 10_000,
        "{matched}, {converted}, {singular}"
    );
}

#[test]
fn a_profiles_matrix_and_its_native_primaries_match() {
    let mut random = Random(3536);
    let number = |random: &mut Random| match random.below(30) {
        0 => f64::from(EDGES[random.below(EDGES.len())]),
        1 => f64::from_bits(random.next()),
        2 => 0.0,
        _ => f64::from(random.unit()) * 2.0 - 0.7,
    };
    let (mut inverted, mut refused) = (0, 0);
    let profiles = profiles();
    for round in 0..300_000 {
        let mut m: [[f64; 3]; 3] =
            std::array::from_fn(|_| std::array::from_fn(|_| number(&mut random)));
        if random.below(10) == 0 {
            m[2] = std::array::from_fn(|k| m[0][k] - 2.0 * m[1][k]);
        }
        let inverse = icc::invert(m).map(rows);
        inverted += usize::from(inverse.is_some());
        refused += usize::from(inverse.is_none());
        assert_eq!(live::invert(m).map(rows), inverse, "{round}: {m:?}");
        let (model, _) = &profiles[round % profiles.len()];
        let columns = model.columns();
        let rgb = std::array::from_fn(|_| number(&mut random) * [1.0, 5000.0][round % 2]);
        let pcs = icc::linear_to_pcs(&columns, rgb);
        assert_eq!(
            bits64(model.linear_to_pcs(rgb)),
            bits64(pcs),
            "{round}: {rgb:?}"
        );
        let native = primaries::of_model(&columns, m).map(bits);
        assert_eq!(model.primaries(m).map(bits), native, "{round}: {m:?}");
    }
    assert!(
        inverted > 100_000 && refused > 10_000,
        "{inverted}, {refused}"
    );
}
