//! What reads the metadata packets of a JPEG, a PNG or a TIFF, in `blood/` against the Rust it replaced
//! (`common/{metadata,metadata_xmp_extended,metadata_tiff,tiff_view_replaced}_oracle.rs`): whole files, the merge of ExtendedXMP
//! among them, and what an EXIF block says of its orientation, its resolution and its lens.

use doctored_core::blood::probe_metadata::{self as live, deflate_zlib, Relocated, Scanned};
use doctored_core::metadata::Resolution;

use crate::metadata_oracle as containers;
use crate::metadata_tiff_oracle as tiff;
use crate::random_bits::Random;
use crate::tiff_inputs::{self, Field, Form};
use crate::tiff_view_replaced_oracle as view;
use crate::xmp_inputs::{self as xmp, guid, NOTE};

const CAP: usize = 16 * 1024 * 1024;

fn scanned(bytes: &[u8]) -> Scanned {
    let (scan, warnings) = containers::scan_report(bytes);
    Scanned {
        icc: scan.icc,
        metadata: scan.metadata,
        resolution: scan.resolution.map(|r| [r.x.to_bits(), r.y.to_bits()]),
        adobe_transform: scan.adobe_transform,
        warnings: warnings.into_iter().map(str::to_owned).collect(),
    }
}

/// Walks `bytes` both ways.
fn same(bytes: &[u8]) -> Scanned {
    let got = live::scan_report(bytes);
    let want = scanned(bytes);
    if got != want {
        // A large file's packets would drown the difference.
        assert_eq!(got.warnings, want.warnings);
        assert_eq!(got.resolution, want.resolution);
        assert!(
            bytes.len() > 100_000,
            "{got:?}\n{want:?}\n{:?}",
            bytes.escape_ascii().to_string()
        );
        panic!("a packet of {} bytes differs", bytes.len());
    }
    assert_eq!(live::walks(bytes), containers::walks(bytes));
    got
}

fn segment(marker: u8, id: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0xFF, marker];
    out.extend(((id.len() + payload.len() + 2) as u16).to_be_bytes());
    out.extend(id);
    out.extend(payload);
    out
}

// ------------------------------------------------------------------- JPEG --

const XMP_ID: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const EXT_ID: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";

/// A standard packet that points at `name`.
fn pointing(random: &mut Random, name: &str) -> Vec<u8> {
    let around = ["", "", " ", "\t\n"][random.below(4)];
    let note = format!("{around}{name}{around}");
    let property = match random.below(5) {
        0 => format!("><n:HasExtendedXMP>{note}</n:HasExtendedXMP>"),
        1 => format!(" n:HasExtendedXMP='{note}' n:HasExtendedXMP='{note}'>"),
        // Bound to another namespace, or to none.
        2 if random.below(3) == 0 => format!(" xmlns:n='urn:x' n:HasExtendedXMP='{note}'>"),
        _ => format!(" n:HasExtendedXMP=\"{note}\">"),
    };
    let start = format!("<rdf:RDF xmlns:n='{NOTE}'><rdf:Description");
    [
        &start,
        property.as_str(),
        "<a:b>1</a:b></rdf:Description></rdf:RDF>",
    ]
    .concat()
    .into_bytes()
}

fn chunk(name: &[u8], full: u32, offset: u32, data: &[u8]) -> Vec<u8> {
    let head = [name, &full.to_be_bytes(), &offset.to_be_bytes()].concat();
    segment(0xE1, EXT_ID, &[&head, data].concat())
}

