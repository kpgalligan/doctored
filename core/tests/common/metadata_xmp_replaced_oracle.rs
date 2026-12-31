//! `core/src/metadata_xmp.rs` as it was before Blood took the packet's rewriting (`blood/metadata_xmp.blood`): the parity tests' oracle.

use std::ops::Range;

use doctored_core::export_metadata::Stamp;
use doctored_core::metadata::Resolution;

use crate::metadata_xmp_extended_oracle::note_spans;
use crate::metadata_xmp_oracle::{attribute_value, find};
use crate::xmp_rdf_oracle as xmp_rdf;

/// The namespaces of Google's pixel-bound camera properties (`GImage:`,
/// `GDepth:`), which a flat export drops.
const GOOGLE_PIXEL_NAMESPACES: [&[u8]; 2] = [
    b"http://ns.google.com/photos/1.0/image/",
    b"http://ns.google.com/photos/1.0/depthmap/",
];

/// The Dublin Core namespace `dc:creator` and `dc:rights` live in — the two
/// properties a metadata policy's stamp writes, and the only two this module
/// ever inserts. File Info (`file_info`) writes its four `dc:` properties
/// under the same declaration.
pub const DC_NAMESPACE: &[u8] = b"xmlns:dc=\"http://purl.org/dc/elements/1.1/\"";

/// The XMP packet as it should be written: the document's orientation,
/// resolution and resolution unit, in both spellings XMP uses for a simple
/// property — an `rdf:Description` attribute and a child element.
///
/// Always returns a packet: a property this module does not recognize is
/// left exactly as it was, so the worst case is the packet the source file
/// carried.
pub fn xmp_normalized(blob: &[u8], dpi: Resolution) -> Vec<u8> {
    let mut out = without_pixel_bound(blob).unwrap_or_else(|| blob.to_vec());
    // The rationals first is not significant — the four properties have
    // distinct names and no edit can create or destroy another's spelling.
    for (name, value) in [
        // The rotation is already in the pixels.
        ("tiff:Orientation", "1".to_string()),
        ("tiff:XResolution", rational(dpi.x)),
        ("tiff:YResolution", rational(dpi.y)),
        // 2 = inches, which is what the two rationals above are counted in.
        ("tiff:ResolutionUnit", "2".to_string()),
    ] {
        out = set_property(&out, name.as_bytes(), value.as_bytes());
    }
    out
}

/// `blob` without its Google pixel-bound properties and its
/// `HasExtendedXMP` notes (see the module doc); `None` when it carries none
/// of them or does not scan, so the bytes go on unchanged.
fn without_pixel_bound(blob: &[u8]) -> Option<Vec<u8>> {
    // A byte search first: both the namespace and the note's local name
    // must be spelled out, so a packet without either is never scanned.
    if find(blob, b"http://ns.google.com/photos/1.0/", 0).is_none()
        && find(blob, b"HasExtendedXMP", 0).is_none()
    {
        return None;
    }
    let rdf = xmp_rdf::scan(blob)?;
    let google = |ns: Option<&[u8]>| ns.is_some_and(|ns| GOOGLE_PIXEL_NAMESPACES.contains(&ns));
    let mut spans: Vec<Range<usize>> = note_spans(blob, &rdf);
    for d in &rdf.descriptions {
        let scope = xmp_rdf::Scope::new(blob, &rdf, d);
        for a in &d.attrs {
            if a.prefix.is_empty() || a.is_declaration(blob) {
                continue;
            }
            if google(scope.resolve(blob, &[], &blob[a.prefix.clone()])) {
                spans.push(a.span.clone());
            }
        }
        for c in &d.children {
            let ns = scope.resolve(blob, &c.declarations, &blob[c.prefix.clone()]);
            if google(ns) {
                spans.push(c.span.clone());
            }
        }
    }
    if spans.is_empty() {
        return None;
    }
    spans.sort_by_key(|r| r.start);
    Some(xmp_rdf::without(blob, &spans))
}

