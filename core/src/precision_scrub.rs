//! The Layers panel's TYPED scrub cache (`PrecisionScrubCache`,
//! `ffi_scrub.rs`): the twin of `doc_scrub` for a 16-bit, 32-bit float or
//! colour-mode document. An Opacity or Fill drag on one record re-renders the
//! same stack many times with only that record's opacity (or fill) moving, so
//! the f32 composite of everything BELOW its top-level unit is the same on
//! every tick, and for an unstyled adjustment so is what the adjustment moves
//! each backdrop pixel toward. The cache keeps both and a tick is one mix plus
//! the units above, every sample equal to `PrecisionDocument::render` of the
//! same document (`dr_precision_doc_render`). It shares `doc_scrub`'s payload
//! ([`ScrubPlanes`]), share rule ([`admitted_planes`]) and registry class.
//!
//! # The plan (per render, from the document passed)
//!
//! The ordinary render, with no plane built and no count, when the cache was
//! released (below), its index is past the records, or the document is CMYK
//! (its render is `cmyk_render`'s, with no RGB scene). The ENTRY is the
//! top-level record whose postorder span holds the index, stepped down while
//! it is clipped to its clip base (a baseless clipped bottom record is
//! ordinary). The scene is then built and admitted exactly as the ordinary
//! render builds it (`PrecisionDocument::admitted_scene`), and from there the
//! ordinary render is that scene's: when the scene's seed is not
//! `Projection { background: false }` (D5 snapshots after record 0, so no
//! slice of the walk stands alone), or when no scene layer lies below the
//! entry (`PrecisionDocument::scene_split`: the records below an unclipped
//! entry convert to exactly the scene's first layers). `render_layers` is a
//! sequential walk, so `render_layers(layers[..split])` followed by
//! `render_layers(layers[split..])` is the walk of the whole list, statement
//! for statement.
//!
//! The FAST PATH applies when the entry is visible and its scene layer is an
//! adjustment with no style (`renders_styled` is the styled path), no
//! contributing clipped member and not the Normal identity the arm skips: the
//! arm's per-pixel body splits into `adjusted_target16` (a function of the
//! backdrop, the guide and the position) and `mix_adjusted_target16` (the
//! `k` lerp), so the targets plane replaces the kernel and its guide on every
//! tick. A targets build that fails other than by a cancel keeps no targets,
//! so the unit takes the ordinary walk and answers what it answers (the
//! nonfinite refusal at an opacity above 0, the skip at 0).
//!
//! # The key
//!
//! A hit needs every input of the cached planes unchanged: the entry and the
//! split, each record below compared by [`same_record_inputs`] (identity of
//! pixels, mask plane, style and children; every value the conversion reads),
//! the fast path's record the same way but its opacity, and the scene's
//! frame, profile and linear-light tables (by `Arc`), its float flag, global
//! light and Lab grid, and the fast-path flag. The key holds clones of those
//! records, so the identities it compares stay alive and cannot be reused by
//! another buffer.
//!
//! # Admission and the registry
//!
//! As `doc_scrub`'s: decided before anything is built, from the planes' exact
//! sizes; a completed build replaces the slot and counts; a cancel or error
//! caches and counts nothing; a key-equal miss whose ticket no longer
//! upgrades RELEASES the cache, and every later render is ordinary.
//!
//! Purity: `render` fills this memo and never changes a result (the core's
//! Purity exception, as the edge map's).

use std::sync::Arc;

use crate::blend::BlendMode;
use crate::cache_registry::Ticket;
use crate::doc_scrub::{admitted_planes, same_arc, ScrubCounts, ScrubPlanes};
use crate::icc::IccProfile;
use crate::job_control::JobContext;
use crate::lab_blend::LabGrid;
use crate::precision_document::{Content, PrecisionDocument, PrecisionDocumentLayer};
use crate::precision_evaluation::TypedTransfer;
use crate::precision_image::PrecisionImage;
use crate::precision_mask::PrecisionPlane;
use crate::precision_render::{
    adjusted_target16, adjustment_guide16, mix_adjusted_target16, prepare_mask, render_layers,
    walk_adjustment16, Kind, PrecisionLayer, PrecisionScene, Progress,
};
use crate::precision_style_knockout::KnockoutSeed;
use crate::precision_style_render::StyleEnv;
use crate::style::GlobalLight;
use crate::style_composite::Cut;

/// One Layers panel scrub's cache over record `index` of a typed document
/// (module doc).
pub struct PrecisionScrubCache {
    index: usize,
    slot: Option<Slot>,
    released: bool,
    counts: ScrubCounts,
}

struct Slot {
    key: Key,
    ticket: Ticket<ScrubPlanes>,
}

