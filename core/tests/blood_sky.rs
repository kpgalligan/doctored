//! Sky Replacement's kernels in `blood/` against the Rust they replaced (`common/sky_*_oracle.rs`), bit for bit: the
//! placement, the statistics, each output pixel, the decontamination and both outputs from the refined mask on, with
//! the binary64 sums, reads and solves an f32 hides.

use doctored_core::blood::probe::sky::{self as live, Cells, Masks, Params, Placement};
use serde_json::json;

use crate::job_oracle::{Job, JobContext};
use crate::kernel_parity::{plane, plane_bits, same_run, size};
use crate::random_bits::{bit64, bits, bits64, Random, EDGES};
use crate::sampling_radial_oracle::sample_exact;
use crate::sky_decontaminate_oracle::Decontamination;
use crate::sky_harmonize_oracle::{self as oracle, LightingMode, SkyParams, SkyPlacement};
use crate::{sky_group_oracle, sky_harmonize_oracle};

fn wide(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

fn area(size: (u32, u32)) -> usize {
    size.0 as usize * size.1 as usize
}

/// Random parameters as both sides take them; each slider is at an end now and then.
fn params(random: &mut Random) -> (Params, SkyParams) {
    let mut slider = |low: f32, high: f32| match random.below(6) {
        0 => low,
        1 => high,
        2 => 0.0f32.clamp(low, high),
        _ => low + random.unit() * (high - low),
    };
    let mut p = SkyParams {
        shift_edge: slider(-100.0, 100.0),
        fade_edge: slider(0.0, 100.0),
        brightness: slider(-100.0, 100.0),
        temperature: slider(-100.0, 100.0),
        scale: slider(25.0, 400.0),
        flip: false,
        offset: [slider(-1.0, 1.0), slider(-1.0, 1.0)],
        lighting_mode: LightingMode::Multiply,
        lighting: slider(0.0, 100.0),
        color_adjustment: slider(0.0, 100.0),
        edge_lighting: slider(0.0, 100.0),
        decontaminate: false,
    };
    p.flip = random.below(2) == 0;
    p.decontaminate = random.below(2) == 0;
    if random.below(2) == 0 {
        p.lighting_mode = LightingMode::Screen;
    }
    if random.below(3) > 0 {
        (p.brightness, p.temperature) = (0.0, 0.0);
    }
    let text = json!({
        "shift_edge": p.shift_edge, "fade_edge": p.fade_edge, "brightness": p.brightness,
        "temperature": p.temperature, "scale": p.scale, "flip": p.flip, "offset": p.offset,
        "lighting_mode": if p.lighting_mode == LightingMode::Screen { "screen" } else { "multiply" },
        "lighting": p.lighting, "color_adjustment": p.color_adjustment,
        "edge_lighting": p.edge_lighting, "decontaminate": p.decontaminate,
    });
    (Params::parse(&text.to_string()).expect("valid"), p)
}

/// A model's coverage: a soft horizon across the picture, pure on either side, or noise.
fn coverage(random: &mut Random, size: (u32, u32)) -> Vec<u16> {
    if random.below(6) == 0 {
        return (0..area(size)).map(|_| random.next() as u16).collect();
    }
    let horizon = random.unit() * size.1 as f32;
    let soft = 1.0 + random.unit() * 9.0;
    let tilt = random.unit() - 0.5;
    (0..area(size))
        .map(|i| {
            let (x, y) = (i % size.0 as usize, i / size.0 as usize);
            let from = horizon + tilt * x as f32 - y as f32;
            ((from / soft + 0.5).clamp(0.0, 1.0) * 65535.0) as u16
        })
        .collect()
}

fn sky_bytes(random: &mut Random, size: (u32, u32)) -> Vec<u8> {
    (0..area(size) * 4).map(|_| random.next() as u8).collect()
}

#[test]
fn the_edge_radii_and_the_offset_match() {
    let mut random = Random(1200);
    let side = |random: &mut Random| 1 + (random.next() as u32 >> (17 + random.below(14)));
    for case in 0..300_000 {
        let (live_p, p) = params(&mut random);
        let canvas = (side(&mut random), side(&mut random));
        let other = (side(&mut random), side(&mut random));
        let want = oracle::edge_radii(canvas, other, &p);
        let got = live::edge_radii(canvas, other, &live_p);
        assert_eq!(
            bits([got.0, got.1, got.2]),
            bits([want.0, want.1, want.2]),
            "case {case}: {p:?}"
        );
        let scale = 25.0 + wide(&mut random) * 375.0;
        let offset = [wide(&mut random) * 3.0 - 1.5, wide(&mut random) * 3.0 - 1.5];
        let want = oracle::clamp_offset(canvas, other, scale, offset);
        let got = live::clamp_offset(canvas, other, scale, offset);
        assert_eq!(
            bits64(got),
            bits64(want),
            "{canvas:?} {other:?} {scale} {offset:?}"
        );
        let want = SkyPlacement::new(Vec::new(), other, canvas, &p);
        let got = Placement::new(Vec::new(), other, canvas, &live_p).numbers();
        assert_eq!(
            bits64(got),
            bits64([want.s, want.origin.0, want.origin.1]),
            "{canvas:?} {other:?} {p:?}"
        );
    }
}

#[test]
fn a_coverage_on_another_grid_matches() {
    let mut random = Random(1201);
    for case in 0..160 {
        let (grid, to) = (size(&mut random, 60), size(&mut random, 90));
        let to = if case % 20 == 0 { grid } else { to };
        let plane = coverage(&mut random, grid);
        same_run(
            &mut random,
            &format!("case {case}, {grid:?} to {to:?}"),
            |control| live::coverage_at(&plane, grid, to, control),
            |job| oracle::coverage_at(&plane, grid, to, job),
        );
        let read = |i: usize| {
            let c = f32::from(plane[i]) / 65535.0;
            [c, c, c, 1.0]
        };
        for _ in 0..300 {
            let at = (
                (wide(&mut random) * 1.2 - 0.1) * f64::from(grid.0),
                (wide(&mut random) * 1.2 - 0.1) * f64::from(grid.1),
            );
            let cells = (grid.0 as usize, grid.1 as usize);
            let want = sample_exact(&read, cells, at, true)[0];
            let got = live::coverage_sample(&plane, grid, at);
            assert_eq!(bit64(got), bit64(want), "case {case}: {at:?}");
        }
    }
}

#[test]
fn the_adjusted_sky_and_its_placed_read_match() {
    let mut random = Random(1202);
    for case in 0..140 {
        let at = size(&mut random, 80);
        let sky = sky_bytes(&mut random, at);
        let given = if case % 30 == 0 { &sky[1..] } else { &sky[..] };
        let (live_p, p) = params(&mut random);
        let adjusted = same_run(
            &mut random,
            &format!("case {case}, {at:?}, {} {}", p.brightness, p.temperature),
            |control| live::adjusted_sky(given, at, &live_p, control).map(plane_bits),
            |job| oracle::adjusted_sky(given, at, &p, job).map(plane_bits),
        );
        let Some(sky) = adjusted else { continue };
        let sky: Vec<[f32; 4]> = sky.into_iter().map(|p| p.map(f32::from_bits)).collect();
        let canvas = size(&mut random, 200);
        let want = SkyPlacement::new(sky.clone(), at, canvas, &p);
        let got = Placement::new(sky.clone(), at, canvas, &live_p);
        for _ in 0..500 {
            let x = random.below(canvas.0 as usize);
            let y = random.below(canvas.1 as usize);
            // `SkyPlacement::sample`'s position, for the read before it is f32.
            let (sw, sh) = (f64::from(at.0), f64::from(at.1));
            let mut u = (x as f64 + 0.5 - want.origin.0) / want.s + sw / 2.0;
            let v = (y as f64 + 0.5 - want.origin.1) / want.s;
            if p.flip {
                u = sw - u;
            }
            let k = sample_exact(&|i| sky[i], (at.0 as usize, at.1 as usize), (u, v), true);
            assert!(k[1] as f32 == want.sample(x as u32, y as u32)[1] && sh > 0.0);
            assert_eq!(bits64(got.sample(x, y)), bits64(k), "case {case}: {x} {y}");
        }
    }
}

#[test]
fn the_statistics_match() {
    let mut random = Random(1203);
    let mut none = 0;
    for case in 0..260 {
        let at = size(&mut random, 90);
        let picture = plane(&mut random, at);
        let mut m = coverage(&mut random, at);
        if case % 12 == 0 {
            m.fill(0);
        }
        let (live_p, p) = params(&mut random);
        let sky_size = size(&mut random, 40);
        let sky: Vec<[f32; 4]> = (0..area(sky_size))
            .map(|_| [random.unit(), random.unit(), random.unit(), 1.0])
            .collect();
        let want = SkyPlacement::new(sky.clone(), sky_size, at, &p);
        let got = Placement::new(sky, sky_size, at, &live_p);
        let read = |i: usize| picture[i];
        let answer = same_run(
            &mut random,
            &format!("case {case}, {at:?}"),
            |control| Ok(live::harmony(read, &m, &got, at, control)?.map(bits)),
            |job| {
                let h = oracle::harmony(read, &m, &want, at, job)?;
                Ok([bits(h.sky_mean), bits(h.cast_shift)])
            },
        );
        none += usize::from(answer.is_none());
        // The sums before they are divided and rounded.
        let mut sums = [0.0f64; 7];
        for (i, &c) in m.iter().enumerate() {
            let weight = f64::from(c) / 65535.0 * f64::from(picture[i][3]);
            if c == 0 || weight <= 0.0 {
                continue;
            }
            let k = want.sample(i as u32 % at.0, i as u32 / at.0);
            sums[0] += weight;
            for ch in 0..3 {
                sums[1 + ch] += weight * f64::from(k[ch]);
                sums[4 + ch] += weight * f64::from(picture[i][ch]);
            }
        }
        let summed = live::weighed(read, &m, &got, at.0 as usize);
        assert_eq!(bits64(summed), bits64(sums), "case {case}");
    }
    assert!((15..130).contains(&none), "{none}");
}

#[test]
fn an_output_pixel_and_the_curves_match() {
    let mut random = Random(1204);
    for _ in 0..24_000 {
        let (live_p, p) = params(&mut random);
        for _ in 0..50 {
            let any = random.below(4) == 0;
            let mut v = || {
                if any {
                    random.component()
                } else {
                    random.unit()
                }
            };
            let fg = [v(), v(), v(), v()];
            let sky = [v(), v(), v()];
            let masks = [v(), v()];
            let harmony = [[v(), v(), v()], [v() - v(), v() - v(), v() - v()]];
            let of = oracle::Harmony {
                sky_mean: harmony[0],
                cast_shift: harmony[1],
            };
            let want = oracle::pixel(fg, sky, masks[0], masks[1], &of, &p);
            let got = live::pixel(fg, sky, masks, harmony, &live_p);
            assert_eq!(
                bits(got),
                bits(want),
                "{fg:?} {sky:?} {masks:?} {harmony:?} {p:?}"
            );
            let want = sky_group_oracle::foreground_curves(&of);
            let got = live::curves(harmony);
            let plain = |c: [[[f64; 2]; 2]; 3]| c.map(|c| c.map(bits64));
            assert_eq!(plain(got[0]), plain(want.color), "{harmony:?}");
            assert_eq!(plain(got[1]), plain(want.lighting), "{harmony:?}");
        }
    }
    for edge in EDGES {
        let harmony = [[edge; 3], [edge; 3]];
        let of = sky_harmonize_oracle::Harmony {
            sky_mean: harmony[0],
            cast_shift: harmony[1],
        };
        let want = sky_group_oracle::foreground_curves(&of);
        assert_eq!(
            live::curves(harmony)[0].map(|c| c.map(bits64)),
            want.color.map(|c| c.map(bits64))
        );
    }
}

#[test]
fn the_decontamination_matches() {
    let mut random = Random(1205);
    let mut banded = 0;
    for case in 0..260 {
        let at = if case % 20 == 0 {
            (170, 9)
        } else {
            size(&mut random, 90)
        };
        let picture = plane(&mut random, at);
        let mut m0 = coverage(&mut random, at);
        match random.below(8) {
            0 => m0.fill(65535),
            1 => m0.fill(random.below(2000) as u16),
            _ => {}
        }
        let read = |i: usize| picture[i];
        let whole = |sky: &[[f64; 4]], fore: &[[f64; 4]], totals: [[f64; 4]; 2]| {
            let cells = |c: &[[f64; 4]]| c.iter().map(|&v| bits64(v)).collect::<Vec<_>>();
            (cells(sky), cells(fore), totals.map(bits64))
        };
        same_run(
            &mut random,
            &format!("case {case}, {at:?}"),
            |control| {
                let cells = Cells::new(read, &m0, at, control)?;
                let (sky, fore, totals) = cells.sums();
                Ok(whole(sky, fore, totals))
            },
            |job| {
                let d = Decontamination::new(read, &m0, at, job)?;
                Ok(whole(&d.sky, &d.fore, [d.sky_total, d.fore_total]))
            },
        );
        let job = Job::default();
        let want = Decontamination::new(read, &m0, at, JobContext::new(&job)).expect("no cancel");
        let got = Cells::new(read, &m0, at, &Default::default()).expect("no cancel");
        for _ in 0..500 {
            let (x, y) = (random.below(at.0 as usize), random.below(at.1 as usize));
            let i = y * at.0 as usize + x;
            let own = [
                m0[i],
                random.below(2000) as u16 + 700,
                65535,
                49_151,
                49_152,
            ];
            let pair = [
                own[random.below(5)],
                [random.next() as u16, 0, 65535][random.below(3)],
            ];
            let place = (x as u32, y as u32);
            let solved = got.solved(place, picture[i], pair);
            let fg = picture[i];
            let inside = Decontamination::in_band(pair[0], pair[1], fg[3]);
            let want = if inside {
                want.solved(place.0, place.1, fg, pair[0])
            } else {
                [fg[0], fg[1], fg[2]].map(f64::from)
            };
            assert_eq!(bits64(solved), bits64(want), "case {case}: {place:?}");
            banded += usize::from(inside);
        }
    }
    assert!(banded > 20_000, "{banded}");
}

#[test]
fn both_outputs_match() {
    let mut random = Random(1206);
    let mut refused = 0;
    for case in 0..320 {
        let at = if case % 20 == 0 {
            (150, 60)
        } else {
            size(&mut random, 70)
        };
        let picture = plane(&mut random, at);
        let m0 = coverage(&mut random, at);
        // Stands for the refine: the model's coverage moved and softened by another horizon.
        let m = if case % 15 == 0 {
            vec![0; area(at)]
        } else {
            coverage(&mut random, at)
        };
        let (live_p, p) = params(&mut random);
        let edge = (p.edge_lighting > 0.0).then(|| coverage(&mut random, at));
        let sky_size = size(&mut random, 50);
        let sky = sky_bytes(&mut random, sky_size);
        let masks = Masks {
            m0: &m0,
            m: &m,
            edge: edge.as_deref(),
        };
        let read = |i: usize| picture[i];
        let name = format!("case {case}, {at:?}, {p:?}");
        let answer = same_run(
            &mut random,
            &name,
            |control| {
                live::replace(read, at, &masks, (&sky, sky_size), &live_p, control).map(plane_bits)
            },
            |job| {
                let mut out = Vec::new();
                let write = |_, pixel: [f32; 4]| out.push(pixel);
                let (m, edge) = (m.clone(), edge.clone());
                oracle::replace(read, at, &m0, m, edge, &sky, sky_size, &p, job, write)?;
                Ok(plane_bits(out))
            },
        );
        refused += usize::from(answer.is_none());
        same_run(
            &mut random,
            &name,
            |control| {
                let (skies, edges) =
                    live::group_planes(read, at, &masks, (&sky, sky_size), &live_p, control)?;
                let edges = edges.into_iter().map(|(p, inside)| (bits(p), inside));
                Ok((plane_bits(skies), edges.collect::<Vec<_>>()))
            },
            |job| {
                let (m, edge) = (m.clone(), edge.clone());
                let made = oracle::prepare(read, at, &m0, m, edge, &sky, sky_size, &p, job)?;
                let (mut skies, mut edges) = (Vec::new(), Vec::new());
                let range = job.range(0.75, 0.9);
                sky_group_oracle::sky_planes(&made, at, &p, range, |_, [r, g, b], mask| {
                    skies.push([r, g, b, mask]);
                })?;
                let range = job.range(0.9, 1.0);
                sky_group_oracle::edge_planes(read, &m0, &made, at, range, |_, p, inside| {
                    edges.push((bits(p), inside));
                })?;
                Ok((plane_bits(skies), edges))
            },
        );
    }
    assert!((10..150).contains(&refused), "{refused}");
}
