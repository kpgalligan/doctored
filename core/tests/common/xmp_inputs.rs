//! XMP packets for the parity tests of what reads or rewrites one (`blood_{xmp,metadata}.rs`): packets a writer might make, with
//! every construct the scanner knows, and runs of the pieces they are made of in no order a writer would use.

use crate::random_bits::Random;

pub const NOTE: &str = "http://ns.adobe.com/xmp/note/";
const DC: &str = "http://purl.org/dc/elements/1.1/";
const PHOTOSHOP: &str = "http://ns.adobe.com/photoshop/1.0/";
const IMAGE: &str = "http://ns.google.com/photos/1.0/image/";
const DEPTH: &str = "http://ns.google.com/photos/1.0/depthmap/";
const TIFF: &str = "http://ns.adobe.com/tiff/1.0/";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";

fn pick<'a>(random: &mut Random, from: &[&'a str]) -> &'a str {
    from[random.below(from.len())]
}

/// Whitespace of any kind, at least one.
fn gap(random: &mut Random) -> &'static str {
    pick(random, &[" ", " ", " ", "\n ", "\t", "\r\n", "\x0C", "  "])
}

/// Text with entities, markup's own characters where they are legal, and characters of every UTF-8 width.
fn words(random: &mut Random, most: usize) -> String {
    (0..random.below(most + 1))
        .map(|_| {
            pick(
                random,
                &[
                    "a", "Zoë", "漢", "😀", " ", ">", "&amp;", "&lt;", "&#x41;", "&#233;", "&bad;",
                    "&", "\r\n", "\u{85}", "\u{A0}", "'", "/", "=", ";", "\u{1}", "300/1", "1",
                ],
            )
        })
        .collect()
}

/// A namespace declaration: the usual prefix of a namespace, or another's, or the default one.
fn declaration(random: &mut Random) -> String {
    let prefix = pick(
        random,
        &[
            ":dc",
            ":dc",
            ":d",
            ":xmpNote",
            ":xmpNote",
            ":n",
            ":photoshop",
            ":GImage",
            ":GDepth",
            ":tiff",
            ":rdf",
            "",
            ":é",
        ],
    );
    let usual = match prefix {
        ":dc" | ":d" => DC,
        ":xmpNote" | ":n" => NOTE,
        ":photoshop" => PHOTOSHOP,
        ":GImage" => IMAGE,
        ":GDepth" => DEPTH,
        ":tiff" => TIFF,
        ":rdf" => RDF,
        _ => DC,
    };
    let uri = if random.below(8) == 0 {
        pick(random, &[DC, NOTE, PHOTOSHOP, IMAGE, DEPTH, "", "urn:x"])
    } else {
        usual
    };
    let quote = pick(random, &["\"", "\"", "'"]);
    let equals = pick(random, &["=", "=", "=", " = ", "\n="]);
    format!("{}xmlns{prefix}{equals}{quote}{uri}{quote}", gap(random))
}

fn declarations(random: &mut Random, most: usize) -> String {
    (0..random.below(most + 1))
        .map(|_| declaration(random))
        .collect()
}

pub fn guid(random: &mut Random) -> String {
    let digits = if random.below(2) == 0 {
        b"0123456789ABCDEF"
    } else {
        b"0123456789abcdef"
    };
    (0..32)
        .map(|_| char::from(digits[random.below(16)]))
        .collect()
}

/// A property as an attribute.
fn attribute(random: &mut Random, most: usize) -> String {
    let name = pick(
        random,
        &[
            "dc:format",
            "dc:creator",
            "photoshop:History",
            "photoshop:City",
            "n:HasExtendedXMP",
            "xmpNote:HasExtendedXMP",
            "GImage:Data",
            "GDepth:Data",
            "tiff:Orientation",
            "tiff:XResolution",
            "tiff:YResolution",
            "tiff:ResolutionUnit",
            "rdf:about",
            "rdf:about",
            "rdf:ID",
            "xml:lang",
            "plain",
            "un:bound",
            "é:è",
        ],
    );
    let value = if name.ends_with("XMP") && random.below(4) > 0 {
        let around = pick(random, &["", "", " ", "\n"]);
        format!("{around}{}{around}", guid(random))
    } else {
        words(random, most).replace(['"', '\''], "")
    };
    let quote = pick(random, &["\"", "\"", "'"]);
    let equals = pick(random, &["=", "=", "=", " =", "= "]);
    let value = value.replace(quote, "");
    format!("{}{name}{equals}{quote}{value}{quote}", gap(random))
}

