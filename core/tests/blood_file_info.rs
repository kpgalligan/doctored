//! What File Info reads out of an XMP property, an 8BIM run and an EXIF packet, and what it writes back into the last two,
//! in `blood/` against the Rust it replaced (`common/{file_info,file_info_legacy,metadata_xmp}_oracle.rs`).

use doctored_core::blood::probe_records as live;
use doctored_core::file_info::FileInfo;

use crate::file_info_legacy_oracle as legacy;
use crate::file_info_oracle as info;
use crate::metadata_xmp_oracle as xmp;
use crate::random_bits::Random;
use crate::tiff_inputs::{spoil, Form};

/// `count` of `pieces`, one after another.
fn joined(random: &mut Random, pieces: &[&[u8]], count: usize) -> Vec<u8> {
    (0..count)
        .flat_map(|_| pieces[random.below(pieces.len())])
        .copied()
        .collect()
}

// -------------------------------------------------------------------- XMP --

#[test]
fn the_byte_search_answers_the_same() {
    let mut random = Random(3711);
    let pieces: [&[u8]; 12] = [
        b"a", b"ab", b"=", b" ", b"\t", b"\n", b"\x0B", b"\x0C", b"\r", b"\"", b"'", b"\xE9",
    ];
    let (mut found, mut valued) = (0, 0);
    for _ in 0..300_000 {
        let (len, most) = (random.below(12), random.below(4));
        let mut text = joined(&mut random, &pieces, len);
        if random.below(4) == 0 {
            let spaces: [&[u8]; 4] = [b"", b" ", b"\t\r\n", b"\x0C"];
            let quote = [&b"\""[..], b"'"][random.below(2)];
            text = joined(&mut random, &spaces, 1);
            text.push(b'=');
            text.extend(joined(&mut random, &spaces, 1));
            text.extend(quote);
            text.extend(joined(&mut random, &pieces, len / 3));
            text.extend(quote);
        }
        let mut needle = joined(&mut random, &pieces[..4], most);
        if random.below(2) == 0 {
            let at = random.below(text.len() + 1);
            needle = text[at..(at + most).min(text.len())].to_vec();
        }
        let from = [random.below(text.len() + 3), 0, text.len(), usize::MAX - 1][random.below(4)];
        let at = live::xmp_find(&text, &needle, from);
        assert_eq!(
            at,
            xmp::find(&text, &needle, from),
            "{needle:?} in {text:?}"
        );
        found += usize::from(at.is_some());
        assert_eq!(
            live::xmp_skip_space(&text, from),
            xmp::skip_space(&text, from)
        );
        let value = live::xmp_attribute_value(&text, from);
        assert_eq!(
            value,
            xmp::attribute_value(&text, from),
            "{text:?} at {from}"
        );
        valued += usize::from(value.is_some());
    }
    assert!(found > 30_000 && valued > 10_000, "{found} {valued}");
}

#[test]
fn entities_decode_the_same() {
    let same = |raw: &[u8]| {
        let got = live::info_unescaped(raw);
        assert_eq!(got, info::unescaped(raw), "{:?}", raw.escape_ascii());
        got.len() < raw.len()
    };
    // Every code point's reference, and a few past them, in both radixes.
    for code in (0..0x11_0010u32).chain([u32::MAX - 1, u32::MAX]) {
        if code < 0x3000 || code % 61 == 0 || (0xD7F0..0xE010).contains(&code) || code > 0x10_FF00 {
            for text in [
                format!("&#{code};"),
                format!("&#x{code:x};"),
                format!("&#X{code:X};"),
            ] {
                same(text.as_bytes());
            }
        }
    }
    let mut random = Random(3712);
    let pieces: [&[u8]; 28] = [
        b"&",
        b"&",
        b"&#",
        b"&#x",
        b"&#X",
        b";",
        b";",
        b"amp",
        b"lt;",
        b"gt;",
        b"quot;",
        b"apos;",
        b"&amp;",
        b"+",
        b"-",
        b"0",
        b"00000",
        b"9",
        b"41",
        b"fF",
        b"D800",
        b"10FFFF",
        b"110000",
        b"4294967296",
        b"g",
        b"\xE9",
        "é漢".as_bytes(),
        b" ",
    ];
    let mut decoded = 0;
    for _ in 0..500_000 {
        let count = random.below(8);
        decoded += usize::from(same(&joined(&mut random, &pieces, count)));
    }
    assert!(decoded > 50_000, "{decoded}");
}

