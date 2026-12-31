//! The ONE bounds-checked TIFF stream reader, moved out of `metadata`.
//!
//! Two entry points, two scopes:
//!
//! * `classic` reads a **classic** TIFF stream (version 42, 4-byte
//!   offsets) — a classic file or an EXIF blob. EXIF blobs are always
//!   classic, so the resolution probe, the export-time normalizer
//!   (`metadata_write::exif_normalized`) and the export preflight
//!   (`metadata_tiff::export_exif`) only ever see this shape.
//! * `file` reads a **whole file**, classic or BigTIFF (version 43,
//!   8-byte offsets, 20-byte IFD entries with an 8-byte value field). Only
//!   the file scan (`metadata_tiff::scan`), the file orientation, the
//!   carrier header check ([`is_whole_file`]) and the float seam's planar probe use it.
//!
//! Every BigTIFF behaviour is gated on `Tiff.big`, so a classic stream
//! parses exactly as it did before BigTIFF was read. Every sum on a 64-bit count or
//! offset is checked:
//! a crafted value refuses the entry or the directory, never panics.
//!
//! All of it is Blood's (`blood/tiff_view.blood`), and so are the readers of what a directory holds. What the rest of the core asks
//! of a stream is here.

use crate::blood;
use crate::blood_host::Lists;
use crate::lens_db::LensIdentity;
use crate::metadata::Resolution;

/// One IFD entry, located rather than decoded: 2-byte tag, 2-byte type, a
/// count (4 bytes classic, 8 BigTIFF), then a value field (4 bytes classic,
/// 8 BigTIFF) that holds the value inline when `count * type size` fits and
/// an offset otherwise.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Entry {
    pub count: u64,
    /// Offset OF the 4- or 8-byte value field, from the start of the TIFF
    /// stream.
    pub field: usize,
    pub tag: u16,
    pub kind: u16,
    unused: u32,
}

/// Whether a TIFF file's header is well formed, classic or BigTIFF: `II` or `MM`, the version in that order, and an offset of
/// IFD0 that is past the header and inside the file.
pub(crate) fn is_whole_file(bytes: &[u8]) -> bool {
    let (mut form, mut ifd0, mut found) = (0, 0, false);
    blood::tiff_header(bytes, 1, &mut form, &mut ifd0, &mut found);
    found
}

/// The ppi an EXIF block states, when the container itself said nothing.
/// Classic only: an EXIF blob is never BigTIFF.
pub(crate) fn resolution_from_exif(blob: &[u8]) -> Option<Resolution> {
    let (mut ppi, mut found) = ([0.0; 2], false);
    blood::tiff_exif_resolution(blob, &mut ppi, &mut found);
    found.then_some(Resolution {
        x: ppi[0],
        y: ppi[1],
    })
}

/// The camera and lens an EXIF block names, for Lensfun matching
/// (v1-lensfun; `lens_db`). An
/// unreadable block or field is unknown, never an error; a zero is "not
/// recorded".
pub(crate) fn lens_identity_from_exif(blob: &[u8]) -> LensIdentity {
    let mut numbers = [0.0; 6];
    let read = |context| blood::tiff_lens_identity(blob, &mut numbers, context);
    // Taking a list refuses nothing.
    let texts = Lists::taken(read).unwrap_or_default().1.texts();
    let text = |i: usize| texts.get(i).filter(|text| !text.is_empty()).cloned();
    let number = |i: usize| Some(numbers[i]).filter(|&v| v > 0.0);
    LensIdentity {
        make: text(0),
        model: text(1),
        lens_make: text(2),
        lens_model: text(3),
        focal_length: number(0),
        f_number: number(1),
        subject_distance: number(2),
        focal_length_35mm: number(3),
        pixel_width: number(4).map(|v| v as u32),
        pixel_height: number(5).map(|v| v as u32),
    }
}
