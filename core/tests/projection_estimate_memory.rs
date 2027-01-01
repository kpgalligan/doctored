//! The 8-bit projection estimate (`render_scratch::projection_scratch_bytes`,
//! read through the resource report's `projection_scratch_estimate_bytes`)
//! bounds what the full frame allocates, measured under a tracked global
//! allocator: for each fixture the caches are evicted, the estimate read,
//! the peak reset to the live bytes, and `dr_doc_flattened` (or, for a group,
//! `dr_doc_layer_canvas_image`) run with its image still held. The peak above
//! that baseline must not exceed the estimate plus [`ALLOWANCE`].
//!
//! DECLARED before measuring: [`ALLOWANCE`] is 64 KiB, the unit lists and
//! compositor bookkeeping no term charges.
//!
//! The fixtures (640×480 unless named): (1) one plain layer, whose estimate
//! is exactly 20 B/px; (2) an isolated Normal group; (3) isolated ⊃
//! pass-through at 0.5 ⊃ isolated Multiply; (4) a pass-through group under a
//! feathered mask; (5) a group with a drop shadow and an outer glow; (6) an
//! isolated group as a clip base and an isolated group as a clip member; (7)
//! a masked isolated Multiply group; (8) knockout: Shallow in a pass-through
//! group, Deep in a clip unit, over a Background; (9) guided
//! Shadows/Highlights in a pass-through group and at the root; (10) the
//! crash-recovery document at 816×612 (three shape layers in a pass-through
//! group, one text layer); (11) an invisible group's raw projection; (13) a
//! canvas-sized Curves with Blend If and a Shallow knockout at the root;
//! (14) a Blend-If Curves as a clip base inside a pass-through group.
//!
//! (12), estimate only: the same document at 3264×2448 is charged its 20 B/px
//! base and one description parse, where the former formula charged 164 B/px.
//!
//! (15), the 8-bit REGIONAL plan (`dr_doc_render_region_plan`'s
//! `scratch_heap_bytes`) bounds what `dr_doc_render_region` allocates at
//! divisor 1 over the whole canvas, measured the same way and against the
//! same [`ALLOWANCE`], for a styled Curves inside a materialized group: a
//! 64×64 raster and a Curves whose own rect is 64×64 grouped, the group
//! drop-shadowed, so the group's buffers cover that corner and its shadow
//! while the unmasked Curves' shape — and what it composites with — is the
//! whole canvas. (15a) the Curves carrying a Shallow knockout, Blend If and
//! an outer glow of size 5; (15b) the Curves carrying only an outer glow of
//! size 40, whose planes dominate its charge. Declared before measuring, as
//! above.

use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

use doctored_core::doc::{BlendMode, DrDocument, GrayRaster};
use doctored_core::doc_mask::MaskProperties;
use doctored_core::ffi::dr_image_free;
use doctored_core::ffi_doc::{dr_doc_flattened, dr_doc_free, dr_doc_layer_canvas_image};
use doctored_core::ffi_regional::dr_doc_render_region;
use doctored_core::pixels::{GrayImage, Luma, Rgba, RgbaImage};

mod common;
#[path = "common/region_plan.rs"]
mod region_plan;
#[path = "common/resource_report.rs"]
mod resource_report;

use common::{adjust_meta, opaque_pattern, styled, take_err_string};

struct Tracked;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
fn added(bytes: usize) {
    let live = LIVE.fetch_add(bytes, Ordering::Relaxed) + bytes;
    PEAK.fetch_max(live, Ordering::Relaxed);
}
unsafe impl GlobalAlloc for Tracked {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            added(layout.size());
        }
        pointer
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            added(layout.size());
        }
        pointer
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(pointer, layout) }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let result = unsafe { System.realloc(pointer, layout, size) };
        if !result.is_null() {
            LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
            added(size);
        }
        result
    }
}
#[global_allocator]
static ALLOCATOR: Tracked = Tracked;

/// Declared before measuring (module doc).
const ALLOWANCE: u64 = 64 * 1024;
const W: u32 = 640;
const H: u32 = 480;
const BLEND_IF: &str =
    "\"blend_if\":{\"channel\":\"gray\",\"this_layer\":[0,0,128,128],\"underlying\":[0,0,255,255]}";
const CURVES: &str = "{\"rgb\":[[0,0],[128,170],[255,255]]}";

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ------------------------------------------------------------ fixtures --

fn background(w: u32, h: u32) -> DrDocument {
    DrDocument::from_pixels(opaque_pattern(w, h))
}

