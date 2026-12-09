//! The ruler origin nobody set: an origin at exactly (0, 0), the fresh value
//! and what the ruler corner's double-click commits, stays at the canvas's
//! top-left through every canvas-geometry op, at 8 bits and on a typed
//! document, while an origin the person placed still moves with the content.
//! Every op runs through the public C FFI.
//!
//! The oracles are written out by hand: the default answer is (0, 0) by the
//! rule itself, and each placed answer is the geometry the op performs on a
//! point (a mirror across the vertical axis, a clockwise quarter turn, a
//! shift by where the old canvas's top-left corner lands). Both fixtures are
//! asymmetric, so every op answers a new document rather than the core's
//! "unchanged".

use std::ffi::CString;
use std::ptr;

use doctored_core::doc::DrDocument;
use doctored_core::ffi_doc::*;
use doctored_core::ffi_guide::{
    dr_doc_ruler_origin, dr_doc_set_ruler_origin, dr_precision_doc_ruler_origin,
    dr_precision_doc_set_ruler_origin,
};
use doctored_core::ffi_precision::dr_precision_doc_free;
use doctored_core::ffi_precision_edit::dr_precision_doc_edit;
use doctored_core::icc::IccProfile;
use doctored_core::metadata::{Metadata, Resolution};
use doctored_core::precision_document::PrecisionDocument;
use doctored_core::precision_image::{PrecisionImage, REFERENCE_WORKING_BYTES};
use serde_json::{json, Value};
use tempfile::TempDir;

use crate::common;
use common::{byte_geometry_edit, doc_from, opaque_pattern, take_err_string};

const W: u32 = 100;
const H: u32 = 60;
/// The point every placed-origin case starts from, off both axes' centre so
/// a map that swapped or dropped an axis would show.
const PLACED: (f64, f64) = (30.0, 20.0);

// ---------------------------------------------------------------- helpers --

fn byte_fixture(dir: &TempDir) -> *mut DrDocument {
    doc_from(dir, "origin.png", &opaque_pattern(W, H))
}

fn byte_origin(doc: *const DrDocument) -> (f64, f64) {
    let mut out = [f64::NAN; 2];
    assert!(
        unsafe { dr_doc_ruler_origin(doc, out.as_mut_ptr()) },
        "a live document always has an origin"
    );
    (out[0], out[1])
}

/// One byte op: a document in, the op's answer out.
type ByteOp = Box<dyn Fn(*const DrDocument) -> *mut DrDocument>;

fn byte_op(f: impl Fn(*const DrDocument) -> *mut DrDocument + 'static) -> ByteOp {
    Box::new(f)
}

/// A `dr_doc_geometry_edit` request as a [`ByteOp`], asserting the core
/// raised no error.
fn geometry_op(request: Value) -> ByteOp {
    byte_op(move |doc| {
        let (out, message) = byte_geometry_edit(doc, &request);
        assert!(message.is_none(), "{request}: {message:?}");
        out
    })
}

/// The byte ops this file checks, each a name and the call that runs it on
/// the 100 x 60 fixture. Each answers a NEW document (asserted by the caller).
fn byte_ops() -> Vec<(&'static str, ByteOp)> {
    vec![
        ("rotate90", byte_op(|d| unsafe { dr_doc_rotate90(d) })),
        ("rotate180", byte_op(|d| unsafe { dr_doc_rotate180(d) })),
        ("rotate270", byte_op(|d| unsafe { dr_doc_rotate270(d) })),
        (
            "flip_horizontal",
            byte_op(|d| unsafe { dr_doc_flip_horizontal(d) }),
        ),
        (
            "flip_vertical",
            byte_op(|d| unsafe { dr_doc_flip_vertical(d) }),
        ),
        (
            "canvas size 140 x 90 at (20, 15)",
            byte_op(|d| unsafe { dr_doc_canvas_resize(d, 140, 90, 20, 15) }),
        ),
        (
            "canvas size 140 x 90 at (40, 30)",
            byte_op(|d| unsafe { dr_doc_canvas_resize(d, 140, 90, 40, 30) }),
        ),
        (
            "rotate_canvas 30",
            geometry_op(json!({"op": "rotate_canvas", "degrees": 30, "filter": "bilinear"})),
        ),
        (
            "rotate_canvas 90",
            geometry_op(json!({"op": "rotate_canvas", "degrees": 90, "filter": "bilinear"})),
        ),
    ]
}

/// A typed document handle this file owns, freed on drop.
struct Typed(*mut PrecisionDocument);

impl Drop for Typed {
    fn drop(&mut self) {
        unsafe { dr_precision_doc_free(self.0) };
    }
}

/// A 100 x 60 16-bit document whose samples vary with x and y, so no flip or
/// turn leaves it unchanged.
fn typed_fixture() -> PrecisionDocument {
    let pixels = (0..H)
        .flat_map(|y| {
            (0..W).map(move |x| {
                [
                    (x * 600) as u16,
                    (y * 1000) as u16,
                    ((x * 7 + y * 13) * 40) as u16,
                    65535,
                ]
            })
        })
        .collect();
    let image = PrecisionImage::from_rgba16(W, H, pixels, IccProfile::srgb(), None).unwrap();
    PrecisionDocument::from_image(image, Metadata::default(), Resolution::default()).unwrap()
}