/// The chunks of `extension` in any order, most as a writer would cut them and some with a number, a name or a chunk wrong.
fn chunks(random: &mut Random, name: &str, extension: &[u8]) -> Vec<Vec<u8>> {
    let size = 1 + random.below(extension.len().max(1) + 20);
    let full = extension.len() as u32;
    let name = if random.below(4) == 0 {
        name.to_ascii_lowercase()
    } else {
        name.to_owned()
    };
    let mut out = Vec::new();
    for (i, data) in extension.chunks(size).enumerate() {
        out.push(chunk(name.as_bytes(), full, (i * size) as u32, data));
    }
    for _ in 0..random.below(3) {
        let at = random.below(out.len().max(1));
        let off = [0, 1, 2, u32::MAX][random.below(4)];
        let wrong = match random.below(9) {
            0 => chunk(guid(random).as_bytes(), full, 0, b"stray"),
            1 => chunk(
                name.as_bytes(),
                full.wrapping_add(off),
                (at * size) as u32,
                b"x",
            ),
            2 => chunk(name.as_bytes(), full, off, b"x"),
            3 => chunk(name.as_bytes(), full, full, b""),
            4 => segment(0xE1, EXT_ID, &name.as_bytes()[..random.below(32)]),
            5 if at < out.len() => out[at].clone(),
            6 if at < out.len() => out.remove(at),
            _ => continue,
        };
        if random.below(2) == 0 {
            out.push(wrong);
        }
    }
    for i in (1..out.len()).rev() {
        out.swap(i, random.below(i + 1));
    }
    out
}

fn exif(random: &mut Random) -> Vec<u8> {
    let form = Form {
        little: random.below(2) == 0,
        big: false,
    };
    form.file(&[9; 20], &[capture(random, form)])
}

fn jpeg(random: &mut Random) -> Vec<u8> {
    let name = guid(random);
    let mut parts: Vec<Vec<u8>> = Vec::new();
    match random.below(5) {
        0 => parts.push(segment(0xE1, XMP_ID, &xmp::packet(random, 2, 2))),
        1 => {}
        _ => parts.push(segment(0xE1, XMP_ID, &pointing(random, &name))),
    }
    if random.below(4) > 0 {
        let mut extension = xmp::meta(random, 3, 3).into_bytes();
        if random.below(8) == 0 {
            xmp::spoil(random, &mut extension);
        }
        parts.extend(chunks(random, &name, &extension));
    }
    for _ in 0..random.below(4) {
        let few = |random: &mut Random| -> Vec<u8> {
            (0..random.below(16))
                .map(|_| [0, 1, 2, 72, 255][random.below(5)])
                .collect()
        };
        let bytes = few(random);
        parts.push(match random.below(8) {
            0 | 1 => segment(0xE0, b"JFIF\0", &bytes),
            2 | 3 => segment(0xE1, b"Exif\0\0", &exif(random)),
            4 => segment(0xED, b"Photoshop 3.0\0", &bytes),
            5 => segment(0xEE, b"Adobe", &bytes),
            6 => vec![0xFF, [0xD8, 0x01, 0xD3, 0xFF][random.below(4)]],
            _ => segment(
                [0xE2, 0xFE, 0xDB][random.below(3)],
                b"ICC_PROFILE\0",
                &bytes,
            ),
        });
    }
    for i in (1..parts.len()).rev() {
        if random.below(3) == 0 {
            parts.swap(i, random.below(i + 1));
        }
    }
    let mut out = vec![0xFF, 0xD8];
    out.extend(parts.concat());
    out.extend([0xFF, 0xDA, 0, 4, 1, 2, 9, 9, 0xFF, 0xD9]);
    out
}

/// How often each of `said`'s sentences was heard, and how many files had each packet.
#[derive(Debug, Default)]
struct Heard {
    packets: [usize; 6],
    warnings: std::collections::BTreeMap<String, usize>,
}

impl Heard {
    fn take(&mut self, scan: Scanned) {
        let m = &scan.metadata;
        let there = [
            m.exif.is_some(),
            m.xmp.is_some(),
            m.iptc.is_some(),
            scan.icc.is_some(),
            scan.resolution.is_some(),
            scan.adobe_transform.is_some(),
        ];
        for (count, there) in self.packets.iter_mut().zip(there) {
            *count += usize::from(there);
        }
        for warning in scan.warnings {
            *self.warnings.entry(warning).or_default() += 1;
        }
    }
}