fn top(doc: &DrDocument) -> usize {
    doc.layers.len() - 1
}

/// A raster with anti-aliased holes, colour varied by `seed`.
fn holed(w: u32, h: u32, seed: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        let (dx, dy) = (
            ((x + 13 * seed) % 97) as f32 - 48.0,
            ((y + 7 * seed) % 83) as f32 - 41.0,
        );
        let a = (((dx * dx + dy * dy).sqrt() - 18.0) / 4.0 * 255.0).clamp(0.0, 255.0) as u8;
        Rgba([
            (x * 7 + seed * 40) as u8,
            (y * 3 + seed * 70) as u8,
            (160 + seed * 17) as u8,
            a,
        ])
    })
}

/// An opaque disc of diameter `side` on a transparent square.
fn disc(side: u32, rgb: [u8; 3]) -> RgbaImage {
    let r = side as f32 / 2.0;
    RgbaImage::from_fn(side, side, |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - r, y as f32 + 0.5 - r);
        let a = ((r - (dx * dx + dy * dy).sqrt()) * 255.0).clamp(0.0, 255.0) as u8;
        Rgba([rgb[0], rgb[1], rgb[2], a])
    })
}

fn gradient(w: u32, h: u32) -> GrayImage {
    GrayImage::from_fn(w, h, |x, y| {
        Luma([((x * 255) / (w - 1).max(1)) as u8 ^ (y * 9) as u8])
    })
}

fn with_raster(
    doc: &DrDocument,
    pixels: RgbaImage,
    offset: (i32, i32),
    blend: BlendMode,
    opacity: f32,
) -> DrDocument {
    let mut out = doc
        .adding_image_layer(top(doc), pixels, "Raster")
        .expect("add layer");
    let at = top(&out);
    let layer = &mut out.layers[at];
    layer.offset = offset;
    layer.blend = blend;
    layer.opacity = opacity;
    out
}

/// A canvas-sized transparent adjustment layer carrying `op` on top.
fn with_adjustment(doc: &DrDocument, op: &str, params: &str) -> DrDocument {
    let mut out = doc
        .adding_image_layer(top(doc), RgbaImage::new(doc.width, doc.height), op)
        .expect("add layer");
    let at = top(&out);
    out.layers[at].meta = Some(adjust_meta(op, params).into());
    out
}

/// An ENABLED canvas-sized mask on `idx` feathered by `feather`.
fn masked(doc: &DrDocument, idx: usize, feather: f32) -> DrDocument {
    let mut out = doc.clone();
    let mut properties = MaskProperties::at((0, 0));
    properties.feather = feather;
    let layer = &mut out.layers[idx];
    layer.mask = Some(GrayRaster::new(gradient(doc.width, doc.height)));
    layer.mask_enabled = true;
    layer.mask_properties = properties;
    out
}

fn grouped(doc: &DrDocument, idx: &[usize], blend: BlendMode) -> (DrDocument, usize) {
    let (mut doc, g, ..) = doc.group_layers(idx, "Group").expect("group");
    doc.layers[g].blend = blend;
    (doc, g)
}

/// Background plus two canvas-sized rasters.
fn two_leaves() -> DrDocument {
    let doc = with_raster(
        &background(W, H),
        holed(W, H, 1),
        (0, 0),
        BlendMode::Normal,
        0.9,
    );
    with_raster(&doc, holed(W, H, 2), (0, 0), BlendMode::Multiply, 0.8)
}

fn shape_meta(side: u32) -> String {
    format!(
        "{{\"type\":\"shape\",\"version\":1,\"kind\":\"ellipse\",\"w\":{side},\"h\":{side},\
         \"radius\":0,\"fill\":{{\"rgba\":[0.2,0.4,0.8,1]}},\"stroke\":null,\"flipped\":false}}"
    )
}

fn text_meta(size: u32) -> String {
    format!(
        "{{\"type\":\"text\",\"version\":3,\"text\":\"Doctored recovery\",\
         \"font\":\"Helvetica Neue\",\"size\":{size},\"rgba\":[0,0,0,1],\"alignment\":\"left\",\
         \"weight\":400,\"italic\":false,\"tracking\":0,\"leading\":0,\"baseline_shift\":0,\
         \"underline\":false,\"strikethrough\":false,\"wrap_width\":null,\"transform\":null}}"
    )
}

