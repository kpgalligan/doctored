//! Native integer sample packing from explicitly declared platform layouts.
//! This is not a decoder or color transform. Straight latent RGB stays exact;
//! declared premultiplied RGB is rounded once on division and zero at alpha=0.
//! There are two depth expansions: `rgb10_packed_le`'s 10-bit codes widen to
//! u16 exactly as CoreGraphics redraws that packed buffer (see `expand10`),
//! and the `_left12` twins of `rgba16_le` / `rgba16_le_opaque` /
//! `rgba16_le_premultiplied` widen 12-bit codes stored left-aligned in u16 to
//! full scale by bit replication (see `expand12`).
//!
//! explicit integer RGBA8/RGBA16, RGB, BGRA, RGBX8/RGBX16 (`rgba8_opaque` / `rgba16_le_opaque`) and
//! big-endian ARGB/XRGB packing (`argb16_be_opaque`), plus packed little-endian 10:10:10 (`rgb10_packed_le`),
//! straight/premultiplied/opaque alpha policy, padded rows and exact EXIF permutation. This is an
//! admitted platform-buffer seam, not a decoder or color transform, and it has TWO depth
//! expansions, both output depth 16, typed owner only: `rgb10_packed_le`'s, where each 10-bit code
//! widens to `(v·65535+511)/1023` (CoreGraphics' redraw of the packed buffer), and `expand12`'s,
//! where `rgba16_le_left12` / `rgba16_le_opaque_left12` (`rgba16_le` / `rgba16_le_opaque`
//! with 12-bit RGB stored left-aligned, ImageIO's identity-matrix AVIF decode) widen each `c = v >>
//! 4` to `(c << 4) | (c >> 8)`, alpha never expanded, and an RGB sample with low bits set refuses
//! the intake; `rgba16_le_premultiplied_left12` (ImageIO's decode of a premultiplied
//! 12-bit identity-matrix AVIF once its `prem` reference is detached) checks and widens the same
//! way FIRST and only then divides by alpha. Native decoder/plane caps precede allocation; exact
//! supported ICC is required.
//! Straight latent RGB stays exact; premultiplied division rounds once at native depth and maps
//! alpha0 RGB to0. Since 13B-3e-4a the typed intake (`typed`, `host_pixels.rs:299`) is built
//! `from_rgba16_unseeded`, so it caches no view. No inferred-endian or implicit byte fallback is
//! accepted. The one floating layout family is the HDR still's: `rgba32f_le`,
//! `rgba32f_le_premultiplied` and `rgba32f_le_opaque` (depth 32, 16 bytes a pixel, little-endian
//! f32), read only by the float intake (`float_host_intake`); `byte` and `typed` refuse them.
//!
//! The layouts, the plan and the pixels are Blood's (`blood/host_pixels.blood`); the profile, what admits an intake and the documents are
//! here.
use crate::blood;
use crate::blood_host::refusable;
use crate::icc::IccProfile;
use crate::job_control::JobContext;
use crate::precision_image::{admit, filled, pixel_count};
use std::sync::Arc;

/// A declared layout (`Layout` in `blood/host_pixels.blood`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct HostLayout {
    depth: u32,
    channels: u32,
    /// Where a pixel's red, green, blue and alpha are.
    order: [u32; 4],
    form: u32,
}

/// The `form` of little-endian f32 samples (depth 32): the HDR float intake only.
const FLOAT: u32 = 32;

impl HostLayout {
    pub(crate) fn parse(name: &str) -> Result<Self, String> {
        let mut layout = [Self::default()];
        refusable(|refusal| blood::host_layout(name.as_bytes(), &mut layout, refusal))?;
        let [layout] = layout;
        Ok(layout)
    }
    /// The depth its pixels have in a document: 8, 16 or 32 bits.
    pub(crate) fn depth(self) -> u8 {
        self.depth as u8
    }
    /// True for the `rgba32f_*` layouts.
    pub(crate) fn is_float(self) -> bool {
        self.form & FLOAT != 0
    }
}

