//! The Layers panel's 8-bit scrub cache (`doc_scrub`), through the FFI only:
//! every tick `dr_scrub_cache_render` answers is compared byte for byte with
//! `dr_doc_flattened` of the same document (the oracle is the ordinary render
//! itself), and the cache's counts say what it built and what it reused — load
//! independent, no clock. Mounted in `suite_serial`: the planes live in the
//! process-wide resident-cache registry.

use std::ffi::{c_char, CString};
use std::ptr;

use doctored_core::doc::DrDocument;
use doctored_core::ffi::*;
use doctored_core::ffi_doc::*;
use doctored_core::ffi_evaluation::dr_doc_set_evaluation;
use doctored_core::ffi_group::dr_doc_group_layers;
use doctored_core::ffi_mask::{dr_doc_set_mask, dr_doc_set_mask_properties};
use doctored_core::ffi_scrub::*;
use doctored_core::ffi_style::dr_doc_set_layer_style;
use doctored_core::job_control::DrJobControl;
use doctored_core::{DrImage, DrScrubCache};

use crate::common;
use crate::serial;
use common::probe::cancelled_parked_at;
use common::*;

const W: u32 = 64;
const H: u32 = 48;

/// Counts as `(below_builds, adjusted_builds, reused_renders)`.
type Counts = (u64, u64, u64);

struct Doc(*mut DrDocument);

impl Drop for Doc {
    fn drop(&mut self) {
        unsafe { dr_doc_free(self.0) };
    }
}

impl Doc {
    /// `op` on this document, which must answer a new one.
    fn then(self, op: impl FnOnce(*const DrDocument) -> *mut DrDocument) -> Doc {
        let out = op(self.0);
        assert!(!out.is_null(), "a document edit failed");
        Doc(out)
    }

    /// `op` on this document, keeping it when the op changes nothing (the
    /// core's NULL for a value already held).
    fn then_or_keep(self, op: impl FnOnce(*const DrDocument) -> *mut DrDocument) -> Doc {
        let out = op(self.0);
        if out.is_null() {
            self
        } else {
            Doc(out)
        }
    }
}

struct Cache(*mut DrScrubCache);

impl Drop for Cache {
    fn drop(&mut self) {
        unsafe { dr_scrub_cache_free(self.0) };
    }
}

impl Cache {
    fn over(doc: &Doc, idx: usize) -> Cache {
        let cache = unsafe { dr_scrub_cache_create(doc.0, idx) };
        assert!(!cache.is_null(), "a scrub cache over {idx}");
        Cache(cache)
    }

    fn counts(&self) -> Counts {
        let (mut below, mut adjusted, mut reused) = (0, 0, 0);
        assert!(unsafe { dr_scrub_cache_counts(self.0, &mut below, &mut adjusted, &mut reused) });
        (below, adjusted, reused)
    }

    /// One tick, which must succeed.
    fn render(&self, doc: &Doc) -> Vec<u8> {
        let mut err: *mut c_char = ptr::null_mut();
        let image = unsafe { dr_scrub_cache_render(self.0, doc.0, 0, ptr::null(), &mut err) };
        assert!(!image.is_null(), "a scrub tick: {}", take_err_string(err));
        let pixels = img_pixels(image);
        unsafe { dr_image_free(image) };
        pixels
    }
}