/// The crash-recovery document: a white canvas, three opaque discs of
/// diameter `disc_side` carrying shape descriptions inside a pass-through
/// group, and a `text_side` raster carrying a text description on top.
fn recovery_document(w: u32, h: u32, disc_side: u32, text_side: u32) -> DrDocument {
    let mut doc = DrDocument::from_pixels(RgbaImage::from_pixel(w, h, Rgba([255; 4])));
    for (i, rgb) in [[200, 40, 40], [40, 200, 40], [40, 40, 200]]
        .iter()
        .enumerate()
    {
        let offset = (
            (w / 8 + i as u32 * w / 4) as i32,
            (h / 4 + i as u32 * h / 8) as i32,
        );
        doc = with_raster(&doc, disc(disc_side, *rgb), offset, BlendMode::Normal, 1.0);
        let at = top(&doc);
        doc.layers[at].meta = Some(shape_meta(disc_side).into());
    }
    let (doc, _) = grouped(&doc, &[1, 2, 3], BlendMode::PassThrough);
    let mut doc = with_raster(
        &doc,
        holed(text_side * 4, text_side, 3),
        ((w / 3) as i32, (h / 10) as i32),
        BlendMode::Normal,
        1.0,
    );
    let at = top(&doc);
    doc.layers[at].meta = Some(text_meta(text_side).into());
    doc
}

/// The fixtures (module doc), each with what it measures: `None` the
/// projection, `Some(g)` group `g`'s raw projection.
fn fixtures() -> Vec<(&'static str, DrDocument, Option<usize>)> {
    let mut out = Vec::new();
    out.push(("(1) one plain layer", background(W, H), None));
    out.push((
        "(2) isolated group",
        grouped(&two_leaves(), &[1, 2], BlendMode::Normal).0,
        None,
    ));
    {
        let (doc, inner) = grouped(&two_leaves(), &[1, 2], BlendMode::Multiply);
        let doc = with_raster(&doc, holed(W, H, 4), (0, 0), BlendMode::Screen, 0.7);
        let (mut doc, pass) = grouped(&doc, &[inner, inner + 1], BlendMode::PassThrough);
        doc.layers[pass].opacity = 0.5;
        let (doc, _) = grouped(&doc, &[pass], BlendMode::Normal);
        out.push((
            "(3) isolated > pass-through 0.5 > isolated Multiply",
            doc,
            None,
        ));
    }
    {
        let (doc, g) = grouped(&two_leaves(), &[1, 2], BlendMode::PassThrough);
        out.push((
            "(4) feathered pass-through group",
            masked(&doc, g, 3.0),
            None,
        ));
    }
    {
        let doc = with_raster(
            &background(W, H),
            holed(300, 200, 5),
            (80, 60),
            BlendMode::Normal,
            1.0,
        );
        let doc = with_raster(
            &doc,
            holed(260, 220, 6),
            (260, 180),
            BlendMode::Multiply,
            0.9,
        );
        let (doc, g) = grouped(&doc, &[1, 2], BlendMode::Normal);
        let style = "{\"effects\":[{\"type\":\"drop_shadow\",\"distance\":6,\"size\":8},\
                     {\"type\":\"outer_glow\",\"size\":5}]}";
        out.push((
            "(5) group with drop shadow and outer glow",
            styled(&doc, g, style),
            None,
        ));
    }
    {
        let (doc, g1) = grouped(&two_leaves(), &[1, 2], BlendMode::Normal);
        let mut doc = with_raster(&doc, holed(W, H, 7), (0, 0), BlendMode::Screen, 0.8);
        doc.layers[g1 + 1].clipped = true;
        let doc = with_raster(
            &doc,
            holed(W - 80, H - 60, 8),
            (40, 30),
            BlendMode::Normal,
            1.0,
        );
        let doc = with_raster(&doc, holed(W, H, 9), (0, 0), BlendMode::Normal, 1.0);
        let at = top(&doc);
        let doc = with_raster(&doc, holed(W, H, 10), (0, 0), BlendMode::Overlay, 0.7);
        let (mut doc, g2) = grouped(&doc, &[at, at + 1], BlendMode::Normal);
        doc.layers[g2].clipped = true;
        out.push(("(6) group clip base, group clip member", doc, None));
    }
    {
        let (doc, g) = grouped(&two_leaves(), &[1, 2], BlendMode::Multiply);
        out.push((
            "(7) masked isolated Multiply group",
            masked(&doc, g, 0.0),
            None,
        ));
    }
    {
        let doc = with_raster(
            &background(W, H),
            holed(W, H, 11),
            (0, 0),
            BlendMode::Normal,
            1.0,
        );
        let doc = with_raster(
            &doc,
            holed(W - 60, H - 40, 12),
            (30, 20),
            BlendMode::Normal,
            1.0,
        );
        let doc = styled(&doc, 2, "{\"knockout\":\"shallow\",\"fill_opacity\":0.5}");
        let (doc, g) = grouped(&doc, &[1, 2], BlendMode::PassThrough);
        let doc = with_raster(
            &doc,
            holed(W - 100, H - 80, 13),
            (50, 40),
            BlendMode::Normal,
            1.0,
        );
        let mut doc = with_raster(&doc, holed(W, H, 14), (0, 0), BlendMode::Normal, 1.0);
        let member = top(&doc);
        doc.layers[member].clipped = true;
        let doc = styled(&doc, member, "{\"knockout\":\"deep\",\"fill_opacity\":0.4}");
        assert!(g < member);
        out.push((
            "(8) knockout: Shallow in a group, Deep in a clip unit",
            doc,
            None,
        ));
    }
    {
        let doc = with_raster(
            &background(W, H),
            holed(W, H, 15),
            (0, 0),
            BlendMode::Normal,
            1.0,
        );
        let doc = with_adjustment(&doc, "shadows_highlights", "{}");
        let (doc, _) = grouped(&doc, &[1, 2], BlendMode::PassThrough);
        let doc = with_adjustment(&doc, "shadows_highlights", "{}");
        out.push((
            "(9) guided Shadows/Highlights in a group and at the root",
            doc,
            None,
        ));
    }
    out.push((
        "(10) the crash-recovery document at 816x612",
        recovery_document(816, 612, 110, 60),
        None,
    ));
    {
        let (mut doc, g) = grouped(&two_leaves(), &[1, 2], BlendMode::Normal);
        doc.layers[g].visible = false;
        out.push(("(11) an invisible group's raw projection", doc, Some(g)));
    }
    {
        let doc = with_adjustment(&background(W, H), "curves", CURVES);
        let style = format!("{{\"knockout\":\"shallow\",{BLEND_IF}}}");
        out.push((
            "(13) Blend-If knockout Curves at the root",
            styled(&doc, 1, &style),
            None,
        ));
    }
    {
        let doc = with_raster(
            &background(W, H),
            holed(W, H, 16),
            (0, 0),
            BlendMode::Normal,
            1.0,
        );
        let doc = with_adjustment(&doc, "curves", CURVES);
        let doc = styled(&doc, 2, &format!("{{{BLEND_IF}}}"));
        let mut doc = with_raster(
            &doc,
            holed(W - 40, H - 40, 17),
            (20, 20),
            BlendMode::Normal,
            0.8,
        );
        doc.layers[3].clipped = true;
        let (doc, _) = grouped(&doc, &[1, 2, 3], BlendMode::PassThrough);
        out.push((
            "(14) Blend-If Curves clip base in a pass-through group",
            doc,
            None,
        ));
    }
    out
}

