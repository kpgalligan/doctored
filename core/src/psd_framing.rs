//! The field widths and row framing the three layered containers share, with
//! the ONE PackBits decoder. A leaf: it imports nothing from the crate but `blood`.
//!
//! A layered picture travels in one of three containers
//! ([`LayeredContainer`]): the classic PSD (version 1), the large-document PSB
//! (version 2) and a TIFF whose tag 37724 holds Photoshop's layer block. They
//! hold the SAME records; only the widths differ, and Adobe's specification
//! (https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/) states each:
//!
//! | field | PSD, TIFF block | PSB |
//! |---|---|---|
//! | layer-and-mask section length, layer-info length | u32 | u64 |
//! | a record's channel data length | u32 | u64 |
//! | an RLE plane's per-row byte count | u16 | u32 |
//! | a tagged block's length | u32 | u32, but u64 for [`long_length`]'s keys |
//! | side limit | 30 000 | 300 000 |
//!
//! [`rle_rows`] is the one walk of an RLE plane's row table at either width:
//! every reader (the stored composite, layer channels, masks, at both depths)
//! takes its rows from it, so a row can never be framed two ways. It returns
//! borrowed rows and decodes nothing; [`validate_packbits`] stays the MASTER
//! copy of the control-byte interpretation and [`unpack_packbits`] is its
//! decode twin, the only PackBits decoder in the crate. All of that and the widths above are Blood's
//! (`blood/psd_framing.blood`).

use crate::blood;
use crate::blood_host::refusable;

/// Which file a layered export writes, or a layered import read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayeredContainer {
    Psd = 0,
    Psb = 1,
    Tiff = 2,
}

/// The refusal for a container code outside the three.
pub(crate) const UNKNOWN_CONTAINER: &str =
    "unknown layered container; use 0 (PSD), 1 (PSB) or 2 (TIFF)";

impl LayeredContainer {
    pub fn from_c(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::Psd),
            1 => Some(Self::Psb),
            2 => Some(Self::Tiff),
            _ => None,
        }
    }

    /// The name reports and sentences use.
    pub fn name(self) -> &'static str {
        match self {
            Self::Psd => "PSD",
            Self::Psb => "PSB",
            Self::Tiff => "TIFF",
        }
    }

    /// True for the one container with 64-bit section and channel lengths and
    /// 32-bit RLE row counts. A TIFF's layer block is framed like a classic
    /// PSD's.
    pub fn large(self) -> bool {
        let mut out = false;
        blood::container_large(self as u32, &mut out);
        out
    }

    /// The format's own per-side pixel limit. Adobe gives 30 000 for PSD and
    /// 300 000 for PSB; a layered TIFF is held to the classic limit because
    /// its block uses the classic 16-bit row counts.
    pub fn max_side(self) -> u32 {
        let mut out = 0;
        blood::container_max_side(self as u32, &mut out);
        out
    }

    /// The largest file the container can frame: a classic PSD's unsigned
    /// 32-bit sections, which Photoshop refuses at or above 2 GiB; a classic
    /// TIFF's 32-bit offsets; PSB has no limit this crate can reach.
    pub fn max_file_bytes(self) -> u64 {
        let mut out = 0;
        blood::container_max_file_bytes(self as u32, &mut out);
        out
    }
}

/// Adobe's channel-count cap: a PSD or PSB header declares 1 to 56 channels,
/// the picture's own planes (and merged alpha) plus every saved channel. The
/// reader refuses a header past it and the writer never declares more
/// (`psd_export_preflight::spots_capacity`). The reader's copy is `psd_framing.blood`'s.
pub(crate) const MAX_PSD_CHANNELS: usize = 56;

/// Whether a tagged block keyed `key` has a length of 8 bytes in a PSB (Adobe's
/// "Additional Layer Information" note), every other key keeping 4.
pub(crate) fn long_length(key: &[u8]) -> bool {
    let mut out = false;
    blood::long_length(key, &mut out);
    out
}

/// The rows of one RLE plane, borrowed and undecoded. `plane` is the bytes
/// AFTER the compression word: `rows` byte counts (u16, or u32 when `large`)
/// and then the rows themselves, which must end exactly where the plane does.
/// A truncated table or row, or bytes after the last row, is `Err`.
pub(crate) fn rle_rows(plane: &[u8], rows: usize, large: bool) -> Result<Vec<&[u8]>, String> {
    let mut offset = 0;
    refusable(|refusal| blood::rle_table(plane.len(), rows, large, &mut offset, refusal))?;
    let (table, mut start) = (&plane[..offset], offset);
    let mut out = Vec::with_capacity(rows);
    // A batch of rows at a time, so the walk holds little beside the list it answers.
    let mut ends = [0; 1024];
    for counts in table.chunks(ends.len() * if large { 4 } else { 2 }) {
        let ends = &mut ends[..counts.len() / if large { 4 } else { 2 }];
        refusable(|refusal| {
            blood::rle_ends(counts, large, plane.len(), &mut offset, ends, refusal)
        })?;
        for &mut end in ends {
            out.push(&plane[start..end]);
            start = end;
        }
    }
    if offset != plane.len() {
        return Err("PSD plane has trailing RLE data".into());
    }
    Ok(out)
}

/// The decode twin of [`validate_packbits`], which stays the MASTER copy of
/// the control-byte interpretation: identical run/literal/no-op handling, with
/// an output buffer. It is the ONE in-crate PackBits decoder, used by every
/// plane at both depths. `row_bytes` is the decoded row length in BYTES.
/// `pub` only so `psd_container` can keep re-exporting it for the black-box
/// tests that decode a written plane with it.
pub fn unpack_packbits(bytes: &[u8], row_bytes: usize) -> Result<Vec<u8>, String> {
    let mut out = vec![0; row_bytes];
    refusable(|refusal| blood::packbits_unpack(bytes, &mut out, refusal))?;
    Ok(out)
}

/// Validate one PackBits row's decoded length. This is framing, not a second
/// decompressor: no output buffer is produced and no samples are interpreted.
pub(crate) fn validate_packbits(bytes: &[u8], width: usize) -> Result<(), String> {
    refusable(|refusal| blood::packbits_validate(bytes, width, refusal)).map(drop)
}