/// `blob` with the policy's credit inserted as `dc:creator` (an `rdf:Seq`)
/// and `dc:rights` (an `rdf:Alt` with the conventional `x-default` entry),
/// as the first children of the first `rdf:Description` element.
///
/// `None` when the packet has no `rdf:Description` OPENING tag — a
/// self-closing `<rdf:Description …/>` counts as none, because it has no
/// content model to put a property into and rewriting it into a container
/// would be authoring a packet rather than stamping one. The caller then
/// writes the normalized packet unchanged and reports `stamped: false`.
///
/// The namespace declaration is added to that same element unless the packet
/// already binds the `dc:` prefix anywhere, which is the case for every
/// packet Adobe's tools write.
///
/// A packet that ALREADY states a credit the stamp sets — a `dc:creator` or
/// `dc:rights` authored through File Info, or a camera's own — has it
/// replaced rather than joined by a second element of the same name, which
/// no reader is obliged to resolve in the stamp's favour: every stamped
/// property is removed and written once through File Info's writer
/// (`file_info::xmp_replaced`).
pub fn xmp_stamped(blob: &[u8], stamp: &Stamp) -> Option<Vec<u8>> {
    let stated = crate::file_info_replaced_oracle::xmp_fields(blob);
    if (stamp.author.is_some() && stated.creator.is_some())
        || (stamp.copyright.is_some() && stated.copyright.is_some())
    {
        return crate::file_info_replaced_oracle::xmp_replaced(blob, &stamp_edit(stamp)).ok();
    }
    const OPEN: &[u8] = b"<rdf:Description";
    let mut at = 0usize;
    let close = loop {
        let found = find(blob, OPEN, at)?;
        // The name must be whole: `<rdf:DescriptionX` is a different element.
        let after = found + OPEN.len();
        let whole = matches!(blob.get(after), Some(b) if
            b.is_ascii_whitespace() || *b == b'>' || *b == b'/');
        let end = after + blob.get(after..)?.iter().position(|&b| b == b'>')?;
        if whole && blob.get(end.checked_sub(1)?) != Some(&b'/') {
            break end;
        }
        at = after;
    };

    let mut out = Vec::with_capacity(blob.len() + 256);
    out.extend_from_slice(&blob[..close]);
    if find(blob, b"xmlns:dc=", 0).is_none() {
        out.push(b' ');
        out.extend_from_slice(DC_NAMESPACE);
    }
    out.push(b'>');
    properties(&mut out, stamp);
    out.extend_from_slice(&blob[close + 1..]);
    Some(out)
}

/// A complete `x:xmpmeta` packet holding nothing but the stamp — what an
/// export writes when the document carries no XMP of its own. It states
/// nothing about the picture, so it cannot contradict the EXIF block or the
/// container density the same save writes.
pub fn xmp_minimal(stamp: &Stamp) -> Vec<u8> {
    xmp_minimal_holding(|out| properties(out, stamp))
}

/// The minimal packet around whatever `properties` writes: the ONE packet
/// this crate authors from nothing, shared by the stamp ([`xmp_minimal`])
/// and by File Info (`file_info::write`).
pub fn xmp_minimal_holding(properties: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut out = Vec::with_capacity(512);
    out.extend_from_slice(b"<?xpacket begin=\"\xEF\xBB\xBF\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>");
    out.extend_from_slice(b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">");
    out.extend_from_slice(b"<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">");
    dc_description(&mut out, properties);
    out.extend_from_slice(b"</rdf:RDF></x:xmpmeta>");
    out.extend_from_slice(b"<?xpacket end=\"w\"?>");
    out
}

/// One `rdf:Description` that binds the `dc:` prefix and holds whatever
/// `properties` writes.
pub fn dc_description(out: &mut Vec<u8>, properties: impl FnOnce(&mut Vec<u8>)) {
    out.extend_from_slice(b"<rdf:Description rdf:about=\"\" ");
    out.extend_from_slice(DC_NAMESPACE);
    out.push(b'>');
    properties(out);
    out.extend_from_slice(b"</rdf:Description>");
}

/// The stamp as the Dublin Core edit it is: `dc:creator` with the one
/// author, `dc:rights` with the copyright, the other two properties left
/// alone.
fn stamp_edit(stamp: &Stamp) -> crate::file_info_replaced_oracle::DcEdit<'_> {
    crate::file_info_replaced_oracle::DcEdit {
        creator: stamp.author.as_ref().map(std::slice::from_ref),
        rights: stamp.copyright.as_deref(),
        description: None,
        subject: None,
    }
}

/// The two property elements, in the containers the XMP specification gives
/// them: `dc:creator` is an ordered list, `dc:rights` a language alternative.
/// Written by File Info's writer, the one home of those shapes.
fn properties(out: &mut Vec<u8>, stamp: &Stamp) {
    stamp_edit(stamp).properties(out);
}