// ---------------------------------------------------------- measurement --

/// The resource report's `projection_scratch_estimate_bytes` for `handle`.
fn estimate(handle: *const DrDocument) -> u64 {
    resource_report::report(&[handle], &[], &[], &[], 0, 0).expect("a resource report")
        ["projection_scratch_estimate_bytes"]
        .as_u64()
        .unwrap()
}

/// (estimate, measured peak above the live baseline).
fn measure(what: &str, doc: DrDocument, group: Option<usize>) -> (u64, u64) {
    let handle = Box::into_raw(Box::new(doc));
    resource_report::evict(&[handle as *const DrDocument]).expect("an eviction report");
    let estimate = estimate(handle);
    let baseline = LIVE.load(Ordering::Relaxed);
    PEAK.store(baseline, Ordering::Relaxed);
    let mut err = ptr::null_mut();
    let image = match group {
        None => unsafe { dr_doc_flattened(handle, 0, ptr::null(), &mut err) },
        Some(g) => unsafe { dr_doc_layer_canvas_image(handle, g) },
    };
    let peak = (PEAK.load(Ordering::Relaxed) - baseline) as u64;
    assert!(!image.is_null(), "{what}: {}", take_err_string(err));
    unsafe {
        dr_image_free(image);
        dr_doc_free(handle);
    }
    eprintln!("{what}: peak {peak} bytes, estimate {estimate} bytes");
    (estimate, peak)
}

