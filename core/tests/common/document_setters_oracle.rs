//! The Rust that `blood/document_setters.blood`, `document_checks.blood`, `document_read.blood`, `doc_bindings.blood`, `doc_lock.blood`, `doc_link.blood`,
//! `doc_sampler.blood` and the edits of `doc_guide.blood` replaced, word for word but that an operation takes the document, that a guide's id comes
//! from the caller, and that what stays Rust (a table of sources, a vector mask's bake, a description's kind) is asked of the core.

use std::sync::Arc;

use doctored_core::blood::probe_setters as host;
use doctored_core::doc::{BlendMode, DrDocument, GrayRaster, Layer, LayerKind, LayerRaster};
use doctored_core::doc_gen_variations::GeneratedBinding8;
use doctored_core::doc_guide::{Guide, GuideOrientation};
use doctored_core::doc_lock::{EditKind, LOCK_ALL, LOCK_PIXELS, LOCK_POSITION, LOCK_TRANSPARENCY};
use doctored_core::doc_sampler::ColorSampler;
use doctored_core::icc::IccProfile;
use doctored_core::metadata::Resolution;
use doctored_core::retained_source::RetainedSource8;
use doctored_core::source_transform::SourceTransform;
use doctored_core::style::GlobalLight;
use doctored_core::warp::{WarpBinding8, WarpTarget};

use crate::document_stack_oracle::{subtree, well_formed};

fn validated(doc: DrDocument) -> Option<DrDocument> {
    well_formed(&doc.layers).then_some(doc)
}

pub fn parent(layers: &[Layer], idx: usize) -> Option<usize> {
    let depth = layers.get(idx)?.depth;
    if depth == 0 {
        return None;
    }
    (idx + 1..layers.len()).find(|&i| layers[i].depth < depth)
}

