//! The Rust that `blood/document_stack.blood` and the rules of `blood/doc_group.blood` replaced, word for word but that an operation takes the
//! document and where it draws its ids, and that a duplicate's two questions to `drdc_capacity`, which are Rust's still, are the cap on
//! layers alone.

use std::ops::Range;

use doctored_core::doc::{BlendMode, DrDocument, Layer, LayerKind, LayerRaster};
use doctored_core::doc_structure::Arrange;
use doctored_core::pixels::RgbaImage;

pub const MAX_GROUP_DEPTH: u16 = 10;

/// The one check of a result, as it was before `blood/doc_group.blood` had it.
fn validated(doc: DrDocument) -> Option<DrDocument> {
    well_formed(&doc.layers).then_some(doc)
}

pub fn well_formed(layers: &[Layer]) -> bool {
    layers.iter().all(|l| l.depth <= MAX_GROUP_DEPTH) && valid_level(layers, 0)
}

fn valid_level(layers: &[Layer], depth: u16) -> bool {
    let mut start = 0;
    for (i, layer) in layers.iter().enumerate() {
        if layer.depth < depth {
            return false;
        }
        if layer.depth == depth {
            let run = &layers[start..i];
            if !run.is_empty() && (layer.kind != LayerKind::Group || !valid_level(run, depth + 1)) {
                return false;
            }
            start = i + 1;
        }
    }
    start == layers.len()
}

#[derive(Clone, Copy, Debug)]
pub struct Unit {
    pub start: usize,
    pub idx: usize,
}

pub fn units(layers: &[Layer], range: Range<usize>, depth: u16) -> Vec<Unit> {
    let mut out = Vec::new();
    let mut start = range.start;
    for i in range {
        if layers[i].depth == depth {
            out.push(Unit { start, idx: i });
            start = i + 1;
        }
    }
    out
}

pub fn subtree(layers: &[Layer], idx: usize) -> Range<usize> {
    let Some(entry) = layers.get(idx) else {
        return idx..idx;
    };
    let depth = entry.depth;
    let mut start = idx;
    while start > 0 && layers[start - 1].depth > depth {
        start -= 1;
    }
    start..idx + 1
}

pub fn parent(layers: &[Layer], idx: usize) -> Option<usize> {
    let depth = layers.get(idx)?.depth;
    if depth == 0 {
        return None;
    }
    layers[idx + 1..]
        .iter()
        .position(|l| l.depth < depth)
        .map(|offset| idx + 1 + offset)
}

pub fn level_range(layers: &[Layer], idx: usize) -> Range<usize> {
    match parent(layers, idx) {
        Some(group) => subtree(layers, group).start..group,
        None => 0..layers.len(),
    }
}

pub fn relocated(doc: &DrDocument, sub: Range<usize>, at: usize, shift: i32) -> Option<DrDocument> {
    let mut out = doc.clone();
    let mut block: Vec<Layer> = out.layers.drain(sub).collect();
    for layer in &mut block {
        let depth = i32::from(layer.depth).checked_add(shift)?;
        if !(0..=i32::from(MAX_GROUP_DEPTH)).contains(&depth) {
            return None;
        }
        layer.depth = depth as u16;
    }
    let at = at.min(out.layers.len());
    out.layers.splice(at..at, block);
    validated(out)
}

pub fn independent_roots(layers: &[Layer], idx: &[usize]) -> Option<Vec<usize>> {
    let mut sorted = idx.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    if sorted.is_empty() || *sorted.last()? >= layers.len() {
        return None;
    }
    // A subtree ENDS with its own entry, so an ancestor always has the HIGHER
    // index: walking down from the top, an entry is subsumed exactly when it
    // falls inside a root already kept.
    let mut roots: Vec<usize> = Vec::new();
    for &i in sorted.iter().rev() {
        if roots.iter().any(|&kept| subtree(layers, kept).contains(&i)) {
            continue;
        }
        roots.push(i);
    }
    roots.reverse();
    Some(roots)
}

pub fn move_layer_to(d: &DrDocument, from: usize, to: usize, depth: u16) -> Option<DrDocument> {
    let entry = d.layers.get(from)?;
    d.layers.get(to)?;
    let from_depth = entry.depth;
    let sub = subtree(&d.layers, from);
    if to.min(d.layers.len() - sub.len()) == sub.start && depth == from_depth {
        return None;
    }
    // The subtree keeps its shape and is re-based on the new depth; its
    // shallowest entry IS the moved entry itself, so `relocated`'s
    // per-entry range check is exactly the cap check this needs.
    relocated(d, sub, to, i32::from(depth) - i32::from(from_depth))
}

