//! The Fit rule's pick of a developed master, through
//! `dr_precision_image_develop_pick` (#251).
//!
//! Oracle, written here and read off no implementation: along an axis
//! `extent` long at divisor `d`, output index `i`'s cell begins at
//! `begin = i·d`, ends at `end = min(begin + d, extent)`, and its centre is
//! `begin + (end − begin) / 2` (integer division). The pick's pixel (i, j) is
//! the source sample at (centre of column i, centre of row j), compared
//! exactly at the source's own storage. The pick shown at divisor 1 must equal
//! the source shown at divisor `d`, byte for byte, through the existing Fit
//! previews (`dr_precision_image_develop_preview` for u16,
//! `dr_precision_image_develop_preview_extended` for f32).
use doctored_core::ffi::{dr_image_height, dr_image_pixels_rgba, dr_image_width, dr_string_free};
use doctored_core::ffi_develop_inspect::{
    dr_precision_image_develop_pick, dr_precision_image_develop_preview,
    dr_precision_image_develop_preview_extended,
};
use doctored_core::icc::IccProfile;
use doctored_core::precision_image::{PrecisionImage, PrecisionStorage, REFERENCE_WORKING_BYTES};
use std::ffi::{c_char, CStr};
use std::ptr;
use std::sync::Arc;

const LIMIT: u64 = REFERENCE_WORKING_BYTES;

fn taken(error: *mut c_char) -> Option<String> {
    if error.is_null() {
        return None;
    }
    let text = unsafe { CStr::from_ptr(error) }
        .to_string_lossy()
        .into_owned();
    unsafe { dr_string_free(error) };
    Some(text)
}

/// The oracle's centre of cell `index` along an axis `extent` long.
fn centre(index: u32, extent: u32, divisor: u32) -> u32 {
    let begin = index * divisor;
    let end = (begin + divisor).min(extent);
    begin + (end - begin) / 2
}

/// One pick, or the refusal's text (a refusal publishes no image).
fn pick(image: &PrecisionImage, divisor: u32, limit: u64) -> Result<PrecisionImage, String> {
    let mut error = ptr::null_mut();
    let out = unsafe {
        dr_precision_image_develop_pick(image, divisor, limit, 0, ptr::null(), &mut error)
    };
    match taken(error) {
        Some(message) => {
            assert!(out.is_null(), "a refusal publishes no image");
            Err(message)
        }
        None => {
            assert!(!out.is_null());
            Ok(*unsafe { Box::from_raw(out) })
        }
    }
}

/// A `width` × `height` u16 image whose every sample is distinct.
fn distinct16(width: u32, height: u32) -> PrecisionImage {
    let pixels = (0..width * height)
        .map(|i| {
            let i = i as u16;
            [137 + i * 61, 257 + i * 53, 13 + i * 37, 65535 - i * 29]
        })
        .collect();
    PrecisionImage::from_rgba16(width, height, pixels, IccProfile::display_p3(), None).unwrap()
}

/// The byte Fit preview of the whole image at `divisor`, clipping 0.
fn preview(image: &PrecisionImage, divisor: u32) -> Vec<u8> {
    let (width, height) = image.dimensions();
    let mut error = ptr::null_mut();
    let result = unsafe {
        dr_precision_image_develop_preview(
            image,
            0,
            0,
            width,
            height,
            divisor,
            0,
            LIMIT,
            0,
            ptr::null(),
            &mut error,
        )
    };
    assert!(taken(error).is_none());
    assert!(!result.is_null());
    let result = unsafe { Box::from_raw(result) };
    let (w, h) = unsafe { (dr_image_width(&*result), dr_image_height(&*result)) };
    unsafe {
        std::slice::from_raw_parts(dr_image_pixels_rgba(&*result), w as usize * h as usize * 4)
    }
    .to_vec()
}

/// The extended Fit preview of the whole f32 image at `divisor`: bytes and peak.
fn extended(image: &PrecisionImage, divisor: u32) -> (Vec<u8>, f32) {
    let (width, height) = image.dimensions();
    let len = (width.div_ceil(divisor) * height.div_ceil(divisor)) as usize * 8;
    let mut out = vec![0xA5u8; len];
    let mut peak = 0f32;
    let mut error = ptr::null_mut();
    let ok = unsafe {
        dr_precision_image_develop_preview_extended(
            image,
            0,
            0,
            width,
            height,
            divisor,
            0,
            ptr::null(),
            out.as_mut_ptr(),
            out.len(),
            &mut peak,
            ptr::null_mut(),
            ptr::null_mut(),
            LIMIT,
            0,
            ptr::null(),
            &mut error,
        )
    };
    assert!(ok, "{:?}", taken(error));
    (out, peak)
}

