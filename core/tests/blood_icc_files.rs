//! What reads an ICC profile in `blood/` against the Rust it replaced (`common/icc_oracle.rs`,
//! `common/icc_lut_replaced_oracle.rs`), over whole profiles: every table's stages and samples, every fact and every refusal's
//! sentence, for the profiles this machine has and made ones of each type, cut at every length, each tag cut at every length,
//! spoilt in a few hundred thousand ways, and with each limit at its edge.

use doctored_core::blood::probe_icc as live;
use doctored_core::icc_intent::RenderingIntent;
use doctored_core::icc_lut::{LutPipeline, PcsSpace, ProofProfile};
use doctored_core::icc_transform::Curve;

use crate::icc_inputs::{entries, mab, mft, profile, profiles, spoil};
use crate::icc_intent_oracle::RenderingIntent as WantIntent;
use crate::icc_lut_builders::{build, tag_desc, tag_mft2};
use crate::icc_lut_replaced_oracle as lut;
use crate::icc_oracle as icc;
use crate::icc_transform_replaced_oracle as transform;
use crate::random_bits::{bits64, Random};

/// The oracle's curve as the core's own.
fn curve(given: &transform::Curve) -> Curve {
    match given.clone() {
        transform::Curve::Identity => Curve::Identity,
        transform::Curve::Gamma(g) => Curve::Gamma(g),
        transform::Curve::Sampled(table) => Curve::Sampled(table),
        transform::Curve::Para {
            kind,
            g,
            a,
            b,
            c,
            d,
            e,
            f,
        } => Curve::Para {
            kind,
            g,
            a,
            b,
            c,
            d,
            e,
            f,
        },
    }
}

fn want_table(pipeline: &lut::LutPipeline) -> live::Table {
    let stage = |stage: &lut::Stage| match stage {
        lut::Stage::Curves(curves) => live::Stage::Curves(curves.iter().map(curve).collect()),
        lut::Stage::Matrix(m) => live::Stage::Matrix(*m),
        lut::Stage::Clut(clut) => live::Stage::Clut {
            grid: clut.grid.clone(),
            outputs: clut.outputs,
            data: clut.data.clone(),
        },
    };
    (
        pipeline.stages.iter().map(stage).collect(),
        pipeline.bytes(),
        pipeline.plain_grid(),
        pipeline.clut_grid(),
    )
}

/// A table whole: its stages, and what it takes, gives and speaks.
type Whole = (live::Table, usize, usize, String);

fn whole(table: &LutPipeline) -> Whole {
    let pcs = format!("{:?}", table.pcs());
    (live::table(table), table.inputs(), table.outputs(), pcs)
}

fn want_whole(table: &lut::LutPipeline) -> Whole {
    let pcs = format!("{:?}", table.pcs());
    (want_table(table), table.inputs(), table.outputs(), pcs)
}

pub const INTENTS: [(RenderingIntent, WantIntent); 4] = [
    (RenderingIntent::Perceptual, WantIntent::Perceptual),
    (
        RenderingIntent::RelativeColorimetric,
        WantIntent::RelativeColorimetric,
    ),
    (RenderingIntent::Saturation, WantIntent::Saturation),
    (
        RenderingIntent::AbsoluteColorimetric,
        WantIntent::AbsoluteColorimetric,
    ),
];

const TAGS: [[u8; 4]; 12] = [
    *b"A2B0", *b"A2B1", *b"B2A0", *b"B2A2", *b"D2B0", *b"kTRC", *b"wtpt", *b"rXYZ", *b"rTRC",
    *b"desc", *b"chad", *b"none",
];

