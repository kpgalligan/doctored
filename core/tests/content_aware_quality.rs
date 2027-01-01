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
//!   row repeating the one above;
//! * a hole in a fine texture, which came back as a smooth block: a sign over
//!   a band of stems, and periodic stripes, which never failed and are the
//!   guard beside it;
//! * a source mask's excluded strip, which a level seeded from a coarser one
//!   must not be able to see;
//! * a line that crosses the hole, met on both sides: a straight edge and a
//!   plank seam, which came back broken while the coarsest level started
//!   from the onion peel (`inpaint_exemplar`).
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
//! * **The sign.** `V`, the mean 5 × 5 local variance 6 px or more inside the
//!   hole, and `G`, the mean central-difference gradient within 2 px of its
//!   outline, each against the same measure of the pixels the hole hides. The
//!   stems cross the whole width, so what is hidden is the ring's own mix of
//!   textures, and a fill can be held to it. A smooth block has a low `V`; a
//!   seam raises `G`.
//! * **The stripes.** The lag at which each hole row's autocovariance peaks,
//!   and the rows' mean standard deviation against the hidden picture's.
//! * **Lines.** In each row across the hole, where the line is found over a
//!   fixed `x` range (an edge at the largest step between 3 px means, a seam
//!   at the darkest 3 px mean) against where the hidden picture puts it; and
//!   for the planks `H`, the hole's mean |L − its 3 × 3 box mean| 4 px or more
//!   inside the hole over the same measure 4 to 20 px outside its box.
//!
//! # Bounds (declared before the first run)
//!
//! * Streaks: `A ≥ 0.6·A_ref` and `E ≤ max(0.05, 2·E_ref)`; the hole's
//!   alpha full; every sample outside the hole bit-identical.
//! * The sign: `0.5·V_truth ≤ V ≤ 1.5·V_truth` and `G ≤ 1.15·G_truth`, and
//!   the scene itself must have `0.5 ≤ V_truth / V_ring ≤ 2`, the ring being
//!   6 to 30 px outside the hole.
//! * The stripes: the peak at lag 8 in at least 90 % of the hole's rows, over
//!   lags 4 to 12, and a deviation of at least half the truth's.
//! * The excluded strip: the same samples whatever its colour.
//! * Lines: the line within 3 px of the hidden one in at least 90 % of the
//!   rows, after the locator has found the hidden picture's own line in every
//!   row (the edge within 1 px of where it is drawn, the seam inside its
//!   4 px); for the planks also `0.6 ≤ H ≤ 1.4`.

use std::ffi::CString;
use std::ops::RangeInclusive;
use std::ptr;

use doctored_core::doc::DrDocument;
use doctored_core::ffi_content_aware::dr_doc_content_aware_fill_edit;
use doctored_core::ffi_precision_edit::dr_precision_doc_edit;
use doctored_core::icc::IccProfile;
use doctored_core::metadata::{Metadata, Resolution};
use doctored_core::pixels::RgbaImage;
use doctored_core::precision_document::PrecisionDocument;
use doctored_core::precision_image::{PrecisionImage, REFERENCE_WORKING_BYTES};
use serde_json::{json, Value};

use crate::common::{fill_request, layer_bytes, mask_of, take_err_string};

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

fn hash2(x: u32, y: u32) -> u32 {
    hash(x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663))
}

