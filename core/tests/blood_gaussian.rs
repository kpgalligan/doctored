//! The Gaussians, the box and the rank filter in `blood/` against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit: values, refusals, checkpoints, reports and cancels.

use doctored_core::blood::probe::sampling as live;

use crate::filter_kernels_oracle::SampleRange;
use crate::kernel_parity::{plane, plane_bits, same_run, size, visible, wide_bits};
use crate::random_bits::{bit, bit64, bits64, Random, EDGES};
use crate::sampling_oracle::ColorRange;
use crate::{
    gaussian_blur_filter_oracle, gaussian_plane_oracle, plane_blur_oracle, sampling_box_oracle,
    sampling_gaussian_fast_oracle, sampling_gaussian_replaced_oracle, sampling_oracle,
    sampling_rank_oracle,
};

fn range(visible: live::Visible) -> SampleRange {
    match visible {
        None => SampleRange::Unit,
        Some((min, max)) => SampleRange::Extended {
            visible: ColorRange { min, max },
        },
    }
}

/// Rows of a `h`-row plane starting on a tile.
fn aligned(random: &mut Random, h: u32) -> std::ops::Range<u32> {
    let start = random.below(h.div_ceil(128) as usize) as u32 * 128;
    let end = start + 1 + random.below((h - start) as usize) as u32;
    if random.below(2) == 0 {
        start..end
    } else {
        start..h
    }
}

#[test]
fn a_recursion_is_the_same_at_every_sigma() {
    let mut random = Random(300);
    let steps = (1..=100_000).map(|i| f64::from(i) / 100.0);
    let drawn = (0..300_000).map(|_| f64::from(random.unit()) * 1000.0 + 1e-3);
    for sigma in steps.chain(drawn) {
        let want = sampling_gaussian_fast_oracle::Deriche::new(sigma);
        let mut flat = [0.0; 14];
        flat[..4].copy_from_slice(&want.n);
        flat[4..8].copy_from_slice(&want.m);
        flat[8..12].copy_from_slice(&want.d);
        (flat[12], flat[13]) = (want.causal_gain, want.anticausal_gain);
        assert_eq!(
            bits64(live::deriche(sigma)),
            bits64(flat),
            "sigma {sigma:?}"
        );
        let want = gaussian_blur_filter_oracle::Line::new(sigma);
        let (l, alpha, pad) = live::fitted_line(sigma);
        assert_eq!(
            (l, bit64(alpha), pad),
            (want.l, bit64(want.alpha), want.pad()),
            "radius {sigma:?}"
        );
    }
}

#[test]
fn a_fir_band_matches() {
    let mut random = Random(301);
    for round in 0..220 {
        let size = size(&mut random, if round % 11 == 0 { 300 } else { 40 });
        let plane = plane(&mut random, size);
        let visible = visible(&mut random);
        let sigma = match random.below(12) {
            0 => 0.0,
            // Past 4 the unit range runs the recursion, a float layer the wide FIR.
            1 | 2 => 4.0 + f64::from(random.unit()) * 9.0,
            _ => f64::from(random.unit()) * 4.0 + 1e-3,
        };
        let rows = aligned(&mut random, size.1);
        let case = format!("sigma {sigma} over {size:?}, rows {rows:?}, {visible:?}");
        same_run(
            &mut random,
            &case,
            |job| {
                let band = (size, rows.clone());
                live::gaussian_band(&plane, band, sigma, visible, job).map(plane_bits)
            },
            |job| {
                let (range, rows) = (range(visible), rows.clone());
                let read = |i: usize| plane[i];
                sampling_gaussian_replaced_oracle::blur_band(
                    size.0, size.1, sigma, rows, &range, read, job,
                )
                .map(plane_bits)
            },
        );
    }
}

