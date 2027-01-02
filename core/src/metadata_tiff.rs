//! TIFF capture metadata (classic or BigTIFF), separated from image layout.
//! A TIFF's EXIF pointers address the entire image file, so copying its IFD
//! bytes as an EXIF packet would retain stale strip offsets and broken
//! pointers. We relocate a bounded graph of standard IFD0/EXIF/GPS/Interop
//! values into a classic EXIF packet; a BigTIFF file is read through
//! `file` of `blood/tiff_view.blood`, while EXIF blobs (and so export) stay classic.
//! A MakerNote (37500, as BYTE or UNDEFINED) relocates as ONE OPAQUE VALUE,
//! byte for byte: its maker's own structure is never read, so a note
//! that addresses itself from its own start survives a TIFF open and a TIFF
//! export, and one that holds absolute file offsets is as stale as it is
//! after any other program moves it. Other private EXIF tags can hide
//! undocumented offsets and have no such convention: import omits them with
//! a report; TIFF export refuses the entire EXIF packet if relocation would
//! lose one. JPEG/PNG retain their existing verbatim-packet policy. No pixel
//! storage or precision is involved here.
//!
//! bounded TIFF (classic or BigTIFF) capture-IFD relocation (standard IFD0/EXIF/GPS/Interop, and a
//! MakerNote as one opaque value), ICC/PPI/XMP/IPTC extraction and typed TIFF encoding. Other
//! private capture fields are disclosed on import and refuse the entire EXIF packet on export.
//!
//! The walk, what relocates, the packets a file holds, the relocated packet and the sentences are Blood's
//! (`blood/metadata_tiff.blood`).

use std::io::Cursor;
use std::sync::Arc;

use crate::blood;
use crate::blood_host::Lists;
use crate::codecs::tiff_written;
use crate::metadata::{Record, Scan};

/// Classic (`*`, 42) or BigTIFF (`+`, 43) in either byte order. Applied to
/// whole files only: an EXIF blob is always classic.
pub(crate) fn is_tiff(bytes: &[u8]) -> bool {
    bytes.starts_with(b"II\x2a\0")
        || bytes.starts_with(b"MM\0\x2a")
        || bytes.starts_with(b"II\x2b\0")
        || bytes.starts_with(b"MM\0\x2b")
}

/// Strict relocation preflight shared by TIFF export and preservation query: whether an export writes `blob`.
pub(crate) fn exports_exif(blob: &[u8]) -> bool {
    let mut found = false;
    blood::tiff_relocates(blob, &mut found);
    found
}

/// TIFF scan and diagnostics use one walk. ICC is extracted independently
/// because image 0.25's TIFF adapter does not surface its own written tag.
pub(crate) fn scan(bytes: &[u8]) -> (Scan, Vec<String>) {
    let (mut record, mut laid) = (Record::default(), false);
    let mut packet = Cursor::new(Vec::new());
    let walked = tiff_written(&mut packet, false, |tiff| {
        Lists::taken_by(|[run, warnings]| {
            let out = std::slice::from_mut(&mut record);
            blood::tiff_scan(bytes, out, &mut laid, tiff, run, warnings)
        })
    });
    // Taking a list refuses nothing.
    let (_, [run, said]) = walked.unwrap_or_default();
    let mut scan = record.scan(bytes, run.bytes, Vec::new(), Vec::new());
    scan.metadata.exif = laid.then(|| Arc::from(packet.into_inner()));
    let mut warnings = said.texts();
    // A document keeps this list and counts its room, so it has none to spare.
    warnings.shrink_to_fit();
    (scan, warnings)
}

/// The scan's sentence for a TIFF whose first image links to another, which the import report drops for a file the
/// page rule reads (`tiff_pages`), whose own sentences replace it.
pub(crate) fn first_image_only() -> String {
    Lists::text(blood::tiff_first_image_only)
}

/// Orientation is a scalar TIFF tag; this supplements the image adapter's
/// optional orientation implementation without interpreting EXIF twice.
/// For an EXIF blob, which is always classic.
pub(crate) fn orientation(blob: &[u8]) -> Option<crate::pixels::Orientation> {
    orientation_in(blob, false)
}

/// [`orientation`] for a whole TIFF file, classic or BigTIFF.
pub(crate) fn orientation_of_file(bytes: &[u8]) -> Option<crate::pixels::Orientation> {
    orientation_in(bytes, true)
}

fn orientation_in(bytes: &[u8], whole: bool) -> Option<crate::pixels::Orientation> {
    let (mut code, mut found) = (0, false);
    blood::tiff_orientation(bytes, whole.into(), &mut code, &mut found);
    found.then(|| crate::pixels::Orientation::from_exif(code))?
}

/// True when a whole TIFF file's IFD0 declares its first extra sample an
/// associated alpha (ExtraSamples, a SHORT array, led by 1): its colour
/// samples are stored multiplied by that alpha. Header bytes only, classic
/// or BigTIFF; `false` for anything it cannot read.
pub(crate) fn associated_alpha_of_file(bytes: &[u8]) -> bool {
    let mut out = false;
    blood::tiff_associated_alpha(bytes, &mut out);
    out
}
