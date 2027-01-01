//! CANVAS SIZE with a new-area colour (`doc_crop_extend`'s Canvas Size
//! clauses), through `dr_doc_geometry_edit` and `dr_doc_geometry_edit_plan`
//! (8 bits), `dr_precision_doc_edit` (16 bits, float, CMYK) and the pad
//! queries `dr_doc_pads_background` / `dr_precision_doc_pads_background`,
//! each case against an oracle written here:
//!
//! * every old sample lands bit-exact at the anchor's offset; an opaque
//!   Background (D5: visible, Normal, 100 %, unmasked, unstyled, plain
//!   pixels at (0, 0) covering the canvas) grows to the new canvas in the
//!   colour; a trimmed side keeps its pixels outside the canvas; every other
//!   layer and a saved channel stay transparent / 0 in the new area;
//! * a bottom layer that does not qualify is not padded, and the result is
//!   the plain request's, which is `canvas_resize`'s;
//! * the plan charges the pad and is at most crop's plan for the same window.

use std::ffi::{c_char, CString};
use std::ptr;

use doctored_core::doc::DrDocument;
use doctored_core::ffi_background::{dr_doc_pads_background, dr_precision_doc_pads_background};
use doctored_core::ffi_cmyk::dr_precision_doc_convert_to_cmyk;
use doctored_core::ffi_doc::dr_doc_canvas_resize;
use doctored_core::ffi_geometry::{dr_doc_geometry_edit, dr_doc_geometry_edit_plan};
use doctored_core::ffi_precision_edit::dr_precision_doc_edit;
use doctored_core::icc::IccProfile;
use doctored_core::layer_raster::LayerRaster;
use doctored_core::metadata::{Metadata, Resolution};
use doctored_core::pixels::{GrayImage, Luma, Rgba, RgbaImage};
use doctored_core::precision_document::{PrecisionDocument, PrecisionDocumentLayer as Layer};
use doctored_core::precision_image::{PrecisionImage, REFERENCE_WORKING_BYTES};
use doctored_core::precision_mask::{PrecisionChannel, PrecisionPlane};
use serde_json::{json, Value};

use crate::cmyk_fixture::press_profile;
use crate::common::take_err_string;
use crate::float_fixture::float_doc;

const LIMIT: u64 = REFERENCE_WORKING_BYTES;
const W: u32 = 16;
const H: u32 = 12;
/// #C83228.
const RED: [u8; 3] = [200, 50, 40];
const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
/// CMYK ink exactly representable in f32, so its codes are exact.
const INK: [f64; 4] = [0.25, 0.75, 0.5, 0.125];
/// `CANVAS_PAD_TOO_LARGE`, written out.
const TOO_LARGE: &str = "the new canvas reaches too far past the Background for it to be filled: choose a smaller canvas or no colour";

fn red_unit() -> [f64; 3] {
    RED.map(|v| f64::from(v) / 255.0)
}

fn color() -> Value {
    json!({"color": red_unit(), "color_space": "document"})
}

fn canvas_size(width: u32, height: u32, x: i32, y: i32, background: Option<Value>) -> Value {
    let mut request = json!({"op":"canvas_size","width":width,"height":height,"x":x,"y":y});
    if let Some(background) = background {
        request["background"] = background;
    }
    request
}

/// The identity Straighten past the canvas with Delete Cropped Pixels on:
/// crop's request for the same window.
fn crop(window: (i32, i32, u32, u32), background: Option<Value>) -> Value {
    let mut request = json!({"op":"straighten","matrix":IDENTITY,"filter":"nearest",
        "x":window.0,"y":window.1,"width":window.2,"height":window.3,"delete_cropped":true});
    if let Some(background) = background {
        request["background"] = background;
    }
    request
}

// ------------------------------------------------------------- plumbing --

