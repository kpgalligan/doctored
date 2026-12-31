//! File Info's limits and which packets an edit writes, in `blood/file_info.blood` against the Rust it replaced
//! (`common/file_info_write_oracle.rs`).

use std::sync::Arc;

use doctored_core::file_info::{self, FileInfo};
use doctored_core::metadata::Metadata;

use crate::blood_file_info::{packet as exif, run};
use crate::file_info_replaced_oracle as info;
use crate::file_info_write_oracle as oracle;
use crate::random_bits::Random;
use crate::xmp_inputs;

const CAP: usize = 16 * 1024 * 1024;

fn text(random: &mut Random, most: usize) -> String {
    let pieces = [
        "a", "b; ", "é", "漢字", "😀", " ", "\u{A0}", "\u{3000}", "\t", "\n", "\r\n", "\0",
        "\u{85}", "\u{7F}", "<&>\"'", "]]>", "\u{2028}", "\u{FEFF}",
    ];
    // Mostly without what is refused.
    let kinds = if random.below(12) == 0 {
        pieces.len()
    } else {
        8
    };
    (0..random.below(most + 1))
        .map(|_| pieces[random.below(kinds)])
        .collect()
}

fn an_info(random: &mut Random) -> FileInfo {
    let list = |random: &mut Random| (0..random.below(4)).map(|_| text(random, 4)).collect();
    if random.below(8) == 0 {
        return FileInfo::default();
    }
    FileInfo {
        creator: list(random),
        copyright: text(random, 5),
        description: text(random, 9),
        keywords: list(random),
    }
}

/// Writes `info` both ways: the same packets, and the same of them the document's own.
fn same(metadata: &Metadata, info: &FileInfo) -> Result<Metadata, String> {
    let got = file_info::write(metadata, info);
    let want = oracle::write(metadata, info);
    if got != want {
        let short = |m: &Metadata| [&m.xmp, &m.iptc, &m.exif].map(|p| p.as_ref().map(|p| p.len()));
        panic!(
            "{info:?}: {:?} {:?}",
            got.map(|m| short(&m)),
            want.map(|m| short(&m))
        );
    }
    if let (Ok(got), Ok(want)) = (&got, &want) {
        let kept = |m: &Metadata| {
            let own = |a: &Option<Arc<[u8]>>, b: &Option<Arc<[u8]>>| match (a, b) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            };
            [
                own(&m.xmp, &metadata.xmp),
                own(&m.iptc, &metadata.iptc),
                own(&m.exif, &metadata.exif),
            ]
        };
        assert_eq!(kept(got), kept(want), "{info:?}");
    }
    got
}

#[test]
fn an_edit_writes_the_same_packets() {
    let mut random = Random(4430);
    let mut said = std::collections::BTreeMap::<String, usize>::new();
    // How many edits made, changed, kept and removed each packet.
    let mut fates = [[0; 4]; 3];
    for _ in 0..60_000 {
        let held = |random: &mut Random, packet: Vec<u8>| match random.below(12) {
            0..=3 => None,
            4 => Some(Arc::from([])),
            _ => Some(Arc::from(packet)),
        };
        let packet = xmp_inputs::packet(&mut random, 2, 3);
        let xmp = held(&mut random, packet);
        let packet = run(&mut random);
        let iptc = held(&mut random, packet);
        let packet = exif(&mut random, 0);
        let mut document = Metadata {
            xmp,
            iptc,
            exif: held(&mut random, packet),
        };
        // An edit over an edit, and the same one again.
        for _ in 0..3 {
            let info = an_info(&mut random);
            let checked = info.clone().checked();
            assert_eq!(checked, oracle::checked(info.clone()));
            let next = match same(&document, &info) {
                Ok(next) => next,
                Err(why) => {
                    *said.entry(why).or_default() += 1;
                    continue;
                }
            };
            let slots = |m: &Metadata| [m.xmp.clone(), m.iptc.clone(), m.exif.clone()];
            for (fate, (old, new)) in fates
                .iter_mut()
                .zip(slots(&document).iter().zip(&slots(&next)))
            {
                match (old, new) {
                    (None, Some(_)) => fate[0] += 1,
                    (Some(_), None) => fate[3] += 1,
                    (Some(old), Some(new)) => fate[1 + usize::from(old == new)] += 1,
                    (None, None) => {}
                }
            }
            document = next;
            assert_eq!(same(&document, &info).as_ref(), Ok(&document));
            // What is read back is what was written, but for a field left empty, which a packet that could not be edited may state.
            let (read, checked) = (file_info::read(&document), checked.unwrap());
            assert_eq!(read, info::read(&document));
            let kept = [
                checked.creator.is_empty() || read.creator == checked.creator,
                checked.copyright.is_empty() || read.copyright == checked.copyright,
                checked.description.is_empty() || read.description == checked.description,
                checked.keywords.is_empty() || read.keywords == checked.keywords,
            ];
            assert_eq!(kept, [true; 4], "{read:?} {checked:?}");
        }
    }
    let [xmp, iptc, exif] = fates;
    assert!(xmp[..3].iter().all(|&n| n > 1000), "{fates:?}");
    assert!(iptc[1..].iter().all(|&n| n > 1000), "{fates:?}");
    assert!(exif[1..3].iter().all(|&n| n > 1000), "{fates:?}");
    assert!(
        said.len() == 5 && said.values().all(|&n| n > 100),
        "{said:?}"
    );
}

