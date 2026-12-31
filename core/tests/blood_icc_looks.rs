//! The Color Lookup looks and the continuous encoder of the ICC profiles in `blood/` against the Rust they replaced
//! (`common/icc_{lookup,precision}_oracle.rs`): each look's params whole, through documents of both models, and each refusal;
//! an encoder's tables, its check's refusals and every colour through it as bits; and what a conversion is refused for.

use std::collections::BTreeMap;

use doctored_core::blood::probe_icc as live;
use doctored_core::icc_intent::ColorPipeline;
use doctored_core::icc_transform::{Curve, MatrixTrc, PrecisionToneEncoder, PrecisionTransform};

use crate::blood_icc_colours::{curve, documents, values, Pair};
use crate::blood_icc_files::INTENTS;
use crate::icc_inputs::{entries, mab, mft, profiles, spoil};
use crate::icc_intent_oracle as want_intent;
use crate::icc_lookup_oracle as lookup;
use crate::icc_lut_builders::{build, tag_desc, tag_mft2, tag_mft2_with_input};
use crate::icc_transform_replaced_oracle as transform;
use crate::random_bits::{bit64, bits, bits64, Random};

type Reasons = BTreeMap<String, usize>;

/// `bytes` as a look on `document`, both ways; whether they are one.
fn same_look(bytes: &[u8], document: Option<&Pair>, reasons: &mut Reasons, case: &str) -> bool {
    let got = live::look(bytes, document.map(|(_, got, _)| &**got));
    let want = lookup::bake_profile_bytes(bytes, document.map(|(_, _, want)| want));
    if let Err(why) = &want {
        *reasons.entry(why.clone()).or_default() += 1;
    }
    assert!(got == want, "{case}: {:?} and {:?}", got.err(), want.err());
    got.is_ok()
}

/// A link or an abstract of any table type, some of another class, space or tag.
fn made_look(random: &mut Random) -> Vec<u8> {
    let link = random.below(2) == 0;
    let pcs = [b"Lab ", b"XYZ "];
    let (class, mut from, to) = if link {
        (b"link", b"RGB ", b"RGB ")
    } else {
        (b"abst", pcs[random.below(2)], pcs[random.below(2)])
    };
    if random.below(20) == 0 {
        from = [b"CMYK", b"GRAY", b"x\xC2\x85 "][random.below(3)];
    }
    let table = match random.below(5) {
        0 => mft(random, 1, 3, 3),
        1 => mft(random, 2, 3, 3),
        2 => {
            let grid = 2 + random.below(6);
            tag_mft2(3, 3, grid, &|c| vec![c[1] * c[1], c[2], 1.0 - c[0]])
        }
        _ => mab(random, false, 3, 3),
    };
    let sig = [
        b"A2B0", b"A2B0", b"A2B0", b"A2B0", b"A2B0", b"A2B0", b"A2B1", b"D2B2", b"B2D0",
    ];
    let tags = [(b"desc", tag_desc("Look")), (sig[random.below(9)], table)];
    build([4, 0, 0, 0], class, from, to, &tags)
}

#[test]
fn blood_bakes_a_look_as_rust_did() {
    let mut random = Random(81);
    let all = documents(82, 14);
    let [mut read, mut spoilt] = [0usize; 2];
    let mut reasons = Reasons::new();
    for (name, bytes) in profiles() {
        for document in all.iter().step_by(5) {
            same_look(&bytes, Some(document), &mut reasons, &name);
        }
        same_look(&bytes, None, &mut reasons, &name);
    }
    for round in 0..260 {
        let made = made_look(&mut random);
        let document = &all[random.below(all.len())];
        let case = format!("look {round} on {}", document.0);
        read += usize::from(same_look(&made, Some(document), &mut reasons, &case));
        for turn in 0..6 {
            let mut bytes = made.clone();
            spoil(&mut random, &mut bytes);
            let document = (turn > 0).then_some(document);
            let case = format!("{case}, spoilt {turn}");
            spoilt += usize::from(same_look(&bytes, document, &mut reasons, &case));
        }
    }
    assert!(read > 120 && spoilt > 200, "{read} {spoilt}");
    for part in [
        "not an ICC profile",
        "is not a look Color Lookup can load",
        "carries no A2B or B2A table",
        "floating-point D2B2",
        "floating-point B2D0",
        "the document has none this build can read",
        "cannot be converted both to and from PCS",
        "is neither a matrix/TRC nor a LUT profile",
        "Doctored cannot encode colour into",
        "a colour table",
    ] {
        let met = reasons.keys().any(|why| why.contains(part));
        assert!(met, "no look was refused with \"{part}\": {reasons:#?}");
    }
}

