//! What a native file's sources and planes are counted as in Blood (`blood/{native_sources_assets,drdc_capacity,source_transform,
//! source_asset,native_magic}.blood`), against the Rust it replaced (`common/{native_sources,drdc_capacity,source_transform}_oracle.rs`).

use doctored_core::blood::probe_native as live;
use doctored_core::source_asset::SourceLink;
use doctored_core::source_transform::SourceTransform;

use crate::random_bits::Random;
use crate::{
    drdc_capacity_oracle as caps, native_sources_oracle as oracle, source_transform_oracle,
};

#[test]
fn a_native_magic_is_told_the_same() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a file");
    let path = path.to_str().unwrap();
    for magic in [b"DRDC", b"RZDC"] {
        for end in 0..=4 {
            let head = &magic[..end];
            assert_eq!(live::is_native_magic(head), end == 4);
            std::fs::write(path, head).unwrap();
            assert_eq!(live::file_is_native(path), end == 4);
        }
        for at in 0..4 {
            for value in 0..=255 {
                let mut head = [&magic[..], b"more"].concat();
                head[at] = value;
                let want = oracle::is_native_magic(&head);
                assert_eq!(live::is_native_magic(&head), want);
                assert_eq!(want, value == magic[at]);
            }
        }
    }
    assert!(!live::file_is_native(folder.path().to_str().unwrap()));
    assert!(!live::file_is_native("no such file"));
}

/// A side near one that a cap turns on, or any.
fn side(random: &mut Random) -> u32 {
    match random.below(6) {
        0 => random.below(4) as u32,
        1 => 10_000 + random.below(3) as u32 - 1,
        2 => 100_000_000 + random.below(3) as u32 - 1,
        3 => random.next() as u32,
        _ => random.below(30_000) as u32,
    }
}

/// A count near one of `caps`, or any.
fn near(random: &mut Random, caps: &[u64]) -> u64 {
    match random.below(4) {
        0 => random.next(),
        1 => random.next() >> random.below(64),
        _ => caps[random.below(caps.len())]
            .wrapping_add(random.below(5) as u64)
            .wrapping_sub(2),
    }
}

#[test]
fn a_masters_sizes_are_the_same() {
    let mut random = Random(4610);
    let mut kept = 0;
    for _ in 0..400_000 {
        let size = (side(&mut random), side(&mut random));
        let depth = [8, 16, 32, 0, 24, 255][random.below(6)];
        let cap = [live::MAX_DECODED_BYTES, 8 << 30, u64::MAX][random.below(3)];
        let total = near(&mut random, &[0, cap, u64::MAX]);
        let mut held = total;
        let want = oracle::source_plane_capacity(size, depth, &mut held, cap);
        kept += usize::from(want.is_ok());
        assert_eq!(live::plane_capacity(size, depth, total, cap), (want, held));
        let want = (
            oracle::single_image_capacity(size, depth),
            oracle::png_bound(size, depth),
            oracle::byte_source_png_encode_scratch(size),
        );
        assert_eq!(live::image_sizes(size, depth), want, "{size:?} {depth}");
    }
    assert!(kept > 20_000, "{kept}");
    // A decoder that allocates less than any build's: the sentence no image reaches otherwise.
    let made = live::small_image((1000, 700), 8, 2_799_999);
    let want = "A 1000 \u{d7} 700 image is too large to keep at 8 bits: one image holds at most about 0 megapixels at that depth, so closing other documents will not help. Use a smaller image.";
    assert_eq!(made, Err(want.into()));
    assert_eq!(live::small_image((1000, 700), 8, 2_800_000), Ok(()));
    assert_eq!(live::small_image((1000, 700), 16, 0), Ok(()));
}

