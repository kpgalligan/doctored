//! KNOCKOUT (None / Shallow / Deep) and "Blend Interior Effects as Group" —
//! the two remaining Blending Options, at 8 bits. The model's two keys
//! live in `style` (`LayerStyle::knockout`, `LayerStyle::blend_interior_as_group`);
//! everything about what they MEAN is here, and `style_composite` /
//! `doc_group` / `doc.rs` only wire it up. The code is Blood's: which entries
//! ask and what the Background is, `blood/style_knockout.blood`; the unit pass,
//! `blood/style_walk.blood`'s `interior_unit`; what a walk's knockouts show,
//! `blood/composite_walk.blood`. The TYPED twin restates none of
//! these rules and calls into them: `precision_style_knockout`. What a MERGE
//! reads is `style_knockout_merge` (8 bits) and `precision_style_knockout`
//! (16). The PSD `knko`/`infx` records SHIP since 12E-3c, in both directions
//! and at both depths (`psd_layer_effects`, the ONE blending-options codec).
//!
//! Notation, straight RGBA: `over(B, C, a, M)` is the W3C source-over of
//! colour `C` at alpha `a` onto `B` with blend mode `M` (one implementation:
//! [`crate::blend::composite_source_into`]); `mix(A, K, t)` is the
//! premultiplied lerp [`crate::style_composite::mix_premultiplied_in`].
//!
//! # D3 — the order inside a styled unit
//!
//! The order: a non-Pass-Through group composites first in isolation,
//! and interior effects follow the pixels unless they are grouped. For a
//! styled unit:
//!
//! 1. the Blend If snapshot — "Underlying" reads the ACCUMULATED composite
//!    beneath the layer, NEVER the knockout backdrop;
//! 2. the Below effects onto the accumulator, untouched by knockout;
//! 3. the INTERIOR UNIT, evaluated against the knockout backdrop `B0` (D4)
//!    and mixed in by the SHAPE;
//! 4. the remaining Interior effects onto the accumulator as today — the
//!    inside band (`style_composite::replace_under_band`) replacing the
//!    unit's result under it with `over(B0, band)`, `B0` this same knockout
//!    backdrop, so a knocked-out layer's stroke punches as its pixels do.
//!
//! Layer opacity stays the package (`style_composite`'s strip path). Per
//! pixel, with `s = alpha·mask` (the shape), `q = fill·w` (`w` the Blend If
//! weight — Blend If is OPACITY, never shape: a pixel it hides still punches):
//!
//! ```text
//!     K   = over(B0, C, q, M)
//!     out = mix(acc, K, s·opacity)
//! ```
//!
//! With `B0 = acc` this IS today's pixel statement (`sa = s·q·opacity`, proved
//! by expanding both): so a layer with `Knockout::None` composites byte for
//! byte what it always did, and the routing below never engages for it. With
//! `q = 1` under Normal it equals the plain render for ANY `B0`, so a soft
//! edge gets no fringe. A clip BASE with visible members uses the unit
//! buffer `U` (its own pixels at Fill 1, each member frozen to the footprint
//! `s`) and pays its Fill once on the whole unit (`clip_unit`'s CL3,
//! `clip_unit::unit_fill`): `K = over(B0, U.rgb, q, M)` with `q =
//! fill·min(1, U.a/s)`, same mix. A styled adjustment's frame is outside
//! CL3: unless D6 groups it, it enters `U` at its Fill and lands at `min(1,
//! U.a/s)`. Dissolve tosses its coin on `q`.
//!
//! # D4 — where the hole stops
//!
//! `B0` is a buffer ALIGNED with the accumulator in play, or transparent
//! ([`KnockoutBackdrop`], whose `None` means transparent):
//!
//! * inside an ISOLATED group's buffer, a merge, a bake, `rendered_group` or a
//!   per-item accumulator, BOTH modes stop at that buffer's initial state —
//!   transparent, so the hole shows what lies beneath the group once the group
//!   itself composites. An isolated buffer is a HARD STOP for Deep as well;
//! * for a CLIPPED MEMBER, both modes take the clip buffer after the BASE
//!   ALONE rendered. There is ONE member loop, `composite_walk.blood`'s
//!   `members_into`, for the unstyled base, the STYLED base (each
//!   package strip too) and a knockout/grouped base's own unit pass. Its walk
//!   shows, for both modes, the
//!   unit buffer as it stood right after the base's pixel pass and before any
//!   member — strip-aligned inside a package strip, because that buffer is
//!   cloned from the strip's own;
//! * Shallow inside a PASS-THROUGH group (plain or gated) is the accumulator
//!   as it stood when the group's children began. Shallow at the ROOT is Deep;
//! * Deep through any chain of pass-through groups is the BACKGROUND (D5),
//!   else transparent.
//!
//! # D5 — the Background
//!
//! Entry 0 qualifies as the Background iff it is at depth 0, Raster and not an
//! adjustment, visible, not cut, Normal, opacity 1, without an enabled mask,
//! without a style, at offset (0, 0), exactly canvas-sized, and entry 1 (if
//! any) is unclipped ([`background_entry`]) — unless the document's
//! BACKGROUND MARK (`doc_background`) says entry 0 is an ordinary layer,
//! which vetoes it. `B0` is then the root accumulator right after entry 0
//! composited.
//!
//! **D13** (12E-3c, then the Background mark): only a PSD sets a mark, from
//! its record 0 (`psd_background`), so a knockout over the bottom of an
//! imported file punches where its author saw it punch (the committed take
//! `knockout_bottom/deep_over_ordinary_bottom`), and every other document
//! keeps the structural rule. Every PSD writer, in every mode, stores a
//! qualifying bottom a written knockout reaches as Photoshop's Background
//! record; a bottom that cannot be one keeps the export's disclosure
//! ([`document_reaches_background`] here and its typed twin).
//!
//! The TYPED twin (`precision_style_knockout::background_record`) is this rule
//! verbatim plus ONE clause the byte rule gets for free: **no Blend If**. The
//! byte model carries Blend If inside the style, so "no style" covers it; at
//! 16 bits Blend If is a layer field and has to be named.
//!
//! # D6 — Blend Interior Effects as Group
//!
//! The layer's blend mode applies to Inner Glow, Satin and the
//! Colour/Gradient/Pattern Overlays. ON moves exactly those five GROUPED
//! contributions — already the first five of the Interior order
//! ([`is_grouped_interior`]) — INTO the unit: the pixels go into `U` at fill
//! 1, each grouped contribution composites into `U` with its OWN blend and
//! opacity and `U`'s alpha is restored after each (the clip-member rule: they
//! recolour, they never add coverage), and the unit then meets `B0` (or `acc`
//! without a knockout) ONCE with the layer's mode at `q = fill·min(1, U.a/s)`.
//! Inner shadow, inside/centre stroke and bevel stay AFTER the unit; the
//! inside band then replaces the unit's result under it (step 4 of D3).
//!
//! On a clip base WITH visible members the unit is `U` = the base's pixels at
//! fill 1, then each visible member (frozen to the footprint `s`, `clip_unit`, as for a
//! knockout base), then the five grouped contributions, each restoring
//! `U.a`; the unit meets `B0` once at `q = fill·min(1, U.a/s)`. This is
//! P7-39: 12E-3b had narrowed the flag to OFF there without Photoshop
//! evidence (decision ii), 12E-3d measured Photoshop evaluating it ON
//! (max 255 / mean 34.08), and the narrowing is now LIFTED at both depths in
//! the full, regional and budget paths — Photoshop renders `Multiply(base,
//! overlay)` over the whole base footprint, the member's rectangle included
//! (`knockout_bottom/interior_on_clip_base_{8,16}.png`). Fill < 1 on such a
//! base pays the fill once by the unit, as D6 does, and so does a knockout
//! base's unit with a visible member (`clip_unit`'s CL3).
//! The member LOOP reads the
//! resolved members, because that one IS a contribution question.
//!
//! # D7 — what a MERGE bakes
//!
//! Flatten, Stamp Visible and MERGE VISIBLE render the document's own
//! projection, so knockout bakes EXACTLY in all three — `doc_structure::
//! merge_visible` bakes `self.flattened()`, the one accumulator that carries
//! the Background snapshot, and is therefore not narrowed at all.
//!
//! Merge Down and Merge Layers bake into PRIVATE accumulators
//! (`doc::merging_down`, `doc_structure::merged_layer`), and since 12E-3b
//! those accumulators are HANDED the backdrop the merged unit would have read
//! from the document's own projection: `style_knockout_merge` runs one capture
//! render, windows the two planes onto the merge's extent and puts them in
//! `env.knockout`. So a hole is filled with the real backdrop's pixels and the
//! picture is KEPT wherever that backdrop is opaque.
//!
//! The RESIDUAL, which is real and disclosed rather than smoothed over: a
//! merged raster cannot un-draw what lies between, so where `B0` is ABSENT BY
//! STRUCTURE the hole still bakes as transparency. Inside an ISOLATED group
//! `B0` is always transparent (the hard stop above), so a knockout merge there
//! with a visible sibling beneath the merged set is NEVER exact; the same
//! holds at the root of a document with no qualifying Background, and for a
//! knockout nested in a merged pass-through group. The PSD export still bakes
//! against transparency. That residual is disclosed AT THE POINT OF ACTION —
//! the `merge_down` MCP reply carries `LayerStyle.knockoutMergeResidualNote`
//! (both branches, computed before the edit) and that tool's catalog text says
//! the same; `merge_visible` carries neither. The MENU items have no message
//! surface and gain none: the canvas shows the result and one Undo restores
//! it, while an MCP caller has no canvas, which is why the REPLY carries it.
//!
//! # D8 — what it costs
//!
//! One accumulator-sized f32 snapshot for the Background (only when a visible
//! style has `knockout != None` and D5 holds), one per pass-through level
//! holding a visible Shallow child (a GATED pass borrows the untouched
//! accumulator instead and allocates nothing extra), and one per clip unit
//! with a visible knockout member — unstyled, styled or unit-pass base alike,
//! and strip-sized inside a package strip. Each is charged to
//! `doc_group::RenderBudget` and counted by
//! `render_scratch::projection_scratch_bytes` through [`snapshot_pixels`]. A
//! document carrying NEITHER key allocates nothing here and projects
//! byte-identically: every entry point below short-circuits on the model's own
//! defaults before touching an allocation.
//!
//! # D10 — byte `.rz`
//!
//! [`BYTE_VERSION`] (**49**) is a CONDITIONAL version word with NO table of
//! its own — the keys ride inside the style JSON the record already carries —
//! nested INSIDE the always-written identity word 45
//! (`45 → 49 → 43 → 41 → 38 → 28 → body`), and written iff
//! [`styles_carry_keys`]. `DRDC_VERSION` is the byte reader's body-version
//! ceiling (57) and the FIRST word stays 45, so the host's version sniffer is
//! unchanged.
//!
//! The word exists because the style JSON alone cannot protect itself: an
//! older build reads a style LENIENTLY, would drop both keys, and a
//! knockout-only style would then look like an IDENTITY and be cleared — the
//! document would silently lose the setting. (Note the two depths differ
//! here: a TYPED knockout-only style IS stored, decision iv of 12E-3b, while
//! the byte identity rule keeps its own wording above.) With the word, an
//! older build
//! refuses the file by name (`unsupported DRDC version 49`), because 49 is
//! past its own `DRDC_VERSION`. This build makes the claim exact in both
//! directions, before a single PNG decodes: 49 with no such style is
//! `invalid native knockout word`, and such a style with no 49 is
//! `native knockout styles require DRDC 49`. The TYPED twin is word **50**
//! nested inside 46 after 47 and 48, with the same two sentences naming 50
//! (`precision_style_knockout`).
//!
//! `KnockoutBackdrop` is the pair of accumulator-ALIGNED backdrops in `CompositeEnv` (`NONE` — both
//! transparent — is every merge, bake, isolated-group buffer and per-item accumulator, and where
//! `composite_env` starts); `composite_projection_into` is the ONE place a backdrop is born from
//! real pixels (D5's Background: entry 0 when it is a plain, visible, unmasked, unstyled, Normal,
//! opacity-1, canvas-sized raster at (0,0) with entry 1 unclipped); `interior_unit` is the
//! unit itself — `K = over(B0, C, q, M)` then `out = mix(acc, K, s·opacity)`, which with `B0 = acc`
//! IS today's pixel statement, so a layer with `Knockout::None` never routes here. Blend If is
//! OPACITY and never shape (a pixel it hides still punches) and its Underlying is read from the
//! `BackdropSnapshot`, never from the unit buffer. Merge Down / Merge Layers bake a hole as
//! TRANSPARENCY (D7, disclosed on the `merge_down` MCP reply and in its catalog entry); Flatten,
//! Stamp Visible and Merge Visible render the projection and bake it EXACTLY, so none of those
//! three is narrowed or carries a note. **Phase 12E-3b** adds the TYPED twin
//! (`precision_style_knockout.rs`) and the EXACT merges (`style_knockout_merge.rs`): Merge Down and
//! Merge Layers now CAPTURE the backdrop the merged unit would have read from the document's own
//! projection and hand it to their private accumulator, so a hole is filled with the real
//! backdrop's pixels; only where `B0` is absent BY STRUCTURE (inside an isolated group, inside a
//! merged pass-through group, or clipped to a base outside the merge) does it still bake as
//! transparency, and THAT residual is what `LayerStyle.knockoutMergeResidualNote` discloses on the
//! `merge_down` reply. **Phase 12E-3c** carries PSD `knko`/`infx` in both directions and at both depths
//! through the ONE blending-options codec (`psd_layer_effects.rs`) and records **D13**, which the
//! Background mark (`doc_background`, `psd_background`) now resolves in every mode: a PSD's
//! record 0 sets the mark, and every writer stores a qualifying bottom as Photoshop's Background
//! record; the remaining disclosure — `document_reaches_background` here, on the export —
//! covers a bottom that cannot be a Background record. **12E-3d** measured D6's clip-base narrowing
//! against Photoshop (Photoshop evaluates `blend_interior_as_group` on a clip base with visible
//! members); P7-39 then LIFTED the narrowing at both depths, and its PSD disclosures went with it.

