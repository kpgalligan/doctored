//! 13B-6: the process-wide resident-cache registry, through the FFI only: the
//! report's `cache_registry` section, renders that fill the caches, and the
//! process working limit that sets the bound (the working limit / 8).
//!
//! Its own binary: the tests set the process working limit and assert on the
//! process-wide registry, so they hold one lock and run one at a time. Each
//! test sizes its bound from an entry it measured first, so no figure here
//! depends on the renderer's plane sizes, and each frees what it made (the
//! LUT memo through the eviction export) so the next one starts empty.
//! The Layers panel scrub caches' planes (`doc_scrub`, and its typed twin
//! `precision_scrub`) are a class here too: their bytes, their eviction and
//! their share of the bound.

#[path = "common/blocks_left.rs"]
mod blocks_left;

#[path = "common/resource_report.rs"]
mod resource_report;

use std::ffi::{c_char, CStr, CString};
use std::ptr;
use std::sync::{Mutex, MutexGuard, PoisonError};

use doctored_core::doc::DrDocument;
use doctored_core::ffi::*;
use doctored_core::ffi_doc::*;
use doctored_core::ffi_mask::dr_doc_set_mask_properties;
use doctored_core::ffi_precision::{dr_precision_doc_render, dr_precision_doc_set_layer_opacity};
use doctored_core::ffi_resources::dr_set_process_working_limit;
use doctored_core::ffi_scrub::*;
use doctored_core::ffi_style::dr_doc_set_layer_style;
use doctored_core::icc::IccProfile;
use doctored_core::metadata::{Metadata, Resolution};
use doctored_core::precision_document::{PrecisionDocument, PrecisionDocumentLayer};
use doctored_core::precision_image::{PrecisionImage, REFERENCE_WORKING_BYTES};
use doctored_core::style::LayerStyle;
use doctored_core::{DrImage, DrScrubCache, PrecisionScrubCache};
use serde_json::{json, Value};

const W: u32 = 400;
const H: u32 = 300;
const SHADOW: &str = r##"{"effects":[{"type":"drop_shadow","size":12,"distance":6}]}"##;

static LOCK: Mutex<()> = Mutex::new(());

/// The binary's one lock, with the default limit restored and the registry
/// asserted empty, so each test starts from nothing.
fn serial() -> MutexGuard<'static, ()> {
    let guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    assert!(dr_set_process_working_limit(REFERENCE_WORKING_BYTES));
    evict(&[]);
    let section = section();
    assert_eq!(section["bytes"], 0, "a test left entries: {section}");
    guard
}

/// The registry's bound set to `bytes`.
fn set_bound(bytes: u64) {
    assert!(dr_set_process_working_limit(bytes * 8));
    assert_eq!(section()["bound_bytes"], bytes);
}

fn section() -> Value {
    report(&[])["cache_registry"].clone()
}

fn report(documents: &[&Doc]) -> Value {
    let documents: Vec<*const DrDocument> = documents.iter().map(|d| d.0 as *const _).collect();
    resource_report::report(&documents, &[], &[], &[], 0, 0).expect("a report")
}

fn evict(documents: &[&Doc]) {
    let documents: Vec<*const DrDocument> = documents.iter().map(|d| d.0 as *const _).collect();
    resource_report::evict(&documents).expect("an eviction");
}

/// `(bytes, entries)` of `class` in a section.
fn class(section: &Value, class: &str) -> (u64, u64) {
    let figures = &section["classes"][class];
    (
        figures["bytes"].as_u64().expect("class bytes"),
        figures["entries"].as_u64().expect("class entries"),
    )
}

fn number(section: &Value, key: &str) -> u64 {
    section[key]
        .as_u64()
        .unwrap_or_else(|| panic!("{key} in {section}"))
}

fn category(report: &Value, category: &str) -> u64 {
    report["categories"][category]["unique_bytes"]
        .as_u64()
        .unwrap_or(0)
}

struct Doc(*mut DrDocument);

impl Drop for Doc {
    fn drop(&mut self) {
        unsafe { dr_doc_free(self.0) };
    }
}

