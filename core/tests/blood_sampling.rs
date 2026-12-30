//! The shared sampling in `blood/` against the Rust it replaced (`common/<module>_oracle.rs`), bit for
//! bit: the accumulators, the kernels, the walks, the resizes, the plane blends and the thumbnail
//! reducer, with their refusals, checkpoints, reports and cancels.

use doctored_core::blood::probe::blend::BlendMode;
use doctored_core::blood::probe::sampling as live;

use crate::job_oracle::JobContext;
use crate::kernel_parity::{plane, plane_bits, same_run, size, visible, wide_bits};
use crate::random_bits::{bit, bits, bits64, Random, EDGES};
use crate::sampling_linear_oracle::{self, LinearCodes};
use crate::sampling_oracle::{self, ColorRange, Kernel, Unorm};
use crate::sampling_walk_oracle::{self, Sampler, SourceMap};
use crate::{
    layer_detail_oracle, plane_scale_offset_oracle, plane_swatch_oracle, thumbnail_reduce_oracle,
};

fn kernel(code: i32) -> Kernel {
    [
        Kernel::Bilinear,
        Kernel::Bicubic,
        Kernel::Lanczos3,
        Kernel::Gaussian,
    ][code as usize]
}

/// Weights with a negative lobe, zeros and exact ones.
fn weights(random: &mut Random, count: usize) -> Vec<f32> {
    (0..count)
        .map(|_| match random.below(6) {
            0 => 0.0,
            1 => 1.0,
            _ => random.unit() * 1.3 - 0.3,
        })
        .collect()
}

#[test]
fn stored_samples_join_and_finish_the_same() {
    let mut random = Random(330);
    for v in EDGES
        .into_iter()
        .chain((0..=140_000).map(|i| i as f32 / 2.0))
        .chain((0..300_000).map(|_| f32::from_bits(random.next() as u32)))
    {
        let want = (u8::quantize(v), u16::quantize(v));
        assert_eq!(live::quantize(v), want, "{v:?}");
    }
    fn check<T: Unorm + std::fmt::Debug, const C: usize>(
        random: &mut Random,
        code: impl Fn(&mut Random) -> T,
        live: impl Fn(&[[T; C]], &[f32]) -> ([f32; C], [T; C]),
    ) {
        for _ in 0..250_000 {
            let count = random.below(9);
            let samples: Vec<[T; C]> = (0..count)
                .map(|_| std::array::from_fn(|_| code(random)))
                .collect();
            let weights = weights(random, count);
            let mut acc = [0.0; C];
            for (sample, &weight) in samples.iter().zip(&weights) {
                sampling_oracle::accumulate_planes(&mut acc, sample, weight);
            }
            let (got, pixel) = live(&samples, &weights);
            assert_eq!(bits(got), bits(acc), "{samples:?} by {weights:?}");
            assert_eq!(pixel, sampling_oracle::straight_planes(acc), "{acc:?}");
        }
    }
    let byte = |random: &mut Random| [0, 255, random.next() as u8][random.below(3)];
    let code = |random: &mut Random| [0, 65535, random.next() as u16][random.below(3)];
    check::<u8, 4>(&mut random, byte, live::stored8);
    check::<u16, 4>(&mut random, code, live::stored16);
    check::<u16, 5>(&mut random, code, live::stored16);
}

#[test]
fn float_samples_join_and_finish_the_same() {
    let mut random = Random(331);
    for _ in 0..600_000 {
        let count = random.below(5);
        let samples: Vec<[f32; 4]> = (0..count).map(|_| random.components()).collect();
        let weights = weights(&mut random, count);
        let (min, max) = visible(&mut random).unwrap_or(([0.0; 3], [1.0; 3]));
        let mut acc = [0.0; 4];
        for (sample, &weight) in samples.iter().zip(&weights) {
            sampling_oracle::accumulate_extended(&mut acc, sample, weight);
        }
        let (got, pixel) = live::extended(&samples, &weights, (min, max));
        assert_eq!(bits(got), bits(acc), "{samples:?} by {weights:?}");
        let want = sampling_oracle::straight_extended(acc, &ColorRange { min, max });
        assert_eq!(bits(pixel), bits(want), "{acc:?}");
    }
}