#[test]
fn a_recursive_band_matches() {
    let mut random = Random(302);
    for round in 0..160 {
        let size = size(&mut random, if round % 5 == 0 { 420 } else { 60 });
        let plane = plane(&mut random, size);
        let sigma = match random.below(10) {
            0 => 200.0 + f64::from(random.unit()) * 800.0,
            1..=3 => f64::from(random.unit()) * 60.0 + 0.5,
            _ => f64::from(random.unit()) * 12.0 + 0.5,
        };
        let rows = aligned(&mut random, size.1);
        let case = format!("sigma {sigma} over {size:?}, rows {rows:?}");
        same_run(
            &mut random,
            &case,
            |job| live::fast_band(&plane, (size, rows.clone()), sigma, job).map(plane_bits),
            |job| {
                let read = |i: usize| plane[i];
                sampling_gaussian_fast_oracle::band(size, sigma, rows.clone(), read, job)
                    .map(plane_bits)
            },
        );
    }
}

#[test]
fn a_fitted_band_matches() {
    let mut random = Random(303);
    for round in 0..160 {
        let size = size(&mut random, if round % 5 == 0 { 400 } else { 60 });
        let plane = plane(&mut random, size);
        let visible = visible(&mut random);
        let radius = match random.below(10) {
            0 => 100.0 + f64::from(random.unit()) * 200.0,
            _ => f64::from(random.unit()) * 40.0 + 0.1,
        };
        let rows = aligned(&mut random, size.1);
        let case = format!("radius {radius} over {size:?}, rows {rows:?}, {visible:?}");
        same_run(
            &mut random,
            &case,
            |job| {
                let band = (size, rows.clone());
                live::fitted_band(&plane, band, radius, visible, job).map(plane_bits)
            },
            |job| {
                let (range, read) = (range(visible), |i: usize| plane[i]);
                gaussian_blur_filter_oracle::band(size, radius, rows.clone(), &range, read, job)
                    .map(plane_bits)
            },
        );
    }
}

#[test]
fn a_band_off_its_tiles_is_refused_the_same() {
    let plane = vec![[0.5; 4]; 200 * 3];
    let mut random = Random(304);
    for rows in [5..9, 128..128, 0..201, 128..300] {
        for sigma in [0.0, 2.0, 9.0, 2000.0, f64::NAN] {
            let case = format!("rows {rows:?} at {sigma}");
            let (size, read) = ((3, 200), |i: usize| plane[i]);
            if sigma > 0.0 {
                same_run(
                    &mut random,
                    &case,
                    |job| live::fast_band(&plane, (size, rows.clone()), sigma, job),
                    |job| {
                        let rows = rows.clone();
                        sampling_gaussian_fast_oracle::band(size, sigma, rows, read, job)
                    },
                );
                same_run(
                    &mut random,
                    &case,
                    |job| live::fitted_band(&plane, (size, rows.clone()), sigma, None, job),
                    |job| {
                        let (rows, range) = (rows.clone(), SampleRange::Unit);
                        gaussian_blur_filter_oracle::band(size, sigma, rows, &range, read, job)
                    },
                );
            }
        }
    }
}

#[test]
fn a_byte_blur_matches() {
    let mut random = Random(305);
    for round in 0..120 {
        let (w, h) = size(&mut random, if round % 6 == 0 { 300 } else { 50 });
        let opaque = random.below(3) == 0;
        let raw = (0..w * h * 4)
            .map(|i| match (i % 4, random.below(3)) {
                (3, _) if opaque => 255,
                (3, 0) => 0,
                _ => random.next() as u8,
            })
            .collect();
        let image = doctored_core::pixels::RgbaImage::from_raw(w, h, raw).expect("fits");
        let sigma = random.unit() * 20.0 + 0.3;
        for fitted in [false, true] {
            let case = format!("sigma {sigma} over {w}x{h}, fitted {fitted}, opaque {opaque}");
            same_run(
                &mut random,
                &case,
                |job| {
                    live::blur8(&image, sigma, fitted, job)
                        .map(doctored_core::pixels::RgbaImage::into_raw)
                },
                |job| {
                    let blurred = if fitted {
                        sampling_oracle::fitted_blur(&image, sigma, job)
                    } else {
                        sampling_oracle::blur(&image, sigma, job)
                    };
                    blurred.map(doctored_core::pixels::RgbaImage::into_raw)
                },
            );
        }
    }
}

