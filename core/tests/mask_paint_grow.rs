//! Painting an 8-bit mask past its stored rectangle, through the FFI: a
//! stroke (`dr_doc_painting_layer_mask`) and a fill or gradient's result
//! (`dr_doc_layer_mask_canvas_image`, `dr_doc_apply_layer_mask`).
//!
//! The oracle is the same document with the mask written out over the canvas
//! first: the edit must give both the same canvas-wide coverage
//! (`layer_effective_mask_image`). The stored rectangle is checked on its
//! own: it grows to what changed and no further, never shrinks, and a group's
//! offset follows. A Reveal All mask's outside coverage is checked here too.
use std::ptr;

use crate::common::{img_dims, img_pixels};
use doctored_core::doc::{DrDocument, GrayRaster, LayerKind, LayerRaster};
use doctored_core::doc_lock::LOCK_ALL;
use doctored_core::doc_mask::MaskProperties;
use doctored_core::ffi::{dr_image_free, dr_image_from_rgba};
use doctored_core::ffi_doc::{dr_doc_adding_layer_mask, dr_doc_painting_layer_mask};
use doctored_core::ffi_mask::dr_doc_invert_mask;
use doctored_core::ffi_scope::{dr_doc_apply_layer_mask, dr_doc_layer_mask_canvas_image};
use doctored_core::pixels::{GrayImage, Rgba, RgbaImage};

const W: u32 = 13;
const H: u32 = 9;
const N: usize = (W * H) as usize;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Raster,
    Adjustment,
    Group,
}
const KINDS: [Kind; 3] = [Kind::Raster, Kind::Adjustment, Kind::Group];