fn take_error(error: *mut c_char) -> String {
    if error.is_null() {
        return String::new();
    }
    let text = unsafe { CStr::from_ptr(error) }
        .to_string_lossy()
        .into_owned();
    unsafe { dr_string_free(error) };
    text
}

/// An opaque disc on a transparent `W × H` image (`seed` shifts its colour,
/// so no two documents share pixels).
fn disc_image(seed: u8) -> *mut DrImage {
    let mut pixels = vec![0_u8; W as usize * H as usize * 4];
    for y in 0..H {
        for x in 0..W {
            let (dx, dy) = (x as f32 - W as f32 / 2.0, y as f32 - H as f32 / 2.0);
            if dx * dx + dy * dy < 120.0 * 120.0 {
                let at = (y * W + x) as usize * 4;
                pixels[at..at + 4].copy_from_slice(&[seed, 90, 200, 255]);
            }
        }
    }
    let image = unsafe { dr_image_from_rgba(pixels.as_ptr(), W, H) };
    assert!(!image.is_null());
    image
}

/// Layer `idx` of `doc` carrying `style`.
fn styled(doc: Doc, idx: usize, style: &str) -> Doc {
    let style = CString::new(style).unwrap();
    let mut error = ptr::null_mut();
    let styled = unsafe { dr_doc_set_layer_style(doc.0, idx, style.as_ptr(), &mut error) };
    assert!(
        !styled.is_null(),
        "a styled document: {}",
        take_error(error)
    );
    Doc(styled)
}

/// A document of one disc layer (`disc_image`), carrying `style` when given.
fn disc(seed: u8, style: Option<&str>) -> Doc {
    let image = disc_image(seed);
    let doc = unsafe { dr_doc_from_image(image) };
    unsafe { dr_image_free(image) };
    assert!(!doc.is_null());
    let doc = Doc(doc);
    let Some(style) = style else { return doc };
    styled(doc, 0, style)
}

/// The document's flattened pixels (which fills its caches).
fn flatten(doc: &Doc) -> Vec<u8> {
    let mut error = ptr::null_mut();
    let image = unsafe { dr_doc_flattened(doc.0, 0, ptr::null(), &mut error) };
    assert!(!image.is_null(), "a projection: {}", take_error(error));
    let pixels = unsafe {
        std::slice::from_raw_parts(dr_image_pixels_rgba(image), W as usize * H as usize * 4)
    }
    .to_vec();
    unsafe { dr_image_free(image) };
    pixels
}

/// One styled document rendered alone: the registry bytes of its one entry.
fn one_style_entry() -> u64 {
    let probe = disc(1, Some(SHADOW));
    flatten(&probe);
    let figures = section();
    assert_eq!(class(&figures, "style_planes").1, 1, "{figures}");
    let bytes = number(&figures, "bytes");
    assert!(bytes > 0);
    bytes
}

#[test]
fn inserts_past_the_bound_evict_and_the_total_stays_within_it() {
    let _serial = serial();
    let entry = one_style_entry();
    let bound = entry * 5 / 2;
    set_bound(bound);
    let before = number(&section(), "evictions");
    let docs: Vec<Doc> = (10..16).map(|seed| disc(seed, Some(SHADOW))).collect();
    for doc in &docs {
        flatten(doc);
        let figures = section();
        assert!(
            number(&figures, "bytes") <= bound,
            "the total stays within the bound: {figures}"
        );
    }
    let figures = section();
    assert_eq!(
        class(&figures, "style_planes").1,
        2,
        "two entries fit: {figures}"
    );
    assert_eq!(number(&figures, "evictions") - before, 4, "{figures}");
}

#[test]
fn the_least_recently_used_entry_goes_first() {
    let _serial = serial();
    let entry = one_style_entry();
    set_bound(entry * 5 / 2);
    let (a, b, c) = (
        disc(20, Some(SHADOW)),
        disc(21, Some(SHADOW)),
        disc(22, Some(SHADOW)),
    );
    flatten(&a);
    let b_pixels = flatten(&b);
    // A is used again, so B is now the least recently used.
    flatten(&a);
    flatten(&c);
    for (name, doc, held) in [("A", &a, true), ("B", &b, false), ("C", &c, true)] {
        let planes = category(&report(&[doc]), "style_cache_planes");
        assert_eq!(planes > 0, held, "{name}'s planes: {planes} bytes");
    }
    assert_eq!(flatten(&b), b_pixels, "an evicted entry renders the same");
}