#[test]
fn a_kernel_weighs_its_taps_the_same() {
    let mut random = Random(332);
    let steps = (0..40_000).map(|i| f64::from(i) / 8192.0);
    let wild = [f64::NAN, f64::INFINITY, -f64::INFINITY, 1e300, -1e19, 1e9];
    let drawn: Vec<f64> = (0..500_000)
        .map(|_| f64::from(random.unit()) * 6000.0 - 50.0 + f64::from(random.unit()) * 1e-6)
        .collect();
    for s in steps.chain(wild).chain(drawn) {
        for code in 0..4 {
            let (mut single, mut precise, mut double) = ([0.0; 6], [0.0; 6], [0.0; 6]);
            let of = kernel(code);
            let first = of.weights(s, &mut single);
            let second = of.weights_precise(s, &mut precise);
            let third = of.weights_f64(s, &mut double);
            let (a, b, c) = live::weights(code, s);
            assert_eq!((a.0, bits(a.1)), (first, bits(single)), "{code} at {s:?}");
            assert_eq!((b.0, bits(b.1)), (second, bits(precise)), "{code} at {s:?}");
            assert_eq!(
                (c.0, bits64(c.1)),
                (third, bits64(double)),
                "{code} at {s:?}"
            );
        }
    }
}

/// The transfer `live::walk_linear` decodes and encodes through.
struct Squares;

impl LinearCodes<u16> for Squares {
    fn linear(&self, codes: [u16; 3]) -> [f32; 3] {
        codes.map(|c| (f32::from(c) / 65535.0) * (f32::from(c) / 65535.0))
    }
    fn codes(&self, linear: [f32; 3]) -> [u16; 3] {
        linear.map(|v| (v.sqrt() * 65535.0).round() as u16)
    }
}

/// The oracle's walk, with a storage's own closures.
fn walked<P: Copy, const C: usize>(
    (how, through): (&live::Walk, &live::Through),
    samples: &[P],
    blank: P,
    add: impl Fn(&mut [f32; C], P, f32),
    finish: impl Fn([f32; C]) -> P,
    job: JobContext,
) -> Result<Vec<P>, String> {
    let mut out = vec![blank; how.destination.0 as usize * how.destination.1 as usize];
    let read = |i: usize| samples[i];
    let write = |i: usize, p: P| out[i] = p;
    match through {
        live::Through::Map(inverse, offset, rows) => sampling_walk_oracle::resample_rows_into(
            how.source,
            how.destination,
            rows.clone(),
            &SourceMap::projective(inverse, *offset, (0, 0)),
            match how.kernel {
                code if code < 0 => Sampler::Nearest,
                code => Sampler::Kernel(kernel(code)),
            },
            read,
            add,
            finish,
            write,
            how.reports,
            how.precise,
            job,
        )?,
        live::Through::Resize => sampling_walk_oracle::resize_into(
            how.source,
            how.destination,
            kernel(how.kernel),
            read,
            add,
            finish,
            write,
            how.reports,
            job,
        )?,
    }
    Ok(out)
}