/// The five XML character entities. The stamp is caller text, so it must not
/// be able to close an element or open an attribute.
pub fn escaped(out: &mut Vec<u8>, text: &[u8]) {
    for &byte in text {
        match byte {
            b'&' => out.extend_from_slice(b"&amp;"),
            b'<' => out.extend_from_slice(b"&lt;"),
            b'>' => out.extend_from_slice(b"&gt;"),
            b'"' => out.extend_from_slice(b"&quot;"),
            b'\'' => out.extend_from_slice(b"&apos;"),
            other => out.push(other),
        }
    }
}

/// A ppi as the `n/d` XMP TIFF schema spells a Rational — the same choice
/// `metadata_write::rational_bytes` makes for the EXIF copy, so the two
/// statements in one file read identically: an integral ppi is `300/1`
/// rather than `3000000/10000`, and anything else keeps the four decimals
/// `Resolution::sane` stores.
fn rational(ppi: f32) -> String {
    let v = f64::from(ppi);
    if (v - v.round()).abs() < 1e-4 {
        format!("{}/1", v.round().max(1.0) as u32)
    } else {
        format!("{}/10000", (v * 10_000.0).round().max(1.0) as u32)
    }
}

/// Every occurrence of `name` rewritten to `value`, in both spellings:
/// `name="…"` (or `name='…'`) and `<name …>…</name>`.
fn set_property(blob: &[u8], name: &[u8], value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(blob.len());
    let mut i = 0usize;
    while i < blob.len() {
        let Some(found) = find(blob, name, i) else {
            break;
        };
        // The name must be whole: `tiff:Orientation` inside a longer name is
        // a different property, and rewriting part of one would corrupt it.
        // What comes BEFORE it decides which spelling this is — `<` for an
        // element, anything else for an attribute — and a name that is a
        // suffix of a longer one (`xmp:tiff:Orientation` is not a thing, but
        // costs nothing to exclude) is skipped.
        let after = found + name.len();
        let before = blob[..found].last().copied();
        let opens = before == Some(b'<');
        let attribute = matches!(before, Some(b) if b.is_ascii_whitespace());
        let boundary = matches!(blob.get(after), Some(b) if
            b.is_ascii_whitespace() || *b == b'=' || *b == b'>' || *b == b'/');
        let end = if boundary && opens {
            element_value(blob, after, name).map(|span| replace(&mut out, blob, i, span, value))
        } else if boundary && attribute {
            attribute_value(blob, after).map(|span| replace(&mut out, blob, i, span, value))
        } else {
            None
        };
        match end {
            Some(end) => i = end,
            None => {
                // Not a spelling we rewrite: copy the name through and carry
                // on past it, so a second occurrence still gets its chance.
                out.extend_from_slice(&blob[i..after]);
                i = after;
            }
        }
    }
    out.extend_from_slice(&blob[i.min(blob.len())..]);
    out
}

/// Copies `blob[at..span.start]`, then `value`, and answers where to carry
/// on from.
fn replace(
    out: &mut Vec<u8>,
    blob: &[u8],
    at: usize,
    span: std::ops::Range<usize>,
    value: &[u8],
) -> usize {
    out.extend_from_slice(&blob[at..span.start]);
    out.extend_from_slice(value);
    span.end
}

/// The text span of `<name …>text</name>`, given the offset just past the
/// name in the OPENING tag. `None` for a self-closing element (which has no
/// text to rewrite), for an unterminated tag, or when the matching close tag
/// is missing — every one of those is a packet we leave as we found it.
fn element_value(blob: &[u8], after_name: usize, name: &[u8]) -> Option<std::ops::Range<usize>> {
    let close = after_name + blob.get(after_name..)?.iter().position(|&b| b == b'>')?;
    if blob.get(close.checked_sub(1)?) == Some(&b'/') {
        return None;
    }
    let start = close + 1;
    let mut end_tag = Vec::with_capacity(name.len() + 3);
    end_tag.extend_from_slice(b"</");
    end_tag.extend_from_slice(name);
    end_tag.push(b'>');
    let end = find(blob, &end_tag, start)?;
    // An element holding markup rather than plain text is not a simple
    // property; replacing across it would produce nonsense.
    if blob[start..end].contains(&b'<') {
        return None;
    }
    Some(start..end)
}