#[test]
fn blood_reads_a_look_cut_at_every_length_as_rust_did() {
    let all = documents(83, 2);
    let mut reasons = Reasons::new();
    for (class, from, to) in [(b"link", b"RGB ", b"RGB "), (b"abst", b"Lab ", b"XYZ ")] {
        let table = tag_mft2(3, 3, 2, &|c| c.to_vec());
        let whole = build([2, 0, 0, 0], class, from, to, &[(b"A2B0", table)]);
        for length in 0..=whole.len() {
            let mut cut = whole[..length].to_vec();
            let case = format!("cut at {length}");
            same_look(&cut, Some(&all[0]), &mut reasons, &case);
            if length >= 4 {
                cut[..4].copy_from_slice(&(length as u32).to_be_bytes());
                same_look(
                    &cut,
                    Some(&all[0]),
                    &mut reasons,
                    &format!("{case}, and so stated"),
                );
            }
        }
        // The tag alone cut, which leaves the profile one.
        let (entry, _, size) = entries(&whole)[0];
        for length in 0..=size + 4 {
            let mut cut = whole.clone();
            cut[entry + 8..entry + 12].copy_from_slice(&(length as u32).to_be_bytes());
            let case = format!("a table of {length}");
            same_look(&cut, Some(&all[0]), &mut reasons, &case);
        }
    }
    assert!(reasons.len() > 2, "{reasons:?}");
}

#[test]
fn blood_keeps_each_limit_of_a_look_where_rust_had_it() {
    let all = documents(84, 1);
    let mut reasons = Reasons::new();
    let link = |table: Vec<u8>| {
        let tags = [(b"desc", tag_desc("Grid")), (b"A2B0", table)];
        build([2, 0, 0, 0], b"link", b"RGB ", b"RGB ", &tags)
    };
    let bent = |c: &[f64]| vec![c[0] * c[0], c[1].sqrt(), 1.0 - c[2]];
    let stored = |bytes: &[u8]| {
        let params = live::look(bytes, None).expect("a look");
        let params: serde_json::Value = serde_json::from_str(&params).expect("JSON");
        (params["size"].as_u64(), params["source_size"].as_u64())
    };
    // A plain grid keeps its own size up to 33; a bent curve before it takes that away.
    for grid in [2, 3, 17, 32, 33, 34, 40] {
        let plain = link(tag_mft2(3, 3, grid, &bent));
        assert!(same_look(
            &plain,
            None,
            &mut reasons,
            &format!("a grid of {grid}")
        ));
        let size = if grid <= 33 { grid } else { 33 } as u64;
        assert_eq!(stored(&plain), (Some(size), Some(size.max(grid as u64))));
        let curved = link(tag_mft2_with_input(3, 3, grid, &[0, 9_000, 65_535], &bent));
        assert!(same_look(
            &curved,
            None,
            &mut reasons,
            &format!("a bent grid of {grid}")
        ));
        assert_eq!(stored(&curved), (Some(33), Some(33.max(grid as u64))));
    }
    // An abstract is kept with its layer up to 4 MiB; a link is not kept.
    for (class, space) in [(b"abst", b"Lab "), (b"link", b"RGB ")] {
        let table = tag_mft2(3, 3, 2, &|c| c.to_vec());
        let whole = build([2, 0, 0, 0], class, space, space, &[(b"A2B0", table)]);
        for over in [0, 1] {
            let mut bytes = whole.clone();
            bytes.resize(lookup::MAX_ABSTRACT_LOOK_BYTES + over, 0);
            let read = same_look(&bytes, Some(&all[0]), &mut reasons, "a long profile");
            assert_eq!(read, over == 0 || class == b"link", "{over} over");
        }
    }
}