fn byte_try(doc: &DrDocument, request: &Value) -> Result<Option<DrDocument>, String> {
    let c = CString::new(request.to_string()).unwrap();
    let mut err: *mut c_char = ptr::null_mut();
    let out = unsafe { dr_doc_geometry_edit(doc, c.as_ptr(), LIMIT, 0, ptr::null(), &mut err) };
    if out.is_null() {
        if err.is_null() {
            Ok(None)
        } else {
            Err(take_err_string(err))
        }
    } else {
        Ok(Some(*unsafe { Box::from_raw(out) }))
    }
}

fn byte_must(doc: &DrDocument, request: &Value) -> DrDocument {
    byte_try(doc, request)
        .unwrap_or_else(|e| panic!("{request}: {e}"))
        .unwrap_or_else(|| panic!("{request} changed nothing"))
}

fn byte_plan_scratch(doc: &DrDocument, request: &Value) -> u64 {
    let c = CString::new(request.to_string()).unwrap();
    let mut err: *mut c_char = ptr::null_mut();
    let out = unsafe { dr_doc_geometry_edit_plan(doc, c.as_ptr(), &mut err) };
    assert!(!out.is_null(), "{request}: {}", take_err_string(err));
    let plan: Value = serde_json::from_str(&take_err_string(out)).unwrap();
    plan["scratch_bytes"].as_u64().expect("scratch_bytes")
}

/// `dr_doc_canvas_resize`, the plain Canvas Size's byte op.
fn resized(doc: &DrDocument, w: u32, h: u32, x: i32, y: i32) -> DrDocument {
    let out = unsafe { dr_doc_canvas_resize(doc, w, h, x, y) };
    assert!(!out.is_null(), "canvas_resize {w}x{h} at ({x}, {y})");
    *unsafe { Box::from_raw(out) }
}

fn typed_must(doc: &PrecisionDocument, request: &Value) -> PrecisionDocument {
    let c = CString::new(request.to_string()).unwrap();
    let mut err: *mut c_char = ptr::null_mut();
    let out = unsafe {
        dr_precision_doc_edit(
            doc,
            c.as_ptr(),
            ptr::null(),
            0,
            LIMIT,
            0,
            ptr::null(),
            &mut err,
        )
    };
    assert!(!out.is_null(), "{request}: {}", take_err_string(err));
    *unsafe { Box::from_raw(out) }
}

// --------------------------------------------------------------- 8 bits --

fn pattern(w: u32, h: u32, seed: u8) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        Rgba([
            seed.wrapping_add((x * 37 + y * 11) as u8),
            seed.wrapping_add((x * 5 + y * 53) as u8),
            seed ^ (x as u8),
            255,
        ])
    })
}

fn channel_plane(w: u32, h: u32) -> GrayImage {
    GrayImage::from_fn(w, h, |x, y| Luma([(1 + (x * 13 + y * 7) % 250) as u8]))
}

/// An opaque `w × h` Background, a saved channel and a normal layer above.
fn byte_doc_sized(w: u32, h: u32) -> DrDocument {
    let doc = DrDocument::from_pixels(pattern(w, h, 9));
    let doc = doc
        .add_channel(
            "Saved",
            channel_plane(w, h).as_raw(),
            w,
            h,
            [255, 0, 0],
            0.5,
        )
        .unwrap();
    doc.adding_image_layer(0, pattern(w, h, 77), "Over")
        .unwrap()
}

fn byte_doc() -> DrDocument {
    byte_doc_sized(W, H)
}

/// The fixture with one transparent pixel in record 0, so it is no Background.
fn holed(mut doc: DrDocument) -> DrDocument {
    let mut pixels = (*doc.layers[0].pixels.contiguous_image()).clone();
    pixels.put_pixel(5, 5, Rgba([9, 9, 9, 0]));
    doc.layers[0].pixels = LayerRaster::unseeded(pixels);
    doc
}

