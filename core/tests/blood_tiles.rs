//! The pattern tiles in `blood/` against the Rust they replaced (`common/pattern_*_oracle.rs`), bit for bit: the presets,
//! Define Pattern's raster and samples, and the native samples' codec, texels, turns and inks.

use doctored_core::blood::probe_colour as live;
use doctored_core::{samples_from_linear, TileSamples as Live};

use crate::pattern_samples_oracle::{SampleKind, TileSamples};
use crate::random_bits::{bit, bits, Random, EDGES};
use crate::{pattern_define_oracle as define, pattern_presets_oracle as presets};

/// A tile's samples as their kind and bits, a NaN's own among them.
fn of_live(samples: &Live) -> (usize, Vec<u32>) {
    match samples {
        Live::Rgb16(v) => (0, v.iter().map(|&c| c.into()).collect()),
        Live::Rgb32(v) => (1, v.iter().map(|c| c.to_bits()).collect()),
        Live::Cmyk16(v) => (2, v.iter().map(|&c| c.into()).collect()),
    }
}

fn of_oracle(samples: &TileSamples) -> (usize, Vec<u32>) {
    match samples {
        TileSamples::Rgb16(v) => (0, v.iter().map(|&c| c.into()).collect()),
        TileSamples::Rgb32(v) => (1, v.iter().map(|c| c.to_bits()).collect()),
        TileSamples::Cmyk16(v) => (2, v.iter().map(|&c| c.into()).collect()),
    }
}

/// Codes, neutral, coloured or an 8-bit document's; of a kind whose texels need not be whole.
fn codes(random: &mut Random, count: usize) -> Vec<u16> {
    let kind = random.below(4);
    let one = random.next() as u16;
    (0..count)
        .map(|i| match kind {
            0 => random.next() as u16,
            1 => random.below(256) as u16 * 257,
            2 => one,
            _ if i + 9 == count => !one,
            _ => one,
        })
        .collect()
}

fn floats(random: &mut Random, count: usize) -> Vec<f32> {
    let wild = random.below(3) == 0;
    let codes = random.below(3) == 0;
    let grey = random.below(3) == 0;
    let mut out: Vec<f32> = (0..count)
        .map(|i| match random.below(60) {
            0 if wild => EDGES[random.below(EDGES.len())],
            1 if wild => f32::from_bits(random.next() as u32),
            _ if codes || i % 4 == 3 => random.below(256) as f32 / 255.0,
            _ => random.unit() * [1.0, 900.0, -4.0][random.below(3)],
        })
        .collect();
    if grey {
        for t in out.chunks_mut(4) {
            let v = t[0];
            t.iter_mut().take(3).for_each(|c| *c = v);
        }
    }
    out
}

/// The same samples on both sides.
fn samples(random: &mut Random) -> (Live, TileSamples) {
    let (texels, rest) = (random.below(200), [0, 0, 0, 1, 3][random.below(5)]);
    match random.below(3) {
        0 => {
            let v = codes(random, texels * 4 + rest);
            (Live::Rgb16(v.clone()), TileSamples::Rgb16(v))
        }
        1 => {
            let v = floats(random, texels * 4 + rest);
            (Live::Rgb32(v.clone()), TileSamples::Rgb32(v))
        }
        _ => {
            let v = codes(random, texels * 5 + rest);
            (Live::Cmyk16(v.clone()), TileSamples::Cmyk16(v))
        }
    }
}

#[test]
fn the_presets_are_the_frozen_tiles() {
    for (id, _) in presets::PRESETS {
        let tile = presets::preset_tile(id).unwrap();
        assert_eq!(
            live::preset(id),
            Some((tile.width, tile.height, tile.rgba)),
            "{id}"
        );
    }
    assert_eq!(live::preset("waves"), None);
}

#[test]
fn define_pattern_keeps_what_it_did() {
    let mut random = Random(3550);
    let mut kept = [0; 2];
    for round in 0..4000 {
        let count = random.below(300) * 4;
        let floats = floats(&mut random, count);
        let linear = floats.as_chunks::<4>().0;
        assert_eq!(
            live::tile_from_linear(linear),
            define::tile_from_linear(linear),
            "{round}"
        );
        let made = define::samples_from_linear(linear);
        kept[usize::from(made.is_some())] += 1;
        let got = samples_from_linear(linear);
        assert_eq!(
            got.as_ref().map(of_live),
            made.as_ref().map(of_oracle),
            "{round}"
        );
        let codes = codes(&mut random, count);
        let made = define::samples_from_rgba16(codes.as_chunks::<4>().0);
        let got = live::samples_from_rgba16(codes.as_chunks::<4>().0);
        assert_eq!(
            got.as_ref().map(of_live),
            made.as_ref().map(of_oracle),
            "{round}"
        );
        let ink = codes.as_chunks::<5>().0;
        let (got, made) = (live::samples_from_cmyk(ink), define::samples_from_cmyk(ink));
        assert_eq!(of_live(&got), of_oracle(&made), "{round}");
    }
    assert!(kept.iter().all(|&n| n > 300), "{kept:?}");
    // One component decides: every code, and the value beside it.
    for code in 0..=255u8 {
        let v = f32::from(code) / 255.0;
        for v in [v, f32::from_bits(v.to_bits() + 1), v + 0.001, -v] {
            for at in 0..4 {
                let mut linear = [[0.0, 1.0, 0.0, 1.0]; 3];
                linear[1][at] = v;
                let made = define::samples_from_linear(&linear);
                let got = samples_from_linear(&linear);
                assert_eq!(
                    got.as_ref().map(of_live),
                    made.as_ref().map(of_oracle),
                    "{v:?}"
                );
                assert_eq!(
                    live::tile_from_linear(&linear),
                    define::tile_from_linear(&linear)
                );
            }
        }
    }
    for v in 0..=65535u16 {
        let pixels = [[0, 257, 65535, 0], [0, 0, 0, v]];
        let made = define::samples_from_rgba16(&pixels).is_some();
        assert_eq!(live::samples_from_rgba16(&pixels).is_some(), made, "{v}");
    }
}

