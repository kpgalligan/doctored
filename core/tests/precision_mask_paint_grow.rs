//! Painting a 16-bit mask past its stored rectangle: every `scalar_edit`
//! operation that writes the canvas, through `dr_precision_doc_edit`.
//!
//! The oracle is the same document whose mask is stored over the whole canvas
//! already: the edit must give both the same canvas-wide plane (`read_plane`,
//! `canvas: true`). The stored rectangle grows to what changed and no
//! further, and never shrinks.
use std::ptr;

use crate::native_scalar::{doc, edit, error, plan, plane, text, LIMIT};
use doctored_core::doc_mask::MaskProperties;
use doctored_core::ffi_jobs::{
    dr_job_control_create, dr_job_control_free, dr_job_control_set_scratch_limit,
};
use doctored_core::ffi_precision::dr_precision_doc_free;
use doctored_core::ffi_precision_edit::dr_precision_doc_edit;
use doctored_core::icc::IccProfile;
use doctored_core::precision_document::{PrecisionDocument, PrecisionDocumentLayer};
use doctored_core::precision_image::PrecisionImage;
use doctored_core::precision_mask::{PrecisionMask, PrecisionPlane};
use serde_json::{json, Value};

const W: u32 = 13;
const H: u32 = 9;
const N: usize = (W * H) as usize;

fn mask(values: Vec<u16>, (w, h): (u32, u32), offset: (i32, i32), outside: u8) -> PrecisionMask {
    let mut properties = MaskProperties::at(offset);
    properties.outside_coverage = outside;
    PrecisionMask::new(
        PrecisionPlane::from_u16(w, h, values, None).unwrap(),
        properties,
        true,
    )
    .unwrap()
}

/// A 13×9 document whose raster layer, or group, carries `mask`; and its index.
fn masked(group: bool, mask: PrecisionMask) -> (PrecisionDocument, usize) {
    let pixels = vec![[13001, 22002, 31003, 65535]; N];
    if !group {
        let d = doc(W, H, pixels)
            .set_layer_mask(0, Some(mask), LIMIT, 0, None)
            .unwrap()
            .unwrap();
        return (d, 0);
    }
    let image = PrecisionImage::from_rgba16(W, H, pixels, IccProfile::srgb(), None).unwrap();
    let child = PrecisionDocumentLayer::raster("Child", image, (0, 0), 1.0, true).unwrap();
    let group = PrecisionDocumentLayer::isolated_normal("Group", vec![child], 1.0, true)
        .unwrap()
        .with_mask(Some(mask));
    let d = PrecisionDocument::from_parts(
        W,
        H,
        IccProfile::srgb(),
        Default::default(),
        Default::default(),
        vec![group],
    )
    .unwrap();
    (d, 1)
}

fn stored(d: &PrecisionDocument, index: usize) -> ((u32, u32), (i32, i32), u8) {
    let m = d.layer(index).unwrap().mask().unwrap();
    let p = m.properties();
    (m.plane().dimensions(), p.offset, p.outside_coverage)
}

fn canvas_plane(d: &PrecisionDocument, index: usize) -> Vec<u16> {
    let m = d.layer(index).unwrap().mask().unwrap();
    let ((w, h), (x, y), outside) = stored(d, index);
    let samples = m.plane().samples().to_vec();
    (0..N as i32)
        .map(|i| {
            let (dx, dy) = (i % W as i32 - x, i / W as i32 - y);
            if dx < 0 || dy < 0 || dx >= w as i32 || dy >= h as i32 {
                u16::from(outside) * 257
            } else {
                samples[(dy * w as i32 + dx) as usize]
            }
        })
        .collect()
}

/// Canvas coverage: `v` over a rect, `v / 3` on its first column.
fn rect((x, y, w, h): (u32, u32, u32, u32), v: u16) -> Vec<u16> {
    (0..N as u32)
        .map(|i| {
            let (cx, cy) = (i % W, i / W);
            match (cx >= x && cx < x + w, cy >= y && cy < y + h) {
                (true, true) if cx == x => v / 3,
                (true, true) => v,
                _ => 0,
            }
        })
        .collect()
}

fn request(index: usize, selection: bool, operation: Value) -> Value {
    json!({"op":"scalar_edit","target":"mask","index":index,"selection":selection,
        "operation":operation})
}

/// The edit under a job that may use its plan's scratch and no more, which
/// is what the host grants.
fn runs_within_its_plan(d: &PrecisionDocument, request: &Value, input: &[u16], what: &str) {
    let granted = plan(d, request.clone())["scratch_bytes"].as_u64().unwrap();
    let request = text(request.clone());
    let mut err = ptr::null_mut();
    unsafe {
        let job = dr_job_control_create();
        assert!(dr_job_control_set_scratch_limit(job, granted));
        let out = dr_precision_doc_edit(
            d,
            request.as_ptr(),
            input.as_ptr(),
            input.len(),
            LIMIT,
            0,
            job,
            &mut err,
        );
        assert!(!out.is_null(), "{what}: {}", error(err));
        dr_precision_doc_free(out);
        dr_job_control_free(job);
    }
}

