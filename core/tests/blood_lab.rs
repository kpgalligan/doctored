//! The Lab document's kernels in `blood/` against the Rust they replaced (`common/<module>_oracle.rs`), bit for bit: the
//! selection rules, the stack tools' light and gain, the adjustments' forms and the file samples, with the ICC
//! side's Lab pair in binary64.

use doctored_core::blood::probe::select::{self as live, LabGrid};
use doctored_core::icc_lut;

use crate::icc_lut_oracle;
use crate::kernel_parity::{same_run, size};
use crate::lab_encode_oracle::{self as encode_oracle, LabFileEncoding};
use crate::lab_select_oracle as select_oracle;
use crate::lab_stack_oracle as stack_oracle;
use crate::lab_tone_oracle::{self as tone_oracle, LabForm};
use crate::random_bits::{bits, bits64, Random, EDGES};

const GRIDS: [(LabGrid, select_oracle::LabGrid); 2] = [
    (LabGrid::Eight, select_oracle::LabGrid::Eight),
    (LabGrid::Sixteen, select_oracle::LabGrid::Sixteen),
];

fn codes(random: &mut Random) -> [u16; 4] {
    std::array::from_fn(|_| match random.below(6) {
        0 => [0, 1, 32896, 32768, 65535, 65534][random.below(6)],
        1 | 2 => random.below(256) as u16 * 257,
        _ => random.next() as u16,
    })
}

#[test]
fn the_icc_lab_pair_matches() {
    let mut random = Random(1100);
    let value = |random: &mut Random, reach: f64| match random.below(12) {
        0 => f64::from(EDGES[random.below(EDGES.len())]),
        1 => f64::from_bits(random.next()),
        2 => 216.0 / 24389.0 * (1.0 + (f64::from(random.unit()) - 0.5) * 1e-12),
        _ => ((random.next() >> 11) as f64 / (1u64 << 53) as f64 * 1.2 - 0.1) * reach,
    };
    for _ in 0..3_000_000 {
        let xyz: [f64; 3] = std::array::from_fn(|_| value(&mut random, 1.0));
        let want = icc_lut_oracle::xyz_to_lab(xyz);
        assert_eq!(bits64(icc_lut::xyz_to_lab(xyz)), bits64(want), "{xyz:?}");
        let lab = [
            value(&mut random, 100.0),
            value(&mut random, 128.0),
            value(&mut random, -128.0),
        ];
        let want = icc_lut_oracle::lab_to_xyz(lab);
        assert_eq!(bits64(icc_lut::lab_to_xyz(lab)), bits64(want), "{lab:?}");
    }
}

#[test]
fn a_codes_units_and_back_match() {
    let mut random = Random(1101);
    for v in 0..=65535u16 {
        let p = [v, v, v.wrapping_mul(31), 0];
        let want = select_oracle::units(p);
        assert_eq!(bits(live::units(p)), bits(want), "{p:?}");
        assert_eq!(live::lab_codes(want), select_oracle::codes(want), "{p:?}");
    }
    let value = |random: &mut Random| match random.below(5) {
        0 => EDGES[random.below(EDGES.len())],
        1 => f32::from_bits(random.next() as u32),
        // About the middle between two codes.
        2 => (random.below(65535) as f32 + 0.5) / 65535.0 * 100.0,
        3 => (random.below(65535) as f32 + 0.5) / 65535.0 * 255.0 - 128.0,
        _ => random.unit() * 320.0 - 160.0,
    };
    for _ in 0..2_000_000 {
        let a: [f32; 3] = std::array::from_fn(|_| value(&mut random));
        let b: [f32; 3] = std::array::from_fn(|_| value(&mut random));
        assert_eq!(live::lab_codes(a), select_oracle::codes(a), "{a:?}");
        let want = select_oracle::distance(select_oracle::RANGE_RULE, a, b);
        assert_eq!(
            live::distance(a, b).to_bits(),
            want.to_bits(),
            "{a:?} {b:?}"
        );
    }
}

#[test]
fn a_lab_wands_keys_match() {
    let mut random = Random(1102);
    let mut p: Vec<[u16; 4]> = (0..=65535u16)
        .flat_map(|v| {
            let [a, b, c] = std::array::from_fn(|_| random.next() as u16);
            [[v, a, b, c], [a, v, b, c], [a, b, v, c], [a, b, c, v]]
        })
        .collect();
    p.extend((0..200_000).map(|_| codes(&mut random)));
    for (grid, oracle) in GRIDS {
        for (p, got) in p.iter().zip(live::wand_keys(&p, grid)) {
            assert_eq!(got, select_oracle::wand_key(*p, oracle), "{p:?} {grid:?}");
        }
    }
}

