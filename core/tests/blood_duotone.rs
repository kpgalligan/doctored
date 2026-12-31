//! The Duotone description and its file in `blood/` against the Rust they replaced (`common/<module>_oracle.rs`), bit for
//! bit: the combinations, the primaries, the splines and the mix in binary64, and every field of a specification both ways.

use doctored_core::blood::probe_colour::{self as live, Duotone, Ink};

use crate::duotone_ado_oracle as ado;
use crate::duotone_ink_oracle::{overprint_subsets, DuotoneInk, DuotoneInks, CURVE_INPUTS};
use crate::random_bits::{bit64, bits64, Random, EDGES};

type Lab = [f64; 3];

fn lab(random: &mut Random) -> Lab {
    // On the file's grid or off it, and at the ends of the range.
    match random.below(6) {
        0 => [
            [0.0, 100.0][random.below(2)],
            [-128.0, 127.0][random.below(2)],
            [-128.0, 0.0][random.below(2)],
        ],
        1 | 2 => [
            random.below(10_001) as f64 / 100.0,
            random.below(25_501) as f64 / 100.0 - 128.0,
            random.below(25_501) as f64 / 100.0 - 128.0,
        ],
        _ => {
            let mut unit = || random.next() as f64 / u64::MAX as f64;
            [
                unit() * 100.0,
                unit() * 255.0 - 128.0,
                unit() * 255.0 - 128.0,
            ]
        }
    }
}

fn name(random: &mut Random) -> String {
    let count = [1, 5, 20, 62, 63, 64, 1 + random.below(64)][random.below(7)];
    let wide = random.below(4);
    (0..count)
        .map(|_| match random.below(6).min(wide) {
            0 => char::from(b'!' + random.below(90) as u8),
            1 => 'é',
            2 => '墨',
            _ => '🖋',
        })
        .collect()
}

fn ink(random: &mut Random) -> Ink {
    let blanks = random.below(4);
    let mut curve = [None; 13];
    for (i, slot) in curve.iter_mut().enumerate() {
        if i == 0 || i == 12 || random.below(4) < blanks {
            *slot = Some(match random.below(3) {
                0 => random.below(1001) as f64 / 10.0,
                1 => [0.0, 100.0][random.below(2)],
                _ => f64::from(random.unit()) * 100.0,
            });
        }
    }
    (name(random), lab(random), curve)
}

/// A description's parts, and both sides' readings of them.
fn description(random: &mut Random) -> (Duotone, DuotoneInks) {
    let inks: Vec<Ink> = (0..1 + random.below(4)).map(|_| ink(random)).collect();
    let authored = random.below(3);
    let overprints: Vec<Option<Lab>> = overprint_subsets(inks.len())
        .iter()
        .map(|_| (random.below(2) < authored).then(|| lab(random)))
        .collect();
    let wanted = inks
        .iter()
        .map(|(name, lab, curve)| DuotoneInk {
            name: name.clone(),
            lab: *lab,
            curve: *curve,
        })
        .collect();
    (
        Duotone::new(inks, overprints.clone()).unwrap(),
        DuotoneInks::new(wanted, overprints).unwrap(),
    )
}

fn colours(labs: &[Lab]) -> Vec<[u64; 3]> {
    labs.iter().map(|lab| bits64(*lab)).collect()
}

fn slots(curve: &[Option<f64>; 13]) -> [Option<u64>; 13] {
    curve.map(|v| v.map(bit64))
}

fn same(got: &Duotone, want: &DuotoneInks, case: &str) {
    let inks = got.inks();
    assert_eq!(inks.len(), want.inks().len(), "{case}");
    for ((name, lab, curve), ink) in inks.iter().zip(want.inks()) {
        assert_eq!(name, &ink.name, "{case}");
        assert_eq!(bits64(*lab), bits64(ink.lab), "{case}: {name}");
        assert_eq!(slots(curve), slots(&ink.curve), "{case}: {name}");
    }
    let of = |all: &[Option<Lab>]| all.iter().map(|c| c.map(bits64)).collect::<Vec<_>>();
    assert_eq!(
        of(&got.overprints()),
        of(want.overprints()),
        "{case}: overprints"
    );
    assert_eq!(
        colours(&got.primaries()),
        colours(&want.primaries),
        "{case}: primaries"
    );
    assert_eq!(
        colours(&got.overprint_colours()),
        colours(&want.overprint_colours()),
        "{case}: overprint colours"
    );
}

#[test]
fn the_combinations_come_in_their_order() {
    for n in 0..=10 {
        assert_eq!(live::subsets(n), overprint_subsets(n), "{n} inks");
    }
}

#[test]
fn a_descriptions_primaries_and_splines_match() {
    let mut random = Random(3540);
    for round in 0..20_000 {
        let (got, want) = description(&mut random);
        same(&got, &want, &format!("{round}"));
        for ((points, m), ink) in got.splines().iter().zip(want.inks()) {
            let spline = ink.spline();
            let points: Vec<[u64; 2]> = points.iter().map(|p| bits64(*p)).collect();
            let wanted: Vec<[u64; 2]> = spline.points.iter().map(|p| bits64([p.0, p.1])).collect();
            assert_eq!(points, wanted, "{round}");
            let bits = |m: &[f64]| m.iter().map(|&v| bit64(v)).collect::<Vec<_>>();
            assert_eq!(bits(m), bits(&spline.m), "{round}");
        }
    }
    assert_eq!(CURVE_INPUTS.len(), 13);
}