/// Entry 0 of a 13×9 document carries a `w × h` mask at `offset`.
fn masked(kind: Kind, (w, h): (u32, u32), offset: (i32, i32), outside: u8) -> DrDocument {
    let mut doc = DrDocument::from_pixels(RgbaImage::from_pixel(W, H, Rgba([31, 72, 119, 255])));
    let child = doc.layers[0].clone();
    let values: Vec<u8> = (0..w * h).map(|i| (i * 37 + 11) as u8).collect();
    let layer = &mut doc.layers[0];
    layer.mask = Some(GrayRaster::new(GrayImage::from_raw(w, h, values).unwrap()));
    layer.mask_properties = MaskProperties::at(offset);
    layer.mask_properties.outside_coverage = outside;
    match kind {
        Kind::Raster => {}
        Kind::Adjustment => {
            layer.meta = Some(r#"{"type":"adjust","op":"invert","params":{}}"#.into());
        }
        Kind::Group => {
            layer.kind = LayerKind::Group;
            layer.pixels = LayerRaster::new(RgbaImage::new(1, 1));
            layer.offset = offset;
            doc.layers.push(child);
            doc.layers[1].depth = 1;
        }
    }
    doc
}

fn effective(doc: &DrDocument) -> Vec<u8> {
    let image = doc.layer_effective_mask_image(0).expect("a mask");
    image.pixels().map(|p| p[0]).collect()
}

/// `doc` with the mask's coverage written out over the canvas.
fn written_out(doc: &DrDocument) -> DrDocument {
    let mut out = doc.clone();
    let plane = GrayImage::from_raw(W, H, effective(doc)).unwrap();
    let layer = &mut out.layers[0];
    let outside = layer.mask_properties.outside_coverage;
    layer.mask = Some(GrayRaster::new(plane));
    layer.mask_properties = MaskProperties::at((0, 0));
    layer.mask_properties.outside_coverage = outside;
    if layer.kind == LayerKind::Group {
        layer.offset = (0, 0);
    }
    out
}

fn taken(out: *mut DrDocument) -> Option<Box<DrDocument>> {
    (!out.is_null()).then(|| unsafe { Box::from_raw(out) })
}

/// A canvas overlay of `gray` at `alpha` (premultiplied) over a rect.
fn overlay((x, y, w, h): (u32, u32, u32, u32), gray: u8, alpha: u8) -> Vec<u8> {
    let mut out = vec![0u8; N * 4];
    let ink = (u32::from(gray) * u32::from(alpha) / 255) as u8;
    for cy in y..y + h {
        for cx in x..x + w {
            let at = ((cy * W + cx) * 4) as usize;
            out[at..at + 4].copy_from_slice(&[ink, ink, ink, alpha]);
        }
    }
    out
}

fn paint(doc: &DrDocument, src: &[u8]) -> Option<Box<DrDocument>> {
    taken(unsafe { dr_doc_painting_layer_mask(doc, 0, src.as_ptr(), W, H) })
}

fn stored(doc: &DrDocument) -> ((u32, u32), (i32, i32)) {
    let layer = &doc.layers[0];
    (
        layer.mask.as_ref().unwrap().dimensions(),
        layer.mask_properties.offset,
    )
}

#[test]
fn a_stroke_past_the_rectangle_grows_the_mask_to_what_it_changes() {
    for kind in KINDS {
        for (outside, gray) in [(0u8, 255u8), (255, 0)] {
            let doc = masked(kind, (4, 3), (2, 1), outside);
            // Beyond the rectangle on every side, and once partly inside it.
            for (rect, want) in [
                ((8, 5, 3, 2), ((9, 6), (2, 1))),
                ((0, 0, 1, 1), ((6, 4), (0, 0))),
                ((4, 2, 6, 4), ((8, 5), (2, 1))),
            ] {
                let src = overlay(rect, gray, 200);
                let out = paint(&doc, &src).expect("a painted mask");
                let oracle = paint(&written_out(&doc), &src).expect("a painted plane");
                let what = format!("{kind:?}, outside {outside}, {rect:?}");
                assert_eq!(effective(&out), effective(&oracle), "{what}");
                assert_ne!(effective(&out), effective(&doc), "{what}");
                assert_eq!(stored(&out), want, "{what}");
                let layer = &out.layers[0];
                assert_eq!(layer.mask_properties.outside_coverage, outside, "{what}");
                let place = if kind == Kind::Group { want.1 } else { (0, 0) };
                assert_eq!(layer.offset, place, "{what}");
            }
        }
    }
}

#[test]
fn a_stroke_that_repeats_the_outside_coverage_grows_nothing() {
    for (outside, gray) in [(255u8, 255u8), (0, 0)] {
        let doc = masked(Kind::Raster, (4, 3), (2, 1), outside);
        assert!(paint(&doc, &overlay((8, 5, 3, 2), gray, 255)).is_none());
        // Across the edge the stored samples change and the rectangle stays.
        let out = paint(&doc, &overlay((4, 2, 6, 4), gray, 255)).expect("a painted mask");
        assert_eq!(stored(&out), ((4, 3), (2, 1)));
    }
    // Lock All refuses.
    let mut locked = masked(Kind::Raster, (4, 3), (2, 1), 0);
    locked.layers[0].locks = LOCK_ALL;
    assert!(paint(&locked, &overlay((8, 5, 3, 2), 255, 255)).is_none());
}

#[test]
fn a_mask_off_the_canvas_can_still_be_painted_on_it() {
    let doc = masked(Kind::Raster, (4, 3), (-6, 2), 0);
    let src = overlay((3, 2, 2, 2), 255, 255);
    let out = paint(&doc, &src).expect("a painted mask");
    let oracle = paint(&written_out(&doc), &src).expect("a painted plane");
    assert_eq!(effective(&out), effective(&oracle));
    assert_eq!(stored(&out), ((11, 3), (-6, 2)));
}

/// `doc`'s mask over the canvas, every sample replaced by `gray`, written
/// back through `selection` as Fill does.
fn fill(doc: &DrDocument, gray: u8, selection: Option<&[u8]>) -> Option<Box<DrDocument>> {
    let (mut x, mut y) = (99, 99);
    let source = unsafe { dr_doc_layer_mask_canvas_image(doc, 0, &mut x, &mut y) };
    assert!(!source.is_null(), "a mask over the canvas");
    let (w, h) = img_dims(source);
    // The source reads the effective coverage at its own place.
    let whole = effective(doc);
    for (i, p) in img_pixels(source).as_chunks::<4>().0.iter().enumerate() {
        let (cx, cy) = (i as i32 % w as i32 + x, i as i32 / w as i32 + y);
        if cx >= 0 && cy >= 0 && cx < W as i32 && cy < H as i32 {
            assert_eq!(p[0], whole[(cy as u32 * W + cx as u32) as usize]);
        }
    }
    let result = unsafe {
        let pixels = [gray, gray, gray, 255].repeat((w * h) as usize);
        dr_image_from_rgba(pixels.as_ptr(), w, h)
    };
    let mask = selection.map_or(ptr::null(), <[u8]>::as_ptr);
    let out = unsafe { dr_doc_apply_layer_mask(doc, 0, result, mask, W, H) };
    unsafe {
        dr_image_free(source);
        dr_image_free(result);
    }
    taken(out)
}

#[test]
fn a_fill_past_the_rectangle_grows_the_mask_to_what_it_changes() {
    let mut selection = vec![0u8; N];
    for y in 5..8 {
        for x in 7..11 {
            selection[(y * W + x) as usize] = if x == 7 { 90 } else { 255 };
        }
    }
    for kind in KINDS {
        for (outside, gray) in [(0u8, 255u8), (255, 0), (0, 100)] {
            let doc = masked(kind, (4, 3), (2, 1), outside);
            let what = format!("{kind:?}, outside {outside}, gray {gray}");
            let out = fill(&doc, gray, Some(&selection)).expect("a filled mask");
            let oracle = fill(&written_out(&doc), gray, Some(&selection)).expect("a filled plane");
            assert_eq!(effective(&out), effective(&oracle), "{what}");
            assert_eq!(stored(&out), ((9, 7), (2, 1)), "{what}");
            let whole = fill(&doc, gray, None).expect("a filled mask");
            assert_eq!(effective(&whole), vec![gray; N], "{what}");
            // The outside coverage's own value needs no sample out there.
            let same = fill(&doc, outside, Some(&[255; N])).expect("a filled mask");
            assert_eq!(effective(&same), vec![outside; N], "{what}");
            assert_eq!(stored(&same), ((4, 3), (2, 1)), "{what}");
        }
    }
    let doc = masked(Kind::Raster, (4, 3), (2, 1), 255);
    assert!(
        fill(&doc, 255, Some(&selection)).is_none(),
        "white on white"
    );
}

#[test]
fn a_scoped_invert_reaches_past_a_group_mask_too() {
    let doc = masked(Kind::Group, (4, 3), (2, 1), 255);
    let selection = [255u8; N];
    let out = taken(unsafe { dr_doc_invert_mask(&doc, 0, selection.as_ptr(), N) })
        .expect("an inverted mask");
    let want: Vec<u8> = effective(&doc).iter().map(|v| 255 - v).collect();
    assert_eq!(effective(&out), want);
    assert_eq!(out.layers[0].offset, (0, 0));
}

#[test]
fn reveal_all_reveals_outside_its_rectangle_and_the_other_kinds_hide() {
    let selection = [255u8; N];
    for kind in KINDS {
        for (code, outside) in [(0, 255u8), (1, 0), (2, 0)] {
            let doc = masked(kind, (4, 3), (2, 1), 0);
            let (from, w, h) = if code == 2 {
                (selection.as_ptr(), W, H)
            } else {
                (ptr::null(), 0, 0)
            };
            let out = taken(unsafe { dr_doc_adding_layer_mask(&doc, 0, code, from, w, h) })
                .expect("a mask");
            let layer = &out.layers[0];
            let what = format!("{kind:?}, mask kind {code}");
            assert_eq!(layer.mask_properties.outside_coverage, outside, "{what}");
            let inside = if code == 1 { 0 } else { 255 };
            assert_eq!(effective(&out), vec![inside; N], "{what}");
        }
    }
}

#[test]
fn the_canvas_reader_tolerates_null_and_no_mask() {
    let plain = DrDocument::from_pixels(RgbaImage::from_pixel(W, H, Rgba([1, 2, 3, 255])));
    let (mut x, mut y) = (7, 7);
    unsafe {
        assert!(dr_doc_layer_mask_canvas_image(ptr::null(), 0, &mut x, &mut y).is_null());
        assert!(dr_doc_layer_mask_canvas_image(&plain, 0, &mut x, &mut y).is_null());
        assert!(dr_doc_layer_mask_canvas_image(&plain, 4, &mut x, &mut y).is_null());
        assert_eq!((x, y), (7, 7), "offsets are written on success only");
        let doc = masked(Kind::Raster, (4, 3), (2, 1), 0);
        let image = dr_doc_layer_mask_canvas_image(&doc, 0, ptr::null_mut(), ptr::null_mut());
        assert_eq!(img_dims(image), (W, H));
        dr_image_free(image);
    }
}
