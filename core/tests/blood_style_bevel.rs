//! The bevels' laws and their Texture in `blood/` against the Rust they replaced (`common/<module>_oracle.rs`), bit for
//! bit: every number, every plane, with checkpoints, reports and cancels.

use std::sync::Arc;

use doctored_core::blood::probe::brush::{tile_level, PatternSampler};
use doctored_core::blood::probe_styles::{self as live, Bevel, BevelNumbers};
use doctored_core::style::{BevelStyle, BevelTechnique, PatternTile};

use crate::kernel_parity::{same_run, size};
use crate::random_bits::{bit, bits, Random, EDGES};
use crate::style_inputs::{coverage, origin, px, share};
use crate::{
    style_bevel_chisel_oracle as chisel, style_bevel_smooth_oracle as smooth,
    style_texture_oracle as texture,
};

const STYLES: [BevelStyle; 4] = [
    BevelStyle::OuterBevel,
    BevelStyle::InnerBevel,
    BevelStyle::Emboss,
    BevelStyle::PillowEmboss,
];
const TECHNIQUES: [BevelTechnique; 3] = [
    BevelTechnique::Smooth,
    BevelTechnique::ChiselHard,
    BevelTechnique::ChiselSoft,
];

fn plane_bits(plane: Vec<f32>) -> Vec<u32> {
    plane.into_iter().map(bit).collect()
}

/// Heights or a shading: unit values with flat stretches, or anything an f32 holds.
fn heights(random: &mut Random, count: usize) -> Vec<f32> {
    let kind = random.below(4);
    (0..count)
        .map(|_| match kind {
            0 => random.unit(),
            1 => random.below(256) as f32 / 255.0,
            2 => [0.0, 0.5, 1.0, -0.5][random.below(4)],
            _ => match random.below(30) {
                0 => random.component(),
                _ => random.unit() * 2.0 - 1.0,
            },
        })
        .collect()
}

/// A light from an angle and an altitude, overhead and level among them.
fn light(random: &mut Random) -> (f32, f32, f32) {
    let angle = (random.below(361) as f32).to_radians();
    let altitude = [0.0, 90.0, 30.0, random.unit() * 90.0][random.below(4)].to_radians();
    let level = altitude.cos();
    let lz = [altitude.sin(), 1.0, 0.0][[0, 0, 0, 0, 1, 2][random.below(6)]];
    (level * angle.cos(), -level * angle.sin(), lz)
}

fn same_numbers(b: Bevel) {
    let gain = chisel::facet_gain(b.style, b.technique, b.size, b.depth);
    let want = BevelNumbers {
        smooth: smooth::applies(b.style, b.technique),
        chisel: chisel::chisel_law_applies(b.style, b.technique),
        width: smooth::law_width(b.style, b.size),
        soften_width: smooth::pair_width(b.soften),
        smooth_reach: smooth::smooth_reach(b.style, b.size, b.soften),
        chisel_reach: chisel::chisel_law_reach(b.style, b.technique, b.size, b.soften),
        cut: smooth::outside_cut(b.style, b.technique, b.size, b.altitude),
        gain: bit(gain),
    };
    let got = live::bevel_numbers(b);
    let gain = bit(f32::from_bits(got.gain));
    assert_eq!(BevelNumbers { gain, ..got }, want, "{b:?}");
}

#[test]
fn a_bevels_numbers_match() {
    let mut random = Random(3300);
    let every = STYLES.into_iter().flat_map(|s| TECHNIQUES.map(|t| (s, t)));
    for (style, technique) in every {
        let bevel = Bevel {
            style,
            technique,
            size: 0.0,
            soften: 0.0,
            depth: 1.0,
            altitude: 30.0,
        };
        for size in (0..=1000).map(|k| k as f32 / 4.0).chain(EDGES) {
            for altitude in [0.0, 44.999_996, 45.0, 60.0, 90.0].into_iter().chain(EDGES) {
                same_numbers(Bevel {
                    size,
                    altitude,
                    ..bevel
                });
            }
            for soften in (0..=16).map(|k| k as f32).chain(EDGES) {
                same_numbers(Bevel {
                    size,
                    soften,
                    ..bevel
                });
            }
        }
        for _ in 0..200_000 {
            let any = |random: &mut Random| f32::from_bits(random.next() as u32);
            same_numbers(Bevel {
                size: [random.unit() * 250.0, any(&mut random)][random.below(2)],
                soften: [random.unit() * 16.0, any(&mut random)][random.below(2)],
                depth: [random.unit() * 10.0, random.component()][random.below(2)],
                altitude: random.unit() * 90.0,
                ..bevel
            });
        }
    }
}

