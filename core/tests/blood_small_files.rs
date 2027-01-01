//! The HEIF facts, the zipped bundle and the preset files (`blood/heif_container.blood`, `zip_store.blood`, `adjustment_preset_file.blood`,
//! `cmyk_preset_file.blood` and `hdr_toning_preset_file.blood`) against the Rust they replaced: every form, cut at every length, every byte spoilt
//! and at random, and each cap from both sides.

use doctored_core::blood::probe_adjustments::{cmyk_preset, preset};
use doctored_core::blood::probe_small_files as live;
use doctored_core::heif_container as heif_live;
use serde_json::Value;

use crate::random_bits::Random;
use crate::{
    adjustment_preset_file_oracle as preset_old, cmyk_preset_file_oracle as cmyk_old,
    hdr_toning_preset_file_oracle as hdt_old, heif_container_oracle as heif_old,
    zip_store_oracle as zip_old,
};

/// `bytes` whole, cut at every length, every byte at a few values, and spoilt at random `rounds` times.
fn spoilt(r: &mut Random, bytes: &[u8], rounds: usize, mut same: impl FnMut(&[u8])) {
    same(bytes);
    for at in 0..bytes.len() {
        same(&bytes[..at]);
    }
    let mut held = bytes.to_vec();
    for at in 0..held.len() {
        for value in [
            0,
            1,
            2,
            0x7F,
            0x80,
            0xFF,
            held[at] ^ 1,
            held[at].wrapping_add(1),
        ] {
            let was = std::mem::replace(&mut held[at], value);
            same(&held);
            held[at] = was;
        }
    }
    for _ in 0..rounds {
        let mut held = bytes.to_vec();
        for _ in 0..1 + r.below(4) {
            if held.is_empty() {
                break;
            }
            let at = r.below(held.len());
            match r.below(5) {
                0 => held[at] = r.next() as u8,
                1 => held[at] = r.below(4) as u8,
                2 => {
                    drop(held.drain(at..(at + r.below(9)).min(bytes.len()).min(held.len()).max(at)))
                }
                3 => held.insert(at, r.next() as u8),
                _ => {
                    let from = r.below(held.len());
                    held[at] = held[from];
                }
            }
        }
        same(&held);
    }
}

// ------------------------------------------------------------------- HEIF --

/// A box in one of the size forms.
fn boxed(r: &mut Random, kind: &[u8; 4], body: &[u8], last: bool) -> Vec<u8> {
    let mut out = match r.below(if last { 6 } else { 5 }) {
        0 => {
            let mut out = vec![0, 0, 0, 1];
            out.extend(kind);
            out.extend((body.len() as u64 + 16).to_be_bytes());
            out
        }
        5 => [&[0; 4], &kind[..]].concat(),
        _ => [&(body.len() as u32 + 8).to_be_bytes(), &kind[..]].concat(),
    };
    out.extend(body);
    out
}

fn item(version: u8, id: u32) -> Vec<u8> {
    if version == 0 {
        (id as u16).to_be_bytes().to_vec()
    } else {
        id.to_be_bytes().to_vec()
    }
}

