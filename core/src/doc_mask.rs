//! Independent raw mask storage and nondestructive mask properties.
//!
//! A mask owns a canvas offset and dimensions independently of layer pixels.
//! Density is `1 - density * (1 - coverage)`; feather is the existing scalar
//! Gaussian's radius, using style_render's bounded multiresolution evaluation.
//! The raw plane is never changed by either property. A one-entry cache pins
//! only derived coverage, is keyed by a Weak raw plane plus feather, and does
//! expensive work outside its mutex. Cloned documents can render concurrently.
//! A cancelled derivation (`derived_with_job`, Phase 13A-5a) writes no cache
//! entry: only a completed plane is ever cached.
//!
//! Raw outside coverage is explicitly0/255, default0, including typed masks; feather evaluates the
//! finite complement for outside255 through the shared blur. Mask/style/content caches key that
//! background, and geometric sampling retains it. Two bounded per-mask caches hold feathered raw
//! coverage and pixel-aligned effective coverage; their mutexes never cover rendering work, and
//! resource reporting/eviction includes both. Native v10 stores the earlier byte properties,
//! migrating v1–9 with linked/density1/feather0 defaults. Finite raw scalar edits retain the
//! outside default.
//!
//! Since 13B-4 the raw plane is a tiled `GrayRaster`, and every reader here answers one too: an
//! unfeathered, density-1 mask aligned with its layer (the common case) is the raw raster itself,
//! read in place by the compositor one row span at a time (`GrayRaster::row`), so a projection
//! copies no plane and caches nothing for it; a feathered, density-scaled or misaligned mask is a
//! contiguous plane built once, adopted by `GrayRaster::shared` and held by the two caches above,
//! which key on the raw raster's identity (`GrayRasterKey`).
//!
//! Since 13B-6 each cache entry holds a `cache_registry::Ticket` and the process-wide registry
//! holds the plane, bounded in bytes with every other resident cache; an entry whose plane was
//! evicted is a miss and is rebuilt, and readers keep the clone they were handed.

use std::sync::{Arc, Mutex};

use crate::blood;
use crate::cache_registry::{retain, CacheClass, Ticket};
use crate::doc::{saturating_i32, DrDocument, Geometry, GrayRaster, Layer, LayerKind};
use crate::doc_lock::EditKind;
use crate::doc_transform::{transform_gray, Affine};
use crate::gray_raster::GrayRasterKey;
use crate::job_control::JobContext;
use crate::pixels::{FilterType, GrayImage, Luma, RgbaImage};
use crate::style_render::blur_plane_with_job;

/// Shared density arithmetic in the caller's scalar range. Byte callers round
/// only after this operation; typed effective coverage remains normalized f32.
pub(crate) fn density_coverage(coverage: f32, density: f32, maximum: f32) -> f32 {
    if density == 1.0 {
        coverage.clamp(0.0, maximum)
    } else {
        (maximum - density * (maximum - coverage)).clamp(0.0, maximum)
    }
}

#[derive(Clone)]
pub struct MaskProperties {
    pub offset: (i32, i32),
    pub linked: bool,
    pub density: f32,
    pub feather: f32,
    /// Raw coverage outside the stored rectangle; currently the PSD endpoints 0/255.
    pub outside_coverage: u8,
    caches: Arc<MaskCaches>,
    /// Nothing: where the second memo had an `Arc` of its own. A typed record holds one of these, and its plans count the record's size.
    _counted: usize,
}

const _: () = assert!(size_of::<MaskProperties>() == 40);

/// The memos of a mask's planes, which every state of the document that holds the mask shares.
#[derive(Default)]
pub(crate) struct MaskCaches {
    derived: Mutex<Option<DerivedMask>>,
    aligned: Mutex<Option<AlignedMask>>,
}

struct AlignedMask {
    raw: GrayRasterKey,
    shape: ((i64, i64), (u32, u32), u32, u32, u8),
    plane: Ticket<GrayRaster>,
}

#[derive(Clone)]
struct DerivedMask {
    raw: GrayRasterKey,
    feather: f32,
    outside_coverage: u8,
    plane: Ticket<GrayRaster>,
    pad: u32,
}

/// `plane` registered as a mask cache entry of `class`, sized by the
/// report's own walk (`GrayRaster::record_cache_resources`). Called outside
/// the cache's lock.
fn registered(class: CacheClass, plane: &GrayRaster) -> Ticket<GrayRaster> {
    let mut inventory = crate::resources::Inventory::default();
    plane.record_cache_resources(&mut inventory);
    retain(class, &Arc::new(plane.clone()), inventory.cache_bytes())
}