#[test]
fn each_limit_is_the_same_from_both_sides() {
    let mut said = std::collections::BTreeSet::new();
    let mut both = |info: FileInfo| {
        let got = info.clone().checked();
        assert_eq!(got, oracle::checked(info));
        got.map_err(|why| said.insert(why)).is_ok()
    };
    let wide = |count: usize| ["漢", "a", "😀"].map(|c| format!("  {}\u{A0}", c.repeat(count)));
    for (field, most) in [(0, 256), (1, 2000), (2, 8000), (3, 256)] {
        for count in [most - 1, most, most + 1] {
            for text in wide(count) {
                let mut info = FileInfo::default();
                match field {
                    0 => info.creator = vec!["one".into(), text],
                    1 => info.copyright = text,
                    2 => info.description = text,
                    _ => info.keywords = vec![text],
                }
                assert_eq!(both(info), count <= most);
            }
        }
    }
    for count in [255, 256, 257, 400] {
        // Blank entries do not count.
        let list = |i: usize| {
            if i < count {
                "word".to_string()
            } else {
                " ".into()
            }
        };
        let entries: Vec<String> = (0..count + 5).map(list).collect();
        let creator = FileInfo {
            creator: entries.clone(),
            ..FileInfo::default()
        };
        let keywords = FileInfo {
            keywords: entries,
            ..FileInfo::default()
        };
        assert_eq!(both(creator), count <= 256);
        assert_eq!(both(keywords), count <= 256);
    }
    // Every character below U+0300 and a few above, inside a text and at its end, where white space is trimmed.
    for c in (0..0x300)
        .chain([0x2028, 0x2029, 0x3000, 0xFEFF, 0xE000])
        .filter_map(char::from_u32)
    {
        for text in [format!("a{c}b"), format!("ab{c}")] {
            both(FileInfo {
                creator: vec![text.clone()],
                ..FileInfo::default()
            });
            both(FileInfo {
                copyright: text.clone(),
                ..FileInfo::default()
            });
            both(FileInfo {
                description: text.clone(),
                ..FileInfo::default()
            });
            both(FileInfo {
                keywords: vec![text],
                ..FileInfo::default()
            });
        }
    }
    assert_eq!(said.len(), 10, "{said:?}");
}

#[test]
fn a_packet_at_the_cap_is_edited_the_same() {
    let info = FileInfo {
        creator: vec!["someone".into()],
        description: "a description".into(),
        ..FileInfo::default()
    };
    // What an edit adds to a packet, from one that is small.
    let xmp = |pad: usize| {
        let rest = b"<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'></rdf:RDF></x:xmpmeta>";
        let mut packet = vec![b' '; pad];
        packet.extend(rest);
        packet
    };
    let mut tiff = b"MM\0\x2A\0\0\0\x08\0\x01\x01\x0F\0\x02\0\0\0\x02a\0\0\0\0\0\0\0".to_vec();
    let alone = |xmp: Option<Vec<u8>>, exif: Option<Vec<u8>>| Metadata {
        xmp: xmp.map(Arc::from),
        iptc: None,
        exif: exif.map(Arc::from),
    };
    let small = same(&alone(Some(xmp(0)), Some(tiff.clone())), &info).unwrap();
    let more = |old: usize, new: &Option<Arc<[u8]>>| new.as_ref().unwrap().len() - old;
    let (more_xmp, more_exif) = (
        more(xmp(0).len(), &small.xmp),
        more(tiff.len(), &small.exif),
    );
    let mut refused = 0;
    for past in [-2, -1, 0, 1, 2] {
        let to = (CAP as i64 + past) as usize;
        let large = xmp(to - more_xmp - xmp(0).len());
        let answer = same(&alone(Some(large), None), &info);
        assert_eq!(answer.is_ok(), past <= 0, "{past}");
        refused += usize::from(answer.is_err());
        tiff.resize(to - more_exif, 0);
        // An odd length is padded before what is appended.
        let answer = same(&alone(None, Some(tiff.clone())), &info);
        refused += usize::from(answer.is_err());
    }
    assert!(refused >= 4, "{refused}");
    // A run that keeps all but its caption, at the cap; and a stored packet past the cap that an edit does not change.
    let mut run = b"8BIM\x04\x04\0\0\0\0\0\x08\x1C\x02\x78\0\x03abc8BIM\x04\x05\0\0".to_vec();
    run.extend((CAP as u32 - 32).to_be_bytes());
    run.resize(CAP, 1);
    let held = Metadata {
        xmp: None,
        iptc: Some(Arc::from(run)),
        exif: None,
    };
    assert_eq!(same(&held, &info).unwrap().iptc.unwrap().len(), CAP - 20);
    let past = Metadata {
        xmp: None,
        iptc: Some(Arc::from(b"no run".repeat(CAP / 5))),
        exif: None,
    };
    assert!(same(&past, &info).is_ok());
}
