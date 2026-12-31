//! The CMYK document's adjustments and artwork in `blood/cmyk_adjust.blood`, `blood/cmyk_adjust_ink.blood` and
//! `blood/cmyk_artwork_render.blood`, with the drawn curves of `blood/adjust_curves.blood`, against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit.

use doctored_core::blood::probe_effects::{self as live, Fill, Op};
use serde_json::{json, Map, Value};

use crate::cmyk_adjust_ink_oracle::{
    self as native, InkGradientMap, InkMixer, InkReplaceColor, InkSelective, InkStop, InkThreshold,
    MapMethod,
};
use crate::cmyk_adjust_oracle::{CmykAdjustment, HueSaturation};
use crate::cmyk_artwork_render_oracle::{self as artwork, Component};
use crate::cmyk_style_row_oracle::InkSampler;
use crate::kernel_parity::{same_run, size};
use crate::random_bits::{bit, bits, Random, EDGES};
use crate::style_gradient_oracle::{fill_bound, GradientSampler};
use crate::{
    adjust_curve_maps_oracle as maps, adjust_curves_oracle as curves, adjust_hue_saturation_oracle,
    adjust_levels_oracle::LevelsStage, adjust_mix_oracle, style_shape_oracle as shapes,
};

fn parsed(op: &str, params: &Value) -> Op {
    let params: Map<String, Value> = params.as_object().cloned().unwrap_or_default();
    Op::parse(op, &params).unwrap_or_else(|e| panic!("{op} {params:?}: {e}"))
}

/// Inks to run an op on: codes of both depths, any unit ones, equal plates, the corners and what no document holds.
fn inks(random: &mut Random, count: usize) -> Vec<[f32; 4]> {
    (0..count)
        .map(|_| match random.below(8) {
            0 => random.components(),
            1 => [random.component(); 4],
            2 => std::array::from_fn(|_| [0.0, 1.0][random.below(2)]),
            3 | 4 => std::array::from_fn(|_| random.below(256) as f32 / 255.0),
            5 => {
                let same = random.unit();
                [same, same, same, random.unit()]
            }
            _ => std::array::from_fn(|_| random.unit()),
        })
        .collect()
}

/// `op` against `want` over a run of inks, one at a time and all at once.
fn same_op(random: &mut Random, case: &str, op: &Op, want: impl Fn([f32; 4], u32) -> [f32; 4]) {
    let depth = [8, 16][random.below(2)];
    let given = inks(random, 400);
    let mut run = given.clone();
    op.apply_run(&mut run, depth);
    for (ink, got) in given.iter().zip(run) {
        let want = bits(want(*ink, depth));
        assert_eq!(bits(got), want, "{case} on {ink:?} at {depth} bits");
        assert_eq!(bits(op.apply(*ink, depth)), want, "{case} on {ink:?} alone");
    }
}

/// A percent, a limit or any number of `lo..=hi`.
fn within(random: &mut Random, lo: f64, hi: f64) -> f64 {
    match random.below(6) {
        0 => [lo, hi][random.below(2)],
        1 => 0.0f64.clamp(lo, hi),
        2 | 3 => lo + (hi - lo) * (random.below(101) as f64 / 100.0),
        _ => lo + (hi - lo) * f64::from(random.unit()),
    }
}

