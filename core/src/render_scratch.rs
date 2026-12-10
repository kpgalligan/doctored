//! Shared conservative admission estimate for existing full-frame rendering.
//! Retained document input allocations are accounted separately; caches may be
//! counted here as potential construction and by the retained inventory, so the
//! result is a safe reservation rather than an estimate of actual live usage.
//!
//! shares its conservative full-projection reservation with resource reporting and host admission;
//! potential style-cache construction is deliberately included even when cached planes already
//! exist.
//!
//! # The terms
//!
//! `n` is the canvas's pixel count.
//!
//! - **20 B/px**: the f32 accumulator and the RGBA8 output. A document of
//!   plain layers is charged exactly this.
//! - **The group machinery**, charged where the full frame charges it: the
//!   peak of `doc_regional_budget::level_charges` over the root level and over
//!   each group's children as `DrDocument::group_projection` composites them
//!   (a group's raw projection, `layer_canvas_image`, invisible groups
//!   included), each at 16 B per budget-charged pixel (an isolated level's or
//!   a gated pass's f32 buffer) plus the bytes that walk names without a
//!   charge (each synthetic, mask crop and plane, the clip, styled, package
//!   and interior unit buffers, a guided Shadows/Highlights' guide). That walk
//!   is the regional plan's mirror of `doc_group`'s own charge points, so the
//!   group term follows the extents the reference allocates and the levels
//!   that actually isolate, gate or clip. It replaces the former 56 B/px per
//!   nesting level over the whole canvas for any group at all and 20 B/px for
//!   any clipped entry, which charged a pass-through group of three small
//!   shapes as if every level were a styled, clipped canvas. A walk the
//!   mirror refuses (the nesting limit, the group budget) keeps that former
//!   charge, so the estimate stays finite.
//! - **One description parse**: `adjust_calibrated::parse_scratch`, the
//!   largest non-group meta × 256 — `composite_layer_into` parses one layer's
//!   meta at a time. A text, shape or fill description allocates nothing
//!   else in the byte projection; it replaces the former 32 B/px for any
//!   meta.
//! - **Masks, styles and knockout snapshots**, per layer as before: a
//!   feathered mask's blur scratch and a derived plane; each style's planes
//!   at 128 B/px of its padded extent (16 with no effect); the knockout
//!   backdrops `style_knockout::snapshot_pixels` counts at 16 B/px.
//! - **A styled adjustment, through the shape it renders as.** The group
//!   walk sees no style on an adjustment (`doc_regional_walk::style_of` asks
//!   `renders_style`, which answers `None` for one), yet
//!   `composite_styled_adjustment_into` composites its
//!   `style_adjustment::shape_layer` — the canvas, or its rect under an
//!   enabled mask — through `composite_styled_into`. So beside its planes it
//!   is charged `doc_regional_budget::styled_adjustment_bytes`: 8 B/px of
//!   that shape for the interior pixels a routed unit pass holds
//!   (`Adjusted::interior_layer`'s samples and their tiled copy) and, over
//!   the shape, the Blend If snapshot, band stores, package strips and routed
//!   unit pass the walk gives a raster carrying that style, alone or as a
//!   clip base. The group walk above is asked without them
//!   (`styled_adjustments` false), so a styled adjustment inside a group is
//!   charged once, here.

use crate::doc::{DrDocument, LayerKind, MAX_PIXELS};
use crate::doc_group::{self, RenderBudget};
use crate::doc_regional_budget::{level_charges, styled_adjustment_bytes};