/// A styled document whose layer carries a feathered mask, so one render
/// registers a derived and an aligned mask plane beside the style entry.
fn feathered(seed: u8) -> Doc {
    let doc = disc(seed, Some(SHADOW));
    let masked = unsafe { dr_doc_adding_layer_mask(doc.0, 0, 0, ptr::null(), 0, 0) };
    assert!(!masked.is_null());
    let masked = Doc(masked);
    let soft = unsafe { dr_doc_set_mask_properties(masked.0, 0, true, 0.8, 12.0) };
    assert!(!soft.is_null());
    Doc(soft)
}

/// A document whose one layer is a Color Lookup adjustment with a meta past
/// the memo's 64 KiB floor: reading it registers one LUT entry.
fn lut_document() -> Doc {
    let base = disc(30, None);
    let meta = json!({
        "type":"adjust", "op":"color_lookup", "params": {
            "kind":"1d", "size":2, "table":"AAAAAAAAAAAAAAAAAACAPwAAgD8AAIA/",
            "padding":"x".repeat(70_000)
        }
    })
    .to_string();
    let meta = CString::new(meta).unwrap();
    let adjusted = unsafe { dr_doc_with_layer_meta(base.0, 0, meta.as_ptr()) };
    assert!(!adjusted.is_null());
    let adjusted = Doc(adjusted);
    assert!(unsafe { dr_doc_layer_is_adjustment(adjusted.0, 0) });
    adjusted
}

#[test]
fn mask_and_lut_entries_are_members_and_leave_least_recent_first() {
    let _serial = serial();
    let masked = feathered(40);
    flatten(&masked);
    let lut = lut_document();
    let figures = section();
    for name in ["mask_derived", "mask_aligned", "lut"] {
        let (bytes, entries) = class(&figures, name);
        assert!(entries == 1 && bytes > 0, "{name}: {figures}");
    }
    // Bound to exactly what is held now, then more fresh style entries than
    // that bound can hold: some fresh entry must leave, and every entry
    // older than the fresh ones leaves before any of them.
    let held = number(&figures, "bytes");
    let (style_bytes, _) = class(&figures, "style_planes");
    set_bound(held);
    let fresh: Vec<Doc> = (0..held / style_bytes + 2)
        .map(|i| disc(41 + i as u8, Some(SHADOW)))
        .collect();
    for doc in &fresh {
        flatten(doc);
    }
    let figures = section();
    assert!(number(&figures, "bytes") <= held, "{figures}");
    for name in ["mask_derived", "mask_aligned", "lut"] {
        assert_eq!(class(&figures, name).1, 0, "{name} left first: {figures}");
    }
    assert!(class(&figures, "style_planes").1 >= 1, "{figures}");
    drop(lut);
}

#[test]
fn class_figures_sum_and_match_the_report_categories() {
    let _serial = serial();
    let doc = disc(50, Some(SHADOW));
    flatten(&doc);
    let figures = section();
    let sum: u64 = [
        "style_planes",
        "typed_style_planes",
        "mask_derived",
        "mask_aligned",
        "lut",
        "scrub_planes",
    ]
    .iter()
    .map(|name| class(&figures, name).0)
    .sum();
    assert_eq!(sum, number(&figures, "bytes"));
    let entries: u64 = [
        "style_planes",
        "typed_style_planes",
        "mask_derived",
        "mask_aligned",
        "lut",
        "scrub_planes",
    ]
    .iter()
    .map(|name| class(&figures, name).1)
    .sum();
    assert_eq!(entries, number(&figures, "entries"));
    let categories = report(&[&doc]);
    assert_eq!(
        class(&figures, "style_planes").0,
        category(&categories, "style_cache_planes")
            + category(&categories, "style_cache_structure"),
        "an entry's registry bytes are what the report counts for it"
    );
    assert_eq!(figures["content_boxes"]["capacity"], 512);
    assert!(figures["contiguous_views"]["bound_bytes"].as_u64().unwrap() > 0);
}