pub fn saturating_i32(v: i64) -> i32 {
    v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

fn translated_offset(offset: (i32, i32), dx: i64, dy: i64) -> (i32, i32) {
    (
        saturating_i32(i64::from(offset.0) + dx),
        saturating_i32(i64::from(offset.1) + dy),
    )
}

fn with_layer(d: &DrDocument, idx: usize, edit: impl FnOnce(&mut Layer)) -> Option<DrDocument> {
    d.layers.get(idx)?;
    let mut doc = d.clone();
    edit(&mut doc.layers[idx]);
    Some(doc)
}

// ---------------------------------------------------- one property of an entry --

pub fn with_layer_name(d: &DrDocument, idx: usize, name: &str) -> Option<DrDocument> {
    if d.layers.get(idx)?.name == name {
        return None;
    }
    with_layer(d, idx, |l| l.name = name.to_string())
}

pub fn with_layer_opacity(d: &DrDocument, idx: usize, opacity: f32) -> Option<DrDocument> {
    let opacity = if opacity.is_finite() {
        opacity.clamp(0.0, 1.0)
    } else {
        1.0
    };
    if d.layers.get(idx)?.opacity == opacity {
        return None;
    }
    with_layer(d, idx, |l| l.opacity = opacity)
}

pub fn with_layer_blend_mode(d: &DrDocument, idx: usize, mode: BlendMode) -> Option<DrDocument> {
    let layer = d.layers.get(idx)?;
    if (mode.is_group_only() && layer.kind != LayerKind::Group) || layer.blend == mode {
        return None;
    }
    with_layer(d, idx, |l| l.blend = mode)
}

pub fn with_layer_visible(d: &DrDocument, idx: usize, visible: bool) -> Option<DrDocument> {
    if d.layers.get(idx)?.visible == visible {
        return None;
    }
    with_layer(d, idx, |l| l.visible = visible)
}

pub fn with_layer_clipped(d: &DrDocument, idx: usize, clipped: bool) -> Option<DrDocument> {
    with_layer(d, idx, |l| l.clipped = clipped)
}

pub fn with_layer_open(d: &DrDocument, idx: usize, open: bool) -> Option<DrDocument> {
    let entry = d.layers.get(idx)?;
    if entry.kind != LayerKind::Group {
        return None;
    }
    if entry.open == open {
        return None;
    }
    with_layer(d, idx, |l| l.open = open)
}

pub fn with_layer_locks(d: &DrDocument, idx: usize, locks: u32) -> Option<DrDocument> {
    let locks = locks & LOCK_ALL;
    if d.layers.get(idx)?.locks == locks {
        return None;
    }
    with_layer(d, idx, |l| l.locks = locks)
}

pub fn with_layer_label(d: &DrDocument, idx: usize, label: u8) -> Option<DrDocument> {
    if label > 7 {
        return None;
    }
    if d.layers.get(idx)?.label == label {
        return None;
    }
    with_layer(d, idx, |l| l.label = label)
}

// ------------------------------------------------------------------- the locks --

pub fn entry_block(locks: u32, kind: EditKind) -> u32 {
    let locks = locks & LOCK_ALL;
    match kind {
        EditKind::Pixels => locks & LOCK_PIXELS,
        EditKind::Position => locks & LOCK_POSITION,
        EditKind::Mask => {
            if locks == LOCK_ALL {
                LOCK_ALL
            } else {
                0
            }
        }
        EditKind::MaskApply => {
            if locks == LOCK_ALL {
                LOCK_ALL
            } else {
                locks & LOCK_TRANSPARENCY
            }
        }
        EditKind::Merge => locks & (LOCK_PIXELS | LOCK_TRANSPARENCY),
    }
}

pub fn lock_block(d: &DrDocument, idx: usize, kind: EditKind) -> u32 {
    let Some(entry) = d.layers.get(idx) else {
        return 0;
    };
    let mut blocked = entry_block(entry.locks, kind);
    if kind == EditKind::Position && entry.kind == LayerKind::Group {
        for i in subtree(&d.layers, idx) {
            blocked |= d.layers[i].locks & LOCK_POSITION;
        }
    }
    let mut at = idx;
    while let Some(group) = parent(&d.layers, at) {
        blocked |= entry_block(d.layers[group].locks, kind);
        at = group;
    }
    blocked
}

pub fn lock_owner(d: &DrDocument, idx: usize, locks: u32) -> Option<usize> {
    let wanted = locks & LOCK_ALL;
    if wanted == 0 {
        return None;
    }
    let mut at = idx;
    loop {
        if d.layers.get(at)?.locks & wanted == wanted {
            return Some(at);
        }
        at = parent(&d.layers, at)?;
    }
}

// ---------------------------------------------------------------------- a mask --

/// `under_locks` of a mask edit, whose bake around a live vector mask the core still does; what its gate asks is the oracle's first.
fn under_mask_locks(
    d: &DrDocument,
    idx: usize,
    op: impl FnOnce(&DrDocument) -> Option<DrDocument>,
) -> Option<DrDocument> {
    if lock_block(d, idx, EditKind::Mask) != 0 {
        return None;
    }
    if live_vector_mask(d, idx).is_some() {
        return host::under_mask_locks(d, idx, op);
    }
    op(d)
}

pub fn set_mask_enabled(d: &DrDocument, idx: usize, enabled: bool) -> Option<DrDocument> {
    under_mask_locks(d, idx, |doc| {
        doc.layers.get(idx)?.mask.as_ref()?;
        with_layer(doc, idx, |l| l.mask_enabled = enabled)
    })
}

pub fn set_mask_properties(
    d: &DrDocument,
    idx: usize,
    linked: bool,
    density: f32,
    feather: f32,
) -> Option<DrDocument> {
    under_mask_locks(d, idx, |doc| {
        let layer = doc.layers.get(idx)?;
        let mut next = layer.clone();
        next.mask_properties.linked = linked;
        next.mask_properties.density = density;
        next.mask_properties.feather = feather;
        if next.mask_properties == layer.mask_properties
            || !host::mask_is_valid(&next, layer.mask.as_ref()?.dimensions())
        {
            return None;
        }
        let mut out = doc.clone();
        out.layers[idx].mask_properties = next.mask_properties;
        Some(out)
    })
}

// --------------------------------------------------------- where entries stand --

fn translate_mask(l: &mut Layer, dx: i64, dy: i64) {
    if l.mask.is_some() {
        l.mask_properties.offset = (
            saturating_i32(i64::from(l.mask_properties.offset.0) + dx),
            saturating_i32(i64::from(l.mask_properties.offset.1) + dy),
        );
        if l.kind == LayerKind::Group {
            l.offset = l.mask_properties.offset;
        }
    }
}

pub fn translate_entry(layers: &mut [Layer], i: usize, dx: i32, dy: i32) -> bool {
    let Some(layer) = layers.get_mut(i) else {
        return false;
    };
    if dx == 0 && dy == 0 {
        return false;
    }
    layer.reference = translated_offset(layer.reference, i64::from(dx), i64::from(dy));
    let mask_moves = layer.mask.is_some() && layer.mask_properties.linked;
    if layer.kind == LayerKind::Group && !mask_moves {
        return false;
    }
    if layer.kind == LayerKind::Raster {
        layer.offset = (
            saturating_i32(i64::from(layer.offset.0) + i64::from(dx)),
            saturating_i32(i64::from(layer.offset.1) + i64::from(dy)),
        );
    }
    if mask_moves {
        translate_mask(layer, i64::from(dx), i64::from(dy));
    }
    true
}

pub fn layer_pixel_rect(d: &DrDocument, idx: usize) -> Option<(i32, i32, u32, u32)> {
    type Box4 = (i64, i64, i64, i64);
    fn union(box_: &mut Option<Box4>, rect: Box4) {
        *box_ = Some(match *box_ {
            None => rect,
            Some(o) => (
                o.0.min(rect.0),
                o.1.min(rect.1),
                o.2.max(rect.2),
                o.3.max(rect.3),
            ),
        });
    }
    fn pixel_rect(layer: &Layer) -> Box4 {
        let (lw, lh) = layer.pixels.dimensions();
        let (ox, oy) = (i64::from(layer.offset.0), i64::from(layer.offset.1));
        (ox, oy, ox + i64::from(lw), oy + i64::from(lh))
    }
    let entry = d.layers.get(idx)?;
    let mut box_ = None;
    match entry.kind {
        LayerKind::Raster => union(&mut box_, pixel_rect(entry)),
        LayerKind::Group => {
            for i in subtree(&d.layers, idx) {
                let descendant = &d.layers[i];
                if descendant.kind == LayerKind::Raster {
                    union(&mut box_, pixel_rect(descendant));
                }
            }
        }
    }
    let (x0, y0, x1, y1) = box_?;
    Some((
        saturating_i32(x0),
        saturating_i32(y0),
        (x1 - x0).clamp(0, i64::from(u32::MAX)) as u32,
        (y1 - y0).clamp(0, i64::from(u32::MAX)) as u32,
    ))
}

pub fn with_layer_offset(d: &DrDocument, idx: usize, x: i32, y: i32) -> Option<DrDocument> {
    if lock_block(d, idx, EditKind::Position) != 0 {
        return None;
    }
    let entry = d.layers.get(idx)?;
    if entry.kind == LayerKind::Group {
        let (bx, by, _, _) = layer_pixel_rect(d, idx)?;
        let dx = i64::from(x) - i64::from(bx);
        let dy = i64::from(y) - i64::from(by);
        if dx == 0 && dy == 0 {
            return None;
        }
        let mut out = d.clone();
        let (mdx, mdy) = (saturating_i32(dx), saturating_i32(dy));
        for i in subtree(&d.layers, idx) {
            translate_entry(&mut out.layers, i, mdx, mdy);
        }
        return Some(out);
    }
    if entry.offset == (x, y) {
        return None;
    }
    with_layer(d, idx, |l| {
        let (dx, dy) = (
            i64::from(x) - i64::from(l.offset.0),
            i64::from(y) - i64::from(l.offset.1),
        );
        if l.mask_properties.linked {
            translate_mask(l, dx, dy);
        }
        l.offset = (x, y);
        l.reference = translated_offset(l.reference, dx, dy);
    })
}

pub fn with_layer_placement(d: &DrDocument, idx: usize, x: i32, y: i32) -> Option<DrDocument> {
    let mut out = with_layer_offset(d, idx, x, y)?;
    for (placed, before) in out.layers.iter_mut().zip(&d.layers) {
        placed.reference = before.reference;
    }
    Some(out)
}

fn index_set(d: &DrDocument, idx: &[usize]) -> Option<Vec<usize>> {
    let mut set = idx.to_vec();
    set.sort_unstable();
    set.dedup();
    if set.is_empty() || *set.last()? >= d.layers.len() {
        return None;
    }
    Some(set)
}

pub fn expanded_set(layers: &[Layer], idx: &[usize]) -> Vec<usize> {
    let mut included = vec![false; layers.len()];
    for &i in idx {
        if i >= layers.len() {
            continue;
        }
        for member in subtree(layers, i) {
            included[member] = true;
        }
    }
    for _ in 0..layers.len() {
        let links: Vec<u32> = layers
            .iter()
            .enumerate()
            .filter(|(i, l)| included[*i] && l.link != 0)
            .map(|(_, l)| l.link)
            .collect();
        let mut grew = false;
        for (i, layer) in layers.iter().enumerate() {
            if layer.link == 0 || included[i] || !links.contains(&layer.link) {
                continue;
            }
            for member in subtree(layers, i) {
                grew |= !included[member];
                included[member] = true;
            }
        }
        if !grew {
            break;
        }
    }
    included
        .iter()
        .enumerate()
        .filter_map(|(i, &keep)| keep.then_some(i))
        .collect()
}

pub fn movable_set(d: &DrDocument, idx: &[usize]) -> Option<Vec<usize>> {
    let set = expanded_set(&d.layers, &index_set(d, idx)?);
    if set.is_empty() {
        return None;
    }
    if set
        .iter()
        .any(|&i| lock_block(d, i, EditKind::Position) != 0)
    {
        return None;
    }
    Some(set)
}

pub fn move_layers(d: &DrDocument, idx: &[usize], dx: i32, dy: i32) -> Option<DrDocument> {
    if dx == 0 && dy == 0 {
        return None;
    }
    let set = movable_set(d, idx)?;
    let mut doc = d.clone();
    let mut moved = false;
    for &i in &set {
        moved |= translate_entry(&mut doc.layers, i, dx, dy);
    }
    moved.then_some(doc).and_then(validated)
}

/// `moved_once`, of the deltas `align_layers` or `distribute_layers` settled.
pub fn moved_once(d: &DrDocument, deltas: &[(usize, i32, i32)]) -> Option<DrDocument> {
    let mut claimed: Vec<Option<(i32, i32)>> = vec![None; d.layers.len()];
    for &(root, dx, dy) in deltas {
        if dx == 0 && dy == 0 {
            continue;
        }
        for i in expanded_set(&d.layers, &[root]) {
            claimed[i] = Some((dx, dy));
        }
    }
    let mut doc = d.clone();
    let mut moved = false;
    for (i, delta) in claimed.iter().enumerate() {
        let Some((dx, dy)) = *delta else { continue };
        moved |= translate_entry(&mut doc.layers, i, dx, dy);
    }
    moved.then_some(doc).and_then(validated)
}

// ------------------------------------------------------------------- the links --

pub fn next_link_id(links: &[u32]) -> u32 {
    let mut used: Vec<u32> = links.iter().copied().filter(|&v| v != 0).collect();
    used.sort_unstable();
    used.dedup();
    let mut candidate = 1u32;
    for value in used {
        if value == candidate {
            candidate = candidate.saturating_add(1);
        } else if value > candidate {
            break;
        }
    }
    candidate
}

pub fn prune_lone_links(links: &mut [u32]) {
    let ids = links.to_vec();
    for link in links.iter_mut() {
        if *link != 0 && ids.iter().filter(|&&id| id == *link).count() < 2 {
            *link = 0;
        }
    }
}

fn with_links(d: &DrDocument, links: &[u32]) -> Option<DrDocument> {
    let mut doc = d.clone();
    for (layer, &link) in doc.layers.iter_mut().zip(links) {
        layer.link = link;
    }
    let same = d
        .layers
        .iter()
        .zip(&doc.layers)
        .all(|(a, b)| a.link == b.link);
    (!same).then_some(doc).and_then(validated)
}

pub fn link_layers(d: &DrDocument, idx: &[usize]) -> Option<DrDocument> {
    let set = index_set(d, idx)?;
    if set.len() < 2 {
        return None;
    }
    let mut links: Vec<u32> = d.layers.iter().map(|l| l.link).collect();
    set.iter().for_each(|&i| links[i] = 0);
    let id = next_link_id(&links);
    set.iter().for_each(|&i| links[i] = id);
    prune_lone_links(&mut links);
    with_links(d, &links)
}

pub fn unlink_layers(d: &DrDocument, idx: &[usize]) -> Option<DrDocument> {
    let set = index_set(d, idx)?;
    let mut links: Vec<u32> = d.layers.iter().map(|l| l.link).collect();
    set.iter().for_each(|&i| links[i] = 0);
    prune_lone_links(&mut links);
    with_links(d, &links)
}

// ------------------------------------------------------------ the document's own --

const MAX_GUIDES: usize = 1024;

fn q4(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

fn extent_of(orientation: GuideOrientation, w: u32, h: u32) -> f64 {
    match orientation {
        GuideOrientation::Horizontal => f64::from(h),
        GuideOrientation::Vertical => f64::from(w),
    }
}

fn checked_position(orientation: GuideOrientation, position: f64, w: u32, h: u32) -> Option<f64> {
    if !position.is_finite() {
        return None;
    }
    let position = q4(position);
    (0.0..=extent_of(orientation, w, h))
        .contains(&position)
        .then_some(position)
}

fn guide_at(g: &[Guide], orientation: GuideOrientation, position: f64) -> Option<usize> {
    g.iter()
        .position(|guide| guide.orientation == orientation && guide.position == position)
}

pub fn normalized(mut g: Vec<Guide>) -> Vec<Guide> {
    g.retain(|guide| guide.position.is_finite());
    for guide in g.iter_mut() {
        guide.position = q4(guide.position);
    }
    g.sort_by(|a, b| {
        a.orientation
            .cmp(&b.orientation)
            .then(a.position.total_cmp(&b.position))
    });
    g.dedup_by(|a, b| a.orientation == b.orientation && a.position == b.position);
    g
}

#[derive(Clone, Copy, Debug)]
pub enum GuideEdit {
    Add(GuideOrientation, f64),
    Move(usize, f64),
    Remove(usize),
    Clear,
}

/// A list after one of the five mutators of a canvas `w` by `h`; `id` is a new guide's.
pub fn edited(g: &[Guide], edit: GuideEdit, id: u64, (w, h): (u32, u32)) -> Option<Vec<Guide>> {
    match edit {
        GuideEdit::Add(orientation, position) => {
            let position = checked_position(orientation, position, w, h)?;
            if guide_at(g, orientation, position).is_some() {
                return None;
            }
            if g.len() >= MAX_GUIDES {
                return None;
            }
            let mut guides = g.to_vec();
            guides.push(Guide {
                id,
                orientation,
                position,
            });
            Some(normalized(guides))
        }
        GuideEdit::Move(i, position) => {
            let guide = *g.get(i)?;
            let position = checked_position(guide.orientation, position, w, h)?;
            if position == guide.position {
                return None;
            }
            if guide_at(g, guide.orientation, position).is_some() {
                return None;
            }
            let mut guides = g.to_vec();
            guides[i] = Guide { position, ..guide };
            Some(normalized(guides))
        }
        GuideEdit::Remove(i) => {
            g.get(i)?;
            let mut guides = g.to_vec();
            guides.remove(i);
            Some(guides)
        }
        GuideEdit::Clear => {
            if g.is_empty() {
                return None;
            }
            Some(Vec::new())
        }
    }
}

pub fn with_guides(d: &DrDocument, edit: GuideEdit, id: u64) -> Option<DrDocument> {
    let guides = edited(&d.guides, edit, id, (d.width, d.height))?;
    let mut next = d.clone();
    next.guides = guides;
    Some(next)
}

pub fn origin_set(current: (f64, f64), x: f64, y: f64, (w, h): (u32, u32)) -> Option<(f64, f64)> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let (x, y) = (q4(x), q4(y));
    if !(0.0..=f64::from(w)).contains(&x) || !(0.0..=f64::from(h)).contains(&y) {
        return None;
    }
    if (x, y) == current {
        return None;
    }
    Some((x, y))
}

pub fn set_ruler_origin(d: &DrDocument, x: f64, y: f64) -> Option<DrDocument> {
    let ruler_origin = origin_set(d.ruler_origin, x, y, (d.width, d.height))?;
    let mut next = d.clone();
    next.ruler_origin = ruler_origin;
    Some(next)
}

pub fn samplers_valid(list: &[ColorSampler], w: u32, h: u32) -> bool {
    list.len() <= 10
        && list
            .iter()
            .all(|s| s.x < w && s.y < h && matches!(s.sample_size, 1 | 3 | 5))
}

pub fn with_color_samplers(d: &DrDocument, list: &[ColorSampler]) -> Option<DrDocument> {
    if !samplers_valid(list, d.width, d.height) || list == d.color_samplers() {
        return None;
    }
    let mut next = d.clone();
    let told: Vec<_> = list.iter().map(|s| (s.x, s.y, s.sample_size)).collect();
    next.p_set_private(&told, list.len(), host::mark(d));
    Some(next)
}

pub fn set_global_light(d: &DrDocument, light: GlobalLight) -> Option<DrDocument> {
    if !light.angle.is_finite() || !light.altitude.is_finite() {
        return None;
    }
    let light = light.sane();
    if light == d.global_light {
        return None;
    }
    let mut doc = d.clone();
    doc.global_light = light;
    Some(doc)
}

pub fn set_resolution(d: &DrDocument, x: f32, y: f32) -> Result<Option<DrDocument>, String> {
    if !x.is_finite() || !y.is_finite() || x <= 0.0 || y <= 0.0 {
        return Err("print resolution must be finite and positive".into());
    }
    let next = Resolution { x, y }.sane();
    if next == d.resolution {
        return Ok(None);
    }
    let mut out = d.clone();
    out.resolution = next;
    Ok(Some(out))
}

// ------------------------------------------------------------- the bindings' rules --

fn identity_of(mask: &Option<GrayRaster>) -> Option<u64> {
    mask.as_ref().map(GrayRaster::storage_identity)
}

/// Which of the document's records is the live one of entry `idx`.
pub fn live_vector_mask(d: &DrDocument, idx: usize) -> Option<host::VectorTold> {
    let layer = d.layers.get(idx)?;
    let records = host::vector_masks(d);
    let record = records.into_iter().find(|r| r.0 == layer.id)?;
    (identity_of(&layer.mask) == record.1).then_some(record)
}

fn identity(a: [f64; 6], b: [f64; 6]) -> [f64; 6] {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

fn determinant(m: [f64; 9]) -> f64 {
    m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6])
        + m[2] * (m[3] * m[7] - m[4] * m[6])
}