fn typed_origin(doc: *const PrecisionDocument) -> (f64, f64) {
    let mut out = [f64::NAN; 2];
    assert!(
        unsafe { dr_precision_doc_ruler_origin(doc, out.as_mut_ptr()) },
        "a live document always has an origin"
    );
    (out[0], out[1])
}

/// One typed geometry request through `dr_precision_doc_edit` (NULL samples,
/// length 0, the reference limit, NULL control), asserting it answered a
/// new document.
fn typed_edit(doc: *const PrecisionDocument, request: &Value) -> Typed {
    let text = CString::new(request.to_string()).unwrap();
    let mut err = ptr::null_mut();
    let out = unsafe {
        dr_precision_doc_edit(
            doc,
            text.as_ptr(),
            ptr::null(),
            0,
            REFERENCE_WORKING_BYTES,
            0,
            ptr::null(),
            &mut err,
        )
    };
    assert!(err.is_null(), "{request}: {}", take_err_string(err));
    assert!(!out.is_null(), "{request} reported no change");
    Typed(out)
}

fn typed_requests() -> Vec<Value> {
    vec![
        json!({"op": "rotate90"}),
        json!({"op": "rotate180"}),
        json!({"op": "rotate270"}),
        json!({"op": "flip_horizontal"}),
        json!({"op": "flip_vertical"}),
        json!({"op": "canvas_size", "width": 140, "height": 90, "x": 20, "y": 15}),
        json!({"op": "canvas_size", "width": 140, "height": 90, "x": 40, "y": 30}),
        json!({"op": "rotate_canvas", "degrees": 30, "filter": "bilinear"}),
        json!({"op": "rotate_canvas", "degrees": 90, "filter": "bilinear"}),
    ]
}

// ------------------------------------------------------------------ tests --

#[test]
fn a_default_origin_stays_at_the_top_left_through_every_byte_geometry_op() {
    let dir = TempDir::new().unwrap();
    let doc = byte_fixture(&dir);
    assert_eq!(byte_origin(doc), (0.0, 0.0), "a fresh document's origin");
    for (name, op) in byte_ops() {
        let out = op(doc);
        assert!(!out.is_null(), "{name} answered a new document");
        assert_eq!(
            byte_origin(out),
            (0.0, 0.0),
            "{name}: an origin nobody set stays at the top-left"
        );
        unsafe { dr_doc_free(out) };
    }
    unsafe { dr_doc_free(doc) };
}

#[test]
fn a_default_origin_stays_at_the_top_left_through_every_typed_geometry_op() {
    let doc = typed_fixture();
    assert_eq!(typed_origin(&doc), (0.0, 0.0), "a fresh document's origin");
    for request in typed_requests() {
        let out = typed_edit(&doc, &request);
        assert_eq!(
            typed_origin(out.0),
            (0.0, 0.0),
            "{request}: an origin nobody set stays at the top-left"
        );
    }
}

#[test]
fn a_placed_origin_still_moves_with_the_content() {
    // Hand-written oracles for a point (30, 20) on the 100 x 60 canvas:
    // a horizontal flip mirrors x to W - x; a clockwise quarter turn maps
    // (x, y) to (H - y, x); Canvas Size shifts by where the old corner lands.
    let expected = [
        ("flip_horizontal", (70.0, 20.0)),
        ("rotate90", (40.0, 30.0)),
        ("canvas size 140 x 90 at (20, 15)", (50.0, 35.0)),
    ];

    let dir = TempDir::new().unwrap();
    let plain = byte_fixture(&dir);
    let placed = unsafe { dr_doc_set_ruler_origin(plain, PLACED.0, PLACED.1) };
    assert!(!placed.is_null(), "the origin moves");
    unsafe { dr_doc_free(plain) };
    let ops = byte_ops();
    for (name, origin) in expected {
        let (_, op) = ops.iter().find(|(n, _)| *n == name).unwrap();
        let out = op(placed);
        assert!(!out.is_null(), "{name} answered a new document");
        assert_eq!(byte_origin(out), origin, "8-bit {name}");
        unsafe { dr_doc_free(out) };
    }
    unsafe { dr_doc_free(placed) };

    let plain = typed_fixture();
    let placed = Typed(unsafe { dr_precision_doc_set_ruler_origin(&plain, PLACED.0, PLACED.1) });
    assert!(!placed.0.is_null(), "the origin moves");
    let requests = [
        json!({"op": "flip_horizontal"}),
        json!({"op": "rotate90"}),
        json!({"op": "canvas_size", "width": 140, "height": 90, "x": 20, "y": 15}),
    ];
    for ((name, origin), request) in expected.into_iter().zip(requests) {
        let out = typed_edit(placed.0, &request);
        assert_eq!(typed_origin(out.0), origin, "typed {name}");
    }
}
