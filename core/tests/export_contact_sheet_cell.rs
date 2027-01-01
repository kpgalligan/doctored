//! `dr_contact_sheet_cell`: one contact-sheet cell reduced as the compose
//! reduces it, so a host can hold a file's cell instead of the file.
//!
//! The oracle is the compose itself over the full-size sources: a sheet of
//! reduced cells must be byte for byte the sheet of their sources, for every
//! filter and with and without a caption strip. The fitted sizes are the
//! never-upscale rule restated here (aspect kept, rounded, at most the cell),
//! and a uniform source must reduce to exactly its own colour. No golden images.

use crate::common;
use common::take_err_string;

use doctored_core::doc::DrDocument;
use doctored_core::ffi::{dr_image_free, dr_image_height, dr_image_pixels_rgba, dr_image_width};
use doctored_core::ffi_doc::dr_doc_free;
use doctored_core::ffi_export::{dr_contact_sheet_cell, dr_contact_sheet_compose};
use doctored_core::ffi_jobs::{dr_job_control_cancel, dr_job_control_create, dr_job_control_free};
use doctored_core::icc::IccProfile;
use doctored_core::job_control::DrJobControl;
use doctored_core::pixels::{Rgba, RgbaImage};

use std::ffi::{c_char, CString};
use std::ptr;

// --------------------------------------------------------------- plumbing --

/// A reduced cell, freed with `dr_doc_free` when dropped.
struct Cell(*mut DrDocument);

impl Cell {
    fn document(&self) -> &DrDocument {
        unsafe { &*self.0 }
    }
}

impl Drop for Cell {
    fn drop(&mut self) {
        unsafe { dr_doc_free(self.0) };
    }
}

fn reduce(
    request: &str,
    source: &DrDocument,
    control: *const DrJobControl,
) -> Result<Cell, String> {
    let json = CString::new(request).expect("request");
    let mut err: *mut c_char = ptr::null_mut();
    let cell = unsafe { dr_contact_sheet_cell(json.as_ptr(), source, control, &mut err) };
    if cell.is_null() {
        return Err(take_err_string(err));
    }
    Ok(Cell(cell))
}

/// The composed sheet's `(width, height, straight RGBA8 bytes)`.
fn compose(request: &str, sources: &[&DrDocument]) -> (u32, u32, Vec<u8>) {
    let json = CString::new(request).expect("request");
    let pointers: Vec<*const DrDocument> =
        sources.iter().map(|d| *d as *const DrDocument).collect();
    let mut err: *mut c_char = ptr::null_mut();
    let image = unsafe {
        dr_contact_sheet_compose(
            json.as_ptr(),
            pointers.as_ptr(),
            ptr::null(),
            pointers.len(),
            ptr::null(),
            &mut err,
        )
    };
    assert!(!image.is_null(), "compose: {}", take_err_string(err));
    let (w, h) = unsafe { (dr_image_width(image), dr_image_height(image)) };
    let pixels = unsafe { dr_image_pixels_rgba(image) };
    assert!(!pixels.is_null());
    let bytes = unsafe { std::slice::from_raw_parts(pixels, (w * h * 4) as usize) }.to_vec();
    unsafe { dr_image_free(image) };
    (w, h, bytes)
}

/// A busy, non-separable pattern, so every filter has detail to reduce and a
/// misplaced or reconverted pixel shows.
fn pattern(w: u32, h: u32, alpha: impl Fn(u32, u32) -> u8) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        Rgba([
            ((x * 7 + y * 3) % 256) as u8,
            (((x * 5) ^ (y * 11)) % 256) as u8,
            ((x + y * 2) % 256) as u8,
            alpha(x, y),
        ])
    })
}

fn opaque(w: u32, h: u32) -> DrDocument {
    DrDocument::from_pixels(pattern(w, h, |_, _| 255))
}

/// Display P3 numbers, so the compose converts them to sRGB.
fn display_p3(w: u32, h: u32) -> DrDocument {
    let mut document = opaque(w, h);
    document.profile = IccProfile::display_p3();
    document
}