fn attributes(random: &mut Random, count: usize, most: usize) -> String {
    (0..random.below(count + 1))
        .map(|_| attribute(random, most))
        .collect()
}

/// A comment or a processing instruction, which hold what would be markup elsewhere.
fn aside(random: &mut Random) -> &'static str {
    pick(
        random,
        &[
            "<!-- <a> -- -->",
            "<!---->",
            "<?pi </rdf:RDF> ?>",
            "<??>",
            "\n  ",
            " ",
        ],
    )
}

/// The container of a list or an alternative.
fn container(random: &mut Random, most: usize) -> String {
    let name = pick(random, &["Seq", "Bag", "Alt"]);
    let mut out = format!("<rdf:{name}>");
    for _ in 0..random.below(4) {
        let lang = pick(
            random,
            &[
                "",
                "",
                " xml:lang=\"x-default\"",
                " xml:lang='x-default'",
                " xml:lang=\"en\"",
                " a='>' xml:lang = \"x-default\"",
            ],
        );
        match random.below(6) {
            0 => out += "<rdf:li/>",
            1 => {
                out += &format!(
                    "<rdf:li{lang}> <![CDATA[{}]]>\n</rdf:li>",
                    words(random, most)
                )
            }
            2 => out += &format!("<rdf:li{lang}><b>{}</b></rdf:li>", words(random, most)),
            _ => out += &format!("<rdf:li{lang}>{}</rdf:li >", words(random, most)),
        }
    }
    out + &format!("</rdf:{name}>")
}

/// Elements inside one another, up to `depth` deep.
pub fn nested(depth: usize) -> String {
    let open: String = (0..depth).map(|i| format!("<e{i} a='>'>")).collect();
    let close: String = (0..depth).rev().map(|i| format!("</e{i}>")).collect();
    open + "x" + &close
}

/// A property as an element.
fn element(random: &mut Random, most: usize) -> String {
    let name = pick(
        random,
        &[
            "dc:creator",
            "dc:creator",
            "dc:rights",
            "dc:rights",
            "dc:description",
            "dc:description",
            "dc:subject",
            "dc:subject",
            "d:subject",
            "creator",
            "photoshop:History",
            "xmpNote:HasExtendedXMP",
            "n:HasExtendedXMP",
            "GImage:Data",
            "GDepth:Data",
            "tiff:Orientation",
            "tiff:XResolution",
            "tiff:YResolution",
            "tiff:ResolutionUnit",
            "un:bound",
        ],
    );
    let own = if random.below(4) == 0 {
        declarations(random, 2) + &attributes(random, 1, 2)
    } else {
        String::new()
    };
    let body = match random.below(9) {
        0 => return format!("<{name}{own}/>"),
        1 | 2 => words(random, most),
        3 => format!("<![CDATA[{}</{name}>]]>", words(random, most)),
        4 => {
            let depth = random.below(5);
            aside(random).to_owned() + &nested(depth)
        }
        5 if name.ends_with("XMP") => format!("\n{} ", guid(random)),
        _ => container(random, most),
    };
    format!(
        "<{name}{own}>{body}</{name}{}>",
        pick(random, &["", "", " "])
    )
}

fn description(random: &mut Random, most: usize) -> String {
    let start = format!(
        "<rdf:Description{}{}{}",
        attributes(random, 2, most),
        declarations(random, 4),
        attributes(random, 3, most)
    );
    if random.below(6) == 0 {
        return start + pick(random, &["/>", " />"]);
    }
    let mut out = start + pick(random, &[">", ">", " >"]);
    for _ in 0..random.below(6) {
        if random.below(3) == 0 {
            out += aside(random);
        }
        out += &element(random, most);
    }
    out + "</rdf:Description>"
}

