//! Batch 5-5b: the byte document's regional compositor, runs of samples through a resolved tree in Blood (`blood/composite_region.blood` and beside it), against
//! the Rust sampler it replaced (`composite_region_oracle`): the numbers of every sample before they are stored, and the bytes of a region as the app asks for one. What
//! a staged guide's cursors do is held to the whole canvas, whose walk shares none of it.

use std::ffi::CStr;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};

use doctored_core::blood::probe_region::{tree, Kind, Level, Node, Tree};
use doctored_core::doc::DrDocument;
use doctored_core::ffi::*;
use doctored_core::ffi_doc::dr_doc_flattened;
use doctored_core::ffi_regional::dr_doc_render_region;
use doctored_core::DrImage;

use crate::composite_region_oracle::sample;
use crate::random_stacks::{
    document, Draw, ADJUSTMENTS, GROUPS, KNOCKOUTS, LARGE, LINEAR, MASKS, STYLES,
};

/// The divisors a canvas view asks for and some it does not: within a stretch a raster is read whole, at its end, past it, and past any canvas.
const STEPS: [u32; 18] = [
    1,
    1,
    1,
    2,
    2,
    3,
    4,
    5,
    7,
    8,
    16,
    17,
    31,
    64,
    65,
    100,
    5000,
    u32::MAX,
];

fn taken(image: *mut DrImage, err: *mut std::ffi::c_char) -> Result<Vec<u8>, String> {
    unsafe {
        if image.is_null() {
            assert!(!err.is_null());
            let why = CStr::from_ptr(err).to_string_lossy().into_owned();
            dr_string_free(err);
            return Err(why);
        }
        let count = dr_image_width(image) as usize * dr_image_height(image) as usize * 4;
        let px = std::slice::from_raw_parts(dr_image_pixels_rgba(image), count).to_vec();
        dr_image_free(image);
        Ok(px)
    }
}

/// A rectangle `(x, y, w, h)` of the canvas and a divisor.
type Ask = ((u32, u32, u32, u32), u32);

fn region(doc: &DrDocument, ((x, y, w, h), step): Ask) -> Result<Vec<u8>, String> {
    let (most, mut err) = (u64::MAX, ptr::null_mut());
    let made = unsafe { dr_doc_render_region(doc, x, y, w, h, step, most, ptr::null(), &mut err) };
    taken(made, err)
}

/// A part of `0..n`: all of it, one of them, at either end, or any.
fn part(r: &mut Draw, n: u32) -> (u32, u32) {
    let any = r.to(n.into()) as u32;
    match r.to(5) {
        0 => (0, n),
        1 => (any, 1),
        2 => (n - 1, 1),
        _ => (any, 1 + r.to((n - any).into()) as u32),
    }
}

fn ask(r: &mut Draw, doc: &DrDocument) -> Ask {
    let ((x, w), (y, h)) = (part(r, doc.width), part(r, doc.height));
    ((x, y, w, h), STEPS[r.to(STEPS.len() as u64) as usize])
}

/// Each run of `ask` in Blood and by the oracle, bit for bit.
fn same_numbers(tree: &Tree<'_>, ((x, y, w, h), step): Ask, rows: u32, case: &str) {
    let across = w.div_ceil(step) as usize;
    for j in (0..h.div_ceil(step)).step_by(h.div_ceil(step).div_ceil(rows) as usize) {
        let origin = (i64::from(x), i64::from(y + j * step));
        let mut acc = vec![[0.0f32; 4]; across];
        tree.run(&mut acc, origin, step.into());
        for (i, live) in acc.iter().enumerate() {
            let at = (origin.0 + i as i64 * i64::from(step), origin.1);
            let old = sample(tree, at);
            assert_eq!(
                live.map(f32::to_bits),
                old.map(f32::to_bits),
                "{case}, {at:?} of a run by {step}: {live:?}, was {old:?}"
            );
        }
    }
}

/// What the trees compared had in them, so that a test that stopped making one of these fails.
const SEEN: [&str; 13] = [
    "a group apart",
    "a pass-through group",
    "a clipped run",
    "an adjustment",
    "an adjustment whose mask reaches outside",
    "a style without effects",
    "effects",
    "a package",
    "a routed style",
    "grouped interiors",
    "an inside band with an outer half",
    "a pass-through group gated by its mask alone",
    "a Background",
];

fn look(level: Level<'_>, seen: &mut [bool]) {
    let node = |node: Node<'_>, seen: &mut [bool]| {
        match node.kind() {
            Kind::Isolated(_, level) => {
                seen[0] = true;
                look(level, seen);
            }
            Kind::PassThrough(level) => {
                seen[1] = true;
                seen[11] |= node.opacity() == 1.0 && node.mask((0, 0)).is_some();
                look(level, seen);
            }
            Kind::Adjustment => {
                seen[3] = true;
                seen[4] |= node.reaches();
            }
            Kind::Raster => {}
        }
        let Some(style) = node.style() else { return };
        let (facts, planes) = (style.facts(), style.planes());
        seen[5] |= planes.is_none();
        seen[6] |= planes.is_some();
        seen[7] |= facts.package;
        seen[8] |= facts.routed;
        seen[9] |= facts.grouped;
        seen[10] |= planes.is_some_and(|p| p.interior.iter().any(|c| c.outer.is_some()));
    };
    for unit in level.units() {
        seen[2] |= !unit.steps.is_empty();
        node(unit.base, seen);
        for member in unit.steps.iter().flatten() {
            node(*member, seen);
        }
    }
}