#[test]
fn jpeg_files_scan_the_same() {
    let mut random = Random(4311);
    let mut heard = Heard::default();
    let mut merged = 0;
    for round in 0..60_000 {
        let whole = jpeg(&mut random);
        let scan = same(&whole);
        let packet = scan.metadata.xmp.as_deref().unwrap_or_default();
        merged +=
            usize::from(!packet.is_empty() && !whole.windows(packet.len()).any(|w| w == packet));
        heard.take(scan);
        for _ in 0..5 {
            let mut bytes = whole.clone();
            if random.below(2) == 0 {
                tiff_inputs::spoil(&mut random, &mut bytes);
            } else {
                xmp::spoil(&mut random, &mut bytes);
            }
            heard.take(same(&bytes));
        }
        if round % 600 == 0 {
            for end in 0..whole.len() {
                heard.take(same(&whole[..end]));
            }
        }
    }
    assert!(merged > 5000, "{merged}");
    assert!(
        heard.warnings.len() == 3 && heard.warnings.values().all(|&n| n > 5),
        "{heard:?}"
    );
    let [exif, xmp, iptc, icc, resolution, adobe] = heard.packets;
    assert!(
        [exif, xmp, iptc, resolution, adobe]
            .iter()
            .all(|&n| n > 5000)
            && icc == 0,
        "{heard:?}"
    );
}

#[test]
fn a_jpegs_limits_are_the_same_from_both_sides() {
    let mut random = Random(4312);
    let name = guid(&mut random);
    let file = |parts: &[Vec<u8>]| [&[0xFF, 0xD8][..], &parts.concat(), &[0xFF, 0xD9]].concat();
    let standard = pointing(&mut random, &name);
    let first = segment(0xE1, XMP_ID, &standard);
    let whole = |size: usize, chunk_size: usize| {
        let open = "<rdf:RDF><rdf:Description a='";
        let close = "'/></rdf:RDF>";
        let filler = "e".repeat(size - open.len() - close.len());
        let extension = [open, &filler, close].concat().into_bytes();
        let mut parts = vec![first.clone()];
        for (i, data) in extension.chunks(chunk_size).enumerate() {
            parts.push(chunk(
                name.as_bytes(),
                size as u32,
                (i * chunk_size) as u32,
                data,
            ));
        }
        parts
    };
    let said = |scan: &Scanned| scan.warnings.concat();
    // The chunks one open collects.
    assert_eq!(said(&same(&file(&whole(4096, 1)))), "");
    assert!(said(&same(&file(&whole(4097, 1)))).contains("incomplete"));
    // The declared length beside the standard packet's, at the cap of a blob and past it.
    let room = CAP - standard.len();
    assert_eq!(said(&same(&file(&whole(room, 65_458)))), "");
    assert!(said(&same(&file(&whole(room + 1, 65_458)))).contains("16 MiB"));
    // A small extension whose Descriptions each take a long declaration: only the merged packet passes the cap.
    for (count, large) in [(270, false), (290, true)] {
        let each = "<rdf:Description/>".repeat(count);
        let bound = "u".repeat(60_000);
        let extension = format!("<rdf:RDF xmlns:u='{bound}'>{each}</rdf:RDF>").into_bytes();
        let mut parts = vec![first.clone()];
        for (i, data) in extension.chunks(60_000).enumerate() {
            let (full, at) = (extension.len() as u32, (i * 60_000) as u32);
            parts.push(chunk(name.as_bytes(), full, at, data));
        }
        assert_eq!(
            said(&same(&file(&parts))).contains("16 MiB"),
            large,
            "{count}"
        );
    }
    // The 8BIM run, at the cap and past it.
    for (over, kept) in [(0, true), (1, false)] {
        let run = vec![5; CAP + over];
        let parts: Vec<_> = run
            .chunks(65_519)
            .map(|part| segment(0xED, b"Photoshop 3.0\0", part))
            .collect();
        assert_eq!(same(&file(&parts)).metadata.iptc.is_some(), kept);
    }
}

