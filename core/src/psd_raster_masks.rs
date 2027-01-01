//! Ordinary PSD masks over the shared channel codec, separate from record framing.
//! Adobe's mask body describes coordinate relativity, not native content links:
//! https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/
//! Only a 20-byte body, a canvas-coordinate rectangle, default0/255, disabled flag and one
//! -2 Raw/RLE channel are qualified. Other forms remain explicit per-file losses.
//! A 20-byte body whose rectangle is empty is Photoshop's own "no mask" form on
//! an adjustment record: Absent at outside255, a reported drop at outside0.
//! An admitted ordinary mask with malformed geometry or samples refuses layers.
//!
//! Ordinary20-byte -2 Raw/PackBits/ZIP masks retain independent bounds, exact samples, outside0/255 and
//! enabled state on rasters/folders, with explicit unlinked import; a 20-byte body whose rectangle
//! is EMPTY is Photoshop's own "no mask" form (Absent at outside255, a reported drop at outside0),
//! never a refusal — and that empty-rectangle rule is tested BEFORE the plane's compression,
//! because such a record's `-2` channel is never read at all (at 8 bits Photoshop leaves it a bare
//! compression word, at 16 a canvas-sized ZIP plane). Mask planes decode through the same
//! in-crate seam raster planes use (`psd_layer_pixels::mask_plane_bytes`), at the container's own
//! row-count width (`large` for a PSB). The rectangle is read as canvas coordinates
//! on rasters and folders alike: the position-relative flag (bit 0) is recorded for the report and
//! never applied, which is how Photoshop itself reads a file that sets it. Mask admission
//! includes native caps and codec scratch. Beside a vector mask, Photoshop's rendered `-2` and the
//! 36-byte body's real `-3` are read by [`VectorMaskRole`]. Other extended and parameter forms
//! remain explicit losses; malformed admitted mask data refuses layers.
//!
//! What a mask is, its rectangle, the budget and the typed samples are `blood/psd_raster_masks.blood`'s.

use std::sync::OnceLock;

use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::pixels::GrayImage;

use crate::doc::{Layer, LayerKind};
use crate::doc_mask::MaskProperties;
use crate::precision_mask::{PrecisionMask, PrecisionPlane};
use crate::psd_layer_pixels::{mask_plane_bytes, Channel};

/// What a record's `vmsk` makes of its mask channels (`psd_group_records`).
/// Photoshop writes, beside an ENABLED vector mask on a raster record, a `-2`
/// channel it RENDERED from the path (mask flag bit 3), and the user's own
/// raster mask, when the layer has one, as `-3` with the 36-byte body's
/// "real" flags, background and rectangle (the `authored_exchange` family).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorMaskRole {
    /// No vector mask is weighed: the ordinary rules.
    None,
    /// The vector mask is carried live: the rendered `-2` is dropped and the
    /// `-3` user mask, when present, is the layer's mask (the raster part).
    Carried,
    /// The vector mask is not carried but Photoshop's rendering of it is the
    /// layer's mask: the rendered `-2` as an ordinary mask.
    Rendered,
    /// The vector mask is not carried and the file holds no rendering of it
    /// (Photoshop's 16-bit files): the import bakes the path
    /// (`psd_vector_mask_bake::vmsk_coverage`) into the layer's mask.
    Baked,
}

#[derive(Clone, Copy, Debug)]
pub enum MaskRecord<'a> {
    Absent,
    Dropped(&'static str),
    Ordinary(OrdinaryMask<'a>),
    /// The mask the import bakes from the record's vector mask
    /// ([`VectorMaskRole::Baked`]); nothing here attaches it.
    FromPath,
}

#[derive(Clone, Copy, Debug)]
pub struct OrdinaryMask<'a> {
    bounds: [i32; 4],
    position_relative_flag: bool,
    outside: u8,
    enabled: bool,
    bytes: &'a [u8],
    /// The record came from a PSB (`LayerPixels::large`).
    large: bool,
    /// The plane is Photoshop's rendering of a vector mask the import does
    /// not carry ([`VectorMaskRole::Rendered`]).
    rendered: bool,
}

/// One of a record's channels as `classify` weighs it: its id, and its compression word, or `u32::MAX` for a channel without one.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ChannelHead {
    kind: i32,
    word: u32,
}

/// What Blood makes of a record's mask: `state` is the place of a [`MaskRecord`] among its kinds, `loss` a dropped one's reason, and
/// the rest an ordinary one's, its flags 1 position-relative, 2 enabled and 4 rendered.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Classified {
    state: u32,
    loss: u32,
    bounds: [i32; 4],
    outside: u32,
    flags: u32,
    channel: u64,
}

