//! The Layers panel's 8-bit SCRUB CACHE (`DrScrubCache`, `ffi_scrub.rs`): an
//! Opacity or Fill drag on one entry re-renders the same stack many times with
//! only that entry's opacity (or fill) moving, so the composite of everything
//! BELOW it is the same on every tick, and for an unstyled adjustment layer so
//! is what the adjustment moves each backdrop pixel toward. The cache keeps
//! both and a tick is one mix plus the units above, every byte equal to
//! `DrDocument::flattened_cut_with_job` of the same document (`dr_doc_flattened`).
//! Its typed twin (`precision_scrub`, 16-bit, 32-bit float and colour-mode
//! documents) shares this module's payload, share rule and registry class.
//!
//! # The plan (per render, from the document passed)
//!
//! The ordinary render, with no plane built and no count, when the cache was
//! released (below), its index is out of range, the document wants a knockout
//! Background (`style_knockout::document_wants_background`: its projection
//! snapshots after entry 0, so no slice of the walk stands alone), or the cache
//! unit is the level's first (nothing lies below it). The CACHE UNIT is the
//! top-level unit holding the index (`doc_group::top_level`, `start..=idx`),
//! stepped down to its clip base: `doc_group::composite_level_into` is a
//! sequential walk over units whose clip runs never cross an unclipped unit, so
//! the walk of `level[..u]` followed by `level[u..]` is the walk of the whole
//! level, statement for statement.
//!
//! The FAST PATH applies when the unit is a single raster entry whose meta is
//! an adjustment bound to the profile, with no style (`renders_adjustment_style`
//! is the styled path) and an unclipped unit (or none) above: the ordinary
//! composite of that entry is `doc::composite_adjustment_into`, whose
//! per-pixel body splits into `doc::adjusted_target` (a function of the
//! backdrop, the guide and the position) and `doc::mix_adjusted_target` (the
//! `k` lerp), so the targets plane (`doc::adjustment_targets`) replaces the map
//! and its guide on every tick but the first.
//!
//! # The key
//!
//! A hit needs every input of the cached planes unchanged: the unit's `start`,
//! each entry below compared by [`same_composite_inputs`] (identity of pixels,
//! mask and style; every value the projection reads), the fast path's entry
//! the same way but its opacity, and the document's canvas, profile and
//! evaluation tables (by `Arc`), its global light, the group budget and the
//! fast-path flag. The key holds clones of those entries, so the identities it
//! compares stay alive and cannot be reused by another buffer.
//!
//! # Admission and the registry
//!
//! The planes are one `cache_registry` payload ([`ScrubPlanes`], class
//! `ScrubPlanes`), held by the registry with the cache's `Ticket`, so they live
//! and die together, count in the registry's bound and the resource report
//! (`scrub_cache`), and leave at the eviction export. Admission is decided
//! BEFORE anything is built, from the exact sizes the planes will have
//! (`w·h·16` below, `w·h·12` targets; both planes are exact-sized, so the
//! registry's own walk measures the same figures): below alone past
//! [`SCRUB_SHARE_DIVISOR`]'s share of the bound is the ordinary render; below
//! and targets past it keep below only. A completed build replaces the slot and
//! counts; a cancel or error caches and counts nothing, and the tick then
//! finishes from the planes it built, never a second render.
//!
//! A key-equal miss whose ticket no longer upgrades (the registry evicted it,
//! by its bound or the eviction export) RELEASES the cache: that render and
//! every later one is ordinary. Under memory pressure the planes would
//! otherwise be rebuilt on every tick, which costs more than the ordinary
//! render.
//!
//! Purity: `render` fills this memo and never changes a result (the core's
//! Purity exception, as the edge map's).

use std::sync::Arc;

use crate::adjust::Adjustment;
use crate::cache_registry::{self, retain, CacheClass, Ticket};
use crate::doc::{DrDocument, GrayRaster, Layer, LayerKind, LayerRaster};
use crate::doc_evaluation::ByteTransfer;
use crate::doc_group::{self, RenderBudget, Unit};
use crate::icc::IccProfile;
use crate::job_control::JobContext;
use crate::pixels::RgbaImage;
use crate::resources::Inventory;
use crate::style::GlobalLight;
use crate::style_composite::{CompositeEnv, Cut};

/// The planes take at most the registry bound / 2. The other half stays for
/// the entries the tick itself renders ABOVE the cache unit (style planes,
/// derived masks, LUT tables): a payload near the whole bound would evict
/// them on insert, and their re-insert on the same tick would evict it back,
/// so every tick would rebuild everything and cost more than the ordinary
/// render it replaces.
const SCRUB_SHARE_DIVISOR: u64 = 2;