/// Everything read from `bytes`, both ways; answers whether they are a profile a proof reads, or why not.
fn same(bytes: &[u8], case: &str) -> Result<(), String> {
    let tags = live::tags(bytes, &TAGS);
    let want = icc::IccBytes::new(bytes).map(|view| {
        let tags = TAGS.iter().map(|sig| view.tag(sig)).collect();
        (view.declared_len(), tags)
    });
    assert_eq!(tags, want, "{case}: the tags");
    for data in tags.iter().flat_map(|(_, tags)| tags.iter().flatten()) {
        assert_eq!(live::xyz(data), icc::xyz(data), "{case}: an XYZ");
        let want = icc::curve(data).as_ref().map(curve);
        assert_eq!(live::curve(data), want, "{case}: a curve");
    }
    let missing = icc::IccBytes::new(bytes).map(|view| lut::missing_table_refusal(&view));
    assert_eq!(live::missing_table(bytes), missing, "{case}: no table");

    let (got, want) = (ProofProfile::parse(bytes), lut::ProofProfile::parse(bytes));
    let (got, want) = match (got, want) {
        (Ok(got), Ok(want)) => (got, want),
        (got, want) => {
            let (got, want) = (got.err(), want.err());
            assert_eq!(got, want, "{case}: the refusal");
            return Err(want.expect("one refused"));
        }
    };
    assert_eq!(got.name(), want.name(), "{case}: the name");
    assert_eq!(got.device().name(), want.device().name(), "{case}: device");
    assert_eq!(got.pcs().name(), want.pcs().name(), "{case}: the PCS");
    let whites = (got.media_white(), want.media_white());
    assert_eq!(bits64(whites.0), bits64(whites.1), "{case}: the white");
    assert_eq!(
        (got.is_v4(), got.is_output_class(), got.bytes()),
        (want.is_v4(), want.is_output_class(), want.bytes()),
        "{case}: the header's facts and the size"
    );
    assert_eq!(
        (got.can_decode(), got.can_encode()),
        (want.can_decode(), want.can_encode()),
        "{case}: the directions"
    );
    let gray = want.gray_curve().map(curve);
    assert_eq!(got.gray_curve(), gray.as_ref(), "{case}: the grey curve");
    for (intent, wanted) in INTENTS {
        assert_eq!(got.has_table(intent), want.has_table(wanted), "{case}");
        let tables = got.to_pcs(intent).map(whole);
        let wants = want.to_pcs(wanted).map(want_whole);
        assert!(tables == wants, "{case}: {intent:?} to the PCS");
        let tables = got.from_pcs(intent).map(whole);
        let wants = want.from_pcs(wanted).map(want_whole);
        assert!(tables == wants, "{case}: {intent:?} from the PCS");
    }
    let refusal = want.proof_refusal(bytes);
    assert_eq!(live::proof_refusal(&got, bytes), refusal, "{case}: proof");
    Ok(())
}

/// One table on its own, as a device link's and as an abstract profile's over each pair of spaces.
fn same_lone(data: &[u8], case: &str) -> bool {
    let spaces = [
        (PcsSpace::Lab, lut::PcsSpace::Lab),
        (PcsSpace::Xyz, lut::PcsSpace::Xyz),
    ];
    let mut read = false;
    for (output, want_output) in spaces {
        let got = live::lone_table(data, None, output).map(|(table, _)| whole(&table));
        let want = lut::transform_table(data, want_output).map(|table| want_whole(&table));
        read |= want.is_ok();
        assert!(got == want, "{case}: a link's, {:?}", got.err());
        for (input, want_input) in spaces {
            let got = live::lone_table(data, Some(input), output)
                .map(|(table, input)| (whole(&table), format!("{input:?}")));
            let want = lut::abstract_table(data, want_input, want_output)
                .map(|(table, input)| (want_whole(&table), format!("Some({input:?})")));
            assert!(got == want, "{case}: an abstract's, {:?}", got.err());
        }
    }
    read
}

