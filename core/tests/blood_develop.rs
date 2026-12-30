//! Lens Correction, the Develop Filter, the RAW locals' tone and range, Lab and the Lensfun lookups in
//! `blood/` against the Rust they replaced (`common/<module>_oracle.rs`), bit for bit: values, refusals,
//! checkpoints, reports and cancels. Every control is driven at its limits and its neutral value.

use doctored_core::blood::probe::detail::{self as live, Distortion, Lens, LensProfile, Tca};

use crate::blood_detail::{percent, picture, range, range_of};
use crate::kernel_parity::{plane_bits, same_run, size};
use crate::lens_interp_oracle::{interpolate_rows, pa_at, Row};
use crate::random_bits::{bit, bit64, bits, bits64, Random};
use crate::raw_local_range_oracle::{self, LocalRange};
use crate::raw_local_tone_oracle::LocalTone;
use crate::sampling_develop_filter_oracle::DevelopFilter;
use crate::sampling_lens_oracle::{self, LensCorrection};
use crate::{lens_db_oracle, lens_model_oracle};

fn unit(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

fn within(random: &mut Random, low: f64, high: f64) -> f64 {
    low + unit(random) * (high - low)
}

/// A profile as `LensProfile::from_json` admits one, every model present or absent, neutral ones too.
fn profile(random: &mut Random) -> LensProfile {
    let small = |random: &mut Random, reach: f64| match random.below(5) {
        0 => 0.0,
        1 => reach,
        2 => -reach,
        _ => within(random, -reach, reach) * 0.2,
    };
    let scale = |random: &mut Random| match random.below(4) {
        0 => 1.0,
        1 => [0.9, 1.1][random.below(2)],
        _ => within(random, 0.99, 1.01),
    };
    let distortion = match random.below(4) {
        0 => None,
        1 => Some(Distortion::Poly3 {
            k1: small(random, 0.5),
        }),
        2 => Some(Distortion::Poly5 {
            k1: small(random, 0.5),
            k2: small(random, 0.5),
        }),
        _ => Some(Distortion::PtLens {
            a: small(random, 0.2),
            b: small(random, 0.2),
            c: small(random, 0.2),
        }),
    };
    let tca = match random.below(4) {
        0 | 1 => None,
        2 => Some(Tca::Linear {
            kr: scale(random),
            kb: scale(random),
        }),
        _ => Some(Tca::Poly3 {
            red: [scale(random), small(random, 0.01), small(random, 0.01)],
            blue: [scale(random), small(random, 0.01), small(random, 0.01)],
        }),
    };
    let vignetting = (random.below(2) == 0).then(|| {
        let mut k = || small(random, 1.0);
        [k(), k(), k()]
    });
    LensProfile {
        distortion,
        tca,
        vignetting,
        crop_factor: [1.0, 1.5, 0.79, 5.6][random.below(4)],
        calibration_crop_factor: [1.0, 1.5, 1.62, 2.0][random.below(4)],
        aspect_ratio: [1.0, 1.5, 4.0 / 3.0, 4.0][random.below(4)],
        center: [
            [0.0, 0.0],
            [within(random, -0.02, 0.02), within(random, -0.02, 0.02)],
        ][random.below(2)],
    }
}

fn oracle_profile(p: &LensProfile) -> lens_model_oracle::LensProfile {
    lens_model_oracle::LensProfile {
        distortion: p.distortion.map(|d| match d {
            Distortion::Poly3 { k1 } => lens_model_oracle::Distortion::Poly3 { k1 },
            Distortion::Poly5 { k1, k2 } => lens_model_oracle::Distortion::Poly5 { k1, k2 },
            Distortion::PtLens { a, b, c } => lens_model_oracle::Distortion::PtLens { a, b, c },
        }),
        tca: p.tca.map(|t| match t {
            Tca::Linear { kr, kb } => lens_model_oracle::Tca::Linear { kr, kb },
            Tca::Poly3 { red, blue } => lens_model_oracle::Tca::Poly3 { red, blue },
        }),
        vignetting: p.vignetting,
        crop_factor: p.crop_factor,
        calibration_crop_factor: p.calibration_crop_factor,
        aspect_ratio: p.aspect_ratio,
        center: p.center,
    }
}

/// A setting: each slider off, at an end or anywhere between, all of them off now and then.
fn lens(random: &mut Random) -> Lens {
    let quiet = random.below(4) == 0;
    let mut slider = |low: f64, high: f64| {
        if quiet {
            0.0
        } else {
            percent(random, low, high)
        }
    };
    let mut sliders = [
        slider(-100.0, 100.0),
        slider(-100.0, 100.0),
        slider(-100.0, 100.0),
        slider(-100.0, 100.0),
        50.0,
        slider(-100.0, 100.0),
        slider(-100.0, 100.0),
        slider(-45.0, 45.0),
        100.0,
    ];
    if random.below(3) > 0 {
        sliders[1] = 0.0;
        sliders[2] = 0.0;
    }
    sliders[3] = percent(random, -100.0, 100.0);
    sliders[4] = [50.0, 0.0, 100.0, within(random, 0.0, 100.0)][random.below(4)];
    sliders[8] = [100.0, 50.0, 150.0, within(random, 50.0, 150.0)][random.below(4)];
    Lens {
        sliders,
        auto_scale: random.below(4) == 0,
        profile: (random.below(2) == 0).then(|| profile(random)),
    }
}

fn setting(ask: &Lens) -> LensCorrection {
    let s = ask.sliders;
    LensCorrection {
        distortion: s[0],
        chromatic_red_cyan: s[1],
        chromatic_blue_yellow: s[2],
        vignette_amount: s[3],
        vignette_midpoint: s[4],
        vertical_perspective: s[5],
        horizontal_perspective: s[6],
        angle: s[7],
        scale: s[8],
        auto_scale: ask.auto_scale,
        profile: ask.profile.as_ref().map(oracle_profile),
    }
}

/// The places in binary64, and what each setting is found to run.
#[test]
fn a_lens_reads_the_same_places() {
    let mut random = Random(640);
    let mut outside = 0;
    for _ in 0..400_000 {
        let ask = lens(&mut random);
        let of = setting(&ask);
        assert_eq!(
            ask.facts(),
            (of.identity(), of.profile_vignetting()),
            "{ask:?}"
        );
        let size = [(6000, 4000), (1, 1), (1, 900), (333, 250), (4000, 6000)][random.below(5)];
        let at = [size.0, size.1].map(|n| match random.below(8) {
            0 => 0.5,
            1 => f64::from(n) - 0.5,
            2 => f64::from(n) / 2.0,
            3 => within(&mut random, -2.0, 3.0) * f64::from(n),
            _ => random.below(n as usize) as f64 + 0.5,
        });
        let channel = random.below(3);
        let want = of.source_point(size, at[0], at[1], channel);
        let got = ask.source_point(size, at, channel);
        assert_eq!(
            got.map(bits64),
            want.map(bits64),
            "{ask:?} at {at:?} of {size:?}"
        );
        outside += usize::from(want.is_none());
    }
    assert!(outside > 4000, "{outside}");
}

#[test]
fn a_fill_scale_matches() {
    let mut random = Random(641);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..4000 {
        let ask = lens(&mut random);
        let size = [
            size(&mut random, 90),
            size(&mut random, 90),
            (300, 200),
            (0, 5),
        ][random.below(4)];
        let want = setting(&ask).fill_scale(size);
        assert_eq!(ask.fill_scale(size), want, "{ask:?} over {size:?}");
        seen.insert(want);
    }
    assert!(seen.len() > 40, "{seen:?}");
}

/// A gain in a caller's own basis, past the range now and then.
fn own_gain(rgb: [f32; 3], stops: f32) -> [f32; 3] {
    rgb.map(|v| v * v * stops.exp2() + 0.01 * stops)
}

#[test]
fn a_lens_correction_matches() {
    let mut random = Random(642);
    for case in 0..2000 {
        let size = size(&mut random, [10, 40, 110][case % 3]);
        let plane = picture(&mut random, size);
        let ask = lens(&mut random);
        let visible = range_of(&mut random, &plane);
        let owned = visible.is_none() && random.below(3) == 0;
        same_run(
            &mut random,
            &format!("{ask:?} of {size:?} in {visible:?}, its own gain {owned}"),
            |job| {
                let gain: live::Gain = if owned { Some(&own_gain) } else { None };
                ask.plane((&plane, size), visible, gain, job)
                    .map(plane_bits)
            },
            |job| {
                let gain: sampling_lens_oracle::Gain = if owned { Some(&own_gain) } else { None };
                setting(&ask)
                    .plane_with_gain(|i| plane[i], size, &range(visible), job, gain)
                    .map(plane_bits)
            },
        );
    }
}

/// A ramp whose 0 is where one column reads, at an alpha of each row's own: what binary64 rounded in
/// summing the taps is all that column holds.
#[test]
fn a_lens_about_zero_matches() {
    let mut random = Random(653);
    let visible = Some(([-1000.0; 3], [1000.0; 3]));
    for _ in 0..600 {
        let (w, h) = (4 + random.below(30) as u32, 4 + random.below(30) as u32);
        let mut sliders = [0.0; 9];
        sliders[1] = [0.0, 40.0][random.below(2)];
        sliders[4] = 50.0;
        sliders[8] = within(&mut random, 60.0, 150.0);
        let ask = Lens {
            sliders,
            auto_scale: false,
            profile: None,
        };
        let column = f64::from(w / 2) + 0.5;
        let zero = setting(&ask)
            .source_point((w, h), column, 0.5, 1)
            .expect("inside")[0];
        let slope = within(&mut random, 0.1, 3.0);
        let alphas: Vec<f32> = (0..h).map(|_| 0.05 + random.unit() * 0.9).collect();
        let plane: Vec<[f32; 4]> = (0..w * h)
            .map(|i| {
                let v = ((f64::from(i % w) + 0.5 - zero) * slope) as f32;
                [v, v, v, alphas[(i / w) as usize]]
            })
            .collect();
        same_run(
            &mut random,
            &format!("{ask:?} of a ramp over {w} by {h}"),
            |job| {
                ask.plane((&plane, (w, h)), visible, None, job)
                    .map(plane_bits)
            },
            |job| {
                setting(&ask)
                    .plane_with_gain(|i| plane[i], (w, h), &range(visible), job, None)
                    .map(plane_bits)
            },
        );
    }
}

/// A caller's gain that panics comes back as it was, through Blood's frames.
#[test]
fn a_gain_that_panics_is_the_callers() {
    let ask = Lens {
        sliders: [0.0, 0.0, 0.0, 50.0, 50.0, 0.0, 0.0, 0.0, 100.0],
        auto_scale: false,
        profile: None,
    };
    let plane = [[0.5; 4]; 12];
    let gain = |_: [f32; 3], _: f32| -> [f32; 3] { std::panic::panic_any(7_u8) };
    let panicked = std::panic::catch_unwind(|| {
        let control = doctored_core::job_control::DrJobControl::default();
        ask.plane((&plane, (4, 3)), None, Some(&gain), &control)
    });
    assert_eq!(panicked.unwrap_err().downcast_ref::<u8>(), Some(&7));
}

#[test]
fn a_vignette_gain_matches() {
    let mut random = Random(643);
    for _ in 0..1_500_000 {
        let p = random.components();
        let stops = match random.below(6) {
            0 => [0.0, -0.0, 2.0, -2.0, f32::NAN][random.below(5)],
            1 => random.component() * 20.0,
            _ => random.unit() * 4.0 - 2.0,
        };
        let extended = random.below(2) == 0;
        let owned = random.below(4) == 0;
        let gain: live::Gain = if owned { Some(&own_gain) } else { None };
        let mut want = p;
        sampling_lens_oracle::apply_vignette_stops(&mut want, stops, extended, gain);
        let got = live::vignetted(p, stops, extended, gain);
        assert_eq!(
            bits(got),
            bits(want),
            "{p:?} by {stops}, {extended}, {owned}"
        );
    }
}

/// The thirteen controls' ranges, in the request's order.
const DEVELOP: [f64; 13] = [
    100.0, 100.0, 4.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0, 100.0,
];

fn develop_of(c: [f64; 13]) -> DevelopFilter {
    DevelopFilter {
        temperature: c[0],
        tint: c[1],
        exposure: c[2],
        contrast: c[3],
        highlights: c[4],
        shadows: c[5],
        whites: c[6],
        blacks: c[7],
        texture: c[8],
        clarity: c[9],
        dehaze: c[10],
        vibrance: c[11],
        saturation: c[12],
    }
}

fn same_develop(
    random: &mut Random,
    controls: [f64; 13],
    plane: &[[f32; 4]],
    size: (u32, u32),
    visible: live::Visible,
) {
    same_run(
        random,
        &format!("develop {controls:?} of {size:?} in {visible:?}"),
        |job| live::develop(controls, (plane, size), visible, job).map(plane_bits),
        |job| {
            develop_of(controls)
                .plane_in(|i| plane[i], size, &range(visible), job)
                .map(plane_bits)
        },
    );
}

/// Each control alone at each end, just off neutral and between, then many at once. A float layer's
/// request refuses the controls that run outside its encoded copy, which both sides word alike.
#[test]
fn a_develop_filter_matches() {
    let mut random = Random(644);
    for (k, most) in DEVELOP.into_iter().enumerate() {
        for share in [1.0, -1.0, 0.5, -0.5, 1e-3, -1e-3, 0.0] {
            let mut controls = [0.0; 13];
            controls[k] = most * share;
            for _ in 0..3 {
                let size = size(&mut random, 40);
                let plane = picture(&mut random, size);
                let visible = range_of(&mut random, &plane);
                same_develop(&mut random, controls, &plane, size, visible);
            }
        }
    }
    for case in 0..1500 {
        let size = size(&mut random, [12, 40, 130][case % 3]);
        let plane = picture(&mut random, size);
        let visible = range_of(&mut random, &plane);
        let mut controls = DEVELOP.map(|most| percent(&mut random, -most, most));
        if visible.is_some() && random.below(6) > 0 {
            for k in [0, 1, 2, 11, 12] {
                controls[k] = 0.0;
            }
        }
        same_develop(&mut random, controls, &plane, size, visible);
    }
}

#[test]
fn a_linear_front_matches() {
    let mut random = Random(645);
    for _ in 0..300_000 {
        let mut controls = [0.0; 13];
        for (k, most) in [(0, 100.0), (1, 100.0), (2, 4.0)] {
            controls[k] = percent(&mut random, -most, most);
        }
        let rgb = random.components();
        let want = develop_of(controls)
            .linear_front()
            .map(|f| bits(f.apply(rgb)));
        let got = live::develop_linear(controls, rgb).map(bits);
        assert_eq!(got, want, "{controls:?} on {rgb:?}");
    }
}

const TONE: [(&str, f64, f64); 11] = [
    ("exposure", -4.0, 4.0),
    ("contrast", -100.0, 100.0),
    ("highlights", 0.0, 100.0),
    ("shadows", 0.0, 100.0),
    ("whites", -100.0, 100.0),
    ("blacks", -100.0, 100.0),
    ("saturation", -100.0, 100.0),
    ("clarity", -100.0, 100.0),
    ("texture", -100.0, 100.0),
    ("sharpness", -100.0, 100.0),
    ("noise_reduction", 0.0, 100.0),
];

/// The descriptions' text, so every number to its last bit, and which requests are refused.
#[test]
fn a_locals_tone_describes_the_same() {
    let mut random = Random(646);
    let mut refused = 0;
    for _ in 0..60_000 {
        let mut request = serde_json::Map::new();
        let astray = random.below(6) == 0;
        for (name, low, high) in TONE {
            if random.below(3) == 0 {
                continue;
            }
            let value = match random.below(9) {
                0 if astray => [low - 1e-9, high + 1e-9, -1e300][random.below(3)],
                _ => percent(&mut random, low, high),
            };
            request.insert(name.into(), serde_json::json!(value));
        }
        let request = serde_json::Value::Object(request).to_string();
        let size = [size(&mut random, 9000), (6000, 4000)][random.below(2)];
        let want = serde_json::from_str::<LocalTone>(&request)
            .map_err(|e| e.to_string())
            .and_then(|tone| tone.validate().map(|()| tone.descriptions(size)));
        assert_eq!(live::tone(&request, size), want, "{request} at {size:?}");
        refused += usize::from(want.is_err());
    }
    assert!(refused > 2000, "{refused}");
}

/// Each control at, just inside and just outside its limits, and at what JSON cannot write.
#[test]
fn a_locals_tone_is_refused_the_same() {
    for (k, (name, low, high)) in TONE.into_iter().enumerate() {
        let near = |v: f64| [v, v.next_up(), v.next_down()];
        let past = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -0.0];
        for value in near(low).into_iter().chain(near(high)).chain(past) {
            let mut c = [0.0; 11];
            c[k] = value;
            let want = LocalTone {
                exposure: c[0],
                contrast: c[1],
                highlights: c[2],
                shadows: c[3],
                whites: c[4],
                blacks: c[5],
                saturation: c[6],
                clarity: c[7],
                texture: c[8],
                sharpness: c[9],
                noise_reduction: c[10],
            }
            .validate()
            .is_ok();
            assert_eq!(live::tone_valid(c), want, "{name} {value}");
        }
    }
}