#[test]
fn a_profiles_and_a_payloads_capacity_is_the_same() {
    let mut random = Random(4611);
    const MIB: u64 = 1 << 20;
    for _ in 0..300_000 {
        // A total the capacity itself has let through.
        let bytes = near(&mut random, &[0, 16 * MIB]) % (1 << 40);
        let total = near(&mut random, &[0, 48 * MIB, 64 * MIB]) % (64 * MIB + 1);
        let mut held = total;
        let want = oracle::profile_capacity(bytes as usize, &mut held);
        assert_eq!(live::profile_capacity(bytes as usize, total), (want, held));
        let bytes = near(&mut random, &[0, 256 * MIB]);
        let total = near(&mut random, &[0, 256 * MIB, 512 * MIB]) % (512 * MIB + 1);
        let mut held = total;
        let want = oracle::raw_capacity(bytes, &mut held);
        assert_eq!(live::raw_capacity(bytes, total), (want, held));
    }
}

#[test]
fn the_formats_caps_are_the_same_from_both_sides() {
    let mut random = Random(4612);
    const PIXELS: u64 = 100_000_000;
    let counts = [
        0,
        256,
        1024,
        4 * PIXELS,
        68 * PIXELS,
        64 * PIXELS,
        1 << 29,
        u64::MAX,
    ];
    let names = [
        "canvas",
        "layers",
        "layer pixels",
        "mask",
        "mask pixels",
        "group pixels",
        "channels",
        "decoded",
        "slot",
    ];
    let mut kept = [0; 9];
    for _ in 0..200_000 {
        let (count, w, h) = (
            near(&mut random, &counts),
            side(&mut random),
            side(&mut random),
        );
        // The writer and the reader ask for channels with a count of their own, small enough to tell the pixels' cap.
        let few = random.below(300) as u64;
        for (i, name) in names.into_iter().enumerate() {
            let count = if name == "channels" && random.below(4) > 0 {
                few
            } else {
                count
            };
            let want = match name {
                "canvas" => caps::canvas_size(w, h),
                "layers" => caps::layer_count(count as usize).map(|_| ()),
                "layer pixels" => caps::layer_pixels(count),
                "mask" => caps::mask_dimensions((w, h)),
                "mask pixels" => caps::mask_pixels(count),
                "group pixels" => caps::group_pixels(count),
                "channels" => caps::channel_count(count as usize, w, h).map(|_| ()),
                "decoded" => caps::decoded_bytes(count),
                _ => caps::slot_length(count as usize, w, "a slot é").map(|_| ()),
            };
            assert_eq!(live::cap(name, count, w, h), want, "{name} {count} {w} {h}");
            kept[i] += usize::from(want.is_ok());
        }
        let parts: [u64; 5] = std::array::from_fn(|_| {
            near(&mut random, &[0, live::MAX_DECODED_BYTES, u64::MAX]) >> random.below(3)
        });
        let [a, b, c, d, e] = parts;
        assert_eq!(
            doctored_core::warp_decoded_capacity(a, b, c, d, e),
            caps::warp_decoded_capacity(a, b, c, d, e)
        );
        let small = parts.map(|n| n % 400_000_000);
        let [a, b, c, d, e] = small;
        assert_eq!(
            doctored_core::warp_decoded_capacity(a, b, c, d, e),
            caps::warp_decoded_capacity(a, b, c, d, e)
        );
    }
    assert!(kept.iter().all(|&n| n > 5000 && n < 195_000), "{kept:?}");
}

