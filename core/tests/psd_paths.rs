//! Paths and vector masks in PSD, PSB and the layered TIFF (`psd_paths`,
//! `psd_path_records`), through the FFI.
//!
//! - Photoshop's own `vmsk` (the "Shape" record of
//!   `cmyk-psd-547/take1/unsupported/unsupported8.psd`, below verbatim) on a
//!   `SoCo` record imports as a solid fill layer under that vector mask, the
//!   rectangle the 8.24 definition gives, computed here.
//! - A saved path's resource is this file's own 26-byte records computed from
//!   Adobe's layout, not the writer's.
//! - Saved paths, the work path and a raster-less vector mask round-trip
//!   through PSD 8 and 16, PSB and layered TIFF within the fixed-point
//!   resolution (`canvas side / 2²⁴`, at most 1e-4 px here); the reopened
//!   document's `.doctored` keeps them.
//! - A vector mask beside a raster mask keeps its baked mask and its
//!   sentence.
//! - Per-subpath operations (`PathShape::ops`) are each subpath's length
//!   record word: a saved path, the work path and a raster-less vector mask
//!   holding them round-trip through every container, and a file's own mix
//!   of words imports as them. A vector mask a `vmsk` does not read back as
//!   itself (a one-anchor subpath beside operations, one operation on every
//!   subpath) is written as pixels, and a path holding one operation on
//!   every subpath is written as the fill rule it reopens under, with a
//!   sentence.
//! - A `vmsk` that starts from all pixels is not carried: the shape record
//!   keeps its own pixels and the dropped-mask sentence. One that would take
//!   the file's paths and vector masks past the document's anchor cap is not
//!   carried either: on a raster record it is drawn into the raster mask,
//!   and the opened file then saves. A carried one the rasterizer refuses
//!   refuses the layered open by the layer's name, at 8 and 16 bits.

use std::ffi::{c_char, CString};
use std::path::Path;
use std::ptr;

use doctored_core::doc::{DrDocument, MaskKind};
use doctored_core::doc_path::PathEntry;
use doctored_core::ffi_doc::*;
use doctored_core::ffi_path::dr_doc_with_paths_json;
use doctored_core::ffi_precision_conversion::dr_doc_promote_structure;
use doctored_core::ffi_psd::{
    dr_doc_psd_export_report, dr_precision_doc_open_psd, dr_precision_doc_save_psd,
};
use doctored_core::ffi_vector_mask::{dr_doc_set_vector_mask, dr_doc_vector_mask_json};
use doctored_core::path_geometry::{FillRule, PathShape, SubpathOp};
use doctored_core::precision_document::PrecisionDocument;
use doctored_core::precision_image::REFERENCE_WORKING_BYTES as LIMIT;
use serde_json::{json, Value};
use tempfile::TempDir;

use crate::common;
use crate::psd16_fixture as psd16;
use crate::psd_mask_fixture as fixture;
use common::psd_photoshop::{import_report, open_psd, soco_body, LAYERS};
use common::{cpath, doc_from, solid, take_err_string};

/// Photoshop 26.10.0's `vmsk` for a 24 × 16 rectangle at (32, 0) on a
/// 64 × 48 canvas, byte for byte (the "Shape" record named above).
const AUTHORED_VMSK: &str = "0000000300000000000600000000000000000000000000000000000000000000000000080000000000000000000000000000000000000000000000000000000400010001000000000000000000000000000000000000000200000000008000000000000000800000000000000080000000020000000000e000000000000000e000000000000000e0000000020055555500e000000055555500e000000055555500e0000000020055555500800000005555550080000000555555008000000000";

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// An 8.24 fraction as Adobe defines it: a signed 32-bit number over 2²⁴.
fn fixed(bytes: &[u8]) -> f64 {
    f64::from(i32::from_be_bytes(bytes.try_into().unwrap())) / 16_777_216.0
}

pub fn byte_open(path: &Path) -> *mut DrDocument {
    Box::into_raw(open_psd(path, &import_report(path), LAYERS))
}

pub fn typed_open(path: &Path) -> Box<PrecisionDocument> {
    let report = import_report(path);
    let token = CString::new(report["source_fingerprint"].as_str().unwrap()).unwrap();
    let mut err: *mut c_char = ptr::null_mut();
    let doc = unsafe {
        dr_precision_doc_open_psd(
            cpath(path).as_ptr(),
            LAYERS,
            token.as_ptr(),
            LIMIT,
            0,
            ptr::null(),
            &mut err,
        )
    };
    assert!(!doc.is_null(), "typed open: {}", take_err_string(err));
    unsafe { Box::from_raw(doc) }
}

pub fn byte_save(doc: *const DrDocument, path: &Path, container: i32) -> Vec<u8> {
    let mut err: *mut c_char = ptr::null_mut();
    let ok = unsafe {
        common::save_psd_with_composite(
            doc,
            cpath(path).as_ptr(),
            container,
            LAYERS,
            std::ptr::null(),
            &mut err,
        )
    };
    assert!(ok, "save: {}", take_err_string(err));
    std::fs::read(path).unwrap()
}

pub fn typed_save(doc: &PrecisionDocument, path: &Path) {
    let projection = doc.render(LIMIT, 0, None).unwrap();
    let mut err: *mut c_char = ptr::null_mut();
    let ok = unsafe {
        dr_precision_doc_save_psd(
            doc,
            &projection,
            cpath(path).as_ptr(),
            0,
            LAYERS,
            LIMIT,
            0,
            std::ptr::null(),
            &mut err,
        )
    };
    assert!(ok, "typed save: {}", take_err_string(err));
}

// ---------------------------------------------- Photoshop's own `vmsk` --

#[test]
fn photoshops_shape_layer_imports_as_a_fill_under_its_vector_mask() {
    let body = hex(AUTHORED_VMSK);
    assert_eq!(body.len(), 192);
    // The rectangle, from Adobe's definition: each knot's anchor is the
    // second (vertical, horizontal) pair of 8.24 fractions, over 48 × 64.
    let corners: Vec<[f64; 2]> = (0..4)
        .map(|k| {
            let knot = &body[8 + 3 * 26 + 26 * k..8 + 3 * 26 + 26 * (k + 1)];
            [fixed(&knot[14..18]) * 64.0, fixed(&knot[10..14]) * 48.0]
        })
        .collect();
    // 1/3 of 48 is 16 to within the fixed-point step Photoshop rounded to.
    let close = |a: &[[f64; 2]], b: &[[f64; 2]]| {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(p, q)| (p[0] - q[0]).abs() <= 1e-4 && (p[1] - q[1]).abs() <= 1e-4)
    };
    assert!(
        close(
            &corners,
            &[[32.0, 0.0], [56.0, 0.0], [56.0, 16.0], [32.0, 16.0]]
        ),
        "{corners:?}"
    );

    // A blue `SoCo` record whose pixels are Photoshop's pre-masked form.
    let mut record =
        fixture::Record::raster([0, 32, 16, 56], &[40, 40, 200, 255].repeat(24 * 16), false);
    record.flags = 0x18;
    record.blocks = [
        fixture::block(b"SoCo", &soco_body()),
        fixture::block(b"vmsk", &body),
    ]
    .concat();
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("shape.psd");
    std::fs::write(&path, fixture::fixture(&[record], [64, 48], false)).unwrap();
    let doc = byte_open(&path);
    let document = unsafe { &*doc };
    let view = document.vector_mask(0).expect("a vector mask");
    let anchors: Vec<[f64; 2]> = view.shape.subpaths[0]
        .anchors
        .iter()
        .map(|a| a.point)
        .collect();
    assert!(close(&anchors, &corners), "{anchors:?}");
    assert!(view.enabled && view.linked && !view.has_raster);
    let meta = common::ffi_meta(doc, 0).expect("a fill description");
    assert!(meta.contains("\"type\":\"fill\""), "{meta}");
    // Its picture: the fill inside the rectangle, nothing outside it.
    let flat = common::flat_pixels(doc);
    assert_eq!(common::pixel(&flat, 64, 40, 8)[3], 255);
    assert_eq!(common::pixel(&flat, 64, 10, 30)[3], 0);
    unsafe { dr_doc_free(doc) };
}

