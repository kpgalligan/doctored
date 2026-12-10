//! The Layers panel's typed scrub cache (`precision_scrub`), through the FFI
//! only: every tick `dr_precision_scrub_cache_render` answers is compared
//! sample for sample (`PrecisionImage::same_samples`) with
//! `dr_precision_doc_render` of the same document (the oracle is the ordinary
//! render itself), at 16 bits and at 32-bit float, and the cache's counts say
//! what it built and what it reused — load independent, no clock. Mounted in
//! `suite_serial`: the planes live in the process-wide resident-cache
//! registry.

use std::ffi::{c_char, CString};
use std::ptr;

use doctored_core::doc_evaluation::Evaluation;
use doctored_core::ffi_cmyk::dr_precision_doc_convert_to_cmyk;
use doctored_core::ffi_insert::dr_precision_doc_add_adjustment_at;
use doctored_core::ffi_precision::{
    dr_precision_doc_free, dr_precision_doc_render, dr_precision_doc_set_layer_opacity,
};
use doctored_core::ffi_precision_color::{
    dr_precision_doc_add_adjustment, dr_precision_doc_set_adjustment,
};
use doctored_core::ffi_precision_edit::dr_precision_doc_edit;
use doctored_core::ffi_scrub::*;
use doctored_core::icc::IccProfile;
use doctored_core::job_control::DrJobControl;
use doctored_core::metadata::{Metadata, Resolution};
use doctored_core::precision_document::{PrecisionDocument, PrecisionDocumentLayer as Layer};
use doctored_core::precision_image::{PrecisionImage, REFERENCE_WORKING_BYTES};
use doctored_core::style::LayerStyle;
use doctored_core::PrecisionScrubCache;
use serde_json::{json, Value};

use crate::cmyk_fixture::press_profile;
use crate::common::probe::cancelled_parked_at;
use crate::common::{take_err_string, BLEND_DISSOLVE, BLEND_MULTIPLY, BLEND_OVERLAY, BLEND_SCREEN};
use crate::float_fixture::float_doc;
use crate::serial;

const W: u32 = 64;
const H: u32 = 48;
const LIMIT: u64 = REFERENCE_WORKING_BYTES;

/// Counts as `(below_builds, adjusted_builds, reused_renders)`.
type Counts = (u64, u64, u64);

/// Five ticks over one cache: one plane of each kind, four reuses.
const FAST: Counts = (1, 1, 4);
/// Five ticks with the plane below only.
const BELOW: Counts = (1, 0, 4);
/// The ordinary render on every tick.
const ORDINARY: Counts = (0, 0, 0);

/// The opacities a scrub runs through: down to 0 and back.
const TICKS: [f32; 5] = [0.8, 0.45, 0.0, 0.3, 0.65];

struct Cache(*mut PrecisionScrubCache);

impl Drop for Cache {
    fn drop(&mut self) {
        unsafe { dr_precision_scrub_cache_free(self.0) };
    }
}

impl Cache {
    fn over(doc: &PrecisionDocument, idx: usize) -> Cache {
        let cache = unsafe { dr_precision_scrub_cache_create(doc, idx) };
        assert!(!cache.is_null(), "a typed scrub cache over {idx}");
        Cache(cache)
    }

    fn counts(&self) -> Counts {
        let (mut below, mut adjusted, mut reused) = (0, 0, 0);
        assert!(unsafe {
            dr_precision_scrub_cache_counts(self.0, &mut below, &mut adjusted, &mut reused)
        });
        (below, adjusted, reused)
    }

    /// One tick, which must succeed.
    fn render(&self, doc: &PrecisionDocument) -> PrecisionImage {
        let mut err: *mut c_char = ptr::null_mut();
        let out = unsafe {
            dr_precision_scrub_cache_render(self.0, doc, LIMIT, 0, ptr::null(), &mut err)
        };
        assert!(
            !out.is_null(),
            "a typed scrub tick: {}",
            take_err_string(err)
        );
        *unsafe { Box::from_raw(out) }
    }
}

/// The ordinary render: the oracle.
fn ordinary(doc: &PrecisionDocument) -> PrecisionImage {
    let mut err: *mut c_char = ptr::null_mut();
    let out = unsafe { dr_precision_doc_render(doc, LIMIT, 0, ptr::null(), &mut err) };
    assert!(
        !out.is_null(),
        "an ordinary render: {}",
        take_err_string(err)
    );
    *unsafe { Box::from_raw(out) }
}

