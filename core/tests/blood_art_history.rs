//! The Art History Brush's kernel in `blood/art_history_stroke.blood` against the Rust it replaced
//! (`common/art_history_stroke_oracle.rs`), bit for bit: every stroke's start, path, colour, alpha and order, the
//! heading a tensor names in binary64, the plans' bounds, and the painted samples in straight colour and in ink with
//! their refusal, checkpoints, reports and cancels.

use doctored_core::blood::probe::blend::{
    blend_kind, composite_source_frozen, composite_source_into, lum, BlendMode,
};
use doctored_core::blood::probe::composite::cmyk::{over_mode, over_mode_frozen};
use doctored_core::blood::probe::composite::lab_blend_kind8;
use doctored_core::blood::probe_edges::{self as live, ArtRequest, Landing, Luma, Rect, Stroke};
use doctored_core::brush_coverage::BrushRequest;
use serde_json::json;

use crate::art_history_stroke_oracle::{self as oracle, ArtHistoryRequest, ArtSamples, ArtStyle};
use crate::brush_coverage_oracle;
use crate::kernel_parity::same_run;
use crate::random_bits::{bit, bit64, bits, bits64, Random};

/// In [0, 1), 53 bits.
fn unit(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

const STYLES: [(ArtStyle, &str); 10] = [
    (ArtStyle::TightShort, "tight_short"),
    (ArtStyle::TightMedium, "tight_medium"),
    (ArtStyle::TightLong, "tight_long"),
    (ArtStyle::LooseMedium, "loose_medium"),
    (ArtStyle::LooseLong, "loose_long"),
    (ArtStyle::Dab, "dab"),
    (ArtStyle::TightCurl, "tight_curl"),
    (ArtStyle::TightCurlLong, "tight_curl_long"),
    (ArtStyle::LooseCurl, "loose_curl"),
    (ArtStyle::LooseCurlLong, "loose_curl_long"),
];

/// The two states over their rects, for the oracle.
struct States<'a, const C: usize> {
    source: (Rect, &'a [[f32; C]]),
    current: (Rect, &'a [[f32; C]]),
    luma: Luma,
}

fn at<const C: usize>(
    ((rx, ry, rw, rh), samples): (Rect, &[[f32; C]]),
    x: i64,
    y: i64,
) -> Option<[f32; C]> {
    let (dx, dy) = (x - rx, y - ry);
    let inside = dx >= 0 && dy >= 0 && dx < i64::from(rw) && dy < i64::from(rh);
    inside.then(|| samples[dy as usize * rw as usize + dx as usize])
}

/// The three modes' luminances as their adapters had them (`rgb_luma`, `ink_luma` and `lab_luma`).
fn luma_of<const C: usize>(luma: Luma, p: [f32; C]) -> f64 {
    let alpha = f64::from(p[C - 1]);
    match luma {
        Luma::Rgb => f64::from(lum([p[0], p[1], p[2]])) * alpha,
        Luma::Ink => {
            let paper = 1. - p[3];
            let rgb = [
                (1. - p[0]) * paper,
                (1. - p[1]) * paper,
                (1. - p[2]) * paper,
            ];
            f64::from(lum(rgb)) * alpha
        }
        Luma::Lab => f64::from(p[0]) * alpha,
    }
}

impl<const C: usize> ArtSamples<C> for States<'_, C> {
    fn source(&self, x: i64, y: i64) -> Option<[f32; C]> {
        at(self.source, x, y)
    }
    fn current(&self, x: i64, y: i64) -> Option<[f32; C]> {
        at(self.current, x, y)
    }
    fn source_luma(&self, x: i64, y: i64) -> Option<f64> {
        self.source(x, y).map(|p| luma_of(self.luma, p))
    }
}

/// A part of a layer: waves along any direction, hard bars, a ridge, noise or one color, of 8- or 16-bit codes, with an
/// alpha that is whole, a cutout's, a ramp or any.
fn part<const C: usize>(random: &mut Random, (w, h): (u32, u32)) -> Vec<[f32; C]> {
    let kind = random.below(6);
    let alpha = random.below(5);
    let codes = [255.0, 65535.0][random.below(2)];
    let turn = unit(random) * std::f64::consts::TAU;
    let turn = if random.below(4) == 0 {
        (turn * 2.0).floor() * 0.5
    } else {
        turn
    };
    let period = 3.0 + unit(random) * 60.0;
    let inks: [[f64; C]; 2] = std::array::from_fn(|_| std::array::from_fn(|_| unit(random)));
    let (cx, cy) = (unit(random) * f64::from(w), unit(random) * f64::from(h));
    let mut out = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (f64::from(x) - cx, f64::from(y) - cy);
            let along = dx * turn.cos() + dy * turn.sin();
            let share = match kind {
                0 => 0.5 + 0.5 * (along / period).sin(),
                1 => f64::from(u8::from(along.rem_euclid(period) < period / 2.0)),
                2 => (1.0 - along.abs() / period).max(0.0),
                3 => unit(random),
                4 => (dx.hypot(dy) / period).fract(),
                _ => 0.0,
            };
            let mut p: [f32; C] = std::array::from_fn(|c| {
                let v = inks[0][c] + (inks[1][c] - inks[0][c]) * share;
                (v * codes).round() as f32 / codes as f32
            });
            p[C - 1] = match alpha {
                0 | 1 => 1.0,
                2 => f32::from(u8::from(dx.hypot(dy) < period)),
                3 => (f64::from(x) / f64::from(w) * codes).round() as f32 / codes as f32,
                _ => p[C - 1],
            };
            out.push(p);
        }
    }
    out
}