use crate::blood;
use crate::composite_walk::{Entry, Window};
use crate::doc::{DrDocument, Layer};
use crate::doc_background::BackgroundMark;
use crate::doc_group::{RenderBudget, Unit};
use crate::style::{Knockout, LayerStyle};
use crate::style_composite::{CompositeEnv, Cut};
use crate::style_effects::{Effect, EffectKind};
use crate::style_render::RenderedEffects;

/// Transparent black — what a knockout punches to when its backdrop is absent
/// (D4: an isolated buffer, a merge, a bake, a document with no Background).
const TRANSPARENT: [f32; 4] = [0.0; 4];

/// The two backdrops a knockout can punch to, each a buffer ALIGNED with the
/// accumulator in play; `None` means TRANSPARENT (D4), which is also what
/// every composite that is not the document's own projection gets.
///
/// A borrow, so [`CompositeEnv`] stays `Copy` — the same reason its `colors`
/// and `cut` are borrows.
#[derive(Clone, Copy)]
pub(crate) struct KnockoutBackdrop<'a> {
    pub shallow: Option<&'a [[f32; 4]]>,
    pub deep: Option<&'a [[f32; 4]]>,
}

/// A `Knockout`'s place, as Blood has it.
pub(crate) fn place(knockout: Knockout) -> u32 {
    match knockout {
        Knockout::None => 0,
        Knockout::Shallow => 1,
        Knockout::Deep => 2,
    }
}