#[test]
fn an_edit_fits_the_same() {
    let mut random = Random(4613);
    const PIXELS: u64 = 100_000_000;
    let mut fits = [0; 3];
    for _ in 0..200_000 {
        let sizes = |random: &mut Random| -> Vec<[u32; 2]> {
            let count = match random.below(60) {
                0 => 1023 + random.below(3),
                _ => random.below(7),
            };
            let large = random.below(3) > 0;
            (0..count)
                .map(|_| match (large, random.below(12)) {
                    (_, 0) => [side(random), side(random)],
                    (true, _) => [
                        9_990 + random.below(12) as u32,
                        9_990 + random.below(12) as u32,
                    ],
                    _ => [1 + random.below(5000) as u32, 1 + random.below(5000) as u32],
                })
                .collect()
        };
        let (before, after) = (sizes(&mut random), sizes(&mut random));
        let pairs = |sizes: &[[u32; 2]]| sizes.iter().map(|&s| s.into()).collect::<Vec<_>>();
        let (b, a) = (pairs(&before), pairs(&after));
        let sources = std::array::from_fn(|_| match random.below(4) {
            0 => near(&mut random, &[0, 4 * PIXELS]),
            _ => random.below(1000) as u64,
        });
        let largest = near(&mut random, &[0, 400_000_000]);
        let decoder = [512 << 20, 0, u64::MAX][random.below(3)];
        let want = caps::layers_fit(&b, &a, sources, largest, decoder);
        assert_eq!(
            live::layers_fit(&before, &after, sources, largest, decoder),
            want
        );
        fits[0] += usize::from(want);
        let parts = near(&mut random, &[0, 68 * PIXELS]);
        let want = caps::masks_fit(&b, &a, parts);
        assert_eq!(live::masks_fit(&before, &after, parts), want);
        fits[1] += usize::from(want);
        assert_eq!(live::total_pixels(&after), caps::total_pixels(a));
        let mut pair = |cap: u64| std::array::from_fn(|_| near(&mut random, &[0, cap]));
        let (masks, groups) = (pair(68 * PIXELS), pair(64 * PIXELS));
        let channels = std::array::from_fn(|i| match i % 3 {
            0 => random.below(12) as u32,
            _ => side(&mut random),
        });
        let want = caps::edit_fits(masks, groups, channels);
        assert_eq!(live::edit_fits(masks, groups, channels), want);
        fits[2] += usize::from(want);
    }
    assert!(fits.iter().all(|&n| n > 5000 && n < 195_000), "{fits:?}");
}

/// A coordinate, some of them whole, a hair off whole, or past what a canvas has.
fn place(random: &mut Random) -> f64 {
    let whole = random.below(4001) as f64 - 2000.0;
    match random.below(12) {
        0 => whole + 1e-9,
        1 => whole - 0.9e-9,
        2 => whole + 1.1e-9,
        3 => whole + 0.5,
        4 => [2_147_483_647.0, -2_147_483_648.0, 4e9, -4e9, 1e300][random.below(5)] + whole / 1e4,
        5 => f64::from_bits(random.next()),
        6 => [0.0, -0.0, -1e-10, 1e-10][random.below(4)],
        7 => [f64::NAN, f64::INFINITY, f64::NEG_INFINITY][random.below(3)],
        _ => whole + f64::from(random.unit()),
    }
}

