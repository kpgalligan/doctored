//! What reads and rewrites an XMP packet, in `blood/` against the Rust it replaced
//! (`common/{xmp_rdf,metadata_xmp_replaced,metadata_xmp_split,file_info_replaced,md5}_oracle.rs`): the RDF scan, an export's
//! packet, its credit, File Info's fields and edit, and the split of ExtendedXMP. The merge is `blood_metadata.rs`'.

use doctored_core::blood::probe_metadata as live;
use doctored_core::blood::probe_records as records;
use doctored_core::export_metadata::Stamp;
use doctored_core::file_info;
use doctored_core::metadata::{Metadata, Resolution};

use crate::file_info_replaced_oracle as info;
use crate::metadata_xmp_replaced_oracle as xmp;
use crate::metadata_xmp_split_oracle as split;
use crate::random_bits::Random;
use crate::xmp_inputs::{guid, nested, packet, pieces, spoil, NOTE};
use crate::xmp_rdf_oracle::{self as rdf, Attr, Rdf};

type Span = std::ops::Range<usize>;

/// What the oracle found, laid out as `drb_xmp_scan` lays it.
fn laid(found: &Rdf) -> Vec<usize> {
    fn spans(out: &mut Vec<usize>, spans: &[&Span]) {
        out.extend(spans.iter().flat_map(|s| [s.start, s.end]));
    }
    fn attrs(out: &mut Vec<usize>, list: &[Attr]) {
        out.push(list.len());
        for a in list {
            spans(out, &[&a.span, &a.prefix, &a.local, &a.value]);
        }
    }
    let mut out = vec![found.rdf_end];
    attrs(&mut out, &found.inherited);
    out.push(found.descriptions.len());
    for d in &found.descriptions {
        spans(
            &mut out,
            &[&d.start_tag, &d.end_tag.clone().unwrap_or(0..0)],
        );
        out.push(d.insert_at);
        attrs(&mut out, &d.attrs);
        out.push(d.children.len());
        for c in &d.children {
            spans(&mut out, &[&c.span, &c.prefix, &c.local]);
            attrs(&mut out, &c.declarations);
        }
    }
    out
}

fn stamp(random: &mut Random) -> Stamp {
    let one = |random: &mut Random| {
        let texts = [None, Some("Zoë <&>\"'"), Some(""), Some("© 漢 ltd")];
        texts[random.below(4)].map(str::to_owned)
    };
    Stamp {
        author: one(random),
        copyright: one(random),
    }
}

/// An edit's owned values, each `None` for a property it leaves.
type Edit = (
    Option<Vec<String>>,
    Option<String>,
    Option<String>,
    Option<Vec<String>>,
);

fn edit(random: &mut Random) -> Edit {
    let text = |random: &mut Random| ["", "a&b", "Zoë", "<x>\n'\""][random.below(4)].to_owned();
    let list = |random: &mut Random| {
        (random.below(3) > 0).then(|| (0..random.below(4)).map(|_| text(random)).collect())
    };
    let one = |random: &mut Random| (random.below(3) > 0).then(|| text(random));
    (list(random), one(random), one(random), list(random))
}

/// What became of the packets given to `same`.
#[derive(Debug, Default)]
struct Seen {
    scanned: usize,
    stated: usize,
    rewritten: usize,
    stamped: usize,
    replaced: usize,
}

