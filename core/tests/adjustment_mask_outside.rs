//! An 8-bit adjustment layer whose mask has outside coverage 255 covers what
//! lies beyond the layer's own rectangle: a canvas that grew after the layer
//! was made, and a merge's pixels past the canvas. The oracle is the same
//! document with the coverage written out: a canvas-sized adjustment layer
//! whose canvas-sized mask holds `layer_effective_mask_image`, which reads the
//! outside coverage, the feather and the density for itself. A mask with
//! outside coverage 0 covers what its own stored plane holds past the layer's
//! rectangle, and one that holds nothing there still ends at the rectangle.
use std::ptr;

use crate::common;
use crate::common::image_crate::ImageCrate;
use common::{adjust_meta, img_pixels, plasma, styled, take_err_string};
use doctored_core::doc::{BlendMode, DrDocument, GrayRaster, LayerRaster};
use doctored_core::doc_mask::MaskProperties;
use doctored_core::ffi::dr_image_free;
use doctored_core::ffi_regional::dr_doc_render_region;
use doctored_core::pixels::{GrayImage, Luma, Rgba, RgbaImage};

/// The canvas, and the smaller canvas the adjustment layer was made at.
const W: u32 = 29;
const H: u32 = 19;
const OLD: (u32, u32) = (17, 11);

