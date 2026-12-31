//! Photoshop's layer block inside a TIFF: the locator a layered open reads it
//! through, and the big-endian writer a layered TIFF export uses.
//!
//! Photoshop saves a TIFF "with layers" as an ordinary flat TIFF plus three
//! private tags, described in Adobe's "TIFF Technical Note 3"-era Photoshop
//! notes and its file format specification
//! (https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/, "TIFF"):
//!
//! | tag | holds |
//! |---|---|
//! | 34377 | the image resources, exactly as a PSD's resource section |
//! | 34675 | the ICC profile |
//! | 37724 | `"Adobe Photoshop Document Data Block\0"`, then tagged blocks: `8BIM`, a four-byte key, a u32 length and the body, each padded to a multiple of 4 |
//!
//! The block keyed `Layr` (8-bit), `Lr16` (16-bit) or `Lr32` (32-bit IEEE
//! float) holds the layer information — record count, records, channel
//! data — framed exactly as a classic PSD's
//! (`psd_framing::LayeredContainer::Tiff` is not `large`). A reader that
//! knows nothing of tag 37724 sees a plain flat TIFF, which is why this file
//! opens flat everywhere else.
//!
//! **Byte order** ([`ByteOrder`]). In a little-endian (`II`, "IBM PC") file
//! Photoshop writes tag 37724's entries byte-reversed: every four-character
//! code is stored as a little-endian u32 (`MIB8`, `ryaL`, `23rL`) and every
//! length and field in the file's order, each entry still padded to 4, at 8,
//! 16 and 32 bits (its own files: `tiff_layers_order`'s module doc).
//! `tiff_layers_order` is the one walk that turns such a block into its
//! big-endian form and back.
//!
//! **What is read.** The scan answers ONLY for a classic TIFF whose first
//! directory is RGB (PhotometricInterpretation 2, 3 or more samples), CMYK
//! (PhotometricInterpretation 5, InkSet absent or 1, 4 or more samples; #1
//! phase 3), gray (PhotometricInterpretation 1 BlackIsZero, 1 or more
//! samples; #1 phase 3a) or Lab (PhotometricInterpretation 8 CIELab or 9
//! ICCLab, 3 or more samples; #1 Lab phase 3a), unsigned (SampleFormat
//! absent or 1; for CIELab also [1, 2, 2] and [1, 2, 2, 1], its signed
//! a\*/b\* — the block's records store the PSD encoding whatever the flat
//! image's, `psd_import_lab`), 8 or 16 bits on every sample, and whose tag
//! 37724 holds the block for that depth, in either byte order — little-endian
//! (`II`) in each model of the scan's `little_endian_model`, which is every one of
//! the four; or an RGB TIFF of 32 bits and SampleFormat 3 (IEEE float) on
//! every sample whose block is `Lr32`, in either byte order.
//! [`TiffLayers::color`] is the PSD colour mode that model is (3, 4, 1 or 9),
//! which is how the block's records are read. Palette, a 16-bit float, a
//! 32-bit file that is not float RGB and BigTIFF answer nothing, so such a
//! file opens flat exactly as it always did: the layer records carry no
//! colour model of their own. Whether such
//! a file's block holds layers all the same is `tiff_layer_block`'s answer,
//! which File ▸ Save asks so that it never writes the flat image over them.
//! One scan serves every entry point — [`locate`] over
//! bytes already read (big-endian only, so every `psd_container::Container`
//! reader sees no `II` input), [`locate_ordered`] (both orders, for
//! `tiff_layers_order::big_endian_form`), and [`has_layers`] over a file
//! (both orders), which reads the header, the first directory and the block
//! keys and never a pixel strip.
//!
//! **What is written.** [`write_with`] lays down the header (`MM\0*`, or
//! `II*\0` for [`ByteOrder::Little`] at 32 bits only), the strip (one
//! uncompressed strip of straight RGBA — or, for `color` 4, straight CMYK ink
//! and alpha under Photometric 5 and InkSet 1 — ExtraSamples 2 = unassociated
//! alpha; at depth 32 the RGBA is IEEE float, SampleFormat 3 on every sample;
//! for `color` 1 (#1 phase 3b) ONE white-matted gray sample under
//! Photometric 1 with no ExtraSamples, as Photoshop writes its own gray
//! TIFF; for `color` 9 (#1 Lab phase 3b) three CIELab samples matted over
//! Lab white under Photometric 8 with no ExtraSamples and no SampleFormat, as
//! Photoshop writes its own Lab TIFF), the out-of-line values and ONE
//! directory, into ONE buffer of the file's exact size: the layer information
//! and the strip are appended straight into it by the caller, as
//! `psd_export_encode::write_psd32` writes a 32-bit PSD. A SHORT array is
//! inline when it fits the entry's four bytes (TIFF's rule, which `scan`
//! reads), else out of line. Every offset is a u32, so a file past 4 GiB
//! refuses. [`write`] is the big-endian form every 8- and 16-bit writer
//! calls, its samples already big-endian. [`write_spots`] (#1 1c-2b) is
//! [`write`] with an RGB or CMYK document's spot channels at 8 or 16 bits
//! as trailing extra samples after the alpha, ExtraSamples 0 each, the flat
//! TIFF's rule (`tiff_spot`). All live in `tiff_layers_write` and are
//! re-exported here.
//!
//! The scan is Blood's (`blood/tiff_layers.blood`); the slices of the file and the byte order the writers and
//! `tiff_layers_order` lay numbers in are here.

