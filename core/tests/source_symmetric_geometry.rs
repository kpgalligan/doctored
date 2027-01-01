//! A flip or quarter turn of a document whose only content is a placed layer
//! with a symmetric render leaves every stored pixel where it was, but the
//! layer's source binding still turns: the next re-render reads the master
//! through the new map. Both depths answer a document whose binding transform
//! is the old one composed with the op's own canvas map, written out by hand
//! here as the oracle.

use doctored_core::doc::DrDocument;
use doctored_core::ffi::dr_string_free;
use doctored_core::ffi_geometry::dr_doc_geometry_edit;
use doctored_core::ffi_precision_edit::dr_precision_doc_edit;
use doctored_core::ffi_retained_source::{
    dr_doc_mixed_source_edit, dr_doc_source_info, dr_precision_doc_mixed_source_edit,
    dr_precision_doc_source_info,
};
use doctored_core::icc::IccProfile;
use doctored_core::metadata::{Metadata, Resolution};
use doctored_core::pixels::{Rgba, RgbaImage};
use doctored_core::precision_document::PrecisionDocument;
use doctored_core::precision_image::{PrecisionImage, REFERENCE_WORKING_BYTES};
use serde_json::{json, Value};
use std::ffi::{c_char, CStr, CString};
use std::ptr;

const W: u32 = 32;
const LIMIT: u64 = REFERENCE_WORKING_BYTES;

fn uniform8(rgba: [u8; 4]) -> DrDocument {
    DrDocument::from_pixels(RgbaImage::from_pixel(W, W, Rgba(rgba)))
}

fn uniform16(rgba: [u16; 4]) -> PrecisionDocument {
    PrecisionDocument::from_image(
        PrecisionImage::from_rgba16(W, W, vec![rgba; (W * W) as usize], IccProfile::srgb(), None)
            .unwrap(),
        Metadata::default(),
        Resolution::default(),
    )
    .unwrap()
}

fn place() -> CString {
    CString::new(
        json!({"op":"place","source_id":"family-a","revision_id":"version-a","name":"Placed",
            "x":0,"y":0,"link":Value::Null,"depth_conversion":"reject"})
        .to_string(),
    )
    .unwrap()
}

unsafe fn text(pointer: *mut c_char) -> String {
    if pointer.is_null() {
        return String::new();
    }
    let result = unsafe { CStr::from_ptr(pointer) }
        .to_str()
        .unwrap()
        .to_owned();
    unsafe { dr_string_free(pointer) };
    result
}

/// The canvas map of each op on a W x W canvas, `[a, b, c, d, e, f]` with
/// x' = a x + c y + e and y' = b x + d y + f.
const OPS: [(&str, [f64; 6]); 5] = [
    ("rotate90", [0., 1., -1., 0., W as f64, 0.]),
    ("rotate180", [-1., 0., 0., -1., W as f64, W as f64]),
    ("rotate270", [0., -1., 1., 0., 0., W as f64]),
    ("flip_horizontal", [-1., 0., 0., 1., W as f64, 0.]),
    ("flip_vertical", [1., 0., 0., -1., 0., W as f64]),
];

/// `outer` after `inner`: the point `inner` maps, mapped again by `outer`.
fn composed(outer: [f64; 6], inner: [f64; 6]) -> [f64; 6] {
    let [ma, mb, mc, md, me, mf] = outer;
    let [ta, tb, tc, td, te, tf] = inner;
    [
        ma * ta + mc * tb,
        mb * ta + md * tb,
        ma * tc + mc * td,
        mb * tc + md * td,
        ma * te + mc * tf + me,
        mb * te + md * tf + mf,
    ]
}

fn matrix(info: &Value) -> [f64; 6] {
    let values: Vec<f64> = info["transform"]
        .as_array()
        .expect("an affine binding")
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    values.try_into().unwrap()
}