/// A range request: each component there or not, its bounds at their limits, equal, or out of order.
fn range_request(random: &mut Random) -> serde_json::Value {
    let share = |random: &mut Random, most: f64| match random.below(7) {
        0 => 0.0,
        1 => most,
        2 if random.below(6) == 0 => [-1e-9, most + 1e-9][random.below(2)],
        _ => unit(random) * most,
    };
    let mut request = serde_json::Map::new();
    if random.below(4) > 0 {
        let (a, b) = (share(random, 1.0), share(random, 1.0));
        let (low, high) = match random.below(12) {
            0 => (a, b),
            1 => (a, a),
            _ => (a.min(b), a.max(b)),
        };
        request.insert(
            "luminance".into(),
            serde_json::json!({
                "low": low, "high": high, "low_falloff": share(random, 1.0),
                "high_falloff": share(random, 1.0), "invert": random.below(2) == 0,
            }),
        );
    }
    if random.below(4) > 0 {
        let lab = [
            share(random, 100.0),
            within(random, -128.0, 128.0),
            [256.0, -256.0, 256.5, within(random, -60.0, 60.0)][random.below(4)],
        ];
        request.insert(
            "color".into(),
            serde_json::json!({
                "lab": lab, "amount": share(random, 200.0), "falloff": share(random, 200.0),
                "invert": random.below(2) == 0,
            }),
        );
    }
    serde_json::Value::Object(request)
}