/// A drag's dabs about a rect: evenly along a line, on one spot, or anywhere; some of no size or no opacity.
fn dabs(random: &mut Random, (rx, ry, rw, rh): Rect) -> Vec<f64> {
    let mut place = || {
        [
            rx as f64 + (unit(random) * 1.4 - 0.2) * f64::from(rw),
            ry as f64 + (unit(random) * 1.4 - 0.2) * f64::from(rh),
        ]
    };
    let (from, to) = (place(), place());
    let count = random.below(9);
    let size = [0.3, 1.0, 4.0, 17.5, 40.0, unit(random) * 60.0][random.below(6)];
    let kind = random.below(4);
    let mut out = Vec::new();
    for k in 0..count {
        let t = k as f64 / count as f64;
        let mut p = [
            from[0] + (to[0] - from[0]) * t,
            from[1] + (to[1] - from[1]) * t,
        ];
        match kind {
            0 => p = from.map(f64::floor),
            1 => {
                p[0] = rx as f64 + unit(random) * f64::from(rw);
                p[1] = ry as f64 + unit(random) * f64::from(rh);
            }
            _ => {}
        }
        let d = match random.below(12) {
            0 => 0.0,
            1 => size * unit(random),
            _ => size,
        };
        let opacity = match random.below(8) {
            0 => 0.0,
            1 => unit(random),
            _ => 1.0,
        };
        out.extend([p[0], p[1], d, opacity]);
    }
    out
}

struct Ask {
    live: ArtRequest,
    oracle: ArtHistoryRequest,
    name: String,
}

fn ask(random: &mut Random) -> Ask {
    let (style, name) = STYLES[random.below(10)];
    let area = [0.0, 20.0, 50.0, 500.0, (unit(random) * 200.0).round()][random.below(5)];
    let tolerance = [0.0, 0.0, 5.0, 100.0, unit(random) * 60.0][random.below(5)];
    let opacity = [1.0, 0.5, unit(random), 0.0][random.below(8).min(3)];
    let opacity = if opacity == 0.0 && random.below(4) > 0 {
        1.0
    } else {
        opacity
    };
    let seed = random.next() as u32;
    let live = live::art_request(name, area, tolerance, opacity, seed).expect("a valid request");
    let oracle = ArtHistoryRequest {
        style,
        area,
        tolerance,
        opacity,
        seed: u64::from(seed),
    };
    let name = format!("{name} area {area} tolerance {tolerance} opacity {opacity} seed {seed}");
    Ask { live, oracle, name }
}

/// A stroke's bits.
fn stroke_bits<const C: usize>(
    color: [f32; C],
    alpha: f32,
    dabs: &[[f64; 4]],
) -> ([u32; C], u32, Vec<[u64; 4]>) {
    let dabs = dabs.iter().map(|&d| bits64(d)).collect();
    (bits(color), bit(alpha), dabs)
}