/// A document an FFI call answered, which must not be NULL.
fn taken(out: *mut PrecisionDocument, err: *mut c_char, what: &str) -> PrecisionDocument {
    assert!(!out.is_null(), "{what}: {}", take_err_string(err));
    *unsafe { Box::from_raw(out) }
}

/// The bottom layer: colour ramps over a checker of alpha 0, 96, 200 and
/// 255, so every rule for a transparent and a partial backdrop is reached.
fn backdrop(x: u32, y: u32) -> [u16; 4] {
    let alpha = [0u16, 96, 200, 255][((x / 8 + y / 8) % 4) as usize];
    [
        (x * 65535 / (W - 1)) as u16,
        (y * 65535 / (H - 1)) as u16,
        ((x + y) * 997 % 65536) as u16,
        alpha * 257,
    ]
}

/// A layer above: an opaque-to-soft ramp over the canvas.
fn ramp(x: u32, y: u32) -> [u16; 4] {
    [
        ((200 - x) * 257) as u16,
        120 * 257,
        (y * 3 * 257) as u16,
        ((90 + x + y) * 257) as u16,
    ]
}

fn opaque(_: u32, _: u32) -> [u16; 4] {
    [52428, 8738, 8738, 65535]
}

fn samples(f: impl Fn(u32, u32) -> [u16; 4]) -> Vec<[u16; 4]> {
    (0..W * H).map(|i| f(i % W, i / W)).collect()
}

fn raster(name: &str, f: impl Fn(u32, u32) -> [u16; 4]) -> Layer {
    let image = PrecisionImage::from_rgba16(W, H, samples(f), IccProfile::srgb(), None).unwrap();
    Layer::raster(name, image, (0, 0), 1.0, true).unwrap()
}

fn adjustment(name: &str, description: &str) -> Layer {
    Layer::adjustment(name, description, 1.0, true, &IccProfile::srgb()).unwrap()
}

fn document(layers: Vec<Layer>) -> PrecisionDocument {
    PrecisionDocument::from_parts(
        W,
        H,
        IccProfile::srgb(),
        Metadata::default(),
        Resolution::default(),
        layers,
    )
    .unwrap()
}

/// The base and a ramp above it, at 32-bit float (the same codes as unit
/// floats).
fn float_document() -> PrecisionDocument {
    let unit = |f: fn(u32, u32) -> [u16; 4]| -> Vec<[f32; 4]> {
        samples(f)
            .into_iter()
            .map(|p| p.map(|v| f32::from(v) / 65535.0))
            .collect()
    };
    float_doc(W, H, &IccProfile::srgb(), &[unit(backdrop), unit(ramp)])
}