/// Curves of any kind, some of them made to fall or to be undefined at a branch's boundary.
fn tone(random: &mut Random) -> (Curve, transform::Curve) {
    if random.below(3) > 0 {
        return curve(random);
    }
    let kind = 1 + random.below(4) as u8;
    let unit = |random: &mut Random| f64::from(random.unit());
    // One in eight grows past every number.
    let (g, a) = if random.below(8) == 0 {
        (200.0, 1_000.0)
    } else {
        (1.0 + unit(random) * 2.0, 0.5 + unit(random) * 0.6)
    };
    let b = [0.055, -0.01, 0.0, -0.4][random.below(4)];
    let d = [0.04, 0.0, 1.0, 1.000_001, 0.5][random.below(5)];
    // The line below the boundary ends at the power above it, or near it, down to the step the check looks back by.
    let c = match kind {
        1 | 2 => [0.0, 1e-3, -1e-3][random.below(3)],
        _ if d > 0.0 => {
            let off = [0.0, 0.5, 1.0, 1.5, 3.0, 20.0, 1e3, -1e3, 1e11][random.below(9)];
            (a * d + b).max(0.0).powf(g) / d * (1.0 + off * 1e-12 / d)
        }
        _ => 0.0,
    };
    let (e, f) = ([0.0, 1e-3, -2.0][random.below(3)], 0.0);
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

const COLUMNS: [[f64; 3]; 3] = [
    [0.436, 0.222, 0.014],
    [0.385, 0.717, 0.097],
    [0.143, 0.061, 0.714],
];

#[test]
fn blood_encodes_through_a_models_curves_as_rust_did() {
    let mut random = Random(85);
    let mut reasons = Reasons::new();
    let mut encoded = 0;
    let mut last: Option<(MatrixTrc, transform::MatrixTrc)> = None;
    for round in 0..900 {
        let curves = if random.below(3) > 0 {
            let one = tone(&mut random);
            [one.clone(), one.clone(), one]
        } else {
            std::array::from_fn(|_| tone(&mut random))
        };
        let got = MatrixTrc::new(COLUMNS, curves.each_ref().map(|c| c.0.clone())).expect("a basis");
        let want = transform::MatrixTrc::new(COLUMNS, curves.map(|c| c.1)).expect("a basis");
        let case = format!("{round}: {want:?}");
        assert_eq!(
            got.validate_precision(),
            want.validate_precision(),
            "{case}"
        );
        let domain = live::exponents(&got).1.map(bits64);
        assert_eq!(domain, want.exposure_domain().map(bits64), "{case}: domain");
        let made = PrecisionToneEncoder::new(&got);
        let wants = transform::PrecisionToneEncoder::new(&want);
        let (made, wants) = match (made, wants) {
            (Ok(made), Ok(wants)) => (made, wants),
            (made, wants) => {
                let why = wants.err();
                assert_eq!(made.err(), why, "{case}");
                *reasons.entry(why.expect("one refused")).or_default() += 1;
                continue;
            }
        };
        encoded += 1;
        for (c, (table, starts)) in live::encoder_tables(&made).into_iter().enumerate() {
            assert_eq!(starts, &wants.starts[c][..], "{case}: the index of {c}");
            let same = table.iter().map(|v| v.to_bits());
            assert!(
                same.eq(wants.tables[c].iter().map(|v| v.to_bits())),
                "{case}: table {c}"
            );
        }
        let slopes = live::white_slope(&made);
        assert_eq!(bits64(slopes), bits64(wants.white_slope()), "{case}");
        let codes = |linear: [f64; 3]| {
            let (out, want) = (made.rgb(linear), wants.rgb(linear));
            assert_eq!(bits(out), bits(want), "{case}: {linear:?}");
        };
        for _ in 0..3_000 {
            codes(values(&mut random));
            // On a sample of the table, or a last bit beside it.
            codes(std::array::from_fn(|c| {
                let v = wants.tables[c][random.below(65_537)];
                f64::from_bits(v.to_bits().wrapping_add(random.next() % 3).wrapping_sub(1))
            }));
        }
        if let Some((from, wanted)) = &last {
            for (source, to) in [(&got, Some(from)), (from, Some(&got)), (&got, None)] {
                let pick = |m: &MatrixTrc| if std::ptr::eq(m, from) { wanted } else { &want };
                let ink = match to {
                    Some(to) => transform::LinearInk::new(pick(source), pick(to)),
                    None => transform::LinearInk::decoding(pick(source)),
                };
                for _ in 0..200 {
                    let rgb: [f32; 3] = random.components();
                    let wants = [ink.linear(rgb), ink.undecoded(rgb)].map(bits64);
                    assert_eq!(
                        live::ink(source, to, rgb).map(bits64),
                        wants,
                        "{case}: {rgb:?}"
                    );
                }
            }
            for (to, want_to) in [(&got, &want), (from, wanted)] {
                let made = PrecisionTransform::new(from, to).expect("it encodes");
                let wants =
                    transform::PrecisionTransform::new(wanted, want_to).expect("it encodes");
                for _ in 0..1_000 {
                    let rgb: [f32; 3] = random.components();
                    assert_eq!(
                        bits(made.color(rgb)),
                        bits(wants.color(rgb)),
                        "{case}: {rgb:?}"
                    );
                }
            }
        }
        last = Some((got, want));
    }
    assert!(encoded > 300, "{encoded}, {reasons:?}");
    for part in [
        "requires finite monotone RGB tone curves",
        "an undefined parametric power base",
        "a decreasing parametric boundary",
        "requires finite monotone forward tone curves",
    ] {
        let met = reasons.keys().any(|why| why.contains(part));
        assert!(met, "no model was refused with \"{part}\": {reasons:?}");
    }
}

/// Each side of every step of a table: the search's answer there is what the bucket index must not change.
#[test]
fn blood_searches_the_whole_table_as_rust_did() {
    let gamma = |g| {
        let got = MatrixTrc::new(COLUMNS, [(); 3].map(|()| Curve::Gamma(g))).expect("a basis");
        let curves = [(); 3].map(|()| transform::Curve::Gamma(g));
        let want = transform::MatrixTrc::new(COLUMNS, curves).expect("a basis");
        (
            PrecisionToneEncoder::new(&got).expect("an encoder"),
            transform::PrecisionToneEncoder::new(&want).expect("an encoder"),
        )
    };
    for (got, want) in [1.0, 1.8, 2.2, 30.0, 0.3].map(gamma) {
        for &v in &want.tables[0] {
            let near = [v.next_down(), v, v.next_up()];
            assert_eq!(bits(got.rgb(near)), bits(want.rgb(near)), "{v:?}");
        }
        for b in 0..=4096 {
            let v = f64::from(b) / 4096.0;
            let near = [v.next_down(), v, v.next_up()];
            assert_eq!(bits(got.rgb(near)), bits(want.rgb(near)), "{:?}", bit64(v));
        }
    }
}

#[test]
fn blood_refuses_a_conversion_as_rust_did() {
    let all = documents(86, 40);
    let mut reasons = Reasons::new();
    let [mut shipped, mut general] = [0usize; 2];
    for (at, source) in all.iter().enumerate() {
        for step in 1..6 {
            let destination = &all[(at * 3 + step * 11) % all.len()];
            for (intent, wanted) in [INTENTS[1], INTENTS[3]] {
                for bpc in [false, true] {
                    let case = format!("{} to {}, {intent:?}, {bpc}", source.0, destination.0);
                    let made = ColorPipeline::new(&source.1, &destination.1, intent, bpc);
                    let wants =
                        want_intent::ColorPipeline::new(&source.2, &destination.2, wanted, bpc);
                    let made = made.map(|p| (p.is_shipped(), p.is_identity(), p.scratch_bytes()));
                    let wants = wants.map(|p| (p.is_shipped(), p.is_identity(), p.scratch_bytes()));
                    assert_eq!(made, wants, "{case}");
                    match wants {
                        Ok((true, ..)) => shipped += 1,
                        Ok(_) => general += 1,
                        Err(why) => *reasons.entry(why).or_default() += 1,
                    }
                }
            }
        }
    }
    assert!(shipped > 40 && general > 40, "{shipped} {general}");
    for part in [
        "the source profile \"",
        "the destination profile \"",
        "carries no PCS to device table",
        "carries no device to PCS table",
        "is neither a matrix/TRC nor a LUT profile",
        "high-depth profile",
    ] {
        let met = reasons.keys().any(|why| why.contains(part));
        assert!(
            met,
            "no conversion was refused with \"{part}\": {reasons:?}"
        );
    }
}