#[test]
fn a_locals_range_matches() {
    let mut random = Random(647);
    let mut refused = 0;
    for _ in 0..60_000 {
        let request = range_request(&mut random);
        let own = |key: &str, k: &str| request[key][k].as_f64().unwrap_or(0.5);
        let labs: Vec<[f32; 3]> = (0..12)
            .map(|_| {
                let lab = [
                    unit(&mut random) * 100.0,
                    within(&mut random, -128.0, 128.0),
                    within(&mut random, -128.0, 128.0),
                ];
                match random.below(6) {
                    // On a bound, where a hard edge turns.
                    0 => [own("luminance", "low") * 100.0, lab[1], lab[2]],
                    1 => [own("luminance", "high") * 100.0, lab[1], lab[2]],
                    2 => {
                        let at = |k: usize| request["color"]["lab"][k].as_f64().unwrap_or(0.0);
                        let reach = own("color", "amount");
                        let falloff = own("color", "falloff");
                        let d = [0.0, reach, reach + falloff][random.below(3)];
                        [at(0), at(1) + d, at(2)]
                    }
                    3 => [[0.0, 100.0][random.below(2)], lab[1], lab[2]],
                    _ => lab,
                }
                .map(|v| v as f32)
            })
            .collect();
        let request = request.to_string();
        let want = serde_json::from_str::<LocalRange>(&request)
            .map_err(|e| e.to_string())
            .and_then(|range| {
                range.validate()?;
                Ok(labs.iter().map(|lab| bit(range.coverage(*lab))).collect())
            });
        let got = live::range_coverage(&request, &labs)
            .map(|values| values.into_iter().map(bit).collect::<Vec<_>>());
        assert_eq!(got, want, "{request} on {labs:?}");
        refused += usize::from(want.is_err());
    }
    assert!(refused > 2000 && refused < 40_000, "{refused}");
}

