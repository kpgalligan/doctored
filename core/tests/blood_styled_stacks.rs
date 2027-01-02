//! Batch 5-B4: a styled entry of the byte document's stack, whole in Blood (`blood/style_walk.blood`, `style_knockout.blood`), against the Rust it replaced
//! (`styled_compositor_oracle`): effects by their own blends below and inside, packages by strips, units, clip runs, knockouts and what they show, and styled
//! groups and adjustments, as numbers, bytes, checkpoints, cancels and budgets (`stack_parity`).

use doctored_core::blood::probe_styled::{rules, shape, window};
use doctored_core::ffi_doc::{
    dr_doc_with_layer_blend_mode, dr_doc_with_layer_clipped, dr_doc_with_layer_offset,
    dr_doc_with_layer_opacity,
};

use crate::random_stacks::{
    document, Draw, ADJUSTMENTS, GROUPS, HEAVY, KNOCKOUTS, LARGE, MASKS, STYLES,
};
use crate::stack_parity::all_hold;
use crate::style_knockout_oracle::Rules;

const KINDS: [u32; 6] = [
    0,
    KNOCKOUTS | HEAVY,
    KNOCKOUTS | GROUPS,
    KNOCKOUTS | GROUPS | HEAVY | MASKS,
    KNOCKOUTS | ADJUSTMENTS | HEAVY,
    KNOCKOUTS | GROUPS | HEAVY | ADJUSTMENTS | MASKS,
];

#[test]
fn blood_a_styled_stack_composites_as_the_rust_did() {
    let what = |seed: u64| STYLES | KINDS[(seed % 6) as usize];
    let read = all_hold(20_000_000, 60_000, what, 0);
    assert!(read > 40_000, "{read} documents read");
}

/// A cancel at each of three checkpoints drawn for every document.
#[test]
fn blood_a_cancelled_styled_stack_stops_where_the_rust_did() {
    let what = |seed: u64| STYLES | KINDS[(seed % 6) as usize];
    let read = all_hold(21_000_000, 12_000, what, 3);
    assert!(read > 8_000, "{read} documents read");
}

/// Canvases of several tiles and packages of several strips.
#[test]
fn blood_a_large_styled_stack_composites_as_the_rust_did() {
    let what = |seed: u64| LARGE | STYLES | KINDS[(seed % 6) as usize];
    let read = all_hold(22_000_000, 120, what, 1);
    assert!(read > 80, "{read} documents read");
}

/// What an effect stack renders from: each byte of a padded plane, and the box of the layer's own pixels, the mask left out.
#[test]
fn blood_a_layers_shape_is_as_the_rust_had_it() {
    for seed in 23_000_000..23_003_000 {
        let large = if seed % 60 == 0 { LARGE } else { 0 };
        let d = document(seed, MASKS | large);
        for (index, layer) in d.layers.iter().enumerate() {
            let (pad, (w, h)) = ((seed + index as u64) as u32 % 5, layer.pixels.dimensions());
            let (px, live) = (layer.pixels.to_contiguous().unwrap(), shape(&d, index, pad));
            let across = (w + 2 * pad) as usize;
            let mut plane = vec![0u8; across * (h + 2 * pad) as usize];
            let mut found: Option<(i64, i64, i64, i64)> = None;
            for (i, rgba) in px.as_raw().chunks(4).enumerate() {
                let (x, y) = (i as u32 % w, i as u32 / w);
                let covered = live.mask.as_ref().map_or(rgba[3], |m| {
                    (f32::from(rgba[3]) * f32::from(m[i]) / 255.0).round() as u8
                });
                plane[(y + pad) as usize * across + (x + pad) as usize] = covered;
                if rgba[3] != 0 {
                    let (x, y) = (i64::from(x), i64::from(y));
                    let b = found.unwrap_or((x, y, x + 1, y + 1));
                    found = Some((b.0.min(x), b.1.min(y), b.2.max(x + 1), b.3.max(y + 1)));
                }
            }
            let case = format!("document {seed}, layer {index}");
            assert!(live.coverage == plane, "{case}");
            let told = (live.bounds, live.checkpoints);
            assert_eq!(told, (found, h.into()), "{case}");
        }
    }
}

