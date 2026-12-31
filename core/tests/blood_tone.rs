//! Equalize, HDR Toning and the BT.2100 transfers in `blood/` against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit: values, refusals, checkpoints, reports and cancels.

use doctored_core::blood::probe::stacks::{self as live, Tone};
use doctored_core::hdr_transfer::{self, HdrTransfer};
use serde_json::{json, Map, Value};

use crate::adjust_color_oracle::Vibrance;
use crate::adjust_curves_oracle::Spline;
use crate::adjust_tone_oracle::{Exposure, ShadowsHighlights};
use crate::equalize_oracle::Histogram;
use crate::hdr_local_adaptation_oracle::{self as local, LocalAdaptation};
use crate::hdr_toning_oracle::{self as tone, DisplayCurve, HdrMethod};
use crate::hdr_transfer_oracle;
use crate::kernel_parity::{plane, plane_bits, same_run, size};
use crate::random_bits::{bit, bit64, bits, bits64, Random, EDGES};

fn unit(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

/// The display curve both sides are handed: sRGB's, which also shows a sample it was handed wrongly.
fn curve(rgb: [f32; 3]) -> [f32; 3] {
    rgb.map(|v| {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    })
}

struct Srgb;

impl DisplayCurve for Srgb {
    fn encode(&self, rgb: [f32; 3]) -> [f32; 3] {
        curve(rgb)
    }
}

/// A picture as HDR Toning reads one: light over many stops with black, noise around zero, a flat field, or
/// `kernel_parity`'s planes.
fn light(random: &mut Random, size: (u32, u32)) -> Vec<[f32; 4]> {
    let kind = random.below(7);
    if kind == 0 {
        return plane(random, size);
    }
    let flat = random.unit();
    (0..size.0 as usize * size.1 as usize)
        .map(|_| {
            let level = (random.unit() * 24.0 - 14.0).exp2();
            let mut p: [f32; 4] = match kind {
                1 => [flat; 4],
                2 => std::array::from_fn(|_| {
                    random.unit() * 0.002 - 0.001 * (random.below(3) as f32)
                }),
                3 if random.below(4) == 0 => [0.0; 4],
                4 if random.below(2) == 0 => {
                    std::array::from_fn(|_| (random.unit() - 0.45) * 0.000_1)
                }
                _ => std::array::from_fn(|_| level * (0.2 + random.unit())),
            };
            p[3] = match random.below(6) {
                0 => 0.0,
                1 => random.unit(),
                _ => 1.0,
            };
            p
        })
        .collect()
}

#[test]
fn a_histogram_matches() {
    let mut random = Random(800);
    let mut refused = 0;
    for round in 0..4000 {
        let levels = [256, 65536][usize::from(round % 40 == 0)];
        let count = [0, 1, 2, 7, 5000][random.below(5)];
        let few = 1 + random.below(6);
        let samples: Vec<(usize, f64)> = (0..count)
            .map(|_| {
                let level = match random.below(8) {
                    0 => levels + random.below(9),
                    1 => [0, levels - 1][random.below(2)],
                    2..=4 => random.below(few) * 37 % levels,
                    _ => random.below(levels),
                };
                let weight = match random.below(12) {
                    0 => [0.0, -0.0, -1.0, f64::NAN, f64::INFINITY, 1e-300][random.below(6)],
                    1..=5 => 1.0,
                    _ => unit(&mut random),
                };
                (level, weight)
            })
            .collect();
        let fractions: Vec<f64> = [0.0, 0.001, 0.5, 1.0, 1.5, f64::NAN]
            .into_iter()
            .chain((0..4).map(|_| unit(&mut random)))
            .collect();
        let mut histogram = Histogram::new(levels).expect("256 or 65536");
        for &(level, weight) in &samples {
            histogram.add(level, weight);
        }
        let want: Vec<_> = fractions.iter().map(|&f| histogram.quantile(f)).collect();
        let (quantiles, table) = live::equalized(levels, &samples, &fractions);
        assert_eq!(quantiles, want, "{levels} levels, {count} samples");
        assert!(table == histogram.lut(), "{levels} levels, {count} samples");
        refused += usize::from(table.is_none());
    }
    assert!((500..3000).contains(&refused), "{refused}");
}

#[test]
fn a_global_tone_matches() {
    let mut random = Random(801);
    let mut equalized = 0;
    for round in 0..900 {
        let most = if round % 90 == 0 { 150 } else { 24 };
        let size = size(&mut random, most);
        let plane = light(&mut random, size);
        let numbers = [
            [0.0, 1.5, -20.0, random.unit() * 40.0 - 20.0][random.below(4)],
            0.0,
            [1.0, 0.01, 9.99, 0.2 + random.unit() * 4.0][random.below(4)],
        ];
        let exposure = Exposure::new(numbers[0], numbers[1], numbers[2]);
        for (tone, method) in [
            (Tone::Exposure(numbers), HdrMethod::ExposureGamma(exposure)),
            (Tone::Highlights, HdrMethod::HighlightCompression),
            (Tone::Equalize, HdrMethod::EqualizeHistogram),
        ] {
            let case = format!("{tone:?} of {size:?}, round {round}");
            let stats = tone::analyse(&method, || plane.iter().copied());
            let (statistics, table, mapped) =
                live::toned(tone, &plane, curve).expect("nothing refuses");
            assert_eq!(bit(statistics.max), bit(stats.max), "{case}");
            let own = (statistics.equalized != 0)
                .then(|| (bit(statistics.low), bit(statistics.span), &table));
            let want = stats
                .equalize
                .as_ref()
                .map(|e| (bit(e.low), bit(e.span), &e.lut));
            assert!(own == want, "{case}: the table");
            equalized += usize::from(own.is_some());
            let map = |p: &[f32; 4]| {
                let [r, g, b] = tone::map_pixel(&method, &stats, &Srgb, [p[0], p[1], p[2]]);
                [r, g, b, p[3]]
            };
            let want: Vec<[f32; 4]> = plane.iter().map(map).collect();
            assert!(plane_bits(mapped) == plane_bits(want), "{case}");
        }
    }
    assert!((600..890).contains(&equalized), "{equalized}");
}

#[test]
fn the_reinhard_curve_matches() {
    let mut random = Random(802);
    for round in 0..3_000_000 {
        let rgb = match round % 4 {
            0 => std::array::from_fn(|_| f32::from_bits(random.next() as u32)),
            1 => std::array::from_fn(|_| random.unit() * 70_000.0),
            _ => random.components(),
        };
        let white = match random.below(4) {
            0 => 1.0,
            1 => 65504.0,
            _ => 1.0 + random.unit() * [1.0, 65503.0][random.below(2)],
        };
        assert_eq!(
            bits(live::reinhard(rgb, white)),
            bits(tone::reinhard(rgb, white)),
            "{rgb:?} at {white}"
        );
    }
}

/// A Local Adaptation request, and the oracle's form of it.
fn request(random: &mut Random) -> (Map<String, Value>, LocalAdaptation) {
    let mut within = |low: f64, high: f64, usual: f64| match random.below(6) {
        0 => low,
        1 => high,
        2 | 3 => usual,
        _ => low + unit(random) * (high - low),
    };
    let radius = within(1.0, 40.0, 4.0);
    let strength = within(0.1, 4.0, 0.52);
    let gamma = within(0.1, 10.0, 1.0);
    let exposure = within(-5.0, 5.0, 0.0);
    let detail = within(-100.0, 300.0, 30.0);
    let [shadow, highlight] = [within(-100.0, 100.0, 0.0), within(-100.0, 100.0, 0.0)];
    let [vibrance, saturation] = [within(-100.0, 100.0, 0.0), within(-100.0, 100.0, 20.0)];
    let smooth_edges = random.below(2) == 0;
    let mut asked = json!({
        "method": "local_adaptation", "radius": radius, "strength": strength, "gamma": gamma,
        "exposure": exposure, "detail": detail, "shadow": shadow, "highlight": highlight,
        "vibrance": vibrance, "saturation": saturation, "smooth_edges": smooth_edges,
    });
    let mut splines = None;
    if random.below(2) == 0 {
        let count = 2 + random.below(6);
        let points: Vec<(f64, f64)> = (0..count)
            .map(|i| {
                let x = 255.0 * (i as f64 + 0.8 * unit(random)) / count as f64;
                (x, 255.0 * unit(random))
            })
            .collect();
        asked["toning_curve"] = points.iter().map(|&(x, y)| json!([x, y])).collect();
        let red = Spline::new(&[(0.0, 0.0), (255.0, 255.0)]);
        splines = Some([red, Spline::new(&points)]);
    }
    let la = LocalAdaptation {
        radius,
        strength,
        smooth_edges,
        gamma,
        exposure,
        detail,
        curve: splines,
        color: Vibrance::new((vibrance / 100.0) as f32, (saturation / 100.0) as f32),
        tone: (shadow != 0.0 || highlight != 0.0)
            .then(|| ShadowsHighlights::new(live::sliders(shadow, highlight))),
    };
    let Value::Object(asked) = asked else {
        unreachable!("an object");
    };
    (asked, la)
}

fn range_bits(low: f32, span: f32, floor_low: f32, high: f32) -> [u32; 4] {
    bits([low, span, floor_low, high])
}

#[test]
fn a_log_range_and_its_histogram_match() {
    let mut random = Random(803);
    let mut moved = 0;
    for round in 0..2500 {
        let most = if round % 100 == 0 { 160 } else { 30 };
        let size = size(&mut random, most);
        let plane = if round == 0 {
            Vec::new()
        } else {
            light(&mut random, size)
        };
        let want = local::log_range(|| plane.iter().copied());
        let bits_of = |r: &local::LogRange| range_bits(r.low, r.span, r.floor_low, r.high);
        let live_bits = |r: &live::LogRange| range_bits(r.low, r.span, r.floor_low, r.high);
        let got = live::log_range(&plane).expect("nothing refuses");
        assert_eq!(live_bits(&got), bits_of(&want), "{size:?}, round {round}");
        moved += usize::from(want.floor_low != want.low);
        let (bins, range) = live::local_histogram(&plane).expect("nothing refuses");
        let (own, own_range) = local::histogram(|| plane.iter().copied());
        assert_eq!(live_bits(&range), bits_of(&own_range), "{size:?}");
        let same = |bins: &[f64]| bins.iter().map(|&v| bit64(v)).collect::<Vec<_>>();
        assert!(same(&bins) == same(&own), "{size:?}, round {round}");
    }
    assert!(moved > 100, "{moved}");
}

#[test]
fn a_local_adaptation_matches() {
    let mut random = Random(804);
    let mut floors = 0;
    for round in 0..500 {
        let most = if round % 60 == 0 { 110 } else { 26 };
        let size = size(&mut random, most);
        let mut plane = light(&mut random, size);
        // A plane of the wrong size is refused after its pass.
        match random.below(40) {
            0 => plane.push([0.5; 4]),
            1 => drop(plane.pop()),
            _ => {}
        }
        let (asked, la) = request(&mut random);
        let span = random.unit() * 25.0 + 1.0;
        assert_eq!(
            live::local_epsilon(&asked, span).map(bit64),
            Ok(bit64(la.epsilon_level(span)))
        );
        let case = format!(
            "{} over {size:?}, round {round}",
            Value::from(asked.clone())
        );
        let whole = same_run(
            &mut random,
            &case,
            |control| {
                let (r, delta, floor, mapped) =
                    live::local_adapted(&asked, &plane, size, curve, control)?;
                Ok((
                    range_bits(r.low, r.span, r.floor_low, r.high),
                    delta.into_iter().map(bit).collect::<Vec<_>>(),
                    bit(floor),
                    plane_bits(mapped),
                ))
            },
            |job| {
                let adapted = local::adapt(&la, || plane.iter().copied(), size, job)?;
                let map = |(i, p): (usize, &[f32; 4])| {
                    let linear = [p[0], p[1], p[2]];
                    let [r, g, b] = local::map_pixel(&la, &adapted, i, &Srgb, linear);
                    [r, g, b, p[3]]
                };
                let mapped = plane.iter().enumerate().map(map).collect();
                let r = adapted.range;
                Ok((
                    range_bits(r.low, r.span, r.floor_low, r.high),
                    adapted.delta.iter().copied().map(bit).collect(),
                    bit(adapted.floor),
                    plane_bits(mapped),
                ))
            },
        );
        floors += usize::from(whole.is_some_and(|w| w.2 != 0));
    }
    assert!(floors > 20, "{floors}");
}

#[test]
fn a_local_map_matches_at_any_floor() {
    let mut random = Random(805);
    for round in 0..6000 {
        let (asked, la) = request(&mut random);
        let count = 1 + random.below(60);
        let plane: Vec<[f32; 4]> = (0..count)
            .map(|_| match random.below(5) {
                0 => random.components(),
                1 => std::array::from_fn(|_| (random.unit() - 0.4) * 0.01),
                _ => std::array::from_fn(|_| (random.unit() * 20.0 - 12.0).exp2()),
            })
            .collect();
        let (low, span) = (random.unit() * 20.0 - 20.0, 1.0 + random.unit() * 24.0);
        let range = (low, span, low + random.unit(), low + span);
        let floor = [0.0, 1e-6, 0.001, random.unit() * 0.01][random.below(4)];
        // A delta short of the plane reads as 0 past its end.
        let delta: Vec<f32> = (0..count - random.below(2))
            .map(|_| match random.below(20) {
                0 => EDGES[random.below(EDGES.len())],
                _ => random.unit() * 0.4 - 0.2,
            })
            .collect();
        let adapted = local::Adapted {
            range: local::LogRange {
                low: range.0,
                span: range.1,
                floor_low: range.2,
                high: range.3,
            },
            delta: delta.clone(),
            floor,
        };
        let own = live::LogRange {
            low: range.0,
            span: range.1,
            floor_low: range.2,
            high: range.3,
        };
        let want: Vec<[f32; 4]> = plane
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let [r, g, b] = local::map_pixel(&la, &adapted, i, &Srgb, [p[0], p[1], p[2]]);
                [r, g, b, p[3]]
            })
            .collect();
        let got =
            live::local_mapped(&asked, own, floor, delta, &plane, curve).expect("nothing refuses");
        assert!(
            plane_bits(got) == plane_bits(want),
            "{} at {floor}, round {round}",
            Value::from(asked)
        );
    }
}