#[test]
fn a_u16_pick_is_each_cells_centre_sample_with_the_profile_kept() {
    let source = distinct16(7, 5);
    for divisor in 1..=4 {
        let picked = pick(&source, divisor, LIMIT).unwrap();
        let (width, height) = (7u32.div_ceil(divisor), 5u32.div_ceil(divisor));
        assert_eq!(picked.dimensions(), (width, height), "divisor {divisor}");
        assert_eq!(picked.storage(), PrecisionStorage::Rgba16Unorm);
        assert!(Arc::ptr_eq(picked.profile(), source.profile()));
        let mut expected = Vec::new();
        for j in 0..height {
            for i in 0..width {
                let x = centre(i, 7, divisor);
                let y = centre(j, 5, divisor);
                expected.push(source.rgba16_at(x, y).unwrap());
            }
        }
        assert_eq!(picked.to_rgba16().unwrap(), expected, "divisor {divisor}");
    }
}

#[test]
fn the_u16_pick_shown_whole_is_the_sources_fit_preview_byte_for_byte() {
    for (width, height) in [(23, 17), (9, 31), (16, 12)] {
        let source = distinct16(width, height);
        for divisor in 1..=5 {
            let picked = pick(&source, divisor, LIMIT).unwrap();
            assert_eq!(
                preview(&picked, 1),
                preview(&source, divisor),
                "{width} × {height} at divisor {divisor}"
            );
        }
    }
}

#[test]
fn an_f32_pick_keeps_samples_beyond_white_and_below_zero_exactly() {
    const SAMPLES: [f32; 7] = [0.0, 0.25, 3.5, -0.25, 1.0, 0.75, 2.0];
    let (width, height) = (11u32, 9u32);
    let pixels = (0..width * height)
        .map(|i| {
            let i = i as usize;
            [
                SAMPLES[i % 7],
                SAMPLES[(i + 2) % 7],
                SAMPLES[(i * 3 + 1) % 7],
                if i.is_multiple_of(3) { 0.5 } else { 1.0 },
            ]
        })
        .collect();
    let source =
        PrecisionImage::from_rgba32_extended(width, height, pixels, IccProfile::srgb(), None)
            .unwrap();
    let samples = source.to_rgba32().unwrap();
    for divisor in 1..=4 {
        let picked = pick(&source, divisor, LIMIT).unwrap();
        let (w, h) = (width.div_ceil(divisor), height.div_ceil(divisor));
        assert_eq!(picked.dimensions(), (w, h));
        assert_eq!(picked.storage(), PrecisionStorage::Rgba32Float);
        assert!(Arc::ptr_eq(picked.profile(), source.profile()));
        let mut expected = Vec::new();
        for j in 0..h {
            for i in 0..w {
                let x = centre(i, width, divisor);
                let y = centre(j, height, divisor);
                expected.push(samples[(y * width + x) as usize]);
            }
        }
        let got = picked.to_rgba32().unwrap();
        let bits =
            |v: &[[f32; 4]]| -> Vec<u32> { v.iter().flatten().map(|s| s.to_bits()).collect() };
        assert_eq!(bits(&got), bits(&expected), "divisor {divisor}");
        let flat: Vec<f32> = got.iter().flat_map(|p| p[..3].to_vec()).collect();
        assert!(
            flat.contains(&3.5) && flat.contains(&-0.25),
            "divisor {divisor}"
        );
        assert_eq!(
            extended(&picked, 1),
            extended(&source, divisor),
            "divisor {divisor}"
        );
    }
}

/// The refusal's text of a pick that must refuse.
fn refused(image: &PrecisionImage, divisor: u32, limit: u64) -> String {
    match pick(image, divisor, limit) {
        Err(message) => message,
        Ok(_) => panic!("the pick at divisor {divisor} under {limit} bytes did not refuse"),
    }
}

#[test]
fn divisor_zero_a_side_past_1600_and_a_small_budget_refuse() {
    let source = distinct16(7, 5);
    let zero = refused(&source, 0, LIMIT);
    assert!(zero.contains("positive divisor"), "{zero}");
    let wide = PrecisionImage::from_rgba16(
        3201,
        1,
        vec![[1, 2, 3, 65535]; 3201],
        IccProfile::srgb(),
        None,
    )
    .unwrap();
    let side = refused(&wide, 2, LIMIT);
    assert!(side.contains("1600 pixels per side"), "{side}");
    assert!(pick(&wide, 3, LIMIT).is_ok(), "1067 pixels fit");
    let budget = refused(&source, 1, 4096);
    assert!(budget.contains("working limit"), "{budget}");
}