#[test]
fn blood_reads_every_profile_here_as_rust_did() {
    let (mut read, mut refused) = (0, 0);
    for (name, bytes) in profiles() {
        match same(&bytes, &name) {
            Ok(()) => read += 1,
            Err(_) => refused += 1,
        }
        for sig in [b"A2B0", b"A2B1", b"B2A0"] {
            if let Some(data) = icc::IccBytes::new(&bytes).and_then(|view| view.tag(sig)) {
                same_lone(data, &name);
            }
        }
    }
    // The fixtures' own: matrix profiles, which carry no table, a Gray one, two links and two abstracts.
    assert!(read > 0 && refused > 4, "{read} read, {refused} refused");
}

#[test]
fn blood_reads_made_profiles_and_spoilt_ones_as_rust_did() {
    let mut random = Random(41);
    let mut read = [0usize; 2];
    let mut reasons = std::collections::BTreeMap::<String, usize>::new();
    for round in 0..3_000 {
        let made = profile(&mut random);
        match same(&made, &format!("made {round}")) {
            Ok(()) => read[0] += 1,
            Err(why) => *reasons.entry(why).or_default() += 1,
        }
        for turn in 0..100 {
            let mut bytes = made.clone();
            spoil(&mut random, &mut bytes);
            match same(&bytes, &format!("made {round}, spoilt {turn}")) {
                Ok(()) => read[1] += 1,
                Err(why) => *reasons.entry(why).or_default() += 1,
            }
        }
    }
    assert!(read[0] > 1_500 && read[1] > 50_000, "{read:?} read");
    for part in [
        "not an ICC profile",
        "declares",
        "fewer than two grid points",
        "unusable tone-curve length",
        "a colour table is truncated",
        "curve is truncated",
        "matrix is truncated",
        "CLUT is truncated",
        "CLUT precision of",
        "exceed the 64 MiB limit",
        "unusable curve",
        "unknown parametric curve",
        "without its M curves",
        "no usable element",
        "wrong direction",
        "table type is not supported",
        "multiProcessElements",
        "profile class",
        "device space",
        "connection space",
        "without a kTRC",
        "no A2B or B2A table",
        "floating-point D2B0",
        "floating-point B2D1",
    ] {
        let met = reasons.keys().any(|why| why.contains(part));
        assert!(met, "no profile was refused with \"{part}\"");
    }
}

#[test]
fn blood_reads_a_table_alone_as_rust_did() {
    let mut random = Random(42);
    let mut read = 0;
    for round in 0..2_000 {
        let made = match random.below(4) {
            0 => mft(&mut random, 1, 3, 3),
            1 => mft(&mut random, 2, 3, 3),
            2 => mab(&mut random, false, 3, 3),
            _ => mab(&mut random, true, 3, 3),
        };
        read += usize::from(same_lone(&made, &format!("table {round}")));
        for turn in 0..20 {
            // A profile of this one tag, so that the spoiling knows where it lies.
            let mut bytes = build(
                [4, 0, 0, 0],
                b"abst",
                b"Lab ",
                b"Lab ",
                &[(b"A2B0", made.clone())],
            );
            spoil(&mut random, &mut bytes);
            let from = bytes.len().min(144);
            same_lone(&bytes[from..], &format!("table {round}, spoilt {turn}"));
        }
    }
    assert!(read > 1_000, "{read} read");
}

/// Small profiles of each table type, whole.
fn small() -> Vec<Vec<u8>> {
    let mut random = Random(43);
    let mut made = Vec::new();
    let mut types = std::collections::BTreeSet::new();
    while made.len() < 24 {
        let bytes = profile(&mut random);
        if bytes.len() > 3_500 || lut::ProofProfile::parse(&bytes).is_err() {
            continue;
        }
        let kinds = entries(&bytes)
            .into_iter()
            .map(|(_, at, _)| <[u8; 4]>::try_from(&bytes[at..at + 4]).expect("a type"));
        let before = types.len();
        types.extend(kinds);
        if types.len() > before || made.len() < 16 {
            made.push(bytes);
        }
        if types.len() >= 8 && made.len() >= 16 {
            break;
        }
    }
    for kind in [b"mft1", b"mft2", b"mAB ", b"mBA ", b"curv", b"XYZ "] {
        assert!(types.contains(kind), "{:?}", String::from_utf8_lossy(kind));
    }
    made
}

