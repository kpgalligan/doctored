//! The arithmetic of the ICC profiles in `blood/` against the Rust it replaced (`common/icc_*_oracle.rs`), as f64 and f32
//! bits: the curves, the matrices, the tables both ways, the black points, the threshold transform and the whole pipeline
//! between two profiles, for the profiles this machine has and for made ones.

use std::sync::Arc;

use doctored_core::blood::probe_icc as live;
use doctored_core::icc::IccProfile;
use doctored_core::icc_black_point as black;
use doctored_core::icc_intent::{self, ColorPipeline};
use doctored_core::icc_lut::{self, PcsEncoding, ProofProfile};
use doctored_core::icc_transform::{Curve, MatrixTrc, Transform};

use crate::blood_icc_files::INTENTS;
use crate::icc_black_point_oracle as want_black;
use crate::icc_inputs::{profile, profiles};
use crate::icc_intent_oracle as want_intent;
use crate::icc_lut_replaced_oracle as lut;
use crate::icc_oracle as icc;
use crate::icc_transform_replaced_oracle as transform;
use crate::random_bits::{bit64, bits, bits64, Random, EDGES};

/// A device value: mostly in [0, 1], on a grid point, past an end, or odd.
fn value(random: &mut Random) -> f64 {
    match random.below(8) {
        0 => f64::from(EDGES[random.below(EDGES.len())]),
        1 => random.below(9) as f64 / 8.0,
        2 => random.below(256) as f64 / 255.0,
        3 => f64::from(random.unit()) * 3.0 - 1.0,
        4 => f64::from_bits(random.next()),
        _ => (random.next() >> 11) as f64 / (1u64 << 53) as f64,
    }
}

pub fn values<const N: usize>(random: &mut Random) -> [f64; N] {
    std::array::from_fn(|_| value(random))
}

/// The profiles here and `made` made ones, each as both read it.
fn proofs(seed: u64, made: usize) -> Vec<(String, ProofProfile, lut::ProofProfile)> {
    let mut random = Random(seed);
    let mut from = profiles();
    from.extend((0..made).map(|i| (format!("made {i}"), profile(&mut random))));
    from.into_iter()
        .filter_map(|(name, bytes)| {
            let got = ProofProfile::parse(&bytes).ok();
            let want = lut::ProofProfile::parse(&bytes).ok();
            assert_eq!(got.is_some(), want.is_some(), "{name}: whether it is read");
            Some((name, got?, want?))
        })
        .collect()
}

#[test]
fn blood_runs_a_profiles_tables_as_rust_did() {
    let mut random = Random(51);
    let mut met = std::collections::BTreeMap::<&str, usize>::new();
    for (name, got, want) in proofs(52, 1_500) {
        *met.entry(want.device().name()).or_default() += 1;
        let tries = if name.starts_with("made") { 40 } else { 4_000 };
        for (intent, wanted) in INTENTS {
            for _ in 0..tries {
                let device: [f64; 4] = values(&mut random);
                let device = &device[..random.below(5)];
                let xyz = got.to_xyz(device, intent).map(bits64);
                let wants = want.to_xyz(device, wanted).map(bits64);
                assert_eq!(xyz, wants, "{name}, {intent:?}: {device:?} to XYZ");
                let xyz: [f64; 3] = match random.below(3) {
                    0 => values(&mut random),
                    1 => icc_lut::lab_to_xyz([
                        f64::from(random.unit()) * 100.0,
                        f64::from(random.unit()) * 100.0 - 50.0,
                        f64::from(random.unit()) * 100.0 - 50.0,
                    ]),
                    _ => icc_lut::D50.map(|v| v * f64::from(random.unit())),
                };
                let made = got.from_xyz(xyz, intent).map(|(v, n)| (bits64(v), n));
                let wants = want.from_xyz(xyz, wanted).map(|(v, n)| (bits64(v), n));
                assert_eq!(made, wants, "{name}, {intent:?}: {xyz:?} from XYZ");
            }
            for (table, wants) in [
                (got.to_pcs(intent), want.to_pcs(wanted)),
                (got.from_pcs(intent), want.from_pcs(wanted)),
            ] {
                assert_eq!(table.is_some(), wants.is_some(), "{name}: {intent:?}");
                let (Some(table), Some(wants)) = (table, wants) else {
                    continue;
                };
                for _ in 0..tries {
                    let input: [f64; 4] = values(&mut random);
                    let (out, wants) = (table.eval(&input), wants.eval(&input));
                    assert_eq!(bits64(out), bits64(wants), "{name}: {input:?}");
                }
            }
        }
    }
    for device in ["rgb", "cmyk", "gray"] {
        assert!(met[device] > 100, "{met:?}");
    }
}