#[test]
fn a_smooth_height_and_its_pillow_match() {
    let mut random = Random(3301);
    for round in 0..500 {
        let (w, h) = size(&mut random, 60);
        let plane = coverage(&mut random, (w, h));
        let (style, size) = (STYLES[round % 4], px(&mut random, 40.0));
        same_run(
            &mut random,
            &format!("{round}: {w} x {h}, {style:?} at {size:?}"),
            |control| live::smooth_height(&plane, (w, h), style, size, control).map(plane_bits),
            |job| smooth::smooth_height_with_job(&plane, w, h, style, size, job).map(plane_bits),
        );
        let given = heights(&mut random, plane.len());
        assert_eq!(
            plane_bits(live::pillow_height(&given, &plane)),
            plane_bits(smooth::pillow_height(&given, &plane)),
            "{round}: pillow"
        );
    }
    for size in [8.0, 0.0] {
        same_run(
            &mut random,
            "no pixel",
            |control| live::smooth_height(&[], (0, 0), BevelStyle::Emboss, size, control),
            |job| smooth::smooth_height_with_job(&[], 0, 0, BevelStyle::Emboss, size, job),
        );
    }
}

/// A coverage or a shading longer than its plane is read as far as the plane goes, and the answer is as long as it was.
#[test]
fn a_bevels_plane_of_another_size_matches() {
    let mut random = Random(3306);
    for round in 0..300 {
        let (w, h) = size(&mut random, 30);
        let longer = (w, h + 1 + random.below(9) as u32);
        let shape = coverage(&mut random, longer);
        let d = heights(&mut random, shape.len());
        let (style, size) = (STYLES[round % 4], px(&mut random, 12.0));
        let case = format!("{round}: {} for {w} x {h}, {size:?}", shape.len());
        same_run(
            &mut random,
            &case,
            |control| live::smooth_height(&shape, (w, h), style, size, control).map(plane_bits),
            |job| smooth::smooth_height_with_job(&shape, w, h, style, size, job).map(plane_bits),
        );
        same_run(
            &mut random,
            &case,
            |control| live::soften_shading(&d, (w, h), size, control).map(plane_bits),
            |job| smooth::soften_shading_with_job(d.clone(), w, h, size, job).map(plane_bits),
        );
        let lit = (random.unit() * 9.0, light(&mut random), false);
        same_run(
            &mut random,
            &case,
            |control| live::smooth_shade(&d, None, (w, h), lit, control).map(plane_bits),
            |job| {
                let (gain, light, down) = lit;
                smooth::smooth_shade_with_job(&d, None, w, h, gain, light, down, job)
                    .map(plane_bits)
            },
        );
        let (given, n_out) = (
            d.len().saturating_sub(random.below(12)),
            random.below(6) as u32,
        );
        same_run(
            &mut random,
            &case,
            |control| {
                live::cut_outside(&d[..given], &shape, (w, h), n_out, control).map(plane_bits)
            },
            |job| {
                let given = d[..given].to_vec();
                smooth::cut_outside_with_job(given, &shape, w, h, n_out, job).map(plane_bits)
            },
        );
    }
}

#[test]
fn a_smooth_shading_softened_and_cut_matches() {
    let mut random = Random(3302);
    let mut cut = 0;
    for round in 0..600 {
        let (w, h) = size(&mut random, 60);
        let count = w as usize * h as usize;
        let height = heights(&mut random, count);
        let texture = (random.below(2) == 0).then(|| heights(&mut random, count));
        let texture = texture.as_deref().map(|t| (t, -16.1 * random.unit()));
        let gain = match random.below(6) {
            0 => random.component(),
            _ => random.unit() * 60.0 - 20.0,
        };
        let lit = (gain, light(&mut random), random.below(2) == 0);
        let case = format!(
            "{round}: {w} x {h}, {lit:?}, textured {}",
            texture.is_some()
        );
        same_run(
            &mut random,
            &case,
            |control| live::smooth_shade(&height, texture, (w, h), lit, control).map(plane_bits),
            |job| {
                let (gain, light, down) = lit;
                smooth::smooth_shade_with_job(&height, texture, w, h, gain, light, down, job)
                    .map(plane_bits)
            },
        );
        let soften = px(&mut random, 16.0);
        same_run(
            &mut random,
            &format!("{case}, softened {soften:?}"),
            |control| live::soften_shading(&height, (w, h), soften, control).map(plane_bits),
            |job| {
                smooth::soften_shading_with_job(height.clone(), w, h, soften, job).map(plane_bits)
            },
        );
        let (shape, n_out) = (coverage(&mut random, (w, h)), random.below(20) as u32);
        let kept = same_run(
            &mut random,
            &format!("{case}, cut at {n_out}"),
            |control| live::cut_outside(&height, &shape, (w, h), n_out, control).map(plane_bits),
            |job| {
                smooth::cut_outside_with_job(height.clone(), &shape, w, h, n_out, job)
                    .map(plane_bits)
            },
        );
        cut += usize::from(kept != Some(plane_bits(height)));
    }
    assert!(cut > 100, "{cut}");
}