impl<'a> KnockoutBackdrop<'a> {
    /// Both backdrops transparent: every merge, bake, isolated group buffer
    /// and per-item accumulator, and the state `composite_env` starts from.
    pub(crate) const NONE: Self = Self {
        shallow: None,
        deep: None,
    };

    /// Both as Blood takes them, empty for transparent.
    pub(crate) fn lent(self) -> (&'a [[f32; 4]], &'a [[f32; 4]]) {
        (
            self.shallow.unwrap_or_default(),
            self.deep.unwrap_or_default(),
        )
    }

    /// What `mode` shows, empty for transparent and for none.
    pub(crate) fn shown(self, mode: Knockout) -> &'a [[f32; 4]] {
        match mode {
            Knockout::None => &[],
            Knockout::Shallow => self.shallow.unwrap_or_default(),
            Knockout::Deep => self.deep.unwrap_or_default(),
        }
    }
}

/// The conditional byte `.rz` version word (D10). No table: the two keys are
/// already inside each record's style JSON, and the word is the claim that
/// some record uses them.
pub(crate) const BYTE_VERSION: u32 = 49;

/// D10's predicate, asked by the WRITER to decide the word and by the READER
/// to check it: some layer's stored style carries a non-default key. It reads
/// `Layer::style` rather than `renders_style`, because the file stores what
/// the layer HOLDS — an adjustment layer's ignored style included.
pub(crate) fn styles_carry_keys(layers: &[Layer]) -> bool {
    layers.iter().any(|l| {
        l.style
            .as_deref()
            .is_some_and(|s| s.knockout != Knockout::None || s.blend_interior_as_group)
    })
}