#[test]
fn blood_finds_a_black_point_as_rust_did() {
    let mut met = [0usize; 4];
    for (name, got, want) in proofs(53, 6_000) {
        for (intent, wanted) in INTENTS {
            let source = black::proof_black_point(&got, intent);
            let wants = want_black::proof_black_point(&want, wanted);
            assert_eq!(bits64(source), bits64(wants), "{name}, {intent:?}: source");
            let out = black::proof_destination_black_point(&got, intent);
            let wants = want_black::proof_destination_black_point(&want, wanted);
            assert_eq!(
                bits64(out),
                bits64(wants),
                "{name}, {intent:?}: destination"
            );
            met[0] += usize::from(source != [0.0; 3]);
            met[1] += usize::from(out == [0.0; 3]);
            // The fit's answers: neither the source's black nor none.
            met[2] += usize::from(out != source && out != [0.0; 3]);
            met[3] += 1;
        }
    }
    assert!(met[..3].iter().all(|&n| n > 500), "{met:?}");
}

/// `L*` of a press that lifts and bends its shadows: the shapes the destination's fit is for.
#[test]
fn blood_fits_a_bent_shadow_as_rust_did() {
    use crate::icc_lut_builders::{build, tag_desc, tag_mft2};
    let mut random = Random(54);
    let mut fitted = 0;
    for round in 0..600 {
        let floor = f64::from(random.unit()) * 0.3;
        let bend = 1.0 + f64::from(random.unit()) * 3.0;
        let tint = f64::from(random.unit()) * 0.1;
        let to = move |c: &[f64]| {
            let l = floor + (1.0 - floor) * c[0].powf(bend);
            vec![l, 0.5 + tint * (1.0 - l), 0.5 - tint * l]
        };
        let tags = [
            (b"desc", tag_desc("Bent")),
            (b"A2B0", tag_mft2(3, 3, 17, &to)),
            (b"B2A0", tag_mft2(3, 3, 17, &|c| vec![c[0], c[1], c[2]])),
        ];
        let class = if round % 2 == 0 { b"prtr" } else { b"spac" };
        let bytes = build([2, 0, 0, 0], class, b"RGB ", b"Lab ", &tags);
        let got = ProofProfile::parse(&bytes).expect("a profile");
        let want = lut::ProofProfile::parse(&bytes).expect("a profile");
        for (intent, wanted) in INTENTS {
            let out = black::proof_destination_black_point(&got, intent);
            let wants = want_black::proof_destination_black_point(&want, wanted);
            assert_eq!(bits64(out), bits64(wants), "{round}, {intent:?}");
            fitted += usize::from(out != black::proof_black_point(&got, intent) && out[1] > 0.0);
        }
    }
    assert!(fitted > 300, "{fitted} fitted");
}