/// A buffer whose sizes agree, and the upright image it makes (`Plan` in `blood/host_pixels.blood`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct HostPixelPlan {
    row_bytes: usize,
    pub(crate) input_length: usize,
    pub(crate) scratch_bytes: u64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    stored_width: u32,
    stored_height: u32,
    pub(crate) layout: HostLayout,
    orientation: u32,
}
impl HostPixelPlan {
    pub(crate) fn new(
        dimensions: (u32, u32),
        row_bytes: usize,
        input_length: usize,
        layout: HostLayout,
        orientation: u32,
        profile_length: usize,
    ) -> Result<Self, String> {
        Self::plan(
            dimensions,
            row_bytes,
            input_length,
            layout,
            orientation,
            profile_length,
            true,
        )
    }
    /// [`Self::new`] for the HDR float intake, whose PQ and HLG pixels carry
    /// no ICC profile: a zero `profile_length` is admitted, a length past the
    /// blob cap still refuses.
    pub(crate) fn hdr(
        dimensions: (u32, u32),
        row_bytes: usize,
        input_length: usize,
        layout: HostLayout,
        orientation: u32,
        profile_length: usize,
    ) -> Result<Self, String> {
        Self::plan(
            dimensions,
            row_bytes,
            input_length,
            layout,
            orientation,
            profile_length,
            false,
        )
    }
    fn plan(
        dimensions: (u32, u32),
        row_bytes: usize,
        input_length: usize,
        layout: HostLayout,
        orientation: u32,
        profile_length: usize,
        profile_required: bool,
    ) -> Result<Self, String> {
        let (width, height) = dimensions;
        pixel_count(width, height)?;
        // A retained master must be reopenable. Enforce the shared native
        // decoder/plane capacity before allocating or reading platform pixels.
        crate::native_sources::single_image_capacity(dimensions, layout.depth())?;
        let mut plan = [Self::default()];
        refusable(|refusal| {
            blood::host_plan(
                width,
                height,
                row_bytes,
                input_length,
                &[layout],
                orientation,
                profile_length,
                profile_required,
                &mut plan,
                refusal,
            )
        })?;
        let [plan] = plan;
        Ok(plan)
    }
    pub(crate) fn profile(
        &self,
        bytes: &[u8],
        limit: u64,
        other: u64,
        job: JobContext<'_>,
    ) -> Result<Arc<IccProfile>, String> {
        job.check()?;
        admit(
            self.input_length as u64 + bytes.len() as u64,
            self.scratch_bytes,
            other,
            limit,
        )?;
        job.reserve(self.scratch_bytes)?;
        let profile = IccProfile::parse(bytes)
            .ok_or("host pixel profile is not a supported RGB ICC profile")?;
        if profile.bytes().as_ref() != bytes || profile.model().is_none() {
            return Err(
                "host pixel profile requires exact complete RGB matrix/TRC ICC bytes".into(),
            );
        }
        Ok(Arc::new(profile))
    }
    pub(crate) fn byte(
        &self,
        input: &[u8],
        profile: Arc<IccProfile>,
        job: JobContext<'_>,
    ) -> Result<crate::doc::DrDocument, String> {
        if self.layout.depth() != 8 || input.len() != self.input_length {
            return Err("byte host intake requires a genuine byte layout".into());
        }
        let count = self.width as usize * self.height as usize;
        let mut bytes = filled(count * 4, 0)?;
        let host = blood::host(&job);
        blood::finished(blood::host_byte(input, &[*self], &mut bytes, host))?;
        let image = crate::pixels::RgbaImage::from_raw(self.width, self.height, bytes)
            .ok_or("host byte output extent mismatch")?;
        let mut doc = crate::doc::DrDocument::from_pixels(image);
        doc.profile = profile;
        job.check()?;
        Ok(doc)
    }
    pub(crate) fn typed(
        &self,
        input: &[u8],
        profile: Arc<IccProfile>,
        job: JobContext<'_>,
    ) -> Result<crate::precision_document::PrecisionDocument, String> {
        if self.layout.depth() != 16 || input.len() != self.input_length {
            return Err("typed host intake requires a genuine u16 layout".into());
        }
        let count = self.width as usize * self.height as usize;
        let mut pixels = filled(count, [0; 4])?;
        let host = blood::host(&job);
        refusable(|refusal| blood::host_typed(input, &[*self], &mut pixels, host, refusal))?;
        let image = crate::precision_image::PrecisionImage::from_rgba16_unseeded(
            self.width,
            self.height,
            pixels,
            profile,
            None,
        )?;
        let doc = crate::precision_document::PrecisionDocument::from_image(
            image,
            crate::metadata::Metadata::default(),
            crate::metadata::Resolution::default(),
        )?;
        job.check()?;
        Ok(doc)
    }
}