const SMALL: ((u32, u32), (i32, i32)) = ((4, 3), (2, 1));

/// The document with the small mask and its canvas-stored twin.
fn pair(group: bool, outside: u8) -> (PrecisionDocument, PrecisionDocument, usize) {
    let values: Vec<u16> = (0..12).map(|i| (i * 5003 + 4111) as u16).collect();
    let (small, index) = masked(group, mask(values, SMALL.0, SMALL.1, outside));
    let whole = canvas_plane(&small, index);
    let (twin, _) = masked(group, mask(whole, (W, H), (0, 0), outside));
    (small, twin, index)
}

#[test]
fn every_paint_past_the_rectangle_grows_the_mask_to_what_it_changes() {
    let stroke = rect((8, 5, 3, 2), 65535);
    let select = rect((7, 4, 4, 4), 65535);
    let both: Vec<u16> = stroke.iter().chain(&select).copied().collect();
    for group in [false, true] {
        for outside in [0u8, 255] {
            let value = if outside == 0 { 65535 } else { 0 };
            let burn = outside == 255;
            let grown = ((9, 6), (2, 1), outside);
            let scoped = ((9, 7), (2, 1), outside);
            let canvas = ((W, H), (0, 0), outside);
            let cases: Vec<(&str, Value, bool, Vec<u16>, _)> = vec![
                (
                    "paint",
                    json!({"kind":"paint","value":value}),
                    false,
                    stroke.clone(),
                    grown,
                ),
                (
                    "paint in a selection",
                    json!({"kind":"paint","value":value,"opacity":0.5}),
                    true,
                    both.clone(),
                    grown,
                ),
                (
                    "fill in a selection",
                    json!({"kind":"fill","value":value}),
                    true,
                    select.clone(),
                    scoped,
                ),
                (
                    "fill",
                    json!({"kind":"fill","value":value}),
                    false,
                    vec![],
                    canvas,
                ),
                (
                    "gradient",
                    json!({"kind":"gradient","from":[0.,0.],"to":[13.,0.],"radial":false,
                        "start":20000,"end":40000}),
                    false,
                    vec![],
                    canvas,
                ),
                (
                    "gradient in a selection",
                    json!({"kind":"gradient","from":[0.,0.],"to":[13.,0.],"radial":false,
                        "start":20000,"end":40000}),
                    true,
                    select.clone(),
                    scoped,
                ),
                (
                    "bucket",
                    json!({"kind":"bucket_fill","x":10,"y":7,"tolerance":0,"value":value}),
                    false,
                    vec![],
                    canvas,
                ),
                (
                    "bucket in a selection",
                    json!({"kind":"bucket_fill","x":9,"y":6,"tolerance":0,"value":value}),
                    true,
                    select.clone(),
                    scoped,
                ),
                (
                    "replace",
                    json!({"kind":"replace_canvas"}),
                    false,
                    vec![30000; N],
                    canvas,
                ),
            ];
            let (small, twin, index) = pair(group, outside);
            for (name, operation, selection, input, want) in cases {
                let what = format!("{name}, group {group}, outside {outside}");
                let request = request(index, selection, operation);
                // The plan names the stored plane and forecasts the growth.
                assert_eq!(plan(&small, request.clone())["width"], 4, "{what}");
                let out = edit(&small, request.clone(), &input).expect(&what);
                let oracle = edit(&twin, request.clone(), &input).expect(&what);
                assert_eq!(
                    canvas_plane(&out, index),
                    canvas_plane(&oracle, index),
                    "{what}"
                );
                assert_ne!(
                    canvas_plane(&out, index),
                    canvas_plane(&small, index),
                    "{what}"
                );
                assert_eq!(stored(&out, index), want, "{what}");
                runs_within_its_plan(&small, &request, &input, &what);
            }
            // Dodge and Burn move middle grays only: 0 and 65535 stay, so a
            // mask of one constant outside never grows under them.
            let dodge = json!({"kind":"dodge_burn","exposure":1.0,"range":1,"burn":burn});
            let across = rect((3, 1, 8, 6), 65535);
            let request = request(index, false, dodge);
            let out = edit(&small, request.clone(), &across).expect("a dodged mask");
            let oracle = edit(&twin, request, &across).expect("a dodged plane");
            assert_eq!(canvas_plane(&out, index), canvas_plane(&oracle, index));
            assert_eq!(stored(&out, index), (SMALL.0, SMALL.1, outside));
        }
    }
}

#[test]
fn a_paint_that_repeats_the_outside_coverage_grows_nothing() {
    for (outside, value) in [(0u8, 0u16), (255, 65535)] {
        let (small, _, index) = pair(false, outside);
        let paint = request(index, false, json!({"kind":"paint","value":value}));
        assert!(edit(&small, paint.clone(), &rect((8, 5, 3, 2), 65535)).is_none());
        assert!(edit(&small, paint.clone(), &[0; N]).is_none());
        let out = edit(&small, paint, &rect((4, 2, 6, 4), 65535)).expect("a painted mask");
        assert_eq!(stored(&out, index), (SMALL.0, SMALL.1, outside));
        assert_eq!(plane(&out, "mask", true), canvas_plane(&out, index));
    }
}