/// [`MaskProperties::told`]'s values: offset, linked, density, feather, outside coverage.
pub(crate) type MaskValues = ((i32, i32), bool, f32, f32, u8);

impl PartialEq for MaskProperties {
    fn eq(&self, other: &Self) -> bool {
        self.offset == other.offset
            && self.linked == other.linked
            && self.density == other.density
            && self.feather == other.feather
            && self.outside_coverage == other.outside_coverage
    }
}

impl Default for MaskProperties {
    fn default() -> Self {
        Self::at((0, 0))
    }
}

impl MaskProperties {
    /// What a stored code shows through the density, rounded to a byte.
    pub(crate) fn shown(&self, coverage: u8) -> u8 {
        density_coverage(f32::from(coverage), self.density, 255.0).round() as u8
    }

    pub fn at(offset: (i32, i32)) -> Self {
        Self {
            offset,
            linked: true,
            density: 1.0,
            feather: 0.0,
            outside_coverage: 0,
            caches: Arc::default(),
            _counted: 0,
        }
    }

    /// The values in their order of declaration, and the memos (`doc_block`).
    pub(crate) fn told(&self) -> (MaskValues, &Arc<MaskCaches>) {
        let Self {
            offset,
            linked,
            density,
            feather,
            outside_coverage,
            caches,
            _counted: _,
        } = self;
        let values = (*offset, *linked, *density, *feather, *outside_coverage);
        (values, caches)
    }

    /// What [`Self::told`] told.
    pub(crate) fn from_told(values: MaskValues, caches: Arc<MaskCaches>) -> Self {
        let (offset, linked, density, feather, outside_coverage) = values;
        Self {
            offset,
            linked,
            density,
            feather,
            outside_coverage,
            caches,
            _counted: 0,
        }
    }

    /// Whether every value the projection reads is the same, bit for bit —
    /// the scrub cache's key (`doc_scrub`). The destructure names every field,
    /// so a new property breaks the build here until it is compared or
    /// declared unread; the caches are memos of these values, not values.
    pub(crate) fn same_values(&self, other: &Self) -> bool {
        let Self {
            offset,
            linked,
            density,
            feather,
            outside_coverage,
            caches: _,
            _counted: _,
        } = self;
        *offset == other.offset
            && *linked == other.linked
            && density.to_bits() == other.density.to_bits()
            && feather.to_bits() == other.feather.to_bits()
            && *outside_coverage == other.outside_coverage
    }

    /// Whether a mask of `dimensions` may have these (`blood/doc_mask.blood`).
    pub(crate) fn valid(&self, (w, h): (u32, u32)) -> bool {
        let mut valid = false;
        let outside = self.outside_coverage.into();
        blood::mask_valid(self.density, self.feather, outside, w, h, &mut valid);
        valid
    }

    pub(crate) fn sigma(&self) -> f32 {
        let mut sigma = 0.0;
        blood::mask_sigma(self.feather, &mut sigma);
        sigma
    }

    /// A mask's width and height with the pad its feather needs on each side, and the pad.
    pub(crate) fn padded_dimensions(&self, (w, h): (u32, u32)) -> Option<(u32, u32, u32)> {
        let (mut padded, mut found) = ([0; 3], false);
        blood::mask_padded(self.feather, w, h, &mut padded, &mut found);
        found.then_some(padded.into())
    }

    pub(crate) fn scratch_bytes(&self, dims: (u32, u32)) -> u64 {
        self.padded_dimensions(dims).map_or(u64::MAX, |(w, h, _)| {
            u64::from(w).saturating_mul(u64::from(h)).saturating_mul(12)
        })
    }

    /// The feather blur's WORK over the padded plane of a `dims` raw mask —
    /// the typed `PrecisionMask::plan` figure without its cap or refusal
    /// (Phase 13A-5b-iii-b-2, the byte regional plan's mask term): 0 unfeathered
    /// or past `padded_dimensions`, else `plane_blur::float_work` plus, at
    /// outside coverage 255, two passes over the padded plane. Saturating.
    pub(crate) fn work_units(&self, dims: (u32, u32)) -> u64 {
        if self.feather == 0.0 {
            return 0;
        }
        let Some((pw, ph, _)) = self.padded_dimensions(dims) else {
            return 0;
        };
        let outside = if self.outside_coverage == 255 {
            u64::from(pw)
                .saturating_mul(u64::from(ph))
                .saturating_mul(2)
        } else {
            0
        };
        crate::plane_blur::float_work(pw, ph, self.sigma()).saturating_add(outside)
    }