pub fn group_layers(
    d: &DrDocument,
    idx: &[usize],
    name: &str,
    mint: &mut dyn FnMut() -> u64,
) -> Option<(DrDocument, usize, Vec<usize>, Vec<usize>)> {
    let mut sorted = idx.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let (&first, &last) = (sorted.first()?, sorted.last()?);
    if last >= d.layers.len() {
        return None;
    }
    let depth = d.layers[first].depth;
    let parent_of_set = parent(&d.layers, first);
    if sorted
        .iter()
        .any(|&i| d.layers[i].depth != depth || parent(&d.layers, i) != parent_of_set)
    {
        return None;
    }
    let subs: Vec<Range<usize>> = sorted.iter().map(|&i| subtree(&d.layers, i)).collect();
    let deepest = subs
        .iter()
        .flat_map(|r| d.layers[r.clone()].iter())
        .map(|l| l.depth)
        .max()?;
    if deepest.saturating_add(1) > MAX_GROUP_DEPTH {
        return None;
    }
    let mut gathered_flag = vec![false; d.layers.len()];
    for range in &subs {
        for i in range.clone() {
            gathered_flag[i] = true;
        }
    }
    let mut gathered: Vec<Layer> = Vec::new();
    let mut gathered_from: Vec<usize> = Vec::new();
    let mut kept: Vec<Layer> = Vec::new();
    let mut kept_from: Vec<usize> = Vec::new();
    for (i, layer) in d.layers.iter().enumerate() {
        if gathered_flag[i] {
            gathered.push(Layer {
                depth: layer.depth + 1,
                ..layer.clone()
            });
            gathered_from.push(i);
        } else {
            kept.push(layer.clone());
            kept_from.push(i);
        }
    }
    let mut cleared_clip = Vec::new();
    if d.layers[first].clipped {
        let position = gathered_from
            .iter()
            .position(|&o| o == first)
            .expect("the bottom-most given entry is gathered");
        gathered[position].clipped = false;
        cleared_clip.push(first);
    }
    let at = kept_from
        .iter()
        .position(|&o| o > last)
        .unwrap_or(kept.len());
    let group_index = at + gathered.len();
    let mut layers = Vec::with_capacity(d.layers.len() + 1);
    layers.extend_from_slice(&kept[..at]);
    layers.extend(gathered);
    layers.push(Layer {
        // The CONTAINER is a new entry, so it mints; its members keep
        // their own ids (the push above clones them) — `doc_identity`.
        id: mint(),
        retained_source: None,
        warp: None,
        generated: None,
        pixels: LayerRaster::new(RgbaImage::new(1, 1)),
        offset: (0, 0),
        name: name.to_string(),
        opacity: 1.0,
        blend: BlendMode::PassThrough,
        visible: true,
        mask: None,
        mask_enabled: true,
        mask_properties: Default::default(),
        meta: None,
        clipped: false,
        style: None,
        kind: LayerKind::Group,
        depth,
        locks: 0,
        link: 0,
        open: true,
        label: 0,
        reference: (0, 0),
    });
    layers.extend_from_slice(&kept[at..]);
    // Original index -> new index, so both reports name entries the caller
    // can actually address afterwards.
    let new_index = |original: usize| -> usize {
        match gathered_from.iter().position(|&o| o == original) {
            Some(g) => at + g,
            None => {
                let k = kept_from
                    .iter()
                    .position(|&o| o == original)
                    .expect("every entry is either gathered or kept");
                if k < at {
                    k
                } else {
                    k + gathered_from.len() + 1
                }
            }
        }
    };
    let cleared_clip: Vec<usize> = cleared_clip.into_iter().map(new_index).collect();
    let reordered: Vec<usize> = kept_from
        .iter()
        .copied()
        .filter(|&o| o > subs[0].start && o < last)
        .map(new_index)
        .collect();
    let mut doc = d.clone();
    doc.layers = layers;
    let doc = validated(doc)?;
    Some((doc, group_index, cleared_clip, reordered))
}

