//! What `blood/` reads of an ICC profile as a document's, and the profiles it writes, against the Rust they replaced
//! (`common/icc_{oracle,builtin_oracle,encode_refusal_oracle}.rs`): the model, the name on malformed text, the description and
//! every twin, for the profiles this machine has and made ones, cut at every length and spoilt in a few hundred thousand ways;
//! the built-ins byte for byte; and the refusals' sentences.

use doctored_core::blood::probe_icc as live;
use doctored_core::icc::{self, IccProfile};

use crate::icc_builtin_oracle::{self as builtin, Builtin};
use crate::icc_encode_refusal_oracle as refusal;
use crate::icc_inputs::{curve, profiles, spoil};
use crate::icc_lut_builders::{build, tag_desc, tag_wtpt};
use crate::icc_oracle::{self as oracle, MAX_DRDC_BLOB_LEN};
use crate::random_bits::Random;

const BUILTINS: [Builtin; 4] = [
    Builtin::Srgb,
    Builtin::DisplayP3,
    Builtin::AdobeRgb,
    Builtin::ProPhotoRgb,
];

const SUFFIXES: [&str; 3] = [
    "",
    builtin::LINEAR_TWIN_SUFFIX,
    builtin::GRAY_LINEAR_TWIN_SUFFIX,
];

fn long(v: usize) -> [u8; 4] {
    (v as u32).to_be_bytes()
}

/// UTF-16 units and Latin-1 bytes a name turns on: spaces of both kinds, controls, ends, surrogates of each half.
const UNITS: [u16; 26] = [
    0, 9, 0x20, 0x1F, 0x7F, 0x80, 0x85, 0x9F, 0xA0, 0xAD, 0xFF, 0x41, 0x2003, 0x200B, 0x3000,
    0xFEFF, 0xFFFD, 0xFFFF, 0xD7FF, 0xD800, 0xDBFF, 0xDC00, 0xDFFF, 0xE000, 0xD83D, 0xDE00,
];

fn units(random: &mut Random) -> Vec<u16> {
    let count = match random.below(4) {
        0 => random.below(4),
        1 => 124 + random.below(12),
        _ => random.below(20),
    };
    let kind = random.below(3);
    (0..count)
        .map(|_| match kind {
            0 => 0x41 + random.below(26) as u16,
            1 if random.below(4) > 0 => 0x61,
            _ if random.below(8) == 0 => random.next() as u16,
            _ => UNITS[random.below(UNITS.len())],
        })
        .collect()
}

/// A name in one of its three types, or in none, well made or with a count, an offset or an end that is off.
fn name_tag(random: &mut Random) -> Vec<u8> {
    if random.below(4) == 0 {
        let names = [
            "sRGB IEC61966-2.1",
            "Display P3",
            "Adobe RGB (1998)",
            "ProPhoto RGB",
            "Dot Gain 20%",
            "sGray",
            "Gray Gamma 2.2",
            "Made",
        ];
        let name = names[random.below(names.len())];
        return tag_desc(&format!("{name}{}", SUFFIXES[random.below(3)]));
    }
    let text = units(random);
    let latin: Vec<u8> = text.iter().map(|&u| u as u8).collect();
    let odd = |random: &mut Random, right: usize| match random.below(8) {
        0 => right.saturating_sub(random.below(5)),
        1 => right + random.below(5),
        2 => [0, u32::MAX as usize, 1 << 31][random.below(3)],
        _ => right,
    };
    match random.below(5) {
        0 | 1 => {
            let count = odd(random, latin.len() + 1);
            let tail = vec![0; random.below(3) * random.below(40)];
            [b"desc\0\0\0\0", &long(count)[..], &latin, &[0], &tail].concat()
        }
        2 | 3 => {
            let records = odd(random, 1);
            let size = odd(random, 12);
            let (length, offset) = (odd(random, 2 * text.len()), odd(random, 28));
            let head = [
                &b"mluc\0\0\0\0"[..],
                &long(records),
                &long(size),
                b"enUS",
                &long(length),
                &long(offset),
            ];
            let mut out = head.concat();
            out.extend(text.iter().flat_map(|u| u.to_be_bytes()));
            out
        }
        _ => {
            let kind = if random.below(4) == 0 {
                b"tExt"
            } else {
                b"text"
            };
            let mut out = [&kind[..], &[0; 4], &latin].concat();
            out.truncate(out.len() - random.below(8));
            out
        }
    }
}

