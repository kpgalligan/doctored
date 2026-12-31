//! A pattern tile's levels in `blood/pattern_tile.blood` against the Rust they replaced
//! (`common/pattern_tile_levels_oracle.rs`): the halvings, the turn, the lattice and the residual scale, for colour and ink.

use std::sync::Arc;

use doctored_core::blood::probe::brush as live;

use crate::pattern_tile_levels_oracle as oracle;
use crate::random_bits::{bit64, bits, Random};

const SCALES: [f64; 18] = [
    1.0,
    0.5,
    0.25,
    0.125,
    0.01,
    0.37,
    0.999_999,
    1.5,
    10.0,
    1.0e-3,
    1.0e-30,
    1.0e-310,
    0.0,
    -0.0,
    -1.0,
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
];

const ANGLES: [f64; 20] = [
    0.0,
    -0.0,
    90.0,
    -90.0,
    180.0,
    -180.0,
    270.0,
    360.0,
    -450.0,
    45.0,
    -45.0,
    135.0,
    30.0,
    1.0e-12,
    1.0e-310,
    90.000_000_000_001,
    1.0e17,
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
];

fn scale(random: &mut Random) -> f64 {
    let v = SCALES[random.below(SCALES.len())];
    match random.below(4) {
        0 => v.next_down(),
        1 => v.next_up(),
        2 => 0.01 + f64::from(random.unit()) * 1.2,
        _ => v,
    }
}

fn angle(random: &mut Random) -> f64 {
    let v = ANGLES[random.below(ANGLES.len())];
    match random.below(4) {
        0 => v.next_up(),
        1 | 2 => f64::from(random.unit()) * 720.0 - 360.0,
        _ => v,
    }
}

/// A level by its numbers' bits.
fn level<const N: usize>(level: &live::LevelOf<N>) -> (Vec<u64>, Vec<[u32; N]>) {
    let mut numbers = vec![
        level.width.into(),
        level.height.into(),
        level.extended.into(),
        level.rotation.is_some().into(),
        bit64(level.scale.0),
        bit64(level.scale.1),
    ];
    if let Some(l) = level.rotation {
        numbers.extend(
            [
                l.cos,
                l.sin,
                l.v1.0,
                l.v1.1,
                l.v2.0,
                l.v2.1,
                l.det,
                l.raster_origin.0,
                l.raster_origin.1,
            ]
            .map(bit64),
        );
    }
    (
        numbers,
        level.premultiplied.iter().map(|&p| bits(p)).collect(),
    )
}

#[test]
fn the_levels_size_matches() {
    let mut random = Random(3731);
    for v in SCALES {
        for v in [v, v.next_down(), v.next_up()] {
            assert_eq!(live::mip_level(v), oracle::mip_level(v), "{v:?}");
        }
    }
    // Each power of two is a switch.
    for power in 0..40 {
        let v = 0.5f64.powi(power);
        for v in [v, v.next_down(), v.next_up()] {
            assert_eq!(live::mip_level(v), oracle::mip_level(v), "{v:?}");
        }
    }
    let mut turned = 0;
    for _ in 0..1_000_000 {
        let (w, h) = (random.below(600) as u32, random.below(600) as u32);
        let (scale, angle) = (scale(&mut random), angle(&mut random));
        let got = live::level_dims(w, h, scale, angle);
        assert_eq!(
            got,
            oracle::level_dims(w, h, scale, angle),
            "{w} by {h} at {scale:?}, {angle:?}"
        );
        turned += usize::from(got.0 > 600);
    }
    assert!(turned > 10_000, "{turned}");
}

#[test]
fn a_level_of_any_samples_matches() {
    let mut random = Random(3732);
    let mut turned = 0;
    for round in 0..12_000 {
        let most = if round % 200 == 0 { 150 } else { 17 };
        let (w, h) = (random.below(most) as u32, random.below(most) as u32);
        let (scale, angle) = (scale(&mut random), angle(&mut random));
        // A texel too few or too many, now and then.
        let count = (w.max(1) * h.max(1)) as usize + [0, 0, 0, 1][random.below(4)];
        let count = count - [0, 0, 0, 1][random.below(4)];
        let texels: Vec<[f32; 5]> = (0..count).map(|_| random.components()).collect();
        let got = live::ink_level(texels.clone(), w, h, scale, angle);
        let want = oracle::ink_level(texels, w, h, scale, angle);
        turned += usize::from(got.rotation.is_some());
        assert_eq!(
            level(&got),
            level(&want),
            "{w} by {h} at {scale:?}, {angle:?}"
        );
    }
    assert!(turned > 6000, "{turned}");
}

#[test]
fn a_tiles_texels_become_a_level_the_same() {
    let mut random = Random(3733);
    for round in 0..6000 {
        let most = if round % 100 == 0 { 60 } else { 9 };
        let (width, height) = (1 + random.below(most) as u32, 1 + random.below(most) as u32);
        // A raster may be cut short: the texels it lacks are clear.
        let bytes = (width * height * 4) as usize - [0, 0, 0, 1, 4, 5][random.below(6)].min(4);
        let tile = live::PatternTile {
            width,
            height,
            rgba: (0..bytes).map(|_| random.next() as u8).collect(),
            samples: None,
        };
        let (scale, angle) = (scale(&mut random), angle(&mut random));
        let mixed = |[r, g, b]: [u8; 3]| [g ^ 0x55, b, r.wrapping_mul(3)];
        let (mut asked, mut wanted) = (Vec::new(), Vec::new());
        let got = live::tile_level_mapped(&tile, scale, angle, &mut |rgb| {
            asked.push(rgb);
            mixed(rgb)
        });
        let want = oracle::tile_level_mapped(&tile, scale, angle, &mut |rgb| {
            wanted.push(rgb);
            mixed(rgb)
        });
        assert_eq!(level(&got), level(&want), "{scale:?}, {angle:?}");
        assert_eq!(asked, wanted, "the texels asked for");
        let got = live::tile_level(&tile, scale, angle);
        let want = oracle::tile_level_mapped(&tile, scale, angle, &mut |rgb| rgb);
        assert_eq!(level(&got), level(&want), "{scale:?}, {angle:?}");

        let origin = (3.5, -2.0);
        let inks: Vec<[f32; 4]> = (0..61).map(|_| random.components()).collect();
        let ink = |own: Option<[f32; 4]>, rgb: [u8; 3]| {
            assert_eq!(own, None);
            inks[rgb.iter().map(|&v| usize::from(v)).sum::<usize>() % inks.len()]
        };
        let got = live::ink_sampler(&tile, scale, angle, origin, &mut |own, rgb| ink(own, rgb));
        let want = oracle::ink_sampler(&tile, scale, angle, origin, &mut |own, rgb| ink(own, rgb));
        assert_eq!(level(&got.level), level(&want.level), "ink");
        assert_eq!(got.origin, want.origin);
        let _ = Arc::strong_count(&got.level);
    }
}
