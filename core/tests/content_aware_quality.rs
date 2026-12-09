//! Content-Aware Fill's texture oracles for shapes the shared kernel
//! (`inpaint_em`, `patchmatch`, `patchmatch_nnf`) once filled badly, through
//! the FFI at 8 bits (`dr_doc_content_aware_fill_edit`) and 16 bits
//! (`dr_precision_doc_edit`, codes and coverage ×257, measured on the
//! samples ÷257):
//!
//! * a hole whose box is the canvas, filled with `fill_transparent` as
//!   Auto-Blend's pad and Crop's fill are: one or two transparent strips
//!   joined by a resampled frame's 1 px anti-aliased edge, and a transparent
//!   border on all four sides. The strips came back as vertical streaks, each
//!   row repeating the one above.
//!
//! # The oracles
//!
//! Statistics of the scene's own texture, never a golden image. Every
//! measure is on luminance `L = (R + G + B) / 3`:
//!
//! * **Streaks.** `A`, the mean vertical |ΔL| (to the row above) over the
//!   mean horizontal |ΔL| (to the pixel on the left), and `E`, the share of
//!   pixels whose three stored samples equal the pixel above's, inside a
//!   strip and over an opaque reference block of the same texture. Streaks
//!   drive `A` toward 0 and `E` toward 1; an isotropic fill keeps both near
//!   the reference's.
//!
//! # Bounds (declared before the first run)
//!
//! * Streaks: `A ≥ 0.6·A_ref` and `E ≤ max(0.05, 2·E_ref)`; the hole's
//!   alpha full; every sample outside the hole bit-identical.

use std::ffi::CString;
use std::ops::RangeInclusive;
use std::ptr;

use doctored_core::doc::DrDocument;
use doctored_core::ffi_content_aware::dr_doc_content_aware_fill_edit;
use doctored_core::ffi_precision_edit::dr_precision_doc_edit;
use doctored_core::icc::IccProfile;
use doctored_core::metadata::{Metadata, Resolution};
use doctored_core::precision_document::PrecisionDocument;
use doctored_core::precision_image::{PrecisionImage, REFERENCE_WORKING_BYTES};
use image::RgbaImage;
use serde_json::{json, Value};

use crate::common::{layer_bytes, take_err_string};

#[derive(Clone, Copy, Debug)]
enum Depth {
    Byte,
    Sixteen,
}

const DEPTHS: [Depth; 2] = [Depth::Byte, Depth::Sixteen];

impl Depth {
    /// What one byte code is in this depth's stored samples.
    fn scale(self) -> u16 {
        match self {
            Depth::Byte => 1,
            Depth::Sixteen => 257,
        }
    }
}

fn hash(i: u32) -> u32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
    x ^= x >> 15;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^ (x >> 13)
}

/// Fills `pixels` (straight RGBA8, `w × h`, one layer) under `mask` with
/// `request` at `depth`, and returns the layer's stored samples at every
/// canvas pixel (byte codes, or 16-bit codes).
fn fill_at(
    depth: Depth,
    (w, h): (u32, u32),
    pixels: &[[u8; 4]],
    mask: &[u8],
    request: &Value,
) -> Vec<[u16; 4]> {
    let text = CString::new(request.to_string()).unwrap();
    let mut err = ptr::null_mut();
    match depth {
        Depth::Byte => {
            let raw: Vec<u8> = pixels.iter().flatten().copied().collect();
            let source = DrDocument::from_pixels(RgbaImage::from_raw(w, h, raw).unwrap());
            let out = unsafe {
                dr_doc_content_aware_fill_edit(
                    &source,
                    text.as_ptr(),
                    mask.as_ptr(),
                    ptr::null(),
                    &mut err,
                )
            };
            assert!(!out.is_null(), "{depth:?}: {}", take_err_string(err));
            let out = unsafe { Box::from_raw(out) };
            let bytes = layer_bytes(&out, 0);
            assert_eq!(bytes.len(), (w * h * 4) as usize, "a canvas-sized layer");
            bytes
                .chunks_exact(4)
                .map(|p| [p[0], p[1], p[2], p[3]].map(u16::from))
                .collect()
        }
        Depth::Sixteen => {
            let codes = pixels
                .iter()
                .map(|p| p.map(|v| u16::from(v) * 257))
                .collect();
            let image = PrecisionImage::from_rgba16(w, h, codes, IccProfile::srgb(), None).unwrap();
            let source =
                PrecisionDocument::from_image(image, Metadata::default(), Resolution::default())
                    .unwrap();
            let coverage: Vec<u16> = mask.iter().map(|v| u16::from(*v) * 257).collect();
            let out = unsafe {
                dr_precision_doc_edit(
                    &source,
                    text.as_ptr(),
                    coverage.as_ptr(),
                    coverage.len(),
                    REFERENCE_WORKING_BYTES,
                    0,
                    ptr::null(),
                    &mut err,
                )
            };
            assert!(!out.is_null(), "{depth:?}: {}", take_err_string(err));
            let out = unsafe { Box::from_raw(out) };
            let samples = out.layer_source(0).unwrap().to_rgba16().unwrap();
            assert_eq!(samples.len(), (w * h) as usize, "a canvas-sized layer");
            samples
        }
    }
}