#[test]
fn a_density_reads_the_same() {
    let mut random = Random(4313);
    for x in 0..=u16::MAX {
        for units in 0..4u8 {
            let y = [x, random.next() as u16][usize::from(units % 2)];
            let numbers = [&[1, 2, units][..], &x.to_be_bytes(), &y.to_be_bytes()].concat();
            same(&[&[0xFF, 0xD8][..], &segment(0xE0, b"JFIF\0", &numbers)].concat());
        }
    }
    for i in 0..300_000u32 {
        let (bits, unit) = (random.next(), (i % 5 != 0) as u8);
        let x = if i < 150_000 { i } else { bits as u32 };
        let y = (bits >> 32) as u32 >> (i % 30);
        let numbers = [&x.to_be_bytes()[..], &y.to_be_bytes(), &[unit]].concat();
        let file = [&live_signature()[..], &png_chunk(b"pHYs", &numbers)].concat();
        same(&file);
    }
    for i in 0..1_000_000u32 {
        let of = |bits: u32| match i % 3 {
            0 => f32::from_bits(bits),
            1 => (bits % 400_000_000) as f32 / 10_000.0,
            _ => (bits % 40_000) as f32 / 3.0,
        };
        let bits = random.next();
        let given = Resolution {
            x: of(bits as u32),
            y: of((bits >> 32) as u32),
        };
        let (got, want) = (given.sane(), containers::sane(given));
        assert_eq!(
            [got.x.to_bits(), got.y.to_bits()],
            [want.x.to_bits(), want.y.to_bits()],
            "{given:?}"
        );
    }
}

#[test]
fn every_image_of_the_fixtures_scans_the_same() {
    fn files(folder: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files(&path, out);
            } else {
                out.push(path);
            }
        }
    }
    let mut found = Vec::new();
    files(std::path::Path::new("tests/fixtures"), &mut found);
    let mut walked = 0;
    for path in found {
        let bytes = std::fs::read(&path).unwrap();
        same(&bytes);
        walked += usize::from(live::walks(&bytes));
        same_stream_large(&bytes);
    }
    assert!(walked > 30, "{walked}");
}

// -------------------------------------------------------------------- PNG --

fn live_signature() -> [u8; 8] {
    *b"\x89PNG\r\n\x1a\n"
}

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    out.extend(kind);
    out.extend(data);
    let crc = containers::crc32(&out[4..]);
    out.extend(crc.to_be_bytes());
    out
}

fn itxt(flag: u8, method: u8, tail: &[u8]) -> Vec<u8> {
    [&b"XML:com.adobe.xmp\0"[..], &[flag, method], tail].concat()
}

fn png(random: &mut Random) -> Vec<u8> {
    let mut out = live_signature().to_vec();
    out.extend(png_chunk(b"IHDR", &[0; 13]));
    for _ in 0..random.below(6) {
        let text = xmp::packet(random, 2, 2);
        let names = [&b"\0\0"[..], b"en\0\0", b"\0t\0", b"", b"\0"][random.below(9).min(4) % 5];
        let mut part = match random.below(9) {
            0 | 1 => png_chunk(b"eXIf", &exif(random)),
            2 => {
                let numbers = [11_811u32, 1, 2835, 0].map(|v| v.to_be_bytes());
                let (x, y) = (numbers[random.below(4)], numbers[random.below(3)]);
                let unit = [1, 1, 1, 0][random.below(4)];
                png_chunk(
                    b"pHYs",
                    &[&x[..], &y, &[unit]].concat()[..8 + random.below(4).min(1)],
                )
            }
            3 | 4 => png_chunk(
                b"iTXt",
                &itxt(0, random.below(2) as u8, &[names, &text].concat()),
            ),
            5 | 6 => {
                let mut stream = deflate_zlib(&text, 6);
                if random.below(4) == 0 {
                    tiff_inputs::spoil(random, &mut stream);
                }
                let method = (random.below(6) == 0) as u8;
                png_chunk(b"iTXt", &itxt(1, method, &[names, &stream].concat()))
            }
            7 => png_chunk(b"iTXt", b"XML:com.adobe.xmpX\0\0\0\0text"),
            _ => png_chunk([b"IDAT", b"tEXt", b"IEND"][random.below(3)], &text),
        };
        if random.below(8) == 0 {
            // A chunk whose CRC is not its own.
            let last = part.len() - 1;
            part[last] ^= 1;
        }
        out.extend(part);
    }
    out.extend(png_chunk(b"IEND", b""));
    out
}

