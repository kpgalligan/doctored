//! A displacement lattice's rules and bounds as they were before Phase 4.8 (`core/src/warp.rs`), over the live `WarpField`; with
//! them a mask's numbers (`doc_mask.rs`) and a stack's structure (`doc_group.rs`).

use std::ops::Range;
use std::sync::Arc;

use doctored_core::blood::probe_drdc_read::{Rect, Warped};
use doctored_core::warp::WarpField;

const MAX_PIXELS: u64 = 100_000_000;

/// The largest Jacobian row sum a cell may have.
const CONTRACTION_BOUND: f64 = 0.5;
/// The largest displacement a node may have, in either direction.
const MAX_DISPLACEMENT: f64 = 30_000.0;

pub fn validate(field: &WarpField) -> Result<(), String> {
    if !(2..=16).contains(&field.columns) || !(2..=16).contains(&field.rows) {
        return Err("warp lattice dimensions must each be in 2...16".into());
    }
    if field.displacements.len() != (field.columns * field.rows) as usize {
        return Err("warp displacement count differs from lattice dimensions".into());
    }
    if field
        .displacements
        .iter()
        .flat_map(|v| v.iter())
        .any(|v| !v.is_finite() || v.abs() > MAX_DISPLACEMENT)
    {
        return Err("warp displacement must be finite and within 30000 pixels".into());
    }
    Ok(())
}

pub fn identity(field: &WarpField) -> bool {
    field
        .displacements
        .iter()
        .all(|v| v[0] == 0.0 && v[1] == 0.0)
}

fn node(field: &WarpField, x: usize, y: usize) -> [f64; 2] {
    field.displacements[y * field.columns as usize + x]
}

/// One component's Jacobian row sum in the cell whose top-left node is
/// (x, y), over `rect`: the worst partial derivative along each axis.
fn cell_sum(field: &WarpField, rect: Rect, x: usize, y: usize, component: usize) -> f64 {
    let sx = (field.columns - 1) as f64 / f64::from(rect.2);
    let sy = (field.rows - 1) as f64 / f64::from(rect.3);
    let a = node(field, x, y)[component];
    let b = node(field, x + 1, y)[component];
    let c = node(field, x, y + 1)[component];
    let d = node(field, x + 1, y + 1)[component];
    (b - a).abs().max((d - c).abs()) * sx + (c - a).abs().max((d - b).abs()) * sy
}

/// Every cell and component of a valid field past the bound over `rect`,
/// row-major, dx before dy.
fn contraction_faults(field: &WarpField, rect: Rect) -> Vec<[usize; 3]> {
    let mut faults = Vec::new();
    for row in 0..field.rows as usize - 1 {
        for column in 0..field.columns as usize - 1 {
            for component in 0..2 {
                if cell_sum(field, rect, column, row, component) > CONTRACTION_BOUND {
                    faults.push([column, row, component]);
                }
            }
        }
    }
    faults
}

pub fn node_range(
    field: &WarpField,
    rects: &[Rect],
    node: usize,
    component: usize,
) -> Option<[f64; 2]> {
    let columns = field.columns as usize;
    let (x, y) = (node % columns, node / columns);
    let cells_x = x.saturating_sub(1)..=x.min(columns - 2);
    let cells_y = y.saturating_sub(1)..=y.min(field.rows as usize - 2);
    let mut trial = field.clone();
    let mut excess = |value: f64| {
        Arc::make_mut(&mut trial.displacements)[node][component] = value;
        let mut worst = f64::NEG_INFINITY;
        for &rect in rects {
            for row in cells_y.clone() {
                for column in cells_x.clone() {
                    worst = worst.max(cell_sum(&trial, rect, column, row, component));
                }
            }
        }
        worst - CONTRACTION_BOUND
    };
    let (mut low, mut high) = (-MAX_DISPLACEMENT, MAX_DISPLACEMENT);
    // Two thirds remain each time: 60000 pixels reach binary64's spacing
    // well inside 200 steps.
    for _ in 0..200 {
        let third = (high - low) / 3.0;
        if excess(low + third) <= excess(high - third) {
            high -= third;
        } else {
            low += third;
        }
    }
    let inside = low + (high - low) / 2.0;
    if excess(inside) > 0.0 {
        return None;
    }
    let mut end = |limit: f64| {
        if excess(limit) <= 0.0 {
            return limit;
        }
        let (mut allowed, mut refused) = (inside, limit);
        loop {
            let middle = allowed + (refused - allowed) / 2.0;
            if middle == allowed || middle == refused {
                return allowed;
            }
            if excess(middle) <= 0.0 {
                allowed = middle;
            } else {
                refused = middle;
            }
        }
    };
    Some([end(-MAX_DISPLACEMENT), end(MAX_DISPLACEMENT)])
}

pub fn validate_for_rect(field: &WarpField, rect: Rect) -> Result<(), String> {
    validate(field)?;
    if contraction_faults(field, rect).is_empty() {
        Ok(())
    } else {
        Err("warp field exceeds the non-folding contraction bound".into())
    }
}

