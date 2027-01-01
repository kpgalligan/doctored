//! `dr_*_warp_check`: where a set's nodes land, and which displacement breaks
//! the contraction bound with the values it may take instead.
//!
//! The oracle is the bound's closed form for one moved node of a 3 × 3
//! lattice over a w × h plane: every cell that touches it has a row sum of
//! |v| (2/w + 2/h), so v may be within ± 0.5 / (2/w + 2/h). The ends are also
//! checked against the plan, which refuses the bound on its own.

use std::ffi::{c_char, CStr, CString};
use std::ptr;

use doctored_core::doc::{DrDocument, GrayRaster};
use doctored_core::doc_mask::MaskProperties;
use doctored_core::ffi::dr_string_free;
use doctored_core::ffi_warp::{
    dr_doc_warp_check, dr_doc_warp_edit_plan, dr_precision_doc_warp_check,
    dr_precision_doc_warp_edit_plan,
};
use doctored_core::precision_document::PrecisionDocument;
use serde_json::{json, Value};

use crate::common::take_err_string;
use crate::warp_fixture::{byte_document, edit, typed_document, H, LIMIT, OFFSET, W};

/// A 3 × 3 set moving only `moved`: (node, [dx, dy]).
fn set(target: &str, moved: &[(usize, [f64; 2])]) -> Value {
    let mut displacements = [[0.0, 0.0]; 9];
    for &(node, by) in moved {
        displacements[node] = by;
    }
    json!({"op":"set","layer":0,"target":target,"columns":3,"rows":3,
        "displacements":displacements,"filter":"bicubic"})
}

fn closed_form(w: u32, h: u32) -> f64 {
    0.5 / (2.0 / f64::from(w) + 2.0 / f64::from(h))
}

/// A returned report, or the refusal.
fn report(text: *mut c_char, err: *mut c_char) -> Result<Value, String> {
    if text.is_null() {
        return Err(take_err_string(err));
    }
    let value = serde_json::from_str(unsafe { CStr::from_ptr(text) }.to_str().unwrap()).unwrap();
    unsafe { dr_string_free(text) };
    Ok(value)
}

/// Either document, so one case runs at both depths.
enum Doc<'a> {
    Byte(&'a DrDocument),
    Typed(&'a PrecisionDocument),
}

impl Doc<'_> {
    fn check(&self, request: &Value, preferred: i64) -> Result<Value, String> {
        let text = CString::new(request.to_string()).unwrap();
        let mut err = ptr::null_mut();
        let out = unsafe {
            match self {
                Self::Byte(doc) => dr_doc_warp_check(*doc, text.as_ptr(), preferred, &mut err),
                Self::Typed(doc) => {
                    dr_precision_doc_warp_check(*doc, text.as_ptr(), preferred, &mut err)
                }
            }
        };
        report(out, err)
    }

    fn plan(&self, request: &Value) -> Result<Value, String> {
        let text = CString::new(request.to_string()).unwrap();
        let mut err = ptr::null_mut();
        let out = unsafe {
            match self {
                Self::Byte(doc) => dr_doc_warp_edit_plan(*doc, text.as_ptr(), &mut err),
                Self::Typed(doc) => dr_precision_doc_warp_edit_plan(*doc, text.as_ptr(), &mut err),
            }
        };
        report(out, err)
    }

    fn fault(&self, request: &Value, preferred: i64) -> Value {
        self.check(request, preferred).unwrap()["fault"].clone()
    }
}