/// `source_transform::compose`, its two inverses only asked whether they are there.
pub fn compose(after: SourceTransform, before: SourceTransform) -> Result<SourceTransform, String> {
    const SINGULAR: &str = "source transform is nonfinite or singular";
    let matrix = |t: SourceTransform| match t {
        SourceTransform::Affine([a, b, c, d, tx, ty]) => [a, c, tx, b, d, ty, 0., 0., 1.],
        SourceTransform::Projective(matrix) => matrix,
    };
    if let (SourceTransform::Affine(a), SourceTransform::Affine(b)) = (after, before) {
        let m = identity(a, b);
        let det = m[0] * m[3] - m[1] * m[2];
        let finite = m.iter().all(|v| v.is_finite()) && det.is_finite();
        if !finite || det.abs() < 1e-9 {
            return Err(SINGULAR.into());
        }
        let [a, b, c, d, tx, ty] = m;
        let inverse = [
            d / det,
            -b / det,
            -c / det,
            a / det,
            (c * ty - d * tx) / det,
            (b * tx - a * ty) / det,
        ];
        if !inverse.iter().all(|v| v.is_finite()) {
            return Err(SINGULAR.into());
        }
        return Ok(SourceTransform::Affine(m));
    }
    let (a, b) = (matrix(after), matrix(before));
    let mut result = [0.; 9];
    for row in 0..3 {
        for col in 0..3 {
            result[row * 3 + col] = (0..3).map(|i| a[row * 3 + i] * b[i * 3 + col]).sum();
        }
    }
    if !result.iter().all(|v| v.is_finite()) || result[8].abs() < 1e-12 {
        return Err("composed source transform is nonfinite or singular".into());
    }
    let scale = result[8];
    for value in &mut result {
        *value /= scale;
    }
    let m = result;
    let adjugate = [
        m[4] * m[8] - m[5] * m[7],
        m[2] * m[7] - m[1] * m[8],
        m[1] * m[5] - m[2] * m[4],
        m[5] * m[6] - m[3] * m[8],
        m[0] * m[8] - m[2] * m[6],
        m[2] * m[3] - m[0] * m[5],
        m[3] * m[7] - m[4] * m[6],
        m[1] * m[6] - m[0] * m[7],
        m[0] * m[4] - m[1] * m[3],
    ];
    let there = adjugate.iter().all(|v| v.is_finite()) && determinant(m).abs() >= 1e-9;
    if !there {
        return Err(SINGULAR.into());
    }
    Ok(SourceTransform::Projective(result))
}