#[test]
fn a_propertys_entries_read_the_same() {
    let mut random = Random(3713);
    let pieces: [&[u8]; 30] = [
        b"<rdf:li>",
        b"<rdf:li>",
        b"<rdf:li xml:lang=\"x-default\">",
        b"<rdf:li xml:lang='x-default'>",
        b"<rdf:li xml:lang = \"en\" >",
        b"<rdf:li a=\">\" xml:lang=\"x-default\">",
        b"<rdf:li/>",
        b"<rdf:li a='/'/>",
        b"<rdf:list>",
        b"<rdf:li",
        b"</rdf:li>",
        b"</rdf:li>",
        b"</rdf:li>",
        b"</rdf:li",
        b"text",
        b"a &amp; b",
        b"&#x41;&#65;",
        b"<![CDATA[",
        b"<![CDATA[a<b]]>",
        b"]]>",
        b" \r\n\t\x0C",
        b"\x0B",
        b"<b/>",
        b"\"",
        b"'",
        b">",
        b"/",
        b"\xFF\xE9",
        "é漢😀".as_bytes(),
        b"xml:lang=\"x-default\"",
    ];
    let (mut some, mut default) = (0, 0);
    let mut same = |body: &[u8], start: usize| {
        let got = live::info_entries(body, start);
        let want = info::list_items(body, start);
        assert_eq!(got, want, "{:?} from {start}", body.escape_ascii());
        some += usize::from(!got.is_empty());
        default += usize::from(got.iter().any(|item| item.0));
    };
    for _ in 0..400_000 {
        let count = random.below(12);
        let body = joined(&mut random, &pieces, count);
        let start = if random.below(4) == 0 {
            random.below(body.len() + 2)
        } else {
            0
        };
        same(&body, start);
    }
    for _ in 0..2000 {
        let mut body = b"<rdf:Alt><rdf:li xml:lang=\"x-default\">".to_vec();
        let count = random.below(5);
        body.extend(joined(&mut random, &pieces, count));
        body.extend(b"</rdf:li><rdf:li> <![CDATA[x]]> </rdf:li></rdf:Alt>");
        for end in 0..body.len() {
            same(&body[..end], 0);
        }
        for _ in 0..50 {
            let mut bytes = body.clone();
            spoil(&mut random, &mut bytes);
            same(&bytes, 0);
        }
    }
    assert!(some > 150_000 && default > 50_000, "{some} {default}");
}

// -------------------------------------------------------------------- IIM --

fn stated(f: legacy::Found) -> live::Stated {
    (f.creator, f.copyright, f.description, f.keywords)
}

fn dataset(random: &mut Random) -> Vec<u8> {
    let mut out = vec![0x1C, [2, 2, 2, 1][random.below(4)]];
    out.push([25, 80, 116, 120, 5, 0][random.below(6)]);
    let len = [0, 1, 2, 3, random.below(30)][random.below(5)];
    match random.below(6) {
        0 => {
            // A length of 1 to 4 bytes of its own, or a count of them that is none.
            let count = [1, 2, 3, 4, 0, 5][random.below(6)];
            out.extend((0x8000 | count as u16).to_be_bytes());
            let wide = (len as u64).to_be_bytes();
            out.extend(&wide[8 - count..]);
        }
        _ => out.extend((len as u16).to_be_bytes()),
    }
    out.extend((0..len).map(|_| [b'a', 0, 0xE9, b' ', 0xC3, 0xA9][random.below(6)]));
    out
}