/// Per-pixel noise of `n` codes (odd), centred on 0.
fn grain(x: u32, y: u32, n: u32) -> i32 {
    (hash2(x, y) % n) as i32 - (n / 2) as i32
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
                .as_chunks::<4>()
                .0
                .iter()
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

// --------------------------------------------------------- fine texture --

/// An opaque picture whose pixels under the hole are known.
struct Scene {
    name: &'static str,
    dims: (u32, u32),
    truth: fn(u32, u32) -> [u8; 3],
    hole: fn(u32, u32) -> bool,
}

impl Scene {
    fn mask(&self) -> Vec<u8> {
        mask_of(self.dims.0, self.dims.1, self.hole)
    }

    /// The picture with its hole painted flat 240, which is what the fill is
    /// given.
    fn punched(&self) -> Vec<[u8; 4]> {
        self.pixels(|x, y| {
            if (self.hole)(x, y) {
                [240; 3]
            } else {
                (self.truth)(x, y)
            }
        })
    }

    fn pixels(&self, colour: impl Fn(u32, u32) -> [u8; 3]) -> Vec<[u8; 4]> {
        let (w, h) = self.dims;
        (0..w * h)
            .map(|i| {
                let [r, g, b] = colour(i % w, i / w);
                [r, g, b, 255]
            })
            .collect()
    }

    /// The luminance of the picture before its hole was painted.
    fn truth_luminance(&self) -> Vec<f64> {
        let samples: Vec<[u16; 4]> = self
            .pixels(self.truth)
            .iter()
            .map(|p| p.map(u16::from))
            .collect();
        luminance(&samples, Depth::Byte)
    }

    /// The fill request: the hole's box, the automatic ring, seed 0, in place.
    fn request(&self, mask: &[u8]) -> Value {
        let text = fill_request(0, mask, self.dims, (0, 0), false);
        let mut request: Value = serde_json::from_slice(text.as_bytes()).unwrap();
        request["output"] = json!("layer");
        request
    }

    /// The fill at `depth`, every sample outside the hole asserted to be the
    /// picture's own.
    fn filled(&self, depth: Depth) -> Vec<[u16; 4]> {
        let (pixels, mask) = (self.punched(), self.mask());
        let out = fill_at(depth, self.dims, &pixels, &mask, &self.request(&mask));
        for (i, (after, before)) in out.iter().zip(&pixels).enumerate() {
            if mask[i] == 0 {
                assert_eq!(
                    *after,
                    before.map(|v| u16::from(v) * depth.scale()),
                    "{} {depth:?}: pixel {i} outside the hole",
                    self.name
                );
            }
        }
        out
    }

    /// Holds the fill to `verdict` at both depths. `verdict` takes luminance
    /// and answers the measures it took and whether they pass; the picture's
    /// own pixels must pass it first, or the bound asks for something the
    /// scene does not have.
    fn hold(&self, verdict: impl Fn(&[f64]) -> (String, bool)) {
        let (measures, passes) = verdict(&self.truth_luminance());
        println!("{} truth: {measures}", self.name);
        assert!(passes, "{}'s own pixels fail: {measures}", self.name);
        let mut failures = Vec::new();
        for depth in DEPTHS {
            let (measures, passes) = verdict(&luminance(&self.filled(depth), depth));
            println!("{} {depth:?}: {measures}", self.name);
            if !passes {
                failures.push(format!("{depth:?}: {measures}"));
            }
        }
        assert!(failures.is_empty(), "{}: {failures:#?}", self.name);
    }
}

/// The mean of `value` over the pixels `select` keeps, all at least `pad`
/// pixels inside a `w × h` plane.
fn mean_over(
    (w, h): (usize, usize),
    pad: usize,
    select: impl Fn(usize, usize) -> bool,
    value: impl Fn(usize, usize) -> f64,
) -> f64 {
    let (mut total, mut n) = (0.0, 0.0);
    for y in pad..h - pad {
        for x in pad..w - pad {
            if select(x, y) {
                total += value(x, y);
                n += 1.0;
            }
        }
    }
    assert!(n > 0.0, "an empty region");
    total / n
}

/// `V`'s term: the 5 × 5 box variance around `(x, y)`.
fn local_variance(lum: &[f64], w: usize, x: usize, y: usize) -> f64 {
    let (mut sum, mut squares) = (0.0, 0.0);
    for j in y - 2..=y + 2 {
        for v in &lum[j * w + x - 2..=j * w + x + 2] {
            sum += v;
            squares += v * v;
        }
    }
    let mean = sum / 25.0;
    squares / 25.0 - mean * mean
}

/// `G`'s term: the central-difference gradient magnitude at `(x, y)`.
fn gradient(lum: &[f64], w: usize, x: usize, y: usize) -> f64 {
    let gx = (lum[y * w + x + 1] - lum[y * w + x - 1]) / 2.0;
    let gy = (lum[(y + 1) * w + x] - lum[(y - 1) * w + x]) / 2.0;
    gx.hypot(gy)
}

/// The share of `rows` for which `keep` holds.
fn share(rows: RangeInclusive<usize>, keep: impl Fn(usize) -> bool) -> f64 {
    let n = rows.clone().count() as f64;
    rows.filter(|y| keep(*y)).count() as f64 / n
}

/// The `x` of `columns` with the largest `score`, the first of equals.
fn argmax(columns: std::ops::Range<usize>, score: impl Fn(usize) -> f64) -> usize {
    let (mut best, mut at) = (f64::NEG_INFINITY, columns.start);
    for x in columns {
        let value = score(x);
        if value > best {
            (best, at) = (value, x);
        }
    }
    at
}

/// The sign's two capsules, `[ax, ay, bx, by, radius]`: the face and the post.
const CAPSULES: [[f64; 5]; 2] = [
    [180.0, 140.0, 180.0, 190.0, 62.0],
    [186.0, 200.0, 187.0, 360.0, 15.0],
];

/// The signed distance from pixel `(x, y)`'s centre to the sign: each
/// capsule's segment distance minus its radius, the nearer of the two;
/// negative inside.
fn sign_distance(x: usize, y: usize) -> f64 {
    let (x, y) = (x as f64 + 0.5, y as f64 + 0.5);
    CAPSULES
        .iter()
        .map(|[ax, ay, bx, by, radius]| {
            let (px, py) = (x - ax, y - ay);
            let (dx, dy) = (bx - ax, by - ay);
            let t = ((px * dx + py * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            (px - t * dx).hypot(py - t * dy) - radius
        })
        .fold(f64::INFINITY, f64::min)
}

/// Sky, a band of 2 × 12 px stems, light and dark, across the whole width,
/// and a grainy dune under it.
fn stems(x: u32, y: u32) -> [u8; 3] {
    let shade = |base: [i32; 3], g: i32| base.map(|v| (v + g).clamp(0, 255) as u8);
    if y < 50 {
        [(188 + y / 8) as u8, 208, 232]
    } else if !(130..330).contains(&y) {
        shade([214, 206, 190], grain(x, y, 13))
    } else if hash2(x / 2, y / 12).is_multiple_of(3) {
        shade([60, 48, 36], grain(x, y, 17))
    } else {
        shade([150, 128, 96], grain(x, y, 17))
    }
}

#[test]
fn a_sign_over_stems_keeps_their_texture() {
    let scene = Scene {
        name: "sign over stems",
        dims: (380, 480),
        truth: stems,
        hole: |x, y| sign_distance(x as usize, y as usize) <= 0.0,
    };
    let size = (380, 480);
    let interior = |x, y| sign_distance(x, y) <= -6.0;
    let outline = |x, y| sign_distance(x, y).abs() <= 2.0;
    let ring = |x, y| {
        let d = sign_distance(x, y);
        d > 6.0 && d <= 30.0
    };
    let truth = scene.truth_luminance();
    let v_truth = mean_over(size, 2, interior, |x, y| {
        local_variance(&truth, size.0, x, y)
    });
    let v_band = mean_over(size, 2, ring, |x, y| local_variance(&truth, size.0, x, y));
    let g_truth = mean_over(size, 1, outline, |x, y| gradient(&truth, size.0, x, y));
    println!("sign over stems: V_truth {v_truth:.2}, V_band {v_band:.2}, G_outline {g_truth:.3}");
    assert!(
        (0.5..=2.0).contains(&(v_truth / v_band)),
        "the hidden pixels are not the ring's own mix"
    );
    scene.hold(|lum| {
        let v = mean_over(size, 2, interior, |x, y| local_variance(lum, size.0, x, y));
        let g = mean_over(size, 1, outline, |x, y| gradient(lum, size.0, x, y));
        (
            format!(
                "V_hole {v:.2} ({:.3} of V_truth), G_outline {g:.3} ({:.3} of the truth's)",
                v / v_truth,
                g / g_truth
            ),
            (0.5 * v_truth..=1.5 * v_truth).contains(&v) && g <= 1.15 * g_truth,
        )
    });
}

/// The autocovariance of `row` at `lag`, over the pairs the row holds.
fn covariance(row: &[f64], lag: usize) -> f64 {
    let mean = row.iter().sum::<f64>() / row.len() as f64;
    let pairs = row.iter().zip(&row[lag..]);
    pairs.map(|(a, b)| (a - mean) * (b - mean)).sum::<f64>() / (row.len() - lag) as f64
}

#[test]
fn stripes_keep_their_period() {
    let scene = Scene {
        name: "stripes",
        dims: (240, 240),
        truth: |x, y| {
            let base = if x % 8 < 4 { 70 } else { 170 };
            [(base + grain(x, y, 13)) as u8; 3]
        },
        hole: |x, y| (88..152).contains(&x) && (88..152).contains(&y),
    };
    let deviation = |lum: &[f64]| {
        (88..152)
            .map(|y| covariance(&lum[y * 240 + 88..y * 240 + 152], 0).sqrt())
            .sum::<f64>()
            / 64.0
    };
    let contrast = deviation(&scene.truth_luminance());
    scene.hold(|lum| {
        let found = share(88..=151, |y| {
            let row = &lum[y * 240 + 88..y * 240 + 152];
            argmax(4..13, |lag| covariance(row, lag)) == 8
        });
        let kept = deviation(lum) / contrast;
        (
            format!(
                "{:.1} % of rows at period 8, contrast {kept:.3} of the truth's",
                found * 100.0
            ),
            found >= 0.9 && kept >= 0.5,
        )
    });
}

/// An excluded pixel stays out of the choice of sources at every seeded
/// level. The excluded strip lies inside the sampling ring and 26 px from the
/// hole, farther than any target patch reaches at the coarsest level, so its
/// colour can only act through the blurred colours a level is entered in
/// (`patchmatch::coarse_band`). Two pictures that differ in nothing but that
/// colour must fill with the same samples.
#[test]
fn excluded_pixels_never_steer_a_seeded_level() {
    let dims = (240u32, 240u32);
    let hole = |x: u32, y: u32| (90..150).contains(&x) && (90..150).contains(&y);
    let excluded = |x: u32, y: u32| (176..184).contains(&x) && (90..150).contains(&y);
    let mask = mask_of(dims.0, dims.1, hole);
    let text = fill_request(0, &mask, dims, (0, 0), false);
    let mut request: Value = serde_json::from_slice(text.as_bytes()).unwrap();
    request["output"] = json!("layer");
    request["source_mask"] = json!({"version":1,"initial":"all","operations":[
        {"op":"exclude_rect","x":176,"y":90,"width":8,"height":60}]});
    let mut steered = Vec::new();
    for depth in DEPTHS {
        let filled = |strip: u8| -> Vec<[u16; 4]> {
            let pixels: Vec<[u8; 4]> = (0..dims.0 * dims.1)
                .map(|i| {
                    let (x, y) = (i % dims.0, i / dims.0);
                    let v = match (hole(x, y), excluded(x, y)) {
                        (true, _) => 240,
                        (_, true) => strip,
                        _ => octaves(x, y),
                    };
                    [v, v, v, 255]
                })
                .collect();
            let out = fill_at(depth, dims, &pixels, &mask, &request);
            let inside = out.iter().zip(&mask).filter(|(_, m)| **m > 0);
            inside.map(|(p, _)| *p).collect()
        };
        let (dark, light) = (filled(0), filled(255));
        let moved = dark.iter().zip(&light).filter(|(a, b)| a != b).count();
        let total = dark.len();
        println!("excluded strip {depth:?}: {moved} of {total} hole pixels moved");
        if moved > 0 {
            steered.push(format!("{depth:?}: {moved} of {total}"));
        }
    }
    assert!(
        steered.is_empty(),
        "the excluded strip steered the fill: {steered:?}"
    );
}

// --------------------------------------------------- lines across a hole --

/// How a line is found in one row.
#[derive(Clone, Copy)]
enum Kind {
    /// An edge: the largest |mean of the 3 px from `x` − mean of the 3 px
    /// before it|.
    Step,
    /// A dark seam: the darkest mean of the 3 px centred on `x`.
    Dark,
}

/// A line that runs top to bottom through a hole: the rows it is measured
/// in, the `x` range it is looked for in, and how far from the hidden
/// picture's own position it may be found.
struct Line {
    kind: Kind,
    rows: RangeInclusive<usize>,
    search: RangeInclusive<usize>,
    tolerance: usize,
}

/// Where `kind` finds the line in row `y` of a `w`-wide plane over `search`,
/// the first of equals. A position whose window leaves the plane is passed.
fn locate(lum: &[f64], w: usize, kind: Kind, y: usize, search: &RangeInclusive<usize>) -> usize {
    let mean = |from: i64| -> Option<f64> {
        let mut sum = 0.0;
        for x in from..from + 3 {
            if x < 0 || x >= w as i64 {
                return None;
            }
            sum += lum[y * w + x as usize];
        }
        Some(sum / 3.0)
    };
    let mut best = (f64::NEG_INFINITY, *search.start());
    for x in search.clone() {
        let at = x as i64;
        let score = match kind {
            Kind::Step => match (mean(at), mean(at - 3)) {
                (Some(after), Some(before)) => (after - before).abs(),
                _ => continue,
            },
            Kind::Dark => match mean(at - 1) {
                Some(m) => -m,
                None => continue,
            },
        };
        if score > best.0 {
            best = (score, x);
        }
    }
    best.1
}

/// The share of `line`'s rows in which `filled` places the line within its
/// tolerance of where `truth` does.
fn line_share(filled: &[f64], truth: &[f64], w: usize, line: &Line) -> f64 {
    let hits = line
        .rows
        .clone()
        .filter(|&y| {
            let found = locate(filled, w, line.kind, y, &line.search);
            found.abs_diff(locate(truth, w, line.kind, y, &line.search)) <= line.tolerance
        })
        .count();
    hits as f64 / line.rows.clone().count() as f64
}

/// A straight edge between two flat greys, 14° off vertical, through a
/// 90 px square hole: a line met on both sides of the hole. The coarsest
/// level's onion peel used to place it within a coarse pixel at best, and
/// the finer levels kept that, so it came back broken.
#[test]
fn a_straight_edge_continues_across_a_hole() {
    let scene = Scene {
        name: "edge",
        dims: (240, 240),
        truth: |x, y| {
            let edge = 120.0 + (f64::from(y) - 120.0) / 4.0;
            let base = if f64::from(x) < edge { 60 } else { 200 };
            [(base + grain(x, y, 13)) as u8; 3]
        },
        hole: |x, y| (75..165).contains(&x) && (75..165).contains(&y),
    };
    let line = Line {
        kind: Kind::Step,
        rows: 81..=158,
        search: 78..=162,
        tolerance: 3,
    };
    let truth = scene.truth_luminance();
    for y in line.rows.clone() {
        let edge = (120.0 + (y as f64 - 120.0) / 4.0).ceil() as usize;
        let found = locate(&truth, 240, line.kind, y, &line.search);
        assert!(
            found.abs_diff(edge) <= 1,
            "the locator finds the hidden edge of row {y} at {found}, not {edge}"
        );
    }
    scene.hold(|lum| {
        let share = line_share(lum, &truth, 240, &line);
        (
            format!(
                "{:.1} % of rows within 3 px of the hidden edge",
                share * 100.0
            ),
            share >= 0.9,
        )
    });
}

/// Value noise on a lattice 3 px across and 40 px down, bilinear: a plank's
/// grain.
fn plank_noise(x: u32, y: u32) -> f64 {
    let (fx, fy) = (f64::from(x) / 3.0, f64::from(y) / 40.0);
    let (ix, iy) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - ix, fy - iy);
    let lattice =
        |i: f64, j: f64| f64::from(hash2(i as u32 + 1000, j as u32 + 2000) & 0xffff) / 65535.0;
    let top = lattice(ix, iy) * (1.0 - tx) + lattice(ix + 1.0, iy) * tx;
    let bottom = lattice(ix, iy + 1.0) * (1.0 - tx) + lattice(ix + 1.0, iy + 1.0) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// `H`'s term: the mean |L − its 3 × 3 box mean| over the pixels `keep`
/// selects, at least a pixel inside a `w × h` plane.
fn detail(lum: &[f64], (w, h): (usize, usize), keep: impl Fn(usize, usize) -> bool) -> f64 {
    let (mut total, mut n) = (0.0, 0.0);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            if !keep(x, y) {
                continue;
            }
            let mut sum = 0.0;
            for dy in 0..3 {
                for dx in 0..3 {
                    sum += lum[(y + dy - 1) * w + x + dx - 1];
                }
            }
            total += (lum[y * w + x] - sum / 9.0).abs();
            n += 1.0;
        }
    }
    total / n
}

/// A dark seam 4 px wide between two planks of grain, through a 120 px
/// square hole: the line must continue, and the hole must keep the grain
/// (`H`, its detail over the ring's, within 0.6 to 1.4) rather than smear it.
#[test]
fn a_plank_seam_continues_across_a_hole() {
    let scene = Scene {
        name: "plank seam",
        dims: (360, 300),
        truth: |x, y| {
            if (178..182).contains(&x) {
                [(40 + grain(x, y, 13)) as u8; 3]
            } else {
                let v = 150.0 + 70.0 * (plank_noise(x, y) - 0.5) + f64::from(grain(x, y, 13));
                [v.round().clamp(0.0, 255.0) as u8; 3]
            }
        },
        hole: |x, y| (120..240).contains(&x) && (90..210).contains(&y),
    };
    let line = Line {
        kind: Kind::Dark,
        rows: 96..=203,
        search: 121..=238,
        tolerance: 3,
    };
    let size = (360, 300);
    let inside = |x: usize, y: usize| (124..236).contains(&x) && (94..206).contains(&y);
    let ring = |x: usize, y: usize| {
        let dx = if x < 120 {
            120 - x
        } else {
            x.saturating_sub(239)
        };
        let dy = if y < 90 {
            90 - y
        } else {
            y.saturating_sub(209)
        };
        (4..=20).contains(&dx.max(dy))
    };
    let truth = scene.truth_luminance();
    for y in line.rows.clone() {
        let found = locate(&truth, 360, line.kind, y, &line.search);
        assert!(
            (178..=181).contains(&found),
            "the locator finds the hidden seam of row {y} at {found}"
        );
    }
    scene.hold(|lum| {
        let share = line_share(lum, &truth, 360, &line);
        let ratio = detail(lum, size, inside) / detail(lum, size, ring);
        (
            format!(
                "seam in {:.1} % of rows within 3 px of the hidden one, H {ratio:.3}",
                share * 100.0
            ),
            share >= 0.9 && (0.6..=1.4).contains(&ratio),
        )
    });
}