/// Runs one walk over every storage.
fn every_storage(random: &mut Random, how: &live::Walk, through: &live::Through) {
    let count = how.source.0 as usize * how.source.1 as usize;
    let case = format!("{how:?} {through:?}");
    let bytes: Vec<[u8; 4]> = (0..count)
        .map(|_| {
            let p = (random.next() as u32).to_le_bytes();
            [p[0], p[1], p[2], [0, 255, p[3]][random.below(3)]]
        })
        .collect();
    let ink: Vec<[u16; 5]> = (0..count)
        .map(|_| {
            let mut p = std::array::from_fn(|_| random.next() as u16);
            p[4] = [0, 65535, p[4]][random.below(3)];
            p
        })
        .collect();
    let codes: Vec<[u16; 4]> = ink.iter().map(|p| [p[0], p[1], p[2], p[4]]).collect();
    let mask: Vec<u16> = ink.iter().map(|p| p[4]).collect();
    let floats = plane(random, how.source);
    let with = (how, through);
    same_run(
        random,
        &case,
        |job| live::walk8(how, through, &bytes, job),
        |job| {
            let add = |acc: &mut [f32; 4], p: [u8; 4], w| {
                sampling_oracle::accumulate(acc, &p, w);
            };
            walked(with, &bytes, [7; 4], add, sampling_oracle::straight, job)
        },
    );
    same_run(
        random,
        &case,
        |job| live::walk_ink(how, through, &ink, job),
        |job| {
            let add = |acc: &mut [f32; 5], p: [u16; 5], w| {
                sampling_oracle::accumulate_planes(acc, &p, w);
            };
            let finish = sampling_oracle::straight_planes;
            walked(with, &ink, [7; 5], add, finish, job)
        },
    );
    same_run(
        random,
        &case,
        |job| live::walk_mask(how, through, &mask, job),
        |job| {
            let add = |acc: &mut [f32; 1], p: u16, w: f32| acc[0] += w * (f32::from(p) - 9.0);
            let finish = |acc: [f32; 1]| u16::quantize(acc[0] + 9.0);
            walked(with, &mask, 7, add, finish, job)
        },
    );
    same_run(
        random,
        &case,
        |job| live::walk_linear(how, through, &codes, job),
        |job| {
            let add = |acc: &mut [f32; 4], p, w| {
                sampling_linear_oracle::accumulate_linear(acc, p, w, &Squares);
            };
            let finish = |acc| sampling_linear_oracle::straight_linear(acc, &Squares);
            walked(with, &codes, [7; 4], add, finish, job)
        },
    );
    let visible = visible(random).unwrap_or(([0.0; 3], [1.0; 3]));
    same_run(
        random,
        &case,
        |job| live::walk_float(how, through, &floats, visible, job).map(plane_bits),
        |job| {
            let (min, max) = visible;
            let range = ColorRange { min, max };
            let add = |acc: &mut [f32; 4], p: [f32; 4], w| {
                sampling_oracle::accumulate_extended(acc, &p, w);
            };
            let finish = |acc| sampling_oracle::straight_extended(acc, &range);
            walked(with, &floats, [7.0; 4], add, finish, job).map(plane_bits)
        },
    );
}

#[test]
fn a_resample_matches_in_every_storage() {
    let mut random = Random(333);
    for round in 0..260 {
        let source = size(&mut random, 24);
        let long = round % 20 == 0;
        let destination = if long {
            (4000 + random.below(300) as u32, 3)
        } else {
            size(&mut random, 90)
        };
        let mut near = |v: f64, by: f64| v + (f64::from(random.unit()) - 0.5) * by;
        let scale = f64::from(source.0) / f64::from(destination.0);
        // Turned, scaled and sheared, sometimes with a horizon across it.
        let mut inverse = [
            near(scale, 1.2 * scale),
            near(0.0, 0.8),
            near(0.0, 9.0),
            near(0.0, 0.8),
            near(0.6, 1.2),
            near(0.0, 9.0),
            0.0,
            0.0,
            1.0,
        ];
        if round % 3 == 0 {
            (inverse[6], inverse[7]) = (near(0.0, 0.06), near(0.0, 0.06));
        }
        if round % 17 == 0 {
            // A whole-number move, whose weights are exact.
            inverse = [1.0, 0.0, 3.0, 0.0, 1.0, -2.0, 0.0, 0.0, 1.0];
        }
        let offset = (random.below(9) as i32 - 4, random.below(9) as i32 - 4);
        let start = random.below(destination.1 as usize) as u32;
        let rows = match random.below(3) {
            0 => start..start + 1 + random.below((destination.1 - start) as usize) as u32,
            _ => 0..destination.1,
        };
        let how = live::Walk {
            source,
            destination,
            kernel: random.below(5) as i32 - 1,
            precise: random.below(2) == 0,
            reports: random.below(2) == 0,
        };
        let through = live::Through::Map(inverse, offset, rows);
        every_storage(&mut random, &how, &through);
    }
}