#[test]
fn levels_on_ink_match() {
    let mut random = Random(3600);
    for round in 0..3000 {
        let mut stage = |plain: bool| -> [f64; 5] {
            if plain {
                return [0.0, 1.0, 1.0, 0.0, 1.0];
            }
            let black = within(&mut random, 0.0, 0.8);
            [
                black,
                (black + 0.01 + within(&mut random, 0.0, 1.0)).min(1.0),
                within(&mut random, 0.1, 10.0),
                within(&mut random, 0.0, 1.0),
                within(&mut random, 0.0, 1.0),
            ]
        };
        let stages: [[f64; 5]; 5] = std::array::from_fn(|i| stage(round >> i & 1 == 0));
        let object = |s: &[f64; 5]| {
            json!({"black": s[0], "white": s[1], "gamma": s[2], "output_black": s[3],
                "output_white": s[4]})
        };
        let mut params = object(&stages[0]);
        for (key, stage) in ["c", "m", "y", "k"].iter().zip(&stages[1..]) {
            params[*key] = object(stage);
        }
        let parse = |s: [f64; 5]| {
            let mut stage = LevelsStage::from_params(s).expect("a stage");
            stage.toe = None;
            stage
        };
        let [master, c, m, y, k] = stages.map(parse);
        let want = CmykAdjustment::Levels {
            master,
            inks: [c, m, y, k],
        };
        let op = parsed("levels", &params);
        assert_eq!(op.is_identity(), want.is_identity(), "{params}");
        same_op(&mut random, &params.to_string(), &op, |ink, bits| {
            want.apply(ink, bits)
        });
    }
}

#[test]
fn curves_on_ink_match() {
    let mut random = Random(3601);
    let keys = ["cmyk", "c", "m", "y", "k"];
    for round in 0..3000 {
        let mut points = || -> Vec<(f64, f64)> {
            let count = 2 + random.below(8);
            let diagonal = random.below(4) == 0;
            let mut xs: Vec<f64> = (0..count)
                .map(|_| within(&mut random, 0.0, 255.0))
                .collect();
            if diagonal {
                (xs[0], xs[1]) = (0.0, 255.0);
            }
            xs.sort_by(f64::total_cmp);
            xs.dedup();
            xs.iter()
                .map(|&x| {
                    (
                        x,
                        if diagonal {
                            x
                        } else {
                            within(&mut random, 0.0, 255.0)
                        },
                    )
                })
                .collect()
        };
        let mut given: [Option<Vec<(f64, f64)>>; 5] =
            std::array::from_fn(|i| (round >> i & 1 == 1).then(&mut points));
        for slot in &mut given {
            if slot.as_ref().is_some_and(|points| points.len() < 2) {
                *slot = None;
            }
        }
        let mut params = json!({});
        for (key, points) in keys.iter().zip(&given) {
            if let Some(points) = points {
                params[*key] = json!(points);
            }
        }
        let [master, c, m, y, k] = given.map(|points| points.map(|p| curves::Spline::new(&p)));
        let want = CmykAdjustment::Curves {
            master,
            inks: [c, m, y, k],
        };
        let op = parsed("curves", &params);
        assert_eq!(op.is_identity(), want.is_identity(), "{params}");
        same_op(&mut random, &params.to_string(), &op, |ink, bits| {
            want.apply(ink, bits)
        });
    }
}

fn map(random: &mut Random) -> [u8; 256] {
    match random.below(4) {
        0 => std::array::from_fn(|i| i as u8),
        1 => std::array::from_fn(|i| 255 - i as u8),
        2 => {
            let level = random.next() as u8;
            std::array::from_fn(|i| if i as u8 > level { 255 } else { 0 })
        }
        _ => std::array::from_fn(|_| random.next() as u8),
    }
}