#[test]
fn the_mix_matches_at_every_gray() {
    let mut random = Random(3541);
    let decodes: [&dyn Fn(f64) -> f64; 4] =
        [&|v| v, &|v| v.powf(1.75), &|v| v * v * 1.2 - 0.1, &|v| {
            if v > 0.5 {
                f64::NAN
            } else {
                v
            }
        }];
    let every: Vec<f64> = (0..=65535).map(|g| 1.0 - f64::from(g) / 65535.0).collect();
    let some: Vec<f64> = EDGES
        .map(f64::from)
        .into_iter()
        .chain((0..100).map(|_| f64::from(random.unit()) * 1.2 - 0.1))
        .collect();
    for round in 0..2000 {
        let (got, want) = description(&mut random);
        let ks = if round < 12 { &every } else { &some };
        let decode = decodes[round % decodes.len()];
        let splines = want.coverages();
        let mixed: Vec<Lab> = ks
            .iter()
            .map(|&k| want.mix_xyz(&splines, k, decode))
            .collect();
        assert!(colours(&got.mix(ks, decode)) == colours(&mixed), "{round}");
    }
}

/// What a specification reads as, its refusal included.
fn reads_the_same(bytes: &[u8], case: &str) -> bool {
    match (Duotone::read(bytes), ado::read_spec(bytes)) {
        (Ok(got), Ok(want)) => {
            same(&got, &want, case);
            true
        }
        (Err(got), Err(want)) => {
            assert_eq!(got, want, "{case}");
            false
        }
        (got, want) => panic!("{case}: {:?} for {:?}", got.err(), want.err()),
    }
}

#[test]
fn a_specification_writes_and_reads_as_it_did() {
    let mut random = Random(3542);
    let (mut read, mut refused) = (0, 0);
    for round in 0..20_000 {
        let (got, want) = description(&mut random);
        let mut bytes = ado::write_spec(&want);
        assert_eq!(got.write(), bytes, "{round}");
        assert!(reads_the_same(&bytes, &format!("{round}")));
        // Bytes changed anywhere: a space, a component, a length, a name, a slot, an overprint.
        for _ in 0..3 {
            for _ in 0..1 + random.below(3) {
                let at = match random.below(6) {
                    0 => random.below(44),
                    1 => 44 + 64 * random.below(4) + random.below(3),
                    2 => 4 + 10 * random.below(4) + 1,
                    3 => 414 + 10 * random.below(11) + 1,
                    _ => random.below(524),
                };
                bytes[at] = [random.next() as u8, random.below(9) as u8, 0, 255][random.below(4)];
            }
            let ok = reads_the_same(&bytes, &format!("{round}, changed"));
            read += usize::from(ok);
            refused += usize::from(!ok);
        }
    }
    assert!(read > 5000 && refused > 5000, "{read}, {refused}");
    let (_, want) = description(&mut random);
    let mut bytes = ado::write_spec(&want);
    for length in [0, 3, 523] {
        assert!(!reads_the_same(&bytes[..length], "short"));
    }
    bytes.extend([7; 20]);
    assert!(reads_the_same(&bytes, "with bytes past its end"));
}

#[test]
fn every_component_of_a_colour_record_reads_as_it_did() {
    let mut random = Random(3543);
    let (_, want) = description(&mut random);
    let mut bytes = ado::write_spec(&want);
    let put =
        |bytes: &mut [u8], at: usize, v: u16| bytes[at..at + 2].copy_from_slice(&v.to_be_bytes());
    let mut spaces = [0; 2];
    // Every space, and every value of each component in those that are read.
    for space in 0..=65535 {
        put(&mut bytes, 4, space);
        let ok = reads_the_same(&bytes, &format!("space {space}"));
        spaces[usize::from(ok)] += 1;
    }
    assert_eq!(spaces, [65532, 4]);
    for space in [7, 0, 1, 8] {
        put(&mut bytes, 4, space);
        for component in 0..3 {
            for v in (0..=65535u16).filter(|v| space != 8 || component == 0 || v % 97 == 0) {
                put(&mut bytes, 6 + 2 * component, v);
                reads_the_same(
                    &bytes,
                    &format!("space {space}, component {component} at {v}"),
                );
            }
            put(
                &mut bytes,
                6 + 2 * component,
                20_000 + 9000 * component as u16,
            );
        }
    }
    put(&mut bytes, 4, 7);
    put(&mut bytes, 6, 5000);
    // Every value of a curve's slot.
    for v in 0..=65535u16 {
        put(&mut bytes, 300 + 2 * 5, v);
        reads_the_same(&bytes, &format!("slot 5 at {v}"));
    }
}