// ------------------------------------------------- the path resources --

/// A saved path with a curve, a corner, an open and a closed subpath, and a
/// work path, on a 60 × 40 canvas.
fn path_list() -> Value {
    json!({"paths": [
        {"kind": "work", "fill_rule": "nonzero", "subpaths": [
            {"closed": true, "anchors": [[5, 5], [20, 5], [20, 15]]}]},
        {"kind": "saved", "name": "Curve", "fill_rule": "evenodd", "subpaths": [
            {"closed": true, "anchors": [
                {"x": 10, "y": 10, "in": [8, 14], "out": [12, 6], "smooth": true},
                [40, 10],
                {"x": 40, "y": 30, "in": [44, 26], "out": [36, 34]}]},
            {"closed": false, "anchors": [[2.5, 37.25], [57.75, 1.5]]}]},
        {"kind": "saved", "name": "Box", "fill_rule": "nonzero", "subpaths": [
            {"closed": true, "anchors": [[30, 2], [58, 2], [58, 20], [30, 20]]}]}
    ]})
}

fn with_paths(doc: *mut DrDocument) -> *mut DrDocument {
    with_path_list(doc, &path_list())
}

/// `doc` (consumed) with the path list `list`.
fn with_path_list(doc: *mut DrDocument, list: &Value) -> *mut DrDocument {
    let text = CString::new(list.to_string()).unwrap();
    let mut err: *mut c_char = ptr::null_mut();
    let out = unsafe { dr_doc_with_paths_json(doc, text.as_ptr(), &mut err) };
    assert!(!out.is_null(), "{}", take_err_string(err));
    unsafe { dr_doc_free(doc) };
    out
}

fn with_vector_mask(doc: *mut DrDocument) -> *mut DrDocument {
    let shape = json!({"fill_rule": "nonzero", "subpaths": [
        {"closed": true, "anchors": [[12, 4], [48, 8], [30, 36]]}]});
    with_mask_shape(doc, &shape)
}

/// `doc` (consumed) with `shape` as layer 1's vector mask.
fn with_mask_shape(doc: *mut DrDocument, shape: &Value) -> *mut DrDocument {
    let text = CString::new(shape.to_string()).unwrap();
    let mut err: *mut c_char = ptr::null_mut();
    let out = unsafe { dr_doc_set_vector_mask(doc, 1, text.as_ptr(), ptr::null(), &mut err) };
    assert!(!out.is_null(), "{}", take_err_string(err));
    unsafe { dr_doc_free(doc) };
    out
}

/// A 60 × 40 base and a red layer "Top" over it.
fn two_layers(dir: &TempDir) -> *mut DrDocument {
    let doc = doc_from(dir, "base.png", &solid(60, 40, [10, 20, 30, 255]));
    common::add_layer(
        dir,
        "top.png",
        doc,
        0,
        &solid(60, 40, [200, 0, 0, 255]),
        "Top",
    )
}

pub fn document(dir: &TempDir) -> *mut DrDocument {
    with_vector_mask(with_paths(two_layers(dir)))
}

/// Every coordinate of two path lists equal within the fixed-point step, and
/// the names, kinds, order, closure and fill rules equal.
pub fn assert_paths_close(got: &[PathEntry], want: &[PathEntry], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}: count");
    for (g, w) in got.iter().zip(want) {
        assert_eq!((&g.name, g.kind), (&w.name, w.kind), "{what}");
        assert_shapes_close(&g.shape, &w.shape, what);
    }
}

pub fn assert_shapes_close(got: &PathShape, want: &PathShape, what: &str) {
    assert_eq!(got.fill_rule, want.fill_rule, "{what}: fill rule");
    assert_eq!(got.ops, want.ops, "{what}: operations");
    assert_eq!(got.subpaths.len(), want.subpaths.len(), "{what}");
    for (g, w) in got.subpaths.iter().zip(&want.subpaths) {
        assert_eq!(g.closed, w.closed, "{what}");
        assert_eq!(g.anchors.len(), w.anchors.len(), "{what}");
        for (a, b) in g.anchors.iter().zip(&w.anchors) {
            assert_eq!(a.smooth, b.smooth, "{what}");
            for (p, q) in [
                (a.point, b.point),
                (a.handle_in, b.handle_in),
                (a.handle_out, b.handle_out),
            ] {
                assert!(
                    (p[0] - q[0]).abs() <= 1e-4 && (p[1] - q[1]).abs() <= 1e-4,
                    "{what}: {p:?} vs {q:?}"
                );
            }
        }
    }
}

/// The 26-byte records of one subpath, computed here from Adobe's layout:
/// each length record's operation word the subpath's own from `ops` (0
/// exclude, 1 combine, 2 subtract, 3 intersect), else the fill rule's (0
/// even-odd, 1 nonzero).
pub fn expected_records(shape: &PathShape, canvas: (f64, f64)) -> Vec<u8> {
    let mut out = Vec::new();
    let mut record = |selector: u16, body: Vec<u8>| {
        out.extend_from_slice(&selector.to_be_bytes());
        out.extend_from_slice(&body);
        out.resize(out.len() + 24 - body.len(), 0);
    };
    record(6, vec![]);
    record(8, vec![0, 0]);
    let rule: i16 = if shape.fill_rule == FillRule::EvenOdd {
        0
    } else {
        1
    };
    for (k, sub) in shape.subpaths.iter().enumerate() {
        let op: i16 = match shape.ops.as_ref().map(|ops| ops[k]) {
            None => rule,
            Some(SubpathOp::Exclude) => 0,
            Some(SubpathOp::Unite) => 1,
            Some(SubpathOp::Subtract) => 2,
            Some(SubpathOp::Intersect) => 3,
        };
        let mut length = (sub.anchors.len() as u16).to_be_bytes().to_vec();
        length.extend_from_slice(&op.to_be_bytes());
        length.extend_from_slice(&1u16.to_be_bytes());
        record(if sub.closed { 0 } else { 3 }, length);
        for a in &sub.anchors {
            let mut knot = Vec::new();
            for p in [a.handle_in, a.point, a.handle_out] {
                for (v, side) in [(p[1], canvas.1), (p[0], canvas.0)] {
                    knot.extend_from_slice(
                        &((v / side * 16_777_216.0).round() as i32).to_be_bytes(),
                    );
                }
            }
            let selector = match (sub.closed, a.smooth) {
                (true, true) => 1,
                (true, false) => 2,
                (false, true) => 4,
                (false, false) => 5,
            };
            record(selector, knot);
        }
    }
    out
}

/// Resource `id`'s (Pascal name, body) in a classic PSD, by Adobe's layout.
pub fn resource(bytes: &[u8], id: u16) -> Option<(String, Vec<u8>)> {
    let be32 = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let mut at = 26;
    at += 4 + be32(at);
    let end = at + 4 + be32(at);
    at += 4;
    while at < end {
        let rid = u16::from_be_bytes(bytes[at + 4..at + 6].try_into().unwrap());
        let n = usize::from(bytes[at + 6]);
        let name = String::from_utf8(bytes[at + 7..at + 7 + n].to_vec()).unwrap();
        at += 6 + ((n + 2) & !1);
        let len = be32(at);
        if rid == id {
            return Some((name, bytes[at + 4..at + 4 + len].to_vec()));
        }
        at += 4 + len + len % 2;
    }
    None
}

