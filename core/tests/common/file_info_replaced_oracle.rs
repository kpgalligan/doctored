//! `core/src/file_info.rs` as it was before Blood took the scan and the packet's edit (`blood/file_info.blood`): the parity tests' oracle.

use std::ops::Range;

use doctored_core::file_info::FileInfo;
use doctored_core::metadata::Metadata;

use crate::file_info_legacy_oracle as legacy;
use crate::file_info_oracle::{list_items as entries, unescaped};
use crate::metadata_xmp_oracle::find;
use crate::metadata_xmp_replaced_oracle::{dc_description, escaped, DC_NAMESPACE};
use crate::xmp_rdf_oracle as xmp_rdf;

/// What one packet states, field by field. `None` is "this packet has no
/// such element", which is what lets [`read`] fall through to the next
/// packet; `Some` of an empty value is an element that is present and empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub creator: Option<Vec<String>>,
    pub copyright: Option<String>,
    pub description: Option<String>,
    pub keywords: Option<Vec<String>>,
}

/// The document's file info: per field the XMP element when present, else
/// the IIM dataset, else the EXIF tag, tidied for display (see the module
/// doc). Never fails: a packet that cannot be read states nothing.
pub fn read(metadata: &Metadata) -> FileInfo {
    let xmp = metadata.xmp.as_deref().map(xmp_fields).unwrap_or_default();
    let iim = metadata
        .iptc
        .as_deref()
        .map(legacy::iim_fields)
        .unwrap_or_default();
    let exif = metadata
        .exif
        .as_deref()
        .map(legacy::exif_fields)
        .unwrap_or_default();
    let list = |entries: Option<Vec<String>>| -> Vec<String> {
        entries
            .unwrap_or_default()
            .iter()
            .map(|entry| tidy(entry, false))
            .filter(|entry| !entry.is_empty())
            .collect()
    };
    FileInfo {
        creator: list(xmp.creator.or(iim.creator).or(exif.creator)),
        copyright: tidy(
            &xmp.copyright
                .or(iim.copyright)
                .or(exif.copyright)
                .unwrap_or_default(),
            false,
        ),
        description: tidy(
            &xmp.description
                .or(iim.description)
                .or(exif.description)
                .unwrap_or_default(),
            true,
        ),
        keywords: list(xmp.keywords.or(iim.keywords)),
    }
}