    pub(crate) fn cached_planes(&self) -> Vec<GrayRaster> {
        let raw = self
            .caches
            .derived
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|c| c.plane.peek());
        let aligned = self
            .caches
            .aligned
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|c| c.plane.peek());
        raw.into_iter()
            .chain(aligned)
            .map(|plane| (*plane).clone())
            .collect()
    }

    pub(crate) fn clear_cache(&self) {
        let MaskCaches { derived, aligned } = &*self.caches;
        derived.lock().unwrap_or_else(|e| e.into_inner()).take();
        aligned.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    /// The derived (feathered) coverage of `raw` and its pad, polling `job`
    /// inside the feather blur; an `Err` writes no cache entry (Phase
    /// 13A-5a). Unfeathered, it is `raw` itself (a clone: no copy).
    pub(crate) fn derived_with_job(
        &self,
        raw: &GrayRaster,
        job: JobContext<'_>,
    ) -> Result<(GrayRaster, u32), String> {
        if self.feather == 0.0 {
            return Ok((raw.clone(), 0));
        }
        {
            let cache = self
                .caches
                .derived
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some((plane, pad)) = cache
                .as_ref()
                .filter(|c| {
                    c.feather == self.feather
                        && c.outside_coverage == self.outside_coverage
                        && c.raw.names(raw)
                })
                .and_then(|c| Some((c.plane.get()?, c.pad)))
            {
                return Ok(((*plane).clone(), pad));
            }
        }
        // All public mutation and native preflight paths validate this bound.
        // Invalid hand-built internal state retains raw coverage defensively.
        let Some((w, h, pad)) = self.padded_dimensions(raw.dimensions()) else {
            return Ok((raw.clone(), 0));
        };
        let mut plane = GrayImage::from_pixel(w, h, Luma([self.outside_coverage]));
        // The raw plane pasted at (pad, pad), row run by row run: the
        // `pixels::replace` it replaced, unpolled as that was.
        {
            let (rw, rh) = raw.dimensions();
            let stride = w as usize;
            let dst: &mut [u8] = plane.samples_mut();
            for y in 0..rh {
                let at = (y + pad) as usize * stride + pad as usize;
                for (x, run) in raw.row_segments(y, 0, rw) {
                    let start = at + x as usize;
                    dst[start..start + run.len()].copy_from_slice(run);
                }
            }
        }
        // Evaluate the finite deviation as hidden coverage when the background
        // is white. The shared multiresolution blur zero-extends its workspace;
        // complementing avoids a dark seam at that workspace's outer edge.
        if self.outside_coverage == 255 {
            for value in plane.samples_mut() {
                *value = 255 - *value;
            }
        }
        blur_plane_with_job(plane.samples_mut(), w, h, self.sigma(), job)?;
        if self.outside_coverage == 255 {
            for value in plane.samples_mut() {
                *value = 255 - *value;
            }
        }
        let plane = GrayRaster::shared(Arc::new(plane));
        let ticket = registered(CacheClass::MaskDerived, &plane);
        *self
            .caches
            .derived
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(DerivedMask {
            raw: raw.key(),
            feather: self.feather,
            outside_coverage: self.outside_coverage,
            plane: ticket,
            pad,
        });
        Ok((plane, pad))
    }
}

impl Layer {
    /// One aligned effective plane is reused by raster compositing tiles and
    /// styles. Keys contain raw identity and every effective shape input;
    /// moving linked pixels+mask together therefore reuses its coverage. An
    /// unfeathered, density-1 mask aligned with the pixels is the raw raster
    /// itself, read in place (no copy, no cache entry).
    pub(crate) fn aligned_mask(&self) -> Option<GrayRaster> {
        self.aligned_mask_with_job(JobContext::NONE)
            .expect("uncancellable mask alignment")
    }