// ------------------------------------------------------------- the scans --

/// Whether `style` needs the unit pass at all: a knockout, or a grouped
/// interior that has something to group. Everything else takes the shipped
/// path statement for statement.
pub(crate) fn routes_unit(style: &LayerStyle, planes: Option<&RenderedEffects>) -> bool {
    style.knockout != Knockout::None || grouped_interior(style, planes)
}

/// Whether the five GROUPED interior contributions move into the unit (D6):
/// the flag is on and at least one of them is actually rendered — on a clip
/// base with visible members too, since P7-39 lifted D6's narrowing.
pub(crate) fn grouped_interior(style: &LayerStyle, planes: Option<&RenderedEffects>) -> bool {
    style.blend_interior_as_group
        && planes.is_some_and(|p| p.interior.iter().any(|c| is_grouped_interior(c.kind)))
}

/// The five contributions "Blend Interior Effects as Group" moves (D6), which
/// are exactly the first five ranks of the Interior order.
pub(crate) fn is_grouped_interior(kind: EffectKind) -> bool {
    let mut out = false;
    blood::knockout_is_grouped(kind as u32, &mut out);
    out
}

/// C2's "renders": some ENABLED effect of `style` is one of the five D6
/// moves and is not skipped by its settings alone. It mirrors the renderers'
/// settings-only skip (`skipped_by_settings`), so an enabled colour overlay at
/// opacity 0 does not count; a shape-dependent no-op (all-zero coverage, a
/// colour-identity blend) still counts, because a question asked without
/// pixels cannot see it.
///
/// It rests on C2's premise: the flag moves only the five grouped
/// contributions, so a style that renders none of them composites the same
/// with the flag on or off. Its caller asks it about a style it has not
/// rendered: the 8-bit regional dry run (`doc_regional_budget::lone`), where
/// it is false only where the reference's `grouped_interior` is provably
/// false, so the planned unit pass never undercounts the real one.
pub(crate) fn has_grouped_interior_effect(style: &LayerStyle) -> bool {
    style.enabled_effects().any(moves_under_d6)
}