#[test]
fn a_disc_holds_the_same_offsets() {
    let mut random = Random(306);
    let whole = (0..=64).map(f64::from);
    // Either side of every irrational radius an offset lies at.
    let roots = (1..=4096).flat_map(|n| {
        let r = f64::from(n).sqrt();
        [
            r,
            f64::from_bits(r.to_bits() - 1),
            f64::from_bits(r.to_bits() + 1),
        ]
    });
    let drawn: Vec<f64> = (0..400).map(|_| f64::from(random.unit()) * 64.0).collect();
    for radius in whole.chain(roots.step_by(7)).chain(drawn) {
        assert_eq!(
            doctored_core::sampling_rank::disc_offsets(radius),
            sampling_rank_oracle::disc_offsets(radius),
            "{radius:?}"
        );
    }
}

#[test]
fn a_median_matches() {
    let mut random = Random(307);
    for round in 0..260 {
        let size = size(&mut random, 24);
        let mut plane = plane(&mut random, size);
        if random.below(4) == 0 {
            // Few values, so ranks tie; and signed zeros and NaNs, which only the total order tells apart.
            for p in &mut plane {
                *p = std::array::from_fn(|_| EDGES[random.below(EDGES.len())]);
            }
        }
        let radius = match random.below(5) {
            0 => f64::from(random.unit()),
            1 if round % 8 == 0 => 8.0 + f64::from(random.unit()) * 20.0,
            _ => 1.0 + f64::from(random.unit()) * 5.0,
        };
        let start = random.below(size.1 as usize) as u32;
        let end = start + 1 + random.below((size.1 - start) as usize) as u32;
        let case = format!("radius {radius} over {size:?}, rows {start}..{end}");
        // A median is one of its samples, so its bits are kept whole.
        let raw = |plane: Vec<[f32; 4]>| plane.into_iter().map(|p| p.map(f32::to_bits));
        same_run(
            &mut random,
            &case,
            |job| {
                let band = (size, start..end);
                let out = live::median_band(&plane, band, radius, job)?;
                Ok(raw(out).collect::<Vec<_>>())
            },
            |job| {
                let (rows, read) = (start..end, |i: usize| plane[i]);
                let out =
                    sampling_rank_oracle::median_band(size.0, size.1, radius, rows, read, job)?;
                Ok(raw(out).collect::<Vec<_>>())
            },
        );
    }
}

/// A scalar field: counts, unit values or any light.
fn field(random: &mut Random, count: usize) -> Vec<f64> {
    let kind = random.below(3);
    (0..count)
        .map(|_| match kind {
            0 => random.below(256) as f64,
            1 => f64::from(random.unit()),
            _ => (f64::from(random.unit()) - 0.3) * 65504.0,
        })
        .collect()
}

#[test]
fn a_box_sum_and_a_pair_match() {
    let mut random = Random(308);
    for round in 0..500 {
        let (w, h) = size(&mut random, if round % 25 == 0 { 5000 } else { 40 });
        let (w, h) = (w, if round % 25 == 0 { h.min(6) } else { h });
        let values = field(&mut random, (w * h) as usize);
        let size = (w as usize, h as usize);
        let window = (random.below(30), random.below(30));
        let case = format!("{window:?} over {size:?}");
        let read = |i: usize| values[i];
        same_run(
            &mut random,
            &case,
            |job| live::box_sum(&values, size, window, job).map(wide_bits),
            |job| {
                let (before, after) = window;
                sampling_box_oracle::box_sum_window(read, size.0, size.1, before, after, job)
                    .map(wide_bits)
            },
        );
        let width = 1 + random.below(40) as u32;
        let case = format!("a pair of {width} over {size:?}");
        same_run(
            &mut random,
            &case,
            |job| live::box_pair(&values, size, width, job).map(wide_bits),
            |job| sampling_box_oracle::box_pair(read, size.0, size.1, width, job).map(wide_bits),
        );
    }
}