#[test]
fn a_maps_canvas_box_is_the_same() {
    use source_transform_oracle as want;
    let mut random = Random(4614);
    let bits = |b: Option<(f64, f64, f64, f64)>| b.map(|b| <[f64; 4]>::from(b).map(f64::to_bits));
    let (mut boxes, mut landed) = (0, [0; 2]);
    let mut heard = std::collections::BTreeMap::<String, usize>::new();
    for _ in 0..600_000 {
        let odd = random.below(4) == 0;
        let one = |random: &mut Random| match odd {
            true => place(random),
            false => f64::from(random.unit()) * 9000.0 - 3000.0,
        };
        let corners = std::array::from_fn(|_| (one(&mut random), one(&mut random)));
        assert_eq!(
            bits(live::corner_box(corners)),
            bits(want::corner_box(corners))
        );
        let made = live::bounds_of_corners(corners);
        assert_eq!(made, want::bounds_of_corners(corners), "{corners:?}");
        boxes += usize::from(made.is_some());

        let size = match random.below(5) {
            0 => (side(&mut random), side(&mut random)),
            _ => (random.below(4000) as u32, random.below(4000) as u32),
        };
        let offset = (
            random.next() as i32 >> random.below(32),
            random.below(99) as i32,
        );
        let factor = |random: &mut Random| match random.below(9) {
            0 => place(random),
            1 => 0.0,
            2 => 1.0,
            _ => f64::from(random.unit()) * 3.0 - 1.5,
        };
        let mut forward: [f64; 9] = std::array::from_fn(|_| factor(&mut random));
        if random.below(3) > 0 {
            for v in &mut forward[6..8] {
                *v /= 1000.0;
            }
            forward[8] = 1.0;
        }
        let corner_bits = |c: Option<[(f64, f64); 4]>| {
            // Which NaN a division answers is the compiler's choice.
            let bit = |v: f64| if v.is_nan() { u64::MAX } else { v.to_bits() };
            c.map(|c| c.map(|(x, y)| (bit(x), bit(y))))
        };
        assert_eq!(
            corner_bits(live::project_corners(size, offset, &forward)),
            corner_bits(want::project_corners(size, offset, &forward))
        );
        let affine: [f64; 6] = std::array::from_fn(|_| factor(&mut random));
        for (i, transform) in [
            SourceTransform::Affine(affine),
            SourceTransform::Projective(forward),
        ]
        .into_iter()
        .enumerate()
        {
            let made = live::source_bounds(size, transform);
            assert_eq!(
                made,
                want::bounds(size, transform),
                "{size:?} {transform:?}"
            );
            let fallback = match &made {
                Ok((x, y, w, h)) => {
                    landed[i] += 1;
                    let mut near = |v: u32| v.wrapping_add((random.below(12) == 0) as u32);
                    (
                        (near(*w), near(*h)),
                        (near(*x as u32) as i32, near(*y as u32) as i32),
                    )
                }
                Err(why) => {
                    *heard.entry(why.clone()).or_default() += 1;
                    ((1, 1), (0, 0))
                }
            };
            let same = made
                .map(|made| made == (fallback.1 .0, fallback.1 .1, fallback.0 .0, fallback.0 .1));
            let same = same.and_then(|same| match same {
                true => Ok(()),
                false => Err("invalid embedded source transform or fallback extent".into()),
            });
            assert_eq!(
                live::validate_binding(transform, size, fallback.0, fallback.1),
                same
            );
        }
    }
    assert!(
        boxes > 100_000 && landed.iter().all(|&n| n > 50_000),
        "{boxes} {landed:?}"
    );
    assert!(
        heard.len() == 2 && heard.values().all(|&n| n > 10_000),
        "{heard:?}"
    );
}

#[test]
fn a_sources_names_are_held_to_the_same_rules() {
    let mut random = Random(4615);
    let (mut ids, mut links) = (0, 0);
    let same_id = |id: &str| {
        let made = live::validate_id(id);
        assert_eq!(made, oracle::validate_id(id), "{id}");
        made.is_ok()
    };
    for c in 0..=0x2FF {
        let c = char::from_u32(c).unwrap();
        same_id(&format!("a{c}"));
    }
    for length in 0..=130 {
        assert_eq!(same_id(&"z".repeat(length)), (1..=128).contains(&length));
    }
    for _ in 0..200_000 {
        let length = random.below(12);
        let text: String = (0..length)
            .map(|_| match random.below(30) {
                0 => 'é',
                1 => ['/', '\0', ' ', '@', '[', '`', '{', ':'][random.below(8)],
                _ => char::from(b"aZ0-_9zAx"[random.below(9)]),
            })
            .collect();
        ids += usize::from(same_id(&text));
        let long = match random.below(200) {
            0 => 16 * 1024 - 1 - text.len() + random.below(3),
            _ => 0,
        };
        let path = format!(
            "{}{text}{}",
            if random.below(8) > 0 { "/" } else { "" },
            "p".repeat(long)
        );
        let mut digits: String = (0..64)
            .map(|_| char::from(b"0123456789abcdef"[random.below(16)]))
            .collect();
        match random.below(6) {
            0 => digits.truncate(random.below(65)),
            1 => digits.replace_range(5..6, ["g", "A", "é", "/", ":", "`"][random.below(6)]),
            2 => digits.push('0'),
            _ => {}
        }
        let made = SourceLink::validate_parts(&path, &digits);
        assert_eq!(
            made,
            oracle::validate_parts(&path, &digits),
            "{path} {digits}"
        );
        links += usize::from(made.is_ok());
    }
    assert!(ids > 50_000 && links > 50_000, "{ids} {links}");
}