/// An 8BIM run of a few resources.
pub fn run(random: &mut Random) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..random.below(4) {
        out.extend(b"8BIM");
        let id = [0x0404u16, 0x0404, 0x0425, 0x03ED, 0x0405][random.below(5)];
        out.extend(id.to_be_bytes());
        let name = random.below(4);
        out.push(name as u8);
        out.extend(std::iter::repeat_n(b'n', name));
        if name.is_multiple_of(2) {
            out.push(0);
        }
        let mut data = Vec::new();
        if id == 0x0404 {
            for _ in 0..random.below(5) {
                data.extend(dataset(random));
            }
            data.extend(std::iter::repeat_n(0, [0, 0, 1, 3, 6][random.below(5)]));
        } else {
            data.extend((0..random.below(9)).map(|_| random.next() as u8));
        }
        out.extend((data.len() as u32).to_be_bytes());
        out.extend(&data);
        if data.len() % 2 == 1 {
            out.push(0);
        }
    }
    out
}

#[test]
fn iim_datasets_read_and_drop_the_same() {
    let mut random = Random(3714);
    let (mut fields, mut dropped, mut kept) = (0, 0, 0);
    let mut same = |run: &[u8]| {
        let got = live::iim_fields(run);
        fields += usize::from(got != Default::default());
        assert_eq!(got, stated(legacy::iim_fields(run)), "{run:?}");
        let got = live::iim_dropped(run);
        assert_eq!(got, legacy::iim_dropped(run), "{run:?}");
        match got {
            Some(left) if left.len() < run.len() => dropped += 1,
            Some(_) => kept += 1,
            None => {}
        }
    };
    for round in 0..75_000 {
        let whole = run(&mut random);
        same(&whole);
        if round % 20 == 0 {
            for end in 0..whole.len() {
                same(&whole[..end]);
            }
        }
        for _ in 0..12 {
            let mut bytes = whole.clone();
            spoil(&mut random, &mut bytes);
            same(&bytes);
        }
    }
    assert!(
        fields > 50_000 && dropped > 60_000 && kept > 20_000,
        "{fields} {dropped} {kept}"
    );
}

// ------------------------------------------------------------------- EXIF --

/// A tag, its type, its count and its value's bytes.
type Field = (u16, u16, u32, Vec<u8>);

fn ascii(tag: u16, text: &[u8]) -> Field {
    (tag, 2, text.len() as u32, text.to_vec())
}

/// Appends a directory and what its fields hold out of line; answers where it starts.
fn directory(form: Form, out: &mut Vec<u8>, fields: &[Field], link: u32) -> u32 {
    let mut entries = Vec::new();
    for (tag, kind, count, bytes) in fields {
        entries.extend(form.short(*tag));
        entries.extend(form.short(*kind));
        entries.extend(form.long(*count));
        if bytes.len() <= 4 {
            entries.extend(bytes);
            entries.extend(std::iter::repeat_n(0, 4 - bytes.len()));
        } else {
            if out.len() % 2 == 1 {
                out.push(0);
            }
            entries.extend(form.long(out.len() as u32));
            out.extend(bytes);
        }
    }
    if out.len() % 2 == 1 {
        out.push(0);
    }
    let at = out.len() as u32;
    out.extend(form.short(fields.len() as u16));
    out.extend(entries);
    out.extend(form.long(link));
    at
}

fn words(random: &mut Random) -> Vec<u8> {
    let len = [0, 1, 2, 3, 4, 5, 12, 40][random.below(8)];
    let mut out: Vec<u8> = (0..len).map(|_| b"ab; \xE9\0"[random.below(6)]).collect();
    out.extend(std::iter::repeat_n(0, [1, 1, 1, 0, 2][random.below(5)]));
    out
}

fn some_fields(random: &mut Random, tags: &[u16]) -> Vec<Field> {
    let mut out = Vec::new();
    for &tag in tags {
        if random.below(3) == 0 {
            continue;
        }
        out.push(match random.below(4) {
            0 => (tag, 3, 1, vec![0, 1]),
            1 => (tag, 5, 1, vec![7; 8]),
            2 => (tag, 7, 11, vec![5; 11]),
            _ => ascii(tag, &words(random)),
        });
    }
    out
}