#[test]
fn lab_matches() {
    let mut random = Random(648);
    let xyz = |random: &mut Random| -> [f32; 3] {
        std::array::from_fn(|_| match random.below(8) {
            0 => random.component(),
            // About CIE's epsilon, where the companding turns.
            1 => 0.008_856_452 * (0.99 + random.unit() * 0.02),
            2 => random.unit() * 0.02,
            _ => random.unit() * 1.1,
        })
    };
    for _ in 0..1_500_000 {
        let v = xyz(&mut random);
        let lab = raw_local_range_oracle::xyz_to_lab(v);
        assert_eq!(bits(live::lab(v, false)), bits(lab), "{v:?}");
        let clamped = raw_local_range_oracle::lab(v);
        assert_eq!(bits(live::range_lab(v)), bits(clamped), "{v:?}");
        let back = match random.below(3) {
            0 => lab,
            1 => [random.unit() * 9.0, 0.0, random.unit()],
            _ => random.components(),
        };
        let want = raw_local_range_oracle::lab_to_xyz(back);
        assert_eq!(bits(live::lab(back, true)), bits(want), "{back:?} back");
    }
    for _ in 0..100_000 {
        let samples: Vec<_> = (0..1 + random.below(25))
            .map(|_| xyz(&mut random))
            .collect();
        let want = raw_local_range_oracle::window_mean(&samples);
        assert_eq!(
            bits64(live::range_mean(&samples)),
            bits64(want),
            "{samples:?}"
        );
    }
}