/// A profile of RGB's six tags or of Gray's one, with what a twin takes from it, some of it missing or of another type.
fn document(random: &mut Random) -> Vec<u8> {
    let gray = random.below(3) == 0;
    let mut tags: Vec<(&[u8; 4], Vec<u8>)> = Vec::new();
    if random.below(8) > 0 {
        tags.push((b"desc", name_tag(random)));
    }
    match random.below(4) {
        0 => {}
        1 => tags.push((b"cprt", b"mluc\0\0\0\0\0\0\0\0".to_vec())),
        _ => tags.push((
            b"cprt",
            [&b"text\0\0\0\0"[..], &vec![b'c'; random.below(9)], &[0]].concat(),
        )),
    }
    if random.below(4) > 0 {
        tags.push((b"wtpt", tag_wtpt([0.9505, 1.0, 1.0891])));
    }
    if random.below(2) == 0 {
        let mut chad = b"sf32\0\0\0\0".to_vec();
        for _ in 0..9 {
            chad.extend((random.next() as u32 >> random.below(20)).to_be_bytes());
        }
        chad.truncate(44 - random.below(3) * random.below(5));
        tags.push((b"chad", chad));
    }
    let identities = [
        b"curv\0\0\0\0\0\0\0\0".to_vec(),
        b"curv\0\0\0\0\0\0\0\x01\x01\0".to_vec(),
        b"curv\0\0\0\0\0\0\0\x01\x01\x01".to_vec(),
    ];
    let straight = random.below(3) == 0;
    let tone = |random: &mut Random| {
        if straight && random.below(8) > 0 {
            identities[random.below(3)].clone()
        } else {
            curve(random)
        }
    };
    if gray {
        if random.below(12) > 0 {
            tags.push((b"kTRC", tone(random)));
        }
    } else {
        // A built-in's columns, on them or near the tolerance, or any.
        let columns = BUILTINS[random.below(4)].columns();
        let off = [0, 0, 3, 40, 3000][random.below(5)];
        for (sig, column) in [b"rXYZ", b"gXYZ", b"bXYZ"].into_iter().zip(columns) {
            let moved = column.map(|v| v + random.below(2 * off + 1) as i32 - off as i32);
            tags.push((sig, builtin::xyz_tag(moved)));
        }
        let shared = tone(random);
        for sig in [b"rTRC", b"gTRC", b"bTRC"] {
            let own = random.below(3) == 0;
            tags.push((sig, if own { tone(random) } else { shared.clone() }));
        }
    }
    if random.below(8) == 0 && tags.len() > 1 {
        tags.remove(random.below(tags.len()));
    }
    if tags.is_empty() {
        // What spoils a profile looks for a tag.
        tags.push((b"none", vec![0; 8]));
    }
    let class = [b"mntr", b"mntr", b"spac", b"scnr", b"link", b"nmcl"][random.below(6)];
    let version = [
        [2, 0x10, 0, 0],
        [4, 0x30, 0, 0],
        (random.next() as u32).to_be_bytes(),
    ];
    let space = if gray { b"GRAY" } else { b"RGB " };
    build(version[random.below(3)], class, space, b"XYZ ", &tags)
}