/// `COUNT` documents from `from` on, each in runs of `asks` regions of `rows` rows: how many had a tree, and how often each of `SEEN` was there.
fn trees(
    from: u64,
    count: u64,
    asks: u32,
    rows: u32,
    what: impl Fn(u64) -> u32 + Sync,
) -> (u64, [u64; 13]) {
    let compared = AtomicU64::new(0);
    let seen = [const { AtomicU64::new(0) }; 13];
    std::thread::scope(|scope| {
        for t in 0..4 {
            let (compared, seen, what) = (&compared, &seen, &what);
            scope.spawn(move || {
                for seed in (from + t..from + count).step_by(4) {
                    let doc = document(seed, what(seed));
                    let r = &mut Draw(seed | 1);
                    // A stack a region refuses, or one with a staged guide.
                    let _ = tree(&doc, |tree| {
                        for _ in 0..asks {
                            let case = format!("document {seed} of {}", what(seed));
                            same_numbers(tree, ask(r, &doc), rows, &case);
                        }
                        let mut has = [false; 13];
                        look(tree.root(), &mut has);
                        has[12] = tree.background();
                        for (count, has) in seen.iter().zip(has) {
                            count.fetch_add(has.into(), Ordering::Relaxed);
                        }
                        compared.fetch_add(1, Ordering::Relaxed);
                    });
                }
            });
        }
    });
    (compared.into_inner(), seen.map(AtomicU64::into_inner))
}

#[test]
fn blood_a_region_samples_as_the_rust_did() {
    let every = ADJUSTMENTS | MASKS | STYLES | GROUPS | LINEAR;
    let what =
        |seed: u64| (seed as u32 % 32) & every | if seed.is_multiple_of(3) { KNOCKOUTS } else { 0 };
    let (compared, seen) = trees(7_000_000, 24_000, 3, 4, what);
    println!("{compared} documents; {seen:?}");
    assert!(compared > 16_000);
    for (name, seen) in SEEN.iter().zip(seen) {
        // A Background is a canvas-sized bottom layer under a knockout.
        let least = if *name == "a Background" { 20 } else { 100 };
        assert!(seen > least, "only {seen} documents had {name}");
    }
}

/// Styles at the base of clipped runs and in groups, which the mixture above seldom has: a run of hidden members alone, a band under a knockout that
/// shows one backdrop or the other.
#[test]
fn blood_a_styled_region_samples_as_the_rust_did() {
    let (compared, _) = trees(7_200_000, 70_000, 2, 2, |_| GROUPS | STYLES | KNOCKOUTS);
    assert!(compared > 50_000, "{compared}");
}

/// Runs longer than Blood takes at a time, over tiles' edges.
#[test]
fn blood_a_region_of_several_tiles_as_the_rust() {
    let every = ADJUSTMENTS | MASKS | STYLES | GROUPS | LARGE | KNOCKOUTS;
    let what = |seed: u64| every | if seed.is_multiple_of(4) { LINEAR } else { 0 };
    let (compared, _) = trees(7_500_000, 240, 4, 3, what);
    assert!(compared > 60, "{compared}");
}

/// Regions as the app asks for them, against the whole canvas at the same pixels: every adjustment, so staged guides too, at the root, in groups of both kinds and
/// in clipped runs. Documents without a routed style, where the two never differed (`blood_compositor`).
#[test]
fn blood_a_region_is_the_whole_canvas_there() {
    let compared = AtomicU64::new(0);
    std::thread::scope(|scope| {
        for t in 0..4 {
            let compared = &compared;
            scope.spawn(move || {
                for seed in (7_800_000 + t..7_800_000 + 16_000).step_by(4) {
                    let large = if seed % 400 < 4 { LARGE } else { 0 };
                    let doc = document(seed, (seed as u32 % 32) & !STYLES | ADJUSTMENTS | large);
                    let whole = unsafe {
                        let mut err = ptr::null_mut();
                        taken(
                            dr_doc_flattened(&*doc, u64::MAX, ptr::null(), &mut err),
                            err,
                        )
                    };
                    let whole = whole.unwrap();
                    let r = &mut Draw(seed | 1);
                    for _ in 0..3 {
                        let ask = ask(r, &doc);
                        let Ok(region) = region(&doc, ask) else {
                            break;
                        };
                        let ((x, y, w, h), step) = ask;
                        let mut there = Vec::with_capacity(region.len());
                        for j in (y..y + h).step_by(step as usize) {
                            for i in (x..x + w).step_by(step as usize) {
                                let at = (j as usize * doc.width as usize + i as usize) * 4;
                                there.extend_from_slice(&whole[at..at + 4]);
                            }
                        }
                        assert!(region == there, "document {seed}, {ask:?}");
                        compared.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }
    });
    assert!(compared.into_inner() > 30_000);
}
