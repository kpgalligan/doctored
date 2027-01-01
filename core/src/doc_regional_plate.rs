//! The retouch SAMPLING PLATE through the byte regional tree (Phase
//! 13A-5c-2b): `flattened_cut(group_pixels, cut)` byte for byte, for a stack
//! holding groups and layer styles, without a canvas-sized f32 accumulator.
//!
//! **Contract.** `inpaint_source::plate_arm` routes here (`Tree`) every cut
//! stack whose contributing, non-group entries carry no guide-reading
//! Shadows/Highlights (the one operator the regional tree STAGES; those keep
//! the full-frame fallback). The regional admission
//! (`DrDocument::regional_admission`) runs ONCE over the whole canvas at
//! divisor 1 with the cut, and its tree is resolved ONCE over the canvas
//! clip — every mask derived, every style's planes rendered and every
//! materialized group rendered exactly as the regional render does — so D5 /
//! Shallow snapshots are taken per SAMPLE, materialization runs over the
//! CANVAS clip and the group budget is charged once, as the reference
//! charges it. The resolved tree is then sampled in tiles of at most
//! [`TILE_WIDTH`] × [`TILE_HEIGHT`], each tile row RUN-MAJOR as one run
//! (`doc_regional_run`, 13A-latency; with D5's Background sample-major, its
//! later units reading a per-sample snapshot), each tile's f32 accumulator
//! quantized by the full projection's own quantizer
//! (`doc_evaluation::encode_projection_with_job`) and copied into the plate.
//!
//! **Bounds.** Reservation: the caller's `base` (its live working set, the
//! plate's RGBA8 output included), plus `20 · tile_pixels` (the 16-byte f32
//! tile accumulator and its 4-byte RGBA8 encode), plus the admission's
//! `preparation_scratch` (masks, style planes, materializations and one
//! description parse — the regional plan's own terms). Cancellation: the
//! admission's description parse and walk poll the job (13A-5c-1), the
//! preparation polls inside each mask blur, plane render and
//! materialization (13A-5a / 13A-5b-i / 13A-5b-ii-a/b), and the tile loop
//! polls at the head of every tile and of every tile ROW, the encode once
//! per row — so a cancel inside the loop returns within one tile row of ROOT
//! samples through the WHOLE tree (≤ 1024 samples, `c_tree_row`). Progress
//! (13B-9b): the poll at each tile's head is a report, `k / tiles` at stage 1
//! across the caller's band (the same one checkpoint); the admission, the
//! resolve and the compositor env stay `checkpoints_only()`.
//!
//! `Tree` (13A-5c-2b): groups and layer styles go through the byte REGIONAL tree —
//! `regional_cut_plate` admits once over the canvas with the cut (`regional_admission`), resolves
//! once over the canvas clip and samples ≤ 1024×64 tiles (`TILE_WIDTH`/`TILE_HEIGHT`, `tile_pixels`
//! the one tile figure), reserving `base + 20·tile + preparation`, bound `T_f + c_tree_row` (one
//! full tile row of ROOT samples through the whole tree).

use crate::doc::{DrDocument, LayerKind};
use crate::doc_evaluation::encode_projection_with_job;
use crate::doc_group::{subtree, RenderBudget, Unit};
use crate::doc_regional_budget::materialization_bytes;
use crate::doc_regional_progress::Run;
use crate::doc_regional_run::SampleRun;
use crate::doc_regional_walk::style_of;
use crate::job_control::JobContext;
use crate::pixels::RgbaImage;
use crate::regional::RegionRequest;
use crate::style::LayerStyle;
use crate::style_composite::{CompositeEnv, Cut};
use crate::style_knockout::KnockoutBackdrop;

/// A tile's width: 1024 samples, so one tile row is the loop's cancel unit.
pub(crate) const TILE_WIDTH: u32 = 1024;
/// A tile's height: 64 rows (1024 × 64 = 64K accumulator pixels, 1 MiB).
pub(crate) const TILE_HEIGHT: u32 = 64;

/// min(TILE_WIDTH, w) · min(TILE_HEIGHT, h) — the plate's, the plan's and the tests' one tile figure.
pub(crate) fn tile_pixels(canvas: (u32, u32)) -> u64 {
    u64::from(canvas.0.min(TILE_WIDTH)) * u64::from(canvas.1.min(TILE_HEIGHT))
}