/// Whether one enabled effect is a D6 move its settings do not skip.
fn moves_under_d6(effect: &Effect) -> bool {
    match effect {
        Effect::PatternOverlay(fx) => !fx.skipped_by_settings(),
        Effect::GradientOverlay(fx) => !fx.skipped_by_settings(),
        Effect::ColorOverlay(fx) => !fx.skipped_by_settings(),
        Effect::Satin(fx) => !fx.skipped_by_settings(),
        Effect::InnerGlow(fx) => !fx.skipped_by_settings(),
        _ => false,
    }
}

/// Whether ANY visible entry of the stack asks for a knockout — the one test
/// that decides whether the projection pays for a Background snapshot at all
/// (D8). A document with no knockout takes the shipped path untouched.
pub(crate) fn document_wants_background(layers: &[Layer]) -> bool {
    let mut out = false;
    blood::knockout_wants_background(&Entry::all(layers, Cut::NONE), &mut out);
    out
}

/// Whether this LEVEL holds a visible Shallow child, i.e. whether a
/// pass-through group wrapping it must snapshot the accumulator its children
/// begin with (D4). Only the level's own entries are asked: a Shallow deeper
/// inside a nested pass-through group wants THAT level's snapshot, and one
/// inside an isolated group gets a transparent backdrop instead.
pub(crate) fn level_wants_shallow(layers: &[Layer], level: &[Unit]) -> bool {
    let entry = |unit: &Unit| layers.get(unit.idx).map(|layer| Entry::of(layer, false));
    let entries: Vec<Entry> = level.iter().filter_map(entry).collect();
    let (depth, mut out) = (entries.first().map_or(0, |e| e.facts.depth), false);
    blood::knockout_level_wants_shallow(&entries, 0, entries.len(), depth, &mut out);
    out
}