#[test]
fn png_files_scan_the_same() {
    let mut random = Random(4314);
    let mut heard = Heard::default();
    for round in 0..50_000 {
        let whole = png(&mut random);
        heard.take(same(&whole));
        for _ in 0..5 {
            let mut bytes = whole.clone();
            tiff_inputs::spoil(&mut random, &mut bytes);
            heard.take(same(&bytes));
        }
        if round % 500 == 0 {
            for end in 0..whole.len() {
                heard.take(same(&whole[..end]));
            }
        }
    }
    let [exif, xmp, iptc, icc, resolution, adobe] = heard.packets;
    assert!(
        [exif, xmp, resolution].iter().all(|&n| n > 5000),
        "{heard:?}"
    );
    // A spoilt one may start as a TIFF does.
    assert!(iptc + icc + adobe < 10, "{heard:?}");
}

#[test]
fn a_pngs_limits_are_the_same_from_both_sides() {
    let signed = |parts: &[Vec<u8>]| [&live_signature()[..], &parts.concat()].concat();
    let small = png_chunk(b"iTXt", &itxt(0, 0, b"\0\0small"));
    for (size, kept) in [(CAP, true), (CAP + 1, false)] {
        let large = vec![b'x'; size];
        let exif = png_chunk(b"eXIf", &large);
        assert_eq!(same(&signed(&[exif])).metadata.exif.is_some(), kept);
        let plain = png_chunk(b"iTXt", &itxt(0, 0, &[b"\0\0", &large[..]].concat()));
        let stream = deflate_zlib(&large, 6);
        let deflated = png_chunk(b"iTXt", &itxt(1, 0, &[b"\0\0", &stream[..]].concat()));
        for first in [plain, deflated] {
            // The one after it is read when the first was not kept.
            let scan = same(&signed(&[first, small.clone()]));
            assert_eq!(
                scan.metadata.xmp.unwrap().len(),
                if kept { size } else { 5 }
            );
        }
    }
    // One attempt at a deflated packet a file, whatever came of it.
    let stream = deflate_zlib(b"whole", 6);
    let good = png_chunk(b"iTXt", &itxt(1, 0, &[b"\0\0", &stream[..]].concat()));
    let bad = png_chunk(b"iTXt", &itxt(1, 0, b"\0\0not a stream"));
    assert!(same(&signed(&[bad.clone(), good.clone()]))
        .metadata
        .xmp
        .is_none());
    assert!(same(&signed(&[bad, small])).metadata.xmp.is_some());
    assert!(same(&signed(&[good])).metadata.xmp.is_some());
}

// ------------------------------------------------------------------- TIFF --

/// A field of any type of a few values.
fn field(random: &mut Random, form: Form, tag: u16) -> Field {
    let kind = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 18][random.below(17)];
    let width = match kind {
        1 | 2 | 6 | 7 | 14 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        _ => 8,
    };
    let count = [0, 1, 1, 1, 2, 3, 9][random.below(7)];
    let mut bytes = Vec::new();
    for _ in 0..count {
        let value = [0, 1, 2, 3, 6, 72, 300, 65_535][random.below(8)];
        match width {
            1 => bytes.push([b'a', 0, 0xE9, b' ', b'Z'][random.below(5)]),
            2 => bytes.extend(form.short(value as u16)),
            4 => bytes.extend(form.long(value)),
            _ => bytes.extend([form.long(value), form.long(random.below(4) as u32)].concat()),
        }
    }
    (tag, kind, count, bytes)
}

