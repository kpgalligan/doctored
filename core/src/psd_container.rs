//! Bounded layered-container framing for import choices, ICC/PPI and the saved
//! composite: a classic PSD (version 1), a large-document PSB (version 2) or a
//! TIFF carrying Photoshop's layer block (`tiff_layers`). This reads section
//! lengths and image resources, never discarded layer records.
//! Container/channel framing follows Adobe's public file format specification:
//! https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/
//! and every width that differs between the containers comes from
//! `psd_framing` (`Container::kind`).
//!
//! The layer-information section admits up to three trailing pad bytes, because Photoshop rounds
//! its 8-bit section to a multiple of 4 rather than to an even count. `Container::layer_info` is
//! the ONE place that decides WHERE the records are: a TIFF's own block; else the ordinary
//! layer-information sub-section when it is non-empty (any depth); else, at depth 16 only, the
//! first `Lr16` tail block after the global-mask section (Adobe's signature + key + length walk,
//! each block padded to a MULTIPLE OF 4), and at depth 32 the first `Lr32` block the same way;
//! else empty — which is the form Photoshop's own 16- and 32-bit files take, and is where
//! `merged_alpha`'s sign comes from too. The `8B64` signature is admitted
//! only in a PSB, where the blocks `psd_framing::long_length` names carry a u64 length; in a
//! classic file it, or a bad tail signature, refuses the LAYERED choice only, never the stored
//! composite. Saved merged transparency alone is reconstructed from white-matted RGB with exact
//! alpha, nearest/clamped byte color and canonical zero-alpha RGB; ordinary layer/mask planes
//! never pass through that reconstruction.
//!
//! The stored composite is decoded in-crate at both depths: Raw planes copy, RLE rows come from
//! `psd_framing::rle_rows` and the one PackBits decoder, and a ZIP composite (compression words 2
//! and 3) is ONE zlib stream of every channel's rows, of which `psd_zip::unpack_zip_rows` inflates
//! only the colour planes and merged alpha this open keeps. A layered TIFF has no stored
//! composite here: its flat image is the TIFF's own strips, which the ordinary TIFF open reads.
//! The stored composite's spot planes (Raw or RLE, after the colour planes and merged alpha) are
//! `psd_spot`'s; [`Container::tag`] attaches them to a byte document.
//!
//! A CMYK file (colour mode 4, #1 phase 3) — PSD, PSB or a big-endian layered CMYK TIFF —
//! has its own admission ([`Container::cmyk_layered_admission`] for the layers,
//! [`Container::cmyk_admission`] for the saved composite) and its own profile read
//! ([`Container::cmyk_profile_bytes`]); `support_refusal`, `profile` and the byte/16-bit
//! composites stay RGB/gray only.
//!
//! A Grayscale file (colour mode 1, #1 phase 3a) is admitted by `support_refusal` at 8 and
//! 16 bits — PSD, PSB or a big-endian layered gray TIFF (one colour channel) — and opens as a
//! Gray document (`psd_import_gray`): [`Container::composite16`] reads its one plane into
//! R = G = B with the merged alpha at channel 1, and its profile bytes are
//! [`Container::profile_bytes`] (resource 1039, else a TIFF's ICC tag), read through
//! `GrayPolicy` rather than [`Container::profile`].
//!
//! A Lab file (colour mode 9, #1 Lab phase 3a) at 8 or 16 bits is refused by `support_refusal`
//! by name ("opens only as a Lab Color document"), so the RGB and gray opens and every composite
//! here keep refusing it; `psd_import_lab::lab_admission` admits it and
//! `psd_import_lab::lab_composite` reads its stored composite.
//!
//! A Duotone file (colour mode 8, #1 Duotone phase 1b) at 8 or 16 bits is refused by
//! `support_refusal` by name (`DUOTONE_ONLY`); the gray open and report read it through
//! [`Container::duotone_gray`] (the same container as colour mode 1) and its colour-mode data
//! ([`Container::color_mode_data`]) through `duotone_files`.
//!
//! An Indexed Color file (colour mode 2, #1) is refused by `support_refusal` by name at every
//! depth (`INDEXED_ONLY`), so the byte, 16-bit and 32-bit opens and composites refuse it;
//! `indexed_psd` reports and opens it from its [`Container::color_mode_data`] table and its
//! stored composite.
//!
//! A Multichannel file (colour mode 7, #1, `designs/multichannel-mode.md`) is refused by
//! `support_refusal` by name at every depth (`MULTICHANNEL_REFUSAL`), so the byte, 16-bit and
//! 32-bit opens and the report refuse it; the Gray, Lab and CMYK admissions already refuse it
//! as "a Multichannel file is not …".
//!
//! A 32-bit RGB file is admitted by `support_refusal` and opens only as a 32-bit float
//! document (`psd_import_float`, whose `composite32` reads the stored composite through
//! [`Container::composite_planes`]); the byte [`Container::composite`] refuses it by name. A
//! 32-bit float RGB layered TIFF is the same container with its `Lr32` block's records
//! and, as every TIFF, no stored composite.
//! A 32-bit Grayscale file (#1 phase 3c) is admitted the same way and opens as a 32-bit
//! Gray document (`psd_import_gray32`; `composite32` reads its one plane into R = G = B).
//!
//! The sections, the resources, the admissions, their sentences and the composites' planes and pixels are
//! `blood/psd_container.blood`'s, which answers places in the file. The ZIP composite's inflate, the profiles and the documents are
//! here.