/// Why a mask is dropped, as the report says it.
fn loss(place: u32) -> &'static str {
    static LOSSES: OnceLock<Vec<String>> = OnceLock::new();
    let losses = LOSSES.get_or_init(|| {
        // Taking a list refuses nothing.
        Lists::taken(blood::mask_losses).map_or_else(|_| Vec::new(), |(_, lists)| lists.texts())
    });
    &losses[place as usize]
}

impl<'a> MaskRecord<'a> {
    /// The record walker has already bounded the body and every channel slice.
    /// Unsupported mask data is never fed to a pixel decoder, preserving the
    /// established loss-reporting path for arbitrary/ZIP mask payloads.
    pub fn classify(
        body: &[u8],
        channels: &[Channel<'a>],
        advanced: bool,
        large: bool,
        role: VectorMaskRole,
    ) -> Result<Self, String> {
        let head = |c: &Channel<'_>| ChannelHead {
            kind: i32::from(c.kind),
            word: c
                .bytes
                .first_chunk()
                .map_or(u32::MAX, |word| u32::from(u16::from_be_bytes(*word))),
        };
        let heads: Vec<ChannelHead> = channels.iter().map(head).collect();
        let mut made = Classified::default();
        blood::mask_classify(body, &heads, advanced, role as u32, &mut made);
        Ok(Self::of(made, channels, large))
    }

    /// A mask as Blood classified it, its plane one of the record's `channels`.
    pub(crate) fn of(made: Classified, channels: &[Channel<'a>], large: bool) -> Self {
        match made.state {
            0 => Self::Absent,
            1 => Self::Dropped(loss(made.loss)),
            2 => Self::Ordinary(OrdinaryMask {
                bounds: made.bounds,
                position_relative_flag: made.flags & 1 != 0,
                outside: made.outside as u8,
                enabled: made.flags & 2 != 0,
                bytes: channels[made.channel as usize].bytes,
                large,
                rendered: made.flags & 4 != 0,
            }),
            _ => Self::FromPath,
        }
    }

    /// The mask of a raster whose vector mask goes with a fill that does not decode: dropped, for the reason a vector mask is.
    pub(crate) fn dropped_vector() -> Self {
        Self::Dropped(loss(2))
    }

    pub fn present(self) -> bool {
        !matches!(self, Self::Absent)
    }

    /// A Gradient Fill layer's Align with Layer box `[x, y, w, h]` over this
    /// record (`fill_align_box::align_box`): an Ordinary mask's plane
    /// decoded as [`MaskRecord::attach`] (`sample_bytes` 1) or
    /// [`MaskRecord::attach_typed`] decodes it, at its rectangle's top-left,
    /// with its outside default and enabled state; Absent and Dropped give
    /// the canvas. `Err` is the plane's decode error.
    pub fn align_box(self, canvas: (u32, u32), sample_bytes: usize) -> Result<[i32; 4], String> {
        use crate::fill_align_box::{align_box, MaskCoverage};
        let Self::Ordinary(mask) = self else {
            return Ok(align_box(canvas, None));
        };
        let (w, h) = mask.dimensions()?;
        let plane = mask_plane_bytes(mask.bytes, w, h, sample_bytes, mask.large)?;
        let offset = (mask.bounds[1], mask.bounds[0]);
        if sample_bytes == 2 {
            let samples = samples(&plane, 2);
            let covered = |i: usize| samples[i] > 0;
            return Ok(align_box(
                canvas,
                Some(MaskCoverage {
                    covered: &covered,
                    samples: samples.len() as u64,
                    dimensions: (w, h),
                    offset,
                    outside: mask.outside,
                    enabled: mask.enabled,
                }),
            ));
        }
        let covered = |i: usize| plane[i] > 0;
        Ok(align_box(
            canvas,
            Some(MaskCoverage {
                covered: &covered,
                samples: plane.len() as u64,
                dimensions: (w, h),
                offset,
                outside: mask.outside,
                enabled: mask.enabled,
            }),
        ))
    }

    pub fn validate(self, sample_bytes: u64) -> Result<(), String> {
        if let Self::Ordinary(mask) = self {
            refusable(|refusal| {
                let (bytes, large) = (mask.bytes, mask.large);
                blood::mask_validate(&mask.bounds, bytes, sample_bytes, large, refusal)
            })?;
        }
        Ok(())
    }

    /// The typed twin of [`MaskRecord::attach`], at the container's own
    /// sample width: the same ordinary rectangle, samples, outside default
    /// and enabled state as an independent (unlinked) `PrecisionMask`, whose
    /// density and feather are the neutral 1/0 this import never infers. A
    /// 16-bit plane's big-endian samples, or an 8-bit plane's codes ×257 —
    /// the typed mask of an 8-bit CMYK file (#1 phase 3), whose document is
    /// typed at either depth — or a 32-bit plane's big-endian f32 coverage,
    /// stored as `round(clamp(v, 0, 1) · 65535)` with NaN as 0: a
    /// float document's masks are u16 coverage, and `psd_export_float`
    /// writes `v / 65535`, which this returns exactly.
    pub fn attach_typed(self, sample_bytes: usize) -> Result<Option<PrecisionMask>, String> {
        let Self::Ordinary(mask) = self else {
            return Ok(None);
        };
        let (w, h) = mask.dimensions()?;
        let plane = mask_plane_bytes(mask.bytes, w, h, sample_bytes, mask.large)?;
        let samples = samples(&plane, sample_bytes);
        let mut properties = MaskProperties::at((mask.bounds[1], mask.bounds[0]));
        // Typed raw outside coverage is the same explicit 0/255 endpoint pair
        // the byte masks use (`doc_mask`), not a u16 code.
        properties.outside_coverage = mask.outside;
        // As in `attach`: the PSD position flag is not a native link state.
        properties.linked = false;
        Ok(Some(PrecisionMask::new(
            PrecisionPlane::adopt(w, h, samples)?,
            properties,
            mask.enabled,
        )?))
    }

    pub fn attach(self, layer: &mut Layer) -> Result<(), String> {
        let Self::Ordinary(mask) = self else {
            return Ok(());
        };
        let (w, h) = mask.dimensions()?;
        // The same in-crate plane seam as raster channels, not a second
        // PackBits or ZIP implementation.
        let pixels = GrayImage::from_raw(
            w,
            h,
            mask_plane_bytes(mask.bytes, w, h, 1, mask.large)?.into_owned(),
        )
        .ok_or("PSD raw mask length mismatch")?;
        let mut properties = MaskProperties::at((mask.bounds[1], mask.bounds[0]));
        properties.outside_coverage = mask.outside;
        // The PSD position flag is not a documented native link-state mapping.
        // Preserve independent placement on later raster moves, disclosed by report.
        properties.linked = false;
        if layer.kind == LayerKind::Group {
            // Native group offset is its mask anchor (drdc's group contract;
            // doc_mask's geometry methods keep these fields together). Group
            // property moves derive their delta from the descendant union,
            // never this raw record offset, and respect the independent mask.
            layer.offset = properties.offset;
        }
        layer.mask = Some(crate::doc::GrayRaster::new(pixels));
        layer.mask_enabled = mask.enabled;
        layer.mask_properties = properties;
        Ok(())
    }
}

impl OrdinaryMask<'_> {
    /// The plane is the file's rendering of a vector mask the import does
    /// not carry ([`VectorMaskRole::Rendered`]); the report names it.
    pub(crate) fn rendered(self) -> bool {
        self.rendered
    }

