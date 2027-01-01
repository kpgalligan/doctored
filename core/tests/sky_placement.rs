//! Sky Replacement's placement rule through the FFI: the offset the core
//! places the sky at keeps the placed sky over the canvas's top and sides at
//! every Scale (`sky_harmonize::clamp_offset`), so the sheet's drag, MCP and a
//! replayed Action agree, and `dr_sky_clamp_offset`, the rule's export.
//!
//! # The oracles
//!
//! Every scene has full coverage, Fade Edge 0, Lighting 0 and Color
//! Adjustment 0, so the new layer is the placed sky itself. The sky is a
//! linear ramp, whose bilinear read with clamped edges at a sky position `t`
//! (pixel centres at half-integers) is `step·clamp(t − 0.5, 0, n − 1)`: the
//! ramp itself. `s = max(W/sw, H/sh)·scale/100` canvas pixels per sky pixel;
//! the sky's top centre lands at `(W/2 + fx·W, fy·H)` for the offset the core
//! places at, which is the oracle's input: the unclamped offset where the
//! rule leaves it, else the clamped one written in each case.
//!
//! # Bounds, declared before the first run
//!
//! * ±1 code at 8 and 16 bits (one rounding each side).
//! * `dr_sky_clamp_offset`: exact against the closed form below.
#![allow(clippy::needless_range_loop)]

use doctored_core::ffi_sky::dr_sky_clamp_offset;
use doctored_core::pixels::{Rgba, RgbaImage};
use serde_json::json;

use crate::sky_replacement::{build, replace, two_band, unit_layer, Depth, FORE, H, OLD, W};

/// Every pixel of the new layer against the ramp's read at `origin`, the
/// canvas point the sky's top centre lands on. `vertical` ramps run down the
/// rows (code = `step`·row), else across the columns (code = `step`·column).
fn check(
    sky: &RgbaImage,
    step: f64,
    vertical: bool,
    scale: f64,
    offset: [f64; 2],
    origin: [f64; 2],
) {
    let (sw, sh) = (f64::from(sky.width()), f64::from(sky.height()));
    let s = (f64::from(W) / sw).max(f64::from(H) / sh) * scale / 100.0;
    let p = json!({"fade_edge": 0, "lighting": 0, "color_adjustment": 0, "scale": scale,
                   "offset": offset, "output": "duplicate_layer"});
    let coverage = vec![65535u16; (W * H) as usize];
    for depth in [Depth::Byte, Depth::Sixteen] {
        let doc = build(depth, W, H, &[two_band(W, H, OLD, FORE)]);
        let out = replace(&doc, 0, sky, &coverage, &p).unwrap();
        let pixels = unit_layer(&out, 1);
        for y in 0..H {
            for x in 0..W {
                let want = if vertical {
                    let v = (f64::from(y) + 0.5 - origin[1]) / s;
                    step * (v - 0.5).clamp(0.0, sh - 1.0)
                } else {
                    let u = (f64::from(x) + 0.5 - origin[0]) / s + sw / 2.0;
                    step * (u - 0.5).clamp(0.0, sw - 1.0)
                } / 255.0;
                let got = pixels[(y * W + x) as usize][0];
                let codes = (got - want).abs() * depth.max();
                assert!(
                    codes <= 1.0 + 1e-6,
                    "{depth:?} scale {scale} offset {offset:?} at ({x}, {y}): got {got}, want {want} \
                     ({codes} codes)"
                );
            }
        }
    }
}

/// The canvas point the sky's top centre lands on for offset `f`.
fn origin(f: [f64; 2]) -> [f64; 2] {
    [
        f64::from(W) / 2.0 + f[0] * f64::from(W),
        f[1] * f64::from(H),
    ]
}

#[test]
fn a_downward_offset_stops_at_the_canvas_top() {
    // 64×16 rows of code 16·row on the 64×48 canvas: s = 3 at Scale 100, so a
    // band above the sky's top row would repeat code 0 over several rows.
    let sky = RgbaImage::from_fn(64, 16, |_, y| Rgba([(16 * y) as u8, 0, 0, 255]));
    for (scale, fy) in [(100.0, 0.15), (150.0, 0.12)] {
        check(&sky, 16.0, true, scale, [0.0, fy], origin([0.0, 0.0]));
    }
    // An upward offset is placed as given.
    check(&sky, 16.0, true, 100.0, [0.0, -0.2], origin([0.0, -0.2]));
}