/// One random click's strokes on both sides; answers how many, and how many turned.
fn strokes_match<const C: usize>(random: &mut Random, luma: Luma, case: usize) -> (usize, usize) {
    let mut rect = || {
        let far = [0, 0, 3000][random.below(3)];
        (
            far - random.below(20) as i64,
            far + random.below(20) as i64,
            1 + random.below(90) as u32,
            1 + random.below(90) as u32,
        )
    };
    let source_rect = rect();
    let current_rect = if random.below(3) == 0 {
        (0, 0, 0, 0)
    } else {
        source_rect
    };
    let source = part::<C>(random, (source_rect.2, source_rect.3));
    let current = match random.below(4) {
        0 => source.clone(),
        _ => part::<C>(random, (source_rect.2, source_rect.3)),
    };
    let current = &current[..current_rect.2 as usize * current_rect.3 as usize];
    let ask = ask(random);
    let dabs = dabs(random, source_rect);
    let case = format!("case {case}: {} over {source_rect:?}, {dabs:?}", ask.name);
    let states = States {
        source: (source_rect, &source),
        current: (current_rect, current),
        luma,
    };
    let want = oracle::generate(&ask.oracle, &dabs, &states).unwrap();
    let got = ask
        .live
        .generate(&dabs, states.source, states.current, luma)
        .unwrap();
    assert_eq!(got.len(), want.len(), "{case}: strokes");
    for (n, (got, want)) in got.iter().zip(&want).enumerate() {
        assert_eq!(
            stroke_bits(got.0, got.1, &got.2),
            stroke_bits(want.color, want.alpha, &want.dabs),
            "{case}: stroke {n}"
        );
    }
    let bound = oracle::dab_bound(&ask.oracle, &dabs);
    assert_eq!(ask.live.dab_bound(&dabs), bound, "{case}");
    assert!(want.iter().map(|s| s.dabs.len() as u64).sum::<u64>() <= bound);
    let reach = oracle::reach(&ask.oracle, &dabs);
    assert_eq!(bit64(ask.live.reach(&dabs)), bit64(reach), "{case}");
    let turned = want.iter().filter(|s| s.dabs.len() > 2).count();
    (want.len(), turned)
}

#[test]
fn every_stroke_starts_turns_and_ends_the_same() {
    let mut random = Random(1310);
    let (mut strokes, mut turned) = ([0; 3], 0);
    for case in 0..9000 {
        let (count, paths) = match case % 3 {
            0 => strokes_match::<4>(&mut random, Luma::Rgb, case),
            1 => strokes_match::<4>(&mut random, Luma::Lab, case),
            _ => strokes_match::<5>(&mut random, Luma::Ink, case),
        };
        strokes[case % 3] += count;
        turned += paths;
    }
    assert!(
        strokes.iter().all(|&n| n > 10_000) && turned > 20_000,
        "{strokes:?} {turned}"
    );
    assert_eq!(bit64(ArtRequest::max_length()), bit64(oracle::max_length()));
}

#[test]
fn the_heading_a_tensor_names_matches() {
    let mut random = Random(1311);
    let (mut named, mut flat) = (0, 0);
    for case in 0..3000 {
        let rect = (
            -4,
            7,
            1 + random.below(70) as u32,
            1 + random.below(70) as u32,
        );
        let ink = random.below(3) == 0;
        let (four, five) = if ink {
            (Vec::new(), part::<5>(&mut random, (rect.2, rect.3)))
        } else {
            (part::<4>(&mut random, (rect.2, rect.3)), Vec::new())
        };
        let luma = [Luma::Rgb, Luma::Lab][random.below(2)];
        for _ in 0..24 {
            let x = rect.0 as f64 + (unit(&mut random) * 1.2 - 0.1) * f64::from(rect.2);
            let y = rect.1 as f64 + (unit(&mut random) * 1.2 - 0.1) * f64::from(rect.3);
            let d = [0.5, 2.0, 9.0, unit(&mut random) * 120.0][random.below(4)];
            let (got, want) = if ink {
                let states = States {
                    source: (rect, &five),
                    current: (rect, &five),
                    luma: Luma::Ink,
                };
                (
                    live::art_direction(rect, &five, Luma::Ink, [x, y], d),
                    oracle::iso_luma_direction(&states, x, y, d),
                )
            } else {
                let states = States {
                    source: (rect, &four),
                    current: (rect, &four),
                    luma,
                };
                (
                    live::art_direction(rect, &four, luma, [x, y], d),
                    oracle::iso_luma_direction(&states, x, y, d),
                )
            };
            assert_eq!(
                got.map(bit64),
                want.map(bit64),
                "case {case}: {rect:?} ({x}, {y}) {d}"
            );
            named += u32::from(want.is_some());
            flat += u32::from(want.is_none());
        }
    }
    assert!(named > 25_000 && flat > 5_000, "{named} {flat}");
}