#[test]
fn an_entry_larger_than_the_bound_is_not_kept() {
    let _serial = serial();
    let entry = one_style_entry();
    set_bound(entry / 2);
    let before = number(&section(), "evictions");
    let doc = disc(60, Some(SHADOW));
    let first = flatten(&doc);
    let figures = section();
    assert_eq!(number(&figures, "entries"), 0, "{figures}");
    assert_eq!(
        number(&figures, "evictions"),
        before,
        "nothing was evicted for it"
    );
    assert_eq!(flatten(&doc), first, "it renders the same without a cache");
}

#[test]
fn freeing_the_documents_returns_their_bytes() {
    let _serial = serial();
    let docs = [feathered(70), disc(71, Some(SHADOW))];
    for doc in &docs {
        flatten(doc);
    }
    assert!(number(&section(), "entries") >= 4);
    drop(docs);
    let figures = section();
    assert_eq!(number(&figures, "bytes"), 0, "{figures}");
    assert_eq!(number(&figures, "entries"), 0, "{figures}");
}

/// A 16-bit document: a soft opaque disc carrying the drop shadow.
fn typed(seed: u16) -> PrecisionDocument {
    let pixels: Vec<[u16; 4]> = (0..W * H)
        .map(|i| {
            let (x, y) = (
                (i % W) as f32 - W as f32 / 2.0,
                (i / W) as f32 - H as f32 / 2.0,
            );
            let inside = x * x + y * y < 120.0 * 120.0;
            [seed, 30000, 50000, if inside { 65535 } else { 0 }]
        })
        .collect();
    let image = PrecisionImage::from_rgba16(W, H, pixels, IccProfile::srgb(), None).unwrap();
    let layer = PrecisionDocumentLayer::raster("Disc", image, (0, 0), 1.0, true)
        .unwrap()
        .with_layer_style(Some(&LayerStyle::from_json(SHADOW).unwrap()), (W, H))
        .unwrap();
    PrecisionDocument::from_parts(
        W,
        H,
        IccProfile::srgb(),
        Metadata::default(),
        Resolution::default(),
        vec![layer],
    )
    .unwrap()
}

/// A typed render's samples as bytes (which fills the typed style cache).
fn render(doc: &PrecisionDocument) -> Vec<u16> {
    let mut error = ptr::null_mut();
    let out = unsafe {
        dr_precision_doc_render(doc, REFERENCE_WORKING_BYTES, 0, ptr::null(), &mut error)
    };
    assert!(!out.is_null(), "a typed render: {}", take_error(error));
    let image = unsafe { Box::from_raw(out) };
    image.to_rgba16().unwrap().into_iter().flatten().collect()
}

#[test]
fn typed_style_entries_are_members_and_leave_least_recent_first() {
    let _serial = serial();
    // Both built at the default limit: a typed document checks that it can
    // be saved and reopened inside the process limit, which the bound below
    // takes far under that.
    let (first, second) = (typed(1000), typed(2000));
    let samples = render(&first);
    let figures = section();
    let (entry, entries) = class(&figures, "typed_style_planes");
    assert!(entries == 1 && entry > 0, "{figures}");
    set_bound(entry * 3 / 2);
    let before = number(&figures, "evictions");
    render(&second);
    let figures = section();
    assert_eq!(class(&figures, "typed_style_planes").1, 1, "{figures}");
    assert_eq!(number(&figures, "evictions") - before, 1, "{figures}");
    let typed_planes = |doc: &PrecisionDocument| {
        let value = resource_report::report(&[], &[], &[doc as *const _], &[], 0, 0).unwrap();
        category(&value, "style_cache_planes")
    };
    assert_eq!(typed_planes(&first), 0, "the older entry left");
    assert!(typed_planes(&second) > 0, "the newer entry stays");
    assert_eq!(render(&first), samples, "an evicted entry renders the same");
}

// ------------------------------------------------------- the scrub cache --

/// A Classic gradient map's meta (under the LUT memo's floor: no LUT entry).
const MAP: &str = r##"{"type":"adjust","op":"gradient_map","params":{"method":"classic","gradient":{"stops":[{"position":0,"color":"#203060"},{"position":1,"color":"#f0d090"}]}}}"##;