/// A byte layer's sample at CANVAS point `(x, y)`; transparent off its storage.
fn byte_at(doc: &DrDocument, layer: usize, x: i32, y: i32) -> [u8; 4] {
    let l = &doc.layers[layer];
    let (lx, ly) = (x - l.offset.0, y - l.offset.1);
    if lx < 0 || ly < 0 {
        return [0; 4];
    }
    l.pixels.sample_at(lx as u32, ly as u32).unwrap_or([0; 4])
}

/// The old canvas point new point `(i, j)` shows, when it is on the old canvas.
fn old_at(i: u32, j: u32, origin: (i32, i32)) -> Option<(u32, u32)> {
    let (ox, oy) = (i as i32 - origin.0, j as i32 - origin.1);
    (ox >= 0 && oy >= 0 && (ox as u32) < W && (oy as u32) < H).then_some((ox as u32, oy as u32))
}

/// Both documents hold the same canvas, layers (offset, visibility, pixels)
/// and saved channels.
fn assert_same(a: &DrDocument, b: &DrDocument, what: &str) {
    assert_eq!((a.width, a.height), (b.width, b.height), "{what}: canvas");
    assert_eq!(a.layers.len(), b.layers.len(), "{what}: layer count");
    for (i, (la, lb)) in a.layers.iter().zip(&b.layers).enumerate() {
        assert_eq!(la.offset, lb.offset, "{what}: layer {i} offset");
        assert_eq!(la.visible, lb.visible, "{what}: layer {i} visibility");
        assert_eq!(
            la.pixels.contiguous_image().as_raw(),
            lb.pixels.contiguous_image().as_raw(),
            "{what}: layer {i} pixels"
        );
    }
    assert_eq!(a.channels.len(), b.channels.len(), "{what}: channel count");
    for (i, (ca, cb)) in a.channels.iter().zip(&b.channels).enumerate() {
        assert_eq!(ca.data.samples(), cb.data.samples(), "{what}: channel {i}");
    }
}

/// (a) Each of the nine anchors growing by 4 × 3.
#[test]
fn byte_each_anchor_pads_the_background_and_keeps_old_samples_exact() {
    let doc = byte_doc();
    let source = pattern(W, H, 9);
    let over = pattern(W, H, 77);
    let channel = channel_plane(W, H);
    let (nw, nh) = (W + 4, H + 3);
    for origin in [0, 2, 4]
        .into_iter()
        .flat_map(|x| [0, 1, 3].into_iter().map(move |y| (x, y)))
    {
        let request = canvas_size(nw, nh, origin.0, origin.1, Some(color()));
        let out = byte_must(&doc, &request);
        assert_eq!((out.width, out.height), (nw, nh), "{request}");
        assert_eq!(out.layers[0].offset, (0, 0), "{request}: record 0 grew");
        assert_eq!(out.layers[0].pixels.dimensions(), (nw, nh), "{request}");
        assert_eq!(
            out.layers[1].offset, origin,
            "{request}: the upper layer moved"
        );
        assert_eq!(
            out.layers[1].pixels.contiguous_image().as_raw(),
            over.as_raw(),
            "{request}: the upper layer's raster is unchanged"
        );
        for j in 0..nh {
            for i in 0..nw {
                let (ci, cj) = (i as i32, j as i32);
                match old_at(i, j, origin) {
                    Some((ox, oy)) => {
                        assert_eq!(
                            byte_at(&out, 0, ci, cj),
                            source.get_pixel(ox, oy).0,
                            "{request} old ({i},{j})"
                        );
                        assert_eq!(
                            out.channels[0].data.get_pixel(i, j).0[0],
                            channel.get_pixel(ox, oy).0[0],
                            "{request} channel ({i},{j})"
                        );
                    }
                    None => {
                        assert_eq!(
                            byte_at(&out, 0, ci, cj),
                            [RED[0], RED[1], RED[2], 255],
                            "{request} new area ({i},{j})"
                        );
                        assert_eq!(byte_at(&out, 1, ci, cj)[3], 0, "{request} upper ({i},{j})");
                        assert_eq!(
                            out.channels[0].data.get_pixel(i, j).0[0],
                            0,
                            "{request} channel new area ({i},{j})"
                        );
                    }
                }
            }
        }
        let plain = byte_must(&doc, &canvas_size(nw, nh, origin.0, origin.1, None));
        assert_same(
            &plain,
            &resized(&doc, nw, nh, origin.0, origin.1),
            &format!("plain {origin:?}"),
        );
    }
}