    /// [`Self::aligned_mask`] polling `job` inside the feather blur and at
    /// every row of the crop (Phase 13A-5b-ii-a, the crop's rows 13A-5b-ii-b);
    /// the same plane. The aligned cache is
    /// stored only after the rect returns `Ok`, so a cancel caches nothing.
    pub(crate) fn aligned_mask_with_job(
        &self,
        job: JobContext<'_>,
    ) -> Result<Option<GrayRaster>, String> {
        let Some(raw) = self.mask.as_ref() else {
            return Ok(None);
        };
        let p = &self.mask_properties;
        let dimensions = self.pixels.dimensions();
        if p.feather == 0.0
            && p.density == 1.0
            && p.offset == self.offset
            && raw.dimensions() == dimensions
        {
            return Ok(Some(raw.clone()));
        }
        let shape = (
            (
                i64::from(p.offset.0) - i64::from(self.offset.0),
                i64::from(p.offset.1) - i64::from(self.offset.1),
            ),
            dimensions,
            p.density.to_bits(),
            p.feather.to_bits(),
            p.outside_coverage,
        );
        {
            let cache = p.caches.aligned.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(plane) = cache
                .as_ref()
                .filter(|c| c.shape == shape && c.raw.names(raw))
                .and_then(|c| c.plane.get())
            {
                return Ok(Some((*plane).clone()));
            }
        }
        let Some(plane) =
            self.effective_mask_rect_with_job(self.offset, dimensions.0, dimensions.1, job)?
        else {
            return Ok(None);
        };
        let ticket = registered(CacheClass::MaskAligned, &plane);
        *p.caches.aligned.lock().unwrap_or_else(|e| e.into_inner()) = Some(AlignedMask {
            raw: raw.key(),
            shape,
            plane: ticket,
        });
        Ok(Some(plane))
    }

    /// [`Self::active_mask`]'s rule over [`Self::aligned_mask_with_job`]:
    /// `Ok(None)` unless the mask is enabled (Phase 13A-5b-ii-a). The caller
    /// passes `checkpoints_only`.
    pub(crate) fn active_mask_with_job(
        &self,
        job: JobContext<'_>,
    ) -> Result<Option<GrayRaster>, String> {
        if !self.mask_enabled {
            return Ok(None);
        }
        self.aligned_mask_with_job(job)
    }

    /// Whether this layer has an enabled mask that can show past the layer's
    /// own rectangle: its outside coverage is 255, or its stored plane reaches
    /// out there (painted after the canvas grew, or made from a selection). An
    /// ADJUSTMENT layer then covers what the mask shows
    /// (`composite_layer.blood`'s `weights`, `composite_region.blood`'s
    /// `adjusted`, `style_adjustment::shape_layer`); a raster has no pixels there.
    pub(crate) fn mask_reaches_outside(&self) -> bool {
        let Some(mask) = self.mask.as_ref().filter(|_| self.mask_enabled) else {
            return false;
        };
        let end = |at: i32, size: u32| i64::from(at) + i64::from(size);
        let (at, (w, h)) = (self.mask_properties.offset, mask.dimensions());
        let (own, (lw, lh)) = (self.offset, self.pixels.dimensions());
        self.mask_properties.outside_coverage == 255
            || at.0 < own.0
            || at.1 < own.1
            || end(at.0, w) > end(own.0, lw)
            || end(at.1, h) > end(own.1, lh)
    }

    /// Effective coverage aligned to any canvas rectangle. Ignores the enabled
    /// flag so Apply Mask and mask editing previews can inspect disabled masks.
    pub(crate) fn effective_mask_rect(
        &self,
        origin: (i32, i32),
        w: u32,
        h: u32,
    ) -> Option<GrayRaster> {
        self.effective_mask_rect_with_job(origin, w, h, JobContext::NONE)
            .expect("uncancellable context")
    }

    /// [`Self::effective_mask_rect`] polling `job` inside the feather blur
    /// (`MaskProperties::derived_with_job`, Phase 13A-5b-ii-a) and at the head
    /// of every row of the crop (Phase 13A-5b-ii-b); the same coverage, in the
    /// same row-major order. A rect that IS the raw plane (unfeathered,
    /// density 1, same origin and size) answers the raw raster itself; any
    /// other answers the crop, adopted without a second copy.
    pub(crate) fn effective_mask_rect_with_job(
        &self,
        origin: (i32, i32),
        w: u32,
        h: u32,
        job: JobContext<'_>,
    ) -> Result<Option<GrayRaster>, String> {
        let Some(raw) = self.mask.as_ref() else {
            return Ok(None);
        };
        let p = &self.mask_properties;
        if p.feather == 0.0 && p.density == 1.0 && p.offset == origin && raw.dimensions() == (w, h)
        {
            return Ok(Some(raw.clone()));
        }
        let (plane, pad) = p.derived_with_job(raw, job)?;
        let mut crop = Vec::with_capacity(w as usize * h as usize);
        for y in 0..h {
            job.check()?;
            for x in 0..w {
                crop.push(self.effective_coverage_at(
                    &plane,
                    pad,
                    i64::from(origin.0) + i64::from(x),
                    i64::from(origin.1) + i64::from(y),
                ));
            }
        }
        let crop = GrayImage::from_raw(w, h, crop)
            .ok_or_else(|| "internal error: mask crop size".to_string())?;
        Ok(Some(GrayRaster::shared(Arc::new(crop))))
    }