impl DrDocument {
    /// What the Tree arm's preparation may hold for materialized groups, at
    /// most, under ANY cut: Σ `doc_regional_budget::materialization_bytes`
    /// over every group entry whose style has enabled effects (the style half
    /// of the walk's `materialized`), each at the canvas clip and its own
    /// depth against a fresh budget, `Cut::NONE`. `u64::MAX` when one refuses
    /// (the nesting limit, the group budget). No admission runs.
    ///
    /// Why it bounds a cut admission's `materialization_scratch`: the walk
    /// pushes each materialized group at most once (`collect &&
    /// !materialized`), at a clip within the canvas, and reads isolation from
    /// the document's `visible` flags rather than the cut; a cut only skips
    /// entries, and every charge grows with the clip. So a refusal the uncut
    /// admission raises (`STYLED_ADJUSTMENT`, `PACKAGED_BASE`) that a cut
    /// removes is still covered, and so is the Tree arm holding every
    /// effect-styled group's materialization at once — which the projection
    /// estimate, a full frame's peak with one group rendered at a time, does
    /// not cover. A styled adjustment's own buffers inside a nest are not
    /// charged here: the projection estimate's per-layer term is the plate
    /// bound's (`inpaint_source::plate_scratch_bound`).
    pub(crate) fn plate_materialization_bytes(&self) -> u64 {
        let env = self.composite_env(None, None);
        let canvas = (0, 0, i64::from(self.width), i64::from(self.height));
        let mut bytes = 0u64;
        for (g, entry) in self.layers.iter().enumerate() {
            if entry.kind != LayerKind::Group
                || !style_of(entry).is_some_and(LayerStyle::has_enabled_effects)
            {
                continue;
            }
            let at = Unit {
                start: subtree(&self.layers, g).start,
                idx: g,
            };
            match materialization_bytes(
                &self.layers,
                at,
                env,
                canvas,
                entry.depth,
                &RenderBudget::default(),
                false,
            ) {
                Ok(term) => bytes = bytes.saturating_add(term),
                Err(_) => return u64::MAX,
            }
        }
        bytes
    }

    /// `flattened_cut(group_pixels, cut)` byte for byte, through the regional tree resolved ONCE
    /// over the canvas clip and sampled per tile; `base` is the caller's already-reserved working
    /// set. Errors: the admission's own (`regional`'s sentences), "operation cancelled",
    /// `DrJobControl::reserve`'s; a staged level is refused "the sampling plate admits no staged
    /// level" (unreachable through `plate_arm`).
    pub(crate) fn regional_cut_plate(
        &self,
        cut: Cut<'_>,
        group_pixels: u64,
        base: u64,
        control: JobContext<'_>,
    ) -> Result<RgbaImage, String> {
        control.check()?;
        let (width, height) = (self.width, self.height);
        let request = RegionRequest {
            x: 0,
            y: 0,
            width,
            height,
            preview_divisor: 1,
        };
        let admission =
            self.regional_admission(request, u64::MAX, group_pixels, cut, base, control)?;
        if !admission.plan.levels.is_empty() {
            return Err("the sampling plate admits no staged level".into());
        }
        let tile = tile_pixels((width, height));
        control.reserve(
            base.saturating_add(tile.saturating_mul(20))
                .saturating_add(admission.preparation_scratch),
        )?;
        let transfer = admission.transfer;
        let colors = self.style_colors();
        let env = CompositeEnv {
            cut,
            job: control.checkpoints_only(),
            ..self.composite_env(colors.as_ref(), transfer)
        };
        let clip = (0, 0, i64::from(width), i64::from(height));
        let budget = RenderBudget::new(group_pixels);
        let mut done = 0f64;
        let root = {
            let mut run = Run {
                sample: 0,
                done: &mut done,
                total: admission.plan.work_units.max(1) as f64,
            };
            admission.level.resolve(
                &self.layers,
                env,
                clip,
                &budget,
                control.checkpoints_only(),
                &mut run,
            )?
        };
        let mut out = RgbaImage::new(width, height);
        // One report per tile, `k` tiles done of `tiles` (module doc).
        let tiles = u64::from(width.div_ceil(TILE_WIDTH)) * u64::from(height.div_ceil(TILE_HEIGHT));
        let mut k = 0u64;
        for y in (0..height).step_by(TILE_HEIGHT as usize) {
            for x in (0..width).step_by(TILE_WIDTH as usize) {
                control.report(k as f64 / tiles as f64, 1)?;
                k += 1;
                let w = (width - x).min(TILE_WIDTH);
                let h = (height - y).min(TILE_HEIGHT);
                let mut acc = vec![[0f32; 4]; w as usize * h as usize];
                // One tile row (≤ 1024 root samples through the whole tree)
                // is the cancel unit, walked RUN-MAJOR as one run
                // (`doc_regional_run`, 13A-latency) — per sample with D5's
                // Background, whose later units read a per-sample snapshot.
                for j in 0..h {
                    control.check()?;
                    let first = j as usize * w as usize;
                    let origin = (i64::from(x), i64::from(y + j));
                    if root.background {
                        for i in 0..w {
                            root.sample(
                                &mut acc,
                                first + i as usize,
                                transfer,
                                (origin.0 + i64::from(i), origin.1),
                                KnockoutBackdrop::NONE,
                            );
                        }
                    } else {
                        let run = SampleRun {
                            first,
                            count: w as usize,
                            origin,
                            step: 1,
                        };
                        root.sample_run(&mut acc, run, transfer);
                    }
                }
                let encoded = encode_projection_with_job(&acc, w, h, transfer, control)?;
                let span = w as usize * 4;
                for row in 0..h as usize {
                    let dest = ((y as usize + row) * width as usize + x as usize) * 4;
                    let src = row * span;
                    out.samples_mut()[dest..dest + span]
                        .copy_from_slice(&encoded.as_raw()[src..src + span]);
                }
            }
        }
        control.check()?;
        control.reserve(base)?;
        Ok(out)
    }
}