/// What the two make of `bytes`: 1 for a document's matrix profile, 2 for another a document may carry, 0 for the rest.
/// `whole` asks for the description too, which walks a model's curves.
fn same(bytes: &[u8], whole: bool, case: &str) -> usize {
    let (mut name, mut wanted) = ("before".to_string(), "before".to_string());
    let kind = icc::inspect(bytes, &mut name);
    let want = oracle::inspect(bytes, &mut wanted);
    assert_eq!(
        format!("{kind:?}"),
        format!("{want:?}"),
        "{case}: what it is"
    );
    assert_eq!(name, wanted, "{case}: the name");
    if whole {
        let (made, want) = (icc::describe_json(bytes), oracle::describe_json(bytes));
        assert_eq!(made, want, "{case}: the description");
    }

    let twin = live::gray_twin(bytes);
    assert!(
        twin == builtin::twin_blob(bytes),
        "{case}: the RGB twin, {:?}",
        twin.err()
    );
    let linear = live::gray_linear_twin(bytes);
    assert!(
        linear == builtin::gray_linear_twin(bytes),
        "{case}: the linear Gray twin"
    );
    for gray in [bytes, &linear] {
        let source = live::gray_linear_twin_source(gray);
        let want = builtin::gray_linear_twin_source(gray).map(|space| space as usize);
        assert_eq!(source, want, "{case}: the Gray twin's source");
    }

    let (got, want) = (IccProfile::parse(bytes), oracle::IccProfile::parse(bytes));
    assert_eq!(
        got.is_some(),
        want.is_some(),
        "{case}: whether a document may carry it"
    );
    let (Some(got), Some(want)) = (got, want) else {
        return 0;
    };
    assert_eq!(got.name(), want.name(), "{case}: the name");
    assert!(got.bytes()[..] == *want.bytes(), "{case}: the bytes");
    // `Debug` writes each number so that it reads back as itself, and the two models have the same fields.
    let (model, wanted) = (got.model(), want.model());
    assert_eq!(
        format!("{model:?}"),
        format!("{wanted:?}"),
        "{case}: the model"
    );
    assert_eq!(
        got.lut().is_some(),
        want.lut().is_some(),
        "{case}: the tables"
    );
    let chad = live::chromatic_adaptation(&got);
    assert_eq!(chad, want.chromatic_adaptation(), "{case}: the chad");

    let twin = live::linear_twin(&got);
    assert!(
        twin == builtin::linear_twin(&want),
        "{case}: the linear twin"
    );
    for bytes in [bytes, &twin] {
        let (got, want) = (IccProfile::parse(bytes), oracle::IccProfile::parse(bytes));
        assert_eq!(got.is_some(), want.is_some(), "{case}: the twin");
        if let (Some(got), Some(want)) = (got, want) {
            let source = live::linear_twin_source(&got);
            let want = builtin::linear_twin_source(&want).map(|which| which as usize);
            assert_eq!(source, want, "{case}: the twin's source");
        }
    }
    if model.is_some() {
        1
    } else {
        2
    }
}

#[test]
fn blood_reads_every_document_profile_here_as_rust_did() {
    let mut met = [0usize; 3];
    let all = profiles();
    for (name, bytes) in &all {
        met[same(bytes, true, name)] += 1;
    }
    assert!(met[0] > 4 && met[1] > 4, "{met:?}");
    let mut agreed = 0;
    for (a, first) in &all {
        for (b, second) in &all {
            let made = icc::describes_same_space(first, second);
            let want = oracle::describes_same_space(first, second);
            assert_eq!(made, want, "{a} and {b}");
            agreed += usize::from(made && first != second);
        }
    }
    assert!(agreed > 0, "no two profiles share a space");
}

#[test]
fn blood_reads_made_documents_and_spoilt_ones_as_rust_did() {
    let mut random = Random(71);
    let mut met = [[0usize; 3]; 2];
    for round in 0..6_000 {
        let made = document(&mut random);
        met[0][same(&made, round % 4 == 0, &format!("made {round}"))] += 1;
        for turn in 0..50 {
            let mut bytes = made.clone();
            spoil(&mut random, &mut bytes);
            let whole = (50 * round + turn) % 97 == 0;
            met[1][same(&bytes, whole, &format!("made {round}, spoilt {turn}"))] += 1;
        }
    }
    let enough = met[0].iter().all(|&n| n > 100) && met[1].iter().all(|&n| n > 5_000);
    assert!(enough, "{met:?}");
}

#[test]
fn blood_reads_a_document_cut_at_every_length_as_rust_did() {
    let mut random = Random(72);
    for which in 0..60 {
        let bytes = document(&mut random);
        for length in 0..=bytes.len() {
            let mut cut = bytes[..length].to_vec();
            same(&cut, length % 41 == 0, &format!("{which} cut at {length}"));
            if length >= 4 {
                cut[..4].copy_from_slice(&long(length));
                same(
                    &cut,
                    length % 43 == 0,
                    &format!("{which} ending at {length}"),
                );
            }
        }
    }
}