const MODELS: [(&str, usize); 5] = [
    ("poly3", 1),
    ("poly5", 2),
    ("ptlens", 3),
    ("linear", 2),
    ("tca3", 6),
];

/// A focal length among `focals`: on one, between two, or past the ends.
fn focal(random: &mut Random, focals: &[f64]) -> f64 {
    match random.below(8) {
        0 if random.below(9) == 0 => f64::NAN,
        0..4 if !focals.is_empty() => focals[random.below(focals.len())],
        _ => within(random, 8.0, 110.0),
    }
}

#[test]
fn calibration_rows_interpolate_the_same() {
    let mut random = Random(649);
    for _ in 0..200_000 {
        let few = 1 + random.below(3);
        let mut rows: Vec<Row> = (0..random.below(7))
            .map(|_| {
                let (model, terms) = MODELS[random.below(few)];
                Row {
                    focal: [
                        (10 + random.below(90)) as f64,
                        within(&mut random, 10.0, 100.0),
                    ][random.below(2)],
                    model,
                    keys: &[],
                    terms: (0..terms).map(|_| within(&mut random, -0.1, 0.1)).collect(),
                }
            })
            .collect();
        rows.sort_by(|a, b| a.focal.total_cmp(&b.focal));
        let focals: Vec<f64> = rows.iter().map(|r| r.focal).collect();
        let at = focal(&mut random, &focals);
        let of = |(focal, model, terms): live::Terms| {
            let terms: Vec<u64> = terms.into_iter().map(bit64).collect();
            (bit64(focal), model, terms)
        };
        let want = interpolate_rows(&rows, at).map(|r| of((r.focal, r.model, r.terms)));
        let given: Vec<live::Terms> = rows
            .iter()
            .map(|r| (r.focal, r.model, r.terms.clone()))
            .collect();
        assert_eq!(live::rows_at(&given, at).map(of), want, "{given:?} at {at}");
    }
}