/// An IFD0 of capture fields, with the shapes a reader takes more often than not.
fn capture(random: &mut Random, form: Form) -> Vec<Field> {
    let tags = [
        254, 256, 258, 270, 271, 272, 274, 282, 283, 296, 305, 315, 338, 33_432, 34_377, 33_723,
        34_675, 700, 40_000, 50_706,
    ];
    let mut out: Vec<Field> = Vec::new();
    for tag in tags {
        if random.below(3) > 0 {
            continue;
        }
        let ratio = [
            form.long(random.below(900) as u32),
            form.long(random.below(3) as u32),
        ]
        .concat();
        out.push(match (tag, random.below(4)) {
            (_, 0) => field(random, form, tag),
            (274, _) => form.shorts(tag, &[random.below(10) as u16]),
            (282 | 283, _) => (tag, 5, 1, ratio),
            (296, _) => form.shorts(tag, &[1 + random.below(3) as u16]),
            (338, _) => form.shorts(tag, &[random.below(3) as u16, 2]),
            (33_723 | 34_377 | 34_675 | 700, _) => {
                let kind = [1, 7, 7, 4][random.below(4)];
                let len = random.below(7) * if kind == 4 { 4 } else { 1 };
                let count = if kind == 4 { len / 4 } else { len };
                (tag, kind, count as u64, vec![tag as u8; len])
            }
            _ => (tag, 2, 5, b" ab\0c".to_vec()),
        });
    }
    if random.below(12) == 0 {
        // A tag twice.
        let again = field(random, form, 271);
        out.push(again);
    }
    out
}

/// The Exif, GPS and Interop directories' fields.
fn child(random: &mut Random, form: Form, tags: &[u16], few: usize) -> Vec<Field> {
    let mut out = Vec::new();
    for &tag in tags {
        if random.below(few) == 0 {
            out.push(match random.below(3) {
                0 => field(random, form, tag),
                1 => (tag, 7, 6, b"\x01R98\0 ".to_vec()),
                _ => (tag, 5, 1, [form.long(28), form.long(10)].concat()),
            });
        }
    }
    out
}

/// A TIFF with the directories its IFD0 points at in its samples, which start at byte 16, and up to two images.
fn capture_file(random: &mut Random, big: bool) -> Vec<u8> {
    let form = Form {
        little: random.below(2) == 0,
        big,
    };
    // `Form::file` lays a chain; a child is one of its images, its link cut and IFD0 pointed at it.
    let interop = child(random, form, &[1, 2, 4096, 4097, 9], 2);
    let gps = child(random, form, &[0, 1, 2, 16, 31, 32], 3);
    let exif_tags = [
        33_434, 33_437, 34_855, 34_864, 34_869, 34_870, 36_864, 36_867, 37_377, 37_386, 37_396,
        37_500, 37_510, 37_520, 37_888, 40_960, 40_961, 40_962, 40_963, 41_483, 41_486, 41_728,
        41_985, 41_989, 42_016, 42_032, 42_035, 42_036, 42_080, 42_240, 42_241, 59_932,
    ];
    let mut exif = child(random, form, &exif_tags, 4);
    let pointer = |random: &mut Random, tag: u16| -> Field {
        let kind = if big {
            [4, 13, 16, 18][random.below(4)]
        } else {
            // 13 points at nothing in a classic stream.
            [4, 4, 4, 4, 4, 4, 4, 13][random.below(8)]
        };
        let bytes = if kind == 4 || kind == 13 {
            form.long(0)
        } else {
            form.wide(0)
        };
        (tag, kind, 1, bytes)
    };
    if random.below(2) == 0 {
        exif.push(pointer(random, 40_965));
    }
    let mut ifd0 = capture(random, form);
    for tag in [34_665, 34_853] {
        if random.below(3) > 0 {
            ifd0.push(pointer(random, tag));
        }
    }
    let mut chain = vec![ifd0.clone(), exif.clone(), gps, interop];
    let linked = random.below(3) == 0;
    if linked {
        chain.push(vec![form.longs(256, &[1])]);
    }
    let mut out = form.file(&[8; 24], &chain);
    // Where each directory of the chain starts, and the link after it.
    let (count_width, entry_width) = if big { (8, 20) } else { (2, 12) };
    let number = |out: &[u8], at: usize, width: usize| -> usize {
        let bytes = &out[at..at + width];
        let step = |v: usize, b: &u8| v << 8 | usize::from(*b);
        if form.little {
            bytes.iter().rev().fold(0, step)
        } else {
            bytes.iter().fold(0, step)
        }
    };
    let wide = if big { 8 } else { 4 };
    let mut at = number(&out, if big { 8 } else { 4 }, wide);
    let mut starts = Vec::new();
    let mut links = Vec::new();
    for fields in &chain {
        starts.push(at);
        links.push(at + count_width + entry_width * fields.len());
        at = number(&out, *links.last().unwrap(), wide);
    }
    let mut point = |directory: usize, fields: &[Field], tag: u16, to: usize| {
        let Some(i) = fields.iter().position(|f| f.0 == tag) else {
            return;
        };
        let field = starts[directory] + count_width + entry_width * i + if big { 12 } else { 8 };
        let bytes = if matches!(fields[i].1, 4 | 13) {
            form.long(to as u32)
        } else {
            form.wide(to as u64)
        };
        out[field..field + bytes.len()].copy_from_slice(&bytes);
    };
    // Now and then at a directory already walked.
    let gps_at = if random.below(12) == 0 {
        starts[1]
    } else {
        starts[2]
    };
    let interop_at = if random.below(12) == 0 {
        starts[0]
    } else {
        starts[3]
    };
    point(0, &ifd0, 34_665, starts[1]);
    point(0, &ifd0, 34_853, gps_at);
    point(1, &exif, 40_965, interop_at);
    let next = if linked { starts[4] } else { 0 };
    out[links[0]..links[0] + wide].copy_from_slice(&form.wide(next as u64));
    out
}