/// The bytes one below-plane pixel takes: four f32 components.
const BELOW_PIXEL_BYTES: u64 = 16;

/// The bytes one target-plane pixel takes: three f32 components.
const TARGET_PIXEL_BYTES: u64 = 12;

/// What a cache has done since it was made (`dr_scrub_cache_counts`): planes
/// built (the composite below, the adjustment's targets) and renders finished
/// from planes it already held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrubCounts {
    pub below_builds: u64,
    pub adjusted_builds: u64,
    pub reused_renders: u64,
}

/// The registry payload: the straight f32 accumulator after every unit below
/// the cache unit, and on the fast path each covered pixel's adjusted target.
pub(crate) struct ScrubPlanes {
    pub(crate) below: Vec<[f32; 4]>,
    pub(crate) targets: Option<Vec<[f32; 3]>>,
}

/// Which planes a build may make for a `pixels`-pixel canvas, decided before
/// anything is built (module doc, "Admission and the registry"): `None` when
/// the plane below alone is past [`SCRUB_SHARE_DIVISOR`]'s share of the
/// registry bound (the ordinary render), `Some(false)` for the plane below
/// only, `Some(true)` for both.
pub(crate) fn admitted_planes(pixels: u64) -> Option<bool> {
    let share = cache_registry::bound() / SCRUB_SHARE_DIVISOR;
    let below_bytes = pixels.saturating_mul(BELOW_PIXEL_BYTES);
    if below_bytes > share {
        return None;
    }
    let target_bytes = pixels.saturating_mul(TARGET_PIXEL_BYTES);
    Some(below_bytes.saturating_add(target_bytes) <= share)
}

impl ScrubPlanes {
    /// The built planes as one registry entry (class `ScrubPlanes`, sized by
    /// the report's own walk): the `Arc` the tick reads and the cache's
    /// ticket.
    pub(crate) fn retain(
        below: Vec<[f32; 4]>,
        targets: Option<Vec<[f32; 3]>>,
    ) -> (Arc<Self>, Ticket<Self>) {
        let planes = Arc::new(Self { below, targets });
        let ticket = retain(CacheClass::ScrubPlanes, &planes, planes.registry_bytes());
        (planes, ticket)
    }

    /// The planes' allocations: the report's `scrub_cache` category and the
    /// registry's size for the entry.
    fn record_resources(&self, inventory: &mut Inventory) {
        inventory.vec(&self.below, "scrub_cache", true);
        if let Some(targets) = &self.targets {
            inventory.vec(targets, "scrub_cache", true);
        }
    }

    fn registry_bytes(&self) -> u64 {
        let mut inventory = Inventory::default();
        self.record_resources(&mut inventory);
        inventory.cache_bytes()
    }
}

/// One Layers panel scrub's cache over entry `index` (module doc).
pub struct DrScrubCache {
    index: usize,
    slot: Option<Slot>,
    released: bool,
    counts: ScrubCounts,
}

struct Slot {
    key: Key,
    ticket: Ticket<ScrubPlanes>,
}

/// Every input of the cached planes (module doc, "The key").
struct Key {
    start: usize,
    below: Vec<Layer>,
    target: Option<Layer>,
    canvas: (u32, u32),
    profile: Arc<IccProfile>,
    linear_light: Option<Arc<ByteTransfer>>,
    light: GlobalLight,
    group_pixels: u64,
    fast: bool,
}

/// One render's plan: the cache unit's position in the top level and, on the
/// fast path, the unit's adjustment bound to the document's profile.
struct Plan {
    unit: usize,
    fast: Option<Adjustment>,
}

/// What a render reads its planes from.
enum Source {
    /// The planes, held or just built.
    Planes(Arc<ScrubPlanes>),
    /// The ordinary render.
    Ordinary,
}

impl Key {
    fn of(doc: &DrDocument, level: &[Unit], plan: &Plan, group_pixels: u64) -> Self {
        let unit = level[plan.unit];
        Self {
            start: unit.start,
            below: doc.layers[..unit.start].to_vec(),
            target: plan.fast.as_ref().map(|_| doc.layers[unit.idx].clone()),
            canvas: (doc.width, doc.height),
            profile: Arc::clone(&doc.profile),
            linear_light: doc.linear_light.clone(),
            light: doc.global_light,
            group_pixels,
            fast: plan.fast.is_some(),
        }
    }

