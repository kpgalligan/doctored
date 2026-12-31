//! The WRITE half of JPEG ExtendedXMP: an XMP packet too large for one APP1
//! split into a standard packet that fits, pointing at an extended packet
//! carried in `http://ns.adobe.com/xmp/extension/` chunks — the form
//! Photoshop and Lightroom write, and the form `blood/metadata_xmp_extended.blood`
//! reads back. Before this, an oversize packet was dropped whole.
//!
//! # What moves
//!
//! XMP Part 3 leaves the choice to the writer and recommends keeping the
//! small, commonly read properties in the standard packet, where every
//! reader that ignores ExtendedXMP still finds them. So whole PROPERTIES
//! move, never bytes: a Description's property attributes (everything but
//! namespace declarations, `rdf:*` and `xml:lang`) and its child elements,
//! `photoshop:History` first (Adobe's own first choice — a long, rarely
//! read edit log), then the largest first, ties in document order, one at a
//! time until the standard packet fits [`STANDARD_LIMIT`]. A small `dc:`
//! title or creator therefore stays where a plain reader looks. A
//! Description other than the first that loses every property is removed
//! from the standard packet whole, so export→reopen→export is stable.
//!
//! The extension is a complete packet of its own: one
//! `rdf:Description` per source Description that lost a property, carrying
//! its `rdf:about` and every namespace declaration and `xml:lang` in scope
//! where the property sat (each name once, the Description's own winning
//! over an inherited one, exactly as `xmp_rdf.Scope` resolves them), so
//! every moved property means in the extension what it meant at home.
//!
//! # The note and the GUID
//!
//! The standard packet's first Description gets
//! `xmpNote:HasExtendedXMP="<GUID>"`, the GUID being the uppercase MD5 of
//! the extended packet (`md5`); every note the packet already carried is
//! dropped first, so an export never states two. A prefix already bound to
//! the note namespace in scope is reused; otherwise `xmlns:xmpNote` is
//! declared, unless `xmpNote` is already bound in scope (on that
//! Description, `rdf:RDF` or `x:xmpmeta`) to something else, which refuses
//! the split.
//!
//! # When it refuses
//!
//! `None` — and the caller then drops the XMP and reports it dropped, as
//! before — when the packet does not scan (`blood/xmp_rdf.blood`), when moving every
//! property still leaves the standard packet too large, when the extension
//! would not fit a u32 length, or when the two together pass the DRDC blob
//! cap: the writer enforces the reader's cap, so every file it writes merges
//! back on open.
//!
//! `metadata_xmp_split` splits an oversize packet on JPEG export into a ≤ 65 504-byte standard
//! packet with `xmpNote:HasExtendedXMP` plus chunks (`EncodeSidecar.jpeg_xmp`, built once in
//! `doc_color`).
//!
//! All of it is Blood's (`blood/metadata_xmp_split.blood`).

use std::cell::RefCell;

use crate::blood;
use crate::blood_host::{Hosted, Lists, TakeLists};

/// Complete JPEG APP1 segments (FF E1 + length + identifier + payload) for
/// `packet`: the standard segment first, then the extension chunks by
/// ascending offset. One segment when
/// the packet fits; `None` when it can be neither written whole nor split
/// (see the module doc).
pub(crate) fn jpeg_xmp_segments(packet: &[u8]) -> Option<Vec<Vec<u8>>> {
    let segments = RefCell::new(Vec::new());
    let take = |given: Lists| segments.borrow_mut().push(given.bytes);
    let host = Hosted::<TakeLists>::new(&take);
    let mut found = false;
    let answer = blood::jpeg_xmp_segments(packet, &mut found, host.context());
    // Taking a list refuses nothing.
    host.settle(answer).ok()?;
    found.then(|| segments.into_inner())
}