/// Codes in blocks of a few near colors, with noise and clear pixels among them.
fn scene(random: &mut Random, size: (u32, u32)) -> Vec<[u16; 4]> {
    let (w, n) = (size.0 as usize, size.0 as usize * size.1 as usize);
    let base: [i64; 3] = std::array::from_fn(|_| random.below(65536) as i64);
    let colors: Vec<[i64; 3]> = (0..4)
        .map(|_| base.map(|v| v + random.below(16_000) as i64 - 8000))
        .collect();
    let (block, noise) = (1 + random.below(9), 1 + random.below(3000));
    let blocks: Vec<usize> = (0..n).map(|_| random.below(4)).collect();
    (0..n)
        .map(|i| {
            let color = colors[blocks[i / w / block * w + i % w / block]];
            let [l, a, b] = color.map(|v| (v + random.below(noise) as i64).clamp(0, 65535) as u16);
            [l, a, b, [65535, 65535, 65535, 0, 30_000][random.below(5)]]
        })
        .collect()
}

fn canvas(random: &mut Random, case: usize) -> (u32, u32) {
    match case % 40 {
        0 => (310, 270),
        n if n < 6 => size(random, 110),
        _ => size(random, 24),
    }
}

fn tolerance(random: &mut Random) -> u16 {
    match random.below(5) {
        0 => 0,
        1 => random.next() as u16,
        _ => 257 * random.below(48) as u16,
    }
}

#[test]
fn a_lab_wands_region_matches() {
    let mut random = Random(1103);
    for case in 0..900 {
        let at = canvas(&mut random, case);
        let pixels = scene(&mut random, at);
        let seed = (
            random.below(at.0 as usize + usize::from(case % 30 == 0)) as u32,
            random.below(at.1 as usize) as u32,
        );
        let t = tolerance(&mut random);
        let sizes = [1, 1, 3, 5, 11, 31, 51, 101, 2];
        let (contiguous, sample) = (random.below(3) > 0, sizes[random.below(sizes.len())]);
        let (grid, oracle) = GRIDS[random.below(2)];
        same_run(
            &mut random,
            &format!("case {case}, {at:?} from {seed:?}, {t}, {contiguous}, {sample}, {grid:?}"),
            |control| live::lab_wand(&pixels, at, seed, t, contiguous, sample, grid, control),
            |job| {
                let read = |i: usize| pixels[i];
                select_oracle::grow(at, read, seed, t, contiguous, sample, oracle, job)
            },
        );
    }
}

#[test]
fn lab_grow_and_similar_match() {
    let mut random = Random(1104);
    let mut refused = 0;
    for case in 0..900 {
        let at = canvas(&mut random, case);
        let pixels = scene(&mut random, at);
        let n = pixels.len();
        let mut coverage = vec![0u16; n];
        let share = [0, 1, 6, 60][random.below(4)];
        for v in &mut coverage {
            if random.below(100) < share {
                *v = [65535, 32768, 32767, 40_000][random.below(4)];
            }
        }
        if random.below(40) == 0 {
            coverage.pop();
        }
        let (t, contiguous) = (tolerance(&mut random), random.below(2) == 0);
        let (grid, oracle) = GRIDS[random.below(2)];
        let answer = same_run(
            &mut random,
            &format!("case {case}, {at:?}, {t}, {contiguous}, {grid:?}"),
            |control| live::lab_similar(&pixels, at, &coverage, t, contiguous, grid, control),
            |job| {
                let read = |i: usize| pixels[i];
                select_oracle::similar(at, read, &coverage, t, contiguous, oracle, job)
            },
        );
        refused += usize::from(answer.is_none());
    }
    assert!((60..700).contains(&refused), "{refused}");
}

#[test]
fn a_lab_layers_light_and_gain_match() {
    let mut random = Random(1105);
    for case in 0..1_500_000 {
        let p = if case < 65536 {
            [case as u16, random.next() as u16, random.next() as u16, 9]
        } else {
            codes(&mut random)
        };
        let want = stack_oracle::linear_y(p);
        assert_eq!(bits64(live::linear_y(p)), bits64(want), "{p:?}");
        let stops = match random.below(8) {
            0 => EDGES[random.below(EDGES.len())],
            1 => f32::from_bits(random.next() as u32),
            _ => (random.unit() - 0.5) * 6.0,
        };
        let want = stack_oracle::vignette_codes(p, stops);
        assert_eq!(live::vignette_codes(p, stops), want, "{p:?} at {stops}");
        // The same colour before it is codes, which hide its last bits.
        let gain = f64::from(stops).exp2();
        let lab = select_oracle::units(p).map(f64::from);
        let xyz = icc_lut_oracle::lab_to_xyz(lab).map(|v| v * gain);
        let want = icc_lut_oracle::xyz_to_lab(xyz).map(|v| v as f32);
        assert_eq!(
            bits(live::vignetted(p, stops)),
            bits(want),
            "{p:?} at {stops}"
        );
    }
    let gains: Vec<[f32; 3]> = (0..500).map(|_| random.components()).collect();
    let (mut got, mut want) = (gains.clone(), gains);
    live::lightness_gains(&mut got);
    stack_oracle::lightness_gains(&mut want);
    let plain = |gains: Vec<[f32; 3]>| gains.into_iter().map(bits).collect::<Vec<_>>();
    assert_eq!(plain(got), plain(want));
}