/// The planes' planned bytes per pixel: 16 below, 12 targets.
const BELOW_BYTES: u64 = 16;
const BOTH_BYTES: u64 = 28;

fn pixels() -> u64 {
    u64::from(W) * u64::from(H)
}

/// `image` added above entry `below`.
fn adding(doc: Doc, below: usize, image: *mut DrImage) -> Doc {
    let name = CString::new("layer").unwrap();
    let out = unsafe { dr_doc_adding_image_layer(doc.0, below, image, name.as_ptr()) };
    unsafe { dr_image_free(image) };
    assert!(!out.is_null());
    Doc(out)
}

/// A disc with a gradient map above it (entry 1).
fn map_document(seed: u8) -> Doc {
    let swatch = unsafe { dr_image_from_rgba([255_u8, 0, 255, 255].as_ptr(), 1, 1) };
    assert!(!swatch.is_null());
    let doc = adding(disc(seed, None), 0, swatch);
    let meta = CString::new(MAP).unwrap();
    let out = unsafe { dr_doc_with_layer_meta(doc.0, 1, meta.as_ptr()) };
    assert!(!out.is_null());
    Doc(out)
}

struct Scrub(*mut DrScrubCache);

impl Drop for Scrub {
    fn drop(&mut self) {
        unsafe { dr_scrub_cache_free(self.0) };
    }
}

impl Scrub {
    fn over(doc: &Doc, idx: usize) -> Scrub {
        let cache = unsafe { dr_scrub_cache_create(doc.0, idx) };
        assert!(!cache.is_null());
        Scrub(cache)
    }

    fn counts(&self) -> (u64, u64, u64) {
        let (mut below, mut adjusted, mut reused) = (0, 0, 0);
        assert!(unsafe { dr_scrub_cache_counts(self.0, &mut below, &mut adjusted, &mut reused) });
        (below, adjusted, reused)
    }

    /// Entry `idx` at `opacity`, rendered through the cache: it must equal
    /// the ordinary render.
    fn tick(&self, doc: Doc, idx: usize, opacity: f32) -> Doc {
        let doc = Doc(unsafe { dr_doc_with_layer_opacity(doc.0, idx, opacity) });
        assert!(!doc.0.is_null());
        let mut error = ptr::null_mut();
        let image = unsafe { dr_scrub_cache_render(self.0, doc.0, 0, ptr::null(), &mut error) };
        assert!(!image.is_null(), "a scrub tick: {}", take_error(error));
        let ticked = unsafe {
            std::slice::from_raw_parts(dr_image_pixels_rgba(image), W as usize * H as usize * 4)
        }
        .to_vec();
        unsafe { dr_image_free(image) };
        assert!(ticked == flatten(&doc), "the tick at {opacity} differs");
        doc
    }
}

#[test]
fn scrub_planes_are_one_entry_and_the_report_counts_them() {
    let _serial = serial();
    let doc = map_document(80);
    let cache = Scrub::over(&doc, 1);
    let _doc = cache.tick(doc, 1, 0.7);
    let planned = pixels() * BOTH_BYTES;
    let figures = section();
    assert_eq!(class(&figures, "scrub_planes"), (planned, 1), "{figures}");
    assert_eq!(category(&report(&[]), "scrub_cache"), planned);
    drop(cache);
    assert_eq!(class(&section(), "scrub_planes"), (0, 0));
    assert_eq!(category(&report(&[]), "scrub_cache"), 0);
}

#[test]
fn an_evicted_scrub_renders_ordinarily_from_then_on() {
    let _serial = serial();
    let cache_doc = map_document(81);
    let cache = Scrub::over(&cache_doc, 1);
    let mut doc = cache.tick(cache_doc, 1, 0.8);
    doc = cache.tick(doc, 1, 0.6);
    evict(&[]);
    for opacity in [0.4, 0.2, 0.5] {
        doc = cache.tick(doc, 1, opacity);
    }
    assert_eq!(
        cache.counts(),
        (1, 1, 1),
        "one build, one reuse, then ordinary"
    );
}