fn description(op: &str, params: &str) -> String {
    format!(r#"{{"type":"adjust","evaluation":"precision_v1","op":"{op}","params":{params}}}"#)
}

const STOPS: &str = r##"[{"position":0,"color":"#102040"},{"position":0.4,"color":"#c04020","opacity":0.7},{"position":1,"color":"#f0e0a0"}]"##;

fn classic_map() -> String {
    description(
        "gradient_map",
        &format!(r#"{{"method":"classic","gradient":{{"smoothness":0.6,"stops":{STOPS}}}}}"#),
    )
}

fn perceptual_map() -> String {
    description(
        "gradient_map",
        &format!(r#"{{"method":"perceptual","gradient":{{"stops":{STOPS}}}}}"#),
    )
}

fn levels() -> String {
    description("levels", r#"{"black":0.1,"white":0.9,"gamma":1.8}"#)
}

fn shadows_highlights() -> String {
    description(
        "shadows_highlights",
        r#"{"shadows":{"amount":0.6,"tone":0.4},"highlights":{"amount":0.3},"radius":12,"color":0.3,"midtone_contrast":0.2}"#,
    )
}

/// An adjustment carrying `meta` added just above record `anchor`.
fn add_at(doc: &PrecisionDocument, anchor: usize, meta: &str) -> PrecisionDocument {
    let text = CString::new(meta).unwrap();
    let mut err: *mut c_char = ptr::null_mut();
    let out = unsafe {
        dr_precision_doc_add_adjustment_at(
            doc,
            c"Adjustment".as_ptr(),
            text.as_ptr(),
            1.0,
            anchor,
            0,
            LIMIT,
            0,
            ptr::null(),
            &mut err,
        )
    };
    taken(out, err, "an adjustment")
}

/// A typed edit request (with `samples` as its input), which must change the
/// document.
fn edit_with(doc: &PrecisionDocument, request: Value, samples: &[u16]) -> PrecisionDocument {
    let text = CString::new(request.to_string()).unwrap();
    let mut err: *mut c_char = ptr::null_mut();
    let out = unsafe {
        dr_precision_doc_edit(
            doc,
            text.as_ptr(),
            if samples.is_empty() {
                ptr::null()
            } else {
                samples.as_ptr()
            },
            samples.len(),
            LIMIT,
            0,
            ptr::null(),
            &mut err,
        )
    };
    taken(out, err, &request.to_string())
}

fn edit(doc: &PrecisionDocument, request: Value) -> PrecisionDocument {
    edit_with(doc, request, &[])
}

fn with_blend(doc: &PrecisionDocument, layer: usize, mode: i32) -> PrecisionDocument {
    edit(
        doc,
        json!({"op":"layer_blend","version":1,"layer":layer,"blend_mode":mode}),
    )
}

/// A 30 x 20 soft mask at (11, 7) on record `layer`.
fn with_mask(doc: &PrecisionDocument, layer: usize) -> PrecisionDocument {
    let plane: Vec<u16> = (0..30u32 * 20).map(|i| ((i % 30) * 2259) as u16).collect();
    edit_with(
        doc,
        json!({"op":"set_mask","layer":layer,"width":30,"height":20,"x":11,"y":7}),
        &plane,
    )
}

fn shadowed(fill: f32) -> Value {
    json!({"fill_opacity":fill,"effects":[{"type":"drop_shadow","size":4,"distance":3}]})
}

fn with_style(doc: &PrecisionDocument, layer: usize, style: Value) -> PrecisionDocument {
    edit(
        doc,
        json!({"op":"layer_style","version":1,"layer":layer,"style":style}),
    )
}

/// Record `idx` at `opacity`, keeping the document when that changes nothing
/// (the core's NULL for a value already held).
fn with_opacity(doc: PrecisionDocument, idx: usize, opacity: f32) -> PrecisionDocument {
    let mut err: *mut c_char = ptr::null_mut();
    let out = unsafe { dr_precision_doc_set_layer_opacity(&doc, idx, opacity, &mut err) };
    if out.is_null() {
        assert!(err.is_null(), "an opacity: {}", take_err_string(err));
        doc
    } else {
        *unsafe { Box::from_raw(out) }
    }
}

/// Scrubs record `idx` through `TICKS` by `set`, each tick through `cache`
/// equal to the ordinary render; answers the document left.
fn scrub_with(
    mut doc: PrecisionDocument,
    cache: &Cache,
    idx: usize,
    what: &str,
    set: impl Fn(PrecisionDocument, usize, f32) -> PrecisionDocument,
) -> PrecisionDocument {
    for (tick, &value) in TICKS.iter().enumerate() {
        doc = set(doc, idx, value);
        assert!(
            cache.render(&doc).same_samples(&ordinary(&doc)),
            "{what}: tick {tick} at {value} differs from the ordinary render"
        );
    }
    doc
}

/// An Opacity scrub of record `idx` over a fresh cache; answers its counts.
fn scrub(doc: PrecisionDocument, idx: usize, what: &str) -> Counts {
    let cache = Cache::over(&doc, idx);
    let _doc = scrub_with(doc, &cache, idx, what, with_opacity);
    cache.counts()
}

/// The base, `meta` as record 1, a ramp on top in `mode`.
fn adjusted(base: PrecisionDocument, meta: &str, mode: i32) -> PrecisionDocument {
    with_blend(&add_at(&base, 0, meta), 2, mode)
}

fn sixteen() -> PrecisionDocument {
    document(vec![raster("Base", backdrop), raster("Top", ramp)])
}

#[test]
fn gradient_maps_scrub_equal_at_16_bits_and_at_32_bit_float() {
    let _serial = serial();
    for (name, meta) in [("classic", classic_map()), ("perceptual", perceptual_map())] {
        let doc = adjusted(sixteen(), &meta, BLEND_MULTIPLY);
        assert_eq!(scrub(doc, 1, name), FAST, "{name} at 16 bits");
        let doc = adjusted(float_document(), &meta, BLEND_MULTIPLY);
        assert!(doc.is_float());
        assert_eq!(scrub(doc, 1, name), FAST, "{name} at 32-bit float");
    }
}

#[test]
fn levels_and_a_guided_shadows_highlights_scrub_equal() {
    let _serial = serial();
    for (name, meta) in [
        ("levels", levels()),
        ("shadows/highlights", shadows_highlights()),
    ] {
        let doc = add_at(&sixteen(), 0, &meta);
        assert_eq!(scrub(doc, 1, name), FAST, "{name}");
    }
}

#[test]
fn a_masked_map_in_overlay_and_dissolve_scrubs_equal() {
    let _serial = serial();
    for (name, mode) in [("overlay", BLEND_OVERLAY), ("dissolve", BLEND_DISSOLVE)] {
        let doc = add_at(&document(vec![raster("Base", backdrop)]), 0, &classic_map());
        let doc = with_blend(&with_mask(&doc, 1), 1, mode);
        assert_eq!(scrub(doc, 1, name), FAST, "{name}");
    }
}

#[test]
fn a_linear_light_document_scrubs_equal() {
    let _serial = serial();
    let doc = adjusted(sixteen(), &classic_map(), BLEND_SCREEN);
    let linear = doc
        .with_evaluation(Evaluation::LinearLight)
        .unwrap()
        .expect("linear light");
    assert_eq!(scrub(linear, 1, "linear light"), FAST);
}

/// The base, Levels, then a group of [ramp, map], a ramp on top: the
/// scrubbed raster is record 2, inside the group.
fn grouped(pass_through: bool) -> PrecisionDocument {
    let children = vec![raster("In", ramp), adjustment("Map", &perceptual_map())];
    let group = if pass_through {
        Layer::pass_through("Group", children, 1.0, true)
    } else {
        Layer::isolated_normal("Group", children, 1.0, true)
    }
    .unwrap();
    document(vec![
        raster("Base", backdrop),
        adjustment("Levels", &levels()),
        group,
        raster("Top", ramp),
    ])
}

#[test]
fn a_raster_inside_a_pass_through_and_an_isolated_group_scrubs_equal() {
    let _serial = serial();
    assert_eq!(scrub(grouped(true), 2, "pass-through"), BELOW);
    assert_eq!(scrub(grouped(false), 2, "isolated"), BELOW);
}

/// The base, a ramp base, a clipped ramp member, a ramp on top.
fn clipped() -> PrecisionDocument {
    document(vec![
        raster("Base", backdrop),
        raster("Clip base", ramp),
        raster("Member", backdrop).with_clipped(true),
        raster("Top", ramp),
    ])
}

#[test]
fn a_clip_base_and_its_member_scrub_equal() {
    let _serial = serial();
    assert_eq!(scrub(clipped(), 1, "the base"), BELOW);
    assert_eq!(scrub(clipped(), 2, "the member"), BELOW);
}

#[test]
fn a_fill_scrub_on_a_drop_shadowed_raster_scrubs_equal() {
    let _serial = serial();
    let doc = with_style(&add_at(&sixteen(), 0, &classic_map()), 2, shadowed(1.0));
    let cache = Cache::over(&doc, 2);
    let _doc = scrub_with(doc, &cache, 2, "fill", |doc, idx, fill| {
        with_style(&doc, idx, shadowed(fill))
    });
    assert_eq!(cache.counts(), BELOW);
}

/// A CMYK document converted from the base, with a Levels record above.
fn cmyk_with_levels() -> PrecisionDocument {
    let rgb = document(vec![raster("Base", backdrop)]);
    let profile = press_profile("Press Test");
    let mut err: *mut c_char = ptr::null_mut();
    let ink = unsafe {
        dr_precision_doc_convert_to_cmyk(
            &rgb,
            profile.as_ptr(),
            profile.len(),
            c"{}".as_ptr(),
            LIMIT,
            0,
            ptr::null(),
            &mut err,
        )
    };
    assert!(!ink.is_null(), "to CMYK: {}", take_err_string(err));
    let text = CString::new(description("levels", r#"{"gamma":1.6}"#)).unwrap();
    let mut err: *mut c_char = ptr::null_mut();
    let out = unsafe {
        dr_precision_doc_add_adjustment(
            ink,
            c"Levels".as_ptr(),
            text.as_ptr(),
            1.0,
            LIMIT,
            0,
            ptr::null(),
            &mut err,
        )
    };
    unsafe { dr_precision_doc_free(ink) };
    taken(out, err, "a CMYK Levels record")
}

#[test]
fn a_background_knockout_a_bottom_entry_a_baseless_clip_and_cmyk_render_ordinarily() {
    let _serial = serial();
    // D5: an opaque Background with a knockout above it.
    let knockout = LayerStyle::from_json(r#"{"knockout":"deep","fill_opacity":0.5}"#).unwrap();
    let doc = document(vec![
        raster("Background", opaque),
        raster("Middle", ramp),
        raster("Top", backdrop)
            .with_layer_style(Some(&knockout), (W, H))
            .unwrap(),
    ]);
    assert_eq!(scrub(doc, 1, "knockout"), ORDINARY);
    let doc = add_at(&sixteen(), 0, &classic_map());
    assert_eq!(scrub(doc, 0, "bottom"), ORDINARY);
    let doc = document(vec![
        raster("Baseless", ramp).with_clipped(true),
        raster("Baseless too", backdrop).with_clipped(true),
        raster("Top", ramp),
    ]);
    assert_eq!(scrub(doc, 1, "baseless"), ORDINARY);
    assert_eq!(scrub(cmyk_with_levels(), 1, "cmyk"), ORDINARY);
}

#[test]
fn an_edit_below_a_new_map_and_a_mask_change_each_rebuild() {
    let _serial = serial();
    let doc = add_at(&sixteen(), 0, &classic_map());
    let cache = Cache::over(&doc, 1);
    let check = |doc: &PrecisionDocument, want: Counts, what: &str| {
        assert!(
            cache.render(doc).same_samples(&ordinary(doc)),
            "{what}: differs"
        );
        assert_eq!(cache.counts(), want, "{what}");
    };
    let doc = with_opacity(doc, 1, 0.7);
    check(&doc, (1, 1, 0), "the first tick");
    let doc = with_opacity(doc, 0, 0.9);
    check(&doc, (2, 2, 0), "an edit below");
    let text = CString::new(perceptual_map()).unwrap();
    let mut err: *mut c_char = ptr::null_mut();
    let out = unsafe {
        dr_precision_doc_set_adjustment(&doc, 1, text.as_ptr(), LIMIT, 0, ptr::null(), &mut err)
    };
    let doc = taken(out, err, "a new map");
    check(&doc, (3, 3, 0), "a new map");
    let doc = with_mask(&doc, 1);
    check(&doc, (4, 4, 0), "a mask added");
    let doc = edit(
        &doc,
        json!({"op":"mask_properties","layer":1,"x":11,"y":7,"linked":true,"density":0.5,
               "feather":0.0,"enabled":true}),
    );
    check(&doc, (5, 5, 0), "a mask's density");
    let doc = with_opacity(doc, 1, 0.4);
    check(&doc, (5, 5, 1), "an opacity tick");
    let doc = with_opacity(doc, 2, 0.5);
    check(&doc, (5, 5, 2), "an edit above");
}

#[test]
fn a_cancelled_tick_caches_nothing_and_the_next_builds() {
    let _serial = serial();
    let doc = with_opacity(add_at(&sixteen(), 0, &classic_map()), 1, 0.6);
    let cache = Cache::over(&doc, 1);
    // Checkpoint 12 lies inside the first plane's build: the control's begin,
    // the scene's and the render's admission checks and reservations and the
    // accumulator's fill are the first nine, and the bottom layer's rows
    // (`H` of them) follow. The helper asserts the render answered
    // "operation cancelled" and no image.
    let (cache_at, doc_at) = (cache.0 as usize, &doc as *const PrecisionDocument as usize);
    cancelled_parked_at(12, &|_, _| true, |token| {
        let mut err: *mut c_char = ptr::null_mut();
        let out = unsafe {
            dr_precision_scrub_cache_render(
                cache_at as *mut PrecisionScrubCache,
                doc_at as *const PrecisionDocument,
                LIMIT,
                0,
                token as *const DrJobControl,
                &mut err,
            )
        };
        if out.is_null() {
            (false, take_err_string(err))
        } else {
            drop(unsafe { Box::from_raw(out) });
            (true, String::new())
        }
    });
    assert_eq!(cache.counts(), ORDINARY, "a cancel counts nothing");
    assert!(cache.render(&doc).same_samples(&ordinary(&doc)));
    assert_eq!(cache.counts(), (1, 1, 0), "the next render builds");
}