const FORMS: [LabForm; 7] = [
    LabForm::Lightness,
    LabForm::Channels,
    LabForm::Threshold,
    LabForm::Split,
    LabForm::Chroma,
    LabForm::Desaturate,
    LabForm::Color,
];

#[test]
fn an_adjustments_forms_match() {
    let mut random = Random(1106);
    let mut kept = 0;
    for _ in 0..600_000 {
        let lab: [f32; 3] = random.components();
        let [a, b, c, d] = random.components();
        // Kernels that tell their channels and their inputs apart, and one that changes nothing.
        let first = move |v: [f32; 3]| [v[0] * a + b, v[1] * c - v[0], v[2] + d * v[1]];
        let second = move |v: [f32; 3]| [v[2] - a, v[0] + v[1] * b, v[1] * v[2]];
        let same = |v: [f32; 3]| v;
        for (place, form) in FORMS.into_iter().enumerate() {
            let want = tone_oracle::apply(form, lab, &first);
            let got = live::tone_apply(place, lab, &first);
            assert_eq!(bits(got), bits(want), "{form:?} {lab:?} {a} {b} {c} {d}");
        }
        let want = tone_oracle::split(lab, &first, &second);
        let got = live::tone_split(lab, &first, &second);
        assert_eq!(bits(got), bits(want), "{lab:?} {a} {b} {c} {d}");
        let want = tone_oracle::chroma(lab, &first, c);
        let got = live::tone_chroma(lab, &first, c);
        assert_eq!(bits(got), bits(want), "{lab:?} {a} {b} {c} {d}");
        for kernel in [&first as &dyn Fn([f32; 3]) -> [f32; 3], &same] {
            let want = tone_oracle::color(lab, &second, kernel, &first);
            let got = live::tone_color(lab, &second, kernel, &first);
            assert_eq!(bits(got), bits(want), "{lab:?} {a} {b} {c} {d}");
            kept += usize::from(bits(want) == bits(lab));
        }
    }
    assert!(kept > 100_000, "{kept}");
}

const ENCODINGS: [LabFileEncoding; 3] = [
    LabFileEncoding::Psd,
    LabFileEncoding::CieLab,
    LabFileEncoding::IccLab,
];

#[test]
fn every_file_sample_matches() {
    let mut random = Random(1107);
    for v in 0..=65535u16 {
        for channel in 0..4 {
            for bits in [8, 16] {
                let want = encode_oracle::psd_sample(bits, channel, v);
                assert_eq!(
                    live::psd_sample(bits, channel, v),
                    want,
                    "{v} {channel} {bits}"
                );
                for (place, encoding) in ENCODINGS.into_iter().enumerate() {
                    let want = encode_oracle::storage_code(encoding, bits, channel, v);
                    let got = live::storage_code(place, bits, channel, v);
                    assert_eq!(got, want, "{encoding:?} {bits} {channel} {v}");
                }
            }
            for alpha in [0, 1, 32767, 65534, 65535, random.next() as u16] {
                let want = encode_oracle::matte_white(channel, v, alpha);
                let got = live::matte_white(channel, v, alpha);
                assert_eq!(got, want, "{channel} {v} {alpha}");
            }
        }
    }
}

#[test]
fn a_tiffs_samples_match() {
    let mut random = Random(1108);
    let all: Vec<[u16; 4]> = (0..=65535u16)
        .map(|v| [v, v, v.wrapping_mul(257), v ^ 0x5555])
        .collect();
    let some: Vec<[u16; 4]> = (0..777).map(|_| codes(&mut random)).collect();
    for pixels in [&all[..], &some, &some[..1], &[]] {
        for alpha in [false, true] {
            let (mut got, mut want) = (vec![7u8; 5], vec![7u8; 5]);
            live::tiff_samples8(pixels, alpha, &mut got);
            encode_oracle::tiff_samples8(pixels, alpha, &mut want);
            assert_eq!(got, want, "{alpha}");
            let (mut got, mut want) = (vec![7u16; 5], vec![7u16; 5]);
            live::tiff_samples16(pixels, alpha, &mut got);
            encode_oracle::tiff_samples16(pixels, alpha, &mut want);
            assert_eq!(got, want, "{alpha}");
        }
    }
}