#[test]
fn a_saved_paths_resource_is_adobes_record_layout() {
    let dir = TempDir::new().unwrap();
    let doc = document(&dir);
    let bytes = byte_save(doc, &dir.path().join("p.psd"), 0);
    let paths = unsafe { &*doc }.paths().to_vec();
    let (name, body) = resource(&bytes, 2000).expect("resource 2000");
    assert_eq!(name, "Curve");
    assert_eq!(body, expected_records(&paths[1].shape, (60.0, 40.0)));
    let (name, body) = resource(&bytes, 2001).expect("resource 2001");
    assert_eq!(name, "Box");
    assert_eq!(body, expected_records(&paths[2].shape, (60.0, 40.0)));
    let (_, body) = resource(&bytes, 1025).expect("the work path");
    assert_eq!(body, expected_records(&paths[0].shape, (60.0, 40.0)));
    unsafe { dr_doc_free(doc) };
}

#[test]
fn paths_and_a_vector_mask_round_trip_through_every_rgb_container() {
    let dir = TempDir::new().unwrap();
    let doc = document(&dir);
    let want_paths = unsafe { &*doc }.paths().to_vec();
    let want_mask = unsafe { &*doc }
        .vector_mask(1)
        .expect("the vector mask")
        .shape;
    for (container, name) in [(0, "r.psd"), (1, "r.psb"), (2, "r.tif")] {
        let path = dir.path().join(name);
        byte_save(doc, &path, container);
        let reopened = byte_open(&path);
        let back = unsafe { &*reopened };
        assert_paths_close(back.paths(), &want_paths, name);
        let view = back.vector_mask(1).expect("the vector mask comes back");
        assert!(view.enabled && view.linked && !view.has_raster, "{name}");
        assert_shapes_close(&view.shape, &want_mask, name);
        if container == 0 {
            // …and the reopened document keeps both through `.doctored`.
            let native = dir.path().join("r.doctored");
            back.save_native(native.to_str().unwrap()).unwrap();
            let again = DrDocument::open(native.to_str().unwrap()).unwrap();
            assert_paths_close(again.paths(), &want_paths, "native");
            assert!(again.vector_mask(1).is_some(), "native vector mask");
        }
        unsafe { dr_doc_free(reopened) };
    }

    // 16 bits, through the promoted document.
    let mut err: *mut c_char = ptr::null_mut();
    let wide = unsafe { dr_doc_promote_structure(doc, LIMIT, 0, ptr::null(), &mut err) };
    assert!(!wide.is_null(), "{}", take_err_string(err));
    let wide = unsafe { Box::from_raw(wide) };
    let path = dir.path().join("r16.psd");
    typed_save(&wide, &path);
    let back = typed_open(&path);
    assert_paths_close(back.paths(), &want_paths, "16 bits");
    let view = back.vector_mask(1).expect("the 16-bit vector mask");
    assert_shapes_close(&view.shape, &want_mask, "16 bits");
    unsafe { dr_doc_free(doc) };
}

// ------------------------------------------- per-subpath operations --

/// Four closed subpaths on the 60 × 40 canvas, combined by `unite`,
/// `subtract`, `intersect` (one smooth anchor) and `exclude`.
fn held_subpaths() -> Value {
    json!([
        {"closed": true, "op": "unite", "anchors": [[5, 5], [40, 5], [40, 30], [5, 30]]},
        {"closed": true, "op": "subtract", "anchors": [[10, 10], [20, 10], [20, 20], [10, 20]]},
        {"closed": true, "op": "intersect", "anchors": [
            {"x": 8, "y": 8, "in": [6.5, 12.25], "out": [10.5, 4.75], "smooth": true},
            [50, 8], [50, 35], [8, 35]]},
        {"closed": true, "op": "exclude", "anchors": [[30, 2], [55, 2], [55, 12], [30, 12]]}
    ])
}

const HELD_OPS: [SubpathOp; 4] = [
    SubpathOp::Unite,
    SubpathOp::Subtract,
    SubpathOp::Intersect,
    SubpathOp::Exclude,
];

/// `dr_doc_psd_export_report`'s losses for a layered PSD.
fn psd_export_losses(doc: *const DrDocument) -> Vec<String> {
    let mut err: *mut c_char = ptr::null_mut();
    let raw = unsafe { dr_doc_psd_export_report(doc, 0, 0, &mut err) };
    assert!(!raw.is_null(), "{}", take_err_string(err));
    let report: Value = serde_json::from_str(&take_err_string(raw)).expect("report JSON");
    report["losses"]
        .as_array()
        .expect("losses")
        .iter()
        .map(|line| line.as_str().expect("a sentence").to_string())
        .collect()
}

/// A saved path, the work path and a raster-less vector mask holding the
/// four operations: each subpath's length record holds its own word, and
/// all three come back with their operations through every RGB container,
/// the mask as a `vmsk` (no raster part, no sentence).
#[test]
fn paths_and_a_vector_mask_holding_operations_round_trip_through_every_rgb_container() {
    let dir = TempDir::new().unwrap();
    let list = json!({"paths": [
        {"kind": "work", "fill_rule": "nonzero", "subpaths": held_subpaths()},
        {"kind": "saved", "name": "Held", "fill_rule": "nonzero", "subpaths": held_subpaths()}
    ]});
    let doc = with_mask_shape(
        with_path_list(two_layers(&dir), &list),
        &json!({"fill_rule": "nonzero", "subpaths": held_subpaths()}),
    );
    let want_paths = unsafe { &*doc }.paths().to_vec();
    assert_eq!(want_paths[1].shape.ops.as_deref(), Some(&HELD_OPS[..]));
    let want_mask = unsafe { &*doc }
        .vector_mask(1)
        .expect("the vector mask")
        .shape;
    assert_eq!(want_mask.ops.as_deref(), Some(&HELD_OPS[..]));
    let losses = psd_export_losses(doc);
    assert!(
        !losses.iter().any(|l| l.starts_with("Path “Held”")
            || l.starts_with("The work path")
            || l.starts_with("The vector mask on “Top”")),
        "{losses:?}"
    );
    let bytes = byte_save(doc, &dir.path().join("held.psd"), 0);
    let (name, body) = resource(&bytes, 2000).expect("resource 2000");
    assert_eq!(name, "Held");
    assert_eq!(body, expected_records(&want_paths[1].shape, (60.0, 40.0)));
    let (_, body) = resource(&bytes, 1025).expect("the work path");
    assert_eq!(body, expected_records(&want_paths[0].shape, (60.0, 40.0)));
    for (container, name) in [(0, "h.psd"), (1, "h.psb"), (2, "h.tif")] {
        let path = dir.path().join(name);
        byte_save(doc, &path, container);
        let losses = common::psd_photoshop::strings(&import_report(&path), "verified_losses");
        assert!(
            !losses.iter().any(|l| l.starts_with("Path “Held”")
                || l.starts_with("The work path")
                || l.contains("has a vector mask")),
            "{name}: {losses:?}"
        );
        let reopened = byte_open(&path);
        let back = unsafe { &*reopened };
        assert_paths_close(back.paths(), &want_paths, name);
        let view = back.vector_mask(1).expect("the vector mask comes back");
        assert!(view.enabled && view.linked && !view.has_raster, "{name}");
        assert_shapes_close(&view.shape, &want_mask, name);
        unsafe { dr_doc_free(reopened) };
    }

    // 16 bits, through the promoted document.
    let mut err: *mut c_char = ptr::null_mut();
    let wide = unsafe { dr_doc_promote_structure(doc, LIMIT, 0, ptr::null(), &mut err) };
    assert!(!wide.is_null(), "{}", take_err_string(err));
    let wide = unsafe { Box::from_raw(wide) };
    let path = dir.path().join("h16.psd");
    typed_save(&wide, &path);
    let back = typed_open(&path);
    assert_paths_close(back.paths(), &want_paths, "16 bits");
    let view = back.vector_mask(1).expect("the 16-bit vector mask");
    assert!(!view.has_raster, "16 bits");
    assert_shapes_close(&view.shape, &want_mask, "16 bits");
    unsafe { dr_doc_free(doc) };
}