#[test]
fn drawn_curves_on_ink_match() {
    let mut random = Random(3602);
    let keys = ["cmyk_map", "c_map", "m_map", "y_map", "k_map"];
    for round in 0..400 {
        let mut params = json!({});
        let mut given: Box<[[u8; 256]; 5]> = Box::new([std::array::from_fn(|i| i as u8); 5]);
        for (i, key) in keys.iter().enumerate() {
            if i == 0 || random.below(3) > 0 {
                given[i] = if round == 0 {
                    given[i]
                } else {
                    map(&mut random)
                };
                params[*key] = json!(given[i].to_vec());
            }
        }
        let stages: Vec<_> = (1..5)
            .map(|p| {
                let want = maps::composed_map_table(&given[0], &given[p]);
                assert_eq!(
                    live::composed_map_table(&given[0], &given[p]),
                    want,
                    "{round}"
                );
                want
            })
            .collect();
        for _ in 0..2000 {
            let v = random.component();
            let table = &stages[random.below(4)];
            let want = bit(maps::read_map_table(table, v));
            assert_eq!(bit(live::read_map_table(table, v)), want, "{v:?}");
        }
        let stages = stages.try_into().unwrap_or_else(|_| unreachable!());
        let want = CmykAdjustment::CurveMaps {
            maps: given,
            stages: Box::new(stages),
        };
        let op = parsed("curves", &params);
        assert_eq!(op.is_identity(), want.is_identity(), "{round}");
        same_op(&mut random, &format!("maps {round}"), &op, |ink, bits| {
            want.apply(ink, bits)
        });
    }
}

/// A Hue/Saturation's three master sliders, with its oracle's form.
fn sliders(random: &mut Random) -> ([f64; 3], adjust_hue_saturation_oracle::HueSaturation) {
    let master = [
        within(random, -180.0, 180.0),
        within(random, -1.0, 1.0),
        within(random, -1.0, 1.0),
    ];
    let plain = std::array::from_fn(|i| [0.0, 0.0, 0.0, 60.0 * i as f32, 15.0, 30.0]);
    let op =
        adjust_hue_saturation_oracle::HueSaturation::new(master.map(|v| v as f32), None, plain);
    (master, op)
}

#[test]
fn hue_saturation_on_ink_matches() {
    let mut random = Random(3603);
    let names = ["reds", "yellows", "greens", "cyans", "blues", "magentas"];
    for _ in 0..3000 {
        let master = [
            within(&mut random, -180.0, 180.0),
            within(&mut random, -1.0, 1.0),
            within(&mut random, -1.0, 1.0),
        ];
        let mut params = json!({"hue": master[0], "saturation": master[1], "lightness": master[2]});
        let colorizes = random.below(2) == 0;
        let colorize = [
            within(&mut random, 0.0, 359.0),
            within(&mut random, 0.0, 1.0),
            within(&mut random, -1.0, 1.0),
        ];
        if colorizes {
            params["colorize"] = json!(true);
            params["colorize_hue"] = json!(colorize[0]);
            params["colorize_saturation"] = json!(colorize[1]);
            params["colorize_lightness"] = json!(colorize[2]);
        }
        let mut bands: [[f32; 6]; 6] =
            std::array::from_fn(|i| [0.0, 0.0, 0.0, 60.0 * i as f32, 15.0, 30.0]);
        if random.below(2) == 0 {
            for (band, name) in bands.iter_mut().zip(names) {
                let edit = [
                    within(&mut random, -180.0, 180.0),
                    within(&mut random, -1.0, 1.0),
                    within(&mut random, -1.0, 1.0),
                ];
                params["bands"][name] =
                    json!({"hue": edit[0], "saturation": edit[1], "lightness": edit[2]});
                for (slot, v) in band.iter_mut().zip(edit) {
                    *slot = v as f32;
                }
            }
        }
        let colorize = colorizes.then(|| colorize.map(|v| v as f32));
        let want = CmykAdjustment::HueSaturation(HueSaturation {
            kernel: adjust_hue_saturation_oracle::HueSaturation::new(
                master.map(|v| v as f32),
                colorize,
                bands,
            ),
            colorizes,
        });
        let op = parsed("hue_saturation", &params);
        assert_eq!(op.is_identity(), want.is_identity(), "{params}");
        same_op(&mut random, &params.to_string(), &op, |ink, bits| {
            want.apply(ink, bits)
        });
    }
}