pub fn effective_source(layer: &Layer, profile: &Arc<IccProfile>) -> Option<RetainedSource8> {
    let source = layer.retained_source.as_ref()?;
    if layer.kind != LayerKind::Raster
        || layer.meta.is_some()
        || !LayerRaster::ptr_eq(&layer.pixels, &source.rendered)
        || profile.bytes() != source.rendered_profile.bytes()
    {
        return None;
    }
    let mut source = source.clone();
    let dx = f64::from(layer.offset.0) - f64::from(source.rendered_offset.0);
    let dy = f64::from(layer.offset.1) - f64::from(source.rendered_offset.1);
    let moved = SourceTransform::Affine([1., 0., 0., 1., dx, dy]);
    source.transform = compose(moved, source.transform).ok()?;
    source.rendered_offset = layer.offset;
    Some(source)
}

pub fn effective_warp(layer: &Layer, profile: &Arc<IccProfile>) -> Option<WarpBinding8> {
    let binding = layer.warp.as_ref()?;
    if !Arc::ptr_eq(profile, &binding.profile)
        || binding.source_mask.is_some()
            && layer.mask_properties.outside_coverage != binding.mask_outside
        || layer.mask_properties.linked != binding.linked_mask
            && binding.target == WarpTarget::Pixels
            && layer.mask.is_some()
    {
        return None;
    }
    if let Some(rendered) = &binding.rendered_pixels {
        if !LayerRaster::ptr_eq(rendered, &layer.pixels)
            || layer.offset != binding.rendered_offset
            || layer.meta.is_some()
            || layer.retained_source.is_some()
        {
            return None;
        }
    }
    if let Some(rendered) = &binding.rendered_mask {
        let actual = layer.mask.as_ref()?;
        if !GrayRaster::ptr_eq(rendered, actual)
            || layer.mask_properties.offset != binding.rendered_mask_offset
        {
            return None;
        }
    }
    Some(binding.clone())
}