/// An outer rectangle and a counter-wound inner one on the 60 × 40 canvas.
const OUTER: [[f64; 2]; 4] = [[8.0, 6.0], [52.0, 6.0], [52.0, 34.0], [8.0, 34.0]];
const INNER_REVERSED: [[f64; 2]; 4] = [[20.0, 14.0], [20.0, 26.0], [40.0, 26.0], [40.0, 14.0]];

/// A saved path holding one operation on every subpath is written as the
/// words that read back as a fill rule (every 1 nonzero, every 0 even-odd)
/// with no operations, and the export report says so.
#[test]
fn a_path_holding_one_operation_on_every_subpath_is_written_as_its_fill_rule() {
    for (op, rule, word, fill) in [
        ("unite", "nonzero", 1i16, FillRule::NonZero),
        ("exclude", "even-odd", 0, FillRule::EvenOdd),
    ] {
        let dir = TempDir::new().unwrap();
        let list = json!({"paths": [{"kind": "saved", "name": "Same", "fill_rule": "nonzero",
            "subpaths": [{"closed": true, "op": op, "anchors": OUTER},
                         {"closed": true, "op": op, "anchors": INNER_REVERSED}]}]});
        let doc = with_path_list(two_layers(&dir), &list);
        let want = unsafe { &*doc }.paths()[0].shape.clone();
        let sentence = format!("Path “Same” holds {op} on every subpath, which a PSD path holds as its {rule} fill rule; it is written, and reopens under that rule without its operations.");
        let losses = psd_export_losses(doc);
        assert!(losses.contains(&sentence), "{op}: {losses:?}");
        let path = dir.path().join("same.psd");
        let bytes = byte_save(doc, &path, 0);
        let (_, body) = resource(&bytes, 2000).expect("the path is written");
        assert_eq!(body, expected_records(&want, (60.0, 40.0)), "{op}");
        let words: Vec<i16> = body
            .as_chunks::<26>()
            .0
            .iter()
            .filter(|r| matches!(u16::from_be_bytes([r[0], r[1]]), 0 | 3))
            .map(|r| i16::from_be_bytes([r[4], r[5]]))
            .collect();
        assert_eq!(words, [word, word], "{op}");
        let reopened = byte_open(&path);
        let back = &unsafe { &*reopened }.paths()[0].shape;
        assert_eq!(back.ops, None, "{op}");
        assert_eq!(back.fill_rule, fill, "{op}");
        unsafe { dr_doc_free(reopened) };
        unsafe { dr_doc_free(doc) };
    }
}

/// The writers write a vector mask as a `vmsk` only when Doctored reads the
/// same mask back (`psd_paths::vmsk_holds`): Top's live vector mask of
/// `OUTER` united, then `second`, is written as pixels with its sentence,
/// and the reopened document shows the live picture, `centre` at (30, 20).
fn written_as_pixels(second: Value, centre: [u8; 4]) {
    let sentence = "The vector mask on “Top” is written as pixels, an ordinary layer mask of its rendered shape; its path is not written.";
    let dir = TempDir::new().unwrap();
    let shape = json!({"fill_rule": "nonzero", "subpaths": [
        {"closed": true, "op": "unite", "anchors": OUTER}, second]});
    let doc = with_mask_shape(two_layers(&dir), &shape);
    let losses = psd_export_losses(doc);
    assert!(losses.iter().any(|l| l == sentence), "{losses:?}");
    let live = common::flat_pixels(doc);
    assert_eq!(common::pixel(&live, 60, 30, 20), centre, "live");
    let path = dir.path().join("pixels.psd");
    let bytes = byte_save(doc, &path, 0);
    assert!(!bytes.windows(8).any(|w| w == b"8BIMvmsk"), "no vmsk");
    let reopened = byte_open(&path);
    assert!(unsafe { &*reopened }.vector_mask(1).is_none());
    let back = common::flat_pixels(reopened);
    assert_eq!(common::pixel(&back, 60, 30, 20), centre, "reopened");
    let worst = live
        .iter()
        .zip(&back)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap();
    assert!(worst <= 1, "the reopened composite differs by {worst}");
    unsafe { dr_doc_free(reopened) };
    unsafe { dr_doc_free(doc) };
}

/// A rectangle intersected with a subpath of one anchor covers nothing live
/// (the subpath encloses nothing), where the import would skip that
/// subpath and draw the rectangle: written as pixels.
#[test]
fn a_vector_mask_holding_a_one_anchor_subpath_beside_operations_is_written_as_pixels() {
    written_as_pixels(
        json!({"closed": true, "op": "intersect", "anchors": [[30, 20]]}),
        [10, 20, 30, 255],
    );
}

/// An outer rectangle united with a counter-wound inner one covers the
/// inner one, where a `vmsk` of every word 1 reads back under the nonzero
/// rule with a hole there: written as pixels.
#[test]
fn a_vector_mask_holding_one_operation_on_every_subpath_is_written_as_pixels() {
    written_as_pixels(
        json!({"closed": true, "op": "unite", "anchors": INNER_REVERSED}),
        [200, 0, 0, 255],
    );
}

#[test]
fn a_vector_mask_beside_a_raster_mask_keeps_its_baked_mask() {
    let dir = TempDir::new().unwrap();
    let doc = doc_from(&dir, "b.png", &solid(60, 40, [10, 20, 30, 255]));
    let doc = common::add_layer(
        &dir,
        "t.png",
        doc,
        0,
        &solid(60, 40, [200, 0, 0, 255]),
        "Top",
    );
    let masked = unsafe { &*doc }
        .add_mask(1, MaskKind::RevealAll)
        .expect("a raster mask");
    unsafe { dr_doc_free(doc) };
    let both = with_vector_mask(Box::into_raw(Box::new(masked)));
    let path = dir.path().join("both.psd");
    let bytes = byte_save(both, &path, 0);
    assert!(
        !bytes.windows(8).any(|w| w == b"8BIMvmsk"),
        "no vmsk beside a raster part"
    );
    let reopened = byte_open(&path);
    assert!(unsafe { &*reopened }.vector_mask(1).is_none());
    assert!(
        unsafe { &*reopened }.layers[1].mask.is_some(),
        "the baked mask"
    );
    unsafe { dr_doc_free(reopened) };
    unsafe { dr_doc_free(both) };
}

/// One saved-path resource: `8BIM`, the id, the Pascal name padded even,
/// the body (Adobe's image resource block).
fn path_resource(id: u16, name: &str, records: &[u8]) -> Vec<u8> {
    let mut out = b"8BIM".to_vec();
    out.extend_from_slice(&id.to_be_bytes());
    out.push(name.len() as u8);
    out.extend_from_slice(name.as_bytes());
    if name.len().is_multiple_of(2) {
        out.push(0);
    }
    out.extend_from_slice(&(records.len() as u32).to_be_bytes());
    out.extend_from_slice(records);
    out
}