#[test]
fn a_stream_refuses_the_same_steps() {
    let mut random = Random(309);
    for _ in 0..600 {
        let (w, h) = size(&mut random, 12);
        let size = (w as usize, h as usize);
        let values = field(&mut random, size.0 * size.1);
        let window = (random.below(5), random.below(5));
        let pushes = 1 + random.below(3);
        let script: Vec<bool> = (0..40).map(|_| random.below(3) < pushes).collect();
        same_run(
            &mut random,
            &format!("{window:?} over {size:?}"),
            |job| {
                let steps = live::box_stream(&values, size, window, &script, job);
                let bits =
                    |(ready, step): (bool, Result<Vec<f64>, _>)| (ready, step.map(wide_bits));
                Ok(steps.into_iter().map(bits).collect::<Vec<_>>())
            },
            |job| {
                let (before, after) = window;
                let mut rows = sampling_box_oracle::BoxRows::window(size.0, size.1, before, after)?;
                let mut step = |&push: &bool| {
                    let ready = rows.ready();
                    let answer = if push {
                        rows.push(|i| values[i], job).map(|()| Vec::new())
                    } else {
                        rows.emit(job).map(|row| wide_bits(row.to_vec()))
                    };
                    (ready, answer)
                };
                Ok(script.iter().map(&mut step).collect::<Vec<_>>())
            },
        );
    }
}

#[test]
fn the_blur_numbers_match() {
    let mut random = Random(310);
    let drawn = (0..200_000).map(|_| random.unit() * 300.0);
    for v in EDGES.into_iter().chain(drawn) {
        assert_eq!(
            bit(live::feather_radius(v)),
            bit(plane_blur_oracle::feather_radius(v)),
            "{v:?}"
        );
        let factor = plane_blur_oracle::downsample_factor(v);
        assert_eq!(live::downsample_factor(v), factor, "{v:?}");
        for f in [1, 2, 4, 8] {
            assert_eq!(
                bit(live::reduced_sigma(v, f)),
                bit(plane_blur_oracle::reduced_sigma(v, f)),
                "{v:?} by {f}"
            );
        }
        if v >= 1.0 && v.is_finite() {
            assert_eq!(
                live::nearest_odd(v),
                gaussian_plane_oracle::nearest_odd(v),
                "{v:?}"
            );
        }
    }
}

#[test]
fn a_feather_and_the_schedule_match() {
    let mut random = Random(311);
    for round in 0..500 {
        let size = size(&mut random, if round % 50 == 0 { 300 } else { 60 });
        let (w, h) = size;
        let bytes: Vec<u8> = (0..w * h)
            .map(|_| match random.below(3) {
                0 => 0,
                1 => 255,
                _ => random.next() as u8,
            })
            .collect();
        let floats: Vec<f32> = bytes
            .iter()
            .map(|&b| match random.below(200) {
                0 => random.component(),
                n if n < 100 => f32::from(b) / 255.0,
                _ => random.unit(),
            })
            .collect();
        for schedule in [false, true] {
            let radius = match random.below(12) {
                0 => -1.0,
                1 => 0.0,
                2 => f32::NAN,
                3 => 30.0 + random.unit() * 40.0,
                _ => random.unit() * 14.0,
            };
            let case = format!("{radius} over {size:?}, schedule {schedule}");
            same_run(
                &mut random,
                &case,
                |job| {
                    let mut plane = bytes.clone();
                    live::feather8(&mut plane, size, radius, schedule, job).map(|()| plane)
                },
                |job| {
                    let mut plane = bytes.clone();
                    let done = if schedule {
                        plane_blur_oracle::bytes_with_job(&mut plane, w, h, radius, job)
                    } else {
                        gaussian_plane_oracle::feather(&mut plane, w, h, radius, job)
                    };
                    done.map(|()| plane)
                },
            );
            let bits = |plane: Vec<f32>| plane.into_iter().map(bit).collect::<Vec<_>>();
            same_run(
                &mut random,
                &case,
                |job| {
                    let mut plane = floats.clone();
                    live::feather32(&mut plane, size, radius, schedule, job).map(|()| bits(plane))
                },
                |job| {
                    let mut plane = floats.clone();
                    let done = if schedule {
                        plane_blur_oracle::floats(&mut plane, w, h, radius, job)
                    } else {
                        gaussian_plane_oracle::feather(&mut plane, w, h, radius, job)
                    };
                    done.map(|()| bits(plane))
                },
            );
        }
    }
}
