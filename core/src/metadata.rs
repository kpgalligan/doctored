//! The EXIF / XMP / IPTC packets a document preserves, the print
//! resolution, and the ONE container walk for JPEG, PNG and TIFF (classic or BigTIFF). The write half — the segment and chunk builders, the streaming
//! injector, the in-place EXIF normalizer and the 8BIM filter — is
//! `metadata_write`; the document-level ops that use both are `doc_color`.
//!
//! # The contract on a packet
//!
//! Captured packets are **stored verbatim** — the same opaque
//! "parasite" contract a layer's `meta` has, one level up. The core does not
//! parse an EXIF block to answer questions about it; the three places it looks
//! inside are narrow and stated: [`resolution_from_exif`] here, for the ppi
//! the file states (the authority Exif/DCF names, with the container's own
//! density as the fallback — see [`resolve_resolution`]),
//! `tiff_view::lens_identity_from_exif`, for the camera, lens, exposure and
//! frame size Lensfun matching reads (v1-lensfun, `dr_lens_exif_identity`), and
//! `metadata_write::exif_normalized` on the way out, to reset the
//! orientation the pixels already absorbed and to bring the resolution, the
//! colour space and the dimensions into line with the document (a packet it
//! cannot correct is dropped rather than written contradicting the file it
//! is in). `metadata_xmp::xmp_normalized` does the same for the XMP packet's
//! own copies of the orientation and the resolution.
//!
//! JPEG and PNG retain packet bytes. TIFF (classic or BigTIFF) delegates to
//! `metadata_tiff`: its EXIF pointers address the whole image file, so
//! standard capture fields are rebuilt into a compact relocatable packet,
//! a MakerNote carried in it as one opaque value. Other private fields are
//! omitted and disclosed. WebP, BMP and GIF capture metadata are outside
//! this slice.
//!
//! Blob conventions, fixed here and matched by the writer:
//!
//! * **EXIF** is the raw TIFF stream with **no `Exif\0\0` prefix** — the PNG
//!   `eXIf` convention. The JPEG scanner strips the 6-byte prefix and
//!   `image`'s JPEG encoder adds it back. TIFF rebuilds standard capture
//!   IFDs into this same packet convention.
//! * **XMP** is the UTF-8 packet with no identifier: in a JPEG the APP1
//!   payload after `http://ns.adobe.com/xap/1.0/\0`, in a PNG the
//!   `iTXt` text under the keyword `XML:com.adobe.xmp`. Adobe writes it
//!   uncompressed (flag 0); a compressed one (flag 1, method 0) is inflated
//!   through `psd_zip`, bounded by the blob cap, and one that cannot be
//!   trusted reads as absent. The writer always writes flag 0.
//!   The slot holds the LOGICAL packet: a JPEG's ExtendedXMP chunks
//!   (`http://ns.adobe.com/xmp/extension/`) are merged into its standard
//!   packet on open (`blood/metadata_xmp_extended.blood`), and a JPEG export splits a
//!   packet too large for one segment back out (`metadata_xmp_split`).
//!   TIFF stores the same packet bytes in tag 700.
//! * **IPTC** is the JPEG APP13 payload after `Photoshop 3.0\0` — the whole
//!   8BIM image-resource run, never parsed on the way in. PNG carries none
//!   (ImageMagick's base64-in-`zTXt` convention is not IIM and is not read).
//!   TIFF reads the run in tag 34377 or wraps tag 33723 IIM as resource 1028.
//!
//! The JPEG and PNG walks, the merge of ExtendedXMP, the density's numbers and the clamp are Blood's
//! (`blood/metadata.blood`, `blood/metadata_xmp_extended.blood`). Inflating a deflated packet, and each packet's own memory, are
//! here.

use std::ops::Range;
use std::sync::Arc;

use crate::blood;
use crate::blood_host::{reading, Lists};
use crate::drdc::MAX_DRDC_BLOB_LEN;

/// The PNG signature: the one home of the eight bytes (this module walks the
/// PNG container); every reader and writer in the core routes through it.
pub(crate) const PNG_SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

/// The JPEG APP13 identifier that introduces the 8BIM image-resource run.
pub(crate) const IPTC_ID: &[u8] = b"Photoshop 3.0\0";

/// The PNG `iTXt` keyword Adobe writes an XMP packet under.
pub(crate) const PNG_XMP_KEYWORD: &[u8] = b"XML:com.adobe.xmp";

/// The print resolution a document with no stated one takes: 72 ppi, the
/// PostScript point, which is what every format assumes when it carries no
/// resolution at all.
const DEFAULT_PPI: f32 = 72.0;