fn image(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> *mut DrImage {
    let pixels: Vec<u8> = (0..w * h).flat_map(|i| f(i % w, i / w)).collect();
    let image = unsafe { dr_image_from_rgba(pixels.as_ptr(), w, h) };
    assert!(!image.is_null());
    image
}

/// The bottom layer: colour ramps over a checker of alpha 0, 96, 200 and
/// 255, so every rule for a transparent and a partial backdrop is reached.
fn backdrop(x: u32, y: u32) -> [u8; 4] {
    let alpha = [0, 96, 200, 255][((x / 8 + y / 8) % 4) as usize];
    [(x * 4) as u8, (y * 5) as u8, ((x + y) * 3) as u8, alpha]
}

fn document() -> Doc {
    let base = image(W, H, backdrop);
    let doc = unsafe { dr_doc_from_image(base) };
    unsafe { dr_image_free(base) };
    assert!(!doc.is_null());
    Doc(doc)
}

/// A `w` x `h` layer from `f` above entry `below`.
fn add(doc: Doc, below: usize, (w, h): (u32, u32), f: impl Fn(u32, u32) -> [u8; 4]) -> Doc {
    let layer = image(w, h, f);
    let name = CString::new("layer").unwrap();
    let out = doc.then(|d| unsafe { dr_doc_adding_image_layer(d, below, layer, name.as_ptr()) });
    unsafe { dr_image_free(layer) };
    out
}

/// An adjustment layer carrying `meta` above entry `below`.
fn add_adjustment(doc: Doc, below: usize, meta: &str) -> Doc {
    let doc = add(doc, below, (2, 2), |_, _| [255, 0, 255, 255]);
    with_meta(doc, below + 1, meta)
}

/// A raster above entry `below`: an opaque-to-soft ramp over the canvas.
fn add_raster(doc: Doc, below: usize) -> Doc {
    add(doc, below, (W, H), |x, y| {
        [200 - x as u8, 120, (y * 3) as u8, 90 + (x + y) as u8]
    })
}

fn with_meta(doc: Doc, idx: usize, meta: &str) -> Doc {
    let meta = CString::new(meta).unwrap();
    doc.then(|d| unsafe { dr_doc_with_layer_meta(d, idx, meta.as_ptr()) })
}

fn with_opacity(doc: Doc, idx: usize, opacity: f32) -> Doc {
    doc.then_or_keep(|d| unsafe { dr_doc_with_layer_opacity(d, idx, opacity) })
}

fn with_blend(doc: Doc, idx: usize, mode: i32) -> Doc {
    doc.then(|d| unsafe { dr_doc_with_layer_blend_mode(d, idx, mode) })
}

fn with_style(doc: Doc, idx: usize, json: &str) -> Doc {
    let json = CString::new(json).unwrap();
    let mut err: *mut c_char = ptr::null_mut();
    let out = unsafe { dr_doc_set_layer_style(doc.0, idx, json.as_ptr(), &mut err) };
    assert!(!out.is_null(), "a style: {}", take_err_string(err));
    Doc(out)
}

/// A mask on entry `idx` from a canvas-sized soft selection.
fn with_mask(doc: Doc, idx: usize) -> Doc {
    let selection: Vec<u8> = (0..W * H)
        .map(|i| ((i % W) * 255 / W).min(255) as u8)
        .collect();
    doc.then(|d| unsafe { dr_doc_adding_layer_mask(d, idx, 2, selection.as_ptr(), W, H) })
}

fn flat(doc: &Doc) -> Vec<u8> {
    flat_pixels(doc.0)
}

const STOPS: &str = r##"[{"position":0,"color":"#102040"},{"position":0.4,"color":"#c04020","opacity":0.7},{"position":1,"color":"#f0e0a0"}]"##;

fn legacy_map() -> String {
    adjust_meta(
        "gradient_map",
        &format!(r#"{{"gradient":{{"stops":{STOPS}}}}}"#),
    )
}

fn classic_map() -> String {
    adjust_meta(
        "gradient_map",
        &format!(r#"{{"method":"classic","gradient":{{"smoothness":0.6,"stops":{STOPS}}}}}"#),
    )
}

fn perceptual_map() -> String {
    adjust_meta(
        "gradient_map",
        &format!(r#"{{"method":"perceptual","gradient":{{"stops":{STOPS}}}}}"#),
    )
}

fn levels() -> String {
    adjust_meta("levels", r#"{"black":0.1,"white":0.9,"gamma":1.8}"#)
}

fn shadows_highlights() -> String {
    adjust_meta(
        "shadows_highlights",
        r#"{"shadows":{"amount":0.6,"tone":0.4},"highlights":{"amount":0.3},"radius":12,"color":0.3,"midtone_contrast":0.2}"#,
    )
}

/// The opacities a scrub runs through: down to 0 and back.
const TICKS: [f32; 5] = [0.8, 0.45, 0.0, 0.3, 0.65];

/// Scrubs entry `idx` through `TICKS` by `set`, each tick through `cache`
/// equal to the ordinary render; answers the document left.
fn scrub_with(
    mut doc: Doc,
    cache: &Cache,
    idx: usize,
    what: &str,
    set: impl Fn(Doc, usize, f32) -> Doc,
) -> Doc {
    for (tick, &value) in TICKS.iter().enumerate() {
        doc = set(doc, idx, value);
        assert!(
            cache.render(&doc) == flat(&doc),
            "{what}: tick {tick} at {value} differs from the ordinary render"
        );
    }
    doc
}

/// An Opacity scrub of entry `idx` over a fresh cache; answers its counts.
fn scrub(doc: Doc, idx: usize, what: &str) -> Counts {
    let cache = Cache::over(&doc, idx);
    let _doc = scrub_with(doc, &cache, idx, what, with_opacity);
    cache.counts()
}

/// Five ticks over one cache: one plane of each kind, four reuses.
const FAST: Counts = (1, 1, 4);
/// Five ticks with the planes below only.
const BELOW: Counts = (1, 0, 4);
/// The ordinary render on every tick.
const ORDINARY: Counts = (0, 0, 0);

#[test]
fn gradient_maps_scrub_equal_to_the_ordinary_render() {
    let _serial = serial();
    for (name, meta) in [
        ("legacy", legacy_map()),
        ("classic", classic_map()),
        ("perceptual", perceptual_map()),
    ] {
        let doc = add_adjustment(document(), 0, &meta);
        let doc = with_blend(add_raster(doc, 1), 2, BLEND_MULTIPLY);
        assert_eq!(scrub(doc, 1, name), FAST, "{name}");
    }
}

#[test]
fn a_five_tick_map_scrub_builds_each_plane_once() {
    let _serial = serial();
    let doc = add_raster(add_adjustment(document(), 0, &classic_map()), 1);
    let cache = Cache::over(&doc, 1);
    let _doc = scrub_with(doc, &cache, 1, "map", with_opacity);
    assert_eq!(cache.counts(), FAST);
}

#[test]
fn levels_and_a_guided_shadows_highlights_scrub_equal() {
    let _serial = serial();
    for (name, meta) in [
        ("levels", levels()),
        ("shadows/highlights", shadows_highlights()),
    ] {
        let doc = add_raster(add_adjustment(document(), 0, &meta), 1);
        assert_eq!(scrub(doc, 1, name), FAST, "{name}");
    }
}

#[test]
fn a_masked_offset_adjustment_in_overlay_and_dissolve_scrubs_equal() {
    let _serial = serial();
    for (name, mode) in [("overlay", BLEND_OVERLAY), ("dissolve", BLEND_DISSOLVE)] {
        let doc = add(document(), 0, (30, 20), |_, _| [0, 0, 0, 255]);
        let doc = with_meta(doc, 1, &classic_map());
        let doc = doc.then(|d| unsafe { dr_doc_with_layer_offset(d, 1, 11, 7) });
        let doc = with_blend(with_mask(doc, 1), 1, mode);
        assert_eq!(scrub(doc, 1, name), FAST, "{name}");
    }
}

#[test]
fn a_linear_light_document_scrubs_equal() {
    let _serial = serial();
    let doc = add_raster(add_adjustment(document(), 0, &legacy_map()), 1);
    let doc = with_blend(doc, 2, BLEND_SCREEN);
    let mut err: *mut c_char = ptr::null_mut();
    let linear = unsafe { dr_doc_set_evaluation(doc.0, 1, &mut err) };
    assert!(!linear.is_null(), "linear light: {}", take_err_string(err));
    let doc = Doc(linear);
    assert_eq!(scrub(doc, 1, "linear light"), FAST);
}

/// base, Levels, then a group of [raster, map] (pass-through), a raster on
/// top: the scrubbed raster sits inside the group at index 2.
fn grouped() -> Doc {
    let doc = add_adjustment(document(), 0, &levels());
    let doc = add_raster(doc, 1);
    let doc = add_adjustment(doc, 2, &perceptual_map());
    let name = CString::new("group").unwrap();
    let members = [2usize, 3];
    let mut group = 0usize;
    let doc = doc.then(|d| unsafe {
        dr_doc_group_layers(
            d,
            members.as_ptr(),
            members.len(),
            name.as_ptr(),
            &mut group,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
        )
    });
    assert_eq!(group, 4);
    add_raster(doc, 4)
}

#[test]
fn a_raster_inside_a_pass_through_and_an_isolated_group_scrubs_equal() {
    let _serial = serial();
    assert_eq!(scrub(grouped(), 2, "pass-through"), BELOW);
    let isolated = with_blend(grouped(), 4, BLEND_NORMAL);
    assert_eq!(scrub(isolated, 2, "isolated"), BELOW);
}

/// base, a raster base, a clipped raster member, a raster on top.
fn clipped() -> Doc {
    let doc = add_raster(add_raster(document(), 0), 1);
    let doc = doc.then(|d| unsafe { dr_doc_with_layer_clipped(d, 2, true) });
    add_raster(doc, 2)
}

#[test]
fn a_clip_base_and_its_member_scrub_equal() {
    let _serial = serial();
    assert_eq!(scrub(clipped(), 1, "the base"), BELOW);
    assert_eq!(scrub(clipped(), 2, "the member"), BELOW);
}

fn shadowed(fill: f32) -> String {
    format!(
        r#"{{"fill_opacity":{fill},"effects":[{{"type":"drop_shadow","size":4,"distance":3}}]}}"#
    )
}

#[test]
fn a_fill_scrub_on_a_styled_layer_scrubs_equal() {
    let _serial = serial();
    let doc = add_raster(add_adjustment(document(), 0, &classic_map()), 1);
    let doc = with_style(doc, 2, &shadowed(1.0));
    let cache = Cache::over(&doc, 2);
    let _doc = scrub_with(doc, &cache, 2, "fill", |doc, idx, fill| {
        with_style(doc, idx, &shadowed(fill))
    });
    assert_eq!(cache.counts(), BELOW);
}

#[test]
fn a_knockout_document_and_a_bottom_target_render_ordinarily() {
    let _serial = serial();
    let doc = add_raster(add_adjustment(document(), 0, &classic_map()), 1);
    let doc = with_style(doc, 2, r#"{"fill_opacity":0.5,"knockout":"deep"}"#);
    assert_eq!(scrub(doc, 1, "knockout"), ORDINARY);
    let doc = add_raster(add_adjustment(document(), 0, &classic_map()), 1);
    assert_eq!(scrub(doc, 0, "bottom"), ORDINARY);
}

#[test]
fn an_edit_below_a_new_map_and_a_mask_change_each_rebuild() {
    let _serial = serial();
    let doc = add_raster(add_adjustment(document(), 0, &classic_map()), 1);
    let cache = Cache::over(&doc, 1);
    let check = |doc: &Doc, want: Counts, what: &str| {
        assert!(cache.render(doc) == flat(doc), "{what}: differs");
        assert_eq!(cache.counts(), want, "{what}");
    };
    let doc = with_opacity(doc, 1, 0.7);
    check(&doc, (1, 1, 0), "the first tick");
    let doc = doc.then(|d| unsafe { dr_doc_with_layer_offset(d, 0, 2, 1) });
    check(&doc, (2, 2, 0), "an edit below");
    let doc = with_meta(doc, 1, &perceptual_map());
    check(&doc, (3, 3, 0), "a new map");
    let doc = with_mask(doc, 1);
    check(&doc, (4, 4, 0), "a mask added");
    let doc = doc.then(|d| unsafe { dr_doc_set_mask_properties(d, 1, true, 0.5, 0.0) });
    check(&doc, (5, 5, 0), "a mask's density");
    let doc = with_opacity(doc, 1, 0.4);
    check(&doc, (5, 5, 1), "an opacity tick");
    let doc = with_opacity(doc, 2, 0.5);
    check(&doc, (5, 5, 2), "an edit above");
}

#[test]
fn a_cancelled_tick_caches_nothing_and_the_next_builds() {
    let _serial = serial();
    let doc = add_raster(add_adjustment(document(), 0, &classic_map()), 1);
    let doc = with_opacity(doc, 1, 0.6);
    let cache = Cache::over(&doc, 1);
    // Checkpoint 10 lies inside the first plane's build: the bottom layer's
    // rows (`H` of them) are its last checkpoints. The helper asserts the
    // render answered "operation cancelled" and no image.
    let (cache_at, doc_at) = (cache.0 as usize, doc.0 as usize);
    cancelled_parked_at(10, &|_, _| true, |token| {
        let mut err: *mut c_char = ptr::null_mut();
        let image = unsafe {
            dr_scrub_cache_render(
                cache_at as *mut DrScrubCache,
                doc_at as *const DrDocument,
                0,
                token as *const DrJobControl,
                &mut err,
            )
        };
        if image.is_null() {
            (false, take_err_string(err))
        } else {
            unsafe { dr_image_free(image) };
            (true, String::new())
        }
    });
    assert_eq!(cache.counts(), ORDINARY, "a cancel counts nothing");
    assert!(cache.render(&doc) == flat(&doc));
    assert_eq!(cache.counts(), (1, 1, 0), "the next render builds");
}

#[test]
fn a_mask_that_reveals_beyond_the_layer_scrubs_equal_to_the_ordinary_render() {
    let _serial = serial();
    // The adjustment layer is 2 x 2: the rest of the canvas is its mask's outside.
    let doc = add_adjustment(document(), 0, &levels());
    let mask = [255u8, 0, 90, 255];
    let doc = doc.then(|d| unsafe { dr_doc_set_mask(d, 1, mask.as_ptr(), 2, 2, 0, 0, true, 255) });
    let bare = flat(&with_opacity(Doc(unsafe { dr_doc_clone(doc.0) }), 1, 0.0));
    assert!(flat(&doc)[4 * 1000..] != bare[4 * 1000..]);
    assert_eq!(scrub(doc, 1, "outside 255"), FAST);
}
