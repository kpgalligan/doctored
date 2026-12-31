//! File Info's two legacy carriers: the IIM datasets inside the 8BIM
//! image-resource run and three ASCII tags of the EXIF packet's IFD0. XMP is
//! the authority (`file_info`); this module reads these as fallbacks and
//! keeps them from contradicting it. Free functions over packet bytes.
//!
//! # IIM: read, then dropped
//!
//! Resource 0x0404 of the run holds IIM datasets (`1C`, record, dataset, a
//! two-byte length, the value). Record 2 carries the four fields: 2:80
//! By-line, 2:116 Copyright Notice, 2:120 Caption/Abstract and 2:25
//! Keywords. A File Info edit DROPS those four datasets and resource 0x0425
//! (the digest of the IIM block, which is how a reader decides the IIM copy
//! is current) instead of rewriting them: IIM text has no declared encoding
//! most readers honour and a 2000-byte caption limit, so a rewritten copy
//! could only say less than the XMP beside it. A run that does not walk
//! cleanly is left exactly as it is.
//!
//! # EXIF: appended, never moved
//!
//! IFD0's ImageDescription (270), Artist (315, creators joined with "; ")
//! and Copyright (33432) are set as ASCII, or removed when the field is
//! empty. An EXIF block is full of offsets measured from its own header
//! (`metadata_write`'s module doc), and adding an entry to IFD0 in place
//! would shift every datum after it. So nothing moves: the new strings and a
//! REWRITTEN IFD0 (its other entries copied as they stand, its next-IFD link
//! copied) are appended at the end of the packet and the header's IFD0
//! offset is repointed. The old IFD0 becomes unreferenced bytes.
//!
//! Three rules keep that from costing anything on a repeat edit or an
//! export:
//!
//! * a packet whose three tags already hold the wanted values is returned
//!   untouched;
//! * **tail reuse** — when IFD0's link field ends the packet and the bytes
//!   just before IFD0 are exactly the out-of-line values of those three tags
//!   (which is the tail this module writes), the packet is cut there before
//!   the new tail is written, so a second edit replaces the first instead of
//!   stacking on it. The cut is taken only when no other datum reachable from
//!   IFD0 (its own values, the Exif, GPS and Interop IFDs, IFD1 and its
//!   thumbnail) reaches into the part that goes;
//! * **the JPEG bound** — a JPEG APP1 holds `JPEG_MAX_PAYLOAD` bytes and the
//!   export drops an EXIF packet that does not fit
//!   (`doc_color::image_sidecar_with_policy`). When the appended result would
//!   pass that bound and the stored packet does not, no string is written:
//!   the three tags are removed from the stored IFD0 IN PLACE (the kept
//!   entries closed up, the count lowered, the link rewritten after the last
//!   kept entry, the length unchanged) and XMP alone carries the fields. An
//!   edit therefore never makes a JPEG export drop an EXIF packet it carried
//!   before.
//!
//! A packet that does not parse is left as it is.
//!
//! Both walks and both rewrites are Blood's (`blood/file_info_legacy.blood`); the text of a value and the wanted strings are
//! made here.

use crate::blood;
use crate::blood_host::Lists;
use crate::file_info::{FileInfo, Found};

/// Record 2's four datasets.
const IIM_KEYWORDS: usize = 25;
const IIM_BYLINE: usize = 80;
const IIM_COPYRIGHT: usize = 116;
const IIM_CAPTION: usize = 120;

/// What separates creators in the one Artist string.
const ARTIST_SEPARATOR: &str = "; ";

/// Legacy text as a string: UTF-8 when the bytes are valid UTF-8, else
/// Latin-1 (every byte its own code point), with trailing NULs trimmed.
/// Neither carrier reliably declares an encoding, and those two cover what
/// writers put there.
fn text(bytes: &[u8]) -> String {
    let end = bytes.iter().rposition(|&b| b != 0).map_or(0, |at| at + 1);
    let bytes = &bytes[..end];
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

/// The four fields as the run's IIM datasets state them. A malformed run or
/// block states nothing.
pub(crate) fn iim_fields(run: &[u8]) -> Found {
    let mut found = Found::default();
    let Ok((_, lists)) = Lists::taken(|context| blood::info_iim_fields(run, context)) else {
        return found;
    };
    for &[number, start, end] in lists.counts.as_chunks::<3>().0 {
        let value = text(&run[start..end]);
        match number {
            // Repeatable datasets: one per creator, one per keyword.
            IIM_BYLINE => found.creator.get_or_insert_with(Vec::new).push(value),
            IIM_KEYWORDS => found.keywords.get_or_insert_with(Vec::new).push(value),
            IIM_COPYRIGHT if found.copyright.is_none() => found.copyright = Some(value),
            IIM_CAPTION if found.description.is_none() => found.description = Some(value),
            _ => {}
        }
    }
    found
}

/// The run without its four File Info datasets and without the IIM digest
/// resource; an IIM resource left with no dataset goes too. `None` when the
/// run or its IIM block is malformed, which leaves the run as it is. A run
/// holding none of them comes back byte for byte.
pub(crate) fn iim_dropped(run: &[u8]) -> Option<Vec<u8>> {
    let (mut out, mut length, mut found) = (vec![0; run.len()], 0, false);
    blood::info_iim_dropped(run, &mut out, &mut length, &mut found);
    out.truncate(length);
    found.then_some(out)
}

/// The three fields IFD0 states. A packet that does not parse states
/// nothing; keywords have no EXIF tag.
pub(crate) fn exif_fields(blob: &[u8]) -> Found {
    let (mut spans, mut held) = ([[0; 2]; 3], [false; 3]);
    blood::info_exif_fields(blob, &mut spans, &mut held);
    let ascii = |i: usize| held[i].then(|| text(&blob[spans[i][0]..spans[i][1]]));
    let names = |artist: String| {
        artist
            .split(';')
            .map(|name| name.trim().to_string())
            .collect()
    };
    Found {
        description: ascii(0),
        creator: ascii(1).map(names),
        copyright: ascii(2),
        keywords: None,
    }
}

/// The EXIF packet with IFD0's three text tags brought to `info` (see the
/// module doc), or `None` when the packet is to be left as it is: it does
/// not parse, it already says exactly this, or the JPEG bound rules out the
/// strings and there is no tag to remove.
pub(crate) fn exif_written(blob: &[u8], info: &FileInfo) -> Option<Vec<u8>> {
    let mut wanted = Vec::new();
    let mut ends = [0; 3];
    let artist = info.creator.join(ARTIST_SEPARATOR);
    for (end, value) in ends
        .iter_mut()
        .zip([&info.description, &artist, &info.copyright])
    {
        wanted.extend_from_slice(value.as_bytes());
        *end = wanted.len();
    }
    let mut found = false;
    let write = |context| blood::info_exif_written(blob, &wanted, &ends, &mut found, context);
    let (_, lists) = Lists::taken(write).ok()?;
    found.then_some(lists.bytes)
}