use crate::blood;
use crate::blood_host::reading;
use crate::metadata::Resolution;
use crate::tiff_directory::open_reader;

/// The fixed prefix of tag 37724's value.
pub(crate) const BLOCK_HEADER: &[u8] = b"Adobe Photoshop Document Data Block\0";

pub(crate) const TAG_RESOURCES: u16 = 34377;
pub(crate) const TAG_ICC: u16 = 34675;
pub(crate) const TAG_LAYERS: u16 = 37724;

/// A TIFF's byte order (module doc): `MM` big-endian, `II` little-endian.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ByteOrder {
    Big,
    Little,
}

impl ByteOrder {
    /// A u16 from the first two bytes; the caller guarantees them.
    pub(crate) fn u16(self, bytes: &[u8]) -> u16 {
        let pair = [bytes[0], bytes[1]];
        match self {
            Self::Big => u16::from_be_bytes(pair),
            Self::Little => u16::from_le_bytes(pair),
        }
    }

    /// A u32 from the first four bytes; the caller guarantees them.
    pub(crate) fn u32(self, bytes: &[u8]) -> u32 {
        let quad = [bytes[0], bytes[1], bytes[2], bytes[3]];
        match self {
            Self::Big => u32::from_be_bytes(quad),
            Self::Little => u32::from_le_bytes(quad),
        }
    }

    pub(crate) fn put16(self, value: u16) -> [u8; 2] {
        match self {
            Self::Big => value.to_be_bytes(),
            Self::Little => value.to_le_bytes(),
        }
    }

    pub(crate) fn put32(self, value: u32) -> [u8; 4] {
        match self {
            Self::Big => value.to_be_bytes(),
            Self::Little => value.to_le_bytes(),
        }
    }

    /// A four-character code as this order stores it: verbatim big-endian,
    /// reversed little-endian (`8BIM` → `MIB8`).
    pub(crate) fn code(self, code: [u8; 4]) -> [u8; 4] {
        match self {
            Self::Big => code,
            Self::Little => [code[3], code[2], code[1], code[0]],
        }
    }
}

