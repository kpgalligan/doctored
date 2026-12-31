//! PatchMatch inpainting: the ONE nearest-neighbour search, pyramid and vote
//! behind Content-Aware Fill and the Spot Healing Brush.
//!
//! Barnes, Shechtman, Finkelstein & Goldman, *PatchMatch* (SIGGRAPH 2009) for
//! the randomized correspondence search; Wexler, Shechtman & Irani, *Space-
//! Time Completion of Video* (PAMI 2007) for the EM formulation — search a
//! nearest-neighbour field for every patch that overlaps the hole, then vote
//! the hole's colours back from what those patches matched, and repeat.
//!
//! Free functions and plain buffers, no `DrDocument` knowledge: `doc_inpaint`
//! owns the document, the window, the caps and the composition with
//! `poisson`; this module owns the arithmetic. The half of that arithmetic
//! which moves per TARGET rather than per level — the field itself, its
//! propagation and random search, the patch distance and the vote — is
//! `patchmatch_nnf`; every parameter and every reason for one is here.
//!
//! # The parameters, and why each is what it is
//!
//! | parameter | value | why |
//! |---|---|---|
//! | patch side [`PATCH`] | 7 | Barnes' own inpainting value. Odd, so a patch has a centre. Larger keeps more structure and is `O(P²)` slower and needs a wider ring; 5 frees the fill to invent texture that is not in the picture. |
//! | distance | SSD over RGB; integer byte kernel / native f64 | byte differences remain exact integers (`49·3·255² = 9.56e6` fits with room), while native f32 RGB uses f64 differences without a byte search proxy. Distances share f64 storage. With the incumbent passed in for early termination (`patchmatch_nnf`) it is 3–5× cheaper than the naive form. Alpha is NOT in the distance: a source patch containing a pixel too transparent to carry colour (`doc_inpaint`'s 50 % rule) is inadmissible instead. |
//! | PatchMatch iterations | `FIRST_ITERATIONS` = 5, then `WARM_ITERATIONS` = 2 | the paper's field is largely converged after 4–5 sweeps, most of it in the first two; every later search at the same level starts from the previous field and an image that barely moved, so two suffice. A level entered through its coarser level's blur (`inpaint_em`'s `enter_level`) runs 5 there and 5 again in its own colours, which the field has not been searched in. |
//! | random-search ratio | `SEARCH_ALPHA` = 1/2 | the paper's value: radii `w, w/2, w/4 … 1`, `floor(log₂ w) + 1` samples. The large radii escape local minima, the small ones do the refinement propagation cannot. |
//! | pyramid factor | 2, at most [`MAX_LEVELS`] = 8 levels | √2 is smoother at twice the levels and buys nothing here. Coarsening stops while the hole is still `2·PATCH` across, the window is down to `4·PATCH`, or the hole's WIDEST margin to the window's edge is down to `2·PATCH` — below that the coarse problem is noise, and the hole must survive to BE the thing the coarsest level solves. It also stops one level before the narrower AXIS loses its last source patch, around a hole at most `AXIS_STOP_EXTENT` across, so a hole with one narrow pair of margins is still filled from both axes (`should_coarsen`). A hole whose box is the window itself has no margins to read: it is halved while the reduced plane still holds the source patches a level needs (`inpaint_em`'s `framing_level`). |
//! | EM iterations | 10 coarsest, more for a wide coarsest hole / 5 middle / 3 finest (`em_iterations`, `coarsest_iterations`) | the coarsest level decides the structure and is nearly free; the finest mostly refines and every iteration there is the expensive one. The finest count is a measured 3, not the customary 2 — see `em_iterations`. A single-level run is the coarsest, so it takes 10. A coarsest hole 22 px across or wider takes `short² / 48`, up to `4^(searched levels − 1)`, because 10 does not settle it — see `coarsest_iterations`. A level with a coarser field starts its count from a vote and not from the upsampled estimate: one search in that level's own blur (`coarse_band`) and one vote come first, or the first search matches a blur and the smoothest source wins (`inpaint_em`'s `enter_level`). |
//! | lifted levels | no search, one vote; `lift + 1` levels forced on `coarsenable` | a call covering over a megapixel (`doc_inpaint::inpaint_lift` = L > 0) does its last search at level `min(L, depth − 1)`. Each finer level takes the coarser field doubled (`Nnf::new`), measures it once and votes once: real source pixels through an upscaled field, at the cost of one distance and one vote per target instead of 14 to 23 sweeps. The margin test of `should_coarsen` is skipped for those L levels, or a hole touching all four edges and short of sources would search at full resolution; past them the pyramid deepens as any other does. |
//! | vote | similarity-weighted mean, always | see below. |
//!
//! # The vote is a weighted mean at every step — never winner-take-all
//!
//! Every pixel of the hole is covered by up to `P²` target patches, and its
//! new colour is `Σ wᵢ·Sᵢ / Σ wᵢ` with `wᵢ = exp(−Dᵢ / 2σ²)` and `σ²` the 25th
//! percentile of those patches' own distances (Wexler's rule), floored at 1
//! so a perfect match cannot divide by zero. The weights are computed
//! against the smallest distance at that pixel rather than against zero —
//! `exp(−(Dᵢ − D_min)/2σ²)` — which is the same weighted mean up to a common
//! factor and cannot underflow to an all-zero denominator.
//!
//! The tempting last step is winner-take-all on the finest level's final
//! iteration, "for crispness". It is not offered, and the reason is
//! structural: argmin voting hands adjacent hole pixels colours from
//! unrelated parts of the source, and the Poisson step that follows adds a
//! *harmonic* — hence maximally smooth — field, so by construction it cannot
//! remove an interior discontinuity. The crispness would be bought with
//! visible tearing inside the fill that nothing downstream can repair.
//!
//! # Sources: reject, never clamp
//!
//! A source patch origin is admissible only when every one of its `P × P`
//! pixels is valid — not part of any hole, solid enough to carry colour, and
//! inside the sampling ring — tested in `O(1)` per origin against the integral
//! image of the valid plane (`sources`). A propagation or random-search candidate that is not
//! admissible is SKIPPED, leaving the incumbent; clamping it to the nearest
//! admissible origin would pile candidates onto the ring's inner edge and
//! draw a visible seam along it.
//!
//! Two counts bound that list. Below `min_origins` — `max(256, area/16)`,
//! proportional because 256 is a floor for "can this run at all", not for
//! "will it look like anything" — `doc_inpaint` widens the ring and asks
//! again. Above `MAX_ORIGINS` the list is thinned by taking every `k`-th
//! entry, `k = ceil(n / MAX_ORIGINS)`; the stride is stated here because it
//! CHANGES RESULTS: it moves the random initialization, not the search, which
//! may still reach any admissible origin.
//!
//! # The coarsest level's start
//!
//! The masked reduction (`reduce`) erodes the hole by one coarse pixel a
//! level and the pyramid stops while the hole is still 7–14 px across or
//! wider, so the hole is never erased and something has to put a first colour
//! in it. The coarsest level decides the structure of the whole fill, so the
//! start's determinism is the whole result's.
//!
//! In a pyramid deeper than one level, `inpaint_exemplar.exemplar_start`
//! does: source patches copied into the hole in priority order, so a line that
//! crosses the hole is placed before the search begins (the onion peel left
//! each one to a blur, and the finer levels kept where that blur put it). A
//! single-level fill, a start over that module's work bound, and the pixels
//! its copies do not reach take `onion_peel` (by way of
//! `onion_peel_from`): unknown pixels are filled in increasing order of the
//! signed distance field — outermost first — each taking the mean of its
//! already-known 8-neighbours, and a component that reaches no known pixel at
//! all takes the ring's mean colour. Its order is a total order on
//! `(distance, y, x)`, so it is deterministic.
//!
//! # Determinism
//!
//! Every random draw comes from `rng.SplitMix64.at`, addressed by the caller's
//! seed and the position asking for it (level, sweep, target id), so no
//! value depends on how many draws came before it. The SWEEP is counted
//! across the level and not within one `Nnf.search` call: an EM iteration
//! that re-used its predecessor's address would re-test the identical
//! candidate offsets, which is a search that has stopped searching — the bug
//! that made nine of the coarsest level's ten iterations pure propagation.
//! Fixing it measurably improved the fill: over six seeds on a 200 px hole in
//! a structured field, the mean reconstruction error fell from 6.57 to 4.90
//! code values in the middle of the frame and 8.12 to 7.19 at its edge.
//! Distance ties are broken by the lowest `dy`, then `dx`. The coarsest
//! level's start draws nothing random: its order is a total order on the
//! priority and the window index, and its scan keeps the first of equal
//! distances. The same seed therefore gives byte-identical output, which
//! `content_aware_tests` asserts.
//!
//! # Measured cost
//!
//! The search dominates: `targets × iterations × 13 candidates`, each
//! candidate an SSD over at most 147 channels with early termination. On this
//! machine (`--release`), inside `doc_inpaint`'s full driver, a 300 × 300 hole
//! in a 2000 × 1500 document costs 0.53 s of inpainting and a hole at the
//! one-megapixel cap costs 6.1 s; the full table, and the split against the
//! Poisson solve that follows, are in `doc_inpaint`'s module doc, which is
//! where the caps that bound them live. Those times predate
//! `inpaint_em`'s `enter_level`, which adds five sweeps to the 9 of the finest
//! level and the 13 of each middle one, and the coarsest level's exemplar
//! start (`inpaint_exemplar`, whose work was counted against the search), and
//! were not taken again.
//!
//! All of it runs in Blood (`blood/patchmatch.blood`, `blood/patchmatch_nnf.blood` and, for the start,
//! `blood/inpaint_exemplar.blood`), a component's whole fill in one call (`inpaint_em`). Here are the plane a caller
//! builds and the two numbers the planners read.