/// A file with every box the walk reads, several of each, in any order.
fn heif(r: &mut Random) -> Vec<u8> {
    let primary = 1 + r.below(3) as u32;
    let mut properties = Vec::new();
    let count = r.below(5);
    for i in 0..count {
        let body = match r.below(4) {
            0 => b"prof\0\0\0\x08icc.".to_vec(),
            1 => vec![0; 12],
            _ => [
                &b"nclx\0\x01\0\x0d"[..],
                &(r.below(12) as u16).to_be_bytes(),
                &[0x80],
            ]
            .concat(),
        };
        let kind = if body.len() == 12 && body[0] == 0 {
            b"ispe"
        } else {
            b"colr"
        };
        properties.extend(boxed(r, kind, &body, i + 1 == count));
    }
    let mut iprp = boxed(r, b"ipco", &properties, false);
    for _ in 0..r.below(3) {
        let (version, wide) = (r.below(2) as u8, r.below(2) as u8);
        let mut body = vec![version, 0, 0, wide];
        let entries = r.below(4);
        body.extend((entries as u32).to_be_bytes());
        for _ in 0..entries {
            body.extend(item(version, 1 + r.below(3) as u32));
            let associations = r.below(4);
            body.push(associations as u8);
            for _ in 0..associations {
                let past = usize::from(r.below(20) == 0);
                let index = r.below(count + 1 + past) as u16;
                if wide == 1 {
                    body.extend((index | (r.below(2) as u16) << 15).to_be_bytes());
                } else {
                    body.push(index as u8 | (r.below(2) as u8) << 7);
                }
            }
        }
        iprp.extend(boxed(r, b"ipma", &body, false));
    }
    let version = r.below(2) as u8;
    let mut iref = vec![version, 0, 0, 0];
    for _ in 0..r.below(4) {
        let to = r.below(3);
        let mut body = item(version, 1 + r.below(3) as u32);
        body.extend((to as u16).to_be_bytes());
        for _ in 0..to {
            body.extend(item(version, r.below(5) as u32));
        }
        let kind = [b"prem", b"auxl"][r.below(2)];
        iref.extend(boxed(r, kind, &body, false));
    }
    let version = r.below(2) as u8;
    let pitm = [&[version, 0, 0, 0][..], &item(version, primary)].concat();
    let mut meta = vec![0; 4];
    for _ in 0..1 + r.below(5) {
        let (kind, body) = [
            (b"pitm", &pitm),
            (b"iprp", &iprp),
            (b"iref", &iref),
            (b"hdlr", &pitm),
        ][r.below(4)];
        meta.extend(boxed(r, kind, body, false));
    }
    for (kind, body) in [(b"pitm", &pitm), (b"iprp", &iprp), (b"iref", &iref)] {
        if r.below(8) > 0 {
            meta.extend(boxed(r, kind, body, false));
        }
    }
    let mut out = boxed(r, b"ftyp", b"avif\0\0\0\0avif", false);
    if r.below(3) == 0 {
        out.extend(boxed(r, b"free", &[7; 9], false));
    }
    let last = r.below(2) == 0;
    out.extend(boxed(r, b"meta", &meta, last));
    if !last {
        out.extend(boxed(r, b"mdat", &[1, 2, 3], true));
    }
    out
}

#[test]
fn a_heifs_facts_are_the_same() {
    let mut r = Random(4181);
    let (mut matrices, mut references) = (0, 0);
    let mut same = |file: &[u8]| {
        let facts = heif_live::primary_color_facts(file);
        assert_eq!(facts, heif_old::primary_color_facts(file), "{file:?}");
        matrices += usize::from(facts.is_ok_and(|f| f.matrix_coefficients.is_some()));
        let place = heif_live::premultiplied_reference(file);
        assert_eq!(place, heif_old::premultiplied_reference(file), "{file:?}");
        references += usize::from(place.is_ok_and(|p| p.is_some()));
    };
    for _ in 0..30_000 {
        same(&heif(&mut r));
    }
    for _ in 0..150 {
        let file = heif(&mut r);
        spoilt(&mut r, &file, 2_000, &mut same);
    }
    // Sizes past the file, past 32 bits and past what an address holds.
    for size in [
        0,
        1,
        7,
        8,
        15,
        16,
        17,
        23,
        24,
        25,
        u64::from(u32::MAX),
        1 << 32,
        u64::MAX - 7,
        u64::MAX,
    ] {
        for kind in [b"ftyp", b"meta"] {
            let wide = [&1u32.to_be_bytes()[..], kind, &size.to_be_bytes(), &[0; 8]].concat();
            same(&wide);
            same(&[b"\0\0\0\x08ftyp", &wide[..]].concat());
            let short = [&(size as u32).to_be_bytes()[..], kind, &[0; 16]].concat();
            same(&short);
            same(&[b"\0\0\0\x08ftyp", &short[..]].concat());
        }
    }
    assert!(
        matrices > 10_000 && references > 10_000,
        "{matrices} {references}"
    );
}

// --------------------------------------------------------------------- zip --

const NAMES: [&str; 30] = [
    "b.draction/action.json",
    "b.draction/assets/a.png",
    "b.draction/",
    "__MACOSX/b",
    "b/.DS_Store",
    ".x",
    "b/._a",
    "a",
    "A",
    "é",
    "É",
    "ß",
    "SS",
    "İ",
    "i̇",
    "ΟΣ",
    "ος",
    "οσ",
    "/a",
    "a//b",
    "../a",
    "a/..",
    "a/./b",
    "a\\b",
    "c:",
    "a\0b",
    "a\n\"'\\\u{7f}\u{1F3A8}",
    "a/b/",
    "a/b",
    "",
];

