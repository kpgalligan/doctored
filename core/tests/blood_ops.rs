//! The flat-image operations and filters, the photographic filters' loops, Box Blur, Tilt-Shift, Add Grain,
//! Clouds and the frame in `blood/` against the Rust they replaced (`common/<module>_oracle.rs`), bit for bit:
//! values, refusals, checkpoints, reports and cancels.

use doctored_core::blood::probe::ops::{self as live, Op, Photo, Spatial};
use doctored_core::pixels::RgbaImage;

use crate::blood_detail::{picture, range, range_of};
use crate::filter_kernels_oracle::FilterKind;
use crate::filter_neighborhood_oracle::Neighborhood;
use crate::kernel_parity::{plane, plane_bits, same_run, size};
use crate::ops_spatial_oracle::SpatialKernel;
use crate::random_bits::{bit64, bits, bits64, Random, EDGES};
use crate::rng_oracle::SplitMix64;
use crate::sampling_disc_oracle::{disc_plane, DiscWeight};
use crate::sampling_radial_oracle::{self, Frame};
use crate::{
    ops_filters_oracle, ops_oracle, ops_photographic_oracle, ops_spatial_oracle,
    render_clouds_oracle,
};

fn wide(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

/// Bytes: noise, or flat runs with steps between them, clear and faint pixels among them.
pub fn image(random: &mut Random, (w, h): (u32, u32)) -> RgbaImage {
    let noisy = random.below(2) == 0;
    let mut last = [0u8; 4];
    RgbaImage::from_fn(w, h, |_, _| {
        if noisy || random.below(5) == 0 {
            last = random.next().to_le_bytes()[..4].try_into().expect("four");
            match random.below(5) {
                0 => last[3] = 0,
                1 => last[3] = random.below(4) as u8,
                2 | 3 => last[3] = 255,
                _ => {}
            }
        }
        doctored_core::pixels::Rgba(last)
    })
}

/// A control: in its range, at its ends, past them, or no number.
fn control(random: &mut Random, low: f32, high: f32) -> f32 {
    match random.below(10) {
        0 => low,
        1 => high,
        2 => EDGES[random.below(EDGES.len())],
        3 => 0.0,
        _ => low + random.unit() * (high - low),
    }
}

fn op(random: &mut Random, (w, h): (u32, u32)) -> Op {
    let mut three = |low: f32, high: f32| -> [f32; 3] {
        std::array::from_fn(|_| match random.below(40) {
            0 => control(random, low, high),
            _ => low + random.unit() * (high - low),
        })
    };
    let levels = [three(0.0, 0.4), three(0.5, 1.0), three(0.1, 4.0)];
    match random.below(14) {
        0 => Op::Adjust(std::array::from_fn(|_| control(random, -1.2, 1.2))),
        1 => Op::Grayscale,
        2 => Op::Invert,
        3 => Op::Sepia,
        4 => {
            let short = usize::from(random.below(20) == 0);
            let kind = random.below(3);
            Op::Mask(
                (short..w as usize * h as usize)
                    .map(|_| match kind {
                        0 => [0, 255, 254, 1][random.below(4)],
                        _ => random.next() as u8,
                    })
                    .collect(),
            )
        }
        // The `image` crate's blur panics on a subnormal sigma, on either side.
        5 => Op::Sharpen(match control(random, 0.0, 6.0) {
            amount if amount.is_subnormal() => 1.0,
            amount => amount,
        }),
        6 => Op::HueRotate(control(random, -720.0, 720.0)),
        7 => Op::Levels(levels),
        8 => Op::Threshold(control(random, 0.0, 1.0)),
        9 => Op::Posterize(random.below(67) as u32),
        10 => Op::Pixelate([random.below(20), 1024, 1025, 1][random.below(4)] as u32),
        11 => Op::Noise(control(random, 0.0, 1.0), random.next()),
        12 => Op::EdgeDetect,
        _ => Op::Emboss,
    }
}

fn oracle(op: &Op, img: &RgbaImage) -> Option<RgbaImage> {
    match op {
        Op::Adjust([b, c, s]) => Some(ops_oracle::adjust(img, *b, *c, *s)),
        Op::Grayscale => Some(ops_oracle::grayscale(img)),
        Op::Invert => Some(ops_oracle::invert(img)),
        Op::Sepia => Some(ops_oracle::sepia(img)),
        Op::Mask(mask) => ops_oracle::apply_mask(img, mask),
        Op::Sharpen(amount) => ops_oracle::sharpen(img, *amount),
        Op::HueRotate(degrees) => ops_filters_oracle::hue_rotate(img, *degrees),
        Op::Levels([black, white, gamma]) => {
            ops_filters_oracle::levels_channels(img, *black, *white, *gamma)
        }
        Op::Threshold(level) => ops_filters_oracle::threshold(img, *level),
        Op::Posterize(levels) => ops_filters_oracle::posterize(img, *levels),
        Op::Pixelate(block) => ops_filters_oracle::pixelate(img, *block),
        Op::Noise(amount, seed) => ops_filters_oracle::noise(img, *amount, *seed),
        Op::EdgeDetect => Some(ops_filters_oracle::edge_detect(img)),
        Op::Emboss => Some(ops_filters_oracle::emboss(img)),
    }
}

#[test]
fn a_byte_operation_matches() {
    let mut random = Random(700);
    let (mut made, mut refused) = (0, 0);
    for case in 0..12_000 {
        let size = size(&mut random, [9, 30, 80][case % 3]);
        let img = image(&mut random, size);
        let op = op(&mut random, size);
        let want = oracle(&op, &img);
        let got = live::bytes(&op, &img);
        assert!(got == want, "{op:?} of {size:?}");
        if want.is_some() {
            made += 1;
        } else {
            refused += 1;
        }
    }
    assert!(
        made > 9_000 && refused > 300,
        "{made} made, {refused} refused"
    );
}

/// Every colour value through every posterize, every alpha through every mask value, and every grey pair
/// through the bytes' own arithmetic.
#[test]
fn every_code_of_a_byte_operation_matches() {
    let codes = RgbaImage::from_fn(256, 256, |x, y| {
        doctored_core::pixels::Rgba([x as u8, y as u8, (x ^ y) as u8, y as u8])
    });
    let masks: Vec<u8> = (0..256 * 256).map(|i| (i % 256) as u8).collect();
    let mut ops = vec![
        Op::Grayscale,
        Op::Invert,
        Op::Sepia,
        Op::Mask(masks),
        Op::EdgeDetect,
        Op::Emboss,
    ];
    ops.extend((2..=64).map(Op::Posterize));
    ops.extend((0..=255).map(|k| Op::Threshold(k as f32 / 255.0)));
    ops.extend(
        (-20..=20).map(|k| Op::Adjust([k as f32 / 20.0, -k as f32 / 20.0, k as f32 / 10.0])),
    );
    for op in ops {
        assert!(live::bytes(&op, &codes) == oracle(&op, &codes), "{op:?}");
    }
}

/// The matrix at every kind of angle: `sin_cos` in f32 is one system call of its own.
#[test]
fn a_hue_matrix_matches() {
    let mut random = Random(701);
    let same = |degrees: f32| {
        let want = ops_filters_oracle::hue_rotate_matrix(degrees);
        let got = live::hue_rotate_matrix(degrees);
        assert_eq!(got.map(bits), want.map(bits), "{degrees}");
    };
    for tenth in -7200..=7200 {
        same(tenth as f32 / 10.0);
    }
    for _ in 0..12_000_000 {
        same(match random.below(4) {
            0 => f32::from_bits(random.next() as u32),
            _ => random.unit() * 1440.0 - 720.0,
        });
    }
}

#[test]
fn the_shared_filter_numbers_match() {
    let mut random = Random(702);
    for _ in 0..1_000_000 {
        let around: [f32; 9] = random.components();
        assert_eq!(
            bits(live::sobel_gradient(around)),
            bits(ops_filters_oracle::sobel_gradient(|dx, dy| {
                around[(3 * (dy + 1) + dx + 1) as usize]
            })),
            "{around:?}"
        );
        let (seed, amount, rgb) = (random.next(), random.unit(), random.components());
        let mut rng = SplitMix64::new(seed);
        let mut deltas = || -> [f32; 3] {
            std::array::from_fn(|_| ops_filters_oracle::noise_delta(&mut rng, amount))
        };
        let (first, second, third) = (deltas(), deltas(), deltas());
        let relative =
            std::array::from_fn(|c| ops_filters_oracle::noise_relative(rgb[c], second[c]));
        assert_eq!(
            live::noise(seed, amount, rgb).map(bits),
            [first, relative, third].map(bits),
            "{rgb:?} by {amount} of {seed}"
        );
        let count = 1 + random.next() % (1 << 20);
        let alpha = [0, random.next() % (count * 65535)][usize::from(random.below(9) > 0)];
        let sums = std::array::from_fn(|_| random.next() % (alpha * 65535).max(1));
        assert_eq!(
            bits64(live::pixelate_mean(sums, alpha, count)),
            bits64(ops_filters_oracle::pixelate_mean(sums, alpha, count)),
            "{sums:?} over {alpha} of {count}"
        );
    }
}

#[test]
fn a_relief_plane_matches() {
    let mut random = Random(703);
    for case in 0..1_500 {
        let size = size(&mut random, [8, 40, 150][case % 3]);
        let plane = picture(&mut random, size);
        let (emboss, visible) = (random.below(2) == 0, range_of(&mut random, &plane));
        same_run(
            &mut random,
            &format!("relief {emboss} of {size:?} in {visible:?}"),
            |job| live::relief_plane((&plane, size), emboss, visible, job).map(plane_bits),
            |job| {
                let (range, read) = (range(visible), |i: usize| plane[i]);
                ops_filters_oracle::relief_plane(read, size, emboss, &range, job).map(plane_bits)
            },
        );
    }
}

/// Cells of every size, and of samples whose light nearly cancels: a mean of what binary64 rounded.
#[test]
fn a_pixelated_plane_matches() {
    let mut random = Random(704);
    for case in 0..1_500 {
        let size = size(&mut random, [8, 40, 90][case % 3]);
        let mut plane = picture(&mut random, size);
        if random.below(3) == 0 {
            for pair in plane.as_chunks_mut::<2>().0 {
                let [r, g, b, a] = pair[0];
                pair[1] = [-r, -g, -b, a];
            }
        }
        let block = [1, 2, 3, 1 + random.below(50), 1024][random.below(5)] as u32;
        same_run(
            &mut random,
            &format!("{block} over {size:?}"),
            |job| live::pixelate_plane((&plane, size), block, job).map(plane_bits),
            |job| {
                let read = |i: usize| plane[i];
                ops_filters_oracle::pixelate_plane_f32(read, size, block, job).map(plane_bits)
            },
        );
    }
}

#[test]
fn a_photographic_filter_matches() {
    let mut random = Random(705);
    for case in 0..900 {
        let size = size(&mut random, [8, 30, 90][case % 3]);
        let img = image(&mut random, size);
        let (photo, neighborhood, kind) = match random.below(3) {
            0 => {
                let sigma = wide(&mut random) * 7.0;
                let around = Neighborhood::Gaussian { sigma };
                (Photo::HighPass(sigma), around, FilterKind::HighPass)
            }
            1 => {
                let radius = 1.0 + wide(&mut random) * 4.0;
                let threshold = [0.0, wide(&mut random) * 0.3][random.below(2)];
                let kind = FilterKind::DustAndScratches { threshold };
                (
                    Photo::Dust(radius, threshold),
                    Neighborhood::Rank { radius },
                    kind,
                )
            }
            _ => {
                let sigma = wide(&mut random) * 3.0;
                let [luminance, detail, color] = [0.25, 1.0, 1.0].map(|k| wide(&mut random) * k);
                let around = Neighborhood::Denoise {
                    sigma,
                    luminance,
                    luma: true,
                    chroma: true,
                };
                let kind = FilterKind::ReduceNoise {
                    luminance,
                    detail,
                    color,
                };
                (
                    Photo::Denoise(sigma, luminance, detail, color),
                    around,
                    kind,
                )
            }
        };
        same_run(
            &mut random,
            &format!("{photo:?} of {size:?}"),
            |job| live::photographic(photo, &img, job),
            |job| {
                ops_photographic_oracle::apply(&img, neighborhood, kind, job)
                    .map(|made| made.expect("a filtered image"))
            },
        );
    }
}

/// Unsharp Mask at both depths over the samples whole and in runs, its refusals among them.
#[test]
fn an_unsharp_mask_matches() {
    let mut random = Random(706);
    for case in 0..1_200 {
        let size = size(&mut random, [8, 30, 90][case % 3]);
        let n = size.0 as usize * size.1 as usize;
        let settings = [
            [
                0.0,
                64.5,
                f64::NAN,
                wide(&mut random) * 6.0,
                wide(&mut random),
            ],
            [0.0, 5.5, -1.0, wide(&mut random) * 5.0, wide(&mut random)],
            [
                0.0,
                1.5,
                wide(&mut random) * 0.2,
                0.0,
                wide(&mut random) * 0.02,
            ],
        ]
        .map(|of| {
            of[if random.below(4) == 0 {
                random.below(3)
            } else {
                3 + random.below(2)
            }]
        });
        let [sigma, amount, threshold] = settings;
        let count = n - usize::from(random.below(25) == 0);
        let split = random.below(count.max(1));
        let bytes: Vec<[u8; 4]> = image(&mut random, size).as_raw().as_chunks().0[..count].to_vec();
        let words: Vec<[u16; 4]> = bytes
            .iter()
            .map(|p| p.map(|v| (u16::from(v) * 257) ^ (random.next() as u16 & 0xff)))
            .collect();
        let case = format!("{settings:?} of {count} in {size:?}");
        same_run(
            &mut random,
            &case,
            |job| live::unsharp8(&[&bytes[..split], &bytes[split..]], size, settings, job),
            |job| {
                let runs = [&bytes[..split], &bytes[split..]].into_iter();
                ops_photographic_oracle::unsharp_mask_runs(
                    runs, count, size, sigma, amount, threshold, job,
                )
            },
        );
        same_run(
            &mut random,
            &case,
            |job| live::unsharp16(&[&words[..split], &words[split..]], size, settings, job),
            |job| {
                let runs = [&words[..split], &words[split..]].into_iter();
                ops_photographic_oracle::unsharp_mask_runs(
                    runs, count, size, sigma, amount, threshold, job,
                )
            },
        );
    }
}

#[test]
fn a_frame_matches() {
    let mut random = Random(707);
    let corners = |f: Frame| [f.x, f.y, f.width, f.height];
    for _ in 0..40_000 {
        let size = size(&mut random, 24);
        let sparse = 1 + random.below(300);
        let weights: Vec<u16> = (0..size.0 * size.1)
            .map(|_| match random.below(sparse) {
                0 => 1 + random.below(65535) as u16,
                _ => 0,
            })
            .collect();
        assert_eq!(
            live::coverage_frame(size, &weights),
            ops_spatial_oracle::coverage_frame(size, |i| weights[i]).map(corners),
            "{weights:?} over {size:?}"
        );
        let mut side = |n: u32| match random.below(6) {
            0 => 0,
            1 => u32::MAX,
            _ => random.below(n as usize + 2) as u32,
        };
        let frame = [side(size.0), side(size.1), side(size.0), side(size.1)];
        let frame = (random.below(6) > 0).then_some(frame);
        let of = |[x, y, width, height]: [u32; 4]| Frame {
            x,
            y,
            width,
            height,
        };
        assert_eq!(
            live::frame_or_plane(frame, size),
            sampling_radial_oracle::frame_or_plane(frame.map(of), size).map(corners),
            "{frame:?} over {size:?}"
        );
    }
    assert_eq!(live::coverage_frame((0, 3), &[]), None);
}

fn colours(random: &mut Random) -> [[u8; 3]; 2] {
    std::array::from_fn(|_| std::array::from_fn(|_| random.next() as u8))
}

fn step(random: &mut Random) -> (Spatial, SpatialKernel) {
    match random.below(5) {
        0 => (Spatial::BoxBlur(1), SpatialKernel::Mean),
        1 => (Spatial::Surface, SpatialKernel::SurfaceBlur),
        2 => {
            let amount = [0.0, 100.0, wide(random) * 100.0][random.below(3)];
            (
                Spatial::Grain(amount, 1.0, 50.0, 1),
                SpatialKernel::AddGrain { amount },
            )
        }
        3 => {
            let ([foreground, background], difference) = (colours(random), random.below(2) == 0);
            (
                Spatial::Clouds(1, [foreground, background], false, difference),
                SpatialKernel::Clouds {
                    foreground,
                    background,
                    difference,
                },
            )
        }
        _ => (Spatial::Final, SpatialKernel::Sample),
    }
}

#[test]
fn a_spatial_combine_step_matches() {
    let mut random = Random(708);
    for _ in 0..2_000_000 {
        let (live, want) = step(&mut random);
        let visible = crate::kernel_parity::visible(&mut random);
        let (source, sample) = (random.components(), random.components());
        assert_eq!(
            bits(live.combine(source, sample, visible)),
            bits(want.combine_in(source, sample, &range(visible))),
            "{live:?} of {source:?} and {sample:?} in {visible:?}"
        );
    }
}

/// The numbers a plane or a combine step rounds away.
#[test]
fn the_spatial_numbers_match() {
    let mut random = Random(709);
    for _ in 0..1_500_000 {
        let at = (random.below(9000), random.below(9000));
        let size = (1 + random.below(9000) as u32, 1 + random.below(9000) as u32);
        let seed = random.next();
        let tilt = (
            1 + random.below(100) as u32,
            [wide(&mut random), wide(&mut random)],
            [0.0, 90.0, wide(&mut random) * 360.0 - 180.0][random.below(3)],
            wide(&mut random) * [0.0, 0.5][random.below(2)],
            wide(&mut random) * [0.0, 0.5, 2.0][random.below(3)],
        );
        let grain = (wide(&mut random) * 100.0, random.unit() * 8.0 - 4.0);
        let luma = wide(&mut random) * 1.4 - 0.2;
        let radius = ops_spatial_oracle::tilt_shift_radius(
            size,
            (tilt.0, (tilt.1[0], tilt.1[1]), tilt.2, tilt.3, tilt.4),
        );
        let y = luma.clamp(0.0, 1.0);
        let mix = [
            0.5 + wide(&mut random) * 3.5,
            [0.0, 100.0, wide(&mut random) * 100.0][random.below(3)],
            wide(&mut random) * 4.0 - 2.0,
        ];
        let want = [
            ops_spatial_oracle::normal_at(seed, at.0, at.1),
            radius(at.0, at.1),
            grain.0 * 0.001 * f64::from(grain.1) * 4.0 * y * (1.0 - y),
            ops_spatial_oracle::grain_mixed(mix, grain.1),
        ];
        let got = live::spatial_numbers(seed, at, tilt, size, (grain.0, grain.1, luma), mix);
        assert_eq!(
            bits64(got),
            bits64(want),
            "{tilt:?} at {at:?} of {size:?}, {seed}"
        );
        let place = (random.next() as u32 >> 8, random.next() as u32 >> 8);
        for high in [false, true] {
            assert_eq!(
                bit64(live::cloud_value(seed, place, high)),
                bit64(render_clouds_oracle::cloud_value(
                    seed, place.0, place.1, high
                )),
                "{seed} at {place:?}, {high}"
            );
        }
    }
}

/// The planes Box Blur, Tilt-Shift, Add Grain and Clouds make, in either range.
#[test]
fn a_spatial_plane_matches() {
    let mut random = Random(710);
    for case in 0..1_600 {
        let size = size(&mut random, [8, 40, 100][case % 3]);
        let plane = if random.below(2) == 0 {
            plane(&mut random, size)
        } else {
            picture(&mut random, size)
        };
        let visible = range_of(&mut random, &plane);
        let filter = match random.below(4) {
            0 => Spatial::BoxBlur([1, 2, 1 + random.below(30), 1000][random.below(4)] as u32),
            1 => Spatial::Grain(
                50.0,
                [0.5, 4.0, 0.5 + wide(&mut random) * 3.5][random.below(3)],
                [0.0, 100.0, wide(&mut random) * 100.0][random.below(3)],
                random.next(),
            ),
            2 => {
                let colours = colours(&mut random);
                Spatial::Clouds(random.next(), colours, random.below(2) == 0, false)
            }
            _ => Spatial::Tilt(
                1 + random.below(20) as u32,
                [wide(&mut random), wide(&mut random)],
                wide(&mut random) * 360.0 - 180.0,
                wide(&mut random) * 0.4,
                [0.0, wide(&mut random)][random.below(2)],
            ),
        };
        same_run(
            &mut random,
            &format!("{filter:?} of {size:?} in {visible:?}"),
            |job| filter.plane((&plane, size), visible, job).map(plane_bits),
            |job| {
                let (floor, read) = (range(visible).alpha_floor(), |i: usize| plane[i]);
                match filter {
                    Spatial::BoxBlur(radius) => {
                        ops_spatial_oracle::box_plane(read, size, radius, floor, job)
                    }
                    Spatial::Grain(_, grain, roughness, seed) => {
                        ops_spatial_oracle::grain_plane(size, grain, roughness, seed, job)
                    }
                    Spatial::Clouds(seed, _, high, _) => {
                        render_clouds_oracle::clouds_plane(size, seed, high, job)
                    }
                    Spatial::Tilt(radius, [x, y], angle, focus, transition) => {
                        let kernel = (radius, (x, y), angle, focus, transition);
                        let at = ops_spatial_oracle::tilt_shift_radius(size, kernel);
                        disc_plane(read, size, at, radius, DiscWeight::Even, floor, job)
                    }
                    _ => unreachable!("no plane of its own"),
                }
                .map(plane_bits)
            },
        );
    }
}

/// The byte route: a plane, its combine step and the codes it is stored as.
#[test]
fn a_spatial_filter_over_bytes_matches() {
    let mut random = Random(711);
    for case in 0..900 {
        let size = size(&mut random, [8, 40, 100][case % 3]);
        let img = image(&mut random, size);
        let (filter, step) = match random.below(3) {
            0 => (
                Spatial::BoxBlur(1 + random.below(12) as u32),
                SpatialKernel::Mean,
            ),
            1 => {
                let amount = wide(&mut random) * 100.0;
                let filter = Spatial::Grain(amount, 1.0, 50.0, random.next());
                (filter, SpatialKernel::AddGrain { amount })
            }
            _ => {
                let ([foreground, background], difference) =
                    (colours(&mut random), random.below(2) == 0);
                let step = SpatialKernel::Clouds {
                    foreground,
                    background,
                    difference,
                };
                let of = [foreground, background];
                (Spatial::Clouds(random.next(), of, true, difference), step)
            }
        };
        same_run(
            &mut random,
            &format!("{filter:?} of {size:?}"),
            |job| filter.bytes(&img, job).map(RgbaImage::into_raw),
            |job| {
                let raw = img.as_raw().as_chunks::<4>().0;
                let read = |i: usize| raw[i].map(|v| f32::from(v) / 255.0);
                let floor = range(None).alpha_floor();
                let plane = match filter {
                    Spatial::BoxBlur(radius) => {
                        ops_spatial_oracle::box_plane(read, size, radius, floor, job)?
                    }
                    Spatial::Grain(_, grain, roughness, seed) => {
                        ops_spatial_oracle::grain_plane(size, grain, roughness, seed, job)?
                    }
                    Spatial::Clouds(seed, _, high, _) => {
                        render_clouds_oracle::clouds_plane(size, seed, high, job)?
                    }
                    _ => unreachable!("not among the cases"),
                };
                ops_spatial_oracle::spatial_bytes(raw, step, &plane)
            },
        );
    }
}

/// An opaque ramp through 0: Box Blur's sums cancel at the pixel it is symmetric about, which leaves what
/// binary64 rounded.
#[test]
fn a_box_blur_about_zero_matches() {
    let mut random = Random(712);
    for _ in 0..300 {
        let size = (6 + random.below(40) as u32, 6 + random.below(40) as u32);
        let at = (size.0 / 2, size.1 / 2);
        let slope = random.unit() * 3.0 + 0.01;
        let plane: Vec<[f32; 4]> = (0..size.0 * size.1)
            .map(|i| {
                let (x, y) = (i % size.0, i / size.0);
                let v = slope * (x as f32 - at.0 as f32) + 0.3 * slope * (y as f32 - at.1 as f32);
                [v, -v, v * 0.1, 0.7]
            })
            .collect();
        let (radius, visible) = (
            1 + random.below(3) as u32,
            Some(([-500.0; 3], [500.0_f32; 3])),
        );
        same_run(
            &mut random,
            &format!("{radius} over a ramp of {slope} in {size:?}"),
            |job| {
                let blur = Spatial::BoxBlur(radius);
                blur.plane((&plane, size), visible, job).map(plane_bits)
            },
            |job| {
                let (floor, read) = (range(visible).alpha_floor(), |i: usize| plane[i]);
                ops_spatial_oracle::box_plane(read, size, radius, floor, job).map(plane_bits)
            },
        );
    }
}
