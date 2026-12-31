//! The neural planes' kernels in `blood/neural_tiling.blood` and `blood/neural_colorize.blood`, with the matrix and
//! the Lab colour they go through, against the Rust they replaced (`common/<module>_oracle.rs`), bit for bit: a grid's
//! tiles, a tile's input, the stitch and what its codes hide, and Colorize's input, adjusted plane in binary64 and
//! result, with refusals, checkpoints, reports and cancels.

use std::fmt::Debug;

use doctored_core::blood::probe_edges::{self as live, Adjust, Cell, Profile, TileGrid};
use doctored_core::icc::IccProfile;

use crate::job_oracle::{Job, JobContext};
use crate::kernel_parity::{same_run, size};
use crate::random_bits::{bit, bits, bits64, Random, EDGES};
use crate::sampling_oracle::{Kernel, Unorm};
use crate::{lab_oracle, neural_colorize_oracle as color, neural_tiling_oracle as tiling};

/// In [0, 1), 53 bits.
fn unit(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

/// A sample type both sides have.
trait Both: Cell + Unorm + Debug + Send + Sync {
    fn from_bits(bits: u64) -> Self;
}
impl Both for u8 {
    fn from_bits(bits: u64) -> u8 {
        bits as u8
    }
}
impl Both for u16 {
    fn from_bits(bits: u64) -> u16 {
        bits as u16
    }
}

/// A layer: any codes, a ramp, grays, or the ends alone, with an alpha whole, clear in places or any.
fn layer<T: Both>(random: &mut Random, size: (u32, u32)) -> Vec<[T; 4]> {
    let (kind, alpha) = (random.below(5), random.below(3));
    let full = u64::from(<T as Unorm>::MAX as u32);
    let mut out = Vec::new();
    for y in 0..u64::from(size.1) {
        for x in 0..u64::from(size.0) {
            let any = |random: &mut Random| random.next() % (full + 1);
            let mut p: [u64; 4] = match kind {
                0 | 1 => std::array::from_fn(|_| any(random)),
                2 => std::array::from_fn(|c| {
                    (x * 7 + y * 3 + 40 * c as u64) * full / 255 % (full + 1)
                }),
                3 => [any(random); 4],
                _ => std::array::from_fn(|_| [0, full][random.below(2)]),
            };
            p[3] = match alpha {
                0 => full,
                1 => [0, full, any(random)][random.below(3)],
                _ => any(random),
            };
            out.push(p.map(T::from_bits));
        }
    }
    out
}

// ------------------------------------------------- the tiles --

/// A grid both sides accept: tile, pad and the two scales.
fn grid(random: &mut Random, size: (u32, u32)) -> (TileGrid, tiling::TileGrid) {
    let (scale, model_scale) = [(1, 1), (1, 4), (2, 4), (4, 4)][random.below(4)];
    let (tile, pad) = [(16, 0), (16, 4), (24, 8), (32, 8), (48, 16), (64, 0)][random.below(6)];
    let pad = if pad % 8 == 0 { pad } else { 0 };
    let live = live::tile_grid(size, tile, pad, scale, model_scale).unwrap();
    let want = tiling::TileGrid::new(size.0, size.1, tile, pad, scale, model_scale).unwrap();
    (live, want)
}

#[test]
fn a_grids_tiles_match() {
    let mut random = Random(1320);
    let mut tiles = 0;
    for case in 0..60_000 {
        let side = |random: &mut Random| match random.below(12) {
            0 => u32::MAX - random.below(40) as u32,
            1 => random.below(2) as u32,
            _ => 1 + random.below(3000) as u32,
        };
        let size = (side(&mut random), side(&mut random));
        let tile = [16, 24, 512, 1024, random.below(1100) as u32][random.below(5)];
        let pad = [0, 8, 16, random.below(70) as u32, u32::MAX][random.below(5)];
        let scale = [1, 2, 4, 3][random.below(4)];
        let model_scale = [1, 4, 4, 2][random.below(4)];
        let want = tiling::TileGrid::new(size.0, size.1, tile, pad, scale, model_scale);
        let got = live::tile_grid(size, tile, pad, scale, model_scale);
        let case = format!("case {case}: {size:?} {tile} {pad} {scale} {model_scale}");
        let (got, want) = match (got, want) {
            (Ok(got), Ok(want)) => (got, want),
            (got, want) => {
                assert_eq!(got.err(), want.err(), "{case}");
                continue;
            }
        };
        let count = want.count();
        assert_eq!(live::tile_count(&got), count, "{case}");
        let mut at = vec![0, count - 1, count, u64::MAX];
        at.extend((0..6).map(|_| random.next() % count));
        for index in at {
            let want = want.tile(index).map(|t| {
                let (x, y, w, h) = t.core;
                ([t.read.0, t.read.1], [x, y, w, h])
            });
            assert_eq!(live::tile_at(&got, index), want, "{case}: tile {index}");
            tiles += u32::from(want.is_some());
        }
    }
    assert!(tiles > 50_000, "{tiles}");
}

fn stitched<T: Both>(random: &mut Random, case: usize) -> u64 {
    let size = size(random, 70);
    let src = layer::<T>(random, size);
    let (live_grid, want_grid) = grid(random, size);
    let (w, h) = want_grid.output();
    let model = random.below(4) > 0;
    let zero = T::from_bits(0);
    let mut got = vec![[zero; 4]; (w * h) as usize];
    let mut want = got.clone();
    for index in 0..want_grid.count() {
        let tile = want_grid.tile(index).unwrap();
        let case = format!("case {case}, tile {index}: {want_grid:?}");
        let mut input = vec![0.0; want_grid.input_len()];
        tiling::tile_input(&src, &want_grid, &tile, &mut input);
        let made = live::tile_input(&src, &live_grid, index);
        let same = made.iter().zip(&input).all(|(a, b)| bit(*a) == bit(*b));
        assert!(same && made.len() == input.len(), "{case}: the input");
        let plane: Vec<f32> = (0..want_grid.plane_len())
            .map(|_| match random.below(12) {
                0 => EDGES[random.below(20)],
                1 => random.unit() * 1.4 - 0.2,
                _ => random.unit(),
            })
            .collect();
        let plane = model.then_some(plane.as_slice());
        tiling::write_tile(&src, &want_grid, &tile, plane, &mut want);
        live::write_tile(&src, &live_grid, index, plane, &mut got);
        assert!(got == want, "{case}: the stitch");
    }
    want_grid.count()
}

#[test]
fn a_tiles_input_and_the_stitch_match() {
    let mut random = Random(1321);
    let mut tiles = 0;
    for case in 0..160 {
        tiles += stitched::<u8>(&mut random, case);
        tiles += stitched::<u16>(&mut random, case);
    }
    assert!(tiles > 1500, "{tiles}");
}

/// The codes round away a sum's last bits, so the sums are compared as they are.
#[test]
fn an_output_pixels_sums_match() {
    let mut random = Random(1322);
    for case in 0..6000 {
        let size = size(&mut random, 50);
        let src = layer::<u16>(&mut random, size);
        let (live_grid, grid) = grid(&mut random, size);
        let index = random.next() % grid.count();
        let tile = grid.tile(index).unwrap();
        let (cx, cy, cw, ch) = tile.core;
        let plane: Vec<f32> = (0..grid.plane_len()).map(|_| random.unit()).collect();
        for _ in 0..12 {
            let x = cx * grid.scale + random.below((cw * grid.scale) as usize) as u32;
            let y = cy * grid.scale + random.below((ch * grid.scale) as usize) as u32;
            // `classical_at`'s sums before `straight`, and `write_tile`'s means before their codes.
            let mut want = [0.0_f32; 7];
            let (mut wx, mut wy) = ([0.0_f32; 6], [0.0_f32; 6]);
            let scale = f64::from(grid.scale);
            let fx = Kernel::Bicubic.weights((f64::from(x) + 0.5) / scale, &mut wx);
            let fy = Kernel::Bicubic.weights((f64::from(y) + 0.5) / scale, &mut wy);
            let mut acc = [0.0_f32; 4];
            for (j, weight_y) in wy.iter().enumerate().take(4) {
                for (i, weight_x) in wx.iter().enumerate().take(4) {
                    let sx = (fx + i as i64).clamp(0, i64::from(size.0) - 1) as usize;
                    let sy = (fy + j as i64).clamp(0, i64::from(size.1) - 1) as usize;
                    let pixel = src[sy * size.0 as usize + sx];
                    crate::sampling_oracle::accumulate_unorm(&mut acc, &pixel, weight_y * weight_x);
                }
            }
            want[..4].copy_from_slice(&acc);
            let k = (grid.model_scale / grid.scale) as usize;
            let side = (grid.tile * grid.model_scale) as usize;
            let along =
                |o: u32, read: i64| (i64::from(o) - read * i64::from(grid.scale)) as usize * k;
            let (mx, my) = (along(x, tile.read.0), along(y, tile.read.1));
            for c in 0..3 {
                let mut sum = 0.0_f32;
                for j in 0..k {
                    let row = c * side * side + (my + j) * side + mx;
                    for cell in &plane[row..row + k] {
                        sum += cell;
                    }
                }
                want[4 + c] = sum / (k * k) as f32;
            }
            let got = live::tile_sums(&src, &live_grid, index, &plane, (x, y));
            assert_eq!(bits(got), bits(want), "case {case}: ({x}, {y}) {grid:?}");
        }
    }
}

// ------------------------------------------------- Colorize --

#[test]
fn the_matrix_and_the_lab_color_match() {
    let mut random = Random(1323);
    let profiles = profiles(false);
    let mut outside = 0;
    for _ in 0..400_000 {
        let rows = profiles[random.below(profiles.len())].1.rows();
        let xyz: [f64; 3] = std::array::from_fn(|_| match random.below(8) {
            0 => f64::from(random.component()),
            1 => 0.0,
            2 => -0.0,
            _ => unit(&mut random) * 1.4 - 0.2,
        });
        assert_eq!(
            bits64(live::pcs_to_linear(&rows, xyz)),
            bits64(lab_oracle::pcs_to_linear(&rows, xyz)),
            "{rows:?} {xyz:?}"
        );
        let mut lab = [
            random.unit() * 104.0 - 2.0,
            random.unit() * 260.0 - 130.0,
            random.unit() * 260.0 - 130.0,
        ];
        match random.below(6) {
            0 => lab[random.below(3)] = random.component(),
            1 => (lab[1], lab[2]) = (0.0, 0.0),
            _ => {}
        }
        let want = lab_oracle::lab_to_srgb(lab).map(|(c, within)| (bits(c), within));
        let got = live::lab_to_srgb(lab).map(|(c, within)| (bits(c), within));
        assert_eq!(got, want, "{lab:?}");
        outside += u32::from(want.is_some_and(|w| !w.1));
    }
    assert!(outside > 100_000, "{outside}");
}

fn profiles(wide: bool) -> Vec<(&'static str, Profile)> {
    let named = [
        ("srgb", IccProfile::srgb()),
        ("display p3", IccProfile::display_p3()),
        ("adobe rgb", IccProfile::adobe_rgb()),
        ("prophoto", IccProfile::prophoto_rgb()),
    ];
    let bound = |(name, profile): (&'static str, _)| {
        let profile: std::sync::Arc<IccProfile> = profile;
        Profile::new(&profile, wide).ok().map(|p| (name, p))
    };
    named.into_iter().filter_map(bound).collect()
}

fn colorize_inputs<T: Both>(random: &mut Random, wide: bool) {
    let profiles = profiles(wide);
    assert!(profiles.len() >= 2);
    for case in 0..60 {
        let size = size(random, 90);
        let side = [16, 17, 32, 16 + random.below(60) as u32][random.below(4)];
        let src = layer::<T>(random, size);
        let (name, profile) = &profiles[random.below(profiles.len())];
        let model = color::Model::new(profile);
        let case = format!("case {case}: {name} {size:?} to {side}");
        same_run(
            random,
            &case,
            |control| {
                let out = profile.input(&src, size, side, control)?;
                Ok(out.into_iter().map(bit).collect::<Vec<_>>())
            },
            |job| {
                let mut out = vec![0.0; 3 * (side * side) as usize];
                color::input(&src, size, &model, side, &mut out, job)?;
                Ok(out.into_iter().map(bit).collect())
            },
        );
    }
}

#[test]
fn colorizes_input_matches() {
    let mut random = Random(1324);
    colorize_inputs::<u8>(&mut random, false);
    colorize_inputs::<u16>(&mut random, true);
}

/// The sliders, each at 0, an end or anywhere.
fn sliders(random: &mut Random) -> (Adjust, color::Adjust) {
    let mut slider = |low: f64, high: f64| match random.below(5) {
        0 | 1 => 0.0,
        2 => [low, high][random.below(2)],
        3 => (low + unit(random) * (high - low)).round(),
        _ => low + unit(random) * (high - low),
    };
    let want = color::Adjust {
        saturation: slider(-50.0, 50.0),
        cyan_red: slider(-50.0, 50.0),
        magenta_green: slider(-50.0, 50.0),
        yellow_blue: slider(-50.0, 50.0),
        color_artifact_reduction: slider(0.0, 100.0),
    };
    let live = Adjust {
        saturation: want.saturation,
        cyan_red: want.cyan_red,
        magenta_green: want.magenta_green,
        yellow_blue: want.yellow_blue,
        color_artifact_reduction: want.color_artifact_reduction,
    };
    (live, want)
}

/// A model's chroma: waves, any values, one color, none, or a ramp through 0.
fn chroma(random: &mut Random, side: u32) -> Vec<f32> {
    let kind = random.below(5);
    let (reach, period) = (random.unit() * 130.0, 2.0 + random.unit() * 40.0);
    let at = |i: usize| (i % side as usize) as f32 - side as f32 / 2.0;
    (0..2 * (side * side) as usize)
        .map(|i| match kind {
            0 => reach * (at(i) / period).sin(),
            1 => (random.unit() * 2.0 - 1.0) * reach,
            2 => reach - 60.0,
            3 => 0.0,
            _ => at(i),
        })
        .collect()
}

#[test]
fn the_adjusted_plane_matches() {
    let mut random = Random(1325);
    let mut refused = 0;
    for case in 0..500 {
        let side = [16, 17, 40, 16 + random.below(50) as u32][random.below(4)];
        let mut plane = chroma(&mut random, side);
        if random.below(16) == 0 {
            let at = random.below(plane.len());
            plane[at] = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY][random.below(3)];
        }
        let (adjust, want) = sliders(&mut random);
        let wide = |p: Vec<[f64; 2]>| p.into_iter().map(bits64).collect::<Vec<_>>();
        let want_plane = color::adjusted_plane(&plane, side, &want).map(wide);
        let got = live::adjusted_plane(&plane, side, &adjust).map(wide);
        assert!(got == want_plane, "case {case}: {side} {adjust:?}");
        refused += u32::from(got.is_err());
    }
    assert!(refused > 10, "{refused}");
}