/// (b) A trimmed side keeps record 0's pixels outside the canvas.
#[test]
fn byte_a_trimmed_side_keeps_its_pixels() {
    let doc = byte_doc();
    let source = pattern(W, H, 9);
    let request = canvas_size(W, H + 2, -3, 0, Some(color()));
    let out = byte_must(&doc, &request);
    assert_eq!((out.width, out.height), (W, H + 2));
    // The pad is the union of the old extent and the new canvas: old
    // (0, 0) … (19, 14), placed at (−3, 0).
    assert_eq!(out.layers[0].offset, (-3, 0));
    assert_eq!(out.layers[0].pixels.dimensions(), (W + 3, H + 2));
    for ly in 0..H + 2 {
        for lx in 0..W + 3 {
            let got = out.layers[0].pixels.sample_at(lx, ly).unwrap();
            if lx < W && ly < H {
                assert_eq!(got, source.get_pixel(lx, ly).0, "kept ({lx},{ly})");
            } else {
                assert_eq!(got, [RED[0], RED[1], RED[2], 255], "pad ({lx},{ly})");
            }
        }
    }
}

/// (c) A bottom layer that is no Background is not padded.
#[test]
fn byte_a_bottom_layer_that_does_not_qualify_is_not_padded() {
    let mut hidden = byte_doc();
    hidden.layers[0].visible = false;
    let mut offset = byte_doc();
    offset.layers[0].offset = (1, 0);
    let mut described = byte_doc();
    described.layers[0].meta = Some(r#"{"type":"text","v":1}"#.into());
    let request = canvas_size(W + 4, H + 3, 2, 1, Some(color()));
    let plain = canvas_size(W + 4, H + 3, 2, 1, None);
    for (what, doc) in [
        ("hidden", hidden),
        ("offset", offset),
        ("one transparent pixel", holed(byte_doc())),
        ("meta-described", described),
    ] {
        let out = byte_must(&doc, &request);
        assert_eq!(byte_at(&out, 0, 0, 0)[3], 0, "{what}: no pad");
        assert_same(&out, &byte_must(&doc, &plain), what);
    }
}

// ---------------------------------------------------- 16 bits, float, CMYK --

fn pixels16(w: u32, h: u32, seed: u16) -> Vec<[u16; 4]> {
    (0..w * h)
        .map(|i| {
            let v = seed.wrapping_add((i * 997) as u16);
            [v, v.wrapping_mul(3), 65535 - v, 65535]
        })
        .collect()
}

fn channel16() -> Vec<u16> {
    (0..W * H).map(|i| (1 + i * 523 % 65000) as u16).collect()
}

fn typed16(pixels: Vec<[u16; 4]>) -> PrecisionDocument {
    let image = PrecisionImage::from_rgba16(W, H, pixels, IccProfile::srgb(), None).unwrap();
    let layers = vec![Layer::raster("Background", image, (0, 0), 1.0, true).unwrap()];
    let channel = PrecisionChannel::new(
        "Saved",
        PrecisionPlane::from_u16(W, H, channel16(), None).unwrap(),
    )
    .unwrap();
    PrecisionDocument::from_parts_and_channels(
        W,
        H,
        IccProfile::srgb(),
        Metadata::default(),
        Resolution::default(),
        layers,
        vec![channel],
    )
    .unwrap()
}

fn cmyk_doc() -> PrecisionDocument {
    let rgb = typed16(pixels16(W, H, 300));
    let profile = press_profile("Press Test");
    let mut err: *mut c_char = ptr::null_mut();
    let out = unsafe {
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
    assert!(!out.is_null(), "to CMYK: {}", take_err_string(err));
    *unsafe { Box::from_raw(out) }
}

fn float_pixels() -> Vec<[f32; 4]> {
    (0..W * H)
        .map(|i| [i as f32 / 200.0, 0.25, 1.0 - i as f32 / 400.0, 1.0])
        .collect()
}

/// The sRGB decode, the float document's linear ink of a `document` colour.
fn srgb_linear(v: f64) -> f64 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

enum Samples {
    U16(Vec<[u16; 4]>),
    F32(Vec<[f32; 4]>),
    Cmyk(Vec<[u16; 5]>),
}

fn record0(doc: &PrecisionDocument) -> (Samples, (i32, i32), (u32, u32)) {
    let layer = doc.layer(0).expect("record 0");
    if let Some(image) = layer.cmyk_source() {
        return (
            Samples::Cmyk(doc.cmyk_layer_samples(0).unwrap()),
            layer.offset(),
            image.dimensions(),
        );
    }
    let image = layer.source().expect("a raster");
    let samples = match image.to_rgba16() {
        Ok(s) => Samples::U16(s),
        Err(_) => Samples::F32(image.to_rgba32().unwrap()),
    };
    (samples, layer.offset(), image.dimensions())
}

/// (d) The typed pad's values, crop's at each storage.
#[test]
fn typed_pads_the_background_at_16_bits_float_and_cmyk() {
    let sixteen = typed16(pixels16(W, H, 100));
    let float = float_doc(W, H, &IccProfile::srgb(), &[float_pixels()]);
    let cmyk = cmyk_doc();
    let red = red_unit();
    let red16 = RED.map(|v| u16::from(v) * 257);
    let ink = INK.map(|v| (v * 65535.0).round() as u16);
    let origin = (2, 1);
    let (nw, nh) = (W + 4, H + 3);
    for (what, doc, background) in [
        ("16", &sixteen, color()),
        ("float", &float, color()),
        ("cmyk", &cmyk, json!({"ink": INK})),
    ] {
        let (old, _, _) = record0(doc);
        let request = canvas_size(nw, nh, origin.0, origin.1, Some(background));
        let out = typed_must(doc, &request);
        assert_eq!(out.dimensions(), (nw, nh), "{what}");
        let (got, offset, size) = record0(&out);
        assert_eq!((offset, size), ((0, 0), (nw, nh)), "{what}: record 0 grew");
        for j in 0..nh {
            for i in 0..nw {
                let k = (j * nw + i) as usize;
                let o = old_at(i, j, origin).map(|(ox, oy)| (oy * W + ox) as usize);
                match (&got, &old) {
                    (Samples::U16(g), Samples::U16(src)) => match o {
                        Some(o) => assert_eq!(g[k], src[o], "{what} old ({i},{j})"),
                        None => assert_eq!(
                            g[k],
                            [red16[0], red16[1], red16[2], 65535],
                            "{what} pad ({i},{j})"
                        ),
                    },
                    (Samples::F32(g), Samples::F32(src)) => match o {
                        Some(o) => assert_eq!(
                            g[k].map(f32::to_bits),
                            src[o].map(f32::to_bits),
                            "{what} old ({i},{j})"
                        ),
                        None => {
                            for c in 0..3 {
                                let want = srgb_linear(red[c]);
                                assert!(
                                    (f64::from(g[k][c]) - want).abs() < 1e-3,
                                    "{what} pad channel {c}: {} against {want}",
                                    g[k][c]
                                );
                            }
                            assert_eq!(g[k][3], 1.0);
                        }
                    },
                    (Samples::Cmyk(g), Samples::Cmyk(src)) => match o {
                        Some(o) => assert_eq!(g[k], src[o], "{what} old ({i},{j})"),
                        None => assert_eq!(
                            g[k],
                            [ink[0], ink[1], ink[2], ink[3], 65535],
                            "{what} pad ({i},{j})"
                        ),
                    },
                    _ => panic!("{what}: storage changed"),
                }
            }
        }
    }
    // The saved channel at 16 bits: exact inside, 0 in the new area.
    let out = typed_must(
        &sixteen,
        &canvas_size(nw, nh, origin.0, origin.1, Some(color())),
    );
    let samples = out.channels()[0].plane().samples().to_vec();
    let old = channel16();
    for j in 0..nh {
        for i in 0..nw {
            let want = old_at(i, j, origin).map_or(0, |(ox, oy)| old[(oy * W + ox) as usize]);
            assert_eq!(samples[(j * nw + i) as usize], want, "channel ({i},{j})");
        }
    }
}

/// (e) The pad queries.
#[test]
fn the_pad_queries_answer_the_clauses_and_null() {
    let mut hidden = byte_doc();
    hidden.layers[0].visible = false;
    let mut holed16 = pixels16(W, H, 100);
    holed16[7][3] = 0;
    unsafe {
        assert!(dr_doc_pads_background(&byte_doc()));
        assert!(!dr_doc_pads_background(&hidden));
        assert!(!dr_doc_pads_background(&holed(byte_doc())));
        assert!(!dr_doc_pads_background(ptr::null()));
        assert!(dr_precision_doc_pads_background(&typed16(pixels16(
            W, H, 100
        ))));
        assert!(!dr_precision_doc_pads_background(&typed16(holed16)));
        assert!(dr_precision_doc_pads_background(&float_doc(
            W,
            H,
            &IccProfile::srgb(),
            &[float_pixels()]
        )));
        assert!(dr_precision_doc_pads_background(&cmyk_doc()));
        assert!(!dr_precision_doc_pads_background(ptr::null()));
    }
}

/// (f) A pad past the pixel limit refuses with Canvas Size's own sentence.
#[test]
fn a_pad_past_the_pixel_limit_names_canvas_size() {
    let doc = DrDocument::from_pixels(pattern(10001, 1, 3));
    let request = canvas_size(1, 10001, 0, 0, Some(color()));
    assert_eq!(byte_try(&doc, &request).err().as_deref(), Some(TOO_LARGE));
}

/// (g) The plan: at most crop's for the same window, with and without a
/// qualifying Background, and the pad charged.
#[test]
fn the_plan_is_at_most_crops_and_charges_the_pad() {
    let doc = byte_doc_sized(160, 120);
    let twin = holed(byte_doc_sized(160, 120));
    let grow = canvas_size(200, 140, 20, 10, Some(color()));
    let window = crop((-20, -10, 200, 140), Some(color()));
    let opaque = byte_plan_scratch(&doc, &grow);
    let opaque_crop = byte_plan_scratch(&doc, &window);
    let plain = byte_plan_scratch(&twin, &grow);
    let plain_crop = byte_plan_scratch(&twin, &window);
    // Every check is named, so one run reports each that fails.
    let failures: Vec<String> = [
        (
            opaque <= opaque_crop,
            format!("(g1) the coloured Canvas Size plans {opaque} against crop's {opaque_crop}"),
        ),
        (
            plain <= plain_crop,
            format!("(g2) on the twin it plans {plain} against crop's {plain_crop}"),
        ),
        (
            opaque >= plain + 8 * 200 * 140,
            format!("(g3) the pad is charged: {opaque} against {plain}"),
        ),
    ]
    .into_iter()
    .filter_map(|(passed, message)| (!passed).then_some(message))
    .collect();
    assert!(failures.is_empty(), "{}", failures.join("; "));
}
