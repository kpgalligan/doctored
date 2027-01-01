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
//! The walk, what relocates, the packets a file holds and the sentences are Blood's (`blood/metadata_tiff.blood`). The `tiff`
//! crate's encoder lays the packet out, so its calls are here, with the relocated tree they write.

use std::io::{Cursor, Seek, Write};
use std::sync::Arc;

use tiff::encoder::{DirectoryEncoder, TiffEncoder, TiffKindStandard};
use tiff::tags::{Tag, Type};
use tiff::Directory;

use crate::blood;
use crate::blood_host::Lists;
use crate::drdc::MAX_DRDC_BLOB_LEN;
use crate::metadata::{Record, Scan};

const CAP: usize = MAX_DRDC_BLOB_LEN as usize;

/// Classic (`*`, 42) or BigTIFF (`+`, 43) in either byte order. Applied to
/// whole files only: an EXIF blob is always classic.
pub(crate) fn is_tiff(bytes: &[u8]) -> bool {
    bytes.starts_with(b"II\x2a\0")
        || bytes.starts_with(b"MM\0\x2a")
        || bytes.starts_with(b"II\x2b\0")
        || bytes.starts_with(b"MM\0\x2b")
}

/// A directory whose fields relocate: each one's tag, type and payload in native order, and its child directories.
#[derive(Default)]
pub(crate) struct Node {
    pub values: Vec<(u16, u16, Vec<u8>)>,
    pub children: Vec<(u16, Node)>,
}

impl Node {
    /// The directory whose steps are next in the walk's tree (`Walk` in `blood/metadata_tiff.blood`), to its end.
    fn read<'a>(stream: &[u8], tree: &mut impl Iterator<Item = &'a [usize; 5]>) -> Node {
        let mut node = Node::default();
        while let Some(&[what, tag, kind, start, size]) = tree.next() {
            match what {
                0 => {
                    let mut value = vec![0; size];
                    let payload = &stream[start..start + size];
                    blood::tiff_datum(stream, kind as u16, payload, &mut value);
                    node.values.push((tag as u16, kind as u16, value));
                }
                1 => node.children.push((tag as u16, Node::read(stream, tree))),
                _ => break,
            }
        }
        node
    }

    fn of(stream: &[u8], tree: &Lists) -> Node {
        Node::read(stream, &mut tree.counts.as_chunks().0.iter())
    }
}

/// Strict relocation preflight shared by TIFF export and preservation query.
pub(crate) fn export_exif(blob: &[u8]) -> Option<Node> {
    let mut found = false;
    let walk = |tree| blood::tiff_export_exif(blob, &mut found, tree);
    let (_, tree) = Lists::taken(walk).ok()?;
    found.then(|| Node::of(blob, &tree))
}

pub(crate) fn write_values<W: Write + Seek>(
    writer: &mut DirectoryEncoder<'_, W, TiffKindStandard>,
    node: &Node,
    children: &[(u16, u32)],
) -> tiff::TiffResult<()> {
    let mut directory = Directory::empty();
    for (tag, kind, bytes) in &node.values {
        // Parsing accepted only types 1..12, all defined by the TIFF crate.
        let ty = Type::from_u16(*kind).ok_or_else(|| {
            tiff::TiffError::IoError(std::io::Error::other("unsupported capture field type"))
        })?;
        let entry = writer.write_entry_bytes(ty, bytes)?;
        directory.extend([(Tag::from_u16_exhaustive(*tag), entry)]);
    }
    writer.extend_from(&directory);
    for (tag, offset) in children {
        writer.write_tag(Tag::from_u16_exhaustive(*tag), *offset)?;
    }
    Ok(())
}

pub(crate) fn write_children<W: Write + Seek>(
    encoder: &mut TiffEncoder<W>,
    node: &Node,
) -> tiff::TiffResult<Vec<(u16, u32)>> {
    let mut children = Vec::new();
    for (tag, child) in &node.children {
        let descendants = write_children(encoder, child)?;
        let mut directory = encoder.extra_directory()?;
        write_values(&mut directory, child, &descendants)?;
        children.push((*tag, directory.finish_with_offsets()?.offset));
    }
    Ok(children)
}

fn packet(node: &Node) -> Option<Vec<u8>> {
    let mut buffer = Cursor::new(Vec::new());
    {
        let mut encoder = TiffEncoder::new(&mut buffer).ok()?;
        let children = write_children(&mut encoder, node).ok()?;
        let mut root = encoder.image_directory().ok()?;
        write_values(&mut root, node, &children).ok()?;
        root.finish().ok()?;
    }
    let bytes = buffer.into_inner();
    (bytes.len() <= CAP).then_some(bytes)
}

/// TIFF scan and diagnostics use one walk. ICC is extracted independently
/// because image 0.25's TIFF adapter does not surface its own written tag.
pub(crate) fn scan(bytes: &[u8]) -> (Scan, Vec<String>) {
    let (mut record, mut state) = (Record::default(), 0);
    let walked = Lists::taken_by(|[run, tree, warnings]| {
        let out = std::slice::from_mut(&mut record);
        blood::tiff_scan(bytes, out, &mut state, run, tree, warnings)
    });
    // Taking a list refuses nothing.
    let (_, [run, tree, said]) = walked.unwrap_or_default();
    let mut scan = record.scan(bytes, run.bytes, Vec::new(), Vec::new());
    let mut warnings = said.texts();
    if state & NOTHING_TO_SCAN != 0 {
        return (scan, warnings);
    }
    if state & CAPTURED != 0 {
        scan.metadata.exif = packet(&Node::of(bytes, &tree)).map(Arc::from);
        if scan.metadata.exif.is_some() {
            state |= ENCODED;
        }
    }
    let closing = Lists::taken(|context| blood::tiff_scan_closing(state, context));
    warnings.extend(closing.unwrap_or_default().1.texts());
    // A document keeps this list and counts its room, so it has none to spare.
    warnings.shrink_to_fit();
    (scan, warnings)
}

/// The bits of a scan's state this side reads or sets.
const CAPTURED: u32 = 1;
const NOTHING_TO_SCAN: u32 = 8;
const ENCODED: u32 = 16;

/// The scan's sentence for a TIFF whose first image links to another, which the import report drops for a file the
/// page rule reads (`tiff_pages`), whose own sentences replace it.
pub(crate) fn first_image_only() -> String {
    Lists::text(blood::tiff_first_image_only)
}

/// Orientation is a scalar TIFF tag; this supplements the image adapter's
/// optional orientation implementation without interpreting EXIF twice.
/// For an EXIF blob, which is always classic.
pub(crate) fn orientation(blob: &[u8]) -> Option<image::metadata::Orientation> {
    orientation_in(blob, false)
}

/// [`orientation`] for a whole TIFF file, classic or BigTIFF.
pub(crate) fn orientation_of_file(bytes: &[u8]) -> Option<image::metadata::Orientation> {
    orientation_in(bytes, true)
}

fn orientation_in(bytes: &[u8], whole: bool) -> Option<image::metadata::Orientation> {
    let (mut code, mut found) = (0, false);
    blood::tiff_orientation(bytes, whole.into(), &mut code, &mut found);
    found.then(|| image::metadata::Orientation::from_exif(code))?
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