use std::sync::Arc;

use image::RgbaImage;

use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::doc::DrDocument;
use crate::icc::IccProfile;
use crate::metadata::Resolution;
use crate::psd_framing::LayeredContainer;
use crate::psd_samplers::SamplerImport;
use crate::style::GlobalLight;

pub use crate::psd_framing::unpack_packbits;

/// What a TIFF answers when its stored composite is asked for.
pub(crate) const TIFF_COMPOSITE: &str = "a TIFF's flat image opens through the ordinary TIFF open";

#[derive(Debug)]
pub struct Container<'a> {
    /// Which file this is; `kind.large()` selects every PSB width.
    pub kind: LayeredContainer,
    pub width: u32,
    pub height: u32,
    pub depth: u16,
    pub color: u16,
    pub channels: u16,
    pub merged_alpha: bool,
    pub layer_section: &'a [u8],
    pub resources: &'a [u8],
    pub composite: &'a [u8],
    /// The colour-mode data section, verbatim (a Duotone file's duotone
    /// specification, `duotone_ado`); empty for a TIFF.
    pub color_mode_data: &'a [u8],
    /// A layered TIFF's layer-information body (the `Layr`/`Lr16` block) and
    /// its IFD ICC tag; `None` for a PSD or PSB.
    tiff: Option<(&'a [u8], Option<&'a [u8]>)>,
    /// A layered TIFF's whole tagged-block list (empty for a PSD or PSB).
    tiff_blocks: &'a [u8],
    /// A layered TIFF's whole file, whose trailing extra samples hold its
    /// spot channels (`tiff_spot::layered_spot_records`); `None` for a PSD
    /// or PSB.
    pub(crate) tiff_file: Option<&'a [u8]>,
}

/// What a container's header says, for Blood: `kind` is the container's code, and `merged_alpha` 0 or 1.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Head {
    kind: u32,
    width: u32,
    height: u32,
    depth: u32,
    color: u32,
    channels: u32,
    merged_alpha: u32,
}

/// A container as Blood reads it: where in the file each section starts and ends, those of a layered TIFF after the ordinary
/// ones, and its header.
#[repr(C)]
#[derive(Default)]
pub struct ContainerRecord {
    layer_section: [usize; 2],
    resources: [usize; 2],
    composite: [usize; 2],
    color_mode_data: [usize; 2],
    tiff_info: [usize; 2],
    tiff_icc: [usize; 2],
    tiff_blocks: [usize; 2],
    head: Head,
    has_icc: u32,
}

/// The place `range` of `bytes`.
fn held(bytes: &[u8], range: [usize; 2]) -> &[u8] {
    &bytes[range[0]..range[1]]
}