impl Seen {
    /// Each reader and each rewriter of `packet`, against the Rust.
    fn same(&mut self, random: &mut Random, packet: &[u8]) {
        let shown = packet.escape_ascii();
        let scan = live::xmp_scan(packet);
        assert_eq!(scan, rdf::scan(packet).as_ref().map(laid), "{shown}");
        self.scanned += usize::from(scan.is_some());

        let fields = records::xmp_fields(packet);
        let f = info::xmp_fields(packet);
        self.stated += usize::from(fields != Default::default());
        let want = (f.creator, f.copyright, f.description, f.keywords);
        assert_eq!(fields, want, "{shown}");

        let dpi = Resolution {
            x: [300.0, 72.0, 150.5, 0.2][random.below(4)],
            y: 299.9,
        };
        let normalized = live::xmp_normalized(packet, dpi);
        assert_eq!(normalized, xmp::xmp_normalized(packet, dpi), "{shown}");
        self.rewritten += usize::from(normalized != packet);

        let stamp = stamp(random);
        let stamped = live::xmp_stamped(packet, &stamp);
        assert_eq!(
            stamped,
            xmp::xmp_stamped(packet, &stamp),
            "{stamp:?} {shown}"
        );
        self.stamped += usize::from(stamped.is_some());

        let (creator, rights, description, subject) = &edit(random);
        let (creator, subject) = (creator.as_deref(), subject.as_deref());
        let (rights, description) = (rights.as_deref(), description.as_deref());
        let replaced = live::xmp_replaced(packet, (creator, rights, description, subject));
        let with = info::DcEdit {
            creator,
            rights,
            description,
            subject,
        };
        assert_eq!(replaced, info::xmp_replaced(packet, &with), "{shown}");
        self.replaced += usize::from(replaced.is_ok_and(|next| next != packet));

        let segments = live::jpeg_xmp_segments(packet);
        assert_eq!(segments, split::jpeg_xmp_segments(packet), "{shown}");
    }
}

#[test]
fn packets_read_and_rewrite_the_same() {
    let mut random = Random(4301);
    let mut seen = Seen::default();
    for round in 0..60_000 {
        let whole = packet(&mut random, 3, 3);
        seen.same(&mut random, &whole);
        for _ in 0..5 {
            let mut bytes = whole.clone();
            spoil(&mut random, &mut bytes);
            seen.same(&mut random, &bytes);
        }
        if round % 400 == 0 {
            for end in 0..whole.len() {
                seen.same(&mut random, &whole[..end]);
            }
        }
    }
    let Seen {
        scanned, stated, ..
    } = seen;
    assert!(scanned > 100_000 && stated > 30_000, "{seen:?}");
    assert!(
        seen.rewritten > 50_000 && seen.stamped > 100_000 && seen.replaced > 50_000,
        "{seen:?}"
    );
}

#[test]
fn pieces_in_any_order_read_and_rewrite_the_same() {
    let mut random = Random(4302);
    let mut seen = Seen::default();
    for _ in 0..300_000 {
        let bytes = pieces(&mut random, 9);
        seen.same(&mut random, &bytes);
    }
    assert!(seen.scanned > 5_000 && seen.stamped > 20_000, "{seen:?}");
}

#[test]
fn nesting_and_long_lists_scan_the_same() {
    let mut random = Random(4303);
    let mut seen = Seen::default();
    let framed = |body: &str| {
        format!("<rdf:RDF><rdf:Description>{body}</rdf:Description></rdf:RDF>").into_bytes()
    };
    // The cap counts the elements open, the property itself among them.
    for depth in [1, 2, 127, 128, 129, 130, 5000, 200_000] {
        let packet = framed(&nested(depth));
        seen.same(&mut random, &packet);
        assert_eq!(live::xmp_scan(&packet).is_some(), depth <= 128, "{depth}");
        // Never closed, and closed by the wrong name.
        let open = framed(&"<a>".repeat(depth));
        assert_eq!(live::xmp_scan(&open), None);
        assert!(rdf::scan(&open).is_none());
        let closed = framed(&("<a>".repeat(depth) + &"</b>".repeat(depth)));
        assert_eq!(live::xmp_scan(&closed), None);
        assert!(rdf::scan(&closed).is_none());
    }
    // 10⁵ attributes and bindings, each prefix twice, and as many children that ask for one.
    let mut attrs = String::new();
    let mut children = String::new();
    for i in 0..100_000 {
        let uri = [NOTE, "http://purl.org/dc/elements/1.1/", "urn:x"][i % 3];
        attrs += &format!(" xmlns:p{}='{uri}' p{i}:a='b'", i % 50_000);
        children += &format!("<p{}:HasExtendedXMP/>", i % 60_000);
    }
    let packet = format!("<rdf:RDF><rdf:Description{attrs}>{children}</rdf:Description></rdf:RDF>");
    seen.same(&mut random, packet.as_bytes());
    // Every child of a list, and many Descriptions.
    let many = "<rdf:Description dc:a='1'><dc:b/></rdf:Description>".repeat(50_000);
    let packet = format!("<rdf:RDF xmlns:dc='http://purl.org/dc/elements/1.1/'>{many}</rdf:RDF>");
    seen.same(&mut random, packet.as_bytes());
    assert_eq!(seen.scanned, 6, "{seen:?}");
}