#[test]
fn a_resize_matches_in_every_storage() {
    let mut random = Random(334);
    for round in 0..200 {
        // Deep reductions among them, whose taps outnumber a batch.
        let source = if round % 10 == 0 {
            (4200 + random.below(200) as u32, 5)
        } else {
            size(&mut random, 70)
        };
        let how = live::Walk {
            source,
            destination: size(&mut random, if round % 10 == 0 { 9 } else { 70 }),
            kernel: random.below(4) as i32,
            precise: false,
            reports: random.below(2) == 0,
        };
        every_storage(&mut random, &how, &live::Through::Resize);
        let fields: Vec<[f32; 3]> = plane(&mut random, source)
            .into_iter()
            .map(|p| [p[0], p[1], p[3]])
            .collect();
        same_run(
            &mut random,
            &format!("fields of {source:?} to {:?}", how.destination),
            |job| live::resize_fields(&fields, source, how.destination, job).map(plane_bits),
            |job| {
                sampling_oracle::resize_fields(&fields, source, how.destination, job)
                    .map(plane_bits)
            },
        );
    }
}

#[test]
fn a_mapped_walk_matches() {
    let mut random = Random(335);
    for round in 0..400 {
        let source = size(&mut random, 24);
        let destination = if round % 25 == 0 {
            (4000 + random.below(300) as u32, 2)
        } else {
            size(&mut random, 90)
        };
        let samples = plane(&mut random, source);
        let how = live::Walk {
            source,
            destination,
            kernel: random.below(4) as i32,
            precise: true,
            reports: true,
        };
        let bend = f64::from(random.unit()) * 0.7;
        // Some places are nowhere, one row's end is refused, and a map may poll for itself.
        let (polls, refuses) = (random.below(2) == 0, random.below(5) == 0);
        let last = f64::from(destination.0) - 0.5;
        let place = |x: f64, y: f64, poll: &dyn Fn() -> Result<(), String>| {
            if polls {
                poll()?;
            }
            if refuses && y > 1.0 && x == last {
                return Err("this map ends here".to_string());
            }
            Ok(match (x as u32 + y as u32) % 13 {
                0 => [f64::NAN, y],
                1 => [f64::INFINITY, -1e300],
                2 => [-1e18, 4.0],
                _ => [x * bend + y * 0.1, y * 0.8 - x * 0.05 + 2.0],
            })
        };
        same_run(
            &mut random,
            &format!("{how:?} bent {bend}, polls {polls}, refuses {refuses}"),
            |job| {
                let out = live::map(&how, &samples, &place, job)?;
                Ok(out.into_iter().map(bits64).collect::<Vec<_>>())
            },
            |job| {
                let mut out = vec![[7.0; 4]; (destination.0 * destination.1) as usize];
                sampling_walk_oracle::map_into::<_, _, 4>(
                    source,
                    destination,
                    kernel(how.kernel),
                    |x, y, job: JobContext| place(x, y, &|| job.check()),
                    |i| samples[i],
                    |acc, p: [f32; 4], w| (0..4).for_each(|c| acc[c] += w * f64::from(p[c])),
                    |acc| acc,
                    |i, acc| out[i] = acc,
                    job,
                )?;
                Ok(out.into_iter().map(bits64).collect::<Vec<_>>())
            },
        );
    }
}