/// Import is entry by entry: a saved path whose shape the model refuses (a
/// subpath with no knot) is dropped with its sentence and claims nothing, so
/// a later path of the same name is kept.
#[test]
fn a_refused_path_is_dropped_alone() {
    let record = |selector: u16, body: &[u8]| {
        let mut r = selector.to_be_bytes().to_vec();
        r.extend_from_slice(body);
        r.resize(26, 0);
        r
    };
    let empty = [
        record(6, &[]),
        record(8, &[]),
        record(0, &[0, 0, 0, 1, 0, 1]),
    ]
    .concat();
    let square = {
        let pairs = [(0.25, 0.25), (0.25, 0.75), (0.75, 0.75), (0.75, 0.25)];
        let mut out = [
            record(6, &[]),
            record(8, &[]),
            record(0, &[0, 4, 0, 1, 0, 1]),
        ]
        .concat();
        for (v, h) in pairs {
            let mut knot = Vec::new();
            for _ in 0..3 {
                knot.extend_from_slice(&((v * 16_777_216.0) as i32).to_be_bytes());
                knot.extend_from_slice(&((h * 16_777_216.0) as i32).to_be_bytes());
            }
            out.extend(record(2, &knot));
        }
        out
    };
    let resources = [
        path_resource(2000, "Dup", &empty),
        path_resource(2001, "Dup", &square),
    ]
    .concat();
    let base = fixture::fixture(
        &[fixture::Record::raster(
            [0, 0, 8, 8],
            &[9, 9, 9, 255].repeat(64),
            false,
        )],
        [8, 8],
        false,
    );
    // Adobe's header (26 bytes), the empty colour-mode section, then the
    // resource section this test fills.
    let mut bytes = base[..30].to_vec();
    bytes.extend_from_slice(&(resources.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&resources);
    bytes.extend_from_slice(&base[34..]);
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("dup.psd");
    std::fs::write(&path, bytes).unwrap();
    let losses = common::psd_photoshop::strings(&import_report(&path), "verified_losses");
    assert!(
        losses
            .iter()
            .any(|l| l.starts_with("Path “Dup” is not imported:")),
        "{losses:?}"
    );
    let doc = byte_open(&path);
    let paths = unsafe { &*doc }.paths();
    assert_eq!(paths.len(), 1, "the second Dup is kept");
    assert_eq!(paths[0].name, "Dup");
    assert_eq!(paths[0].shape.subpaths[0].anchors.len(), 4);
    unsafe { dr_doc_free(doc) };
}

/// A file's saved path whose subpaths' words mix 1 and 2 imports holding
/// them (`unite`, `subtract`) under the nonzero rule with no sentence; one
/// that names a word outside 0–3 keeps its outline under the nonzero rule
/// with no operations, and its sentence.
#[test]
fn a_files_mix_of_operation_words_imports_as_operations() {
    let canvas = (8.0, 8.0);
    let outer = |op| {
        closed_subpath(
            &[(1.0, 1.0), (7.0, 1.0), (7.0, 7.0), (1.0, 7.0)],
            op,
            canvas,
        )
    };
    let inner = |op| {
        closed_subpath(
            &[(3.0, 3.0), (5.0, 3.0), (5.0, 5.0), (3.0, 5.0)],
            op,
            canvas,
        )
    };
    let resources = [
        path_resource(2000, "Mixed", &path_body(0, &[outer(1), inner(2)])),
        path_resource(2001, "Odd", &path_body(0, &[outer(1), inner(7)])),
    ]
    .concat();
    let base = fixture::fixture(
        &[fixture::Record::raster(
            [0, 0, 8, 8],
            &[9, 9, 9, 255].repeat(64),
            false,
        )],
        [8, 8],
        false,
    );
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("words.psd");
    std::fs::write(&path, with_resources(&base, &resources)).unwrap();
    let losses = common::psd_photoshop::strings(&import_report(&path), "verified_losses");
    assert!(
        !losses.iter().any(|l| l.starts_with("Path “Mixed”")),
        "{losses:?}"
    );
    let odd = "Path “Odd” names a subpath operation Doctored does not know; Doctored keeps its outline under one fill rule (nonzero).";
    assert!(losses.iter().any(|l| l == odd), "{losses:?}");
    let doc = byte_open(&path);
    let paths = unsafe { &*doc }.paths();
    let shape = |name: &str| {
        &paths
            .iter()
            .find(|p| p.name == name)
            .unwrap_or_else(|| panic!("{name}"))
            .shape
    };
    assert_eq!(
        shape("Mixed").ops.as_deref(),
        Some(&[SubpathOp::Unite, SubpathOp::Subtract][..])
    );
    assert_eq!(shape("Mixed").fill_rule, FillRule::NonZero);
    assert_eq!(shape("Odd").ops, None);
    assert_eq!(shape("Odd").fill_rule, FillRule::NonZero);
    unsafe { dr_doc_free(doc) };
}

// ------------------------------------------- a `vmsk` that is not carried --

/// The report's sentence for a record whose mask the layered import drops.
pub const DROPPED: &str = "“Duplicate” has a raster mask channel or advanced mask metadata; layered import drops it: vector, real-user (-3), or advanced mask behavior is unsupported.";

/// One 26-byte path record: the selector, then `body`, zero-padded.
fn path_record(selector: u16, body: &[u8]) -> Vec<u8> {
    let mut out = selector.to_be_bytes().to_vec();
    out.extend_from_slice(body);
    out.resize(26, 0);
    out
}

/// A closed subpath by Adobe's layout: its length record (the knot count,
/// the combine `operation`, then 1) and an unlinked knot per corner, each of
/// its three points the corner as a (vertical, horizontal) pair of 8.24
/// fractions of a `canvas`.
pub fn closed_subpath(corners: &[(f64, f64)], operation: i16, canvas: (f64, f64)) -> Vec<u8> {
    let mut length = (corners.len() as u16).to_be_bytes().to_vec();
    length.extend_from_slice(&operation.to_be_bytes());
    length.extend_from_slice(&1u16.to_be_bytes());
    let mut out = path_record(0, &length);
    for &(x, y) in corners {
        let mut knot = Vec::new();
        for _ in 0..3 {
            knot.extend_from_slice(&((y / canvas.1 * 16_777_216.0).round() as i32).to_be_bytes());
            knot.extend_from_slice(&((x / canvas.0 * 16_777_216.0).round() as i32).to_be_bytes());
        }
        out.extend(path_record(2, &knot));
    }
    out
}

/// A path's records: the fill rule record, the initial fill record
/// (`initial` 1: the path starts from all pixels), then `subpaths`.
fn path_body(initial: u16, subpaths: &[Vec<u8>]) -> Vec<u8> {
    let mut out = path_record(6, &[]);
    out.extend(path_record(8, &initial.to_be_bytes()));
    for subpath in subpaths {
        out.extend_from_slice(subpath);
    }
    out
}

/// A `vmsk` body: version 3, flags 0 (enabled, linked, not inverted), then
/// the path's records.
pub fn vmsk(initial: u16, subpaths: &[Vec<u8>]) -> Vec<u8> {
    let mut out = 3u32.to_be_bytes().to_vec();
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend(path_body(initial, subpaths));
    out
}

/// `base` (a `fixture::fixture` file) with `resources` as its image
/// resource section: Adobe's header (26 bytes) and the empty colour-mode
/// section stay, the empty resource section is replaced.
fn with_resources(base: &[u8], resources: &[u8]) -> Vec<u8> {
    let mut bytes = base[..30].to_vec();
    bytes.extend_from_slice(&(resources.len() as u32).to_be_bytes());
    bytes.extend_from_slice(resources);
    bytes.extend_from_slice(&base[34..]);
    bytes
}

/// A shape layer whose second subpath SUBTRACTS (operation 2) is carried: a
/// fill layer under its vector mask, which holds the file's operations, so
/// it shows the ring around the hole the record's pixels show. One whose
/// path starts from all pixels (an initial fill record of 1) is not
/// carried, so the record keeps the pixels Photoshop stored (already
/// masked: a ring around a transparent hole) and the dropped-mask sentence.
#[test]
fn a_subtracting_vector_mask_is_carried_and_one_from_all_pixels_keeps_the_records_pixels() {
    let canvas = (64.0, 48.0);
    let outer = closed_subpath(
        &[(8.0, 8.0), (56.0, 8.0), (56.0, 40.0), (8.0, 40.0)],
        1,
        canvas,
    );
    let hole = closed_subpath(
        &[(24.0, 16.0), (40.0, 16.0), (40.0, 32.0), (24.0, 32.0)],
        2,
        canvas,
    );
    let pixels: Vec<u8> = (8..40)
        .flat_map(|y| {
            (8..56).flat_map(move |x| {
                if (24..40).contains(&x) && (16..32).contains(&y) {
                    [0, 0, 0, 0]
                } else {
                    [40, 40, 200, 255]
                }
            })
        })
        .collect();
    let dir = TempDir::new().unwrap();
    for (what, body, carried) in [
        ("subtracted", vmsk(0, &[outer.clone(), hole]), true),
        ("from all pixels", vmsk(1, &[outer]), false),
    ] {
        let mut record = fixture::Record::raster([8, 8, 40, 56], &pixels, false);
        record.flags = 0x18;
        record.blocks = [
            fixture::block(b"SoCo", &soco_body()),
            fixture::block(b"vmsk", &body),
        ]
        .concat();
        let path = dir.path().join(format!("{what}.psd"));
        std::fs::write(&path, fixture::fixture(&[record], [64, 48], false)).unwrap();
        let losses = common::psd_photoshop::strings(&import_report(&path), "verified_losses");
        assert_eq!(
            losses.iter().any(|l| l.contains(DROPPED)),
            !carried,
            "{what}: {losses:?}"
        );
        let doc = byte_open(&path);
        assert_eq!(unsafe { &*doc }.vector_mask(0).is_some(), carried, "{what}");
        assert_eq!(
            common::ffi_meta(doc, 0).is_some_and(|m| m.contains("\"type\":\"fill\"")),
            carried,
            "{what}: a fill layer when carried"
        );
        if carried {
            let view: Value =
                serde_json::from_str(&take_err_string(unsafe { dr_doc_vector_mask_json(doc, 0) }))
                    .expect("vector mask JSON");
            let ops: Vec<&str> = view["subpaths"]
                .as_array()
                .expect("subpaths")
                .iter()
                .map(|s| s["op"].as_str().unwrap_or("none"))
                .collect();
            assert_eq!(ops, ["unite", "subtract"], "{what}");
        }
        let flat = common::flat_pixels(doc);
        assert_eq!(common::pixel(&flat, 64, 12, 12)[3], 255, "{what}: the ring");
        assert_eq!(common::pixel(&flat, 64, 32, 24)[3], 0, "{what}: the hole");
        unsafe { dr_doc_free(doc) };
    }
}

/// The file's paths and its vector masks share the document's one anchor
/// cap (65,536). Two saved paths of 32,768 anchors fill it, so a raster
/// record's 4-anchor `vmsk` is not carried: it is drawn into the layer's
/// raster mask with its sentence, both paths are kept, and the opened
/// document saves as `.doctored`, which refuses a document past the cap.
#[test]
fn a_vector_mask_past_the_anchor_cap_the_paths_fill_is_not_carried() {
    let canvas = (64.0, 48.0);
    let full: Vec<(f64, f64)> = (0..32_768u32)
        .map(|k| (f64::from(k % 64), f64::from(k / 64 % 48)))
        .collect();
    let path = path_body(0, &[closed_subpath(&full, 1, canvas)]);
    let resources = [
        path_resource(2000, "A", &path),
        path_resource(2001, "B", &path),
    ]
    .concat();
    let mut record =
        fixture::Record::raster([0, 0, 48, 64], &[9, 9, 9, 255].repeat(64 * 48), false);
    let rectangle = closed_subpath(
        &[(8.0, 8.0), (56.0, 8.0), (56.0, 40.0), (8.0, 40.0)],
        1,
        canvas,
    );
    record.blocks = fixture::block(b"vmsk", &vmsk(0, &[rectangle]));
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("cap.psd");
    std::fs::write(
        &file,
        with_resources(&fixture::fixture(&[record], [64, 48], false), &resources),
    )
    .unwrap();
    // Not carried, the path is drawn into a raster mask with its sentence.
    let losses = common::psd_photoshop::strings(&import_report(&file), "verified_losses");
    assert!(
        losses
            .iter()
            .any(|l| l.contains("is imported as a raster mask drawn from its path")),
        "{losses:?}"
    );
    let doc = byte_open(&file);
    let document = unsafe { &*doc };
    assert!(document.vector_mask(0).is_none());
    let flat = common::flat_pixels(doc);
    assert_eq!(
        common::pixel(&flat, 64, 30, 20)[3],
        255,
        "inside the rectangle"
    );
    assert_eq!(common::pixel(&flat, 64, 2, 2)[3], 0, "outside it");
    assert_eq!(document.paths().len(), 2, "both paths are kept");
    let native = dir.path().join("cap.doctored");
    document
        .save_native(native.to_str().unwrap())
        .expect("the opened file saves");
    unsafe { dr_doc_free(doc) };
}

/// A raster record (the fixture's “Duplicate”) over a `canvas`, under `body`
/// as its `vmsk`.
fn masked_raster(canvas: [u32; 2], body: &[u8]) -> Vec<u8> {
    let mut record = fixture::Record::raster([0, 0, 4, 4], &[9, 9, 9, 255].repeat(16), false);
    record.blocks = fixture::block(b"vmsk", body);
    fixture::fixture(&[record], canvas, false)
}

/// A `vmsk` holding operations beside a subpath of one anchor is not
/// carried (the bake skips that subpath where the live fold would not:
/// `psd_paths::vmsk_holds`), so on a raster record it is still drawn from
/// its path.
#[test]
fn a_vector_mask_with_a_one_anchor_subpath_beside_operations_is_drawn_from_its_path() {
    let canvas = (64.0, 48.0);
    let body = vmsk(
        0,
        &[
            closed_subpath(
                &[(8.0, 8.0), (56.0, 8.0), (56.0, 40.0), (8.0, 40.0)],
                1,
                canvas,
            ),
            closed_subpath(&[(30.0, 20.0)], 2, canvas),
        ],
    );
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("dot.psd");
    std::fs::write(&file, masked_raster([64, 48], &body)).unwrap();
    let losses = common::psd_photoshop::strings(&import_report(&file), "verified_losses");
    assert!(
        losses.iter().any(|l| l.contains("drawn from its path")),
        "{losses:?}"
    );
    let doc = byte_open(&file);
    assert!(unsafe { &*doc }.vector_mask(0).is_none());
    assert!(unsafe { &*doc }.layers[0].mask.is_some(), "the drawn mask");
    unsafe { dr_doc_free(doc) };
}

/// The import draws a vector mask it does not carry as one coverage of the
/// shape with its operations over the canvas, so it draws only a mask within
/// the path caps (4,096 subpaths, 32,768 anchors), whatever the canvas; any
/// other is dropped with the dropped-mask sentence and never drawn. A mask
/// within them that passes the fold's one work budget refuses the layered
/// open by the layer's name instead.
#[test]
fn a_vector_mask_past_the_path_caps_is_dropped_and_one_past_the_fold_work_refuses() {
    use doctored_core::psd_vector_mask_bake::vmsk_bakes;
    let canvas = (64.0, 48.0);
    let triangle = |k: usize, operation: i16| {
        let x = (k % 60) as f64;
        closed_subpath(
            &[(x, 2.0), (x + 3.0, 2.0), (x + 1.5, 40.0)],
            operation,
            canvas,
        )
    };
    let rectangle = |x0: f64, y0: f64, x1: f64, y1: f64, operation: i16| {
        closed_subpath(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], operation, canvas)
    };
    let huge = (30_000, 30_000);
    // Two small subpaths, the second subtracting: drawn on a small canvas
    // and on a large one.
    let two = vmsk(0, &[triangle(0, 1), triangle(1, 2)]);
    assert!(vmsk_bakes(&two, (64, 48)));
    assert!(
        vmsk_bakes(&two, huge),
        "two small subpaths on 30000 × 30000"
    );
    // Two subpaths over the whole canvas bake on any canvas: no cap counts
    // the samples a mask covers.
    let whole = vmsk(
        0,
        &[
            rectangle(0.0, 0.0, 64.0, 48.0, 1),
            rectangle(0.0, 0.0, 64.0, 48.0, 2),
        ],
    );
    assert!(vmsk_bakes(&whole, (64, 48)));
    assert!(vmsk_bakes(&whole, (2048, 1024)));
    assert!(vmsk_bakes(&whole, huge), "two whole-canvas subpaths");
    // 513 whole-canvas rectangles from all pixels on 2048 × 1024 (the
    // file's mask starts from all pixels, so it is not carried and reaches
    // the bake). Within the path caps, so the report says it is drawn; but
    // with the leading unite dropped (all ∪ S is all), 512 whole-canvas
    // subtracts cross every one of the 1,024 rows, 1,025 runs × 512 present
    // subpaths a row, past the fold's work budget (`MAX_SCAN_WORK`), so the
    // layered open is refused by the layer's name.
    let full: Vec<Vec<u8>> = (0..513)
        .map(|k| rectangle(0.0, 0.0, 64.0, 48.0, if k == 0 { 1 } else { 2 }))
        .collect();
    let body = vmsk(1, &full);
    assert!(vmsk_bakes(&body, (2048, 1024)));
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("passes.psd");
    std::fs::write(&file, masked_raster([2048, 1024], &body)).unwrap();
    let losses = common::psd_photoshop::strings(&import_report(&file), "verified_losses");
    assert!(
        losses.iter().any(|l| l.contains("drawn from its path")),
        "{losses:?}"
    );
    assert!(!losses.iter().any(|l| l.contains(DROPPED)), "{losses:?}");
    let reason = refused_open(&file);
    assert!(
        reason.contains("PSD vector mask on layer “Duplicate” could not be drawn"),
        "{reason}"
    );
    // One subpath past the anchor cap.
    let anchors: Vec<(f64, f64)> = (0..32_769u32)
        .map(|k| (f64::from(k % 64), f64::from(k / 64 % 48)))
        .collect();
    assert!(!vmsk_bakes(
        &vmsk(1, &[closed_subpath(&anchors, 1, canvas)]),
        (64, 48)
    ));
    // One subpath past the subpath cap.
    let many: Vec<Vec<u8>> = (0..4097)
        .map(|k| triangle(k, if k == 0 { 1 } else { 2 }))
        .collect();
    let body = vmsk(0, &many);
    assert!(!vmsk_bakes(&body, (64, 48)));
    let file = dir.path().join("many.psd");
    std::fs::write(&file, masked_raster([64, 48], &body)).unwrap();
    let losses = common::psd_photoshop::strings(&import_report(&file), "verified_losses");
    assert!(losses.iter().any(|l| l.contains(DROPPED)), "{losses:?}");
    assert!(
        !losses.iter().any(|l| l.contains("drawn from its path")),
        "{losses:?}"
    );
    let doc = byte_open(&file);
    assert!(
        unsafe { &*doc }.layers[0].mask.is_none(),
        "no mask is drawn"
    );
    unsafe { dr_doc_free(doc) };
}