    /// The per-sample body of [`Self::effective_mask_rect`]: the derived
    /// plane (`MaskProperties::derived_with_job` — the raw plane with pad 0 when
    /// feather is 0) read at canvas (`canvas_x`, `canvas_y`) through the
    /// mask's offset and pad, `outside_coverage` beyond it, then density,
    /// rounded to a byte. The regional compositor's copy over a run is
    /// `composite_region.blood`'s `cover`.
    pub(crate) fn effective_coverage_at(
        &self,
        plane: &GrayRaster,
        pad: u32,
        canvas_x: i64,
        canvas_y: i64,
    ) -> u8 {
        let p = &self.mask_properties;
        let mx = canvas_x - i64::from(p.offset.0) + i64::from(pad);
        let my = canvas_y - i64::from(p.offset.1) + i64::from(pad);
        let coverage =
            if mx >= 0 && my >= 0 && mx <= i64::from(u32::MAX) && my <= i64::from(u32::MAX) {
                plane
                    .sample_at(mx as u32, my as u32)
                    .unwrap_or(p.outside_coverage)
            } else {
                p.outside_coverage
            };
        p.shown(coverage)
    }

    pub(crate) fn translate_mask(&mut self, dx: i64, dy: i64) {
        if self.mask.is_some() {
            self.mask_properties.offset = (
                saturating_i32(i64::from(self.mask_properties.offset.0) + dx),
                saturating_i32(i64::from(self.mask_properties.offset.1) + dy),
            );
            if self.kind == LayerKind::Group {
                self.offset = self.mask_properties.offset;
            }
        }
    }

    pub(crate) fn affine_mask(&mut self, m: Affine, filter: FilterType) -> Option<()> {
        self.affine_mask_with_job(m, filter, JobContext::NONE)
            .ok()
            .flatten()
    }

    /// [`Self::affine_mask`] polling `job` through the resample: refusals
    /// stay `Ok(None)`, `Err` is only the cancel, and nothing is written
    /// before the resample returns.
    pub(crate) fn affine_mask_with_job(
        &mut self,
        m: Affine,
        filter: FilterType,
        job: JobContext<'_>,
    ) -> Result<Option<()>, String> {
        let Some(raw) = &self.mask else {
            return Ok(Some(()));
        };
        let Some(dest) = crate::doc_transform::transformed_plane_bounds(
            raw.dimensions(),
            self.mask_properties.offset,
            &m,
        ) else {
            return Ok(None);
        };
        if !self.mask_properties.valid((dest.2, dest.3)) {
            return Ok(None);
        }
        let Some((mask, offset)) = transform_gray(
            raw,
            self.mask_properties.offset,
            m,
            filter,
            self.mask_properties.outside_coverage,
            job,
        )?
        else {
            return Ok(None);
        };
        if !self.mask_properties.valid(mask.dimensions()) {
            return Ok(None);
        }
        self.mask = Some(mask);
        self.mask_properties.offset = offset;
        if self.kind == LayerKind::Group {
            self.offset = offset;
        }
        Ok(Some(()))
    }

    /// `None` only when the plane's transient copy cannot be allocated.
    pub(crate) fn geometry_mask(&mut self, geom: Geometry, cw: u32, ch: u32) -> Option<()> {
        let Some(mask) = &self.mask else {
            return Some(());
        };
        let (x, y) = self.mask_properties.offset;
        let (w, h) = mask.dimensions();
        let (x, y, w, h) = (i64::from(x), i64::from(y), i64::from(w), i64::from(h));
        let offset = match geom {
            Geometry::Rotate90 => (i64::from(ch) - y - h, x),
            Geometry::Rotate180 => (i64::from(cw) - x - w, i64::from(ch) - y - h),
            Geometry::Rotate270 => (y, i64::from(cw) - x - w),
            Geometry::FlipH => (i64::from(cw) - x - w, y),
            Geometry::FlipV => (x, i64::from(ch) - y - h),
        };
        // One transient copy of the plane (the resample-input rule).
        let image = mask.to_image().ok()?;
        self.mask = Some(GrayRaster::new(geom.apply(&image)));
        self.mask_properties.offset = (saturating_i32(offset.0), saturating_i32(offset.1));
        if self.kind == LayerKind::Group {
            self.offset = self.mask_properties.offset;
        }
        Some(())
    }