fn crc(data: &[u8]) -> u32 {
    crc32fast::hash(data)
}

/// An archive made by hand: every field may be one a reader refuses.
fn zip(r: &mut Random, names: &[String]) -> Vec<u8> {
    let odd = |r: &mut Random| r.below(40) == 0;
    let (mut out, mut central) = (vec![5; r.below(3)], Vec::new());
    for name in names {
        let folder = name.ends_with('/') && r.below(20) > 0;
        let data: Vec<u8> = (0..if folder { 0 } else { r.below(40) })
            .map(|i| (i / 5) as u8)
            .collect();
        let deflated = r.below(2) == 0;
        let mut body = if deflated {
            miniz_oxide::deflate::compress_to_vec(&data, 6)
        } else {
            data.clone()
        };
        if odd(r) {
            body.push(0);
        }
        let method = if odd(r) {
            12
        } else if deflated {
            8u16
        } else {
            0
        };
        let sum = if odd(r) { 7 } else { crc(&data) };
        let (stored, size) = (body.len() as u32, data.len() as u32 + u32::from(odd(r)));
        let (at, extra) = (out.len() as u32, r.below(3) * 5);
        out.extend(b"PK\x03\x04\x14\0\0\x08\0\0\0\0\x21\0");
        // A deferred local header has none of these, as Archive Utility's.
        let here = if r.below(2) == 0 {
            [0; 3]
        } else {
            [sum, stored, size]
        };
        here.iter().for_each(|v| out.extend(v.to_le_bytes()));
        out.extend((name.len() as u16).to_le_bytes());
        out.extend((extra as u16).to_le_bytes());
        let local = if odd(r) {
            name.replace('a', "b")
        } else {
            name.clone()
        };
        out.extend(local.bytes());
        out.extend(vec![9; extra]);
        out.extend(&body);
        if here[0] == 0 {
            out.extend(b"PK\x07\x08");
            [sum, stored, size]
                .iter()
                .for_each(|v| out.extend(v.to_le_bytes()));
        }
        central.extend(b"PK\x01\x02\x14");
        central.push(if r.below(3) == 0 { 3 } else { 0 });
        central.extend([20, 0]);
        central.extend(
            (if odd(r) {
                1u16 << [0, 6][r.below(2)]
            } else {
                1 << 11 | 8
            })
            .to_le_bytes(),
        );
        central.extend(method.to_le_bytes());
        central.extend([0, 0, 0x21, 0]);
        let wide = |r: &mut Random, v: u32| if r.below(200) == 0 { u32::MAX } else { v };
        for v in [sum, wide(r, stored), wide(r, size)] {
            central.extend(v.to_le_bytes());
        }
        let extra: &[u8] = match r.below(30) {
            0 => &[1, 0, 2, 0, 0, 0],
            1 => &[9, 0, 0, 0, 1, 0, 0, 0],
            2 => &[9, 0, 9, 0, 1, 0, 0, 0],
            3..9 => &[7, 0, 3, 0, 1, 1, 1],
            _ => &[],
        };
        let comment = r.below(3);
        for v in [name.len(), extra.len(), comment, usize::from(odd(r)), 0] {
            central.extend((v as u16).to_le_bytes());
        }
        let mode = [0u32, 0o100_644, 0o40_755, 0o120_777][r.below(4)];
        central.extend((mode << 16).to_le_bytes());
        central.extend(wide(r, at).to_le_bytes());
        central.extend(name.bytes());
        central.extend(extra);
        central.extend(vec![b'c'; comment]);
    }
    let start = out.len() as u32;
    out.extend(&central);
    if r.below(60) == 0 {
        out.extend(b"PK\x06\x07");
        out.extend([0; 16]);
    }
    out.extend(b"PK\x05\x06");
    let count = names.len() as u16;
    let (here, all) = (count, if odd(r) { count + 1 } else { count });
    for v in [u16::from(odd(r)), 0, here, all] {
        out.extend(v.to_le_bytes());
    }
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    let comment = [0, 0, 1, 30][r.below(4)];
    out.extend((comment as u16).to_le_bytes());
    out.extend(vec![b' '; comment]);
    out
}