/// The bake draws over the canvas and checks no window of its own: the
/// container refuses a canvas past the 100 MP editing limit before any
/// record is walked, so the bake's one window never reaches the
/// rasterizer's pixel limits (`psd_vector_mask_bake`). A mask from all
/// pixels, of a large add and a small subtract, on a 30000 × 30000 canvas
/// and on a canvas one row past 100 MP, never reaches the bake: the report
/// refuses the file at its header.
#[test]
fn a_canvas_past_the_editing_limit_never_reaches_the_bake() {
    let canvas = (64.0, 48.0);
    let rectangle = |x0: f64, y0: f64, x1: f64, y1: f64, operation: i16| {
        closed_subpath(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], operation, canvas)
    };
    let body = vmsk(
        1,
        &[
            rectangle(0.0, 0.0, 43.0, 32.0, 1),
            rectangle(2.0, 2.0, 4.0, 4.0, 2),
        ],
    );
    let small = masked_raster([64, 48], &body);
    let dir = TempDir::new().unwrap();
    // Within the limit the same file reports, its mask drawn from its path.
    let file = dir.path().join("small.psd");
    std::fs::write(&file, &small).unwrap();
    let losses = common::psd_photoshop::strings(&import_report(&file), "verified_losses");
    assert!(
        losses.iter().any(|l| l.contains("drawn from its path")),
        "{losses:?}"
    );
    for (width, height) in [(30_000u32, 30_000u32), (10_000, 10_001)] {
        let mut bytes = small.clone();
        // The PSD header: height at byte 14, width at byte 18, big-endian.
        bytes[14..18].copy_from_slice(&height.to_be_bytes());
        bytes[18..22].copy_from_slice(&width.to_be_bytes());
        let file = dir.path().join(format!("{width}x{height}.psd"));
        std::fs::write(&file, &bytes).unwrap();
        let mut err: *mut c_char = ptr::null_mut();
        let raw = unsafe {
            doctored_core::ffi_psd::dr_psd_import_report(cpath(&file).as_ptr(), &mut err)
        };
        assert!(raw.is_null(), "{width} × {height} reported");
        let reason = take_err_string(err);
        assert!(
            reason.contains("exceeds the 100 MP editing limit"),
            "{width} × {height}: {reason}"
        );
    }
}