/// Image resource `wanted`'s body in an 8BIM run (a PSD's resource section,
/// a TIFF's tag 34377): `None` when absent, `Err` for a malformed run or a
/// duplicate. [`Container::resource`] and `tiff_spot` both walk through it.
pub(crate) fn resource_in(resources: &[u8], wanted: u16) -> Result<Option<&[u8]>, String> {
    let (mut span, mut found) = ([0; 2], false);
    refusable(|refusal| {
        blood::container_resource(resources, wanted, &mut span, &mut found, refusal)
    })?;
    Ok(found.then(|| held(resources, span)))
}

impl<'a> Container<'a> {
    pub fn read(bytes: &'a [u8]) -> Result<Self, String> {
        let mut read = [ContainerRecord::default()];
        refusable(|refusal| blood::container_read(bytes, &mut read, refusal))?;
        let [read] = read;
        let kind = match read.head.kind {
            0 => LayeredContainer::Psd,
            1 => LayeredContainer::Psb,
            _ => LayeredContainer::Tiff,
        };
        let tiff = kind == LayeredContainer::Tiff;
        let icc = (read.has_icc != 0).then(|| held(bytes, read.tiff_icc));
        Ok(Self {
            kind,
            width: read.head.width,
            height: read.head.height,
            depth: read.head.depth as u16,
            color: read.head.color as u16,
            channels: read.head.channels as u16,
            merged_alpha: read.head.merged_alpha != 0,
            layer_section: held(bytes, read.layer_section),
            resources: held(bytes, read.resources),
            composite: held(bytes, read.composite),
            color_mode_data: held(bytes, read.color_mode_data),
            tiff: tiff.then(|| (held(bytes, read.tiff_info), icc)),
            tiff_blocks: held(bytes, read.tiff_blocks),
            tiff_file: tiff.then_some(bytes),
        })
    }

    /// The header for Blood.
    pub(crate) fn head(&self) -> [Head; 1] {
        [Head {
            kind: self.kind as u32,
            width: self.width,
            height: self.height,
            depth: u32::from(self.depth),
            color: u32::from(self.color),
            channels: u32::from(self.channels),
            merged_alpha: u32::from(self.merged_alpha),
        }]
    }

