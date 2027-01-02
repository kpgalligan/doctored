//! `random_stacks`'s documents with everything a byte document may hold: names, locks, links, labels, channels, spot inks, guides, samplers, paths,
//! vector masks, comps, packets, a resolution, an embedded source, a warp and a Generative Layer's variations. By the calls the app makes.

use std::ffi::{c_char, CString};
use std::ptr;

use doctored_core::doc::DrDocument;
use doctored_core::doc_color::MetadataKind;
use doctored_core::ffi_channel::dr_doc_add_channel;
use doctored_core::ffi_color::{dr_doc_set_metadata, dr_doc_set_resolution};
use doctored_core::ffi_comps::dr_doc_edit_layer_comps;
use doctored_core::ffi_doc::*;
use doctored_core::ffi_gen_fill::dr_doc_gen_fill_apply;
use doctored_core::ffi_group::*;
use doctored_core::ffi_guide::{dr_doc_add_guide, dr_doc_set_ruler_origin};
use doctored_core::ffi_path::dr_doc_with_paths_json;
use doctored_core::ffi_sampler::dr_doc_with_color_samplers;
use doctored_core::ffi_spot_channel::dr_doc_add_spot_channel;
use doctored_core::ffi_vector_mask::dr_doc_set_vector_mask;
use doctored_core::pixels::{Rgba, RgbaImage};
use doctored_core::retained_source::SourceEdit;
use doctored_core::warp::WarpEdit;

use crate::random_stacks::{document, Document, Draw};

const LIMIT: u64 = 1 << 31;
const NAMES: [&str; 6] = ["Sky", "", "Été 2", "a\u{1F58C}b", "Layer 1 copy", "x"];
const TAG: &str = r#"{"type":"generated","version":1,"feature":"generative_fill","provider":"fal","model":"m","prompt":"a boat"}"#;

fn refused(error: *mut c_char) {
    if !error.is_null() {
        unsafe { doctored_core::ffi::dr_string_free(error) };
    }
}

fn text(text: &str) -> CString {
    CString::new(text).unwrap()
}

/// What an edit that names its refusals made of `d`.
fn tried(
    d: &mut Document,
    edit: impl FnOnce(*const DrDocument, *mut *mut c_char) -> *mut DrDocument,
) {
    let mut error = ptr::null_mut();
    let made = edit(d.0, &mut error);
    refused(error);
    d.set(made);
}

fn owned(d: &mut Document, made: Result<Option<DrDocument>, String>) {
    if let Ok(Some(made)) = made {
        d.set(Box::into_raw(Box::new(made)));
    }
}

fn shape(r: &mut Draw, w: f64, h: f64) -> String {
    let at = |r: &mut Draw| format!("[{},{}]", r.r(-3.0, w + 3.0), r.r(-3.0, h + 3.0));
    let corners: Vec<String> = (0..3 + r.to(3)).map(|_| at(r)).collect();
    format!("[{{\"closed\":true,\"anchors\":[{}]}}]", corners.join(","))
}