#[test]
fn blood_reads_a_profile_cut_at_every_length_as_rust_did() {
    for (which, bytes) in small().iter().enumerate() {
        for length in 0..=bytes.len() {
            // As the file was cut, and with a header that says so.
            let mut cut = bytes[..length].to_vec();
            let _ = same(&cut, &format!("profile {which} cut at {length}"));
            if length >= 4 {
                cut[..4].copy_from_slice(&(length as u32).to_be_bytes());
                let _ = same(&cut, &format!("profile {which} ending at {length}"));
            }
        }
        for (entry, _, size) in entries(bytes) {
            for length in 0..=size + 4 {
                let mut cut = bytes.clone();
                cut[entry + 8..entry + 12].copy_from_slice(&(length as u32).to_be_bytes());
                let _ = same(&cut, &format!("profile {which}, tag {entry} of {length}"));
            }
        }
    }
}

#[test]
fn blood_names_a_header_as_rust_did() {
    let mut random = Random(44);
    // Signatures of the format, of the text a sentence shows them as, and of bytes that are none.
    let signatures: Vec<[u8; 4]> = [
        "RGB ",
        "GRAY",
        "CMYK",
        "Lab ",
        "XYZ ",
        "nmcl",
        "link",
        "abst",
        "mntr",
        "prtr",
        "1CLR",
        "2CLR",
        "9CLR",
        "ACLR",
        "FCLR",
        "GCLR",
        "aCLR",
        "0CLR",
        "6CL ",
        "a\u{a0} ",
        " \u{2003}",
        "\u{3000} ",
        "x\u{85} ",
        "x\u{1680}",
        "\u{2028}\t",
        "x\u{200b}",
        "\u{202f}\r",
        "\u{205f}\n",
        "\u{1f600}",
        "x\0\0\0",
        "    ",
        "ab\u{b}\u{c}",
        "x\u{feff}",
        "\"\\\"\\",
        "ab\u{1c} ",
    ]
    .iter()
    .map(|s| s.as_bytes().try_into().expect("four bytes"))
    .collect();
    let signature = |random: &mut Random| match random.below(3) {
        0 => (random.next() as u32).to_be_bytes(),
        1 => {
            // Parts of characters, whole and broken.
            let lead = [
                0xC2u8, 0xE2, 0xE3, 0xF0, 0xED, 0xE0, 0xF4, b'x', 0x80, 0xA0, 0x90, b' ',
            ];
            std::array::from_fn(|_| lead[random.below(lead.len())])
        }
        _ => signatures[random.below(signatures.len())],
    };
    let table = tag_mft2(3, 3, 2, &|c| c.to_vec());
    for round in 0..200_000 {
        let [mut class, mut space, mut pcs] = [*b"prtr", *b"RGB ", *b"Lab "];
        let which = random.below(4);
        if which == 0 {
            class = signature(&mut random);
        } else if which == 1 {
            space = signature(&mut random);
        } else if which == 2 {
            pcs = signature(&mut random);
        }
        let mut data = table.clone();
        if which == 3 {
            data[..4].copy_from_slice(&signature(&mut random));
        }
        let version = [random.next() as u8, 0, 0, 0];
        let tags = [(b"desc", tag_desc("Named")), (b"A2B0", data)];
        let bytes = build(version, &class, &space, &pcs, &tags);
        let _ = same(
            &bytes,
            &format!("header {round}: {class:?} {space:?} {pcs:?}"),
        );
    }
}

/// `mft2` with the tone-curve lengths `before` and `after`.
fn lengths(before: u16, after: u16) -> Vec<u8> {
    let mut out = tag_mft2(3, 3, 2, &|c| c.to_vec())[..52].to_vec();
    out[48..50].copy_from_slice(&before.to_be_bytes());
    out[50..52].copy_from_slice(&after.to_be_bytes());
    let samples = 3 * (usize::from(before) + usize::from(after)) + 24;
    out.extend((0..samples).flat_map(|i| (i as u16).wrapping_mul(977).to_be_bytes()));
    out
}