#[test]
fn a_chisels_facet_matches() {
    let mut random = Random(3303);
    for round in 0..600 {
        let (w, h) = size(&mut random, 70);
        let signed: Vec<f32> = (0..w * h)
            .map(|_| match random.below(12) {
                0 => EDGES[random.below(EDGES.len())],
                1..=4 => random.below(60) as f32 - 30.5,
                _ => random.unit() * 60.0 - 30.0,
            })
            .collect();
        let (style, size) = (STYLES[round % 4], px(&mut random, 40.0));
        let w = if random.below(20) == 0 { 0 } else { w };
        same_run(
            &mut random,
            &format!("{round}: {w} wide, {style:?} at {size:?}"),
            |control| live::facet_height(&signed, w, style, size, control).map(plane_bits),
            |job| chisel::facet_height_with_job(&signed, w, style, size, job).map(plane_bits),
        );
    }
}

fn tile(random: &mut Random) -> PatternTile {
    let (width, height) = size(random, 14);
    PatternTile {
        width,
        height,
        rgba: (0..width * height * 4)
            .map(|_| random.next() as u8)
            .collect(),
        samples: None,
    }
}

#[test]
fn a_textures_heights_match() {
    let mut random = Random(3304);
    for round in 0..500 {
        let tile = tile(&mut random);
        let scale = [1.0, 0.5, 0.75, 2.0, 0.1 + f64::from(random.unit())][random.below(5)];
        let angle = [0.0, 0.0, 90.0, f64::from(random.unit()) * 360.0][random.below(4)];
        let sampler = PatternSampler {
            level: Arc::new(tile_level(&tile, scale, angle)),
            origin: (
                f64::from(random.unit()) * 40.0 - 20.0,
                random.below(40) as f64 - 20.0,
            ),
            linear: false,
        };
        let ((w, h), from) = (size(&mut random, 40), origin(&mut random));
        same_run(
            &mut random,
            &format!("{round}: {w} x {h} from {from:?}, {scale} at {angle}"),
            |control| live::texture_heights(&sampler, (w, h), from, control).map(plane_bits),
            |job| {
                let (level, at) = (&*sampler.level, sampler.origin);
                texture::texture_heights_with_job(level, at, w, h, from, job).map(plane_bits)
            },
        );
        let (given, mask) = (
            heights(&mut random, w as usize * h as usize),
            coverage(&mut random, (w, h)),
        );
        let mut want = given.clone();
        texture::mask_heights(&mut want, &mask);
        assert_eq!(
            plane_bits(live::mask_heights(&given, &mask)),
            plane_bits(want),
            "{round}: masked"
        );
    }
}

#[test]
fn a_textures_slope_and_shading_match() {
    let mut random = Random(3305);
    for _ in 0..1_000_000 {
        let of = [
            share(&mut random),
            random.component(),
            px(&mut random, 250.0),
        ];
        let invert = random.below(2) == 0;
        assert_eq!(
            bit(live::texture_gain(of[0], invert, of[1], of[2])),
            bit(texture::texture_gain(of[0], invert, of[1], of[2])),
            "{of:?}, {invert}"
        );
        let light = light(&mut random);
        let [hx, hy] = match random.below(4) {
            0 => random.components(),
            _ => [random.unit() * 6.0 - 3.0, random.unit() * 6.0 - 3.0],
        };
        assert_eq!(
            bit(live::texture_shade(hx, hy, light)),
            bit(texture::shade(hx, hy, light)),
            "{hx:?}, {hy:?} under {light:?}"
        );
    }
    for _ in 0..200_000 {
        let (w, h) = size(&mut random, 7);
        let mut t = heights(&mut random, w as usize * h as usize);
        if random.below(30) == 0 {
            t.pop();
        }
        let at = (random.below(12) as i64 - 2, random.below(12) as i64 - 2);
        let (k, gain) = (random.below(5) as i64 - 1, random.unit() * 20.0 - 10.0);
        let slope = |(x, y): (f32, f32)| bits([x, y]);
        assert_eq!(
            slope(live::texture_slope(&t, (w, h), at, k, gain)),
            slope(texture::texture_slope(&t, w, h, at.0, at.1, k, gain)),
            "{at:?} by {k} of {w} x {h}"
        );
    }
}