pub fn effective_generated(layer: &Layer, profile: &Arc<IccProfile>) -> Option<GeneratedBinding8> {
    let binding = layer.generated.as_ref()?;
    let mask = layer.mask.as_ref()?;
    if layer.kind != LayerKind::Raster
        || binding.table.ink
        || !LayerRaster::ptr_eq(&layer.pixels, &binding.rendered)
        || layer.offset != binding.rendered_offset
        || profile.bytes() != binding.profile.bytes()
        || mask.dimensions() != binding.table.raster
        || layer.mask_properties.offset != (0, 0)
        || !host::is_generated_tag(layer.meta.as_deref())
    {
        return None;
    }
    Some(binding.clone())
}

pub fn detach_invalid_sources(d: &mut DrDocument) {
    let profile = Arc::clone(&d.profile);
    for layer in &mut d.layers {
        layer.retained_source = effective_source(layer, &profile);
        layer.warp = effective_warp(layer, &profile);
        layer.generated = effective_generated(layer, &profile);
    }
}

// ------------------------------------------------------------- whether an edit fits --

fn source_pixels(d: &DrDocument, capped: bool) -> Option<u64> {
    let live = d.layers.iter().enumerate();
    let live = live.filter_map(|(i, l)| Some((i, effective_source(l, &d.profile)?)));
    host::table_pixels(live.collect(), capped)
}