/// Document `seed` of the kinds `what` and everything of this file's, each now and then.
pub fn full_document(seed: u64, what: u32) -> Document {
    let mut d = document(seed, what);
    let mut r = Draw(seed.wrapping_mul(0xD134_2543_DE82_EF95) | 1);
    let r = &mut r;
    for _ in 0..4 {
        r.n();
    }
    let (w, h) = (d.width, d.height);
    let coverage: Vec<u8> = (0..w * h).map(|i| (i * 7 + seed as u32) as u8).collect();
    unsafe {
        for k in 0..d.layers.len() {
            let name = text(NAMES[r.to(6) as usize]);
            d.set(dr_doc_with_layer_name(d.0, k, name.as_ptr()));
            if r.p(30) {
                d.set(dr_doc_with_layer_label(d.0, k, r.to(8) as u32));
            }
            if r.p(15) {
                d.set(dr_doc_with_layer_open(d.0, k, false));
            }
        }
        // A source, a warp and variations come before the locks, which refuse them.
        if r.p(40) {
            let edit = SourceEdit::parse(
                r#"{"op":"place","source_id":"s-1","name":"Placed","x":1,"y":2}"#,
            );
            let image = RgbaImage::from_fn(7, 5, |x, y| {
                Rgba([x as u8 * 30, y as u8 * 50, seed as u8, 255])
            });
            let input = DrDocument::from_pixels(image);
            let made = d.source_edit(Some(&input), &edit.unwrap(), LIMIT, 0, None);
            owned(&mut d, made);
        }
        if r.p(40) {
            let k = r.to(d.layers.len() as u64);
            let moved = r.r(0.01, 0.2);
            let edit = format!(
                r#"{{"op":"set","layer":{k},"target":"pixels","columns":3,"rows":3,"displacements":[[0,0],[0,0],[0,0],[0,0],[{moved},0.1],[0,0],[0,0],[0,0],[0,0]],"filter":"bilinear"}}"#
            );
            if let Ok(edit) = WarpEdit::parse(&edit) {
                let made = d.warp_edit(&edit, LIMIT, 0, None);
                owned(&mut d, made);
            }
        }
        if r.p(30) {
            let all = vec![65535u16; (w * h) as usize];
            let (n, sizes) = (1 + r.to(3) as usize, [64u32; 6]);
            let bytes: Vec<u8> = (0..64 * 64 * 4 * n).map(|i| (i % 251) as u8 | 1).collect();
            let (name, tag, mut at) = (text("made"), text(TAG), 0);
            tried(&mut d, |d, error| {
                dr_doc_gen_fill_apply(
                    d,
                    0,
                    all.as_ptr(),
                    all.len(),
                    64,
                    64,
                    bytes.as_ptr(),
                    bytes.len(),
                    sizes.as_ptr(),
                    n * 2,
                    name.as_ptr(),
                    tag.as_ptr(),
                    &mut at,
                    LIMIT,
                    0,
                    ptr::null(),
                    error,
                )
            });
        }
        let n = d.layers.len();
        for _ in 0..r.to(3) {
            let moved = [r.to(n as u64) as usize];
            d.set(dr_doc_move_layers(
                d.0,
                moved.as_ptr(),
                1,
                r.to(9) as i32 - 4,
                r.to(9) as i32 - 4,
            ));
        }
        if n > 1 && r.p(40) {
            let linked = [0, 1 + r.to(n as u64 - 1) as usize];
            d.set(dr_doc_link_layers(d.0, linked.as_ptr(), 2));
        }
        for name in &NAMES[..r.to(4) as usize] {
            let name = text(name);
            let (c, o) = (coverage.as_ptr(), r.f() as f32);
            if r.p(60) {
                d.set(dr_doc_add_channel(
                    d.0,
                    name.as_ptr(),
                    c,
                    w,
                    h,
                    r.n() as u8,
                    r.n() as u8,
                    7,
                    o,
                ));
            } else {
                let ink = [r.r(0.0, 100.0), r.r(-100.0, 100.0), r.r(-100.0, 100.0)];
                let solidity = r.to(101) as u8;
                tried(&mut d, |d, error| {
                    dr_doc_add_spot_channel(
                        d,
                        name.as_ptr(),
                        c,
                        ink[0],
                        ink[1],
                        ink[2],
                        solidity,
                        error,
                    )
                });
            }
        }
        for _ in 0..r.to(4) {
            let side = r.to(2) as i32;
            let at = r.r(0.0, if side == 0 { h } else { w }.into());
            d.set(dr_doc_add_guide(d.0, side, at));
        }
        if r.p(50) {
            d.set(dr_doc_set_ruler_origin(
                d.0,
                r.r(0.0, w.into()),
                r.r(0.0, h.into()),
            ));
        }
        if r.p(50) {
            let xys: Vec<u32> = (0..1 + r.to(4))
                .flat_map(|_| {
                    [
                        r.to(w.into()) as u32,
                        r.to(h.into()) as u32,
                        [1, 3, 5][r.to(3) as usize],
                    ]
                })
                .collect();
            d.set(dr_doc_with_color_samplers(d.0, xys.as_ptr(), xys.len() / 3));
        }
        if r.p(50) {
            let (a, b) = (shape(r, w.into(), h.into()), shape(r, w.into(), h.into()));
            let list = text(&format!(
                r#"{{"paths":[{{"kind":"work","name":"Work Path","subpaths":{a}}},{{"kind":"saved","name":"P 1","subpaths":{b}}}]}}"#
            ));
            tried(&mut d, |d, error| {
                dr_doc_with_paths_json(d, list.as_ptr(), error)
            });
        }
        if r.p(50) {
            let (k, subpaths) = (r.to(n as u64) as usize, shape(r, w.into(), h.into()));
            let one = text(&format!(r#"{{"subpaths":{subpaths}}}"#));
            tried(&mut d, |d, error| {
                dr_doc_set_vector_mask(d, k, one.as_ptr(), ptr::null(), error)
            });
        }
        for name in &NAMES[..r.to(3) as usize] {
            let save = text(&format!(
                r#"{{"op":"layer_comp","action":"save","name":"C{name}","comment":"é","visibility":true,"position":true,"appearance":true}}"#
            ));
            tried(&mut d, |d, error| {
                dr_doc_edit_layer_comps(d, save.as_ptr(), error)
            });
        }
        let xmp = b"<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'/></x:xmpmeta>";
        let exif = b"MM\0\x2a\0\0\0\x08\0\x01\x01\x31\0\x02\0\0\0\x04abc\0\0\0\0\0";
        let iptc = b"\x1c\x02\x05\0\x03abc";
        let packets: [(_, &[u8]); 3] = [
            (MetadataKind::Exif, exif),
            (MetadataKind::Xmp, xmp),
            (MetadataKind::Iptc, iptc),
        ];
        for (kind, bytes) in packets {
            if r.p(40) {
                tried(&mut d, |d, error| {
                    dr_doc_set_metadata(d, kind as i32, bytes.as_ptr(), bytes.len(), error)
                });
            }
        }
        if r.p(50) {
            let (x, y) = (r.r(1.0, 600.0) as f32, r.r(1.0, 600.0) as f32);
            tried(&mut d, |d, error| dr_doc_set_resolution(d, x, y, error));
        }
        for k in 0..n {
            if r.p(25) {
                d.set(dr_doc_with_layer_locks(d.0, k, r.to(8) as u32));
            }
        }
    }
    d
}
