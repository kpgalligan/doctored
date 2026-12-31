//! The one-way normalization the XMP packet gets on the way out: the
//! `tiff:Orientation` and `tiff:XResolution` / `tiff:YResolution` /
//! `tiff:ResolutionUnit` properties rewritten to what THIS document says,
//! exactly as `metadata_write::exif_normalized` rewrites the EXIF copies of
//! the same four numbers. Capture stays byte-exact; only the export is
//! rewritten, so the stored packet and the DRDC round trip are untouched.
//!
//! # Why the second copy has to be reset too
//!
//! `dr_image::open_bytes` bakes the camera's rotation into the pixels, so a
//! preserved `Orientation: 6` double-rotates the picture in every viewer.
//! That is why the EXIF copy is reset — and a file written by Lightroom or
//! Photoshop carries the SAME property a second time, in its XMP packet, as
//! `tiff:Orientation`. The XMP Specification Part 3 ("Reconciliation") makes
//! the XMP value authoritative for a property present in both places when
//! the file was last written by an XMP-aware application, and Bridge and
//! Adobe Camera Raw follow it, so resetting only the EXIF copy left the picture
//! rotated 90 degrees and at the source file's ppi in exactly the toolchain
//! Doctored's files have to interoperate with.
//!
//! # Why a text edit is safe here and an IFD edit is not
//!
//! An XMP packet is UTF-8 XML with **no internal offsets**: nothing in it
//! points at a byte position, so a value may be replaced by a longer or
//! shorter one and everything around it still means what it meant. An EXIF
//! IFD is the opposite — every out-of-line datum is addressed from the
//! block's own header — which is why `metadata_write` never moves a byte and
//! this module may. The packet is edited as BYTES rather than as a `String`:
//! every pattern matched here is ASCII, which cannot occur inside a UTF-8
//! multi-byte sequence, so a packet with invalid UTF-8 in a description
//! field is still edited correctly instead of being dropped.
//!
//! # What it does not do
//!
//! * A property that is ABSENT is never inserted. The packet is a
//!   description of the file, not a place to publish new claims, and the
//!   EXIF block and the container density already state the same numbers.
//! * Only the conventional `tiff:` prefix is recognized. Every writer that
//!   emits these properties (Adobe's included) binds the TIFF namespace to
//!   it; a packet that binds it to some other prefix keeps its stale values,
//!   which is the situation the whole file was in before this module
//!   existed.
//! * `tiff:ImageWidth` / `tiff:ImageLength` and `exif:PixelXDimension` /
//!   `exif:PixelYDimension` are left alone, like their EXIF counterparts:
//!   they are advisory, and no reader rotates or rescales a picture because
//!   of them.
//! * It does not carry Google's pixel-bound properties into a flat export.
//!   A Pixel camera's `GImage:` (the uncropped original, base64) and
//!   `GDepth:` (the depth map) properties describe the picture the CAMERA
//!   took, not the edited one, and run to megabytes; every property
//!   resolving to `http://ns.google.com/photos/1.0/image/` or
//!   `…/1.0/depthmap/` is removed, as is a stale `xmpNote:HasExtendedXMP`
//!   (the only note an export carries is the one `metadata_xmp_split`
//!   writes). This happens on the way OUT only: the stored packet, and so
//!   the `.rz` master, keeps them. A packet holding none of them, or one
//!   the RDF scanner cannot describe, is normalized exactly as before.
//!
//! the XMP packet's own copies of the orientation and resolution, rewritten as text (an XMP packet
//! has no internal offsets, which is why it may be resized and an IFD may not). `xmp_normalized`
//! drops Google's `GImage:`/`GDepth:` properties and any stale note from every flat export while
//! the stored packet keeps them.
//!
//! All of it is Blood's (`blood/metadata_xmp.blood`), with the RDF scanner (`blood/xmp_rdf.blood`) and the ExtendedXMP note
//! (`blood/metadata_xmp_extended.blood`) it reads a packet through.

use crate::blood;
use crate::blood_host::Lists;
use crate::export_metadata::Stamp;
use crate::file_info::DcEdit;
use crate::metadata::Resolution;

/// The XMP packet as it should be written: the document's orientation,
/// resolution and resolution unit, in both spellings XMP uses for a simple
/// property — an `rdf:Description` attribute and a child element.
///
/// Always returns a packet: a property this module does not recognize is
/// left exactly as it was, so the worst case is the packet the source file
/// carried.
pub(crate) fn xmp_normalized(blob: &[u8], dpi: Resolution) -> Vec<u8> {
    Lists::bytes(|context| blood::xmp_normalized(blob, dpi.x, dpi.y, context))
}

/// `blob` with the policy's credit inserted as `dc:creator` (an `rdf:Seq`)
/// and `dc:rights` (an `rdf:Alt` with the conventional `x-default` entry),
/// as the first children of the first `rdf:Description` element, or in place of the same credit where the packet states it.
///
/// `None` when the packet has no `rdf:Description` OPENING tag — a
/// self-closing `<rdf:Description …/>` counts as none, because it has no
/// content model to put a property into and rewriting it into a container
/// would be authoring a packet rather than stamping one. The caller then
/// writes the normalized packet unchanged and reports `stamped: false`.
pub(crate) fn xmp_stamped(blob: &[u8], stamp: &Stamp) -> Option<Vec<u8>> {
    let edit = stamp_edit(stamp).laid();
    let mut found = false;
    let packet = Lists::bytes(|context| {
        let (text, ends) = (&edit.text, &edit.ends);
        blood::xmp_stamped(
            blob,
            text,
            ends,
            &edit.counts,
            edit.replaced,
            &mut found,
            context,
        )
    });
    found.then_some(packet)
}

/// A complete `x:xmpmeta` packet holding nothing but the stamp — what an
/// export writes when the document carries no XMP of its own. It states
/// nothing about the picture, so it cannot contradict the EXIF block or the
/// container density the same save writes.
pub(crate) fn xmp_minimal(stamp: &Stamp) -> Vec<u8> {
    xmp_minimal_holding(&stamp_edit(stamp))
}

/// The minimal packet around `edit`'s properties: the ONE packet
/// this crate authors from nothing, shared by the stamp ([`xmp_minimal`])
/// and by File Info (`file_info::write`).
pub(crate) fn xmp_minimal_holding(edit: &DcEdit<'_>) -> Vec<u8> {
    let edit = edit.laid();
    Lists::bytes(|context| {
        blood::xmp_minimal(&edit.text, &edit.ends, &edit.counts, edit.replaced, context)
    })
}

/// The stamp as the Dublin Core edit it is: `dc:creator` with the one
/// author, `dc:rights` with the copyright, the other two properties left
/// alone.
fn stamp_edit(stamp: &Stamp) -> DcEdit<'_> {
    DcEdit {
        creator: stamp.author.as_ref().map(std::slice::from_ref),
        rights: stamp.copyright.as_deref(),
        description: None,
        subject: None,
    }
}