pub fn ungroup_layer(d: &DrDocument, idx: usize) -> Option<(DrDocument, Vec<usize>)> {
    let entry = d.layers.get(idx)?;
    if entry.kind != LayerKind::Group {
        return None;
    }
    let start = subtree(&d.layers, idx).start;
    if d.layers.len() == 1 {
        return None;
    }
    let mut doc = d.clone();
    for layer in &mut doc.layers[start..idx] {
        layer.depth = layer.depth.saturating_sub(1);
    }
    let mut cleared_clip = Vec::new();
    // The bottom-most CHILD, which is not `start` whenever that child is
    // itself a group: `start` is then the deepest GRANDCHILD at the bottom
    // of the subtree, whose clipping never changes here. Reading `start`
    // instead both missed a clipped child group (it silently gained a clip
    // base at the parent level) and cleared — and reported — the flag of a
    // deep descendant that stayed baseless either way.
    let bottom = units(&d.layers, start..idx, entry.depth.saturating_add(1))
        .first()
        .map(|u| u.idx);
    if let Some(bottom) = bottom.filter(|&b| doc.layers[b].clipped) {
        let level = level_range(&d.layers, idx);
        let gains_base = units(&d.layers, level.start..start, entry.depth)
            .iter()
            .any(|u| !d.layers[u.idx].clipped);
        if gains_base {
            doc.layers[bottom].clipped = false;
            cleared_clip.push(bottom);
        }
    }
    doc.layers.remove(idx);
    // Removing the group shifts nothing below `idx`, so the index recorded
    // above is already the entry's new address.
    validated(doc).map(|doc| (doc, cleared_clip))
}

pub fn arrange_layer(d: &DrDocument, idx: usize, how: Arrange) -> Option<DrDocument> {
    let depth = d.layers.get(idx)?.depth;
    let level = units(&d.layers, level_range(&d.layers, idx), depth);
    let pos = level.iter().position(|u| u.idx == idx)?;
    let top = level.len().checked_sub(1)?;
    let target = match how {
        Arrange::Front | Arrange::Forward if pos == top => return None,
        Arrange::Front => top,
        Arrange::Forward => pos + 1,
        Arrange::Backward | Arrange::Back if pos == 0 => return None,
        Arrange::Backward => pos - 1,
        Arrange::Back => 0,
    };
    let sub = subtree(&d.layers, idx);
    // `relocated` inserts into the stack with `sub` ALREADY TAKEN OUT, so
    // the two directions index differently: moving UP lands above the
    // target sibling's whole subtree, and everything at or above `sub.end`
    // has shifted down by the subtree's length; moving DOWN lands at the
    // start of the target's subtree, which sits below `sub` and therefore
    // has not moved at all.
    let at = if target > pos {
        level[target].idx + 1 - sub.len()
    } else {
        level[target].start
    };
    relocated(d, sub, at, 0)
}

pub fn duplicate_layers(
    d: &DrDocument,
    idx: &[usize],
    mint: &mut dyn FnMut() -> u64,
) -> Option<DrDocument> {
    let roots = independent_roots(&d.layers, idx)?;
    let mut doc = d.clone();
    // TOP-DOWN: a duplicate inserted above `i` never moves an index below
    // it, so every remaining root keeps the number it was given.
    for &i in roots.iter().rev() {
        doc = duplicating_layer(&doc, i, mint)?;
    }
    validated(doc)
}

pub fn remove_layers(d: &DrDocument, idx: &[usize]) -> Option<DrDocument> {
    let roots = independent_roots(&d.layers, idx)?;
    let total: usize = roots
        .iter()
        .map(|&i| subtree(&d.layers, i).len())
        .sum::<usize>();
    if total >= d.layers.len() {
        return None;
    }
    let mut doc = d.clone();
    // TOP-DOWN, so a removal above never renumbers the entries still to
    // go; the floor above guarantees no intermediate step empties the
    // document, so `removing_layer`'s own refusal can never fire here.
    for &i in roots.iter().rev() {
        doc = removing_layer(&doc, i)?;
    }
    validated(doc)
}

pub fn duplicating_layer(
    d: &DrDocument,
    idx: usize,
    mint: &mut dyn FnMut() -> u64,
) -> Option<DrDocument> {
    d.layers.get(idx)?;
    let sub = subtree(&d.layers, idx);
    // Of `native_layers_fit_dimensions`, which is Rust's still, what a small document can meet: the cap on layers.
    if d.layers.len() + sub.len() > d.layers.len().max(1024) {
        return None;
    }
    let at = sub.end;
    let mut copies: Vec<Layer> = d.layers[sub]
        .iter()
        .map(|l| Layer {
            link: 0,
            // A copy is a NEW object, not a second reference to the
            // original — the same rule `Channel::duplicated` follows, and
            // per COPIED ENTRY so a duplicated group's whole subtree
            // comes back with fresh ids (`doc_identity`).
            id: mint(),
            ..l.clone()
        })
        .collect();
    copies
        .last_mut()
        .expect("a subtree always contains its own entry")
        .name
        .push_str(" copy");
    let mut doc = d.clone();
    doc.layers.splice(at..at, copies);
    validated(doc)
}

pub fn removing_layer(d: &DrDocument, idx: usize) -> Option<DrDocument> {
    d.layers.get(idx)?;
    let sub = subtree(&d.layers, idx);
    if sub.len() == d.layers.len() {
        return None;
    }
    let mut doc = d.clone();
    doc.layers.drain(sub);
    validated(doc)
}