    /// The body `GroupRecords::read` consumes — the record count, the records
    /// themselves and their channel data — wherever this file keeps it.
    ///
    /// Photoshop writes 8-bit records into the ordinary layer-information
    /// sub-section, but a 16-bit file's section is EMPTY and its records live
    /// in an `Lr16` tagged block in the tail of the layer-and-mask section,
    /// after the global layer mask. The tail walk is Adobe's: signature,
    /// four-byte key, length, body, then advance to the next multiple of
    /// four. In a PSB the section length is a u64, the signature may be
    /// `8B64`, and the length of a block `long_length` names is a u64 (`Lr16` is one
    /// of them). In a classic file `8B64`, or in either a bad
    /// signature/truncation, refuses the LAYERED choice only; the stored
    /// composite is unaffected. A TIFF's block IS this body.
    pub fn layer_info(&self) -> Result<&'a [u8], String> {
        if let Some((info, _)) = self.tiff {
            return Ok(info);
        }
        let (section, mut span) = (self.layer_section, [0; 2]);
        let (depth, large) = (u32::from(self.depth), self.kind.large());
        refusable(|refusal| {
            blood::container_layer_info(section, depth, large, &mut span, refusal)
        })?;
        Ok(held(section, span))
    }

    /// The FIRST document-level tail block keyed `key` — the walk
    /// [`layer_info`](Self::layer_info) runs for `Lr16`, generalised: the
    /// tagged blocks after the global layer mask in a PSD or PSB, or the
    /// tag-37724 list of a layered TIFF. `None` when absent or when the walk
    /// cannot frame a block (a pattern reference then declines by name).
    pub fn tail_block(&self, key: [u8; 4]) -> Option<&'a [u8]> {
        let blocks = match self.kind {
            LayeredContainer::Tiff => self.tiff_blocks,
            _ => self.layer_section,
        };
        let (mut span, mut found) = ([0; 2], false);
        blood::container_tail_block(blocks, self.kind as u32, &key, &mut span, &mut found);
        found.then(|| held(blocks, span))
    }

    /// Why the RGB and gray opens, and every composite here, do not take this file.
    pub fn support_refusal(&self) -> Option<String> {
        refusable(|refusal| blood::container_support(&self.head(), refusal)).err()
    }

    /// Bytes per stored sample: 1 for an 8-bit file, 2 for a 16-bit one, 4
    /// for a 32-bit one.
    /// Every framing length, row width and decode budget scales by this.
    pub fn sample_bytes(&self) -> u64 {
        u64::from(self.depth) / 8
    }

    /// A Duotone file (colour mode 8) at 8 or 16 bits as the Grayscale file
    /// it stores (#1 Duotone phase 1b): the same container, colour mode 1,
    /// so the gray open and report read it unchanged; `None` for every other
    /// file (a TIFF holds no colour mode 8).
    pub fn duotone_gray(&self) -> Option<Container<'a>> {
        (self.color == 8 && matches!(self.depth, 8 | 16) && self.tiff.is_none())
            .then_some(Container { color: 1, ..*self })
    }

    pub fn color_name(&self) -> String {
        Lists::text(|context| blood::container_color_name(u32::from(self.color), context))
    }

    pub fn resource(&self, wanted: u16) -> Result<Option<&'a [u8]>, String> {
        resource_in(self.resources, wanted)
    }

    /// The embedded profile's bytes, verbatim: image resource 1039, else (a
    /// TIFF whose block has none) the IFD's ICC tag. [`Container::profile`]
    /// reads through it; a gray file's policy reads it directly
    /// (`psd_import_gray::gray_policy`). A CMYK file keeps its own order
    /// ([`Container::cmyk_profile_bytes`], the TIFF tag first).
    pub fn profile_bytes(&self) -> Result<Option<&'a [u8]>, String> {
        Ok(match self.resource(1039)? {
            Some(bytes) => Some(bytes),
            None => self.tiff.and_then(|(_, icc)| icc),
        })
    }

    pub fn profile(&self) -> Result<Option<Arc<IccProfile>>, String> {
        // A TIFF's profile is Photoshop's own resource when the block has one,
        // else the IFD's ICC tag.
        let bytes = self.profile_bytes()?;
        bytes.map(|bytes| IccProfile::parse(bytes).map(Arc::new)
            .ok_or_else(|| "PSD embedded ICC profile is unsupported or invalid; convert to an RGB profile before importing".into())).transpose()
    }

    pub fn resolution(&self) -> Result<Option<Resolution>, String> {
        let Some(body) = self.resource(1005)? else {
            return Ok(None);
        };
        let mut made = [0.0; 2];
        refusable(|refusal| blood::container_resolution(body, &mut made, refusal))?;
        let [x, y] = made;
        Ok(Some(Resolution { x, y }))
    }

    /// The document's shared light direction, from image resources 1037
    /// (global angle) and 1049 (global altitude), each a big-endian i32.
    /// `None` when neither is present; a missing half takes its default, and
    /// the pair goes through the one `GlobalLight::sane` canonicalizer.
    pub fn global_light(&self) -> Result<Option<GlobalLight>, String> {
        let read = |id: u16| -> Result<Option<f32>, String> {
            let (mut number, mut found) = (0.0, false);
            blood::container_light(self.resource(id)?.unwrap_or(&[]), &mut number, &mut found);
            Ok(found.then_some(number))
        };
        let (angle, altitude) = (read(1037)?, read(1049)?);
        if angle.is_none() && altitude.is_none() {
            return Ok(None);
        }
        let default = GlobalLight::default();
        Ok(Some(
            GlobalLight {
                angle: angle.unwrap_or(default.angle),
                altitude: altitude.unwrap_or(default.altitude),
            }
            .sane(),
        ))
    }

    /// The file's colour samplers: image resource 1073 decoded by
    /// `psd_samplers`, with its report sentences. Never a refusal of its
    /// own — `Err` only from the resource walk, which every other resource
    /// read shares. Photoshop also writes the OBSOLETE resource 1038; a file
    /// carrying it WITHOUT 1073 gets one observation, and it is never read.
    pub fn color_samplers(&self) -> Result<SamplerImport, String> {
        crate::psd_samplers::read(self.resources, self.width, self.height)
    }

    pub fn tag(&self, mut document: DrDocument) -> Result<DrDocument, String> {
        if let Some(profile) = self.profile()? {
            document.profile = profile;
        }
        if let Some(resolution) = self.resolution()? {
            document.resolution = resolution;
        }
        if let Some(light) = self.global_light()? {
            document.global_light = light;
        }
        document.color_samplers = self.color_samplers()?.kept;
        // Resources 1025 and 2000–2997, on both import choices (`psd_paths`).
        document
            .paths
            .set_entries(crate::psd_paths::file_paths(self).0);
        document.with_psd_spots(self)
    }

    /// The kept planes of the stored composite, plane-major: the first
    /// `kept` channels of `sample_bytes`-wide samples, `kept * pixels *
    /// sample_bytes` bytes. Saved channels past them are framed (Raw, RLE) or
    /// never read at all (ZIP), and none is ever decoded.
    pub fn composite_planes(&self, kept: usize, sample_bytes: usize) -> Result<Vec<u8>, String> {
        let row_bytes = self.width as usize * sample_bytes;
        let rows = kept * self.height as usize;
        let (head, mut word) = (self.head(), 0);
        refusable(|refusal| {
            blood::composite_form(self.composite, &head, row_bytes, &mut word, refusal)
        })?;
        if matches!(word, 2 | 3) {
            // ONE zlib stream of `channels * height` rows; only the kept
            // planes' rows are inflated (`psd_zip::unpack_zip_rows`).
            return crate::psd_zip::unpack_zip_rows(
                &self.composite[2..],
                row_bytes,
                rows,
                sample_bytes,
                word == 3,
            );
        }
        let mut out = vec![0; rows * row_bytes];
        self.rows_into(row_bytes, &mut out)?;
        Ok(out)
    }

    /// The first rows of a Raw or an RLE composite whose form is checked, as many as `out` holds.
    fn rows_into(&self, row_bytes: usize, out: &mut [u8]) -> Result<(), String> {
        let (composite, head) = (self.composite, self.head());
        refusable(|refusal| blood::composite_rows(composite, &head, row_bytes, out, refusal))
            .map(drop)
    }

    /// The first channel of a Raw or an RLE composite whose every row is `row_bytes`, the one plane of a Bitmap or an Indexed Color file;
    /// the rows of any further saved channel are framed and validated, never decoded.
    pub(crate) fn first_plane(&self, row_bytes: usize) -> Result<Vec<u8>, String> {
        let (head, mut word) = (self.head(), 0);
        refusable(|refusal| {
            blood::composite_form(self.composite, &head, row_bytes, &mut word, refusal)
        })?;
        let mut out = crate::precision_image::filled(row_bytes * self.height as usize, 0)?;
        self.rows_into(row_bytes, &mut out)?;
        Ok(out)
    }

    /// The colour planes kept of a composite the RGB and gray opens take, and its verified merged alpha.
    fn kept_planes(&self) -> usize {
        let base = if self.color == 3 { 3 } else { 1 };
        base + usize::from(self.merged_alpha && usize::from(self.channels) > base)
    }

    /// Use only the composite's color planes and verified merged alpha,
    /// excluding saved channels. A broken layer record cannot hide an
    /// otherwise valid saved composite, because no record is read here.
    /// Merged transparency colors are white-matted, unlike straight layer
    /// samples. Their reconstruction belongs here, never in the shared codec.
    pub fn composite(&self) -> Result<RgbaImage, String> {
        if self.tiff.is_some() {
            return Err(TIFF_COMPOSITE.into());
        }
        if let Some(reason) = self.support_refusal() {
            return Err(reason);
        }
        if self.depth != 8 {
            // The flat/byte composite path is unchanged by the 16- and
            // 32-bit work: it still refuses, and names the typed paths
            // (`composite16`, `psd_import_float::composite32`).
            return Err(format!(
                "{}-bit PSD has no 8-bit composite; only 8-bit RGB and grayscale composites are decoded here, a 16-bit PSD opens only as a 16-bit document, and a 32-bit RGB PSD opens only as a 32-bit float document",
                self.depth
            ));
        }
        let planes = self.composite_planes(self.kept_planes(), 1)?;
        let mut image = RgbaImage::new(self.width, self.height);
        let pixels = image.as_flat_samples_mut().samples.as_chunks_mut().0;
        blood::composite_pixels8(&planes, &self.head(), pixels);
        Ok(image)
    }
}