#[test]
fn a_channel_mixer_on_ink_matches() {
    let mut random = Random(3604);
    let (names, keys) = (
        ["cyan", "magenta", "yellow", "black"],
        ["c", "m", "y", "k", "constant"],
    );
    let identity = |o: usize| -> [f64; 5] { std::array::from_fn(|j| f64::from(u8::from(j == o))) };
    for round in 0..3000 {
        let mut params = json!({});
        let mut rows: [[f64; 5]; 4] = std::array::from_fn(identity);
        for (o, name) in names.iter().enumerate() {
            if round > 0 && random.below(4) > 0 {
                rows[o] = std::array::from_fn(|_| within(&mut random, -2.0, 2.0));
            }
            for (key, v) in keys.iter().zip(rows[o]) {
                params[*name][*key] = json!(v);
            }
        }
        if round > 0 && random.below(4) == 0 {
            params["monochrome"] = json!(true);
            let gray: [f64; 5] = std::array::from_fn(|_| within(&mut random, -2.0, 2.0));
            for (key, v) in keys.iter().zip(gray) {
                params["gray"][*key] = json!(v);
            }
            rows = [gray; 4];
        }
        let want = InkMixer {
            rows: rows.map(|r| r.map(adjust_mix_oracle::truncate_1024)),
        };
        let op = parsed("channel_mixer", &params);
        assert_eq!(op.is_identity(), want.is_identity(), "{params}");
        same_op(&mut random, &params.to_string(), &op, |ink, _| {
            want.apply(ink)
        });
    }
}

#[test]
fn selective_color_on_ink_matches() {
    let mut random = Random(3605);
    let names = [
        "reds", "yellows", "greens", "cyans", "blues", "magentas", "whites", "neutrals", "blacks",
    ];
    for _ in 0..3000 {
        let mut params = json!({});
        let absolute = random.below(2) == 0;
        params["method"] = json!(["relative", "absolute"][usize::from(absolute)]);
        let ranges: [[f32; 4]; 9] = std::array::from_fn(|r| {
            std::array::from_fn(|i| {
                let v = within(&mut random, -1.0, 1.0);
                params[names[r]][["c", "m", "y", "k"][i]] = json!(v);
                v as f32
            })
        });
        let want = InkSelective {
            kernel: adjust_mix_oracle::SelectiveColor::new(ranges, absolute),
        };
        let op = parsed("selective_color", &params);
        same_op(&mut random, &params.to_string(), &op, |ink, _| {
            want.apply(ink)
        });
    }
}

#[test]
fn the_tone_and_a_threshold_on_ink_match() {
    let mut random = Random(3606);
    for ink in inks(&mut random, 2_000_000) {
        assert_eq!(
            bit(live::ink_tone(ink)),
            bit(native::ink_tone(ink)),
            "{ink:?}"
        );
    }
    for _ in 0..3000 {
        // Now and then exactly the tone of an ink, which is paper.
        let level = match random.below(3) {
            0 => {
                let ink = std::array::from_fn(|_| random.unit());
                native::ink_tone(ink).clamp(0.0, 1.0)
            }
            _ => within(&mut random, 0.0, 1.0) as f32,
        };
        let params = json!({"level": level});
        let op = parsed("threshold", &params);
        same_op(&mut random, &params.to_string(), &op, |ink, _| {
            InkThreshold { level }.apply(ink)
        });
    }
}