/// The live raster parts of vector masks that are planes of their own, as dimensions.
fn vector_mask_raster_dimensions(d: &DrDocument) -> Vec<(u32, u32)> {
    (0..d.layers.len())
        .filter_map(|idx| {
            let (_, _, raster) = live_vector_mask(d, idx)?;
            let (plane, dims) = raster?;
            (identity_of(&d.layers[idx].mask) != Some(plane)).then_some(dims)
        })
        .collect()
}

fn isolated_group_pixels(d: &DrDocument) -> u64 {
    let canvas = u64::from(d.width) * u64::from(d.height);
    let asks = |l: &&Layer| {
        l.kind == LayerKind::Group
            && (l.blend != BlendMode::PassThrough
                || !(l.opacity.is_nan() || l.opacity >= 1.0 || l.opacity.is_infinite())
                || (l.mask.is_some() && l.mask_enabled)
                || l.style.is_some()
                || l.clipped)
    };
    let asked = d.layers.iter().filter(asks);
    asked.fold(0u64, |sum, _| sum.saturating_add(canvas))
}

/// The pixels of its layers and its live sources' masters.
pub fn layer_total(d: &DrDocument) -> Option<u64> {
    let layers = d.layers.iter().map(|l| l.pixels.dimensions());
    Some(crate::drdc_capacity_oracle::total_pixels(layers).saturating_add(source_pixels(d, false)?))
}