    pub(crate) fn resize_mask(&mut self, fx: f64, fy: f64, filter: FilterType) -> Option<()> {
        let Some(raw) = &self.mask else {
            return Some(());
        };
        let dims = (
            ((f64::from(raw.width()) * fx).round() as u32).max(1),
            ((f64::from(raw.height()) * fy).round() as u32).max(1),
        );
        if !self.mask_properties.valid(dims) {
            return None;
        }
        let image = raw.to_image().ok()?;
        self.mask = Some(GrayRaster::new(crate::codecs_picture::resize(
            &image, dims.0, dims.1, filter,
        )));
        self.mask_properties.offset = (
            saturating_i32((f64::from(self.mask_properties.offset.0) * fx).round() as i64),
            saturating_i32((f64::from(self.mask_properties.offset.1) * fy).round() as i64),
        );
        if self.kind == LayerKind::Group {
            self.offset = self.mask_properties.offset;
        }
        Some(())
    }
}

impl DrDocument {
    pub(crate) fn mask_transform_fits(&self, idx: usize, m: &Affine) -> bool {
        let Some(layer) = self.layers.get(idx) else {
            return false;
        };
        let Some(raw) = &layer.mask else {
            return true;
        };
        let Some(dest) = crate::doc_transform::transformed_plane_bounds(
            raw.dimensions(),
            layer.mask_properties.offset,
            m,
        ) else {
            return false;
        };
        layer.mask_properties.valid((dest.2, dest.3))
            && self.native_masks_fit_dimensions(self.layers.iter().enumerate().filter_map(
                |(i, l)| {
                    l.mask.as_ref().map(|mask| {
                        if i == idx {
                            (dest.2, dest.3)
                        } else {
                            mask.dimensions()
                        }
                    })
                },
            ))
    }

    /// Sets nondestructive properties; None for missing/locked mask, invalid
    /// finite range or padded extent, or a no-op. Does not move the mask when
    /// linking: its current displacement relative to pixels is retained.
    pub fn set_mask_properties(
        &self,
        idx: usize,
        linked: bool,
        density: f32,
        feather: f32,
    ) -> Option<Self> {
        self.under_locks(idx, EditKind::Mask, |doc| {
            let layer = doc.layers.get(idx)?;
            let mut properties = layer.mask_properties.clone();
            properties.linked = linked;
            properties.density = density;
            properties.feather = feather;
            if properties == layer.mask_properties
                || !properties.valid(layer.mask.as_ref()?.dimensions())
            {
                return None;
            }
            let mut out = doc.clone();
            out.layers[idx].mask_properties = properties;
            Some(out)
        })
    }

    /// Resamples only raw mask coverage in canvas coordinates, retaining
    /// independent bounds. Integer translations are lossless offset changes.
    /// Position/pixel locks protect content; only Lock All protects masks.
    pub fn transform_mask(&self, idx: usize, m: Affine, filter: FilterType) -> Option<Self> {
        if m == Affine::from_array([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]) {
            return None;
        }
        self.under_locks(idx, EditKind::Mask, |doc| {
            doc.layers.get(idx)?.mask.as_ref()?;
            if !doc.mask_transform_fits(idx, &m) {
                return None;
            }
            let mut out = doc.clone();
            out.layers[idx].affine_mask(m, filter)?;
            doc.native_edit_fits(&out).then_some(out)
        })
    }

    /// Canvas-sized opaque grayscale effective coverage, including density and
    /// feather. Ignores mask-enabled for inspection; `None` for a missing
    /// layer or mask. No app path reads it; it is the mask tests' oracle.
    pub fn layer_effective_mask_image(&self, idx: usize) -> Option<RgbaImage> {
        let mask = self
            .layers
            .get(idx)?
            .effective_mask_rect((0, 0), self.width, self.height)?
            .to_image()
            .ok()?;
        crate::doc_plane::gray_image(mask.as_raw(), self.width, self.height)
    }
}