/// A CMYK file's saved composite (#1, `cmyk_io`): its own admission —
/// colour mode 4, 8 or 16 bits, at least the four ink channels — and the four
/// ink planes as straight CMYKA16 INK (PSD stores `max − ink`; flipped here,
/// an 8-bit code ×257, alpha opaque). Merged alpha is not read. The byte
/// `composite` and `support_refusal` stay RGB/gray only: this is the one
/// place a CMYK saved composite is decoded (a CMYK layer's planes are
/// `psd_layer_pixels::decode_cmyk`'s).
impl<'a> Container<'a> {
    pub fn cmyk_admission(&self) -> Result<(), String> {
        if self.tiff.is_some() {
            return Err(TIFF_COMPOSITE.into());
        }
        refusable(|refusal| blood::container_cmyk_admission(&self.head(), true, refusal)).map(drop)
    }

    /// The LAYERED choice's admission of a CMYK file (#1 phase 3): the
    /// container's side limit, colour mode 4, 8 or 16 bits and the four ink
    /// channels. A layered CMYK TIFF is admitted (its records are the
    /// layers); only its stored composite is the ordinary TIFF open's.
    pub fn cmyk_layered_admission(&self) -> Result<(), String> {
        refusable(|refusal| blood::container_cmyk_admission(&self.head(), false, refusal)).map(drop)
    }