fn relocated(node: tiff::Node) -> Relocated {
    let children = node.children.into_iter();
    Relocated {
        values: node.values,
        children: children.map(|(tag, node)| (tag, relocated(node))).collect(),
    }
}

/// Everything read from a TIFF stream that is not its scan; whether an export would carry it, and what it named.
fn same_stream(bytes: &[u8]) -> [bool; 5] {
    assert_eq!(live::is_tiff(bytes), tiff::is_tiff(bytes));
    let strict = live::export_exif(bytes);
    assert_eq!(strict, tiff::export_exif(bytes).map(relocated), "{bytes:?}");
    let code = |o: Option<image::metadata::Orientation>| o.map(|o| o.to_exif());
    let turned = live::orientation(bytes);
    assert_eq!(turned, code(tiff::orientation(bytes)), "{bytes:?}");
    assert_eq!(
        live::orientation_of_file(bytes),
        code(tiff::orientation_of_file(bytes)),
        "{bytes:?}"
    );
    let alpha = live::associated_alpha_of_file(bytes);
    assert_eq!(alpha, tiff::associated_alpha_of_file(bytes), "{bytes:?}");
    let bits = |r: Option<Resolution>| r.map(|r| [r.x.to_bits(), r.y.to_bits()]);
    let ppi = bits(live::resolution_from_exif(bytes));
    assert_eq!(ppi, bits(view::resolution_from_exif(bytes)), "{bytes:?}");
    let want = view::lens_identity_from_exif(bytes);
    let lens = live::lens_identity_from_exif(bytes);
    let numbers = [
        want.focal_length,
        want.f_number,
        want.subject_distance,
        want.focal_length_35mm,
    ];
    let want = (
        [want.make, want.model, want.lens_make, want.lens_model],
        numbers.map(|v| v.map(f64::to_bits)),
        [want.pixel_width, want.pixel_height],
    );
    assert_eq!(lens, want, "{bytes:?}");
    let told = lens.0[2].is_some() || lens.1.iter().any(Option::is_some) || lens.2[0].is_some();
    [
        strict.is_some(),
        turned.is_some(),
        alpha,
        ppi.is_some(),
        told,
    ]
}