/// One render's plan: the entry's top-level position, its scene layer's
/// position (the count of scene layers below it) and the fast-path flag.
struct Plan {
    entry: usize,
    split: usize,
    fast: bool,
}

/// Every input of the cached planes (module doc, "The key").
struct Key {
    entry: usize,
    split: usize,
    below: Vec<PrecisionDocumentLayer>,
    target: Option<PrecisionDocumentLayer>,
    canvas: (u32, u32),
    profile: Arc<IccProfile>,
    linear_light: Option<Arc<TypedTransfer>>,
    float: bool,
    light: GlobalLight,
    lab: Option<LabGrid>,
    fast: bool,
}

impl Key {
    fn of(doc: &PrecisionDocument, scene: &PrecisionScene, plan: &Plan) -> Self {
        Self {
            entry: plan.entry,
            split: plan.split,
            below: doc.layers[..plan.entry].to_vec(),
            target: plan.fast.then(|| doc.layers[plan.entry].clone()),
            canvas: (scene.width, scene.height),
            profile: Arc::clone(&scene.profile),
            linear_light: scene.linear_light.clone(),
            float: scene.float,
            light: scene.light,
            lab: scene.lab,
            fast: plan.fast,
        }
    }

    /// Whether `doc`, whose scene is `scene`, rendered under `plan` reads
    /// exactly these planes.
    fn matches(&self, doc: &PrecisionDocument, scene: &PrecisionScene, plan: &Plan) -> bool {
        self.entry == plan.entry
            && self.split == plan.split
            && self.fast == plan.fast
            && self.canvas == (scene.width, scene.height)
            && Arc::ptr_eq(&self.profile, &scene.profile)
            && same_arc(self.linear_light.as_ref(), scene.linear_light.as_ref())
            && self.float == scene.float
            && self.light.angle.to_bits() == scene.light.angle.to_bits()
            && self.light.altitude.to_bits() == scene.light.altitude.to_bits()
            && self.lab == scene.lab
            && self.below.len() == plan.entry
            && self
                .below
                .iter()
                .zip(&doc.layers[..plan.entry])
                .all(|(held, now)| same_record_inputs(held, now, false))
            && self
                .target
                .as_ref()
                .is_none_or(|held| same_record_inputs(held, &doc.layers[plan.entry], true))
    }
}

/// Whether `a` and `b` convert to the same render layer: every field the
/// conversion reads is equal (pixels, mask plane, style and children by
/// identity), and `opacity` too unless `ignore_opacity`. The destructure names
/// every field with no rest pattern, so a new record field breaks the build
/// here until it is compared or declared unread. Unread by the conversion:
/// the artwork description, the retained source, warp binding and generated
/// variations (each describes how the pixels were made, which the pixels'
/// identity already covers), the name, the label, the locks, the link and the
/// panel's open flag. A CMYK record never compares equal (its document never
/// plans).
fn same_record_inputs(
    a: &PrecisionDocumentLayer,
    b: &PrecisionDocumentLayer,
    ignore_opacity: bool,
) -> bool {
    let PrecisionDocumentLayer {
        id,
        description: _,
        retained_source: _,
        warp: _,
        generated: _,
        name: _,
        opacity,
        blend_mode,
        visible,
        content,
        records,
        depth,
        mask,
        clipped,
        blend_if,
        style,
        label: _,
        locks: _,
        link: _,
        open: _,
        reference,
    } = a;
    let same_mask = match (mask, &b.mask) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            PrecisionPlane::ptr_eq(&x.plane, &y.plane)
                && x.properties.same_values(&y.properties)
                && x.enabled == y.enabled
        }
        _ => false,
    };
    let same_content = match (content, &b.content) {
        (
            Content::Raster { image, offset },
            Content::Raster {
                image: other,
                offset: other_offset,
            },
        ) => PrecisionImage::ptr_eq(image, other) && offset == other_offset,
        (Content::Adjustment(x), Content::Adjustment(y)) => {
            Arc::ptr_eq(&x.kernel, &y.kernel) && Arc::ptr_eq(x.profile(), y.profile())
        }
        (Content::Group(x), Content::Group(y))
        | (Content::PassThrough(x), Content::PassThrough(y)) => Arc::ptr_eq(x, y),
        (Content::CmykRaster { .. } | Content::CmykAdjustment(_), _) => false,
        _ => false,
    };
    *id == b.id
        && (ignore_opacity || opacity.to_bits() == b.opacity.to_bits())
        && *blend_mode == b.blend_mode
        && *visible == b.visible
        && same_content
        && *records == b.records
        && *depth == b.depth
        && same_mask
        && *clipped == b.clipped
        && *blend_if == b.blend_if
        && same_arc(style.as_ref(), b.style.as_ref())
        && *reference == b.reference
}