/// The displaced lattice over `rect`, row-major.
fn points(field: &WarpField, rect: Rect) -> Vec<[f64; 2]> {
    let at = |origin: i32, length: u32, node: u32, nodes: u32| {
        f64::from(origin) + f64::from(length) * f64::from(node) / f64::from(nodes - 1)
    };
    (0..field.rows)
        .flat_map(|y| (0..field.columns).map(move |x| (x, y)))
        .map(|(x, y)| {
            let d = node(field, x as usize, y as usize);
            [
                at(rect.0, rect.2, x, field.columns) + d[0],
                at(rect.1, rect.3, y, field.rows) + d[1],
            ]
        })
        .collect()
}

pub fn bounds(field: &WarpField, rect: Rect) -> Result<Rect, String> {
    validate_for_rect(field, rect)?;
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for p in points(field, rect) {
        for c in 0..2 {
            min[c] = min[c].min(p[c]);
            max[c] = max[c].max(p[c]);
        }
    }
    let low = [min[0].floor(), min[1].floor()];
    let high = [max[0].ceil(), max[1].ceil()];
    if low
        .iter()
        .chain(high.iter())
        .any(|v| !v.is_finite() || *v < i32::MIN as f64 || *v > i32::MAX as f64)
    {
        return Err("warp destination exceeds signed coordinate bounds".into());
    }
    let w = high[0] - low[0];
    let h = high[1] - low[1];
    if w < 1.0 || h < 1.0 || w * h > MAX_PIXELS as f64 {
        return Err("warp destination exceeds the native pixel limit".into());
    }
    Ok((low[0] as i32, low[1] as i32, w as u32, h as u32))
}

pub fn warped(field: &WarpField, rect: Rect) -> Warped {
    let valid = validate(field);
    let (mut faults, mut nodes) = (Vec::new(), Vec::new());
    if valid.is_ok() {
        faults = contraction_faults(field, rect);
        nodes.extend(points(field, rect).iter().map(|p| p.map(f64::to_bits)));
    }
    Warped {
        valid,
        identity: identity(field),
        faults,
        valid_for: validate_for_rect(field, rect),
        points: nodes,
        bounds: bounds(field, rect),
    }
}

// ---------------------------------------------------------------- a mask's numbers --

const MAX_MASK_FEATHER: f32 = 1000.0;

/// How far the one blur reads (`style_plane_ops.rs`).
fn blur_reach(sigma: f32) -> u32 {
    if sigma.is_nan() || sigma <= 0.0 {
        return 0;
    }
    let radius = |sigma: f32| ((sigma - 0.8) / 0.3 + 1.0).max(0.5).ceil() as u32;
    let f = match sigma {
        ..=3.0 => return radius(sigma).wrapping_add(1),
        ..=6.0 => 2,
        ..=12.0 => 4,
        _ => 8_u32,
    };
    let k = f as f32;
    let reduced = (sigma * sigma - k * k / 3.0).max(0.0).sqrt() / k;
    f.wrapping_mul(radius(reduced).wrapping_add(1 + 2))
}

pub fn sigma(feather: f32) -> f32 {
    if feather == 0.0 {
        0.0
    } else {
        0.3 * (feather - 1.0) + 0.8
    }
}

pub fn padded_dimensions(feather: f32, (w, h): (u32, u32)) -> Option<(u32, u32, u32)> {
    let pad = blur_reach(sigma(feather));
    let pw = w.checked_add(pad.checked_mul(2)?)?;
    let ph = h.checked_add(pad.checked_mul(2)?)?;
    (w > 0 && h > 0 && u64::from(pw) * u64::from(ph) <= MAX_PIXELS).then_some((pw, ph, pad))
}

pub fn valid_mask(density: f32, feather: f32, outside: u8, dimensions: (u32, u32)) -> bool {
    matches!(outside, 0 | 255)
        && density.is_finite()
        && (0.0..=1.0).contains(&density)
        && feather.is_finite()
        && (0.0..=MAX_MASK_FEATHER).contains(&feather)
        && padded_dimensions(feather, dimensions).is_some()
}

// -------------------------------------------------------------- a stack's structure --

pub const MAX_GROUP_DEPTH: u16 = 10;

/// `entries` are each a depth and whether it is a group.
pub fn validate_structure(entries: &[(u16, bool)]) -> bool {
    if entries.iter().any(|l| l.0 > MAX_GROUP_DEPTH) {
        return false;
    }
    valid_level(entries, 0..entries.len(), 0)
}

fn valid_level(entries: &[(u16, bool)], range: Range<usize>, depth: u16) -> bool {
    let end = range.end;
    let mut start = range.start;
    for i in range {
        let entry_depth = entries[i].0;
        if entry_depth < depth {
            return false; // an entry shallower than the level it sits in
        }
        if entry_depth == depth {
            if start < i {
                // A non-empty run belongs to this entry: only a group may
                // close one, and the run must itself be a valid level.
                if !entries[i].1 || !valid_level(entries, start..i, depth + 1) {
                    return false;
                }
            }
            start = i + 1;
        }
    }
    start == end
}