/// Conservative peak full-projection scratch, including the returned RGBA8
/// (the module doc's terms). Style construction is reserved separately over
/// each padded extent at 128 bytes/pixel for new cached coverage, EDT/blur
/// scratch and backdrop snapshots; already cached planes may be counted
/// twice, deliberately conservative. This is an admission bound, not live
/// usage.
pub(crate) fn projection_scratch_bytes(doc: &DrDocument) -> u64 {
    let canvas = u64::from(doc.width) * u64::from(doc.height);
    let mut bytes = canvas.saturating_mul(20);
    bytes = bytes.saturating_add(group_bytes(doc).unwrap_or_else(|| refused_group_bytes(doc)));
    bytes = bytes
        .saturating_add(crate::adjust_calibrated::parse_scratch(&doc.layers).unwrap_or(u64::MAX));
    let env = doc.composite_env(None, None);
    let rect = (0, 0, i64::from(doc.width), i64::from(doc.height));
    for layer in &doc.layers {
        if let Some(mask) = &layer.mask {
            let p = &layer.mask_properties;
            if p.feather > 0.0 {
                bytes = bytes.saturating_add(p.scratch_bytes(mask.dimensions()));
            }
            if p.feather > 0.0
                || p.density != 1.0
                || p.offset != layer.offset
                || mask.dimensions() != layer.pixels.dimensions()
            {
                bytes = bytes.saturating_add(if layer.kind == LayerKind::Group {
                    canvas
                } else {
                    u64::from(layer.pixels.width()) * u64::from(layer.pixels.height())
                });
            }
        }
        // A STYLED adjustment is styled too: its shape is the
        // layer's own rect with an enabled mask and the canvas without
        // (`style_adjustment`), and a knockout or grouped interior's unit
        // pass holds its interior pixels there (`Adjusted::interior_layer`:
        // the window's RGBA8 samples and their tiled copy together, 8 B/px)
        // beside the same per-plane charge, plus the style buffers its shape
        // composites with, which the group walk cannot see (module doc).
        let Some(style) = layer.renders_any_style() else {
            continue;
        };
        let adjustment = layer.renders_style().is_none();
        let (w, h) = if layer.kind == LayerKind::Group
            || (adjustment && !(layer.mask.is_some() && layer.mask_enabled))
        {
            (doc.width, doc.height)
        } else {
            layer.pixels.dimensions()
        };
        if adjustment {
            bytes = bytes.saturating_add(styled_adjustment_bytes(layer, env, rect));
        }
        let pad = u64::from(style.pad()) * 2;
        let pixels = (u64::from(w) + pad).saturating_mul(u64::from(h) + pad);
        if pixels <= MAX_PIXELS {
            bytes = bytes.saturating_add(pixels.saturating_mul(if style.has_enabled_effects() {
                128
            } else {
                16
            }));
        }
    }
    // The knockout backdrops the projection may snapshot (`style_knockout`,
    // D8): the Background, one per pass-through level that could hold a
    // Shallow child, and one per clip unit with a knockout member — 16 bytes
    // per accumulator pixel each. Zero for a document carrying no knockout,
    // which is what keeps every existing reservation exactly what it was.
    bytes = bytes.saturating_add(crate::style_knockout::snapshot_pixels(doc).saturating_mul(16));
    bytes
}

/// The group machinery's peak bytes (module doc): the larger of the root
/// level's walk and each group's raw-projection walk, each over the canvas
/// against a fresh group budget, at 16 B per charged pixel plus its uncharged
/// bytes. The root's children may composite under D5's snapshot, so they are
/// walked as a Shallow level whenever the document wants a Background. `None`
/// when any walk refuses.
fn group_bytes(doc: &DrDocument) -> Option<u64> {
    let env = doc.composite_env(None, None);
    let canvas = (0, 0, i64::from(doc.width), i64::from(doc.height));
    let bytes = |walk: Result<(u64, u64), String>| {
        walk.ok()
            .map(|(charged, uncharged)| charged.saturating_mul(16).saturating_add(uncharged))
    };
    let mut peak = bytes(level_charges(
        &doc.layers,
        &doc_group::top_level(&doc.layers),
        env,
        canvas,
        0,
        crate::style_knockout::document_wants_background(&doc.layers),
        &RenderBudget::default(),
        false,
    ))?;
    for (g, layer) in doc.layers.iter().enumerate() {
        if layer.kind != LayerKind::Group {
            continue;
        }
        let depth = layer.depth.saturating_add(1);
        let children = doc_group::units(
            &doc.layers,
            doc_group::subtree(&doc.layers, g).start..g,
            depth,
        );
        peak = peak.max(bytes(level_charges(
            &doc.layers,
            &children,
            env,
            canvas,
            depth,
            false,
            &RenderBudget::default(),
            false,
        ))?);
    }
    Some(peak)
}

/// The former group charge, kept for a document whose walk refuses: 56 B/px
/// of canvas per nesting level plus one for any group, else 20 B/px for any
/// clipped entry.
fn refused_group_bytes(doc: &DrDocument) -> u64 {
    let canvas = u64::from(doc.width) * u64::from(doc.height);
    if doc.layers.iter().any(|l| l.kind == LayerKind::Group) {
        let depth = doc
            .layers
            .iter()
            .map(|l| u64::from(l.depth) + 1)
            .max()
            .unwrap_or(0);
        canvas.saturating_mul(56).saturating_mul(depth)
    } else if doc.layers.iter().any(|l| l.clipped) {
        canvas.saturating_mul(20)
    } else {
        0
    }
}