#[test]
fn calibration_vignetting_interpolates_the_same() {
    let mut random = Random(650);
    let stops = [1.4, 2.0, 2.8, 4.0, 5.6, 8.0];
    let distances = [0.5, 1.0, 10.0, 1000.0];
    for _ in 0..200_000 {
        let lengths: [f64; 3] = std::array::from_fn(|_| (10 + random.below(90)) as f64);
        let rows: Vec<[f64; 6]> = (0..random.below(16))
            .map(|_| {
                [
                    lengths[random.below(3)],
                    stops[random.below(stops.len())],
                    distances[random.below(distances.len())],
                    within(&mut random, -2.0, 1.0),
                    within(&mut random, -1.0, 2.0),
                    within(&mut random, -1.0, 1.0),
                ]
            })
            .collect();
        let at = focal(&mut random, &lengths);
        let n = [
            stops[random.below(stops.len())],
            within(&mut random, 1.0, 22.0),
        ][random.below(2)];
        let d = [
            distances[random.below(distances.len())],
            within(&mut random, 0.2, 2000.0),
        ][random.below(2)];
        let want = pa_at(&rows, at, n, d).map(bits64);
        assert_eq!(
            live::pa_at(&rows, at, n, d).map(bits64),
            want,
            "{rows:?} at {at}, {n}, {d}"
        );
    }
}

