//! What a document counts for an adjustment and for a style's planes, at the figures of the core before Blood: a value laid out for Blood is counted
//! at the size it had (`resources::Counted`), since admissions, plans and the cache's bound read these.

use serde_json::{json, Value};

use doctored_core::adjust_precision::PrecisionAdjustment;
use doctored_core::doc::DrDocument;
use doctored_core::ffi_resources::dr_mixed_resources_report_with_raw_masks;
use doctored_core::icc::IccProfile;
use doctored_core::style::LayerStyle;

#[test]
fn an_adjustment_counts_the_bytes_it_counted() {
    // Past the description and the operation's name, the room of their lists included.
    let counted = [
        ("levels", json!({"black":0.1,"white":0.9,"gamma":1.2}), 286),
        (
            "levels",
            json!({"black":0.1,"white":0.9,"gamma":1.2,"r":{"black":0.05}}),
            267,
        ),
        (
            "hue_saturation",
            json!({"hue":20,"saturation":0.1,"lightness":0}),
            1_622_526,
        ),
        ("hue_saturation", json!({"colorize":true}), 354),
        ("black_and_white", json!({"reds":0.4,"yellows":0.6}), 92),
        ("black_and_white", json!({"tint":true}), 105),
        ("color_balance", json!({"midtones":{"cyan_red":0.1}}), 303),
        ("curves", json!({"rgb":[[0,0],[0.4,0.5],[1,1]]}), 1476),
        ("shadows_highlights", json!({"shadows":{"amount":0.3}}), 133),
        ("vibrance", json!({"vibrance":0.2}), 3_253_985),
        ("exposure", json!({"exposure":0.5}), 41),
        ("channel_mixer", json!({}), 50),
    ];
    for (op, params, bytes) in counted {
        let meta = json!({"type":"adjust","evaluation":"precision_v1","op":op,"params":params})
            .to_string();
        let made = PrecisionAdjustment::parse(&meta, &IccProfile::srgb()).unwrap();
        let held = made.retained_bytes() - (meta.len() + op.len()) as u64;
        assert_eq!(held, bytes, "{meta}");
    }
}

#[test]
fn a_rendered_style_counts_the_bytes_it_counted() {
    for (effect, bytes) in [
        ("drop_shadow", 816),
        ("bevel_emboss", 816),
        ("gradient_overlay", 896),
        ("pattern_overlay", 816),
        ("stroke", 816),
    ] {
        let style = json!({"effects":[{"type":effect}]}).to_string();
        let square = |x, y| (6..14).contains(&x) && y > 5;
        let mut doc = DrDocument::from_pixels(image::RgbaImage::from_fn(20, 20, |x, y| {
            image::Rgba([9, 9, 9, if square(x, y) { 255 } else { 0 }])
        }));
        doc.layers[0].style = Some(LayerStyle::from_json(&style).unwrap().into());
        doc.flattened().unwrap();
        let none = std::ptr::null();
        let documents = [&doc as *const DrDocument];
        // SAFETY: one live document, every other list empty; the text is freed below.
        let report: Value = unsafe {
            let text = dr_mixed_resources_report_with_raw_masks(
                documents.as_ptr(),
                1,
                none,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                0,
                1 << 40,
                std::ptr::null_mut(),
            );
            let made = serde_json::from_slice(std::ffi::CStr::from_ptr(text).to_bytes()).unwrap();
            doctored_core::ffi::dr_string_free(text);
            made
        };
        let structure = &report["categories"]["style_cache_structure"]["unique_bytes"];
        assert_eq!(structure, bytes, "{effect}");
    }
}