/// Patch side in pixels (`blood/patchmatch.blood`'s). Odd, so a patch has a centre.
pub(crate) const PATCH: usize = 7;
/// Hard ceiling on the pyramid depth (`blood/patchmatch.blood`'s).
pub(crate) const MAX_LEVELS: usize = 8;

/// The finest pyramid level's image and masks. Everything is window-sized and in
/// window coordinates.
///
/// `C` is the colour channel count: 3 (RGB, every shipped caller and the
/// default) or 4 (a CMYK document's ink codes, #1). Every statement below
/// is the same arithmetic per channel, so `C = 3` is the RGB code exactly.
pub(crate) struct Plane<S = u8, const C: usize = 3> {
    /// Width in pixels.
    pub(crate) w: usize,
    /// Height in pixels.
    pub(crate) h: usize,
    /// Straight colour, `C` samples per pixel: legacy u8 or native-code f32.
    /// The current estimate, which the vote
    /// rewrites inside the hole and never touches outside it.
    pub(crate) rgb: Vec<S>,
    /// The pixels this fill re-estimates.
    pub(crate) hole: Vec<bool>,
    /// The pixels carrying real colour: not part of ANY hole (another
    /// component's is unknown too) and solid in the sampled image — alpha at
    /// or over the coverage threshold, not necessarily 255, since alpha here
    /// only answers whether there is colour and the RGB beside it is
    /// straight.
    pub(crate) data: Vec<bool>,
    /// Source permission, separate from real boundary data. None preserves the
    /// legacy sampling policy; an explicit mask is AND-reduced at every level.
    pub(crate) eligibility: Option<Vec<bool>>,
}

impl<S, const C: usize> Plane<S, C> {
    /// The plane's width, height and channels, as the kernels take them.
    pub(crate) fn sizes(&self) -> [usize; 3] {
        [self.w, self.h, C]
    }

    /// The source mask, empty where there is none.
    pub(crate) fn permitted(&self) -> &[bool] {
        self.eligibility.as_deref().unwrap_or(&[])
    }

    /// `fine_sdf` as the memory a kernel takes for the distance to the hole's contour, and whether it
    /// holds that distance already.
    pub(crate) fn distance_memory(&self, fine_sdf: Option<Vec<f32>>) -> (Vec<f32>, bool) {
        let measured = fine_sdf.is_some();
        let sdf = fine_sdf.unwrap_or_else(|| vec![0.0; self.w * self.h]);
        (sdf, measured)
    }
}