/// Resolution clamp: 30 000 ppi at the top, and below 1 ppi the print size
/// of a 100 MP canvas is measured in miles.
pub(crate) const MIN_PPI: f64 = 1.0;
pub(crate) const MAX_PPI: f64 = 30_000.0;

/// The three metadata packets, preserved verbatim from open and re-spliced
/// on export. `Arc<[u8]>` for the same copy-on-write reason as layer pixels:
/// every pure op clones the document, and a megabyte of XMP must not be
/// copied on a brush tick.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Metadata {
    pub exif: Option<Arc<[u8]>>,
    pub xmp: Option<Arc<[u8]>>,
    pub iptc: Option<Arc<[u8]>>,
}

impl Metadata {
    /// True when no packet is present — the state a document built from bare
    /// pixels is in.
    pub fn is_empty(&self) -> bool {
        self.exif.is_none() && self.xmp.is_none() && self.iptc.is_none()
    }
}

/// Print resolution in pixels per inch, per axis (Photoshop stores both).
/// Pixels never change with it — only the print size does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolution {
    pub x: f32,
    pub y: f32,
}

impl Default for Resolution {
    fn default() -> Self {
        Resolution {
            x: DEFAULT_PPI,
            y: DEFAULT_PPI,
        }
    }
}

impl Resolution {
    /// The ONE sanitizer, used by the setter, the DRDC reader, the DRDC
    /// writer and the FFI — `GlobalLight::sane`'s twin. A non-finite or
    /// non-positive component takes the 72 ppi default; finite values clamp
    /// to [1, 30000] and quantize to four decimals through the style
    /// parser's own `q4`, the crate's ONE four-decimal quantizer, so a
    /// host that echoes a reported value back through the setter is refused
    /// as unchanged instead of registering a phantom edit.
    pub fn sane(self) -> Self {
        Resolution {
            x: sane_ppi(self.x),
            y: sane_ppi(self.y),
        }
    }

    /// The ONE home of the setters' refusal: both depths' print
    /// resolution setters call it. `Err` for a non-finite or non-positive
    /// component; otherwise the [`sane`](Self::sane) value.
    pub(crate) fn checked(x: f32, y: f32) -> Result<Self, String> {
        if !x.is_finite() || !y.is_finite() || x <= 0.0 || y <= 0.0 {
            return Err("print resolution must be finite and positive".into());
        }
        Ok(Resolution { x, y }.sane())
    }

    /// The two axes swapped when `swap` — a 300 x 150 ppi document turned
    /// 90 degrees is 150 x 300.
    pub(crate) fn transposed_if(self, swap: bool) -> Self {
        if swap {
            Resolution {
                x: self.y,
                y: self.x,
            }
        } else {
            self
        }
    }
}

fn sane_ppi(v: f32) -> f32 {
    let mut out = 0.0;
    blood::metadata_sane_ppi(v, &mut out);
    out
}

/// Everything a container walk found. Absent fields are absent, never an
/// error: a corrupt APP1 is still an openable file.
#[derive(Default)]
pub(crate) struct Scan {
    pub icc: Option<Vec<u8>>,
    pub metadata: Metadata,
    pub resolution: Option<Resolution>,
    /// A JPEG's Adobe APP14 colour transform (0 = CMYK/RGB as stored,
    /// 1 = YCbCr, 2 = YCCK): the FIRST APP14 whose payload starts "Adobe"
    /// and is at least 12 bytes long. Its presence is what says a CMYK JPEG
    /// stores inverted samples (`cmyk_jpeg`).
    pub adobe_transform: Option<u8>,
}

/// What a walk found (`blood/metadata.blood`): a packet that lies in the file as where it starts and ends, and in `found` which
/// there are.
#[repr(C)]
#[derive(Default)]
pub struct Record {
    exif: [usize; 2],
    xmp: [usize; 2],
    iptc: [usize; 2],
    icc: [usize; 2],
    resolution: [f32; 2],
    adobe_transform: u32,
    found: u32,
}

const HAS_EXIF: u32 = 1;
const HAS_XMP: u32 = 2;
const HAS_IPTC: u32 = 4;
const HAS_ICC: u32 = 8;
const HAS_RESOLUTION: u32 = 16;
const HAS_TRANSFORM: u32 = 32;
const MADE_XMP: u32 = 64;
const MADE_IPTC: u32 = 128;
const INFLATED_XMP: u32 = 256;

