//! What reads and rewrites a file's metadata packets, for `core/tests/blood_{metadata,xmp}.rs`: each through its own adapter under
//! plain types.

use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::export_metadata::Stamp;
use crate::file_info::DcEdit;
use crate::lens_db::LensIdentity;
use crate::metadata::{self, Metadata, Resolution};
use crate::metadata_tiff as tiff;
use crate::{metadata_xmp, metadata_xmp_split, tiff_view};

pub use super::probe_records::deflate_zlib;

/// What the RDF scanner found, as `drb_xmp_scan` lays it out.
pub fn xmp_scan(packet: &[u8]) -> Option<Vec<usize>> {
    let mut found = false;
    let scan = |context| blood::xmp_scan(packet, &mut found, context);
    let (_, lists) = Lists::taken(scan).unwrap();
    found.then_some(lists.counts)
}

pub fn xmp_normalized(blob: &[u8], dpi: Resolution) -> Vec<u8> {
    metadata_xmp::xmp_normalized(blob, dpi)
}

pub fn xmp_stamped(blob: &[u8], stamp: &Stamp) -> Option<Vec<u8>> {
    metadata_xmp::xmp_stamped(blob, stamp)
}

pub fn xmp_minimal(stamp: &Stamp) -> Vec<u8> {
    metadata_xmp::xmp_minimal(stamp)
}

/// An edit of creators, rights, description and keywords, each `None` when it is left.
pub type Edit<'a> = (
    Option<&'a [String]>,
    Option<&'a str>,
    Option<&'a str>,
    Option<&'a [String]>,
);

fn edit(edit: Edit<'_>) -> DcEdit<'_> {
    let (creator, rights, description, subject) = edit;
    DcEdit {
        creator,
        rights,
        description,
        subject,
    }
}

pub fn xmp_replaced(packet: &[u8], with: Edit<'_>) -> Result<Vec<u8>, String> {
    let edit = edit(with).laid();
    let mut out = Vec::new();
    refusable(|refusal| {
        let mut answer = 0;
        out = Lists::bytes(|context| {
            let (text, ends) = (&edit.text, &edit.ends);
            let (counts, replaced) = (&edit.counts, edit.replaced);
            answer = blood::xmp_replaced(packet, text, ends, counts, replaced, context, refusal);
            answer
        });
        answer
    })?;
    Ok(out)
}

pub fn xmp_minimal_holding(with: Edit<'_>) -> Vec<u8> {
    metadata_xmp::xmp_minimal_holding(&edit(with))
}

pub fn jpeg_xmp_segments(packet: &[u8]) -> Option<Vec<Vec<u8>>> {
    metadata_xmp_split::jpeg_xmp_segments(packet)
}

pub fn jpeg_segment(marker: u8, id: &[u8], payload: &[u8]) -> Option<Vec<u8>> {
    let mut found = false;
    let segment =
        Lists::bytes(|context| blood::jpeg_segment(marker, id, payload, &mut found, context));
    found.then_some(segment)
}

pub fn crc32(bytes: &[u8]) -> u32 {
    metadata::crc32(bytes)
}

/// What a file's walk found: its profile, its packets, its resolution, its Adobe transform and what is said of it.
#[derive(Debug, PartialEq)]
pub struct Scanned {
    pub icc: Option<Vec<u8>>,
    pub metadata: Metadata,
    pub resolution: Option<[u32; 2]>,
    pub adobe_transform: Option<u8>,
    pub warnings: Vec<String>,
}

pub fn scan_report(bytes: &[u8]) -> Scanned {
    let (scan, warnings) = metadata::scan_report(bytes);
    Scanned {
        icc: scan.icc,
        metadata: scan.metadata,
        resolution: scan.resolution.map(|r| [r.x.to_bits(), r.y.to_bits()]),
        adobe_transform: scan.adobe_transform,
        warnings,
    }
}

pub fn walks(bytes: &[u8]) -> bool {
    metadata::walks(bytes)
}

pub fn is_tiff(bytes: &[u8]) -> bool {
    tiff::is_tiff(bytes)
}

/// Whether a TIFF export writes an EXIF blob.
pub fn exports_exif(blob: &[u8]) -> bool {
    tiff::exports_exif(blob)
}

pub fn orientation(blob: &[u8]) -> Option<u8> {
    tiff::orientation(blob).map(|o| o.to_exif())
}

pub fn orientation_of_file(bytes: &[u8]) -> Option<u8> {
    tiff::orientation_of_file(bytes).map(|o| o.to_exif())
}

pub fn associated_alpha_of_file(bytes: &[u8]) -> bool {
    tiff::associated_alpha_of_file(bytes)
}

pub fn resolution_from_exif(blob: &[u8]) -> Option<Resolution> {
    tiff_view::resolution_from_exif(blob)
}

/// The lens identity's texts, its numbers' bits and its frame.
pub type Lens = ([Option<String>; 4], [Option<u64>; 4], [Option<u32>; 2]);

pub fn lens_identity_from_exif(blob: &[u8]) -> Lens {
    let LensIdentity {
        make,
        model,
        lens_make,
        lens_model,
        focal_length,
        f_number,
        subject_distance,
        focal_length_35mm,
        pixel_width,
        pixel_height,
    } = tiff_view::lens_identity_from_exif(blob);
    (
        [make, model, lens_make, lens_model],
        [focal_length, f_number, subject_distance, focal_length_35mm].map(|v| v.map(f64::to_bits)),
        [pixel_width, pixel_height],
    )
}