/// Stored text as it is shown: a CR LF pair or a bare CR becomes a line feed
/// where line feeds are kept, every other control character becomes a space,
/// and the ends are trimmed.
fn tidy(text: &str, line_feeds: bool) -> String {
    let unified = text.replace("\r\n", "\n").replace('\r', "\n");
    unified
        .chars()
        .map(|c| {
            if c.is_control() && !(line_feeds && c == '\n') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// The Dublin Core namespace URI: [`DC_NAMESPACE`] (its one home) between
/// the quotes of the declaration.
fn dc_uri() -> &'static [u8] {
    &DC_NAMESPACE[b"xmlns:dc=\"".len()..DC_NAMESPACE.len() - 1]
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Creator,
    Rights,
    Description,
    Subject,
}

/// Which of the four properties a Description child is, when its prefix
/// resolves to the Dublin Core namespace where it sits.
fn dc_field(packet: &[u8], scope: &xmp_rdf::Scope<'_>, child: &xmp_rdf::Child) -> Option<Field> {
    let uri = scope.resolve(packet, &child.declarations, &packet[child.prefix.clone()])?;
    if uri != dc_uri() {
        return None;
    }
    match &packet[child.local.clone()] {
        b"creator" => Some(Field::Creator),
        b"rights" => Some(Field::Rights),
        b"description" => Some(Field::Description),
        b"subject" => Some(Field::Subject),
        _ => None,
    }
}

/// The four fields as an XMP packet states them: the first element of each
/// name wins. A packet `xmp_rdf` cannot scan states nothing.
pub fn xmp_fields(packet: &[u8]) -> Found {
    let mut found = Found::default();
    let Some(rdf) = xmp_rdf::scan(packet) else {
        return found;
    };
    for d in &rdf.descriptions {
        let scope = xmp_rdf::Scope::new(packet, &rdf, d);
        for child in &d.children {
            let Some(field) = dc_field(packet, &scope, child) else {
                continue;
            };
            let items = list_items(packet, child);
            // A language alternative: its `x-default` entry, else its first.
            let chosen = || {
                items
                    .iter()
                    .find(|item| item.0)
                    .or(items.first())
                    .map(|item| item.1.clone())
                    .unwrap_or_default()
            };
            let all = || items.iter().map(|item| item.1.clone()).collect();
            match field {
                Field::Creator if found.creator.is_none() => found.creator = Some(all()),
                Field::Subject if found.keywords.is_none() => found.keywords = Some(all()),
                Field::Rights if found.copyright.is_none() => found.copyright = Some(chosen()),
                Field::Description if found.description.is_none() => {
                    found.description = Some(chosen());
                }
                _ => {}
            }
        }
    }
    found
}

/// The `rdf:li` entries of one property element, each with whether it is
/// the `x-default` language entry. An element holding plain text instead of
/// a container is one entry. Entities are decoded; an entry holding markup
/// other than one CDATA section is skipped.
fn list_items(packet: &[u8], child: &xmp_rdf::Child) -> Vec<(bool, String)> {
    let end = child.span.end.min(packet.len());
    let body = &packet[..end];
    let mut items = entries(body, child.span.start);
    if items.is_empty() && find(body, b"<rdf:li", child.span.start).is_none() {
        if let Some(text) = xmp_rdf::element_text(packet, child) {
            let text = unescaped(&packet[text]);
            if !text.trim().is_empty() {
                items.push((true, text));
            }
        }
    }
    items
}

/// Which Dublin Core properties an edit replaces, and with what. `None`
/// leaves that property's elements exactly as they are; `Some` removes every
/// one of them and writes the value when it is not empty.
pub struct DcEdit<'a> {
    pub creator: Option<&'a [String]>,
    pub rights: Option<&'a str>,
    pub description: Option<&'a str>,
    pub subject: Option<&'a [String]>,
}

impl DcEdit<'_> {
    fn replaces(&self, field: Field) -> bool {
        match field {
            Field::Creator => self.creator.is_some(),
            Field::Rights => self.rights.is_some(),
            Field::Description => self.description.is_some(),
            Field::Subject => self.subject.is_some(),
        }
    }

    /// True when at least one replaced property has a value to write.
    fn has_content(&self) -> bool {
        self.creator.is_some_and(|list| !list.is_empty())
            || self.rights.is_some_and(|text| !text.is_empty())
            || self.description.is_some_and(|text| !text.is_empty())
            || self.subject.is_some_and(|list| !list.is_empty())
    }

    /// The property elements, in the containers the XMP specification gives
    /// them: `dc:creator` an ordered list, `dc:rights` and `dc:description`
    /// language alternatives with the conventional `x-default` entry,
    /// `dc:subject` an unordered list. The ONE writer of these four shapes;
    /// a metadata policy's stamp goes through it too
    /// (`metadata_xmp::properties`).
    pub fn properties(&self, out: &mut Vec<u8>) {
        let list = |out: &mut Vec<u8>, name: &str, container: &str, entries: &[String]| {
            if entries.is_empty() {
                return;
            }
            out.extend_from_slice(format!("<dc:{name}><rdf:{container}>").as_bytes());
            for entry in entries {
                out.extend_from_slice(b"<rdf:li>");
                escaped(out, entry.as_bytes());
                out.extend_from_slice(b"</rdf:li>");
            }
            out.extend_from_slice(format!("</rdf:{container}></dc:{name}>").as_bytes());
        };
        let alternative = |out: &mut Vec<u8>, name: &str, text: &str| {
            if text.is_empty() {
                return;
            }
            out.extend_from_slice(
                format!("<dc:{name}><rdf:Alt><rdf:li xml:lang=\"x-default\">").as_bytes(),
            );
            escaped(out, text.as_bytes());
            out.extend_from_slice(format!("</rdf:li></rdf:Alt></dc:{name}>").as_bytes());
        };
        list(out, "creator", "Seq", self.creator.unwrap_or_default());
        alternative(out, "rights", self.rights.unwrap_or_default());
        alternative(out, "description", self.description.unwrap_or_default());
        list(out, "subject", "Bag", self.subject.unwrap_or_default());
    }
}

/// `packet` with the properties `edit` replaces removed wherever they are
/// and written once, in a new `rdf:Description` before `</rdf:RDF>` (see the
/// module doc). `Err` when `xmp_rdf` cannot describe the packet.
pub fn xmp_replaced(packet: &[u8], edit: &DcEdit<'_>) -> Result<Vec<u8>, String> {
    let rdf = xmp_rdf::scan(packet).ok_or(
        "file info cannot be written: the document's xmp packet has no rdf element this build can edit",
    )?;
    let mut spans: Vec<Range<usize>> = Vec::new();
    for d in &rdf.descriptions {
        let scope = xmp_rdf::Scope::new(packet, &rdf, d);
        let own: Vec<Range<usize>> = d
            .children
            .iter()
            .filter(|child| dc_field(packet, &scope, child).is_some_and(|f| edit.replaces(f)))
            .map(|child| child.span.clone())
            .collect();
        // A Description left with nothing but `rdf:about` and namespace
        // declarations states nothing, so it goes with its last property.
        let bare = d
            .attrs
            .iter()
            .all(|a| a.is_declaration(packet) || a.name(packet) == b"rdf:about");
        if !own.is_empty() && own.len() == d.children.len() && bare && d.end_tag.is_some() {
            spans.push(d.span());
        } else {
            spans.extend(own);
        }
    }
    spans.sort_by_key(|span| span.start);
    // Every span lies inside `rdf:RDF`, before its end tag.
    let removed: usize = spans.iter().map(|span| span.len()).sum();
    let at = rdf
        .rdf_end
        .checked_sub(removed)
        .ok_or("file info cannot be written: the xmp packet's structure is inconsistent")?;
    let mut out = xmp_rdf::without(packet, &spans);
    if edit.has_content() && at <= out.len() {
        let mut description = Vec::with_capacity(256);
        dc_description(&mut description, |properties| edit.properties(properties));
        out.splice(at..at, description);
    }
    Ok(out)
}
