//! Shared immutable asset identity, exact-depth codecs and native size accounting.
use super::{
    put, put_asset_header, put_bindings, valid_id, validate_binding, Binding, PendingSources, NONE,
};
use crate::blood;
use crate::blood_host::refusable;
use crate::drdc::MAX_DRDC_PNG_LEN;
use crate::icc::IccProfile;
use crate::job_control::JobContext;
use crate::native_stream::{NativeSink, Payload, RasterRef};
use crate::precision_codec::{
    decode_native_png, inspect_native_payload, native_png_band_scratch, native_png_decode_scratch,
    put_native_png,
};
use crate::precision_image::pixel_count;
use crate::retained_source::{SourceAsset, SourceLink, SourcePixels};
use image::codecs::png::PngDecoder;
use image::ImageDecoder;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A master's width, height and depth, as Blood takes them.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Master {
    width: u32,
    height: u32,
    depth: u32,
}
impl Master {
    pub fn new((width, height): (u32, u32), depth: u32) -> Self {
        Self {
            width,
            height,
            depth,
        }
    }
    fn of(asset: &SourceAsset) -> Self {
        Self::new(asset.dimensions(), asset.depth())
    }
}

/// The most the `image` crate lets a decoder allocate.
pub(crate) fn decoder_cap() -> u64 {
    image::Limits::default().max_alloc.unwrap_or(u64::MAX)
}

/// The masters' RGBA8-equivalent pixels, and the pixels of the 32-bit float ones.
pub(super) fn pixels(masters: impl Iterator<Item = Master>) -> [u64; 2] {
    let mut out = [0; 2];
    blood::native_sources_pixels(&masters.collect::<Vec<_>>(), &mut out);
    out
}

/// Adds one embedded original to `total`, the aggregate decoded bytes of its
/// file, and refuses past `cap`, the owner format's decoded cap.
pub(crate) fn source_plane_capacity(
    dimensions: (u32, u32),
    depth: u8,
    total: &mut u64,
    cap: u64,
) -> Result<(), String> {
    let master = [Master::new(dimensions, depth.into())];
    refusable(|refusal| blood::native_plane_capacity(&master, total, cap, decoder_cap(), refusal))
        .map(|_| ())
}

/// Whether ONE image of `dimensions` at `depth` (8 or 16) fits what a
/// document keeps of a single image. The only
/// one-image check: host stills and 16-bit file opens ask it before decoding.
pub(crate) fn single_image_capacity(dimensions: (u32, u32), depth: u8) -> Result<(), String> {
    let master = [Master::new(dimensions, depth.into())];
    refusable(|refusal| blood::native_single_image(&master, decoder_cap(), refusal)).map(|_| ())
}

/// The most bytes a master's pixels take in the file.
pub(crate) fn png_bound(dimensions: (u32, u32), depth: u8) -> Result<u64, String> {
    let (master, mut out) = ([Master::new(dimensions, depth.into())], 0);
    refusable(|refusal| blood::native_source_bound(&master, &mut out, refusal))?;
    Ok(out)
}

/// An embedded 8-bit source's pixel field: the u64 length, then the RGBA8
/// PNG of `rows` (`png_rows8`, 13C-2a), at most its [`png_bound`] and
/// `MAX_DRDC_PNG_LEN`, announced as one payload. The ONE encoder of it,
/// shared by both native writers and the tile pool's rebuild.
pub(crate) fn put_source_png8(
    out: &mut dyn NativeSink,
    (width, height): (u32, u32),
    rows: &mut crate::png_rows8::Rows<'_>,
    job: JobContext<'_>,
) -> Result<(), String> {
    let record = crate::png_rows8::Record {
        prefix: 8,
        cap: png_bound((width, height), 8)?.min(u64::from(MAX_DRDC_PNG_LEN)),
        too_large: "embedded source PNG exceeds its byte limit",
        blob: true,
    };
    let png = crate::png_rows8::Png8 {
        width,
        height,
        channels: 4,
        after_ihdr: &[],
        before_iend: &[],
    };
    crate::png_rows8::put_png8_record(out, &record, &png, rows, job).map(|_| ())
}

/// The typed plan's charge for an 8-bit original's encode beside the file.
pub(crate) fn byte_source_png_encode_scratch((w, h): (u32, u32)) -> Result<u64, String> {
    let mut out = 0;
    refusable(|refusal| blood::native_source_scratch(w, h, &mut out, refusal))?;
    Ok(out)
}