fn some_names(r: &mut Random) -> Vec<String> {
    (0..r.below(5))
        .map(|_| {
            NAMES[if r.below(3) == 0 {
                r.below(NAMES.len())
            } else {
                r.below(8)
            }]
            .to_string()
        })
        .collect()
}

#[test]
fn an_archive_reads_as_it_did() {
    let mut r = Random(4182);
    let (mut read, mut entries) = (0, 0);
    let mut same = |file: &[u8]| {
        let got = live::zip_entries(file);
        assert_eq!(got, zip_old::listed(file), "{file:?}");
        if let Ok(list) = got {
            read += 1;
            entries += list.iter().filter(|entry| entry.data.is_ok()).count();
        }
    };
    for _ in 0..60_000 {
        let names = some_names(&mut r);
        same(&zip(&mut r, &names));
    }
    for _ in 0..60 {
        let names = some_names(&mut r);
        let file = zip(&mut r, &names);
        spoilt(&mut r, &file, 3_000, &mut same);
    }
    assert!(read > 30_000 && entries > 30_000, "{read} {entries}");
}

/// A directory of so many entries that say they hold so much.
fn listed(names: &[String], size: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for name in names {
        let (headers, local) =
            live::zip_headers(name.as_bytes(), (8, 1, [1, u64::from(size), 0])).unwrap();
        out.extend(&headers[local..]);
    }
    let end = live::zip_end(names.len(), out.len(), 0).unwrap();
    out.extend(end);
    out
}

#[test]
fn an_archives_caps_hold_from_both_sides() {
    let same = |file: &[u8]| {
        // No entry's data is there, so nothing is inflated.
        let got = live::zip_entries(file);
        assert_eq!(got, zip_old::listed(file));
        got.map(|list| list.len())
    };
    let names = |n: usize| (0..n).map(|i| format!("b/{i:04}")).collect::<Vec<_>>();
    assert_eq!(same(&listed(&names(1024), 9)), Ok(1024));
    assert_eq!(
        same(&listed(&names(1025), 9)),
        Err("an archive holds at most 1024 entries".into())
    );
    let mib = 1024 * 1024;
    assert!(same(&listed(&names(1), 512 * mib)).is_ok());
    assert!(same(&listed(&names(1), 512 * mib + 1)).is_err());
    assert!(same(&listed(&names(4), 512 * mib)).is_ok());
    assert!(same(&listed(&names(5), 512 * mib)).is_err());
    for n in [254, 255, 256] {
        assert_eq!(
            same(&listed(&["é".repeat(n / 2) + &"a".repeat(n % 2)], 1)).is_ok(),
            n < 256
        );
    }
    // Duplicates among the most entries, first, last and in any order.
    let mut r = Random(4183);
    for _ in 0..50 {
        let mut all = names(1024);
        for i in 0..1024 {
            all.swap(i, r.below(1024));
        }
        let (a, b) = (r.below(1024), r.below(1024));
        all[a] = all[b].to_uppercase();
        assert_eq!(same(&listed(&all, 9)).is_ok(), a == b);
    }
    // The end record's place: after a comment of any length, and the last of two.
    let file = listed(&names(2), 9);
    for comment in [1, 65_534, 65_535, 65_536] {
        let long = [&file[..], &vec![b'x'; comment]].concat();
        assert_eq!(same(&long).is_ok(), comment < 65_536);
    }
    assert!(same(&[&file[..], &file[file.len() - 22..]].concat()).is_ok());
}

#[test]
fn a_name_is_judged_and_shown_as_it_was() {
    let check = |name: &str| {
        assert_eq!(
            live::zip_check_name(name),
            zip_old::check_name(name),
            "{name:?}"
        )
    };
    for c in (0..=0x10FFFF).filter_map(char::from_u32) {
        // A colon has the name shown.
        check(&format!("{c}:"));
    }
    let mut r = Random(4184);
    const PIECES: [&str; 24] = [
        "Σ",
        "σ",
        "ς",
        "Α",
        "b",
        ".",
        "..",
        "/",
        "\u{301}",
        "'",
        "\u{ad}",
        "1",
        " ",
        "İ",
        "I",
        "\u{345}",
        "ǅ",
        "ﬁ",
        ":",
        "\\",
        "\0",
        "\u{1F3A8}",
        "-",
        "aB",
    ];
    for _ in 0..300_000 {
        let name: String = (0..r.below(8))
            .map(|_| PIECES[r.below(PIECES.len())])
            .collect();
        check(&name);
    }
}

