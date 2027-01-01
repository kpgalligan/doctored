//! The Magnetic Lasso's tracer in `blood/edge_trace.blood`, `blood/edge_trace_corridor.blood`,
//! `blood/edge_trace_cost.blood` and `blood/edge_map.blood` against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit: the vertices, and what they hide: the corridor and its neighbours, the
//! distances, the unit costs, every entry the queue gave up in its order, the final costs and predecessors, and what
//! an edge map holds after each trace.

use doctored_core::blood::probe_edges::{self as live, Map, Request};
use doctored_core::pixels::RgbaImage;

use crate::edge_map_oracle::DrEdgeMap;
use crate::edge_trace_corridor_oracle::Capsule;
use crate::edge_trace_oracle::{self as oracle, TraceEnd, TraceParams};
use crate::random_bits::{bit, bit64, bits, bits64, Random};

/// In [0, 1), 53 bits.
fn unit(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

/// A picture with edges to follow: hard and soft discs, hatching along any direction, blocks, ramps, noise in a few
/// codes, any bytes, or one color; its alpha whole, a cutout's, or anything.
fn picture(random: &mut Random, w: u32, h: u32) -> RgbaImage {
    let kind = random.below(8);
    let alpha = random.below(4);
    let (cx, cy) = (unit(random) * f64::from(w), unit(random) * f64::from(h));
    let r = 2.0 + unit(random) * f64::from(w.min(h));
    let turn = unit(random) * std::f64::consts::TAU;
    let period = 2.0 + unit(random) * 9.0;
    let soft = [0.0, 1.0, 4.0][random.below(3)];
    let inks: [[u8; 4]; 2] =
        std::array::from_fn(|_| random.next().to_le_bytes()[..4].try_into().unwrap());
    let mut image = RgbaImage::new(w, h);
    for (x, y, p) in image.enumerate_pixels_mut() {
        let (dx, dy) = (f64::from(x) + 0.5 - cx, f64::from(y) + 0.5 - cy);
        let away = dx.hypot(dy) - r;
        let along = dx * turn.cos() + dy * turn.sin();
        let share = match kind {
            0 | 1 if soft == 0.0 => f64::from(u8::from(away < 0.0)),
            0 | 1 => (0.5 - away / soft).clamp(0.0, 1.0),
            2 => f64::from(u8::from(along.rem_euclid(period) < period / 2.0)),
            3 => f64::from((x / 5 + y / 7) % 2),
            4 => (along / f64::from(w + h) + 0.5).clamp(0.0, 1.0),
            5 => random.below(4) as f64 / 3.0,
            6 => unit(random),
            _ => 1.0,
        };
        let mix = |c: usize| {
            let (a, b) = (f64::from(inks[0][c]), f64::from(inks[1][c]));
            (a + (b - a) * share).round() as u8
        };
        p.0 = [mix(0), mix(1), mix(2), mix(3)];
        p.0[3] = match alpha {
            0 | 1 => 255,
            2 => {
                if away < 0.0 {
                    255
                } else {
                    0
                }
            }
            _ => p.0[3],
        };
    }
    image
}

/// A point of the image: anywhere, a pixel's center, a corner of one, or on the far edges.
fn point(random: &mut Random, size: (u32, u32)) -> [f64; 2] {
    let mut along = |side: u32| {
        let v = unit(random) * f64::from(side);
        match random.below(8) {
            0 => v.floor() + 0.5,
            1 => v.floor(),
            2 => f64::from(side),
            3 => 0.0,
            _ => v,
        }
    };
    [along(size.0), along(size.1)]
}

/// A trail from about `from`: a walk, a loop home, one point again and again, or points anywhere.
fn trail(random: &mut Random, from: [f64; 2], size: (u32, u32)) -> Vec<[f64; 2]> {
    let inside = |p: [f64; 2]| {
        [
            p[0].clamp(0.0, f64::from(size.0)),
            p[1].clamp(0.0, f64::from(size.1)),
        ]
    };
    let count = 1 + random.below(24);
    match random.below(8) {
        0..=2 => {
            let reach = 1.0 + unit(random) * f64::from(size.0.min(size.1)) * 0.6;
            let phase = unit(random) * std::f64::consts::TAU;
            let center = [from[0] - reach * phase.cos(), from[1] - reach * phase.sin()];
            let at = |k: usize| {
                let turn = phase + std::f64::consts::TAU * (k + 1) as f64 / count as f64;
                inside([
                    center[0] + reach * turn.cos(),
                    center[1] + reach * turn.sin(),
                ])
            };
            (0..count).map(at).collect()
        }
        3 => vec![from; count],
        4 => (0..count).map(|_| point(random, size)).collect(),
        _ => {
            let mut at = from;
            let step = [0.4, 3.0, 12.0][random.below(3)];
            let mut heading = unit(random) * std::f64::consts::TAU;
            (0..count)
                .map(|_| {
                    heading += unit(random) - 0.5;
                    at = inside([at[0] + step * heading.cos(), at[1] + step * heading.sin()]);
                    at
                })
                .collect()
        }
    }
}

fn request(random: &mut Random, size: (u32, u32)) -> Request {
    let from = point(random, size);
    Request {
        from,
        trail: trail(random, from, size),
        end: (random.below(2) == 0).then(|| point(random, size)),
        width: match random.below(8) {
            // Under 1, which no parsed request holds, a point's own pixel can lie outside and pixels touch at
            // corners alone.
            0 => 0.2 + unit(random) * 0.9,
            1 => 1.0,
            2 => f64::from(1.0 + random.unit() * 60.0),
            _ => f64::from(1.0 + random.unit() * 12.0),
        },
        contrast: [1.0, 10.0, 100.0, f64::from(1.0 + random.unit() * 60.0)][random.below(4)],
        frequency: [0.0, 57.0, 100.0, f64::from(random.unit() * 100.0)][random.below(4)],
    }
}

fn params(r: &Request) -> TraceParams {
    TraceParams {
        from: r.from,
        trail: r.trail.clone(),
        end: r.end.map_or(TraceEnd::Snap, TraceEnd::Point),
        width: r.width,
        contrast: r.contrast,
        frequency: r.frequency,
    }
}

type Bits = Result<(Vec<[u32; 2]>, Option<usize>, u64), String>;

fn traced(image: &RgbaImage, map: Option<&Map>, r: &Request) -> Bits {
    let (points, fasten, px) = live::trace(image, map, r)?;
    Ok((points.into_iter().map(bits).collect(), fasten, px))
}

fn wanted(image: &RgbaImage, map: Option<&DrEdgeMap>, r: &Request) -> Bits {
    let t = oracle::trace(image, map, &params(r))?;
    Ok((
        t.vertices.into_iter().map(bits).collect(),
        t.fasten,
        t.corridor_px,
    ))
}

/// Both maps hold the same tiles in the same slots, and the same samples at every pixel of the image in them.
fn same_map(image: &RgbaImage, map: &Map, want: &DrEdgeMap, case: &str) {
    assert_eq!(map.cached(), want.cached(), "{case}: samples held");
    let (slots, samples) = map.held(image).unwrap();
    let (want_slots, want_samples) = want.held();
    assert_eq!(slots, want_slots, "{case}: slots");
    let (w, h) = image.dimensions();
    let across = w.div_ceil(16) as usize;
    for (tile, &slot) in slots.iter().enumerate() {
        if slot == u32::MAX {
            continue;
        }
        let (x0, y0) = ((tile % across) as u32 * 16, (tile / across) as u32 * 16);
        for y in 0..(h - y0).min(16) {
            for x in 0..(w - x0).min(16) {
                let at = slot as usize * 256 + (y * 16 + x) as usize;
                let (got, want) = (samples[at], want_samples[at]);
                assert_eq!(bits(got), bits(want), "{case}: ({}, {})", x0 + x, y0 + y);
            }
        }
    }
}

#[test]
fn a_trace_and_its_map_match() {
    let mut random = Random(1300);
    let (mut fastened, mut vertices, mut refused, mut dropped) = (0, 0, [0; 3], 0);
    for case in 0..700 {
        let size = (1 + random.below(150) as u32, 1 + random.below(150) as u32);
        let image = picture(&mut random, size.0, size.1);
        // Room for one tile, a few, or all of them.
        let cap = [0, 256, 700, 2048, usize::MAX / 2][random.below(5)];
        let (map, want_map) = (Map::new(&image, cap), DrEdgeMap::with_cap(&image, cap));
        let mut held = 0;
        for turn in 0..6 {
            let r = request(&mut random, size);
            let case = format!("case {case}.{turn}: {size:?} {r:?}");
            let want = wanted(&image, None, &r);
            assert_eq!(
                wanted(&image, Some(&want_map), &r),
                want,
                "{case}: the oracle"
            );
            // No map, one never used, and one that holds what the traces before left.
            assert_eq!(traced(&image, None, &r), want, "{case}: no map");
            let cold = Map::new(&image, usize::MAX / 2);
            assert_eq!(traced(&image, Some(&cold), &r), want, "{case}: a cold map");
            assert_eq!(traced(&image, Some(&map), &r), want, "{case}: a warm map");
            same_map(&image, &map, &want_map, &case);
            dropped += u32::from(map.cached() < held);
            held = map.cached();
            match want {
                Ok((points, fasten, _)) => {
                    vertices += points.len();
                    fastened += u32::from(fasten.is_some());
                }
                Err(why) if why.contains("outside its corridor") => refused[0] += 1,
                Err(why) if why.contains("no path") => refused[1] += 1,
                Err(why) => panic!("{case}: {why}"),
            }
        }
        if case % 10 == 0 {
            // A trace that never came back drops the tiles, and the next one is the same.
            map.interrupted(&image);
            assert_eq!(map.cached(), 0);
            let r = request(&mut random, size);
            assert_eq!(traced(&image, Some(&map), &r), wanted(&image, None, &r));
        }
    }
    // Wider than any trace may be: refused with its count, before a sample is read.
    let image = RgbaImage::from_pixel(2600, 520, doctored_core::pixels::Rgba([9, 9, 9, 255]));
    let r = Request {
        from: [10.0, 260.0],
        trail: vec![[2590.0, 250.5]],
        end: None,
        width: 256.0,
        contrast: 10.0,
        frequency: 57.0,
    };
    let map = Map::new(&image, usize::MAX / 2);
    let want = wanted(&image, None, &r);
    assert!(want.as_ref().is_err_and(|why| why.contains("limit")));
    assert_eq!(traced(&image, Some(&map), &r), want);
    assert_eq!(map.cached(), 0);
    refused[2] += 1;
    let seen = format!("{fastened} {vertices} {refused:?} {dropped}");
    assert!(
        fastened > 800 && vertices > 30_000 && refused[0] > 40 && refused[1] > 5 && dropped > 100,
        "{seen}"
    );
}

#[test]
fn a_legs_search_matches() {
    let mut random = Random(1301);
    let (mut visits, mut ties, mut snapped, mut unreached) = (0, 0, 0, 0);
    for case in 0..2500 {
        let size = (1 + random.below(120) as u32, 1 + random.below(120) as u32);
        let image = picture(&mut random, size.0, size.1);
        let r = request(&mut random, size);
        let case = format!("case {case}: {size:?} {r:?}");
        let p = params(&r);
        let want_map = DrEdgeMap::new(&image);
        let want = {
            let mut samples = want_map.samples(&image).unwrap();
            oracle::whole_leg(&mut samples, &image, &p, p.from, &p.trail, &p.end)
        };
        let map = Map::new(&image, usize::MAX / 2);
        for warmth in ["cold", "warm"] {
            let case = format!("{case}: {warmth}");
            let got = live::leg(&image, &map, &r, (size.0 * size.1) as usize);
            let want = match (&got, &want) {
                (Err(got), Err(want)) => {
                    assert_eq!(got, want, "{case}");
                    continue;
                }
                (_, Ok(want)) => want,
                (Ok(_), Err(want)) => panic!("{case}: {want}"),
            };
            let got = got.unwrap_or_else(|why| panic!("{case}: {why}"));
            let pixels: Vec<_> = want.corridor.pixels.iter().map(|&(x, y)| [x, y]).collect();
            assert_eq!(got.pixels, pixels, "{case}: the corridor");
            assert_eq!(got.neighbours, want.corridor.neighbours, "{case}");
            let narrow = |v: &[f32]| v.iter().map(|&v| bit(v)).collect::<Vec<_>>();
            let wide = |v: &[f64]| v.iter().map(|&v| bit64(v)).collect::<Vec<_>>();
            assert_eq!(
                narrow(&got.distance),
                narrow(&want.distance),
                "{case}: distances"
            );
            for (i, (got, want)) in got.unit.iter().zip(&want.unit).enumerate() {
                assert_eq!(bits64(*got), bits64(*want), "{case}: the cost of pixel {i}");
            }
            assert_eq!(
                got.ends,
                [want.start as u64, want.end as u64],
                "{case}: ends"
            );
            let taken: Vec<_> = want.visits.iter().map(|&(b, q)| [b, q as u64]).collect();
            assert_eq!(got.visits, taken, "{case}: the order of the visits");
            assert_eq!(wide(&got.dist), wide(&want.dist), "{case}: costs");
            let prev: Vec<_> = want.prev.iter().map(|&q| q as u64).collect();
            assert_eq!(got.prev, prev, "{case}: predecessors");
            let path: Vec<_> = want.path.iter().map(|&q| q as u64).collect();
            assert_eq!(got.path, path, "{case}: the path");
        }
        same_map(&image, &map, &want_map, &case);
        if let Ok(leg) = &want {
            visits += leg.visits.len();
            ties += leg.visits.windows(2).filter(|p| p[0].0 == p[1].0).count();
            snapped += u32::from(r.end.is_none());
            unreached += u32::from(leg.distance.iter().any(|d| d.is_infinite()));
        }
    }
    let seen = format!("{visits} {ties} {snapped} {unreached}");
    assert!(
        visits > 1_000_000 && ties > 10_000 && snapped > 900,
        "{seen}"
    );
}

#[test]
fn a_capsules_rows_match() {
    let mut random = Random(1302);
    let (mut met, mut missed) = (0, 0);
    for case in 0..400_000 {
        let size = (1 + random.below(300) as u32, 1 + random.below(300) as u32);
        let a = point(&mut random, size);
        let b = match random.below(6) {
            0 => a,
            1 => [a[0], point(&mut random, size)[1]],
            2 => [point(&mut random, size)[0], a[1]],
            3 => [
                a[0] + unit(&mut random) * 1e-9,
                a[1] - unit(&mut random) * 1e-9,
            ],
            _ => point(&mut random, size),
        };
        let r = [1.0, 10.0, 0.2 + unit(&mut random) * 40.0][random.below(3)];
        let (low, high) = (a[1].min(b[1]) - r, a[1].max(b[1]) + r);
        let cy = match random.below(8) {
            0 => low,
            1 => high,
            2 => low - 1.0,
            3 => a[1],
            _ => (low + unit(&mut random) * (high - low)).floor() + 0.5,
        };
        let want = Capsule::new(a, b, r).row(cy).map(|(lo, hi)| [lo, hi]);
        let got = live::capsule_row([a, b], r, cy);
        assert_eq!(
            got.map(bits64),
            want.map(bits64),
            "case {case}: {a:?} {b:?} {r} {cy}"
        );
        met += u32::from(want.is_some());
        missed += u32::from(want.is_none());
    }
    assert!(met > 250_000 && missed > 20_000, "{met} {missed}");
}

#[test]
fn the_fastening_and_the_simplifying_match() {
    let mut random = Random(1303);
    let same = |f: f64| {
        let (got, want) = (live::fasten_distance(f), oracle::fasten_distance(f));
        assert_eq!(got.map(bit64), want.map(bit64), "{f}");
    };
    // Every f32 a Frequency slider can send to a thousandth, and any between.
    for step in 0..=100_000 {
        same(f64::from(step as f32 / 1000.0));
    }
    for _ in 0..400_000 {
        same(f64::from(random.unit() * 100.0));
    }
    for v in [
        0.0, -0.0, -1.0, 1.0, 57.0, 56.999_996, 57.000_004, 100.0, 101.0, 0.5,
    ] {
        same(v);
    }
    for case in 0..400_000 {
        let size = [(8, 8), (300, 200), (30_000, 20_000)][random.below(3)];
        let mut near = || point(&mut random, size).map(|v| v as f32);
        let (p, a, b) = (near(), near(), near());
        let b = if case % 16 == 0 { a } else { b };
        assert_eq!(
            bit64(live::segment_distance(p, a, b)),
            bit64(oracle::segment_distance(p, a, b)),
            "{p:?} {a:?} {b:?}"
        );
    }
}