#[test]
fn a_tiles_samples_read_as_they_did() {
    let mut random = Random(3551);
    let mut coloured = 0;
    for round in 0..6000 {
        let (got, want) = samples(&mut random);
        let case = format!("{round}: {:?} of {}", want.kind(), want.len());
        assert_eq!(got.to_le_bytes(), want.to_le_bytes(), "{case}");
        assert_eq!(got.coloured(), want.coloured(), "{case}");
        coloured += usize::from(want.coloured());
        let level = |t: Option<(Vec<[f32; 4]>, bool)>| {
            t.map(|(texels, extended)| (texels.into_iter().map(bits).collect::<Vec<_>>(), extended))
        };
        assert_eq!(level(got.rgb_texels()), level(want.rgb_texels()), "{case}");
        let ink = |t: Option<([f32; 4], f32)>| t.map(|(ink, a)| (bits(ink), bit(a)));
        for i in (0..want.len() / 4 + 2).step_by(1 + round % 7) {
            assert_eq!(ink(got.ink(i)), ink(want.ink(i)), "{case}, texel {i}");
        }
        let texels = want.len() / want.kind().channels();
        let past = random.below(10) == 0;
        let order: Vec<usize> = (0..random.below(300))
            .map(|_| random.below(texels.max(1) + usize::from(past)))
            .collect();
        let turned = want.permuted(&order);
        assert_eq!(
            got.permuted(&order).as_ref().map(of_live),
            turned.as_ref().map(of_oracle),
            "{case}, turned"
        );
        // A conversion that refuses at some texel, or never does.
        let refused = [usize::MAX, random.below(250)][random.below(2)];
        let inks: Vec<[f32; 4]> = (0..220).map(|_| random.components()).collect();
        let run = |asked: &mut Vec<[u16; 4]>, given: [u16; 4]| {
            asked.push(given);
            if asked.len() > refused {
                return Err(format!("texel {} refused", asked.len()));
            }
            Ok(inks[asked.len() % inks.len()])
        };
        let (mut asked, mut wanted) = (Vec::new(), Vec::new());
        let mapped = got.map_inks(&mut |ink| run(&mut asked, ink));
        let made = want.map_inks(&mut |ink| run(&mut wanted, ink));
        assert_eq!(
            mapped.as_ref().map(of_live),
            made.as_ref().map(of_oracle),
            "{case}, mapped"
        );
        assert_eq!(asked, wanted, "{case}, what was asked");
    }
    assert!(coloured > 1000, "{coloured}");
}

#[test]
fn a_tiles_bytes_read_back_as_they_did() {
    let mut random = Random(3552);
    const KINDS: [SampleKind; 3] = [SampleKind::Rgb16, SampleKind::Rgb32, SampleKind::Cmyk16];
    let mut answers = [0; 3];
    let mut check = |kind: usize, bytes: &[u8], texels: usize| {
        let want = TileSamples::from_le_bytes(KINDS[kind], bytes, texels);
        let got = live::samples_from_bytes(kind, bytes, texels);
        assert_eq!(
            got.as_ref().map(of_live),
            want.as_ref().map(of_oracle),
            "{:?}, {texels} texels of {} bytes",
            KINDS[kind],
            bytes.len()
        );
        answers[match want {
            Ok(_) => 0,
            Err("range") => 1,
            Err(_) => 2,
        }] += 1;
    };
    for round in 0..6000 {
        let (_, want) = samples(&mut random);
        let (bytes, kind) = (want.to_le_bytes(), round % 3);
        let each = KINDS[kind].texel_bytes() as usize;
        let whole = bytes.len() / each;
        check(kind, &bytes[..whole * each], whole);
        check(kind, &bytes, whole + round % 2);
        check(kind, &bytes, usize::MAX);
    }
    // Each component at and past its range.
    for v in EDGES
        .into_iter()
        .chain([65504.004, -65504.0, -65504.004, f32::MIN_POSITIVE])
    {
        for at in 0..8 {
            let mut texels = [0.5f32; 8];
            texels[at] = v;
            let bytes: Vec<u8> = texels.iter().flat_map(|v| v.to_le_bytes()).collect();
            check(1, &bytes, 2);
        }
    }
    assert!(answers.iter().all(|&n| n > 500), "{answers:?}");
}