#[test]
fn what_stops_a_reader_comes_back_as_it_was() {
    let plane = vec![[0.5; 4]; 64];
    assert_eq!(
        live::stopped_by_its_reader(&plane, (8, 8), false),
        "a refusal of its own"
    );
    let said = |work: &dyn Fn()| -> String {
        let work = std::panic::AssertUnwindSafe(work);
        let payload = std::panic::catch_unwind(work).expect_err("it panics");
        let text = payload.downcast_ref::<String>().cloned();
        text.or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
            .expect("a message")
    };
    let words = said(&|| {
        live::stopped_by_its_reader(&plane, (8, 8), true);
    });
    assert_eq!(words, "the reader's own words");
    // A trap in a kernel the reader called, under the kernel that called the reader.
    for _ in 0..3 {
        let words = said(&live::trapped_inside_a_reader);
        assert!(words.starts_with("blood trap"), "{words}");
    }
    // The thread is still good for a kernel.
    assert_eq!(live::quantize(12.4), (12, 12));
}

#[test]
fn a_plane_blend_matches() {
    let mut random = Random(336);
    let modes: Vec<BlendMode> = (0..27).filter_map(BlendMode::from_c).collect();
    for round in 0..900_000 {
        let mode = match random.below(3) {
            0 => modes[random.below(modes.len())],
            1 => BlendMode::Addition,
            _ => BlendMode::Subtract,
        };
        let scale = match random.below(9) {
            0 => random.component(),
            1..=3 => 1.0,
            4 => 2.0,
            _ => 1.0 + random.unit(),
        };
        let offset = match random.below(9) {
            0 => random.component(),
            1..=3 => 0.0,
            4 => 0.5,
            _ => random.unit() * 2.0 - 1.0,
        };
        let unit = |random: &mut Random| std::array::from_fn(|_| random.unit());
        let (b, s): ([f32; 3], [f32; 3]) = if round % 8 == 0 {
            (random.components(), random.components())
        } else {
            (unit(&mut random), unit(&mut random))
        };
        let opacity = [1.0, 0.0, random.unit()][random.below(3)];
        let xy = (random.next() as i32 as i64, random.next() as i32 as i64);
        let case = format!("{mode:?} {scale} {offset}: {b:?} {s:?} at {opacity}");
        let want = plane_scale_offset_oracle::PlaneBlend::new(mode, scale, offset)
            .map(|blend| bits(blend.triple(b, s, opacity, xy)));
        let got = live::plane_blend(mode, scale, offset, b, s, opacity, xy).map(bits);
        assert_eq!(got, want, "{case}");
        let kind = crate::blend_oracle::blend_kind(mode);
        assert_eq!(
            bits(live::blend_triple(mode, b, s, opacity, xy)),
            bits(plane_scale_offset_oracle::blend_triple(
                b, s, opacity, kind, xy
            )),
            "{case}"
        );
    }
}

#[test]
fn a_swatch_s_gray_matches() {
    for code in 0..1 << 24 {
        let [r, g, b, _] = u32::to_le_bytes(code);
        let swatch = [r, g, b];
        assert_eq!(
            live::plane_ink_u8(swatch),
            plane_swatch_oracle::plane_ink_u8(swatch),
            "{swatch:?}"
        );
        if code % 97 == 0 {
            assert_eq!(
                bit(live::hole(swatch)),
                bit(plane_swatch_oracle::color_plane_hole(swatch)),
                "{swatch:?}"
            );
        }
    }
    let mut random = Random(337);
    for _ in 0..1_000_000 {
        let rgb: [f32; 3] = random.components();
        assert_eq!(
            bit(live::plane_fill_value(rgb)),
            bit(plane_swatch_oracle::plane_fill_value(rgb)),
            "{rgb:?}"
        );
        let wide = rgb.map(|v| f64::from(v) * 0.999_999_9);
        assert_eq!(
            live::plane_ink_u16(wide),
            plane_swatch_oracle::plane_ink_u16(wide),
            "{wide:?}"
        );
    }
}