    /// The record sets the position-relative flag (bit 0), which is recorded
    /// for the report and never applied (module doc).
    pub(crate) fn position_relative(self) -> bool {
        self.position_relative_flag
    }

    fn dimensions(self) -> Result<(u32, u32), String> {
        // The raster rectangle's signed bounds, per-container side limit and
        // 100 MP restriction, without introducing a second geometry policy.
        let mut size = [0; 2];
        refusable(|refusal| blood::mask_dimensions(&self.bounds, self.large, &mut size, refusal))?;
        Ok((size[0], size[1]))
    }
}

/// A decoded mask plane's samples of `sample_bytes` as u16 codes: the one decode both
/// [`MaskRecord::attach_typed`] and [`MaskRecord::align_box`] read.
fn samples(plane: &[u8], sample_bytes: usize) -> Vec<u16> {
    let mut out = vec![0; plane.len() / sample_bytes];
    blood::mask_samples(plane, sample_bytes, &mut out);
    out
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct MaskBudget {
    pub pixels: u64,
    pub largest: u64,
    pub encoded: u64,
}

impl MaskBudget {
    /// Before any row validation, wrapper copy or output allocation. Count only
    /// retained masks; dropped payloads stay borrowed and are never decoded.
    /// A mask the import draws from a path ([`MaskRecord::FromPath`]) is a
    /// plane of `canvas_pixels` with no encoded channel.
    pub fn add(&mut self, record: MaskRecord<'_>, canvas_pixels: u64) -> Result<(), String> {
        let (pixels, encoded) = match record {
            MaskRecord::Ordinary(mask) => {
                let (w, h) = mask.dimensions()?;
                (u64::from(w) * u64::from(h), mask.bytes.len() as u64)
            }
            MaskRecord::FromPath => (canvas_pixels, 0),
            MaskRecord::Absent | MaskRecord::Dropped(_) => return Ok(()),
        };
        refusable(|refusal| blood::mask_budget_add(self, pixels, encoded, refusal)).map(drop)
    }
}