/// An EXIF packet: `pad` bytes, then the directories, IFD0 first or last, its text in its tail or not.
pub fn packet(random: &mut Random, pad: usize) -> Vec<u8> {
    let form = Form {
        little: random.below(2) == 0,
        big: false,
    };
    let mut out = if form.little { *b"II" } else { *b"MM" }.to_vec();
    out.extend(form.short(42));
    out.extend([0; 4]);
    out.extend(std::iter::repeat_n(0x55, pad));
    let mut link = 0;
    let mut ifd0 = some_fields(random, &[256, 271, 272, 282]);
    if random.below(3) == 0 {
        let mut fields = some_fields(random, &[259, 282]);
        let at = out.len() as u32;
        out.extend([0xFF; 21]);
        fields.push((513, 4, 1, form.long(at)));
        if random.below(8) > 0 {
            fields.push((514, 4, 1, form.long([21, 21, 90_000][random.below(3)])));
        }
        link = directory(form, &mut out, &fields, 0);
    }
    if random.below(2) == 0 {
        let mut fields = some_fields(random, &[33434, 36864]);
        if random.below(2) == 0 {
            let at = directory(form, &mut out, &[ascii(1, b"R98\0")], 0);
            fields.push((40965, 4, 1, form.long(at)));
        }
        let at = directory(form, &mut out, &fields, 0);
        ifd0.push((34665, 4, 1, form.long(at)));
    }
    if random.below(3) == 0 {
        let fields = some_fields(random, &[1, 2]);
        let at = directory(form, &mut out, &fields, 0);
        ifd0.push((34853, 4, 1, form.long(at)));
    }
    for tag in [270, 315, 33432] {
        if random.below(2) == 0 {
            ifd0.push(ascii(tag, &words(random)));
        }
    }
    if random.below(8) == 0 {
        // Out of line where other than text lies, before or after it.
        let at = random.below(ifd0.len() + 1);
        ifd0.insert(at, (700, 7, 9, vec![3; 9]));
    }
    if random.below(4) > 0 {
        ifd0.sort_by_key(|field| field.0);
    }
    let at = directory(form, &mut out, &ifd0, link);
    out[4..8].copy_from_slice(&form.long(at));
    if random.below(6) == 0 {
        out.extend([0; 3]);
    }
    out
}

fn wanted(random: &mut Random) -> FileInfo {
    let text = |random: &mut Random| {
        let len = [0, 0, 1, 2, 3, 4, 5, 30][random.below(8)];
        (0..len)
            .map(|_| ['a', 'é', ' ', ';'][random.below(4)])
            .collect::<String>()
    };
    FileInfo {
        creator: (0..random.below(3)).map(|_| text(random)).collect(),
        copyright: text(random),
        description: text(random),
        keywords: vec!["k".into()],
    }
}

/// Reads and edits `blob` both ways; the edited packet, when there is one.
fn same_exif(blob: &[u8], info: &FileInfo) -> Option<Vec<u8>> {
    let want = stated(legacy::exif_fields(blob));
    assert_eq!(live::exif_fields(blob), want, "{blob:?}");
    let got = live::exif_written(blob, info);
    assert_eq!(
        got,
        legacy::exif_written(blob, info),
        "{info:?} in {blob:?}"
    );
    got
}

#[test]
fn exif_text_reads_and_writes_the_same() {
    let mut random = Random(3715);
    let (mut edits, mut replaced, mut left) = (0, 0, 0);
    for round in 0..25_000 {
        let whole = packet(&mut random, 0);
        // An edit over an edit: the tail this module writes is cut and written again.
        let mut blob = whole.clone();
        for _ in 0..4 {
            let info = wanted(&mut random);
            let Some(next) = same_exif(&blob, &info) else {
                left += 1;
                continue;
            };
            edits += 1;
            replaced += usize::from(next.len() <= blob.len());
            blob = next;
            assert_eq!(
                same_exif(&blob, &info),
                None,
                "an edit made is an edit held"
            );
        }
        let info = wanted(&mut random);
        for bytes in [&whole, &blob] {
            for _ in 0..6 {
                let mut bytes = bytes.clone();
                spoil(&mut random, &mut bytes);
                same_exif(&bytes, &info);
            }
            if round % 100 == 0 {
                for end in 0..bytes.len() {
                    same_exif(&bytes[..end], &info);
                }
            }
        }
    }
    assert!(
        edits > 50_000 && replaced > 10_000 && left > 100,
        "{edits} {replaced} {left}"
    );
}