/// A brush both sides parse.
fn brush(random: &mut Random) -> (BrushRequest, brush_coverage_oracle::BrushRequest, String) {
    let hardness = [1.0, 0.0, unit(random)][random.below(3)];
    let roundness = [1.0, 0.2 + unit(random) * 0.8][random.below(2)];
    let angle = (unit(random) * 360.0 - 180.0).round();
    let pixel = random.below(6) == 0;
    let text = json!({
        "version": 1,
        "hardness": hardness,
        "roundness": if pixel { 1.0 } else { roundness },
        "angle_degrees": if pixel { 0.0 } else { angle },
        "pixel": pixel,
        "aliased": false,
    })
    .to_string();
    let live = BrushRequest::parse(&text).expect("the live brush");
    let oracle = brush_coverage_oracle::BrushRequest::parse(&text).expect("the oracle's brush");
    (live, oracle, text)
}

/// Strokes about a rect, some off it, some of an alpha that shows nothing.
fn strokes<const C: usize>(random: &mut Random, rect: Rect) -> Vec<Stroke<C>> {
    (0..random.below(7))
        .map(|_| {
            let color = std::array::from_fn(|_| random.component().clamp(0.0, 1.0));
            let color = color.map(|v: f32| if v.is_nan() { 0.5 } else { v });
            let alpha = [1.0, 0.5, random.unit(), 1e-30][random.below(4)];
            let dabs = dabs(random, rect);
            (color, alpha, dabs.as_chunks::<4>().0.to_vec())
        })
        .collect()
}

fn oracle_strokes<const C: usize>(strokes: &[Stroke<C>]) -> Vec<oracle::ArtStroke<C>> {
    let stroke = |(color, alpha, dabs): &Stroke<C>| oracle::ArtStroke {
        color: *color,
        alpha: *alpha,
        dabs: dabs.clone(),
    };
    strokes.iter().map(stroke).collect()
}

/// A selection over a canvas `width` wide: none, bytes or words.
struct Selection {
    bytes: Vec<u8>,
    words: Vec<u16>,
    width: usize,
}

impl Selection {
    fn new(random: &mut Random, rect: Rect) -> Selection {
        let width = (rect.0 + i64::from(rect.2)) as usize + random.below(9);
        let n = width * (rect.1 + i64::from(rect.3)) as usize;
        let mut value = || [0, u16::MAX, random.next() as u16][random.below(3)];
        let words: Vec<u16> = (0..n).map(|_| value()).collect();
        let bytes = words.iter().map(|&v| (v >> 8) as u8).collect();
        match random.below(3) {
            0 => Selection {
                bytes: Vec::new(),
                words: Vec::new(),
                width,
            },
            1 => Selection {
                bytes,
                words: Vec::new(),
                width,
            },
            _ => Selection {
                bytes: Vec::new(),
                words,
                width,
            },
        }
    }

    /// The adapters' two gates.
    fn gate(&self, x: i64, y: i64) -> f32 {
        let i = y as usize * self.width + x as usize;
        if !self.bytes.is_empty() {
            f32::from(self.bytes[i]) / 255.
        } else if !self.words.is_empty() {
            (f64::from(self.words[i]) / 65535.) as f32
        } else {
            1.
        }
    }

    fn landing(&self, frozen: bool) -> Landing<'_> {
        Landing {
            bytes: &self.bytes,
            words: &self.words,
            width: self.width,
            frozen,
        }
    }
}

const MODES: [i32; 7] = [0, 6, 7, 23, 24, 25, 26];