/// Which entries punch through and to what, for a projection, a level, an export, a scratch plan and a merge.
#[test]
fn blood_what_a_knockout_reaches_is_as_the_rust_had_it() {
    let (mut backgrounds, mut wanted, mut merges) = (0, 0, 0);
    for seed in 24_000_000..24_040_000 {
        let mut d = document(seed, STYLES | KINDS[(seed % 6) as usize]);
        let (mut r, n) = (Draw(seed * 77 + 5), d.layers.len());
        unsafe {
            // Entry 0 a Background but for what one draw in ten spoils.
            if r.p(80) {
                d.set(dr_doc_with_layer_blend_mode(d.0, 0, 0));
                d.set(dr_doc_with_layer_opacity(d.0, 0, 1.0));
            }
            if r.p(60) {
                d.set(dr_doc_with_layer_clipped(d.0, 1, false));
            }
            if r.p(10) {
                let to = [(0, 1), (-1, 0), (3, 0)][r.to(3) as usize];
                d.set(dr_doc_with_layer_offset(d.0, 0, to.0, to.1));
            }
        }
        let cut: Vec<bool> = (0..r.to(n as u64 + 1)).map(|_| r.p(10)).collect();
        let mut members: Vec<usize> = (0..r.to(4)).map(|_| r.to(n as u64 + 1) as usize).collect();
        members.sort_unstable();
        members.dedup();
        let old = Rules {
            doc: &d,
            vetoed: r.p(5),
        };
        let now = rules(&d, &cut, old.vetoed, &members);
        let case = format!("document {seed}, merging {members:?}");
        assert_eq!(now.background, old.background(&cut), "{case}");
        assert_eq!(now.wants_background, old.wants_background(), "{case}");
        assert_eq!(now.snapshot_pixels, old.snapshot_pixels(), "{case}");
        let levels: Vec<bool> = (0..n).map(|i| old.level_wants_shallow(i)).collect();
        assert_eq!(now.level_wants_shallow, levels, "{case}");
        assert_eq!(now.reaching, old.reaching(), "{case}");
        assert!(!now.reaches, "{case}");
        assert_eq!(now.merge_wants, old.merge_wants(&members), "{case}");
        backgrounds += u32::from(now.background.is_some());
        wanted += u32::from(now.wants_background);
        merges += u32::from(now.merge_wants);
    }
    assert!(
        backgrounds > 4_000 && wanted > 15_000 && merges > 5_000,
        "{backgrounds} backgrounds, {wanted} wanted, {merges} merges"
    );
}

/// What a merge keeps of the backdrop a knockout showed: the captured plane where the merge's accumulator has it, nothing elsewhere.
#[test]
fn blood_a_merges_window_is_as_the_rust_cut_it() {
    let mut r = Draw(25);
    for round in 0..4_000 {
        let side = |r: &mut Draw| 1 + r.to(24) as u32;
        let far = |r: &mut Draw| match r.to(20) {
            0 => i32::MIN,
            1 => i32::MAX,
            _ => r.to(60) as i32 - 30,
        };
        let (size, dims) = ((side(&mut r), side(&mut r)), (side(&mut r), side(&mut r)));
        let (at, origin) = ((far(&mut r), far(&mut r)), (far(&mut r), far(&mut r)));
        let plane: Vec<[f32; 4]> = (0..size.0 * size.1)
            .map(|i| [i as f32 + 1.0, r.f() as f32, r.f() as f32, r.f() as f32])
            .collect();
        let mut old = Vec::new();
        for y in 0..i64::from(dims.1) {
            for x in 0..i64::from(dims.0) {
                let px = x + i64::from(origin.0) - i64::from(at.0);
                let py = y + i64::from(origin.1) - i64::from(at.1);
                let (w, h) = (i64::from(size.0), i64::from(size.1));
                let inside = (0..w).contains(&px) && (0..h).contains(&py);
                old.push(if inside {
                    plane[(py * w + px) as usize]
                } else {
                    [0.0; 4]
                });
            }
        }
        assert!(
            window(&plane, at, size, origin, dims) == old,
            "round {round}"
        );
    }
}