#[test]
fn the_estimate_bounds_the_full_frame_peak() {
    let _serial = serial();
    let n = u64::from(W) * u64::from(H);
    let mut misses = Vec::new();
    for (what, doc, group) in fixtures() {
        let (estimate, peak) = measure(what, doc, group);
        if what.starts_with("(1)") {
            assert_eq!(estimate, 20 * n, "a plain document stays at 20 B/px");
        }
        if peak > estimate + ALLOWANCE {
            misses.push(format!(
                "{what}: peak {peak} > estimate {estimate} + {ALLOWANCE}"
            ));
        }
    }
    assert!(misses.is_empty(), "{misses:#?}");
}

/// (15)'s documents (module doc): a 64×64 raster and a Curves styled
/// `curves` whose own rect is 64×64, grouped (Normal), the group
/// drop-shadowed.
fn styled_curves_in_a_shadowed_group(curves: &str) -> DrDocument {
    let doc = with_raster(
        &background(W, H),
        holed(64, 64, 18),
        (0, 0),
        BlendMode::Normal,
        1.0,
    );
    let mut doc = doc
        .adding_image_layer(top(&doc), RgbaImage::new(64, 64), "curves")
        .expect("add layer");
    doc.layers[2].meta = Some(adjust_meta("curves", CURVES).into());
    let doc = styled(&doc, 2, curves);
    let (doc, g) = grouped(&doc, &[1, 2], BlendMode::Normal);
    styled(
        &doc,
        g,
        "{\"effects\":[{\"type\":\"drop_shadow\",\"distance\":6,\"size\":8}]}",
    )
}

#[test]
fn the_regional_plan_bounds_a_styled_adjustment_in_a_materialized_group() {
    let _serial = serial();
    let fixtures = [
        (
            "(15a) a Shallow Blend-If Curves with an outer glow in a shadowed group",
            format!(
                "{{\"knockout\":\"shallow\",{BLEND_IF},\
                 \"effects\":[{{\"type\":\"outer_glow\",\"size\":5}}]}}"
            ),
        ),
        (
            "(15b) a Curves with an outer glow of size 40 in a shadowed group",
            "{\"effects\":[{\"type\":\"outer_glow\",\"size\":40}]}".to_string(),
        ),
    ];
    let mut misses = Vec::new();
    for (what, curves) in fixtures {
        let doc = styled_curves_in_a_shadowed_group(&curves);
        let plan = region_plan::byte(&doc, (0, 0, W, H), 1, u64::MAX)
            .unwrap_or_else(|e| panic!("{what}: the plan refused: {e}"))["scratch_heap_bytes"]
            .as_u64()
            .unwrap();
        let handle = Box::into_raw(Box::new(doc));
        resource_report::evict(&[handle as *const DrDocument]).expect("an eviction report");
        let baseline = LIVE.load(Ordering::Relaxed);
        PEAK.store(baseline, Ordering::Relaxed);
        let mut err = ptr::null_mut();
        let image =
            unsafe { dr_doc_render_region(handle, 0, 0, W, H, 1, u64::MAX, ptr::null(), &mut err) };
        let peak = (PEAK.load(Ordering::Relaxed) - baseline) as u64;
        assert!(!image.is_null(), "{what}: {}", take_err_string(err));
        unsafe {
            dr_image_free(image);
            dr_doc_free(handle);
        }
        eprintln!("{what}: peak {peak} bytes, plan {plan} bytes");
        if peak > plan + ALLOWANCE {
            misses.push(format!("{what}: peak {peak} > plan {plan} + {ALLOWANCE}"));
        }
    }
    assert!(misses.is_empty(), "{misses:#?}");
}

/// The former formula on this document, restated: 20 B/px, 56 B/px per
/// nesting level plus one for any group, 32 B/px for any description.
fn former_estimate(n: u64, deepest: u64) -> u64 {
    20 * n + 56 * (deepest + 1) * n + 32 * n
}

#[test]
fn the_recovery_document_is_charged_its_base_and_one_parse() {
    let _serial = serial();
    let doc = recovery_document(3264, 2448, 440, 240);
    let n = 3264u64 * 2448;
    let longest = doc
        .layers
        .iter()
        .filter_map(|l| l.meta.as_ref().map(|m| m.len() as u64))
        .max()
        .unwrap();
    let handle = Box::into_raw(Box::new(doc));
    let got = estimate(handle);
    unsafe { dr_doc_free(handle) };
    let former = former_estimate(n, 1);
    eprintln!("(12) the crash-recovery document at 3264x2448: estimate {got} bytes, former formula {former} bytes");
    assert_eq!(got, 20 * n + 256 * longest);
}