/// A press whose round trip bows away from straight by a hair more each time, past the 4 L* that are still straight.
#[test]
fn blood_calls_a_ramp_straight_where_rust_did() {
    use crate::icc_lut_builders::{build, tag_desc, tag_mft2};
    let mut kept = [0usize; 2];
    for step in 0..1_250 {
        let bow = 0.015 + f64::from(step) * 2e-5;
        let to = move |c: &[f64]| {
            let l = 0.02 + 0.98 * c[0] + 4.0 * bow * c[0] * (1.0 - c[0]);
            vec![l, 0.5, 0.5]
        };
        let tags = [
            (b"desc", tag_desc("Bowed")),
            (b"A2B0", tag_mft2(3, 3, 17, &to)),
            (b"B2A0", tag_mft2(3, 3, 17, &|c| vec![c[0], c[1], c[2]])),
        ];
        let bytes = build([2, 0, 0, 0], b"spac", b"RGB ", b"Lab ", &tags);
        let got = ProofProfile::parse(&bytes).expect("a profile");
        let want = lut::ProofProfile::parse(&bytes).expect("a profile");
        let (intent, wanted) = INTENTS[1];
        let out = black::proof_destination_black_point(&got, intent);
        let wants = want_black::proof_destination_black_point(&want, wanted);
        assert_eq!(bits64(out), bits64(wants), "bowed by {bow}");
        // A straight ramp keeps the source's black, to a rounding.
        let source = black::proof_black_point(&got, intent);
        kept[usize::from((out[1] - source[1]).abs() < 1e-9)] += 1;
    }
    assert!(kept.iter().all(|&n| n > 100), "{kept:?}");
}

#[test]
fn blood_turns_a_pcs_triple_as_rust_did() {
    let mut random = Random(55);
    let encodings = [
        (PcsEncoding::LabModern, lut::PcsEncoding::LabModern),
        (PcsEncoding::LabLegacy16, lut::PcsEncoding::LabLegacy16),
        (PcsEncoding::Xyz, lut::PcsEncoding::Xyz),
    ];
    for _ in 0..400_000 {
        let v: [f64; 3] = match random.below(3) {
            0 => std::array::from_fn(|_| f64::from(random.unit()) * 300.0 - 130.0),
            _ => values(&mut random),
        };
        for (got, want) in encodings {
            assert_eq!(bits64(got.decode(v)), bits64(want.decode(v)), "{v:?}");
            assert_eq!(bits64(got.encode(v)), bits64(want.encode(v)), "{v:?}");
        }
        let w: [f64; 3] = values(&mut random);
        let (got, want) = (icc_lut::delta_e76(v, w), lut::delta_e76(v, w));
        assert_eq!(bit64(got), bit64(want), "{v:?} and {w:?}");
        let near = |random: &mut Random, v: f64| match random.below(3) {
            0 => v,
            1 => v - 1e-9 * f64::from(random.unit()) * 2.0,
            _ => v * f64::from(random.unit()),
        };
        let source = match random.below(3) {
            0 => w,
            _ => icc_lut::D50.map(|v| near(&mut random, v)),
        };
        let flat = |terms: [(f64, f64); 3]| terms.map(|(a, b)| (bit64(a), bit64(b)));
        let got = flat(icc_intent::bpc_terms(source, v));
        assert_eq!(got, flat(want_intent::bpc_terms(source, v)), "{source:?}");
    }
}

/// A curve of any variant, whole or with parameters no file is parsed to.
pub fn curve(random: &mut Random) -> (Curve, transform::Curve) {
    let sound = random.below(3) > 0;
    let near = [
        2.4,
        1.0 / 1.055,
        0.055 / 1.055,
        1.0 / 12.92,
        0.04045,
        0.0,
        0.0,
    ];
    let parameter = |random: &mut Random, i: usize| match (sound, random.below(4)) {
        (true, 0) => near[i] + (f64::from(random.unit()) - 0.5) * 4e-3,
        (true, 1) if i != 0 && i != 1 => 0.0,
        (true, _) => near[i],
        (false, 0) => value(random),
        (false, _) => f64::from(random.unit()) * 4.0 - 1.0,
    };
    match random.below(8) {
        0 => (Curve::Identity, transform::Curve::Identity),
        1 | 2 => {
            let g = match random.below(4) {
                0 => [1.0, 0.5, 2.0, 3.0, 1.8, 2.2, 2.4][random.below(7)],
                1 => value(random),
                _ => f64::from(random.unit()) * 4.0,
            };
            (Curve::Gamma(g), transform::Curve::Gamma(g))
        }
        3 | 4 => {
            let count = [0, 1, 2, 3, 5, 256, 1024][random.below(7)];
            let shape = random.below(3);
            let mut table: Vec<u16> = (0..count)
                .map(|i| match shape {
                    0 => ((65535 * i * 2 + count - 1) / (2 * (count - 1)).max(1)) as u16,
                    _ => random.next() as u16,
                })
                .collect();
            if shape == 1 {
                table.sort_unstable();
            }
            (
                Curve::Sampled(table.clone()),
                transform::Curve::Sampled(table),
            )
        }
        _ => {
            let kind = random.below(5 + usize::from(!sound)) as u8;
            let [g, a, b, c, d, e, f] = std::array::from_fn(|i| parameter(random, i));
            (
                Curve::Para {
                    kind,
                    g,
                    a,
                    b,
                    c,
                    d,
                    e,
                    f,
                },
                transform::Curve::Para {
                    kind,
                    g,
                    a,
                    b,
                    c,
                    d,
                    e,
                    f,
                },
            )
        }
    }
}