#[test]
fn the_transfers_match() {
    let mut random = Random(806);
    let codes = (0..=65535).map(|code| f64::from(code) / 65535.0);
    let edges = EDGES.iter().map(|&v| f64::from(v));
    let numbers: Vec<f64> = codes
        .chain(edges)
        .chain([
            0.5,
            0.5_f64.next_up(),
            0.5_f64.next_down(),
            1e-300,
            f64::MAX,
        ])
        .chain((0..400_000).map(|_| match random.below(3) {
            0 => f64::from_bits(random.next()),
            1 => unit(&mut random) * 12_000.0,
            _ => unit(&mut random),
        }))
        .collect();
    for v in numbers {
        assert_eq!(
            bit64(hdr_transfer::pq_eotf_nits(v)),
            bit64(hdr_transfer_oracle::pq_eotf_nits(v)),
            "the light of {v:?}"
        );
        assert_eq!(
            bit64(hdr_transfer::pq_signal(v)),
            bit64(hdr_transfer_oracle::pq_signal(v)),
            "the signal of {v:?}"
        );
        let rgb = [v, unit(&mut random), unit(&mut random)];
        let luma = match random.below(3) {
            0 => [0.2627, 0.678, 0.0593],
            1 => [0.0; 3],
            _ => std::array::from_fn(|_| unit(&mut random)),
        };
        for transfer in [HdrTransfer::Pq, HdrTransfer::Hlg] {
            assert_eq!(
                bits64(hdr_transfer::signal_to_linear(transfer, rgb, luma)),
                bits64(hdr_transfer_oracle::signal_to_linear(transfer, rgb, luma)),
                "{transfer:?} {rgb:?}, {luma:?}"
            );
        }
        assert_eq!(
            bits64(hdr_transfer::linear_to_pq_signal(rgb)),
            bits64(hdr_transfer_oracle::linear_to_pq_signal(rgb)),
            "{rgb:?}"
        );
    }
}