#[test]
fn tiff_files_scan_the_same() {
    let mut random = Random(4315);
    let mut heard = Heard::default();
    let mut seen = [0; 5];
    let mut both = |bytes: &[u8]| {
        heard.take(same(bytes));
        for (count, there) in seen.iter_mut().zip(same_stream(bytes)) {
            *count += usize::from(there);
        }
    };
    for round in 0..60_000 {
        let whole = capture_file(&mut random, round % 4 == 0);
        both(&whole);
        for _ in 0..6 {
            let mut bytes = whole.clone();
            tiff_inputs::spoil(&mut random, &mut bytes);
            both(&bytes);
        }
        if round % 600 == 0 {
            for end in 0..whole.len() {
                both(&whole[..end]);
            }
        }
    }
    let [exif, xmp, iptc, icc, resolution, adobe] = heard.packets;
    assert!(
        [exif, xmp, iptc, icc, resolution].iter().all(|&n| n > 5000) && adobe == 0,
        "{heard:?}"
    );
    // Every sentence but the packet limit's, which `a_tiffs_limits_are_the_same_from_both_sides` has.
    assert!(
        heard.warnings.len() == 8 && heard.warnings.values().all(|&n| n > 100),
        "{heard:?}"
    );
    assert!(seen.iter().all(|&n| n > 1000), "{seen:?}");
}

#[test]
fn every_tag_relocates_or_not_the_same() {
    let form = Form {
        little: true,
        big: false,
    };
    let mut carried = [0; 4];
    for tag in 0..=u16::MAX {
        let one = (tag, [7, 1, 3, 2][usize::from(tag % 4)], 1, vec![1, 0]);
        // IFD0's own, then the only field of each child, whose directory lies in the samples, at byte 16.
        for (place, carried) in carried.iter_mut().enumerate() {
            let mut samples = form.short(1);
            samples.extend(
                [
                    form.short(tag),
                    form.short(one.1),
                    form.long(1),
                    vec![1, 0, 0, 0],
                ]
                .concat(),
            );
            samples.extend(form.long(0));
            // Another at 34 that points at it as an Interop directory.
            let hop = [
                form.short(1),
                form.short(40_965),
                form.short(4),
                form.long(1),
                form.long(16),
            ];
            samples.extend(hop.concat());
            samples.extend(form.long(0));
            let ifd0 = match place {
                0 => vec![one.clone()],
                1 => vec![form.longs(34_665, &[16])],
                2 => vec![form.longs(34_853, &[16])],
                _ => vec![form.longs(34_665, &[34])],
            };
            let file = form.file(&samples, &[ifd0]);
            same(&file);
            *carried += usize::from(same_stream(&file)[0]);
        }
    }
    assert!(carried.iter().all(|&n| n > 3), "{carried:?}");
}

#[test]
fn a_tiffs_limits_are_the_same_from_both_sides() {
    let form = Form {
        little: false,
        big: false,
    };
    let said = |scan: &Scanned| scan.warnings.concat();
    // The most entries of a directory, and one more.
    for (count, read) in [(1000u16, true), (1001, false)] {
        let fields: Vec<Field> = (0..count).map(|i| form.shorts(20_000 + i, &[1])).collect();
        let scan = same(&form.file(&[], &[fields]));
        assert_eq!(said(&scan).contains("entry limit"), !read, "{count}");
    }
    let bytes = |tag: u16, kind: u16, size: usize| (tag, kind, size as u64, vec![3; size]);
    for (tag, most) in [(700, CAP), (34_377, CAP), (34_675, CAP), (33_723, CAP - 12)] {
        for (size, kept) in [(most, true), (most + 1, false)] {
            let scan = same(&form.file(&[], &[vec![bytes(tag, 7, size)]]));
            assert_eq!(said(&scan).is_empty(), kept, "{tag} {size}");
        }
    }
    // A capture field the walk admits and the laid packet does not, then one the walk refuses.
    for (size, sentence) in [
        (CAP - 1000, ""),
        (CAP - 20, "TIFF EXIF exceeds the packet limit"),
        (
            CAP - 19,
            "TIFF EXIF is malformed or exceeds the metadata limits",
        ),
    ] {
        let file = form.file(&[], &[vec![bytes(270, 2, size)]]);
        assert_eq!(said(&same(&file)), sentence, "{size}");
        same_stream_large(&file);
    }
}

/// [`same_stream`]'s strict walk alone, whose bytes are not shown.
fn same_stream_large(bytes: &[u8]) {
    let want = tiff::export_exif(bytes).map(relocated);
    assert!(live::export_exif(bytes) == want, "{} bytes", bytes.len());
}