#[test]
fn blood_evaluates_a_curve_as_rust_did() {
    let mut random = Random(56);
    for round in 0..60_000 {
        let (got, want) = curve(&mut random);
        for _ in 0..40 {
            let x = value(&mut random);
            let wants = [want.eval(x), want.raw_eval(x)];
            assert_eq!(
                bits64(live::evaluated(&got, x)),
                bits64(wants),
                "{round}: {got:?} at {x:?}"
            );
        }
    }
}

type Models = (MatrixTrc, transform::MatrixTrc);

/// A model near sRGB's, or of any columns, and its curves.
fn model(random: &mut Random) -> Option<Models> {
    let near = [
        [0.436, 0.222, 0.014],
        [0.385, 0.717, 0.097],
        [0.143, 0.061, 0.714],
    ];
    let columns = match random.below(4) {
        0 => near,
        1 => near.map(|column| column.map(|v| v + (f64::from(random.unit()) - 0.5) * 1e-3)),
        2 => std::array::from_fn(|_| std::array::from_fn(|_| f64::from(random.unit()) * 2.0 - 0.5)),
        _ => std::array::from_fn(|_| values(random)),
    };
    let curves = if random.below(2) == 0 {
        let one = curve(random);
        [one.clone(), one.clone(), one]
    } else {
        std::array::from_fn(|_| curve(random))
    };
    let got = MatrixTrc::new(columns, curves.each_ref().map(|c| c.0.clone()));
    let want = transform::MatrixTrc::new(columns, curves.map(|c| c.1));
    assert_eq!(got.is_some(), want.is_some(), "{columns:?}");
    got.zip(want)
}