#[test]
fn an_entrys_headers_are_the_same_bytes() {
    let mut r = Random(4185);
    let big = [
        0,
        1,
        0xFFFF,
        0x1_0000,
        u64::from(u32::MAX),
        1 << 32,
        u64::MAX,
    ];
    for round in 0..100_000 {
        let name: Vec<u8> = (0..r.below(60)).map(|_| r.next() as u8).collect();
        let mut pick = || {
            if r.below(9) == 0 {
                big[r.below(7)]
            } else {
                r.next() >> 33
            }
        };
        let numbers = (
            (round % 2 * 8) as u16,
            pick() as u32,
            [pick(), pick(), pick()],
        );
        assert_eq!(
            live::zip_headers(&name, numbers),
            zip_old::entry_headers(&name, numbers)
        );
        let (count, central, offset) = (pick() as usize >> 15, pick() as usize, pick());
        assert_eq!(
            live::zip_end(count, central, offset),
            zip_old::end(count, central, offset)
        );
    }
    for n in [65_535, 65_536] {
        let (name, numbers) = (vec![b'a'; n], (0, 0, [0; 3]));
        assert_eq!(
            live::zip_headers(&name, numbers),
            zip_old::entry_headers(&name, numbers)
        );
    }
}

// ------------------------------------------------------------ preset files --

fn words(words: &[u16]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_be_bytes()).collect()
}

/// An `.acv` of so many curves, those past `free` the identity.
fn acv(r: &mut Random, count: usize, free: usize) -> Vec<u8> {
    let mut out = words(&[[1, 4][r.below(2)], count as u16]);
    for index in 0..count {
        if index >= free || r.below(4) == 0 {
            out.extend(words(&[2, 0, 0, 255, 255]));
            continue;
        }
        let n = [2, 2, 3, 5, 19, 0, 1][r.below(7)];
        out.extend(words(&[n as u16]));
        for p in 0..n {
            let past = 256 + usize::from(r.below(60) == 0);
            let input = (p * 255 / 18) as u16 + r.below(9) as u16;
            out.extend(words(&[r.below(past) as u16, input]));
        }
    }
    out.extend(vec![3; r.below(3)]);
    out
}

fn same_acv(file: &[u8]) -> [bool; 2] {
    // The reframed body is the PSD record's, which the core decodes as it did.
    let rgb = preset("acv", file);
    match (preset_old::curves_body(file), &rgb) {
        (Err(why), _) => assert_eq!(rgb, Err(why), "{file:?}"),
        (Ok(_), Err(why)) => assert!(why.starts_with("this Photoshop "), "{why} {file:?}"),
        (Ok(_), Ok(_)) => {}
    }
    let cmyk = cmyk_preset("acv", file);
    assert_eq!(
        cmyk,
        cmyk_old::curves(file).map(|v| v.to_string()),
        "{file:?}"
    );
    [rgb.is_ok(), cmyk.is_ok()]
}

#[test]
fn a_curves_preset_reads_as_it_did() {
    let mut r = Random(4186);
    let mut read = [0; 2];
    let mut same = |file: &[u8]| {
        let ok = same_acv(file);
        read = [0, 1].map(|i| read[i] + usize::from(ok[i]));
    };
    for count in 0..40 {
        for free in [0, 3, 4, 5, 6] {
            for _ in 0..60 {
                same(&acv(&mut r, count, free));
            }
        }
    }
    for count in [1, 4, 5, 6] {
        for _ in 0..8 {
            let file = acv(&mut r, count, 5);
            spoilt(&mut r, &file, 3_000, &mut same);
        }
    }
    assert!(read[0] > 2_000 && read[1] > 2_000, "{read:?}");
}

/// The reframed bytes themselves: a body of each kind decoded from the reframe as from the record it is.
#[test]
fn a_curves_presets_body_is_the_records() {
    use doctored_core::blood::probe_small_files::preset_body;
    let mut r = Random(4187);
    for _ in 0..60_000 {
        let (count, free) = (r.below(36), r.below(7));
        let mut file = acv(&mut r, count, free);
        if r.below(2) == 0 {
            let at = r.below(file.len());
            file[at] = r.next() as u8;
        }
        assert_eq!(
            preset_body(&file),
            preset_old::curves_body(&file),
            "{file:?}"
        );
    }
}