#[test]
fn a_lens_ranking_matches() {
    let mut random = Random(651);
    for _ in 0..40_000 {
        let crop = (random.below(3) > 0).then(|| [1.0, 1.5, 1.6, 5.6][random.below(4)]);
        let lenses: Vec<live::Ranked> = (0..random.below(40))
            .map(|_| {
                let shared = random.below(5) as u32;
                let low = (10 + random.below(60)) as f64;
                (
                    shared,
                    shared + random.below(4) as u32,
                    random.below(4) > 0,
                    [low, low + random.below(40) as f64],
                    match random.below(3) {
                        0 => [1.0, 1.5, 1.6, 2.0][random.below(4)],
                        // As far on either side of the image's: near ties of the logarithm.
                        1 => {
                            let k = [1.25, 1.1, 1.7, 3.0][random.below(4)];
                            let c = crop.unwrap_or(1.0);
                            [c * k, c / k][random.below(2)]
                        }
                        _ => within(&mut random, 0.5, 6.0),
                    },
                )
            })
            .collect();
        let focal = (random.below(3) > 0).then(|| {
            // Half a millimetre is the slack.
            (10 + random.below(90)) as f64 + [0.0, 0.5, -0.5, 0.500_001][random.below(4)]
        });
        let of: Vec<_> = lenses
            .iter()
            .map(
                |&(shared, union, named, focal, crop)| lens_db_oracle::Lens {
                    shared: shared as usize,
                    union: union as usize,
                    named,
                    focal,
                    crop,
                },
            )
            .collect();
        let want = lens_db_oracle::rank(&of, focal, crop);
        assert_eq!(
            live::rank(&lenses, focal, crop),
            want,
            "{lenses:?} for {focal:?}, {crop:?}"
        );
    }
}

#[test]
fn a_frame_check_matches() {
    let mut random = Random(652);
    let mut off = 0;
    for _ in 0..500_000 {
        let mut side = |most: usize| (1 + random.below(most)) as f64;
        let frame = (side(9000), side(9000));
        // About one in a hundred of the frame's shape, where the check turns.
        let turn = 1.0 + (side(400) - 200.0) / 10_000.0;
        let plane = match random.below(4) {
            0 => (frame.1, frame.0),
            1 => ((frame.0 * turn).round().max(1.0), frame.1),
            2 => (
                (frame.0 / 3.0).round().max(1.0),
                (frame.1 / 3.0).round().max(1.0),
            ),
            _ => (
                (1 + random.below(9000)) as f64,
                (1 + random.below(9000)) as f64,
            ),
        };
        let want = lens_db_oracle::off_frame(plane, frame);
        assert_eq!(
            live::off_frame(plane, frame),
            want,
            "{plane:?} against {frame:?}"
        );
        off += usize::from(want);
    }
    assert!(off > 100_000 && off < 450_000, "{off}");
}