#[test]
fn blood_moves_a_colour_through_a_model_as_rust_did() {
    let mut random = Random(57);
    let [mut same, mut models, mut domains] = [0usize; 3];
    let mut last: Option<Models> = None;
    for round in 0..4_000 {
        // Now and then the last one again, which is its own space.
        let again = last.clone().filter(|_| random.below(8) == 0);
        let Some((got, want)) = again.or_else(|| model(&mut random)) else {
            continue;
        };
        models += 1;
        for _ in 0..30 {
            let rgb: [f32; 3] = random.components();
            let (decoded, xyz) = live::decoded(&got, rgb);
            assert_eq!(bits64(decoded), bits64(want.decode_rgb(rgb)), "{round}");
            assert_eq!(bits(xyz), bits(want.to_pcs_xyz(rgb)), "{round}: {rgb:?}");
            let rgb: [f64; 3] = values(&mut random);
            let xyz = got.to_pcs_xyz64(rgb);
            assert_eq!(bits64(xyz), bits64(want.to_pcs_xyz64(rgb)), "{round}");
        }
        let failing = [0, 1, 2].map(|c| want.trc[c].failing_exposure_gamma());
        assert_eq!(bits64(live::failing_exponents(&got)), bits64(failing));
        // The precision check walks 65,537 inputs three times.
        if round % 20 == 0 {
            let (gammas, domain) = live::exponents(&got);
            assert_eq!(bits64(gammas), bits64(want.effective_gammas()), "{round}");
            let wants = want.exposure_domain();
            domains += usize::from(wants.is_some());
            assert_eq!(domain.map(bits64), wants.map(bits64), "{round}: domain");
        }

        let linear: Vec<[f64; 3]> = (0..60).map(|_| values(&mut random)).collect();
        let encoder = transform::ToneEncoder::new(&want);
        for (v, (codes, bytes)) in linear.iter().zip(live::toned(&got, &linear)) {
            assert_eq!(bits(codes), bits(encoder.rgb(*v)), "{round}: {v:?}");
            let wants = std::array::from_fn(|c| encoder.channel(c, v[c] as f32));
            assert_eq!(bytes, wants, "{round}: {v:?}");
        }
        if let Some((got_last, want_last)) = &last {
            let m = live::combined(&got, got_last).map(bits64);
            assert_eq!(m, want.combined_with(want_last).map(bits64), "{round}");
            let agree = got.approx_eq(got_last);
            assert_eq!(agree, want.approx_eq(want_last), "{round}: the same space");
            same += usize::from(agree);
            let made = Transform::new(&got, got_last);
            let wants = transform::Transform::new(&want, want_last);
            let mut image = doctored_core::pixels::RgbaImage::from_fn(64, 4, |x, y| {
                let v = (x + 64 * y) as u8;
                let noise = (random.next() as u32).to_le_bytes();
                doctored_core::pixels::Rgba(if y == 0 { [v, v, v, v] } else { noise })
            });
            let mut expected = image.clone();
            for pixel in image.pixels().take(8) {
                let rgb = [pixel[0], pixel[1], pixel[2]];
                assert_eq!(live::transform_color(&made, rgb), wants.color(rgb));
            }
            made.apply(&mut image);
            wants.apply(&mut expected);
            assert!(image == expected, "{round}: the transform");
        }
        if random.below(3) > 0 {
            last = Some((got, want));
        }
    }
    assert!(
        models > 2_000 && same > 50 && domains > 40,
        "{models} {same} {domains}"
    );
}

/// Two models a hair apart: each side of both tolerances.
#[test]
fn blood_calls_two_spaces_one_where_rust_did() {
    let columns = [
        [0.436, 0.222, 0.014],
        [0.385, 0.717, 0.097],
        [0.143, 0.061, 0.714],
    ];
    let mut agreed = [0usize; 2];
    for step in 0..4_000 {
        let off = f64::from(step) * 2.5e-7;
        for (matrix, tone) in [(off, 0.0), (0.0, off)] {
            let mut moved = columns;
            moved[1][1] += matrix;
            let (g, h) = (2.2, 2.2 + tone);
            let made = |columns, g| {
                (
                    MatrixTrc::new(columns, [(); 3].map(|()| Curve::Gamma(g))).expect("a basis"),
                    transform::MatrixTrc::new(
                        columns,
                        [(); 3].map(|()| transform::Curve::Gamma(g)),
                    )
                    .expect("a basis"),
                )
            };
            let (a, b) = (made(columns, g), made(moved, h));
            let agree = a.0.approx_eq(&b.0);
            assert_eq!(agree, a.1.approx_eq(&b.1), "{matrix}, {tone}");
            agreed[usize::from(agree)] += 1;
        }
    }
    assert!(agreed[0] > 1_000 && agreed[1] > 1_000, "{agreed:?}");
}

pub type Pair = (String, Arc<IccProfile>, icc::IccProfile);

/// RGB profiles as a document holds them: every one here, the built-ins, and made ones of both models.
pub fn documents(seed: u64, made: usize) -> Vec<Pair> {
    let mut random = Random(seed);
    let mut from = profiles();
    for built in [
        IccProfile::srgb(),
        IccProfile::display_p3(),
        IccProfile::adobe_rgb(),
        IccProfile::prophoto_rgb(),
    ] {
        from.push((built.name().to_string(), built.bytes().to_vec()));
    }
    let [mut matrices, mut tables] = [0; 2];
    while matrices < made || tables < made {
        let bytes = profile(&mut random);
        let Some(parsed) = IccProfile::parse(&bytes) else {
            continue;
        };
        let count = if parsed.model().is_some() {
            &mut matrices
        } else {
            &mut tables
        };
        *count += 1;
        if *count <= made {
            from.push((format!("made {}", from.len()), bytes));
        }
    }
    from.into_iter()
        .filter_map(|(name, bytes)| {
            let got = IccProfile::parse(&bytes);
            let want = icc::IccProfile::parse(&bytes);
            assert_eq!(got.is_some(), want.is_some(), "{name}: whether it is read");
            Some((name, Arc::new(got?), want?))
        })
        .collect()
}