    /// Whether `doc` rendered under `plan` reads exactly these planes.
    fn matches(&self, doc: &DrDocument, level: &[Unit], plan: &Plan, group_pixels: u64) -> bool {
        let unit = level[plan.unit];
        self.start == unit.start
            && self.fast == plan.fast.is_some()
            && self.group_pixels == group_pixels
            && self.canvas == (doc.width, doc.height)
            && Arc::ptr_eq(&self.profile, &doc.profile)
            && same_arc(self.linear_light.as_ref(), doc.linear_light.as_ref())
            && self.light.angle.to_bits() == doc.global_light.angle.to_bits()
            && self.light.altitude.to_bits() == doc.global_light.altitude.to_bits()
            && self.below.len() == unit.start
            && self
                .below
                .iter()
                .zip(&doc.layers[..unit.start])
                .all(|(held, now)| same_composite_inputs(held, now, false))
            && self
                .target
                .as_ref()
                .is_none_or(|held| same_composite_inputs(held, &doc.layers[unit.idx], true))
    }
}

pub(crate) fn same_arc<T>(a: Option<&Arc<T>>, b: Option<&Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

/// Whether `a` and `b` composite alike: every field the projection reads is
/// equal (pixels, mask and style by identity), and `opacity` too unless
/// `ignore_opacity`. The destructure names every field with no rest pattern,
/// so a new `Layer` field breaks the build here until it is compared or
/// declared unread. Unread by the projection: the name, the locks, the link,
/// the panel's open flag, the label, and the retained source, warp binding and
/// generated variations (each describes how the pixels were made, which the
/// pixels' identity already covers).
fn same_composite_inputs(a: &Layer, b: &Layer, ignore_opacity: bool) -> bool {
    let Layer {
        id,
        retained_source: _,
        warp: _,
        generated: _,
        pixels,
        offset,
        name: _,
        opacity,
        blend,
        visible,
        mask,
        mask_enabled,
        mask_properties,
        meta,
        clipped,
        style,
        kind,
        depth,
        locks: _,
        link: _,
        open: _,
        label: _,
        reference,
    } = a;
    let same_mask = match (mask, &b.mask) {
        (None, None) => true,
        (Some(x), Some(y)) => GrayRaster::ptr_eq(x, y),
        _ => false,
    };
    *id == b.id
        && LayerRaster::ptr_eq(pixels, &b.pixels)
        && *offset == b.offset
        && (ignore_opacity || opacity.to_bits() == b.opacity.to_bits())
        && *blend == b.blend
        && *visible == b.visible
        && same_mask
        && *mask_enabled == b.mask_enabled
        && mask_properties.same_values(&b.mask_properties)
        && *meta == b.meta
        && *clipped == b.clipped
        && same_arc(style.as_ref(), b.style.as_ref())
        && *kind == b.kind
        && *depth == b.depth
        && *reference == b.reference
}

impl DrScrubCache {
    /// A cache over entry `index` of `doc`, holding no planes yet; `None` for
    /// an index past the stack.
    pub fn new(doc: &DrDocument, index: usize) -> Option<Self> {
        (index < doc.layers.len()).then_some(Self {
            index,
            slot: None,
            released: false,
            counts: ScrubCounts::default(),
        })
    }

    /// What the cache has built and reused so far.
    pub fn counts(&self) -> ScrubCounts {
        self.counts
    }

    /// The module doc's plan, or `None` for the ordinary render.
    fn plan(&self, doc: &DrDocument, level: &[Unit]) -> Option<Plan> {
        if self.released || self.index >= doc.layers.len() {
            return None;
        }
        if crate::style_knockout::document_wants_background(&doc.layers) {
            return None;
        }
        let mut u = level
            .iter()
            .position(|unit| (unit.start..=unit.idx).contains(&self.index))?;
        while u > 0 && doc.layers[level[u].idx].clipped {
            u -= 1;
        }
        if u == 0 {
            return None;
        }
        let unit = level[u];
        let entry = &doc.layers[unit.idx];
        let above_unclipped = level
            .get(u + 1)
            .is_none_or(|next| !doc.layers[next.idx].clipped);
        let fast = if unit.start == unit.idx
            && entry.kind == LayerKind::Raster
            && above_unclipped
            && entry.renders_adjustment_style().is_none()
        {
            entry
                .meta
                .as_deref()
                .and_then(Adjustment::from_meta)
                .and_then(|op| op.in_profile(&doc.profile).ok())
        } else {
            None
        };
        Some(Plan { unit: u, fast })
    }

    /// The held planes on a hit; on a key-equal miss whose ticket was evicted,
    /// the release (module doc); otherwise `None`, the old slot dropped.
    fn lookup(
        &mut self,
        doc: &DrDocument,
        level: &[Unit],
        plan: &Plan,
        group_pixels: u64,
    ) -> Option<Source> {
        let slot = self.slot.take()?;
        if !slot.key.matches(doc, level, plan, group_pixels) {
            return None;
        }
        match slot.ticket.get() {
            Some(planes) => {
                self.slot = Some(slot);
                Some(Source::Planes(planes))
            }
            None => {
                self.released = true;
                Some(Source::Ordinary)
            }
        }
    }

    /// The tick's render: the same bytes, errors and cancel as
    /// `doc.flattened_cut_with_job(group_pixels, Cut::NONE, job)`.
    pub(crate) fn render(
        &mut self,
        doc: &DrDocument,
        group_pixels: u64,
        job: JobContext<'_>,
    ) -> Result<RgbaImage, String> {
        let level = doc_group::top_level(&doc.layers);
        let Some(plan) = self.plan(doc, &level) else {
            return doc.flattened_cut_with_job(group_pixels, Cut::NONE, job);
        };
        let held = self.lookup(doc, &level, &plan, group_pixels);
        if let Some(Source::Ordinary) = held {
            return doc.flattened_cut_with_job(group_pixels, Cut::NONE, job);
        }
        let (w, h) = (doc.width, doc.height);
        let pixels = u64::from(w) * u64::from(h);
        let fits_targets = if held.is_none() {
            let Some(fits) = admitted_planes(pixels) else {
                return doc.flattened_cut_with_job(group_pixels, Cut::NONE, job);
            };
            fits
        } else {
            false
        };
        // `flattened_cut_with_job`'s set-up, statement for statement.
        crate::adjust_calibrated::validate_context_with_job(&doc.layers, &doc.profile, job)?;
        let transfer = doc.transfer()?;
        let colors = doc.style_colors();
        let env = CompositeEnv {
            cut: Cut::NONE,
            job,
            ..doc.composite_env(colors.as_ref(), transfer)
        };
        let budget = RenderBudget::new(group_pixels);
        let unit = level[plan.unit];
        let layer = &doc.layers[unit.idx];
        let (planes, reused) = match held {
            Some(Source::Planes(planes)) => (planes, true),
            _ => {
                let mut below = vec![[0.0f32; 4]; pixels as usize];
                doc_group::composite_level_into(
                    &mut below,
                    w,
                    h,
                    (0, 0),
                    &doc.layers,
                    &level[..plan.unit],
                    env,
                    0,
                    &budget,
                )?;
                let targets = match &plan.fast {
                    Some(adjustment) if fits_targets => Some(crate::doc::adjustment_targets(
                        &below, w, h, layer, adjustment, transfer, job,
                    )?),
                    _ => None,
                };
                let (planes, ticket) = ScrubPlanes::retain(below, targets);
                self.counts.below_builds += 1;
                if planes.targets.is_some() {
                    self.counts.adjusted_builds += 1;
                }
                self.slot = Some(Slot {
                    key: Key::of(doc, &level, &plan, group_pixels),
                    ticket,
                });
                (planes, false)
            }
        };
        let mut acc = planes.below.clone();
        let next = match &planes.targets {
            Some(targets) => {
                // The checks `composite_level_into` and `composite_layer_into`
                // make before an entry composites at all.
                let opacity = crate::opacity_byte::quantized(layer.opacity);
                if layer.visible && opacity > 0.0 {
                    crate::doc::composite_adjustment_targets_into(
                        &mut acc, w, h, layer, targets, opacity, transfer, job,
                    )?;
                }
                plan.unit + 1
            }
            None => plan.unit,
        };
        drop(planes);
        doc_group::composite_level_into(
            &mut acc,
            w,
            h,
            (0, 0),
            &doc.layers,
            &level[next..],
            env,
            0,
            &budget,
        )?;
        let image = crate::doc_evaluation::encode_projection_with_job(&acc, w, h, transfer, job)?;
        if reused {
            self.counts.reused_renders += 1;
        }
        Ok(image)
    }
}

/// The live scrub planes, process-wide (no document reaches them), into
/// `inventory` as the `scrub_cache` category, each pinned for the walk.
pub(crate) fn record_cached_resources(inventory: &mut Inventory) {
    let payloads = cache_registry::live_payloads::<ScrubPlanes>(CacheClass::ScrubPlanes);
    for planes in &payloads {
        planes.record_resources(inventory);
    }
    for planes in payloads {
        inventory.pin(planes);
    }
}

/// Drops every scrub cache's planes; each cache's next render finds its
/// ticket dead and releases (module doc).
pub(crate) fn evict_cached_resources() {
    cache_registry::evict_class(CacheClass::ScrubPlanes);
}