#[test]
fn blood_reads_a_name_of_any_text_as_rust_did() {
    let mut random = Random(73);
    let mut met = [0usize; 4];
    for round in 0..400_000 {
        let tag = name_tag(&mut random);
        let bytes = build(
            [2, 0, 0, 0],
            b"mntr",
            b"RGB ",
            b"XYZ ",
            &[(b"desc", tag.clone())],
        );
        let (mut name, mut want) = (String::new(), String::new());
        icc::inspect(&bytes, &mut name);
        oracle::inspect(&bytes, &mut want);
        assert_eq!(name, want, "{round}: {tag:02x?}");
        met[0] += usize::from(want == "Untitled profile");
        met[1] += usize::from(want.contains('\u{FFFD}'));
        met[2] += usize::from(want.chars().any(|c| c > '\u{FFFF}'));
        met[3] += usize::from(want.chars().count() == 128);
    }
    assert!(met.iter().all(|&n| n > 1_000), "{met:?}");
}

#[test]
fn blood_keeps_the_longest_profile_a_document_carries_where_rust_did() {
    let small = builtin::blob(Builtin::Srgb);
    for (declared, held, fits) in [
        (MAX_DRDC_BLOB_LEN, MAX_DRDC_BLOB_LEN, true),
        (MAX_DRDC_BLOB_LEN, MAX_DRDC_BLOB_LEN + 9, true),
        (MAX_DRDC_BLOB_LEN + 1, MAX_DRDC_BLOB_LEN + 1, false),
        (MAX_DRDC_BLOB_LEN + 1, MAX_DRDC_BLOB_LEN, false),
        (small.len(), MAX_DRDC_BLOB_LEN + 1, true),
    ] {
        let mut bytes = small.to_vec();
        bytes.resize(held, 0);
        bytes[..4].copy_from_slice(&long(declared));
        let case = format!("{declared} of {held}");
        assert_eq!(same(&bytes, false, &case) > 0, fits, "{case}");
    }
}

#[test]
fn blood_writes_every_built_in_as_rust_did() {
    let made = [
        IccProfile::srgb(),
        IccProfile::display_p3(),
        IccProfile::adobe_rgb(),
        IccProfile::prophoto_rgb(),
    ];
    for (got, which) in made.iter().zip(BUILTINS) {
        assert_eq!(got.bytes()[..], *builtin::blob(which), "{which:?}");
        assert_eq!(got.name(), which.display_name());
        let model = format!("{:?}", got.model().expect("a model"));
        assert_eq!(model, format!("{:?}", builtin::model(which)), "{which:?}");
        assert_eq!(same(got.bytes(), true, which.display_name()), 1);
        // Its twin is known again, by its place.
        let twin = IccProfile::parse(&live::linear_twin(got)).expect("a profile");
        assert_eq!(live::linear_twin_source(&twin), Some(which as usize));
        let twin = live::linear_twin(&twin);
        same(&twin, true, "a twin's own");
    }
    let spaces = crate::gray_working_oracle::GrayWorkingSpace::ALL;
    let grays = live::gray_builtins();
    assert_eq!(grays.len(), spaces.len());
    for (at, (gray, space)) in grays.iter().zip(spaces).enumerate() {
        assert_eq!(*gray, builtin::gray_blob(space), "{space:?}");
        same(gray, true, builtin::gray_name(space));
        same(&live::gray_twin(gray).expect("a twin"), true, "an RGB twin");
        let twin = live::gray_linear_twin(gray);
        assert_eq!(live::gray_linear_twin_source(&twin), Some(at));
    }
    assert_eq!(live::lab_twin(), builtin::lab_twin_blob());
    assert_eq!(same(live::lab_twin(), true, "the Lab twin"), 2);
}

#[test]
fn blood_words_every_refusal_as_rust_did() {
    let mut random = Random(74);
    let mut names: Vec<String> = [
        "",
        "sRGB",
        "“quoted”",
        "a\nb",
        "\u{1F600}",
        "$name ${x} {0} \\ \"",
    ]
    .map(String::from)
    .to_vec();
    names.push("long ".repeat(20_000));
    names.extend((0..2_000).map(|_| String::from_utf16_lossy(&units(&mut random))));
    for (at, name) in names.iter().enumerate() {
        let layer = &names[(at * 7 + 1) % names.len()];
        let want = [
            refusal::destination_sentence("export", name),
            refusal::destination_sentence("convert", name),
            refusal::own_profile_sentence(name),
            refusal::linear_light_assign_sentence(name),
            refusal::artwork_assign_sentence(name),
            refusal::calibrated_assign_sentence(name, layer),
            refusal::float_model_sentence(false, name),
            refusal::float_model_sentence(true, name),
            refusal::float_assign_curve_sentence(name),
        ];
        assert_eq!(live::refusals(name, layer), want, "{name:?}");
    }
}