#[test]
fn planes_past_the_share_keep_the_composite_below_only() {
    let _serial = serial();
    let mut doc = map_document(82);
    // Half the bound holds the plane below (16 bytes a pixel), not both (28).
    set_bound(pixels() * 40);
    let cache = Scrub::over(&doc, 1);
    for opacity in [0.9, 0.7, 0.5, 0.3, 0.1] {
        doc = cache.tick(doc, 1, opacity);
    }
    assert_eq!(cache.counts(), (1, 0, 4));
}

#[test]
fn a_plane_past_the_share_is_never_built_and_evicts_nothing() {
    let _serial = serial();
    let doc = adding(map_document(83), 1, disc_image(84));
    let mut doc = styled(doc, 2, SHADOW);
    flatten(&doc);
    let style_bytes = class(&section(), "style_planes").0;
    assert!(style_bytes > 0);
    // The bound holds the plane below (not half of it holds it), and the
    // plane below with the shadow's planes is past it.
    set_bound(pixels() * BELOW_BYTES + style_bytes / 2);
    let before = number(&section(), "evictions");
    let cache = Scrub::over(&doc, 1);
    for opacity in [0.9, 0.7, 0.5, 0.3, 0.1] {
        doc = cache.tick(doc, 1, opacity);
    }
    let evicted = number(&section(), "evictions") - before;
    assert_eq!(
        (cache.counts(), evicted),
        ((0, 0, 0), 0),
        "no plane built and nothing evicted"
    );
}

// ------------------------------------------------- the typed scrub cache --

/// The Classic map as a 16-bit adjustment record's description.
const TYPED_MAP: &str = r##"{"type":"adjust","evaluation":"precision_v1","op":"gradient_map","params":{"method":"classic","gradient":{"stops":[{"position":0,"color":"#203060"},{"position":1,"color":"#f0d090"}]}}}"##;

/// A 16-bit soft disc (no style) with the map above it (record 1), and when
/// `shadowed` a disc carrying the drop shadow above that (record 2).
fn typed_map_document(seed: u16, shadowed: bool) -> PrecisionDocument {
    let profile = IccProfile::srgb();
    let disc = |seed: u16| {
        let pixels: Vec<[u16; 4]> = (0..W * H)
            .map(|i| {
                let (x, y) = (
                    (i % W) as f32 - W as f32 / 2.0,
                    (i / W) as f32 - H as f32 / 2.0,
                );
                let inside = x * x + y * y < 120.0 * 120.0;
                [seed, 30000, 50000, if inside { 65535 } else { 0 }]
            })
            .collect();
        let image = PrecisionImage::from_rgba16(W, H, pixels, profile.clone(), None).unwrap();
        PrecisionDocumentLayer::raster("Disc", image, (0, 0), 1.0, true).unwrap()
    };
    let mut layers = vec![
        disc(seed),
        PrecisionDocumentLayer::adjustment("Map", TYPED_MAP, 1.0, true, &profile).unwrap(),
    ];
    if shadowed {
        layers.push(
            disc(seed + 1)
                .with_layer_style(Some(&LayerStyle::from_json(SHADOW).unwrap()), (W, H))
                .unwrap(),
        );
    }
    PrecisionDocument::from_parts(
        W,
        H,
        profile,
        Metadata::default(),
        Resolution::default(),
        layers,
    )
    .unwrap()
}

struct TypedScrub(*mut PrecisionScrubCache);

impl Drop for TypedScrub {
    fn drop(&mut self) {
        unsafe { dr_precision_scrub_cache_free(self.0) };
    }
}

impl TypedScrub {
    fn over(doc: &PrecisionDocument, idx: usize) -> TypedScrub {
        let cache = unsafe { dr_precision_scrub_cache_create(doc, idx) };
        assert!(!cache.is_null());
        TypedScrub(cache)
    }

    fn counts(&self) -> (u64, u64, u64) {
        let (mut below, mut adjusted, mut reused) = (0, 0, 0);
        assert!(unsafe {
            dr_precision_scrub_cache_counts(self.0, &mut below, &mut adjusted, &mut reused)
        });
        (below, adjusted, reused)
    }