#[test]
fn a_sideways_offset_keeps_the_sides_outside_the_canvas() {
    // 64×64 columns of code 4·column on the 64×48 canvas: s = scale/100, so
    // r = |64·s − 64|/128 is 0.25 at Scale 150 (outside) and at 50 (the sky
    // narrower than the canvas, kept inside), and 0 at Scale 100.
    let sky = RgbaImage::from_fn(64, 64, |x, _| Rgba([(4 * x) as u8, 0, 0, 255]));
    for (scale, placed) in [(150.0, 0.25), (50.0, 0.25), (100.0, 0.0)] {
        check(&sky, 4.0, false, scale, [0.4, 0.0], origin([placed, 0.0]));
    }
}

/// The rule's closed form: `s = max(W/sw, H/sh)·scale/100`, `r = min(1,
/// |sw·s − W|/(2W))`, `x` within `±r`, `y` within `−1…0`.
fn closed_form(canvas: (u32, u32), sky: (u32, u32), scale: f64, offset: [f64; 2]) -> [f64; 2] {
    let (w, h) = (f64::from(canvas.0), f64::from(canvas.1));
    let (sw, sh) = (f64::from(sky.0), f64::from(sky.1));
    let s = (w / sw).max(h / sh) * scale / 100.0;
    let r = ((sw * s - w).abs() / (2.0 * w)).min(1.0);
    [offset[0].clamp(-r, r), offset[1].clamp(-1.0, 0.0)]
}

#[test]
fn the_export_is_the_rule_and_refuses_bad_inputs() {
    let canvases = [(64, 48), (320, 240), (2048, 1366), (1, 1)];
    let skies = [(64, 16), (600, 300), (3000, 1140), (100, 400), (1, 1)];
    let scales = [25.0, 50.0, 100.0, 150.0, 400.0];
    let offsets = [
        [0.0, 0.0],
        [0.9, 0.3],
        [-0.9, -0.2],
        [0.1, -1.0],
        [-1.0, 1.0],
        [5.0, -3.0],
    ];
    for canvas in canvases {
        for sky in skies {
            for scale in scales {
                for offset in offsets {
                    let mut got = [f64::NAN; 2];
                    let ok = unsafe {
                        dr_sky_clamp_offset(
                            canvas.0,
                            canvas.1,
                            sky.0,
                            sky.1,
                            scale,
                            offset[0],
                            offset[1],
                            got.as_mut_ptr(),
                        )
                    };
                    assert!(ok, "{canvas:?} {sky:?} {scale} {offset:?}");
                    assert_eq!(
                        got,
                        closed_form(canvas, sky, scale, offset),
                        "{canvas:?} {sky:?} {scale} {offset:?}"
                    );
                }
            }
        }
    }
    // The sheet's synthetic case: a 600×300 sky on a 320×240 canvas.
    let clamp = |scale: f64, x: f64, y: f64| {
        let mut got = [0.0; 2];
        assert!(unsafe { dr_sky_clamp_offset(320, 240, 600, 300, scale, x, y, got.as_mut_ptr()) });
        got
    };
    assert_eq!(clamp(100.0, 0.9, 0.3), [0.25, 0.0]);
    assert_eq!(clamp(200.0, 1.15, -0.2), [1.0, -0.2]);
    // Refusals write nothing.
    let mut untouched = [3.0; 2];
    for (canvas, sky, scale, offset) in [
        ((0, 48), (64, 16), 100.0, [0.0, 0.0]),
        ((64, 48), (64, 0), 100.0, [0.0, 0.0]),
        ((64, 48), (64, 16), -1.0, [0.0, 0.0]),
        ((64, 48), (64, 16), f64::INFINITY, [0.0, 0.0]),
        ((64, 48), (64, 16), 100.0, [f64::NAN, 0.0]),
        ((64, 48), (64, 16), 100.0, [0.0, f64::NEG_INFINITY]),
    ] {
        let ok = unsafe {
            dr_sky_clamp_offset(
                canvas.0,
                canvas.1,
                sky.0,
                sky.1,
                scale,
                offset[0],
                offset[1],
                untouched.as_mut_ptr(),
            )
        };
        assert!(!ok, "{canvas:?} {sky:?} {scale} {offset:?}");
    }
    assert_eq!(untouched, [3.0; 2]);
}