/// A layered TIFF's layer information as a PSD container reads it.
pub(crate) struct TiffLayers<'a> {
    pub width: u32,
    pub height: u32,
    /// 8, 16 or 32.
    pub depth: u16,
    /// The PSD colour mode of the first directory's model: 3 RGB, 4 CMYK,
    /// 1 gray, 9 Lab.
    pub color: u16,
    /// The `Layr`/`Lr16`/`Lr32` block's body: count, records, channel data,
    /// in the file's byte order.
    pub info: &'a [u8],
    /// The whole tagged-block list after the block header, for the other
    /// document-level blocks (`psd_container::Container::tail_block`).
    pub blocks: &'a [u8],
    /// Tag 34377, empty when absent.
    pub resources: &'a [u8],
    /// Tag 34675.
    pub icc: Option<&'a [u8]>,
    /// The flat image when it is ONE strip (StripOffsets and StripByteCounts
    /// of count 1), as `tiff_layers_order`'s little-endian seam re-lays it.
    pub strip: Option<&'a [u8]>,
    /// XResolution and YResolution, when both are readable.
    pub resolution: Option<Resolution>,
}

/// Where the scan found everything, as byte ranges of the file: each its start and its length. `has` holds a bit for
/// each of `resources`, `icc`, `strip` and `resolution`, in that order.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Located {
    pub info: [u64; 2],
    /// Every tagged block after the header (`Layr`/`Lr16`/`Lr32` and the
    /// others).
    pub blocks: [u64; 2],
    pub resources: [u64; 2],
    pub icc: [u64; 2],
    pub strip: [u64; 2],
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub color: u32,
    pub resolution: [f32; 2],
    pub little: u32,
    pub has: u32,
}

/// The ONE scan over bytes in memory (module doc).
fn scan(bytes: &[u8]) -> Option<Located> {
    let (mut located, mut found) = ([Located::default()], false);
    blood::tiff_layers(bytes, &mut located, &mut found);
    found.then_some(located[0])
}

/// The layer block of a TIFF already in memory in EITHER byte order, or
/// `None` when this is not a layered TIFF this crate reads (module doc).
pub(crate) fn locate_ordered(bytes: &[u8]) -> Option<(ByteOrder, TiffLayers<'_>)> {
    let slice = |range: [u64; 2]| -> Option<&[u8]> {
        let start = usize::try_from(range[0]).ok()?;
        let end = start.checked_add(usize::try_from(range[1]).ok()?)?;
        bytes.get(start..end)
    };
    let located = scan(bytes)?;
    let has = |bit: u32| located.has & bit != 0;
    let order = if located.little == 0 {
        ByteOrder::Big
    } else {
        ByteOrder::Little
    };
    let [x, y] = located.resolution;
    Some((
        order,
        TiffLayers {
            width: located.width,
            height: located.height,
            depth: located.depth as u16,
            color: located.color as u16,
            info: slice(located.info)?,
            blocks: slice(located.blocks)?,
            resources: if has(1) {
                slice(located.resources)?
            } else {
                &[]
            },
            icc: if has(2) {
                Some(slice(located.icc)?)
            } else {
                None
            },
            strip: has(4).then(|| slice(located.strip)).flatten(),
            resolution: has(8).then_some(Resolution { x, y }),
        },
    ))
}

/// The layer block of a BIG-endian TIFF already in memory, or `None` when
/// this is not a layered TIFF this crate reads or it is little-endian (module
/// doc); such a file opens flat, or (`II`) reaches the layered open through
/// `tiff_layers_order::big_endian_form` instead.
pub(crate) fn locate(bytes: &[u8]) -> Option<TiffLayers<'_>> {
    locate_ordered(bytes).and_then(|(order, layers)| (order == ByteOrder::Big).then_some(layers))
}

/// Whether the file at `path` is a layered TIFF this crate reads, in either
/// byte order (module doc). False for an unreadable path. Reads the header,
/// the first directory, the resolutions and the block keys; never a pixel
/// strip.
pub(crate) fn has_layers(path: &str) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(size) = file.metadata().map(|m| m.len()) else {
        return false;
    };
    let mut read = open_reader(file, size);
    let mut out = false;
    reading(&mut read, |context| {
        blood::tiff_has_layers(size, &mut out, context)
    });
    out
}

// The writer lives in `tiff_layers_write`; its callers reach it here.
pub(crate) use crate::tiff_layers_write::{write, write_spots, write_with, LayeredTiff, Strip};