fn reconstructions<T: Both>(random: &mut Random, wide: bool) -> [usize; 3] {
    let profiles = profiles(wide);
    let mut scales = [0; 3];
    for case in 0..160 {
        let size = size(random, 60);
        let side = [16, 17, 32, 16 + random.below(50) as u32][random.below(4)];
        let src = layer::<T>(random, size);
        let (name, profile) = &profiles[random.below(profiles.len())];
        let model = color::Model::new(profile);
        let (_, adjust) = sliders(random);
        let plane = color::adjusted_plane(&chroma(random, side), side, &adjust).unwrap();
        for ab in plane.iter().step_by(7) {
            let t = color::gamut_scale(&model, unit(random) * 100.0, *ab);
            scales[if t == 0.0 {
                0
            } else {
                1 + usize::from(t == 1.0)
            }] += 1;
        }
        let case = format!("case {case}: {name} {size:?} from {side} {adjust:?}");
        same_run(
            random,
            &case,
            |control| profile.reconstruct(&src, size, &plane, side, control),
            |job| {
                let mut out = vec![[T::from_bits(0); 4]; src.len()];
                color::reconstruct(&src, size, &model, &plane, side, &mut out, job)?;
                Ok(out)
            },
        );
    }
    scales
}

#[test]
fn the_colorized_layer_matches() {
    let mut random = Random(1326);
    let byte = reconstructions::<u8>(&mut random, false);
    let wide = reconstructions::<u16>(&mut random, true);
    // Colours inside the gamut, and ones whose chroma gives way.
    assert!(byte[1] > 500 && byte[2] > 500, "{byte:?}");
    assert!(wide[1] > 500 && wide[2] > 500, "{wide:?}");
}