#[test]
fn a_packet_at_the_jpeg_bound_is_edited_the_same() {
    let mut random = Random(3716);
    let (mut grown, mut stripped) = (0, 0);
    for round in 0..6000 {
        // The stored packet is about the bound, or an edit takes it there.
        let small = packet(&mut random, 0).len();
        let pad = (65_527 + random.below(60)).saturating_sub(small + random.below(260));
        let mut blob = packet(&mut random, pad);
        if round % 3 == 0 {
            blob.resize(65_520 + random.below(16), 0);
        }
        let info = wanted(&mut random);
        if let Some(next) = same_exif(&blob, &info) {
            if next.len() == blob.len() {
                stripped += 1;
            } else {
                grown += 1;
            }
        }
    }
    assert!(grown > 500 && stripped > 500, "{grown} {stripped}");
}

#[test]
fn a_packet_on_each_side_of_the_jpeg_bound_is_edited_the_same() {
    let mut random = Random(3718);
    let info = FileInfo {
        description: "twelve bytes".into(),
        ..FileInfo::default()
    };
    let (mut grown, mut stripped) = (0, 0);
    for _ in 0..12 {
        let form = Form {
            little: random.below(2) == 0,
            big: false,
        };
        // An edit appends about a hundred bytes: every length of packet takes it past the bound or not.
        for pad in 65_380..65_530 {
            let mut blob = if form.little { *b"II" } else { *b"MM" }.to_vec();
            blob.extend(form.short(42));
            blob.extend([0; 4]);
            blob.resize(8 + pad, 0x55);
            let fields = [ascii(315, b"someone\0"), ascii(700, b"kept text\0")];
            let at = directory(form, &mut blob, &fields[random.below(2)..], 0);
            blob[4..8].copy_from_slice(&form.long(at));
            match same_exif(&blob, &info) {
                Some(next) if next.len() == blob.len() => stripped += 1,
                Some(_) => grown += 1,
                None => {}
            }
        }
    }
    assert!(grown > 100 && stripped > 50, "{grown} {stripped}");
}

#[test]
fn text_values_that_share_bytes_are_cut_the_same() {
    let mut random = Random(3719);
    let mut cut = 0;
    for _ in 0..200_000 {
        let form = Form {
            little: random.below(2) == 0,
            big: false,
        };
        let mut blob = if form.little { *b"II" } else { *b"MM" }.to_vec();
        blob.extend(form.short(42));
        let area = 24;
        blob.extend(form.long(8 + area));
        blob.extend((0..area).map(|_| [0, b'a'][random.below(2)]));
        let count = 1 + random.below(6);
        blob.extend(form.short(count as u16));
        for _ in 0..count {
            // Ranges that end where IFD0 starts, or where another starts.
            let end = [24, 24, 23, 16, 16, 15, 11][random.below(7)] as u32;
            let len = [5, 7, 8, 9][random.below(4)].min(end);
            blob.extend(form.short([270, 315, 33432, 700][random.below(9) % 4]));
            blob.extend(form.short(2));
            blob.extend(form.long(len));
            blob.extend(form.long(8 + end - len));
        }
        blob.extend([0; 4]);
        let info = wanted(&mut random);
        let whole = same_exif(&blob, &info);
        cut += usize::from(whole.is_some_and(|next| next.get(8..32) != blob.get(8..32)));
    }
    assert!(cut > 10_000, "{cut}");
}

#[test]
fn a_directory_at_its_most_entries_is_edited_the_same() {
    let mut random = Random(3717);
    for count in [996, 997, 998, 999, 1000, 1001] {
        for little in [false, true] {
            let form = Form { little, big: false };
            let mut out = if little { *b"II" } else { *b"MM" }.to_vec();
            out.extend(form.short(42));
            out.extend([0; 4]);
            let fields: Vec<Field> = (0..count)
                .map(|i| (i as u16 + 300, 3, 1, vec![1, 2]))
                .filter(|field| field.0 != 315)
                .chain([ascii(33432, b"old text\0")])
                .collect();
            let at = directory(form, &mut out, &fields, 0);
            out[4..8].copy_from_slice(&form.long(at));
            for _ in 0..40 {
                same_exif(&out, &wanted(&mut random));
            }
        }
    }
}