impl PrecisionScrubCache {
    /// A cache over record `index` of `doc`, holding no planes yet; `None`
    /// for an index past the records.
    pub fn new(doc: &PrecisionDocument, index: usize) -> Option<Self> {
        (index < doc.records).then_some(Self {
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

    /// The module doc's entry, or `None` for the ordinary render before any
    /// scene is built.
    fn entry(&self, doc: &PrecisionDocument) -> Option<usize> {
        if self.released || self.index >= doc.records || doc.cmyk.is_some() {
            return None;
        }
        let mut start = 0;
        let mut entry = doc.layers.iter().position(|layer| {
            let holds = (start..start + layer.records).contains(&self.index);
            start += layer.records;
            holds
        })?;
        while entry > 0 && doc.layers[entry].clipped {
            entry -= 1;
        }
        (!doc.layers[entry].clipped).then_some(entry)
    }

    /// The module doc's plan over the admitted `scene`, or `None` for that
    /// scene's ordinary render.
    fn plan(
        doc: &PrecisionDocument,
        scene: &PrecisionScene,
        entry: usize,
    ) -> Result<Option<Plan>, String> {
        if !matches!(
            scene.knockout_seed,
            KnockoutSeed::Projection { background: false }
        ) {
            return Ok(None);
        }
        let split = doc.scene_split(entry)?;
        if split == 0 || split > scene.layers.len() {
            return Ok(None);
        }
        let fast = doc.layers[entry].visible
            && scene
                .layers
                .get(split)
                .is_some_and(|layer| match &layer.kind {
                    Kind::Adjustment(state) => {
                        !layer.renders_styled()
                            && layer.clipped_members.is_empty()
                            && !(state.kernel.is_identity()
                                && layer.blend_mode == BlendMode::Normal)
                    }
                    _ => false,
                });
        Ok(Some(Plan { entry, split, fast }))
    }

    /// The held planes on a hit; on a key-equal miss whose ticket was evicted,
    /// the release (module doc); otherwise `None`, the old slot dropped.
    fn lookup(
        &mut self,
        doc: &PrecisionDocument,
        scene: &PrecisionScene,
        plan: &Plan,
    ) -> Option<Held> {
        let slot = self.slot.take()?;
        if !slot.key.matches(doc, scene, plan) {
            return None;
        }
        match slot.ticket.get() {
            Some(planes) => {
                self.slot = Some(slot);
                Some(Held::Planes(planes))
            }
            None => {
                self.released = true;
                Some(Held::Released)
            }
        }
    }

    /// The tick's render: the same samples, errors and cancel as
    /// `doc.render_with_context(limit, other_retained, job)`.
    pub(crate) fn render(
        &mut self,
        doc: &PrecisionDocument,
        limit: u64,
        other_retained: u64,
        job: JobContext<'_>,
    ) -> Result<PrecisionImage, String> {
        let Some(entry) = self.entry(doc) else {
            return doc.render_with_context(limit, other_retained, job);
        };
        let (scene, other) = doc.admitted_scene(Cut::NONE, limit, other_retained, job)?;
        let storage = doc.render_storage();
        let Some(plan) = Self::plan(doc, &scene, entry)? else {
            return scene.render_with_context(storage, limit, other, job);
        };
        let held = match self.lookup(doc, &scene, &plan) {
            Some(Held::Released) => return scene.render_with_context(storage, limit, other, job),
            Some(Held::Planes(planes)) => Some(planes),
            None => None,
        };
        let fits_targets = if held.is_none() {
            let pixels = u64::from(scene.width) * u64::from(scene.height);
            let Some(fits) = admitted_planes(pixels) else {
                return scene.render_with_context(storage, limit, other, job);
            };
            fits
        } else {
            false
        };
        let mut reused = false;
        let image = scene.render_walked_with_context(
            storage,
            limit,
            other,
            job,
            |acc, progress, env| {
                reused = self.walk(doc, &scene, &plan, held, fits_targets, acc, progress, env)?;
                Ok(())
            },
        )?;
        if reused {
            self.counts.reused_renders += 1;
        }
        Ok(image)
    }

    /// The top-level walk through the planes: `held`'s on a hit, else built
    /// here from the scene's own walk (module doc). Answers whether the
    /// planes were reused.
    #[allow(clippy::too_many_arguments)]
    fn walk(
        &mut self,
        doc: &PrecisionDocument,
        scene: &PrecisionScene,
        plan: &Plan,
        held: Option<Arc<ScrubPlanes>>,
        fits_targets: bool,
        acc: &mut [[f32; 4]],
        progress: &mut Progress<'_>,
        env: &StyleEnv<'_>,
    ) -> Result<bool, String> {
        let dimensions = (scene.width, scene.height);
        let (planes, reused) = match held {
            Some(planes) => {
                acc.copy_from_slice(&planes.below);
                progress.job.check()?;
                (planes, true)
            }
            None => {
                render_layers(
                    &scene.layers[..plan.split],
                    dimensions,
                    scene.origin,
                    acc,
                    progress,
                    env,
                )?;
                let below = acc.to_vec();
                let targets = if plan.fast && fits_targets {
                    let layer = &scene.layers[plan.split];
                    match build_targets(layer, dimensions, scene.origin, acc, progress, env) {
                        Ok(targets) => Some(targets),
                        Err(error) if progress.job.cancelled() => return Err(error),
                        Err(_) => None,
                    }
                } else {
                    None
                };
                let (planes, ticket) = ScrubPlanes::retain(below, targets);
                self.counts.below_builds += 1;
                if planes.targets.is_some() {
                    self.counts.adjusted_builds += 1;
                }
                self.slot = Some(Slot {
                    key: Key::of(doc, scene, plan),
                    ticket,
                });
                (planes, false)
            }
        };
        let next = match &planes.targets {
            Some(targets) => {
                let layer = &scene.layers[plan.split];
                mix_targets(layer, targets, dimensions, scene.origin, acc, progress, env)?;
                plan.split + 1
            }
            None => plan.split,
        };
        drop(planes);
        render_layers(
            &scene.layers[next..],
            dimensions,
            scene.origin,
            acc,
            progress,
            env,
        )?;
        Ok(reused)
    }
}

/// What a render reads beside the scene.
enum Held {
    /// The planes the cache holds.
    Planes(Arc<ScrubPlanes>),
    /// The cache released: the ordinary render.
    Released,
}

/// The adjustment's targets over the backdrop `acc`: the arm's guide, then
/// its walk at opacity 1 with no mask writing each visited pixel's
/// `adjusted_target16`. Pixels the walk skips (alpha 0) keep `[0.0; 3]`,
/// never read: no tick visits them either.
fn build_targets(
    layer: &PrecisionLayer,
    dimensions: (u32, u32),
    origin: (i32, i32),
    acc: &mut [[f32; 4]],
    progress: &mut Progress<'_>,
    env: &StyleEnv<'_>,
) -> Result<Vec<[f32; 3]>, String> {
    let Kind::Adjustment(state) = &layer.kind else {
        return Err("internal error: a scrub target that is not an adjustment".into());
    };
    let kind = env.kind(layer.blend_mode);
    let guide_work = state.kernel.guide_work_units(dimensions.0, dimensions.1)?;
    let guide = adjustment_guide16(state, dimensions, acc, guide_work, progress, env)?;
    let mut targets = vec![[0.0f32; 3]; acc.len()];
    walk_adjustment16(
        acc,
        dimensions,
        origin,
        1.0,
        guide.as_ref(),
        None,
        progress,
        |pixel, i, g, _, xy| {
            targets[i] =
                adjusted_target16([pixel[0], pixel[1], pixel[2]], state, g, kind, env, xy)?;
            Ok(())
        },
    )?;
    Ok(targets)
}

/// `render_layers`' `Kind::Adjustment` arm on `layer` with its guide and
/// kernel replaced by the held `targets`: the loop-top check, the opacity-0
/// skip, the guide's progress, the mask, then each visited pixel's
/// `mix_adjusted_target16`.
fn mix_targets(
    layer: &PrecisionLayer,
    targets: &[[f32; 3]],
    dimensions: (u32, u32),
    origin: (i32, i32),
    acc: &mut [[f32; 4]],
    progress: &mut Progress<'_>,
    env: &StyleEnv<'_>,
) -> Result<(), String> {
    let Kind::Adjustment(state) = &layer.kind else {
        return Err("internal error: a scrub target that is not an adjustment".into());
    };
    let kind = env.kind(layer.blend_mode);
    progress.job.check()?;
    let guide_work = state.kernel.guide_work_units(dimensions.0, dimensions.1)?;
    if layer.opacity == 0.0 {
        progress.advance(acc.len() + guide_work as usize)?;
        return Ok(());
    }
    progress.advance(guide_work as usize)?;
    let mask = prepare_mask(layer, progress)?;
    walk_adjustment16(
        acc,
        dimensions,
        origin,
        layer.opacity,
        None,
        mask.as_ref(),
        progress,
        |pixel, i, _, k, xy| {
            mix_adjusted_target16(pixel, targets[i], k, kind, xy);
            Ok(())
        },
    )
}