#[test]
fn a_gradient_map_on_ink_matches() {
    let mut random = Random(3607);
    for round in 0..4000 {
        let count = 2 + random.below(if round % 10 == 0 { 31 } else { 5 });
        let shared = random.below(3) == 0;
        let mut stops: Vec<InkStop> = (0..count)
            .map(|_| {
                let position = random.unit();
                InkStop {
                    position: if shared {
                        (position * 3.0).round() / 3.0
                    } else {
                        position
                    },
                    ink: std::array::from_fn(|_| within(&mut random, 0.0, 1.0) as f32),
                    opacity: [0.0, 1.0, random.unit()][random.below(3)],
                    midpoint: 0.5,
                    opacity_midpoint: 0.5,
                }
            })
            .collect();
        if round % 50 == 0 {
            stops.iter_mut().for_each(|s| s.opacity = 0.0);
        }
        // Midpoints the parse's rounding leaves as they are.
        for stop in &mut stops {
            let mut midpoint = || {
                let hundredths = 5 + random.below(91);
                (hundredths as f64 / 100.0) as f32
            };
            (stop.midpoint, stop.opacity_midpoint) = (midpoint(), midpoint());
        }
        let listed: Vec<Value> = stops
            .iter()
            .map(|s| {
                json!({"position": s.position, "ink": s.ink, "opacity": s.opacity,
                    "midpoint": s.midpoint, "opacity_midpoint": s.opacity_midpoint})
            })
            .collect();
        stops.sort_by(|a, b| a.position.total_cmp(&b.position));
        let (reverse, classic) = (random.below(2) == 0, random.below(3) > 0);
        let smoothness = [0.0, 1.0, random.unit()][random.below(3)];
        let mut params = json!({"gradient": {"stops": listed, "reverse": reverse,
            "smoothness": smoothness}});
        if classic {
            params["method"] = json!("classic");
        }
        let want = InkGradientMap {
            stops,
            reverse,
            smoothness,
            method: classic.then_some(MapMethod::Classic),
        };
        let op = parsed("gradient_map", &params);
        assert_eq!(op.is_identity(), want.is_identity(), "{params}");
        same_op(&mut random, &params.to_string(), &op, |ink, _| {
            want.apply(ink)
        });
    }
}

#[test]
fn replace_color_on_ink_matches() {
    let mut random = Random(3608);
    for _ in 0..3000 {
        let listed: Vec<[f32; 4]> = (0..1 + random.below(8))
            .map(|_| std::array::from_fn(|_| random.below(256) as f32 / 255.0))
            .collect();
        let fuzziness = within(&mut random, 0.0, 200.0);
        let (master, edit) = sliders(&mut random);
        let params = json!({"inks": listed, "fuzziness": fuzziness, "hue": master[0],
            "saturation": master[1], "lightness": master[2]});
        let want = InkReplaceColor {
            inks: listed.iter().map(|ink| ink.map(|c| c * 255.0)).collect(),
            fuzziness: fuzziness as f32,
            edit,
        };
        let op = parsed("replace_color", &params);
        assert_eq!(op.is_identity(), want.is_identity(), "{params}");
        same_op(&mut random, &params.to_string(), &op, |ink, _| {
            want.apply(ink)
        });
        for ink in listed.iter().copied().chain(inks(&mut random, 100)) {
            let weight = live::replace_weight(&want.inks, want.fuzziness, ink);
            assert_eq!(bit(weight), bit(want.weight(ink)), "{params} on {ink:?}");
        }
    }
}

#[test]
fn the_typed_renderers_numbers_match() {
    let mut random = Random(3609);
    let factor = |random: &mut Random| match random.below(5) {
        0 => EDGES[random.below(EDGES.len())],
        1 => f32::from_bits(random.next() as u32),
        2 => 2f32.powi(-(random.below(110) as i32)),
        _ => random.unit(),
    };
    let mut refused = 0;
    for _ in 0..3_000_000 {
        let [a, b, c]: [f32; 3] = std::array::from_fn(|_| factor(&mut random));
        let want = shapes::checked_alpha(a, b, c);
        refused += usize::from(want.is_err());
        assert_eq!(
            live::checked_alpha(a, b, c).map(bit),
            want.map(bit),
            "{a:?}, {b:?}, {c:?}"
        );
        let code = match random.below(3) {
            0 => a,
            _ => random.below(65536) as f32,
        };
        assert_eq!(
            live::typed_coverage_byte(code, b),
            shapes::typed_coverage_byte(code, b),
            "{code:?} at {b:?}"
        );
    }
    assert!(refused > 100_000, "{refused}");
    for code in 0..=65535 {
        let want = shapes::typed_coverage_byte(code as f32, 1.0);
        assert_eq!(live::typed_coverage_byte(code as f32, 1.0), want, "{code}");
    }
}