/// An opaque pattern under a half-opacity layer whose alpha ramps across x,
/// so the cell is a real flatten of two layers.
fn two_layers(side: u32) -> DrDocument {
    let ramp = RgbaImage::from_fn(side, side, |x, _| {
        Rgba([200, 30, 90, (x * 255 / (side - 1)) as u8])
    });
    opaque(side, side)
        .adding_image_layer(0, ramp, "Ramp")
        .expect("ramp layer")
        .with_layer_opacity(1, 0.5)
        .expect("opacity")
}

/// A source smaller than the cell with partial alpha everywhere, so the cell
/// is placed unresampled and its transparency reaches the background.
fn small_translucent() -> DrDocument {
    DrDocument::from_pixels(pattern(20, 10, |x, y| ((x * 13 + y * 7) % 256) as u8))
}

const FILTERS: [&str; 4] = ["lanczos3", "nearest", "bilinear", "catmull-rom"];

// ------------------------------------------------------------------ tests --

#[test]
fn a_reduced_cell_composes_the_sheet_its_source_composes() {
    let sources = [
        opaque(400, 300),
        display_p3(600, 200),
        two_layers(300),
        small_translucent(),
    ];
    for filter in FILTERS {
        for caption_height in [0, 12] {
            let request = format!(r#"{{"filter":"{filter}","caption_height":{caption_height}}}"#);
            let cells: Vec<Cell> = sources
                .iter()
                .map(|source| reduce(&request, source, ptr::null()).expect("cell"))
                .collect();
            let from_sources = compose(&request, &sources.iter().collect::<Vec<_>>());
            let from_cells = compose(
                &request,
                &cells.iter().map(Cell::document).collect::<Vec<_>>(),
            );
            assert_eq!(
                (from_cells.0, from_cells.1),
                (from_sources.0, from_sources.1),
                "{request}"
            );
            assert!(
                from_cells.2 == from_sources.2,
                "{request}: the sheet of reduced cells differs from the sheet of their sources"
            );
        }
    }
}

#[test]
fn a_cell_is_its_fit_and_never_an_upscale() {
    let cases: [(&str, DrDocument, (u32, u32)); 4] = [
        ("{}", opaque(400, 300), (256, 192)),
        ("{}", display_p3(600, 200), (256, 85)),
        ("{}", small_translucent(), (20, 10)),
        (
            r#"{"cell_width":40,"cell_height":30}"#,
            two_layers(300),
            (30, 30),
        ),
    ];
    for (request, source, expected) in cases {
        let cell = reduce(request, &source, ptr::null()).expect("cell");
        let document = cell.document();
        assert_eq!((document.width, document.height), expected, "{request}");
        assert_eq!(document.layers.len(), 1, "{request}: one layer");
        assert!(document.profile.describes_srgb(), "{request}: sRGB");
    }
}

#[test]
fn a_uniform_source_reduces_to_its_colour() {
    let colour = [37, 140, 201, 255];
    let source = DrDocument::from_pixels(RgbaImage::from_pixel(900, 500, Rgba(colour)));
    let cell = reduce(r#"{"filter":"nearest"}"#, &source, ptr::null()).expect("cell");
    let document = cell.document();
    assert_eq!((document.width, document.height), (256, 142));
    let flat = document.flattened().expect("flatten");
    assert!(flat.pixels().all(|pixel| pixel.0 == colour));
}

#[test]
fn a_cancelled_control_or_a_bad_request_refuses_the_cell() {
    let source = opaque(400, 300);

    let control = unsafe { dr_job_control_create() };
    assert!(!control.is_null());
    unsafe { dr_job_control_cancel(control) };
    let refusal = reduce("{}", &source, control)
        .err()
        .expect("a cancelled cell");
    assert!(refusal.contains("cancel"), "{refusal}");
    unsafe { dr_job_control_free(control) };

    let refusal = reduce(r#"{"bogus":1}"#, &source, ptr::null())
        .err()
        .expect("an unknown key");
    assert!(refusal.contains(r#"unknown key "bogus""#), "{refusal}");
}