/// D13: whether some visible entry's knockout REACHES the document's bottom —
/// Deep always, Shallow only at depth 0, where the two are the same thing.
/// This is the half of the PSD export disclosure that asks about the
/// knockout; [`background_entry`] asks about the bottom entry.
///
/// `written` is the caller's answer to "does this layer's style travel as
/// Photoshop's own blending options?" — a BAKED style writes no `knko` at
/// all, so the file it produces cannot punch through to transparency in
/// Photoshop and the disclosure would be false for it.
pub(crate) fn document_reaches_background(
    layers: &[Layer],
    written: impl Fn(&Layer) -> bool,
) -> bool {
    let (entries, mut at) = (Entry::all(layers, Cut::NONE), 0);
    while blood::knockout_reaching(&entries, at, &mut at) == blood::DONE {
        if written(&layers[at]) {
            return true;
        }
        at += 1;
    }
    false
}

/// D5: the index of the entry that qualifies as the BACKGROUND, or `None`.
/// Only entry 0 can ever qualify, and every clause is a property the
/// projection can read without rendering anything. `mark` is the document's
/// Background mark (`doc_background`): an applicable `Ordinary` one vetoes.
pub(crate) fn background_entry(
    layers: &[Layer],
    canvas: (u32, u32),
    cut: Cut<'_>,
    mark: Option<BackgroundMark>,
) -> Option<usize> {
    let entries = Entry::all(&layers[..layers.len().min(2)], cut);
    let (facts, mut out) = (background_facts(layers, mark), false);
    blood::knockout_is_background(&entries, canvas.0, canvas.1, facts, &mut out);
    out.then_some(0)
}

/// What the rule asks of entry 0 beside its [`Entry`]: that the mark vetoes it, and that its description is an adjustment's.
fn background_facts(layers: &[Layer], mark: Option<BackgroundMark>) -> u32 {
    let Some(entry) = layers.first() else {
        return 0;
    };
    let adjusts = entry
        .meta
        .as_deref()
        .and_then(crate::adjust::Adjustment::from_meta)
        .is_some();
    u32::from(crate::doc_background::vetoes(mark, Some(entry.id))) | u32::from(adjusts) << 1
}

/// D8's snapshot count for one document, in accumulator PIXELS — what
/// `render_scratch::projection_scratch_bytes` charges 16 bytes each for.
/// Deliberately conservative (an admission bound, never live usage): a level
/// that could hold a Shallow child is counted whether or not it does.
pub(crate) fn snapshot_pixels(doc: &DrDocument) -> u64 {
    let entries = Entry::all(&doc.layers, Cut::NONE);
    let (facts, mut out) = (background_facts(&doc.layers, doc.background), 0);
    blood::knockout_snapshot_pixels(&entries, doc.width, doc.height, facts, &mut out);
    out
}

// ------------------------------------------------------- the projection --

/// The document's own top-level composite, with D5's Background established
/// before anything above it draws. This is the ONE place a knockout backdrop
/// is born from real pixels; every other accumulator in the crate starts at
/// [`KnockoutBackdrop::NONE`], which is D4's rule for merges, bakes and
/// isolated group buffers.
///
/// A document that wants no knockout, or whose entry 0 does not qualify, runs
/// its whole level from the start. `mark` is the document's
/// Background mark (`doc_background`).
pub(crate) fn composite_projection_into(
    acc: &mut [[f32; 4]],
    canvas: (u32, u32),
    layers: &[Layer],
    mark: Option<BackgroundMark>,
    env: CompositeEnv<'_>,
    budget: &RenderBudget,
) -> Result<(), String> {
    let background = document_wants_background(layers)
        && background_entry(layers, canvas, env.cut, mark).is_some();
    let on = Window::new(canvas.0, canvas.1, (0, 0));
    crate::composite_walk::projection_into(acc, on, layers, background, env, budget)
}

/// `B0` for one pixel: the accumulator itself without a knockout (which makes
/// the unit pass identical to the plain composite), else the mode's backdrop
/// plane, else transparent (D4).
pub(crate) fn backdrop_at(
    backdrop: KnockoutBackdrop<'_>,
    knockout: Knockout,
    here: [f32; 4],
    ai: usize,
) -> [f32; 4] {
    let plane = match knockout {
        Knockout::None => return here,
        Knockout::Shallow => backdrop.shallow,
        Knockout::Deep => backdrop.deep,
    };
    plane
        .and_then(|b| b.get(ai).copied())
        .unwrap_or(TRANSPARENT)
}
