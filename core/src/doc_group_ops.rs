//! The layer-group OPERATIONS: the two that create and dissolve the shape
//! (`group_layers` / `ungroup_layer`), the structural move every reparenting
//! drag goes through (`move_layer_to`), the panel disclosure setter, and the
//! raw group projection `layer_canvas_image` and the plane readers answer
//! with. The layout, its invariant and the compositor these build on are in
//! `doc_group`; this file exists because that one is the specification and
//! carrying the ops as well would put it well past the size budget.
//!
//! The structural ones are Blood's, block to block (`blood/document_stack.blood`).
//! Every one ends in `doc_group.blood`'s `validate_structure`, so a malformed result is a
//! NO-OP rather than a corrupt document — see `doc_group`'s module doc for why
//! that gate is a runtime check and not an assertion.

use crate::blood;
use crate::doc::{DrDocument, LayerKind};
use crate::doc_group::{composite_level_into, subtree, units};
use crate::pixels::RgbaImage;

impl DrDocument {
    /// Group `idx`'s RAW projection on a transparent canvas-sized buffer: its
    /// children composited among themselves, WITHOUT the group's own opacity,
    /// blend mode, mask or style — the group twin of
    /// [`DrDocument::layer_canvas_image`], whose "deliberately raw" contract
    /// this keeps. `None` when `idx` is not a group.
    pub(crate) fn group_projection(&self, idx: usize) -> Option<RgbaImage> {
        let entry = self.layers.get(idx)?;
        if entry.kind != LayerKind::Group {
            return None;
        }
        let px = self.width as usize * self.height as usize;
        let mut acc = vec![[0.0f32; 4]; px];
        let colors = self.style_colors();
        // The evaluation policy's transfer and its refusal walk
        // (`doc_evaluation`): a group's raw projection is a projection.
        let transfer = self.transfer().ok()?;
        let env = self.composite_env(colors.as_ref(), transfer);
        let budget = crate::doc_group::RenderBudget::default();
        let depth = entry.depth.saturating_add(1);
        let children = units(&self.layers, subtree(&self.layers, idx).start..idx, depth);
        composite_level_into(
            &mut acc,
            self.width,
            self.height,
            (0, 0),
            &self.layers,
            &children,
            env,
            depth,
            &budget,
        )
        .ok()?;
        Some(crate::doc_evaluation::encode_projection(
            &acc,
            self.width,
            self.height,
            transfer,
        ))
    }

    /// THE structural move: the entry at `from` and its whole subtree land at
    /// index `to` — an index into the stack with that subtree already taken
    /// out, exactly as `remove`-then-`insert` has always meant — at `depth`.
    ///
    /// `None` for an out-of-range index, for a `depth` past
    /// [`MAX_GROUP_DEPTH`] once the subtree's own nesting is added, for any
    /// `(to, depth)` pair whose RESULT fails [`validate_structure`] — the
    /// malformed depth sequence the module doc opens with is exactly this op's
    /// failure mode — and for a `(to, depth)` pair that would leave the stack
    /// exactly as it is. That last one is the core's no-op rule, and it is
    /// decidable without building the result: `to` numbers the stack with the
    /// subtree already drained, so the block lands back where it came from
    /// precisely when `to` (clamped to the end, as `document_stack.blood`'s `relocated` clamps it)
    /// equals the subtree's own start. Without it a panel drag that ended
    /// where it began, or a `reorder_layer` naming a `to` inside the entry's
    /// own subtree, answered a document identical to its input and the host
    /// minted an undo step for a move that moved nothing.
    ///
    /// There is deliberately NO "not into your own subtree" guard. `to` is an
    /// index into the stack with the subtree ALREADY removed, so every value
    /// in `0..=len - subtree.len()` is a legal insertion point and landing
    /// inside the moved block is impossible by construction. A guard written
    /// in the PRE-drain numbering refuses real drags instead: for a group at
    /// `g` whose subtree is `s..g + 1`, dropping it one place up over a
    /// smaller sibling maps to `to = s + m`, which falls inside that range
    /// whenever the sibling is smaller than the group — i.e. the commonest
    /// group reorder the layers panel performs.
    pub fn move_layer_to(&self, from: usize, to: usize, depth: u16) -> Option<Self> {
        self.made(|nursery, document, out| {
            blood::document_move(nursery, document, from, to, depth.into(), out)
        })
    }