#[test]
fn blood_converts_between_two_profiles_as_rust_did() {
    let mut random = Random(58);
    let all = documents(59, 14);
    let mut met = [0usize; 5];
    for round in 0..500 {
        let source = &all[random.below(all.len())];
        let destination = &all[random.below(all.len())];
        let (intent, wanted) = INTENTS[random.below(4)];
        let bpc = random.below(2) == 0;
        let case = format!(
            "{round}: {} to {}, {intent:?}, {bpc}",
            source.0, destination.0
        );
        let made = ColorPipeline::new(&source.1, &destination.1, intent, bpc);
        let wants = want_intent::ColorPipeline::new(&source.2, &destination.2, wanted, bpc);
        let (made, wants) = match (made, wants) {
            (Ok(made), Ok(wants)) => (made, wants),
            (made, wants) => {
                assert_eq!(made.err(), wants.err(), "{case}");
                met[0] += 1;
                continue;
            }
        };
        assert_eq!(
            (made.is_identity(), made.is_shipped(), made.scratch_bytes()),
            (
                wants.is_identity(),
                wants.is_shipped(),
                wants.scratch_bytes()
            ),
            "{case}"
        );
        met[1 + usize::from(made.is_shipped())] += 1;
        met[3] += usize::from(source.1.lut().is_some() || destination.1.lut().is_some());
        for _ in 0..600 {
            let rgb: [f32; 3] = random.components();
            let (out, want) = (made.color(rgb), wants.color(rgb));
            assert_eq!(bits(out), bits(want), "{case}: {rgb:?}");
            let (out, want) = (live::linear(&made, rgb), wants.linear(rgb));
            met[4] += usize::from(want.is_some());
            assert_eq!(out.map(bits64), want.map(bits64), "{case}: {rgb:?}");
            let bytes = [
                random.next() as u8,
                random.next() as u8,
                random.next() as u8,
            ];
            assert_eq!(made.color8(bytes), wants.color8(bytes), "{case}: {bytes:?}");
        }
        let blacks = |profile| {
            let source = black::black_point(profile, intent).map(bits64);
            let destination = black::destination_black_point(profile, intent).map(bits64);
            (
                source,
                destination,
                bits64(icc_intent::media_white(profile)),
            )
        };
        let want = &source.2;
        let wants = (
            want_black::black_point(want, wanted).map(bits64),
            want_black::destination_black_point(want, wanted).map(bits64),
            bits64(want_intent::media_white(want)),
        );
        assert_eq!(blacks(&source.1), wants, "{case}: the blacks");
    }
    assert!(met.iter().all(|&n| n > 40), "{met:?}");
}

#[test]
fn blood_bridges_a_document_to_the_pcs_as_rust_did() {
    let mut random = Random(60);
    let [mut bridged, mut refused] = [0usize; 2];
    for (name, got, want) in documents(61, 40) {
        let made = live::Bridge::new(&got);
        let wants = want_intent::DocumentPcs::new(&want);
        let (made, wants) = match (made, wants) {
            (Ok(made), Ok(wants)) => (made, wants),
            (made, wants) => {
                assert_eq!(made.err(), wants.err(), "{name}");
                refused += 1;
                continue;
            }
        };
        bridged += 1;
        for _ in 0..400 {
            let rgb: [f64; 3] = values(&mut random);
            let (xyz, want) = (made.to_xyz(rgb), wants.to_xyz(rgb));
            assert_eq!(bits64(xyz), bits64(want), "{name}: {rgb:?}");
            let given = if random.below(2) == 0 { xyz } else { rgb };
            let (out, want) = (made.from_xyz(given), wants.from_xyz(given));
            assert_eq!(bits(out), bits(want), "{name}: {given:?}");
        }
    }
    assert!(bridged > 40 && refused > 4, "{bridged} {refused}");
}