impl Record {
    /// The scan of `file`, with the packets that were made or inflated.
    pub(crate) fn scan(&self, file: &[u8], iptc: Vec<u8>, xmp: Vec<u8>, inflated: Vec<u8>) -> Scan {
        let has = |bit: u32| self.found & bit != 0;
        let held =
            |bit: u32, [start, end]: [usize; 2]| has(bit).then(|| &file[Range { start, end }]);
        Scan {
            icc: held(HAS_ICC, self.icc).map(<[u8]>::to_vec),
            metadata: Metadata {
                exif: held(HAS_EXIF, self.exif).map(Arc::from),
                xmp: if has(MADE_XMP) {
                    Some(Arc::from(xmp))
                } else if has(INFLATED_XMP) {
                    Some(Arc::from(inflated))
                } else {
                    held(HAS_XMP, self.xmp).map(Arc::from)
                },
                iptc: if has(MADE_IPTC) {
                    Some(Arc::from(iptc))
                } else {
                    held(HAS_IPTC, self.iptc).map(Arc::from)
                },
            },
            resolution: has(HAS_RESOLUTION).then_some(Resolution {
                x: self.resolution[0],
                y: self.resolution[1],
            }),
            adobe_transform: has(HAS_TRANSFORM).then_some(self.adobe_transform as u8),
        }
    }
}

/// The containers this crate walks, told apart by their magic — the ONE
/// place that test lives, so [`scan`] and [`walks`] can never disagree about
/// which files contribute their capture data.
enum Container {
    Jpeg,
    Png,
    Tiff,
}

fn container(bytes: &[u8]) -> Option<Container> {
    let mut which = 0;
    blood::metadata_container(bytes, &mut which);
    match which {
        1 => Some(Container::Jpeg),
        2 => Some(Container::Png),
        3 => Some(Container::Tiff),
        _ => None,
    }
}

/// True when [`scan`] would WALK these bytes: JPEG, PNG or TIFF (classic or BigTIFF).
/// Container-specific packet limits still apply; TIFF reports detailed
/// limitations through `dr_path_metadata_import_report`.
pub(crate) fn walks(bytes: &[u8]) -> bool {
    container(bytes).is_some()
}

/// Reads the packets and the resolution out of the file's own bytes,
/// sniffing the container. Other containers scan empty.
/// A resolution found in a file is sanitized here, so no other caller has to
/// decide what an absurd one means.
pub(crate) fn scan(bytes: &[u8]) -> Scan {
    scan_report(bytes).0
}

/// The same single scan with detected TIFF losses retained for both file
/// diagnostics and platform-carrier attachment, including no-op attachment.
pub(crate) fn scan_report(bytes: &[u8]) -> (Scan, Vec<String>) {
    let (mut found, warnings) = match container(bytes) {
        Some(Container::Jpeg) => scan_segments(bytes, false),
        Some(Container::Png) => scan_segments(bytes, true),
        Some(Container::Tiff) => crate::metadata_tiff::scan(bytes),
        None => (Scan::default(), Vec::new()),
    };
    found.resolution = found.resolution.map(Resolution::sane);
    (found, warnings)
}

/// The walk of a JPEG, or with `png` of a PNG, and the ExtendedXMP merge's warnings. A walk asks at most once for a
/// deflated XMP packet, which is inflated here through `psd_zip`, the crate's one inflate seam, bounded by the blob cap.
fn scan_segments(bytes: &[u8], png: bool) -> (Scan, Vec<String>) {
    let mut record = Record::default();
    let mut inflated = Vec::new();
    let mut inflate = |offset: u64, length: usize| {
        let stream = bytes.get(offset as usize..)?.get(..length)?;
        let text = crate::psd_zip::inflate_zlib_bounded(stream, MAX_DRDC_BLOB_LEN as usize);
        inflated = text.ok()?;
        // The walk needs to know only that there is a text.
        Some(Vec::new())
    };
    let walked = Lists::taken_by(|[iptc, xmp, warnings]| {
        let out = std::slice::from_mut(&mut record);
        reading(&mut inflate, |inflater| {
            blood::metadata_scan(bytes, png, out, inflater, iptc, xmp, warnings)
        })
    });
    // Taking a list refuses nothing.
    let (_, [iptc, xmp, warnings]) = walked.unwrap_or_default();
    let scan = record.scan(bytes, iptc.bytes, xmp.bytes, inflated);
    (scan, warnings.texts())
}

/// CRC-32 (the PNG polynomial), table-free — the ONE implementation, shared
/// by the walk's verification and the chunk builder's stamp.
pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    let mut out = 0;
    blood::metadata_crc32(bytes, &mut out);
    out
}