fn at_both_depths(case: impl Fn(Doc<'_>, &str)) {
    case(Doc::Byte(&byte_document()), "byte");
    case(Doc::Typed(&typed_document()), "16-bit");
}

fn assert_range(fault: &Value, bound: f64, name: &str) {
    let end = |i: usize| fault["range"][i].as_f64().unwrap();
    assert!((end(0) + bound).abs() < 1e-9, "{name}: {fault}");
    assert!((end(1) - bound).abs() < 1e-9, "{name}: {fault}");
}

#[test]
fn a_lone_node_past_the_bound_is_named_with_its_closed_form_range() {
    at_both_depths(|doc, name| {
        let out = doc.check(&set("pixels", &[(4, [0.0, 5.0])]), 4).unwrap();
        assert_eq!(out["schema_version"], 1, "{name}");
        assert_eq!(out["source_rect"], json!([OFFSET.0, OFFSET.1, W, H]));
        let fault = &out["fault"];
        assert_eq!(fault["cell"], json!([0, 0]), "{name}: {fault}");
        assert_eq!(fault["component"], "dy", "{name}");
        assert_eq!(fault["node"], 4, "{name}");
        assert_range(fault, closed_form(W, H), name);
        // The plan takes each end and refuses just past it.
        for i in 0..2 {
            let end = fault["range"][i].as_f64().unwrap();
            let at = |v: f64| set("pixels", &[(4, [0.0, v])]);
            assert!(doc.plan(&at(end)).is_ok(), "{name}: {end}");
            assert_eq!(doc.fault(&at(end), 4), Value::Null, "{name}: {end}");
            let past = end + 1e-6 * end.signum();
            let refusal = doc.plan(&at(past)).unwrap_err();
            assert!(refusal.contains("contraction"), "{name}: {refusal}");
            assert_eq!(doc.fault(&at(past), 4)["node"], 4, "{name}: {past}");
        }
    });
}

#[test]
fn the_nodes_are_the_displaced_lattice_in_canvas_pixels() {
    at_both_depths(|doc, name| {
        let request = set("pixels", &[(0, [0.25, -0.5]), (4, [1.0, 0.75])]);
        let out = doc.check(&request, -1).unwrap();
        assert_eq!(out["fault"], Value::Null, "{name}");
        let mut expected = Vec::new();
        for y in [2.0, 8.5, 15.0] {
            for x in [-3.0, 5.5, 14.0] {
                expected.push([x, y]);
            }
        }
        expected[0] = [-2.75, 1.5];
        expected[4] = [6.5, 9.25];
        assert_eq!(out["nodes"], json!(expected), "{name}");
    });
}

#[test]
fn the_preferred_node_is_named_when_it_is_at_fault() {
    at_both_depths(|doc, name| {
        let request = set("pixels", &[(0, [3.0, 0.0]), (8, [3.0, 0.0])]);
        let last = doc.fault(&request, 8);
        assert_eq!(last["cell"], json!([1, 1]), "{name}: {last}");
        assert_eq!(last["node"], 8, "{name}");
        assert_eq!(last["component"], "dx", "{name}");
        // None preferred, by either spelling, and a node not at fault.
        for preferred in [-1, 9, i64::MAX, 2] {
            let first = doc.fault(&request, preferred);
            assert_eq!(first["cell"], json!([0, 0]), "{name}: {preferred}");
            assert_eq!(first["node"], 0, "{name}: {preferred}");
            assert_range(&first, closed_form(W, H), name);
        }
    });
}

#[test]
fn a_node_that_did_not_move_is_never_named() {
    at_both_depths(|doc, name| {
        // Node 1, above node 4, has values that would keep both of its cells,
        // and stands before node 4 in its cell's corners.
        let repaired = set("pixels", &[(1, [0.0, 2.5]), (4, [0.0, 2.5])]);
        assert_eq!(doc.fault(&repaired, -1)["cell"], json!([0, 1]), "{name}");
        let request = set("pixels", &[(4, [0.0, 2.5])]);
        for preferred in [-1, 0, 1] {
            let fault = doc.fault(&request, preferred);
            assert_eq!(fault["cell"], json!([0, 0]), "{name}: {preferred}");
            assert_eq!(fault["node"], 4, "{name}: {preferred}");
            assert_range(&fault, closed_form(W, H), name);
        }
    });
}

#[test]
fn a_cell_no_one_node_can_repair_names_none() {
    at_both_depths(|doc, name| {
        let request = set("pixels", &[(4, [0.0, 5.0]), (8, [0.0, 5.0])]);
        for preferred in [-1, 4, 8] {
            let fault = doc.fault(&request, preferred);
            assert_eq!(
                fault,
                json!({"cell":[0,0],"component":"dy","node":null,"range":null}),
                "{name}: {preferred}"
            );
        }
    });
}

#[test]
fn a_linked_mask_bounds_the_range_and_a_re_edit_reads_the_originals() {
    let (mw, mh) = (11, 9);
    let mut doc = byte_document();
    let raw: Vec<u8> = (0..mw * mh).map(|i| ((i * 43 + 7) % 256) as u8).collect();
    doc.layers[0].mask = Some(GrayRaster::new(
        doctored_core::pixels::GrayImage::from_raw(mw, mh, raw).unwrap(),
    ));
    doc.layers[0].mask_properties = MaskProperties::at((1, -4));
    doc.layers[0].mask_properties.linked = true;
    // Within the pixels' own bound, past the smaller mask's.
    let request = set("pixels", &[(4, [0.0, 1.5])]);
    let fault = Doc::Byte(&doc).fault(&request, -1);
    assert_eq!(fault["node"], 4);
    assert_range(&fault, closed_form(mw, mh), "linked mask");
    assert!(Doc::Byte(&doc).plan(&request).is_err());
    // The mask alone has the mask's rectangle.
    let mask = Doc::Byte(&doc)
        .check(&set("mask", &[(4, [0.0, 1.5])]), -1)
        .unwrap();
    assert_eq!(mask["source_rect"], json!([1, -4, mw, mh]));
    assert_range(&mask["fault"], closed_form(mw, mh), "mask target");
    // An unlinked one does not ride, so it bounds nothing.
    doc.layers[0].mask_properties.linked = false;
    assert_eq!(Doc::Byte(&doc).fault(&request, -1), Value::Null);
    // A corner moved out makes the warped layer larger than its originals; a
    // check still reads those.
    let request = edit(set("pixels", &[(0, [-1.5, 0.0])]));
    let warped = doc.warp_edit(&request, LIMIT, 0, None);
    let warped = warped.unwrap().unwrap();
    assert_ne!(warped.layers[0].pixels.dimensions(), (W, H));
    let again = Doc::Byte(&warped)
        .check(&set("pixels", &[(4, [0.0, 5.0])]), -1)
        .unwrap();
    assert_eq!(again["source_rect"], json!([OFFSET.0, OFFSET.1, W, H]));
    assert_range(&again["fault"], closed_form(W, H), "re-edit");
}

#[test]
fn what_cannot_be_checked_refuses() {
    at_both_depths(|doc, name| {
        for op in ["clear", "bake"] {
            assert_eq!(
                doc.check(&json!({"op":op,"layer":0}), -1).unwrap_err(),
                "warp check needs a set request",
                "{name}"
            );
        }
        assert_eq!(
            doc.check(&set("mask", &[]), -1).unwrap_err(),
            "warp target has no mask",
            "{name}"
        );
        let mut far = set("pixels", &[]);
        far["layer"] = json!(7);
        assert_eq!(
            doc.check(&far, -1).unwrap_err(),
            "invalid warp layer index",
            "{name}"
        );
    });
    let (byte, typed) = (byte_document(), typed_document());
    let mut err = ptr::null_mut();
    unsafe {
        assert!(dr_doc_warp_check(&byte, ptr::null(), -1, &mut err).is_null());
        assert!(!take_err_string(err).is_empty());
        err = ptr::null_mut();
        assert!(dr_precision_doc_warp_check(&typed, ptr::null(), -1, &mut err).is_null());
        assert!(!take_err_string(err).is_empty());
    }
}