#[test]
fn a_layer_s_detail_matches() {
    let mut random = Random(338);
    let subtract = layer_detail_oracle::float_subtract().expect("a separable Subtract");
    let blend = layer_detail_oracle::decoded_blend().expect("in range");
    for _ in 0..1_000_000 {
        let (t, s) = (random.components(), random.components());
        assert_eq!(
            bits(live::difference(t, s)),
            bits(layer_detail_oracle::difference(subtract, t, s)),
            "{t:?} − {s:?}"
        );
        let mut codes = || std::array::from_fn(|_| random.next() as u16);
        let (t, s) = (codes(), codes());
        assert_eq!(
            live::decoded(t, s),
            layer_detail_oracle::decoded(blend, &Squares, t, s),
            "{t:?} − {s:?}"
        );
    }
}

#[test]
fn a_reduced_plane_matches() {
    let mut random = Random(339);
    for n in 2..400u32 {
        for m in 1..=n / 2 {
            for s in (0..n).step_by(1 + n as usize / 60) {
                let (index, inside, spill) = live::area_split(s, n, m);
                let want = thumbnail_reduce_oracle::area_split(s, n, m);
                assert_eq!(
                    (index, bits64([inside, spill])),
                    (want.0, bits64([want.1, want.2])),
                    "{s} of {n} in {m}"
                );
            }
        }
    }
    for _ in 0..3_000 {
        let (w, h) = size(&mut random, 90);
        let plane: Vec<u16> = (0..w * h)
            .map(|_| [0, 65535, random.next() as u16][random.below(3)])
            .collect();
        let k = random.below(12) as u32;
        let run = random.below(30);
        let value = |v: u16| (v >> 8) as u8;
        // One row's sums, which the bytes hide.
        if k >= 2 && w >= k && h >= k {
            let (y, sw, sh) = (random.below(h as usize) as u32, w / k, h / k);
            let row = &plane[(y * w) as usize..((y + 1) * w) as usize];
            let run = run.max(1);
            let runs = row.chunks(run).enumerate();
            let (_, inside, spill) = thumbnail_reduce_oracle::area_split(y, h, sh);
            let (mut current, mut next) = (vec![0.0; sw as usize], vec![0.0; sw as usize]);
            thumbnail_reduce_oracle::add_row(
                runs.map(|(i, samples)| ((i * run) as u32, samples)),
                (w, sw),
                (inside, spill),
                &value,
                &mut current,
                &mut next,
            );
            let bytes: Vec<u8> = row.iter().map(|&v| value(v)).collect();
            let ends: Vec<u32> = (1..=w.div_ceil(run as u32))
                .map(|i| (i * run as u32).min(w))
                .collect();
            let (got, got_next) = live::box_row(&bytes, &ends, (y, h, sh), sw as usize);
            let case = format!("row {y} of {w}x{h} by {k}, runs of {run}");
            assert_eq!(wide_bits(got), wide_bits(current), "{case}");
            assert_eq!(
                wide_bits(got_next),
                wide_bits(next),
                "{case}: the next band"
            );
        }
        same_run(
            &mut random,
            &format!("{w}x{h} by {k}, runs of {run}"),
            |job| live::box_reduced(&plane, (w, h), k, run, job),
            |job| {
                if run == 0 {
                    return thumbnail_reduce_oracle::box_reduced(&plane, w, h, k, value, job);
                }
                let row = |y: u32| {
                    let row = &plane[(y * w) as usize..((y + 1) * w) as usize];
                    let start = move |(i, samples)| ((i * run) as u32, samples);
                    row.chunks(run).enumerate().map(start)
                };
                thumbnail_reduce_oracle::box_reduced_rows(w, h, k, row, value, job)
            },
        );
    }
}