/// The codes round away a colour's last bits and its chroma scale's, so the linear components are compared as they
/// are.
#[test]
fn the_colorized_components_match() {
    let mut random = Random(1327);
    let profiles = profiles(true);
    for case in 0..300 {
        let size = size(&mut random, 60);
        let side = [16, 17, 32, 16 + random.below(50) as u32][random.below(4)];
        let src = layer::<u16>(&mut random, size);
        let (name, profile) = &profiles[random.below(profiles.len())];
        let model = color::Model::new(profile);
        let (_, adjust) = sliders(&mut random);
        let plane = color::adjusted_plane(&chroma(&mut random, side), side, &adjust).unwrap();
        let mut out = vec![[0; 4]; src.len()];
        let job = Job::default();
        let job = JobContext::new(&job);
        color::reconstruct(&src, size, &model, &plane, side, &mut out, job).unwrap();
        let want = model.seen.into_inner();
        let got = live::colorized_linear(profile, &src, size, &plane, side).unwrap();
        assert_eq!(got.len(), want.len());
        for (i, (got, want)) in got.iter().zip(&want).enumerate() {
            let case = format!("case {case}: {name} {size:?} from {side}, pixel {i}");
            assert_eq!(bits64(*got), bits64(*want), "{case}");
        }
    }
}