pub fn mask_total(d: &DrDocument) -> u64 {
    use crate::drdc_capacity_oracle::total_pixels;
    let masks = d.layers.iter().filter_map(|l| l.mask.as_ref());
    total_pixels(masks.map(|m| m.dimensions()))
        .saturating_add(total_pixels(vector_mask_raster_dimensions(d)))
}

pub fn native_edit_fits(d: &DrDocument, next: &DrDocument, decoder: u64) -> bool {
    use crate::drdc_capacity_oracle as caps;
    let sizes = |d: &DrDocument| -> Vec<(u32, u32)> {
        d.layers.iter().map(|l| l.pixels.dimensions()).collect()
    };
    let (Some(before), Some(after)) = (source_pixels(d, false), source_pixels(next, true)) else {
        return false;
    };
    let largest = d.layers.iter().map(|l| l.pixels.byte_len()).max();
    let counted = |d: &DrDocument| [d.channels.len() as u32, d.width, d.height];
    let ([a, b, c], [x, y, z]) = (counted(d), counted(next));
    caps::layers_fit(
        &sizes(d),
        &sizes(next),
        [before, after],
        largest.unwrap_or(0),
        decoder,
    ) && next.layers.iter().all(|l| {
        l.mask
            .as_ref()
            .is_none_or(|m| host::mask_is_valid(l, m.dimensions()))
    }) && caps::edit_fits(
        [mask_total(d), mask_total(next)],
        [isolated_group_pixels(d), isolated_group_pixels(next)],
        [a, b, c, x, y, z],
    )
}