#[test]
fn the_painted_samples_match() {
    let mut random = Random(1312);
    let (mut touched, mut missed) = (0, 0);
    for case in 0..1500 {
        let rect = (
            random.below(12) as i64,
            random.below(12) as i64,
            1 + random.below(60) as u32,
            1 + random.below(60) as u32,
        );
        let (brush, oracle_brush, text) = brush(&mut random);
        let selection = Selection::new(&mut random, rect);
        let frozen = random.below(3) == 0;
        let code = MODES[random.below(7)];
        let mode = BlendMode::from_c(code).unwrap();
        let landing = selection.landing(frozen);
        let gate = |x: i64, y: i64| selection.gate(x, y);
        let case = format!("case {case}: mode {code} frozen {frozen} {rect:?} {text}");
        let answer = if random.below(2) == 0 {
            let strokes = strokes::<4>(&mut random, rect);
            let pixels = part::<4>(&mut random, (rect.2, rect.3));
            let kind = if random.below(3) == 0 {
                lab_blend_kind8(mode)
            } else {
                blend_kind(mode)
            };
            same_run(
                &mut random,
                &case,
                |control| {
                    let mut out = pixels.clone();
                    let any =
                        live::art_paint(&strokes, &brush, rect, &mut out, landing, kind, control)?;
                    Ok((any, out.into_iter().map(bits).collect::<Vec<_>>()))
                },
                |job| {
                    let mut out = pixels.clone();
                    let composite = |px: &mut [f32; 4], c: [f32; 4], alpha: f32, xy: (i64, i64)| {
                        let cs = [c[0], c[1], c[2]];
                        if frozen {
                            composite_source_frozen(px, cs, alpha, kind, xy);
                        } else {
                            let px = std::slice::from_mut(px);
                            composite_source_into(px, 0, cs, alpha, kind, xy);
                        }
                    };
                    let strokes = oracle_strokes(&strokes);
                    let brush = &oracle_brush;
                    let any = oracle::paint(&strokes, brush, rect, &mut out, gate, composite, job)?;
                    Ok((any, out.into_iter().map(bits).collect()))
                },
            )
            .map(|(any, _)| any)
        } else {
            let strokes = strokes::<5>(&mut random, rect);
            let pixels = part::<5>(&mut random, (rect.2, rect.3));
            same_run(
                &mut random,
                &case,
                |control| {
                    let mut out = pixels.clone();
                    let any = live::art_paint_ink(
                        &strokes, &brush, rect, &mut out, landing, mode, control,
                    )?;
                    Ok((any, out.into_iter().map(bits).collect::<Vec<_>>()))
                },
                |job| {
                    let mut out = pixels.clone();
                    let composite = |px: &mut [f32; 5], c: [f32; 5], alpha: f32, xy: (i64, i64)| {
                        let src = [c[0], c[1], c[2], c[3]];
                        if frozen {
                            over_mode_frozen(px, src, alpha, mode, xy);
                        } else {
                            over_mode(px, src, alpha, mode, xy);
                        }
                    };
                    let strokes = oracle_strokes(&strokes);
                    let brush = &oracle_brush;
                    let any = oracle::paint(&strokes, brush, rect, &mut out, gate, composite, job)?;
                    Ok((any, out.into_iter().map(bits).collect()))
                },
            )
            .map(|(any, _)| any)
        };
        match answer {
            Some(true) => touched += 1,
            Some(false) => missed += 1,
            None => panic!("{case}: refused"),
        }
    }
    assert!(touched > 800 && missed > 50, "{touched} {missed}");
}

#[test]
fn work_past_the_limit_is_refused_before_anything_is_painted() {
    let mut random = Random(1313);
    let rect = (0, 0, 400, 300);
    let text = r#"{"version":1,"hardness":0.0,"roundness":1.0,"angle_degrees":0.0,"pixel":false}"#;
    let brush = BrushRequest::parse(text).unwrap();
    let oracle_brush = brush_coverage_oracle::BrushRequest::parse(text).unwrap();
    // Whole-canvas dabs of 120,000 units each: the limit is 2 billion, a dab before it and on it.
    for (dabs, refused) in [(16_667, true), (16_666, false)] {
        let stroke: Stroke<4> = ([0.5; 4], 0.0, vec![[200.0, 150.0, 9000.0, 1.0]; dabs]);
        let (first, second) = (stroke.2.len() / 3, stroke.2.len() - stroke.2.len() / 3);
        let split = |n: usize| (stroke.0, stroke.1, stroke.2[..n].to_vec());
        let strokes = [split(first), split(second)];
        let work: u64 = strokes
            .iter()
            .flat_map(|s| &s.2)
            .map(|d| oracle_brush.dab_work((400, 300), d))
            .sum();
        assert_eq!(work > brush_coverage_oracle::MAX_BRUSH_WORK, refused);
        if !refused {
            continue;
        }
        let none = Selection {
            bytes: Vec::new(),
            words: Vec::new(),
            width: 400,
        };
        let kind = blend_kind(BlendMode::Normal);
        let answer = same_run(
            &mut random,
            "the limit",
            |control| {
                let mut out = vec![[0.0; 4]; 120_000];
                let landing = none.landing(false);
                live::art_paint(&strokes, &brush, rect, &mut out, landing, kind, control)
            },
            |job| {
                let mut out = vec![[0.0; 4]; 120_000];
                let strokes = oracle_strokes(&strokes);
                let composite = |_: &mut [f32; 4], _: [f32; 4], _: f32, _: (i64, i64)| {};
                let gate = |_: i64, _: i64| 1.0;
                oracle::paint(
                    &strokes,
                    &oracle_brush,
                    rect,
                    &mut out,
                    gate,
                    composite,
                    job,
                )
            },
        );
        assert_eq!(answer, None);
    }
}