/// A `mBA ` of three B curves and an 8-bit CLUT of `grid`.
fn clut(grid: [u8; 3]) -> Vec<u8> {
    let mut out = b"mBA \0\0\0\0\x03\x04\0\0".to_vec();
    out.extend(32u32.to_be_bytes());
    out.extend([0; 8]);
    out.extend(68u32.to_be_bytes());
    out.extend([0; 4]);
    for _ in 0..3 {
        out.extend(b"curv\0\0\0\0\0\0\0\0");
    }
    out.extend(grid);
    out.extend([0; 13]);
    out.extend([1, 0, 0, 0]);
    let count = grid.iter().map(|&g| usize::from(g)).product::<usize>() * 4;
    out.extend((0..count).map(|i| (i * 7) as u8));
    out
}

#[test]
fn blood_keeps_each_limit_of_a_table_where_rust_had_it() {
    let rgb = |data: Vec<u8>| build([2, 0, 0, 0], b"spac", b"RGB ", b"Lab ", &[(b"A2B0", data)]);
    for (before, after, fits) in [
        (2, 2, true),
        (1, 2, false),
        (2, 1, false),
        (4096, 4096, true),
        (4097, 2, false),
        (2, 4097, false),
        (0, 0, false),
        (65535, 2, false),
    ] {
        let read = same(&rgb(lengths(before, after)), &format!("{before}, {after}"));
        assert_eq!(read.is_ok(), fits, "{before} and {after} entries");
    }
    // One sample too few, and one too many.
    for (cut, fits) in [(1, false), (0, true)] {
        let mut data = lengths(9, 5);
        data.truncate(data.len() - cut);
        assert_eq!(same(&rgb(data), "a sample short").is_ok(), fits);
    }
    let mut longer = lengths(9, 5);
    longer.extend([0; 2]);
    assert_eq!(same(&rgb(longer), "a sample over"), Ok(()));
    for (grid, fits) in [(1, false), (2, true)] {
        let read = same(&rgb(tag_mft2(3, 3, 2, &|c| c.to_vec())), "the grid's least");
        assert_eq!(read, Ok(()));
        let mut data = tag_mft2(3, 3, 2, &|c| c.to_vec());
        data[10] = grid;
        assert_eq!(same(&rgb(data), "the grid's least").is_ok(), fits);
    }

    // Two tables of 128³ × 4 samples are the 64 MiB a profile may hold, and one more sample is not.
    let cmyk = |tags: &[(&[u8; 4], Vec<u8>)]| build([4, 0, 0, 0], b"prtr", b"CMYK", b"Lab ", tags);
    let large = clut([128, 128, 128]);
    let least = clut([2, 2, 2]);
    let two = [(b"B2A0", large.clone()), (b"B2A1", large.clone())];
    assert_eq!(same(&cmyk(&two), "at the limit"), Ok(()));
    let three = [(b"B2A0", large.clone()), (b"B2A1", large), (b"B2A2", least)];
    let why = same(&cmyk(&three), "past the limit").expect_err("too large");
    assert_eq!(why, "the profile's colour tables exceed the 64 MiB limit");
    // A table that says it is larger than any, in a file that has none of it: nothing is allocated for it.
    for grid in [[255, 255, 255], [255, 255, 64], [161, 161, 161]] {
        let mut stated = clut([2, 2, 2]);
        stated[68..71].copy_from_slice(&grid);
        let why = same(&cmyk(&[(b"B2A0", stated)]), "a stated size").expect_err("refused");
        let within = grid.iter().map(|&g| u64::from(g)).product::<u64>() * 16 <= 64 << 20;
        assert_eq!(why.contains("truncated"), within, "{grid:?}: {why}");
    }
}