/// The `x:xmpmeta` around `count` Descriptions at most, each value of `most` pieces at most.
pub fn meta(random: &mut Random, count: usize, most: usize) -> String {
    let mut out = String::new();
    let wrapped = random.below(6) > 0;
    if wrapped {
        let lang = pick(random, &["", "", " xml:lang='de'"]);
        out += &format!(
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"{lang}{}>",
            declarations(random, 2)
        );
    }
    out += &format!("<rdf:RDF xmlns:rdf=\"{RDF}\"{}>", declarations(random, 3));
    for _ in 0..random.below(count + 1) {
        out += pick(random, &["", "\n", "<!-- - -->"]);
        out += &description(random, most);
    }
    out += pick(random, &["</rdf:RDF>", "</rdf:RDF>", "\n</rdf:RDF >"]);
    if wrapped {
        out += "</x:xmpmeta>";
    }
    out
}

/// A whole packet as a file might hold one: with its processing instructions, a byte order mark, padding, or none, and
/// one in 40 as UTF-16.
pub fn packet(random: &mut Random, count: usize, most: usize) -> Vec<u8> {
    let mut text = String::new();
    if random.below(8) == 0 {
        text.push('\u{FEFF}');
    }
    if random.below(4) > 0 {
        text += "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n";
    }
    text += &meta(random, count, most);
    text += &pick(random, &["", " ", "\n", "\t"]).repeat(random.below(40));
    text += pick(
        random,
        &["<?xpacket end=\"w\"?>", "<?xpacket end='r'?>", ""],
    );
    match random.below(40) {
        0 => text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        1 => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        _ => text.into_bytes(),
    }
}

const PIECES: [&[u8]; 44] = [
    b"<rdf:RDF",
    b"<rdf:RDF>",
    b"</rdf:RDF>",
    b"<x:xmpmeta>",
    b"<x:xmpmeta/>",
    b"<rdf:Description",
    b"<rdf:Description>",
    b"<rdf:Description/>",
    b"<rdf:Description >",
    b"</rdf:Description>",
    b"<rdf:Descriptions>",
    b"<dc:creator>",
    b"</dc:creator>",
    b"<dc:creator/>",
    b"<tiff:Orientation>",
    b"</tiff:Orientation>",
    b"tiff:Orientation='6'",
    b" tiff:XResolution = \"72/1\"",
    b"<tiff:Orientation a='/'>",
    b" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"",
    b" xmlns=''",
    b" a='b'",
    b"a=\"b\"",
    b" :a='b'",
    b" a:='b'",
    b" a:b:c='d'",
    b"<",
    b">",
    b"/",
    b"/>",
    b"</",
    b"=",
    b"\"",
    b"'",
    b"<!--",
    b"-->",
    b"<![CDATA[",
    b"]]>",
    b"<?",
    b"?>",
    b" ",
    b"HasExtendedXMP",
    b"\xFF\xC3",
    b"text",
];

/// Up to `most` pieces in any order, half of them inside an `rdf:RDF`.
pub fn pieces(random: &mut Random, most: usize) -> Vec<u8> {
    let framed = random.below(2) == 0;
    let mut out = Vec::new();
    if framed {
        out.extend(b"<rdf:RDF><rdf:Description");
        out.extend(if random.below(2) == 0 {
            &b">"[..]
        } else {
            b" "
        });
    }
    for _ in 0..random.below(most + 1) {
        out.extend(PIECES[random.below(PIECES.len())]);
    }
    if framed {
        out.extend(b"</rdf:Description></rdf:RDF>");
    }
    out
}

/// Spoils a packet in a few places: a byte, a piece put in, one copied over another, a stretch cut out, or its end.
pub fn spoil(random: &mut Random, bytes: &mut Vec<u8>) {
    for _ in 0..1 + random.below(3) {
        let len = bytes.len();
        if len < 20 {
            return;
        }
        let at = random.below(len - 12);
        match random.below(8) {
            0 => bytes[at] = random.next() as u8,
            1 => bytes[at] = b"<>/=\"' :&!?\n"[random.below(12)],
            2 | 3 => {
                let piece = PIECES[random.below(PIECES.len())];
                bytes.splice(at..at, piece.iter().copied());
            }
            4 => {
                let from = random.below(len - 12);
                let piece = bytes[from..from + 12].to_vec();
                bytes[at..at + 12].copy_from_slice(&piece);
            }
            5 | 6 => {
                let end = at + random.below(12);
                bytes.drain(at..end);
            }
            _ => bytes.truncate(at),
        }
    }
}