#[test]
fn a_resolution_is_spelled_the_same() {
    let packet = b"<rdf:Description tiff:XResolution='1' ><tiff:YResolution>2</tiff:YResolution>";
    let mut random = Random(4304);
    for i in 0..400_000u32 {
        let bits = random.next();
        let of = |bits: u32| match i % 4 {
            0 => f32::from_bits(bits),
            1 => (bits % 300_000_000) as f32 / 10_000.0,
            // Beside a whole number, where the two forms part.
            2 => (bits % 3000) as f32 + (bits >> 20) as f32 * 1e-7 - 2e-4,
            _ => (bits % 30_001) as f32,
        };
        let dpi = Resolution {
            x: of(bits as u32),
            y: of((bits >> 32) as u32),
        };
        assert_eq!(
            live::xmp_normalized(packet, dpi),
            xmp::xmp_normalized(packet, dpi),
            "{dpi:?}"
        );
    }
}

#[test]
fn a_packet_made_from_nothing_is_the_same() {
    let mut random = Random(4305);
    for _ in 0..5000 {
        let stamp = stamp(&mut random);
        assert_eq!(
            live::xmp_minimal(&stamp),
            xmp::xmp_minimal(&stamp),
            "{stamp:?}"
        );
        let (creator, rights, description, subject) = &edit(&mut random);
        let (creator, subject) = (creator.as_deref(), subject.as_deref());
        let (rights, description) = (rights.as_deref(), description.as_deref());
        let with = info::DcEdit {
            creator,
            rights,
            description,
            subject,
        };
        assert_eq!(
            live::xmp_minimal_holding((creator, rights, description, subject)),
            xmp::xmp_minimal_holding(|out| with.properties(out))
        );
    }
}

// -------------------------------------------------------------- File Info --