/// One coverage of the shape shares ONE work budget over the whole mask
/// (`artwork_ops_coverage`'s charge: the canvas's pixels, then per row
/// interval the runs times the present subpaths), where the per-subpath
/// draw gave each subpath its own. A mask from all pixels (an initial fill
/// of 1, so not carried) less N full-height stripes on 1024 × 1024, where
/// no head rewrite applies, costs about (2N + 1) · N · 1,024: 100 stripes
/// bake, and 400 (801 runs × 400 present × 1,024 rows = 328,089,600, past
/// 256,000,000), which the per-subpath draw baked, refuse the layered open
/// by the layer's name.
#[test]
fn a_vector_mask_past_the_fold_work_refuses_the_layered_open() {
    use doctored_core::psd_vector_mask_bake::vmsk_bakes;
    let canvas = (1024.0, 1024.0);
    // Stripe k: x in [2k, 2k + 1], the whole height, subtracting.
    let stripes = |n: u32| -> Vec<u8> {
        let subpaths: Vec<Vec<u8>> = (0..n)
            .map(|k| {
                let x = f64::from(2 * k);
                closed_subpath(
                    &[(x, 0.0), (x + 1.0, 0.0), (x + 1.0, 1024.0), (x, 1024.0)],
                    2,
                    canvas,
                )
            })
            .collect();
        vmsk(1, &subpaths)
    };
    let dir = TempDir::new().unwrap();
    for n in [100u32, 400] {
        let body = stripes(n);
        assert!(vmsk_bakes(&body, (1024, 1024)), "{n} stripes");
        let file = dir.path().join(format!("stripes{n}.psd"));
        std::fs::write(&file, masked_raster([1024, 1024], &body)).unwrap();
        let losses = common::psd_photoshop::strings(&import_report(&file), "verified_losses");
        assert!(
            losses.iter().any(|l| l.contains("drawn from its path")),
            "{n} stripes: {losses:?}"
        );
        if n == 100 {
            let doc = byte_open(&file);
            let mask = unsafe { &*doc }.layers[0]
                .mask
                .as_ref()
                .map(|plane| plane.samples().clone());
            unsafe { dr_doc_free(doc) };
            let mask = mask.expect("100 stripes: the drawn mask");
            // Row 512: inside stripe 0, the gap after it, past the last.
            for (x, want) in [(0usize, 0u8), (1, 255), (300, 255)] {
                assert_eq!(mask[512 * 1024 + x], want, "100 stripes: column {x}");
            }
        } else {
            let reason = refused_open(&file);
            assert!(
                reason.contains("PSD vector mask on layer “Duplicate” could not be drawn"),
                "{n} stripes: {reason}"
            );
        }
    }
}