    /// The embedded CMYK profile's bytes, verbatim: a TIFF's IFD ICC tag,
    /// else (and for a PSD or PSB) image resource 1039. Read through
    /// `CmykPolicy` by the caller, never through [`Container::profile`],
    /// which reads RGB and gray profiles only.
    pub fn cmyk_profile_bytes(&self) -> Result<Option<&'a [u8]>, String> {
        if let Some((_, Some(icc))) = self.tiff {
            return Ok(Some(icc));
        }
        self.resource(1039)
    }

    pub fn cmyk_composite(&self) -> Result<Vec<[u16; 5]>, String> {
        self.cmyk_admission()?;
        let pixels = self.width as usize * self.height as usize;
        let bytes = self.sample_bytes() as usize;
        let planes = self.composite_planes(4, bytes)?;
        let mut out = vec![[0; 5]; pixels];
        blood::composite_inks(&planes, bytes, &mut out);
        Ok(out)
    }
}

/// The 16-bit twin of [`Container::composite`]: the saved composite's colour
/// planes and verified merged alpha as straight RGBA16, through the same
/// plane walk; nothing else changes, including the reconstruction from white.
/// A gray file's one plane fills R = G = B and its merged alpha is channel 1
/// (#1 phase 3a), as the byte composite reads it.
impl Container<'_> {
    pub fn composite16(&self) -> Result<Vec<[u16; 4]>, String> {
        if self.tiff.is_some() {
            return Err(TIFF_COMPOSITE.into());
        }
        if let Some(reason) = self.support_refusal() {
            return Err(reason);
        }
        if self.depth != 16 {
            return Err("this PSD is not 16-bit".into());
        }
        let planes = self.composite_planes(self.kept_planes(), 2)?;
        let mut image = vec![[0; 4]; self.width as usize * self.height as usize];
        blood::composite_pixels16(&planes, &self.head(), &mut image);
        Ok(image)
    }
}