/// Luminance in byte units from stored samples at `depth`.
fn luminance(samples: &[[u16; 4]], depth: Depth) -> Vec<f64> {
    let scale = f64::from(depth.scale());
    samples
        .iter()
        .map(|p| (f64::from(p[0]) + f64::from(p[1]) + f64::from(p[2])) / 3.0 / scale)
        .collect()
}

// --------------------------------------------------- frame-shaped holes --

/// Mean vertical |ΔL| (to the row above) over mean horizontal |ΔL| (to the
/// pixel on the left) over `rows × cols`.
fn step_ratio(
    lum: &[f64],
    w: usize,
    rows: &RangeInclusive<usize>,
    cols: &RangeInclusive<usize>,
) -> f64 {
    let (mut vertical, mut horizontal, mut n) = (0.0, 0.0, 0.0);
    for y in rows.clone() {
        for x in cols.clone() {
            let here = lum[y * w + x];
            vertical += (here - lum[(y - 1) * w + x]).abs();
            horizontal += (here - lum[y * w + x - 1]).abs();
            n += 1.0;
        }
    }
    (vertical / n) / (horizontal / n)
}

/// The share of pixels over `rows × cols` whose three stored colour samples
/// equal the pixel above's.
fn equal_above(
    samples: &[[u16; 4]],
    w: usize,
    rows: &RangeInclusive<usize>,
    cols: &RangeInclusive<usize>,
) -> f64 {
    let (mut equal, mut n) = (0.0, 0.0);
    for y in rows.clone() {
        for x in cols.clone() {
            if samples[y * w + x][..3] == samples[(y - 1) * w + x][..3] {
                equal += 1.0;
            }
            n += 1.0;
        }
    }
    equal / n
}