/// The zigzag on an 8 × 8000 canvas, combined by `operation`: 32,760 edges
/// that each cross all 8,000 rows, past the rasterizer's work limit.
fn zigzag(operation: i16) -> Vec<u8> {
    let zigzag: Vec<(f64, f64)> = (0..32_760u32)
        .map(|k| (f64::from(k % 8), if k % 2 == 0 { 0.0 } else { 8000.0 }))
        .collect();
    closed_subpath(&zigzag, operation, (8.0, 8000.0))
}

/// The refusal of the layered byte open of `file`, which must refuse.
fn refused_open(file: &Path) -> String {
    let report = import_report(file);
    let token = CString::new(report["source_fingerprint"].as_str().unwrap()).unwrap();
    let mut err: *mut c_char = ptr::null_mut();
    let doc = unsafe {
        doctored_core::ffi_psd::dr_doc_open_psd(
            cpath(file).as_ptr(),
            LAYERS,
            token.as_ptr(),
            ptr::null(),
            &mut err,
        )
    };
    if !doc.is_null() {
        let masked = unsafe { &*doc }.layers[0].mask.is_some();
        unsafe { dr_doc_free(doc) };
        panic!("the open must refuse; it opened with a mask: {masked}");
    }
    take_err_string(err)
}

/// The raster record “Duplicate” covering the whole of a `canvas`, under
/// `body` as its `vmsk`. A carried (linked) vector mask is drawn over its
/// layer's pixels (`doc_vector_mask`), so this one is drawn over the
/// canvas, as a baked one always is.
fn canvas_raster(canvas: [u32; 2], body: &[u8]) -> Vec<u8> {
    let [w, h] = canvas;
    let pixels = [9, 9, 9, 255].repeat((w * h) as usize);
    let mut record = fixture::Record::raster([0, 0, h as i32, w as i32], &pixels, false);
    record.blocks = fixture::block(b"vmsk", body);
    fixture::fixture(&[record], canvas, false)
}

/// A vector mask within the drawing caps that the rasterizer refuses
/// refuses the layered open by name, whether it is carried (a mix of
/// operations, over a layer covering the canvas) or drawn into a raster
/// mask (from all pixels): the report said the mask is kept, so the layer
/// must not open unmasked. Carried over a 4 × 4 layer, the same mask is
/// drawn over those pixels alone and opens.
#[test]
fn a_vector_mask_the_rasterizer_refuses_refuses_the_layered_open() {
    let canvas = (8.0, 8000.0);
    let hole = closed_subpath(&[(1.0, 10.0), (6.0, 10.0), (3.0, 90.0)], 2, canvas);
    let carried = vmsk(0, &[zigzag(1), hole.clone()]);
    let dir = TempDir::new().unwrap();
    let small = dir.path().join("zigzag.psd");
    std::fs::write(&small, masked_raster([8, 8000], &carried)).unwrap();
    let doc = byte_open(&small);
    let view = unsafe { &*doc }
        .vector_mask(0)
        .expect("carried over its layer");
    assert_eq!(
        view.shape.ops.as_deref(),
        Some(&[SubpathOp::Unite, SubpathOp::Subtract][..])
    );
    unsafe { dr_doc_free(doc) };
    for (file, bytes) in [
        ("carried.psd", canvas_raster([8, 8000], &carried)),
        // From all pixels the zigzag subtracts: a leading unite would be
        // dropped (all ∪ S is all) and never reach the rasterizer.
        (
            "baked.psd",
            masked_raster([8, 8000], &vmsk(1, &[zigzag(2), hole])),
        ),
    ] {
        let file = dir.path().join(file);
        std::fs::write(&file, bytes).unwrap();
        let losses = common::psd_photoshop::strings(&import_report(&file), "verified_losses");
        assert_eq!(
            losses.iter().any(|l| l.contains("drawn from its path")),
            file.ends_with("baked.psd"),
            "{losses:?}"
        );
        let reason = refused_open(&file);
        assert!(
            reason.contains("PSD vector mask on layer “Duplicate” could not be drawn"),
            "{}: {reason}",
            file.display()
        );
    }
}

/// The same zigzag alone, every word 1 (a vector mask with no operations),
/// carried over a layer covering the canvas: the rasterizer's refusal
/// refuses the open by the layer's name rather than leaving it unmasked.
#[test]
fn a_carried_vector_mask_the_rasterizer_refuses_refuses_the_layered_open() {
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("zigzag_alone.psd");
    std::fs::write(&file, canvas_raster([8, 8000], &vmsk(0, &[zigzag(1)]))).unwrap();
    let reason = refused_open(&file);
    assert!(
        reason.contains("PSD vector mask on layer “Duplicate” could not be drawn"),
        "{reason}"
    );
}

/// The typed twin: the same zigzag on a 16-bit record covering the canvas
/// refuses the typed open (`dr_precision_doc_open_psd`) by the layer's name.
#[test]
fn a_carried_vector_mask_the_rasterizer_refuses_refuses_the_typed_open() {
    let (w, h) = (8u32, 8000u32);
    let pixels = (w * h) as usize;
    let grey = vec![9u16 * 257; pixels];
    let opaque = vec![65535u16; pixels];
    let channels = [(-1i16, &opaque), (0, &grey), (1, &grey), (2, &grey)]
        .into_iter()
        .map(|(id, plane)| (id, psd16::raw_plane(plane)))
        .collect();
    let mut record = psd16::Record::raster("Duplicate", [0, 0, h as i32, w as i32], channels);
    record.blocks = psd16::block(b"vmsk", &vmsk(0, &[zigzag(1)]));
    let bytes = psd16::fixture(
        (w, h),
        &[record],
        doctored_core::icc::IccProfile::srgb().bytes(),
        (72.0, 72.0),
        &vec![[9 * 257, 9 * 257, 9 * 257, 65535]; pixels],
        false,
        false,
    );
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("zigzag16.psd");
    std::fs::write(&file, bytes).unwrap();
    let report = import_report(&file);
    let token = CString::new(report["source_fingerprint"].as_str().unwrap()).unwrap();
    let mut err: *mut c_char = ptr::null_mut();
    let doc = unsafe {
        dr_precision_doc_open_psd(
            cpath(&file).as_ptr(),
            LAYERS,
            token.as_ptr(),
            LIMIT,
            0,
            ptr::null(),
            &mut err,
        )
    };
    if !doc.is_null() {
        let doc = unsafe { Box::from_raw(doc) };
        panic!(
            "the typed open must refuse; it opened with a vector mask: {}",
            doc.vector_mask(0).is_some()
        );
    }
    let reason = take_err_string(err);
    assert!(
        reason.contains("PSD vector mask on layer “Duplicate” could not be drawn"),
        "{reason}"
    );
}