pub(crate) struct SourceTable {
    pub assets: Vec<Arc<SourceAsset>>,
    pub bindings: Vec<Binding>,
    owner_depth: u8,
    pointers: HashMap<usize, usize>,
    keys: HashSet<(String, String)>,
    profile_bytes: u64,
    raw: super::raw::RawTable,
    binary: super::binary::ResourceTable,
}
impl SourceTable {
    /// Every owner admits a depth-32 master: a float, 8- or 16-bit document.
    pub fn new(owner_depth: u8) -> Self {
        Self {
            assets: Vec::new(),
            bindings: Vec::new(),
            owner_depth,
            pointers: HashMap::new(),
            keys: HashSet::new(),
            profile_bytes: 0,
            raw: super::raw::RawTable::default(),
            binary: super::binary::ResourceTable::default(),
        }
    }
    pub fn push(&mut self, asset: Arc<SourceAsset>, mut binding: Binding) -> Result<(), String> {
        if let Some(link) = &binding.link {
            SourceLink::validate_parts(&link.path, &link.sha256)?;
        }
        let pointer = Arc::as_ptr(&asset) as usize;
        let next = self.assets.len();
        let index = *self.pointers.entry(pointer).or_insert(next);
        if index == next {
            if !valid_id(&asset.id)
                || !valid_id(&asset.revision_id)
                || !self
                    .keys
                    .insert((asset.id.clone(), asset.revision_id.clone()))
            {
                return Err("invalid or duplicate embedded source identity and revision".into());
            }
            super::profile_capacity(asset.profile().bytes().len(), &mut self.profile_bytes)?;
            if !matches!(asset.depth(), 8 | 16 | 32)
                || asset.rgba16().is_some_and(|image| {
                    image.storage() != crate::precision_image::PrecisionStorage::Rgba16Unorm
                })
                || asset.rgba32().is_some_and(|image| {
                    image.storage() != crate::precision_image::PrecisionStorage::Rgba32Float
                })
            {
                return Err("embedded source requires genuine RGBA8 or RGBA16 storage".into());
            }
            // A camera original rides on a u16 master, or in a typed file on
            // a 32-bit float one (word 78, `float_native`); the byte format
            // has no word for the float pair and keeps refusing it.
            if asset.raw.is_some()
                && asset.depth() != 16
                && !(asset.depth() == 32 && self.owner_depth == 16)
            {
                return Err("retained RAW requires a genuine RGBA16 developed master".into());
            }
            self.raw.push(asset.raw.as_ref())?;
            self.binary.push(&asset)?;
            self.assets.push(asset);
        }
        binding.asset = index;
        self.bindings.push(binding);
        Ok(())
    }
    fn advanced(&self) -> bool {
        self.binary.present()
            || self.raw.present()
            || self
                .assets
                .iter()
                .any(|a| a.revision_id != a.id || a.depth() as u8 != self.owner_depth)
            || self.bindings.iter().any(|b| b.link.is_some())
    }
    /// What of the table decides its version and its size (`form_of` in `blood/native_sources_assets.blood`).
    fn form(&self) -> u32 {
        [
            self.owner_depth == 8,
            self.assets.is_empty(),
            self.advanced(),
            self.raw.present(),
            self.binary.present(),
        ]
        .iter()
        .enumerate()
        .fold(0, |form, (bit, &on)| form | u32::from(on) << bit)
    }
    pub fn version(&self) -> u32 {
        let mut out = 0;
        blood::native_sources_version(self.form(), &mut out);
        out
    }
    pub fn validate_fallbacks(
        &self,
        mut fallback: impl FnMut(usize) -> Option<((u32, u32), (i32, i32))>,
    ) -> Result<(), String> {
        for b in &self.bindings {
            let (dimensions, offset) =
                fallback(b.layer).ok_or("embedded source requires raster fallback")?;
            validate_binding(b, self.assets[b.asset].dimensions(), dimensions, offset)?;
        }
        Ok(())
    }
    /// The masters by their sizes.
    pub(crate) fn masters(&self) -> Vec<Master> {
        self.assets.iter().map(|a| Master::of(a)).collect()
    }
    /// RGBA8-equivalent pixels, preserving the existing byte capacity API while
    /// charging u16 masters for both bytes of each component.
    pub fn pixel_count(&self) -> u64 {
        pixels(self.masters().into_iter())[0]
    }
    /// The byte writer's check. Refuses past the byte format's decoded cap;
    /// else the decoded bytes of the fallbacks and every asset, the reader's
    /// `preflight_byte` total.
    pub fn preflight(&self, fallback_pixels: u64) -> Result<u64, String> {
        let masters = self.masters();
        let mut out = 0;
        refusable(|refusal| {
            let decoder = decoder_cap();
            blood::native_sources_preflight(&masters, fallback_pixels, decoder, &mut out, refusal)
        })?;
        Ok(out)
    }
    /// The table's bytes in the file but for the masters' pixels, and what it holds past them once reopened.
    fn sizes(&self) -> [u64; 2] {
        let names =
            |a: &Arc<SourceAsset>| [a.id.len(), a.revision_id.len(), a.profile().bytes().len()];
        let names: Vec<_> = self.assets.iter().map(names).collect();
        let path = |b: &Binding| b.link.as_ref().map_or(NONE, |link| link.path.len());
        let links: Vec<_> = self.bindings.iter().map(path).collect();
        let payloads = match self.binary.present() {
            true => self.binary.pool(),
            false => self.raw.payloads(),
        };
        let (records, mut out) = (self.binary.lengths(), [0; 2]);
        blood::native_sources_size(self.form(), &names, &links, &records, &payloads, &mut out);
        out
    }
    pub fn header_bytes(&self) -> u64 {
        self.sizes()[0]
    }
    pub fn extra_nonpixel_retained(&self) -> u64 {
        self.sizes()[1]
    }
    pub fn encode(
        &self,
        out: &mut dyn NativeSink,
        bound: u64,
        job: JobContext<'_>,
    ) -> Result<(), String> {
        if self.assets.is_empty() {
            return Ok(());
        }
        let advanced = self.advanced();
        let form = u32::from(self.owner_depth == 8) | u32::from(self.binary.present()) << 1;
        let head = |fields| blood::native_sources_head(self.assets.len(), form, fields);
        put(out, head, &[], bound, job)?;
        for (index, asset) in self.assets.iter().enumerate() {
            job.check()?;
            put_asset_header(out, asset, advanced, bound, job)?;
            match &asset.pixels {
                SourcePixels::Rgba16(image) => put_native_png(out, image, bound, job)?,
                SourcePixels::Rgba32F(image) => {
                    crate::float_native::put_samples(out, image, bound, job)?
                }
                SourcePixels::Rgba8 { pixels, .. } => {
                    // Offered to the tile pool's skeleton sink as tiles
                    // first (13C), else the record streamed row by row.
                    let taken = match pixels.tile_plane() {
                        Some(plane) => out.raster(RasterRef::Rgba8SourcePng(plane))?,
                        None => false,
                    };
                    if !taken {
                        let mut rows =
                            crate::drdc::rgba_rows(|y| pixels.row_segments(y, 0, u32::MAX));
                        put_source_png8(out, pixels.dimensions(), &mut rows, job)?;
                    }
                    if out.position() > bound {
                        return Err("embedded source encoding exceeds admitted byte bound".into());
                    }
                }
            }
            if !self.binary.present() {
                self.raw.encode_record(index, out, bound, job)?;
            }
        }
        put_bindings(out, &self.bindings, advanced, bound, job)?;
        if self.binary.present() {
            self.binary.encode(out, bound, job)
        } else {
            self.raw.encode_payloads(out, bound, job)
        }
    }
}
impl PendingSources<'_> {
    /// The largest asset's `(banded, whole)` decode figures: a 16-bit
    /// asset decodes through the banded reader; an 8-bit one counts as a
    /// whole decode in both slots, an over-count the typed plan keeps since
    /// `decode_assets` decodes the writer's form by rows (13C-2b). A
    /// 32-bit float master decodes row by row straight into tiles
    /// (`float_native::decode_raster`) and adds nothing to either figure;
    /// the reopen charges it as a float raster. `cap` is the reading
    /// format's decoded cap ([`source_plane_capacity`]).
    pub fn inspect_pixels(&self, total: &mut u64, cap: u64) -> Result<(u64, u64), String> {
        let (mut banded, mut whole) = (0, 0);
        for asset in &self.assets {
            source_plane_capacity(asset.dimensions, asset.depth, total, cap)?;
            if asset.depth == 32 {
                if asset.png.len()
                    != pixel_count(asset.dimensions.0, asset.dimensions.1)? as u64 * 16
                {
                    return Err(
                        "float native raster byte length differs from its dimensions".into(),
                    );
                }
                continue;
            }
            if asset.depth == 16 {
                if inspect_native_payload(&asset.png)? != asset.dimensions {
                    return Err("embedded source dimensions differ from its PNG".into());
                }
            } else {
                let decoder = PngDecoder::with_limits(asset.png.reader(), image::Limits::default())
                    .map_err(|e| format!("failed to inspect embedded source PNG: {e}"))?;
                if decoder.dimensions() != asset.dimensions
                    || decoder.color_type() != image::ColorType::Rgba8
                {
                    return Err(
                        "embedded source must preserve its declared RGBA8 dimensions and depth"
                            .into(),
                    );
                }
                if image::Limits::default()
                    .max_alloc
                    .is_some_and(|cap| decoder.total_bytes() > cap)
                {
                    return Err("embedded source exceeds decoder allocation limit".into());
                }
            }
            // The established RGBA16 codec estimate safely covers the smaller
            // RGBA8 decoder as well; encoded bounds and retained bytes use the
            // actual original precision, not a promoted surrogate.
            let decode = native_png_decode_scratch(asset.dimensions)?;
            whole = whole.max(decode);
            banded = banded.max(if asset.depth == 16 {
                native_png_band_scratch(asset.dimensions)?
            } else {
                decode
            });
        }
        Ok((banded, whole))
    }
    /// Each asset's camera original and attachment, copied out of the file.
    pub fn originals(
        &self,
        job: JobContext<'_>,
    ) -> Result<Vec<super::binary::MaterializedAttachments>, String> {
        let raw = self.raw.materialize(job)?;
        let binary = self.binary.materialize(job)?;
        let of = |index| {
            let (original, attachment): super::binary::MaterializedAttachments =
                binary.get(index).cloned().unwrap_or_default();
            (
                original.or_else(|| raw.get(index).cloned().flatten()),
                attachment,
            )
        };
        Ok((0..self.assets.len()).map(of).collect())
    }
    pub fn decode_assets(
        &self,
        profiles: Vec<Arc<IccProfile>>,
        job: JobContext<'_>,
    ) -> Result<(Vec<Arc<SourceAsset>>, Vec<Binding>), String> {
        let originals = self.originals(job)?;
        let assets = self
            .assets
            .iter()
            .zip(profiles)
            .enumerate()
            .map(|(index, (pending, profile))| {
                job.check()?;
                let pixels = if pending.depth == 32 {
                    SourcePixels::Rgba32F(Box::new(crate::float_native::decode_raster(
                        &pending.png,
                        pending.dimensions,
                        profile,
                        job,
                    )?))
                } else if pending.depth == 16 {
                    SourcePixels::Rgba16(decode_native_png(
                        &pending.png,
                        pending.dimensions,
                        profile,
                        job,
                    )?)
                } else if let Some(form) = crate::png_rows8_read::writer_form(&pending.png, 4, job)
                    .map_err(|e| format!("failed to decode embedded source: {e}"))?
                {
                    // The writer's form decodes by rows into tiles (13C-2b,
                    // `png_rows8_read`); preflight bounded it by `pixel_count`.
                    let plane = crate::png_rows8_read::decode_rgba8(
                        &pending.png,
                        form,
                        pending.dimensions,
                        job,
                    )
                    .map_err(|e| format!("failed to decode embedded source: {e}"))?;
                    SourcePixels::Rgba8 {
                        pixels: crate::layer_raster::LayerRaster::from_tile_plane(plane),
                        profile,
                    }
                } else {
                    // Any other stored PNG decodes whole: a slice as it always
                    // did, a file span through the same PNG decoder over its
                    // section (`native_stream`).
                    let decoded = match pending.png {
                        Payload::Bytes(bytes) => {
                            image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
                        }
                        Payload::File { .. } => {
                            image::load(pending.png.reader(), image::ImageFormat::Png)
                        }
                    };
                    let pixels = decoded
                        .map_err(|e| format!("failed to decode embedded source: {e}"))?
                        .into_rgba8();
                    job.check()?;
                    if pixels.dimensions() != pending.dimensions {
                        return Err("embedded source dimensions changed after preflight".into());
                    }
                    SourcePixels::Rgba8 {
                        pixels: crate::layer_raster::LayerRaster::unseeded(pixels.into()),
                        profile,
                    }
                };
                Ok(Arc::new(SourceAsset {
                    id: pending.id.into(),
                    revision_id: pending.revision_id.into(),
                    pixels,
                    raw: originals[index].0.clone(),
                    attachment: originals[index].1.clone(),
                    profile_refusal: pending.profile_refusal.map(Into::into),
                }))
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok((assets, self.materialize_bindings()))
    }
}