    /// One tick's document rendered through the cache: it must equal the
    /// ordinary render.
    fn tick(&self, doc: &PrecisionDocument) {
        let mut error = ptr::null_mut();
        let out = unsafe {
            dr_precision_scrub_cache_render(
                self.0,
                doc,
                REFERENCE_WORKING_BYTES,
                0,
                ptr::null(),
                &mut error,
            )
        };
        assert!(!out.is_null(), "a typed scrub tick: {}", take_error(error));
        let ticked: Vec<u16> = unsafe { Box::from_raw(out) }
            .to_rgba16()
            .unwrap()
            .into_iter()
            .flatten()
            .collect();
        assert!(ticked == render(doc), "a tick differs");
    }
}

/// `doc` with record `idx` at each of `opacities`, every one made at the
/// limit in force (a typed edit checks that its result can be saved and
/// reopened inside the process limit, which the tests' bounds take far
/// under that), so a test makes them before it lowers the bound.
fn typed_ticks(doc: &PrecisionDocument, idx: usize, opacities: &[f32]) -> Vec<PrecisionDocument> {
    opacities
        .iter()
        .map(|&opacity| {
            let mut error = ptr::null_mut();
            let out = unsafe { dr_precision_doc_set_layer_opacity(doc, idx, opacity, &mut error) };
            assert!(!out.is_null(), "an opacity: {}", take_error(error));
            *unsafe { Box::from_raw(out) }
        })
        .collect()
}

#[test]
fn typed_scrub_planes_are_one_entry_and_the_report_counts_them() {
    let _serial = serial();
    let doc = typed_map_document(80, false);
    let cache = TypedScrub::over(&doc, 1);
    cache.tick(&typed_ticks(&doc, 1, &[0.7])[0]);
    let planned = pixels() * BOTH_BYTES;
    let figures = section();
    assert_eq!(class(&figures, "scrub_planes"), (planned, 1), "{figures}");
    assert_eq!(category(&report(&[]), "scrub_cache"), planned);
    drop(cache);
    assert_eq!(class(&section(), "scrub_planes"), (0, 0));
    assert_eq!(category(&report(&[]), "scrub_cache"), 0);
}

#[test]
fn typed_scrub_evicted_renders_ordinarily_from_then_on() {
    let _serial = serial();
    let doc = typed_map_document(81, false);
    let cache = TypedScrub::over(&doc, 1);
    let ticks = typed_ticks(&doc, 1, &[0.8, 0.6, 0.4, 0.2, 0.5]);
    cache.tick(&ticks[0]);
    cache.tick(&ticks[1]);
    evict(&[]);
    for doc in &ticks[2..] {
        cache.tick(doc);
    }
    assert_eq!(
        cache.counts(),
        (1, 1, 1),
        "one build, one reuse, then ordinary"
    );
}

#[test]
fn typed_scrub_planes_past_the_share_keep_the_composite_below_only() {
    let _serial = serial();
    let doc = typed_map_document(82, false);
    let ticks = typed_ticks(&doc, 1, &[0.9, 0.7, 0.5, 0.3, 0.1]);
    // Half the bound holds the plane below (16 bytes a pixel), not both (28).
    set_bound(pixels() * 40);
    let cache = TypedScrub::over(&doc, 1);
    for doc in &ticks {
        cache.tick(doc);
    }
    assert_eq!(cache.counts(), (1, 0, 4));
}

#[test]
fn typed_scrub_plane_past_the_share_is_never_built_and_evicts_nothing() {
    let _serial = serial();
    let doc = typed_map_document(83, true);
    let ticks = typed_ticks(&doc, 1, &[0.9, 0.7, 0.5, 0.3, 0.1]);
    render(&doc);
    let style_bytes = class(&section(), "typed_style_planes").0;
    assert!(style_bytes > 0);
    // The bound holds the plane below (not half of it holds it), and the
    // plane below with the shadow's planes is past it.
    set_bound(pixels() * BELOW_BYTES + style_bytes / 2);
    let before = number(&section(), "evictions");
    let cache = TypedScrub::over(&doc, 1);
    for doc in &ticks {
        cache.tick(doc);
    }
    let evicted = number(&section(), "evictions") - before;
    assert_eq!(
        (cache.counts(), evicted),
        ((0, 0, 0), 0),
        "no plane built and nothing evicted"
    );
}