/// A glyph's sRGB as ink, standing for the document's conversion.
fn glyph_ink(rgb: [u8; 3]) -> [f32; 4] {
    let [r, g, b] = rgb.map(|v| 1.0 - f32::from(v) / 255.0);
    [r, g, b, r.min(g).min(b) * 0.5]
}

fn texel_ink(own: Option<[f32; 4]>, rgb: [u8; 3]) -> [f32; 4] {
    own.unwrap_or_else(|| glyph_ink(rgb))
}

/// An artwork's list as JSON, and the coverage and glyph bytes its windows hold.
struct Artwork {
    json: Value,
    samples: Vec<u16>,
    intrinsic: Vec<u8>,
}

fn artwork_of(random: &mut Random, (w, h): (u32, u32), faint: bool) -> Artwork {
    let (mut list, mut samples, mut intrinsic) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..1 + random.below(5) {
        let window = |random: &mut Random| {
            let (x, y) = (random.below(w as usize), random.below(h as usize));
            let (ww, wh) = (
                1 + random.below(w as usize - x),
                1 + random.below(h as usize - y),
            );
            (random.below(2) == 0).then_some([x, y, ww, wh])
        };
        let area = |window: Option<[usize; 4]>| {
            window.map_or(w as usize * h as usize, |[_, _, ww, wh]| ww * wh)
        };
        let ink = |random: &mut Random| -> [f64; 5] {
            let mut ink = std::array::from_fn(|_| within(random, 0.0, 1.0));
            if faint && random.below(4) == 0 {
                ink[4] = 1.0e-30;
            }
            ink
        };
        match random.below(5) {
            0 => {
                let window = window(random);
                let clear = random.below(3) == 0;
                samples.extend((0..area(window)).map(|_| match random.below(4) {
                    0 => [0, 65535][random.below(2)],
                    _ if clear => 0,
                    _ => random.next() as u16,
                }));
                let mut part = json!({"kind": "coverage", "ink": ink(random)});
                if let Some(window) = window {
                    part["window"] = json!(window);
                }
                list.push(part);
            }
            1 => {
                let window = window(random);
                intrinsic.extend((0..area(window) * 4).map(|_| match random.below(3) {
                    0 => 0,
                    _ => random.next() as u8,
                }));
                let mut part = json!({"kind": "intrinsic_rgba8", "opacity": ink(random)[4]});
                if let Some(window) = window {
                    part["window"] = json!(window);
                }
                list.push(part);
            }
            2 => list.push(json!({"kind": "fill", "ink": ink(random)})),
            3 => {
                let count = 2 + random.below(4);
                let mut at: Vec<f64> = (0..count).map(|_| within(random, 0.0, 1.0)).collect();
                at.sort_by(f64::total_cmp);
                let stops: Vec<Value> = at
                    .iter()
                    .map(|position| {
                        json!({"position": position, "color": "#336699",
                            "opacity": within(random, 0.0, 1.0)})
                    })
                    .collect();
                let style = ["linear", "radial", "angle", "reflected", "diamond"][random.below(5)];
                let inks: Vec<[f64; 4]> = (0..count)
                    .map(|_| std::array::from_fn(|_| within(random, 0.0, 1.0)))
                    .collect();
                let mut part = json!({"kind": "gradient", "inks": inks,
                    "gradient": {"stops": stops, "style": style,
                        "angle": within(random, -180.0, 180.0), "scale": within(random, 0.1, 1.5),
                        "reverse": random.below(2) == 0, "dither": random.below(2) == 0,
                        "smoothness": within(random, 0.0, 1.0)}});
                if random.below(2) == 0 {
                    part["box"] = json!([-3, 2, 1 + random.below(60), 1 + random.below(60)]);
                }
                list.push(part);
            }
            _ => {
                let pattern = ["checkerboard", "stripes", "dots", "grid"][random.below(4)];
                let scale = within(random, 0.3, 1.5);
                let angle = [0.0, within(random, -180.0, 180.0)][random.below(2)];
                let fill = json!({"pattern": {"preset": pattern}, "scale": scale, "angle": angle});
                list.push(json!({"kind": "pattern", "fill": fill}));
            }
        }
    }
    Artwork {
        json: json!(list),
        samples,
        intrinsic,
    }
}