#[test]
fn file_info_reads_the_three_packets_the_same() {
    let mut random = Random(4306);
    let mut some = [0; 4];
    let texts: [&[u8]; 12] = [
        b"a",
        b";",
        b" ",
        b"\r\n",
        b"\r",
        b"\n",
        b"\0",
        b"\xE9",
        b"\x07",
        b"\xC2\x85",
        "漢".as_bytes(),
        b"\xC2\xA0",
    ];
    for round in 0..120_000 {
        let text = |random: &mut Random| -> Vec<u8> {
            let count = random.below(8);
            (0..count)
                .flat_map(|_| texts[random.below(texts.len())])
                .copied()
                .collect()
        };
        let mut iim = Vec::new();
        for _ in 0..random.below(5) {
            let value = text(&mut random);
            iim.extend([
                0x1C,
                2,
                [25, 80, 116, 120][random.below(4)],
                0,
                value.len() as u8,
            ]);
            iim.extend(value);
        }
        let mut run = b"8BIM\x04\x04\0\0".to_vec();
        run.extend((iim.len() as u32).to_be_bytes());
        run.extend(&iim);
        run.resize(run.len().next_multiple_of(2), 0);
        // IFD0 with some of the three tags, their text after it.
        let tags: Vec<u16> = [270, 315, 33432]
            .into_iter()
            .filter(|_| random.below(2) == 0)
            .collect();
        let mut exif = b"MM\0\x2A\0\0\0\x08".to_vec();
        exif.extend((tags.len() as u16).to_be_bytes());
        let mut tail = Vec::new();
        for &tag in &tags {
            let mut value = text(&mut random);
            value.resize(value.len().max(5), 0);
            exif.extend(tag.to_be_bytes());
            exif.extend(2u16.to_be_bytes());
            exif.extend((value.len() as u32).to_be_bytes());
            exif.extend((14 + 12 * tags.len() as u32 + tail.len() as u32).to_be_bytes());
            tail.extend(value);
        }
        exif.extend([0; 4]);
        exif.extend(tail);
        let packet = packet(&mut random, 2, 4);
        let held = |has: bool, packet: Vec<u8>| has.then(|| packet.into());
        let metadata = Metadata {
            xmp: held(round % 3 == 0, packet),
            iptc: held(random.below(2) == 0, run),
            exif: held(random.below(4) > 0, exif),
        };
        let got = file_info::read(&metadata);
        assert_eq!(got, info::read(&metadata), "{metadata:?}");
        some[0] += usize::from(!got.creator.is_empty());
        some[1] += usize::from(!got.copyright.is_empty());
        some[2] += usize::from(!got.description.is_empty());
        some[3] += usize::from(!got.keywords.is_empty());
    }
    assert!(some.iter().all(|&n| n > 15_000), "{some:?}");
}

// ------------------------------------------------------------------ split --

/// A packet of about `size` bytes in properties of every kind, and some of its padding.
fn large(random: &mut Random, size: usize) -> Vec<u8> {
    let mut whole = packet(random, 4, 2);
    let mut left = size.saturating_sub(whole.len());
    while left > 0 {
        let part = left.min([200, 3000, 20_000, 60_000, 90_000][random.below(5)]);
        left -= part;
        let filler = "x".repeat(part);
        let text = String::from_utf8_lossy(&whole).into_owned();
        // In an attribute, in an element or as padding, wherever there is such a place.
        let (find, with) = match random.below(6) {
            0 => (
                "<rdf:Description",
                format!("<rdf:Description big{left}:a='{filler}'"),
            ),
            1 => (
                "</rdf:Description>",
                format!("<big:b>{filler}</big:b></rdf:Description>"),
            ),
            2 => (
                "</rdf:Description>",
                format!("<photoshop:History>{filler}</photoshop:History></rdf:Description>"),
            ),
            3 => ("<?xpacket end", " ".repeat(part) + "<?xpacket end"),
            4 => (
                "</rdf:RDF>",
                format!("<rdf:Description><c:c>{filler}</c:c></rdf:Description></rdf:RDF>"),
            ),
            _ => ("</rdf:RDF>", format!("<!--{filler}--></rdf:RDF>")),
        };
        let places: Vec<usize> = text.match_indices(find).map(|(at, _)| at).collect();
        if places.is_empty() {
            whole.extend(filler.bytes());
            continue;
        }
        let at = places[random.below(places.len())];
        whole = [&text[..at], &with, &text[at + find.len()..]]
            .concat()
            .into_bytes();
    }
    whole
}

/// Splits `packet` both ways; how many segments it takes, when it can be written.
fn same_split(packet: &[u8]) -> Option<usize> {
    let got = live::jpeg_xmp_segments(packet);
    let want = split::jpeg_xmp_segments(packet);
    assert_eq!(got.as_ref().map(Vec::len), want.as_ref().map(Vec::len));
    assert!(got == want, "{} bytes", packet.len());
    got.map(|segments| segments.len())
}