    /// Wraps the given entries in a NEW group. Every entry must share ONE
    /// parent (else `None`); the subtrees are gathered in their existing
    /// relative order and the group is inserted so its subtree occupies the
    /// TOPMOST given entry's slot, with the gathered depths shifted by +1.
    /// `None` for an empty or out-of-range set, for entries at different
    /// levels, and when the deepest resulting depth would pass
    /// [`MAX_GROUP_DEPTH`].
    ///
    /// The new group is Pass Through, opacity 1, visible, open, unclipped,
    /// with no mask, no style, no locks and no link.
    ///
    /// Returns `(document, new group index, entries whose clipped flag was
    /// CLEARED, entries whose relative order CHANGED)`, the last two as NEW
    /// indices, because both are things the caller must be able to report:
    ///
    /// * the bottom-most grouped entry has its `clipped` flag cleared when it
    ///   is set, since nothing is below it inside the group for it to clip to
    ///   — without it the entry would silently
    ///   composite as if unclipped and the clip would be gone with no warning;
    /// * a NON-CONTIGUOUS set gathers the subtrees into the topmost given
    ///   entry's slot, so entries left between them change their relative
    ///   position (grouping `{A, C}` out of `[A, B, C]` leaves `B` below `A`,
    ///   not between them).
    pub fn group_layers(
        &self,
        idx: &[usize],
        name: &str,
    ) -> Option<(Self, usize, Vec<usize>, Vec<usize>)> {
        let (mut told, mut reordered) = (Regrouped::default(), vec![0; self.entries()]);
        let out = self.made(|nursery, document, out| {
            let name = name.as_bytes();
            blood::document_group(nursery, document, idx, name, &mut told, &mut reordered, out)
        })?;
        reordered.truncate(told.reordered);
        Some((out, told.group, told.cleared(), reordered))
    }

    /// Pure setter: replaces GROUP `idx`'s panel disclosure state — document
    /// state, so it survives a save. `None` on an
    /// out-of-range index, on a raster entry (which has nothing to expand),
    /// and when the group is already in that state — the core's purity rule,
    /// which matters here because the host counts a change for every non-nil
    /// answer, so an identical copy would dirty a document nobody edited.
    pub fn with_layer_open(&self, idx: usize, open: bool) -> Option<Self> {
        let entry = self.layers.get(idx)?;
        if entry.kind != LayerKind::Group {
            return None;
        }
        if entry.open == open {
            return None;
        }
        let mut doc = self.clone();
        doc.layers[idx].open = open;
        Some(doc)
    }

    /// Dissolves group `idx`: its children take its depth and its slot, in
    /// order, and the group entry is removed. The group's own mask, style,
    /// opacity, blend mode and clipped flag are DISCARDED — they cannot be
    /// expressed on the children — so a caller that wants to report the loss
    /// must read them before the call. `None` on a non-group and when the
    /// document would be left with no entries at all.
    ///
    /// Returns `(document, entries whose clipped flag was CLEARED)`, the
    /// second as NEW indices — the exact mirror of [`Self::group_layers`]'s
    /// `cleared_clip`, and for the same reason. Inside the group the
    /// bottom-most child was at the BOTTOM of its level, so a `clipped` flag
    /// on it was BASELESS and composited as if unclipped. Out at the parent
    /// level that same entry can land above an unclipped sibling and suddenly
    /// clip to it — confining it to that sibling's footprint and changing the
    /// picture with nothing anywhere saying so. So an entry that was baseless
    /// STAYS baseless: the flag is cleared, exactly as grouping clears it, and
    /// the caller is told which entry it happened to. When there is no
    /// unclipped sibling below the group the entry is baseless either way and
    /// its flag is left alone.
    pub fn ungroup_layer(&self, idx: usize) -> Option<(Self, Vec<usize>)> {
        let mut told = Regrouped::default();
        let out = self.made(|nursery, document, out| {
            blood::document_ungroup(nursery, document, idx, &mut told, out)
        })?;
        Some((out, told.cleared()))
    }
}

/// What a grouping or an ungrouping says beside the document, in NEW indices (`document.Regrouped`).
#[repr(C)]
#[derive(Default)]
pub(crate) struct Regrouped {
    group: usize,
    /// The entry whose clip flag was cleared, where `clears` is not 0.
    cleared: usize,
    clears: usize,
    /// How many entries changed their relative order.
    reordered: usize,
}

impl Regrouped {
    fn cleared(&self) -> Vec<usize> {
        vec![self.cleared; self.clears]
    }
}