/// The oracle's components of `json`, whose fills the core has parsed.
fn oracle_components(json: &Value, (w, h): (u32, u32)) -> Result<Vec<Component>, String> {
    let fills = live::artwork_fills(&json.to_string())?;
    let list = json.as_array().cloned().unwrap_or_default();
    let of = |(part, fill): (&Value, Fill)| {
        let numbers = |key: &str| -> Vec<f64> {
            serde_json::from_value(part[key].clone()).unwrap_or_default()
        };
        let ink = || -> [f32; 5] {
            let ink = numbers("ink");
            std::array::from_fn(|c| ink[c] as f32)
        };
        let window: Option<[i64; 4]> = serde_json::from_value(part["window"].clone()).ok();
        match (part["kind"].as_str().unwrap_or(""), fill) {
            (_, Fill::Gradient(fill)) => {
                let frame: Option<[i64; 4]> = serde_json::from_value(part["box"].clone()).ok();
                let [x, y, bw, bh] = frame.unwrap_or([0, 0, i64::from(w), i64::from(h)]);
                let sampler = GradientSampler::new(&fill, x as f32, y as f32, bw as f32, bh as f32)
                    .with_classic_bound(fill_bound(fill.style));
                let inks: Vec<[f64; 4]> =
                    serde_json::from_value(part["inks"].clone()).unwrap_or_default();
                Component::Gradient {
                    sampler: Box::new(sampler),
                    inks: inks.iter().map(|ink| ink.map(|v| v as f32)).collect(),
                }
            }
            (_, Fill::Pattern(fill)) => {
                let built = live::artwork_ink_sampler(&fill, &mut texel_ink);
                Component::Pattern(InkSampler {
                    level: built.level,
                    origin: built.origin,
                })
            }
            ("coverage", _) => Component::Coverage { ink: ink(), window },
            ("fill", _) => Component::Fill { ink: ink() },
            _ => Component::IntrinsicRgba8 {
                opacity: part["opacity"].as_f64().unwrap_or(1.0) as f32,
                window,
            },
        }
    };
    Ok(list.iter().zip(fills).map(of).collect())
}

#[test]
fn an_artwork_in_ink_matches() {
    let mut random = Random(3610);
    let mut refused = 0;
    for round in 0..1500 {
        // A raster past one batch now and then, whose rows do not start with one.
        let extent = if round % 20 == 0 {
            (90 + random.below(20) as u32, 90 + random.below(20) as u32)
        } else {
            size(&mut random, 40)
        };
        let faint = round % 4 == 0;
        let given = artwork_of(&mut random, extent, faint);
        let components = oracle_components(&given.json, extent).expect("the list parses");
        let json = given.json.to_string();
        let done = same_run(
            &mut random,
            &format!("{round}: {extent:?}, {json}"),
            |control| {
                live::artwork(
                    extent,
                    &json,
                    &given.samples,
                    &given.intrinsic,
                    &mut glyph_ink,
                    &mut texel_ink,
                    control,
                )
            },
            |job| {
                artwork::assemble_cmyk(
                    extent.0,
                    extent.1,
                    &components,
                    &given.samples,
                    &given.intrinsic,
                    &mut glyph_ink,
                    job,
                )
            },
        );
        refused += usize::from(done.is_none());
    }
    assert!(refused > 50, "{refused}");
}