#[test]
fn a_large_packet_splits_the_same() {
    let mut random = Random(4307);
    let (mut one, mut more, mut none) = (0, 0, 0);
    for round in 0..12_000 {
        let size = [65_504, 70_000, 130_000, 300_000][random.below(4)];
        let size = size + random.below(400) - 200;
        let mut packet = large(&mut random, size);
        if round % 4 == 0 {
            spoil(&mut random, &mut packet);
        }
        match same_split(&packet) {
            Some(1) => one += 1,
            Some(_) => more += 1,
            None => none += 1,
        }
    }
    assert!(
        one > 1000 && more > 3000 && none > 500,
        "{one} {more} {none}"
    );
}

#[test]
fn a_split_at_each_limit_is_the_same() {
    let note = format!(" xmpNote:HasExtendedXMP='{}'", guid(&mut Random(1)));
    let framed = |attrs: &str, body: &str| {
        let bound = format!("<rdf:RDF xmlns:xmpNote='{NOTE}'><rdf:Description{attrs}>");
        [&bound, body, "</rdf:Description></rdf:RDF>"]
            .concat()
            .into_bytes()
    };
    let bare = framed("", "").len();
    let noted = " xmpNote:HasExtendedXMP=\"\"".len() + 32;
    // The whole packet, the packet without a stale note, and what stays once a property has moved, each at the limit of
    // a segment and beside it.
    let mut counts = Vec::new();
    for near in 65_500..65_510 {
        let comment = |size: usize| format!("<!--{}-->", "y".repeat(size - 7));
        counts.push(same_split(&framed("", &comment(near - bare))));
        counts.push(same_split(&framed(&note, &comment(near - bare))));
        let kept = comment(near - bare - noted) + &format!("<a:b>{}</a:b>", "m".repeat(100));
        counts.push(same_split(&framed("", &kept)));
    }
    for wanted in [Some(1), Some(2), None] {
        assert!(counts.contains(&wanted), "{wanted:?}");
    }
    // The extension at a whole number of chunks, and beside it.
    let mut chunks = Vec::new();
    for size in 3 * 65_458 - 260..3 * 65_458 - 60 {
        chunks.push(same_split(&framed(
            "",
            &format!("<a:b>{}</a:b>", "z".repeat(size)),
        )));
    }
    assert!(
        chunks.contains(&Some(4)) && chunks.contains(&Some(5)),
        "{chunks:?}"
    );
    // The two packets together at the cap of a blob, and past it.
    let cap = 16 * 1024 * 1024;
    let mut whole = Vec::new();
    for size in (cap - 700..cap + 100).step_by(57) {
        whole.push(same_split(&framed(
            "",
            &format!("<a:b>{}</a:b>", "z".repeat(size)),
        )));
    }
    assert!(
        whole[0].is_some() && whole.last() == Some(&None),
        "{whole:?}"
    );
}

#[test]
fn a_digest_a_crc_and_a_segment_are_the_same() {
    let mut random = Random(4308);
    let lengths = (0..400).chain([65_535, 65_536, 1_000_003]);
    for len in lengths {
        let bytes: Vec<u8> = (0..len).map(|_| random.next() as u8).collect();
        assert_eq!(
            doctored_core::md5::md5(&bytes),
            crate::md5_oracle::md5(&bytes),
            "{len}"
        );
        assert_eq!(
            live::crc32(&bytes),
            crate::metadata_oracle::crc32(&bytes),
            "{len}"
        );
    }
    for id in [&b""[..], b"Exif\0\0", b"http://ns.adobe.com/xap/1.0/\0"] {
        for len in [
            0, 1, 255, 256, 65_503, 65_504, 65_505, 65_527, 65_528, 65_533, 65_534, 90_000,
        ] {
            let payload = vec![7; len];
            assert_eq!(
                live::jpeg_segment(0xE1, id, &payload),
                split::jpeg_segment(0xE1, id, &payload),
                "{len}"
            );
        }
    }
}