/// Multi-octave grey value noise (cells 64…4 px, weights 1/(octave + 1),
/// smoothstep interpolation, contrast 1.8): the texture of
/// `scripts/verify_v1_auto_blend.py`'s fill case, with its low frequencies.
fn octaves(x: u32, y: u32) -> u8 {
    let (mut total, mut weights) = (0.0, 0.0);
    for (octave, cell) in [64u32, 32, 16, 8, 4].iter().enumerate() {
        let weight = 1.0 / (octave as f64 + 1.0);
        let (sx, sy) = (
            (f64::from(x) + 0.5) / f64::from(*cell),
            (f64::from(y) + 0.5) / f64::from(*cell),
        );
        let (ix, iy) = (sx.floor(), sy.floor());
        let (tx, ty) = (sx - ix, sy - iy);
        let (ux, uy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
        let lattice = |i: f64, j: f64| {
            f64::from(hash((i as u32) * 7919 + (j as u32) * 104_729 + octave as u32 * 31) & 0xffff)
                / 65535.0
        };
        let top = lattice(ix, iy) + (lattice(ix + 1.0, iy) - lattice(ix, iy)) * ux;
        let bottom =
            lattice(ix, iy + 1.0) + (lattice(ix + 1.0, iy + 1.0) - lattice(ix, iy + 1.0)) * ux;
        total += weight * (top + (bottom - top) * uy);
        weights += weight;
    }
    (((total / weights - 0.5) * 1.8 + 0.5) * 255.0)
        .clamp(0.0, 255.0)
        .round() as u8
}

/// One block of a frame scene: the strip measured and the opaque rows of the
/// same columns it is held to.
struct Strip {
    name: &'static str,
    cols: RangeInclusive<usize>,
    hole: RangeInclusive<usize>,
    reference: RangeInclusive<usize>,
}

/// A canvas of [`octaves`] with the alpha `alpha(x, y)` gives each pixel, as
/// an alignment or a rotation leaves it. The hole is every pixel under full
/// alpha: Auto-Blend's coverage is the complement of the composite's alpha.
struct Frame {
    name: &'static str,
    dims: (u32, u32),
    alpha: fn(u32, u32) -> u8,
    strips: Vec<Strip>,
}

/// The three shapes whose hole's box is the canvas. The strips' 1 px edges
/// (alpha 100 along the bottom row, 120 up the right column) are what a
/// sub-pixel alignment leaves around a resampled frame; 481 × 241 is odd in
/// both axes, as that alignment's canvas is, so the reduction keeps each edge
/// line a coarse pixel of its own at every level.
fn frames() -> Vec<Frame> {
    vec![
        Frame {
            name: "one strip",
            dims: (480, 240),
            alpha: |x, y| {
                if x < 320 && y >= 200 {
                    0
                } else if y == 239 {
                    100
                } else if x == 479 {
                    120
                } else {
                    255
                }
            },
            strips: vec![Strip {
                name: "bottom",
                cols: 1..=318,
                hole: 203..=239,
                reference: 150..=197,
            }],
        },
        Frame {
            name: "two strips",
            dims: (481, 241),
            alpha: |x, y| {
                if (x < 320 && y >= 200) || (x >= 161 && y < 40) {
                    0
                } else if y == 240 {
                    100
                } else if x == 480 {
                    120
                } else {
                    255
                }
            },
            strips: vec![
                Strip {
                    name: "bottom",
                    cols: 1..=318,
                    hole: 203..=239,
                    reference: 150..=197,
                },
                Strip {
                    name: "top",
                    cols: 163..=478,
                    hole: 1..=36,
                    reference: 44..=91,
                },
            ],
        },
        Frame {
            name: "frame",
            dims: (480, 320),
            alpha: |x, y| {
                if (40..440).contains(&x) && (40..280).contains(&y) {
                    255
                } else {
                    0
                }
            },
            strips: vec![Strip {
                name: "bottom",
                cols: 60..=420,
                hole: 283..=319,
                reference: 232..=277,
            }],
        },
    ]
}

#[test]
fn a_frame_shaped_hole_fills_without_streaks() {
    let mut failures = Vec::new();
    for frame in frames() {
        let (w, h) = frame.dims;
        let pixels: Vec<[u8; 4]> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                match (frame.alpha)(x, y) {
                    0 => [0; 4],
                    alpha => {
                        let v = octaves(x, y);
                        [v, v, v, alpha]
                    }
                }
            })
            .collect();
        let mask: Vec<u8> = pixels.iter().map(|p| 255 - p[3]).collect();
        let request = json!({"op":"content_aware_fill","layer":0,"ring":0,"seed":0,
            "sample":"current","ignore_adjustments":false,"output":"layer",
            "x":0,"y":0,"width":w,"height":h,"fill_transparent":true});
        for depth in DEPTHS {
            let what = format!("{} {depth:?}", frame.name);
            let out = fill_at(depth, (w, h), &pixels, &mask, &request);
            let scale = depth.scale();
            for (i, (after, before)) in out.iter().zip(&pixels).enumerate() {
                let (x, y) = (i as u32 % w, i as u32 / w);
                if mask[i] > 0 {
                    assert_eq!(after[3], 255 * scale, "{what}: hole alpha at ({x}, {y})");
                } else {
                    assert_eq!(
                        *after,
                        before.map(|v| u16::from(v) * scale),
                        "{what}: ({x}, {y}) outside the hole"
                    );
                }
            }
            let lum = luminance(&out, depth);
            for strip in &frame.strips {
                let a = step_ratio(&lum, w as usize, &strip.hole, &strip.cols);
                let e = equal_above(&out, w as usize, &strip.hole, &strip.cols);
                let a_ref = step_ratio(&lum, w as usize, &strip.reference, &strip.cols);
                let e_ref = equal_above(&out, w as usize, &strip.reference, &strip.cols);
                let (a_bound, e_bound) = (0.6 * a_ref, 0.05f64.max(2.0 * e_ref));
                println!(
                    "{what}, {} strip: A {a:.3} (A_ref {a_ref:.3}, at least {a_bound:.3}), \
                     E {e:.4} (E_ref {e_ref:.4}, at most {e_bound:.4})",
                    strip.name
                );
                if a < a_bound || e > e_bound {
                    failures.push(format!(
                        "{what}, {} strip: A {a:.3} (at least {a_bound:.3}), \
                         E {e:.4} (at most {e_bound:.4})",
                        strip.name
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "streaks in a frame-shaped hole: {failures:#?}"
    );
}