fn levels() -> String {
    adjust_meta("levels", r#"{"gamma":3}"#)
}

/// A plasma `w` x `h` at `offset` under an adjustment layer whose pixels and
/// mask are `rect` in size at `at`.
fn document(
    meta: &str,
    (w, h): (u32, u32),
    offset: (i32, i32),
    (rect, at): ((u32, u32), (i32, i32)),
    mask: Option<(GrayImage, u8)>,
) -> DrDocument {
    let mut doc = DrDocument::from_pixels(RgbaImage::from_pixel(W, H, Rgba([0; 4])));
    doc.layers[0].pixels = LayerRaster::new(RgbaImage::from_fn(w, h, |x, y| {
        let c = plasma(x, y);
        Rgba([c[0], c[1], c[2], if y % 5 == 0 { 140 } else { 255 }])
    }));
    doc.layers[0].offset = offset;
    let mut layer = doc.layers[0].clone();
    layer.id = layer.id.wrapping_add(1);
    layer.name = "Adjustment".into();
    layer.pixels = LayerRaster::new(RgbaImage::new(rect.0, rect.1));
    layer.offset = at;
    layer.meta = Some(meta.into());
    if let Some((mask, outside)) = mask {
        layer.mask = Some(GrayRaster::new(mask));
        layer.mask_properties = MaskProperties::at(at);
        layer.mask_properties.outside_coverage = outside;
    }
    doc.layers.push(layer);
    doc
}

fn white() -> GrayImage {
    GrayImage::from_pixel(OLD.0, OLD.1, Luma([255]))
}

/// A mask painted on: a hidden block that reaches the right edge, a soft column.
fn painted() -> GrayImage {
    GrayImage::from_fn(OLD.0, OLD.1, |x, y| {
        Luma([match (x, y) {
            (9.., 3..=6) => 0,
            (4, _) => 90,
            _ => 255,
        }])
    })
}

/// `doc` with the adjustment layer's coverage written out over the canvas.
fn written_out(doc: &DrDocument) -> DrDocument {
    let shown = doc.layer_effective_mask_image(1).expect("a mask");
    let mut out = doc.clone();
    let layer = &mut out.layers[1];
    layer.pixels = LayerRaster::new(RgbaImage::new(W, H));
    layer.offset = (0, 0);
    layer.mask = Some(GrayRaster::new(GrayImage::from_fn(W, H, |x, y| {
        Luma([shown.get_pixel(x, y)[0]])
    })));
    layer.mask_properties = MaskProperties::at((0, 0));
    out
}

fn region(doc: &DrDocument, (x, y, w, h): (u32, u32, u32, u32)) -> Vec<u8> {
    let mut err = ptr::null_mut();
    let image =
        unsafe { dr_doc_render_region(doc, x, y, w, h, 1, u64::MAX, ptr::null(), &mut err) };
    assert!(!image.is_null(), "region: {}", take_err_string(err));
    let pixels = img_pixels(image);
    unsafe { dr_image_free(image) };
    pixels
}

/// The whole canvas and four windows of the regional render equal the projection.
fn assert_regions(doc: &DrDocument, what: &str) {
    let whole = doc.flattened().unwrap().theirs();
    for (x, y, w, h) in [(0, 0, W, H), (12, 6, 11, 9), (20, 0, 9, 19), (0, 13, 8, 6)] {
        let want = image::imageops::crop_imm(&whole, x, y, w, h).to_image();
        assert!(
            region(doc, (x, y, w, h)) == want.into_raw(),
            "{what}: region {x},{y}"
        );
    }
}

/// Ops of each compositor branch: a pointwise one, and one with a guide.
fn metas() -> [(&'static str, String); 2] {
    let spatial = r#"{"shadows":{"amount":0.6},"highlights":{"amount":0.8},"radius":6}"#;
    [
        ("levels", levels()),
        ("shadows", adjust_meta("shadows_highlights", spatial)),
    ]
}

#[test]
fn a_reveal_all_mask_with_outside_255_covers_a_canvas_that_grew() {
    for (name, meta) in metas() {
        for blend in [BlendMode::Normal, BlendMode::Multiply, BlendMode::Dissolve] {
            let under = ((W, H), (0, 0));
            let rect = (OLD, (0, 0));
            let mut doc = document(&meta, under.0, under.1, rect, Some((white(), 255)));
            doc.layers[1].blend = blend;
            doc.layers[1].opacity = 0.8;
            let mut plain = doc.clone();
            plain.layers[1].mask = None;
            let shown = doc.flattened().unwrap();
            assert!(shown == plain.flattened().unwrap(), "{name} {blend:?}");
            assert_regions(&doc, name);
            // At outside coverage 0 the layer ends at its rectangle.
            doc.layers[1].mask_properties.outside_coverage = 0;
            let confined = doc.flattened().unwrap();
            let mut none = doc.clone();
            none.layers.pop();
            let bare = none.flattened().unwrap();
            assert_eq!(
                confined.get_pixel(W - 1, H - 1),
                bare.get_pixel(W - 1, H - 1)
            );
            assert!(confined != shown, "{name} {blend:?}");
            assert_regions(&doc, name);
        }
    }
}

#[test]
fn a_painted_feathered_or_thinned_mask_reads_its_coverage_beyond_the_layer() {
    for (name, meta) in metas() {
        // The layer's rectangle at the canvas's corner, and one off its left edge.
        for at in [(0, 0), (-5, 4)] {
            for (density, feather) in [(1.0, 0.0), (0.6, 0.0), (1.0, 3.0), (0.7, 4.5)] {
                let rect = (OLD, at);
                let mut doc = document(&meta, (W, H), (0, 0), rect, Some((painted(), 255)));
                doc.layers[1].mask_properties.density = density;
                doc.layers[1].mask_properties.feather = feather;
                let what = format!("{name} at {at:?} density {density} feather {feather}");
                assert!(
                    doc.flattened().unwrap() == written_out(&doc).flattened().unwrap(),
                    "{what}"
                );
                assert_regions(&doc, &what);
            }
        }
    }
}

#[test]
fn a_hidden_mask_stored_past_the_layer_covers_what_it_shows_there() {
    // The coverage a stroke, a fill or From Selection leaves on a canvas that
    // grew: stored over the canvas, 0 outside, on a layer of the old size.
    let stored = GrayImage::from_fn(W, H, |x, y| {
        Luma([match (x, y) {
            (20..=26, 12..=16) => 255,
            (19, 12..=16) => 90,
            (3..=8, 2..=5) => 200,
            _ => 0,
        }])
    });
    for (name, meta) in metas() {
        for (density, feather) in [(1.0, 0.0), (0.6, 0.0), (1.0, 3.0)] {
            let rect = (OLD, (0, 0));
            let mut doc = document(&meta, (W, H), (0, 0), rect, Some((stored.clone(), 0)));
            doc.layers[1].mask_properties.density = density;
            doc.layers[1].mask_properties.feather = feather;
            let what = format!("{name} density {density} feather {feather}");
            let got = doc.flattened().unwrap();
            assert!(got == written_out(&doc).flattened().unwrap(), "{what}");
            assert_regions(&doc, &what);
            let bare = {
                let mut none = doc.clone();
                none.layers.pop();
                none.flattened().unwrap()
            };
            assert_ne!(got.get_pixel(23, 14), bare.get_pixel(23, 14), "{what}");
            // Disabled, it adjusts the whole canvas as no mask would.
            let mut off = doc.clone();
            off.layers[1].mask_enabled = false;
            let mut plain = doc.clone();
            plain.layers[1].mask = None;
            assert!(
                off.flattened().unwrap() == plain.flattened().unwrap(),
                "{what}"
            );
            let style =
                r##"{"effects":[{"type":"color_overlay","color":"#0000ff","opacity":0.4}]}"##;
            let (got, want) = (styled(&doc, 1, style), styled(&written_out(&doc), 1, style));
            assert!(
                got.flattened().unwrap() == want.flattened().unwrap(),
                "{what}"
            );
        }
    }
}

#[test]
fn merge_down_adjusts_pixels_beyond_the_canvas() {
    // A raster 6 pixels past the canvas on every side, under a canvas-sized layer.
    let (size, offset) = ((W + 12, H + 12), (-6, -6));
    let mask = GrayImage::from_pixel(W, H, Luma([255]));
    let rect = ((W, H), (0, 0));
    let doc = document(&levels(), size, offset, rect, Some((mask, 255)));
    let mut plain = doc.clone();
    plain.layers[1].mask = None;
    let merged = doc.merging_down(1).expect("a merge");
    let want = plain.merging_down(1).expect("a merge");
    assert_eq!(merged.layers[0].offset, want.layers[0].offset);
    assert_eq!(merged.layers[0].pixels.dimensions(), size);
    let (got, want) = (&merged.layers[0].pixels, &want.layers[0].pixels);
    assert!(got.contiguous_image() == want.contiguous_image());
}

#[test]
fn a_styled_layer_takes_its_shape_from_the_grown_canvas() {
    // The stroke rings the shape and Fill 60 % scales the interior.
    for style in [
        r##"{"effects":[{"type":"stroke","size":2,"position":"inside","color":"#ff0000"}]}"##,
        r##"{"effects":[{"type":"color_overlay","color":"#0000ff","opacity":0.4}]}"##,
        r#"{"effects":[],"fill_opacity":0.6}"#,
    ] {
        for (name, meta) in metas() {
            for mask in [white(), painted()] {
                let doc = document(&meta, (W, H), (0, 0), (OLD, (0, 0)), Some((mask, 255)));
                let what = format!("{name} {style}");
                let (got, want) = (styled(&doc, 1, style), styled(&written_out(&doc), 1, style));
                assert!(
                    got.flattened().unwrap() == want.flattened().unwrap(),
                    "{what}"
                );
            }
        }
    }
}