#[test]
fn an_extension_names_the_record_it_did() {
    let mut r = Random(4188);
    let mut known = 0;
    for _ in 0..200_000 {
        let name: String = (0..2 + r.below(3))
            .map(|_| b"acvlhuepbwACVLHUEPBW.K"[r.below(22)] as char)
            .collect();
        let want = preset_old::key_of(&name);
        known += usize::from(want.is_some());
        assert_eq!(live::preset_key(&name), want, "{name}");
    }
    for name in [
        "acv", "ALV", "Ahu", "eap", "blw", "chA", "", "ac", "acvx", "é", "aKv", ".acv",
    ] {
        assert_eq!(live::preset_key(name), preset_old::key_of(name), "{name}");
    }
    assert!(known > 300, "{known}");
}

#[test]
fn a_cmyk_levels_preset_reads_as_it_did() {
    let mut r = Random(4189);
    let mut read = 0;
    let mut same = |file: &[u8]| {
        let got = cmyk_preset("alv", file);
        assert_eq!(
            got,
            cmyk_old::levels(file).map(|v| v.to_string()),
            "{file:?}"
        );
        read += usize::from(got.is_ok());
    };
    for _ in 0..40 {
        let mut stored = vec![2];
        for _ in 0..29 {
            let floor = r.below(200) as u16;
            let record = [
                floor,
                floor + 1 + r.below(50) as u16,
                0,
                255 - r.below(2) as u16,
                [10, 100, 999][r.below(3)],
            ];
            stored.extend(if r.below(3) == 0 {
                [0, 255, 0, 255, 100]
            } else {
                record
            });
        }
        spoilt(&mut r, &words(&stored), 2_000, &mut same);
    }
    assert!(read > 20_000, "{read}");
}

/// An HDR Toning preset.
fn hdt(r: &mut Random) -> Vec<u8> {
    let value = |r: &mut Random, low: f32, high: f32| (low + r.unit() * (high - low)).to_be_bytes();
    let mut out = b"hdrt\0\0\0\x03".to_vec();
    out.extend(value(r, 0.1, 4.0));
    out.extend([0, 0, 0, 2]);
    let units = [1, 8, 256][r.below(3)];
    out.extend((units as u32).to_be_bytes());
    out.extend(vec![65; 2 * units]);
    let count = 2 + r.below(15);
    out.extend(words(&[2, count as u16]));
    for p in 0..count {
        let v = (p * 255 / (count - 1)) as u16;
        out.extend(words(&[v, v]));
    }
    out.extend((0..count).map(|_| u8::from(r.below(4) > 0)));
    out.extend([0; 8]);
    out.extend(value(r, 1.0, 500.0));
    out.extend([0, 0, 0, 3]);
    out.extend([6; 8]);
    out.extend(b"hdra\0\0\0\x06");
    for (low, high) in [
        (-5.0, 5.0),
        (-100.0, 100.0),
        (-300.0, 300.0),
        (-100.0, 100.0),
        (-100.0, 100.0),
        (0.1, 2.0),
        (-100.0, 100.0),
    ] {
        out.extend(value(r, low, high));
    }
    out.extend([r.below(2) as u8, 9]);
    out
}

#[test]
fn a_toning_preset_reads_as_it_did() {
    let mut r = Random(4190);
    let mut read = 0;
    let mut same = |file: &[u8]| {
        let got = live::hdt(file);
        match hdt_old::decode(file) {
            Err(why) => assert_eq!(got, Err(why), "{file:?}"),
            Ok((arguments, report)) => match got {
                Ok(found) => {
                    read += 1;
                    assert_eq!(
                        found,
                        (Value::Object(arguments).to_string(), report),
                        "{file:?}"
                    );
                }
                // The request's own ranges, whose sentence is its parser's.
                Err(why) => assert!(
                    why.starts_with("this hdr toning preset cannot be used: "),
                    "{why}"
                ),
            },
        }
    };
    for _ in 0..5_000 {
        same(&hdt(&mut r));
    }
    for _ in 0..40 {
        let file = hdt(&mut r);
        spoilt(&mut r, &file, 3_000, &mut same);
    }
    // Every f32's shortest decimal, in the one value with no range of its own to meet first.
    assert!(read > 20_000, "{read}");
}