fn assert_turned(op: &str, depth: u32, before: [f64; 6], after: [f64; 6], map: [f64; 6]) {
    let expected = composed(map, before);
    for (actual, wanted) in after.iter().zip(expected) {
        assert!(
            (actual - wanted).abs() <= 1e-9,
            "{op} at {depth} bits: binding {after:?}, expected {expected:?}"
        );
    }
}

fn info8(doc: &DrDocument) -> Value {
    let mut error = ptr::null_mut();
    let out = unsafe { dr_doc_source_info(doc, 1, &mut error) };
    assert!(error.is_null(), "{}", unsafe { text(error) });
    serde_json::from_str(&unsafe { text(out) }).unwrap()
}

fn info16(doc: &PrecisionDocument) -> Value {
    let mut error = ptr::null_mut();
    let out = unsafe { dr_precision_doc_source_info(doc, 1, &mut error) };
    assert!(error.is_null(), "{}", unsafe { text(error) });
    serde_json::from_str(&unsafe { text(out) }).unwrap()
}

#[test]
fn a_symmetric_placed_layer_turns_its_binding_at_8_and_16_bits() {
    let request = place();
    let source8 = uniform8([200, 40, 90, 255]);
    let mut error = ptr::null_mut();
    let placed8 = unsafe {
        dr_doc_mixed_source_edit(
            &uniform8([10, 20, 30, 255]),
            &source8,
            ptr::null(),
            request.as_ptr(),
            LIMIT,
            0,
            ptr::null(),
            &mut error,
        )
    };
    assert!(error.is_null(), "{}", unsafe { text(error) });
    assert!(!placed8.is_null());
    let placed8 = *unsafe { Box::from_raw(placed8) };
    let before8 = matrix(&info8(&placed8));

    let source16 = uniform16([51400, 10280, 23130, 65535]);
    let placed16 = unsafe {
        dr_precision_doc_mixed_source_edit(
            &uniform16([2570, 5140, 7710, 65535]),
            ptr::null(),
            &source16,
            request.as_ptr(),
            LIMIT,
            0,
            ptr::null(),
            &mut error,
        )
    };
    assert!(error.is_null(), "{}", unsafe { text(error) });
    assert!(!placed16.is_null());
    let placed16 = *unsafe { Box::from_raw(placed16) };
    let before16 = matrix(&info16(&placed16));

    for (op, map) in OPS {
        let edit = CString::new(json!({ "op": op }).to_string()).unwrap();
        let out = unsafe {
            dr_doc_geometry_edit(&placed8, edit.as_ptr(), LIMIT, 0, ptr::null(), &mut error)
        };
        assert!(error.is_null(), "{op} at 8 bits: {}", unsafe {
            text(error)
        });
        assert!(!out.is_null(), "{op} at 8 bits answered unchanged");
        let out = *unsafe { Box::from_raw(out) };
        for (index, layer) in placed8.layers.iter().enumerate() {
            assert_eq!(
                *out.layers[index].pixels.contiguous_image(),
                *layer.pixels.contiguous_image(),
                "{op} at 8 bits moved layer {index}'s pixels"
            );
        }
        assert_turned(op, 8, before8, matrix(&info8(&out)), map);

        let out = unsafe {
            dr_precision_doc_edit(
                &placed16,
                edit.as_ptr(),
                ptr::null(),
                0,
                LIMIT,
                0,
                ptr::null(),
                &mut error,
            )
        };
        assert!(error.is_null(), "{op} at 16 bits: {}", unsafe {
            text(error)
        });
        assert!(!out.is_null(), "{op} at 16 bits answered unchanged");
        let out = *unsafe { Box::from_raw(out) };
        for index in 0..2 {
            assert_eq!(
                out.layer_source(index).unwrap().to_rgba16().ok(),
                placed16.layer_source(index).unwrap().to_rgba16().ok(),
                "{op} at 16 bits moved layer {index}'s pixels"
            );
        }
        assert_turned(op, 16, before16, matrix(&info16(&out)), map);
    }
}
