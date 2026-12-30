//! `blood/blend.blood` against the Rust it replaced (`common/blend_oracle.rs`), bit for bit: every
//! blend function over every pair of 8-bit codes and every pair of edge values, and every kernel
//! over seeded pixels that mix codes, real values and edges. Any NaN equals any other
//! (`random_bits::bit`).

use std::panic::catch_unwind;

use doctored_core::blood::probe::blend as live;
use doctored_core::blood::probe::blend::{BlendKind, BlendMode, NonSeparable, Separable};
use doctored_core::job_control::DrJobControl;

use crate::blend_oracle as oracle;
use crate::random_bits::{bit, bits, Random, EDGES};

fn modes() -> impl Iterator<Item = BlendMode> {
    (0..=27).map(|code| BlendMode::from_c(code).unwrap())
}

/// Every kind, live and oracle, with a name for a failure.
fn kinds() -> Vec<(String, BlendKind, oracle::BlendKind)> {
    let mut kinds = vec![("Behind".into(), live::BEHIND, oracle::BEHIND)];
    for mode in modes() {
        kinds.push((
            format!("{mode:?}"),
            live::blend_kind(mode),
            oracle::blend_kind(mode),
        ));
        kinds.push((
            format!("{mode:?} on codes"),
            live::blend_kind_byte(mode, true),
            oracle::blend_kind_byte(mode, true),
        ));
        kinds.push((
            format!("{mode:?} linear"),
            live::blend_kind_byte(mode, false),
            oracle::blend_kind_byte(mode, false),
        ));
    }
    kinds
}

#[test]
fn every_separable_function_matches_on_every_code_and_edge() {
    let codes = (0..=255u8).map(|c| f32::from(c) / 255.0);
    let sixteen = [0u16, 1, 2, 32767, 32768, 32769, 65534, 65535].map(|c| f32::from(c) / 65535.0);
    let values: Vec<f32> = codes.chain(sixteen).chain(EDGES).collect();
    for (name, kind, reference) in kinds() {
        let (BlendKind::Separable(f), oracle::BlendKind::Separable(g)) = (kind, reference) else {
            continue;
        };
        for &cb in &values {
            for &cs in &values {
                let (got, want) = (f.at(cb, cs), g(cb, cs));
                assert_eq!(
                    bit(got),
                    bit(want),
                    "{name}({cb:?}, {cs:?}): {got:?}, not {want:?}"
                );
            }
        }
    }
}

#[test]
fn the_table_gives_each_mode_its_class() {
    for (name, kind, reference) in kinds() {
        let same = matches!(
            (kind, reference),
            (BlendKind::Separable(_), oracle::BlendKind::Separable(_))
                | (
                    BlendKind::NonSeparable(_),
                    oracle::BlendKind::NonSeparable(_)
                )
                | (BlendKind::Dissolve, oracle::BlendKind::Dissolve)
        );
        assert!(same, "{name}");
    }
}

#[test]
fn every_whole_pixel_function_matches() {
    let mut random = Random(1);
    let triples: Vec<([f32; 3], [f32; 3])> = (0..60_000)
        .map(|_| (random.components(), random.components()))
        .collect();
    for (name, kind, reference) in kinds() {
        let (BlendKind::NonSeparable(f), oracle::BlendKind::NonSeparable(g)) = (kind, reference)
        else {
            continue;
        };
        for &(cb, cs) in &triples {
            let (got, want) = (f.at(cb, cs), g(cb, cs));
            assert_eq!(
                bits(got),
                bits(want),
                "{name}({cb:?}, {cs:?}): {got:?}, not {want:?}"
            );
        }
    }
}

#[test]
fn the_luminosity_and_saturation_helpers_match() {
    let mut random = Random(2);
    for _ in 0..200_000 {
        let c = random.components();
        let (l, ceiling) = (random.component(), 0.9 + random.unit() * 0.1);
        assert_eq!(bit(live::lum(c)), bit(oracle::lum(c)), "{c:?}");
        assert_eq!(bit(live::sat(c)), bit(oracle::sat(c)), "{c:?}");
        let (got, want) = (live::set_sat(c, l), oracle::set_sat(c, l));
        assert_eq!(bits(got), bits(want), "set_sat({c:?}, {l:?})");
        let (got, clipped) = live::set_lum_within(c, l, ceiling);
        let (want, reference) = oracle::set_lum_within(c, l, ceiling);
        assert_eq!(bits(got), bits(want), "set_lum({c:?}, {l:?}, {ceiling:?})");
        assert_eq!((clipped.low, clipped.high), (reference.low, reference.high));
        let codes: [u16; 4] = std::array::from_fn(|_| random.next() as u16);
        assert_eq!(
            live::luma_code(codes),
            oracle::luma_code(codes),
            "{codes:?}"
        );
        // Past the 15-bit codes the sum leaves u32, where Rust's release build wraps.
        let wide: [u32; 3] = std::array::from_fn(|_| random.next() as u32 >> random.below(32));
        assert_eq!(live::lum_fixed(wide), oracle::lum_fixed(wide), "{wide:?}");
    }
}

#[test]
fn the_dissolve_dither_matches() {
    let mut random = Random(3);
    let near = (-64..192i64).flat_map(|y| (-64..192i64).map(move |x| (x, y)));
    let far = (0..100_000).map(|_| (random.next() as i64, random.next() as i64));
    for (x, y) in near.chain(far) {
        let (got, want) = (
            live::dissolve_threshold(x, y),
            oracle::dissolve_threshold(x, y),
        );
        assert_eq!(bit(got), bit(want), "({x}, {y})");
    }
}

#[test]
fn the_compositing_steps_match_for_every_kind() {
    let mut random = Random(4);
    for (name, kind, reference) in kinds() {
        for _ in 0..4_000 {
            let (px, cs) = (random.components::<4>(), random.components::<3>());
            let sa = random.component();
            let at = (random.next() as i64 >> 40, random.next() as i64 >> 40);
            let (mut got, mut want) = ([[0.5; 4], px], [[0.5; 4], px]);
            live::composite_source_into(&mut got, 1, cs, sa, kind, at);
            oracle::composite_source_into(&mut want, 1, cs, sa, reference, at);
            assert_eq!(got.map(bits), want.map(bits), "{name} {px:?} {cs:?} {sa:?}");
            let (mut got, mut want) = (px, px);
            live::composite_source_frozen(&mut got, cs, sa, kind, at);
            oracle::composite_source_frozen(&mut want, cs, sa, reference, at);
            assert_eq!(bits(got), bits(want), "{name} frozen {px:?} {cs:?} {sa:?}");
        }
    }
}

#[test]
fn the_plane_steps_match_on_any_channel_count() {
    let mut random = Random(5);
    for round in 0..200_000 {
        let n = 1 + round % 5;
        let plane =
            |random: &mut Random| -> Vec<f32> { (0..n).map(|_| random.component()).collect() };
        let (cs, blended) = (plane(&mut random), plane(&mut random));
        let mut dst = plane(&mut random);
        dst.push(random.component());
        let (a, b) = (random.component(), random.component());
        let run = |edit: &dyn Fn(&mut [f32])| -> Vec<u32> {
            let mut out = dst.clone();
            edit(&mut out);
            out.into_iter().map(bit).collect()
        };
        assert_eq!(
            run(&|d| live::composite_blended(d, &cs, &blended, a)),
            run(&|d| oracle::composite_blended(d, &cs, &blended, a)),
            "{dst:?} {cs:?} {blended:?} {a:?}"
        );
        assert_eq!(
            run(&|d| live::composite_blended_split(d, &cs, &blended, a, b)),
            run(&|d| oracle::composite_blended_split(d, &cs, &blended, a, b)),
            "{dst:?} {cs:?} {blended:?} {a:?} {b:?}"
        );
        let mut evaluated = cs.clone();
        evaluated.push(b);
        assert_eq!(
            run(&|d| live::gate_planes(d, &evaluated, a)),
            run(&|d| oracle::gate_planes(d, &evaluated, a)),
            "{dst:?} {evaluated:?} {a:?}"
        );
    }
}

#[test]
fn the_one_pixel_mixes_match() {
    let mut random = Random(6);
    for _ in 0..200_000 {
        let (px, effective) = (random.components::<4>(), random.components::<3>());
        let evaluated = random.components::<4>();
        let k = random.component();
        let (mut got, mut want) = (px, px);
        live::mix_adjusted_rgb(&mut got, effective, k);
        oracle::mix_adjusted_rgb(&mut want, effective, k);
        assert_eq!(bits(got), bits(want), "{px:?} {effective:?} {k:?}");
        let (mut got, mut want) = (px, px);
        live::gate_source_into(&mut got, evaluated, k);
        oracle::gate_source_into(&mut want, evaluated, k);
        assert_eq!(bits(got), bits(want), "{px:?} {evaluated:?} {k:?}");
        let (got, want) = (live::erase_alpha(px[0], k), oracle::erase_alpha(px[0], k));
        assert_eq!(bit(got), bit(want), "{px:?} {k:?}");
    }
}

#[test]
fn the_byte_writes_match() {
    let mut random = Random(7);
    for round in 0..400_000 {
        let dp: [u8; 4] = std::array::from_fn(|_| random.next() as u8);
        let mut sp: [u8; 4] = std::array::from_fn(|_| random.next() as u8);
        match round % 4 {
            0 => sp[3] = 0,
            1 => sp = [0; 4],
            2 => sp[3] = 255,
            _ => {}
        }
        let a = if round % 3 == 0 { 1.0 } else { random.unit() };
        for (erase, mode) in [
            (false, oracle::CompositeMode::Over),
            (true, oracle::CompositeMode::Erase),
        ] {
            let (mut got, mut want) = (dp, dp);
            live::paint(&mut got, sp, erase, a);
            oracle::paint_pixel(&mut want, sp, mode, a);
            assert_eq!(got, want, "{dp:?} {sp:?} erase {erase} {a:?}");
        }
        let (scp, sa) = (random.components(), random.component());
        let (mut got, mut want) = (dp, dp);
        live::source_over_rgba8(&mut got, scp, sa);
        oracle::source_over_rgba8(&mut want, scp, sa);
        assert_eq!(got, want, "{dp:?} {scp:?} {sa:?}");
    }
}

/// A 37 x 19 accumulator and buffer, one in four buffer pixels clear.
fn buffers(random: &mut Random) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
    let acc = (0..37 * 19).map(|_| random.components()).collect();
    let buf = (0..37 * 19).map(|_| {
        let mut px: [f32; 4] = random.components();
        if random.below(4) == 0 {
            px[3] = 0.0;
        }
        px
    });
    (acc, buf.collect())
}

#[test]
fn a_buffer_composites_the_same_and_polls_the_same() {
    let mut random = Random(8);
    for (name, kind, reference) in kinds() {
        let (acc, buf) = buffers(&mut random);
        let (mut got, mut want) = (acc.clone(), acc);
        let (origin, opacity) = ((-5, 900), random.unit());
        let control = DrJobControl::default();
        let mut polls = 0;
        live::buffer_into(&mut got, &buf, (37, 19), origin, kind, opacity, &control).unwrap();
        oracle::composite_buffer_into(&mut want, &buf, 37, 19, origin, reference, opacity, || {
            polls += 1;
            Ok(())
        })
        .unwrap();
        assert!(
            got.iter()
                .copied()
                .map(bits)
                .eq(want.iter().copied().map(bits)),
            "{name}"
        );
        assert_eq!(control.checkpoints(), polls, "{name}");
    }
}

#[test]
fn a_cancelled_buffer_answers_the_cancel() {
    let (mut acc, buf) = buffers(&mut Random(9));
    let before = acc.clone();
    let control = DrJobControl::default();
    control.cancel();
    let kind = live::blend_kind(BlendMode::Normal);
    let answer = live::buffer_into(&mut acc, &buf, (37, 19), (0, 0), kind, 1.0, &control);
    assert_eq!(answer, Err("operation cancelled".into()));
    assert_eq!(control.checkpoints(), 1);
    assert!(acc
        .iter()
        .copied()
        .map(bits)
        .eq(before.iter().copied().map(bits)));
}

/// The float and Lab variants are Rust still: a Blood kernel calls them back for each pixel.
#[test]
fn a_function_still_in_rust_blends_the_same_through_a_blood_kernel() {
    fn average(cb: f32, cs: f32) -> f32 {
        (cb + cs) * 0.5
    }
    fn swap(cb: [f32; 3], cs: [f32; 3]) -> [f32; 3] {
        [cs[2], cb[0], cs[1]]
    }
    let mut random = Random(10);
    let pairs = [
        (
            BlendKind::Separable(Separable::Rust(average)),
            oracle::BlendKind::Separable(average),
        ),
        (
            BlendKind::NonSeparable(NonSeparable::Rust(swap)),
            oracle::BlendKind::NonSeparable(swap),
        ),
    ];
    for (kind, reference) in pairs {
        for _ in 0..20_000 {
            let (px, cs) = (random.components::<4>(), random.components::<3>());
            let sa = random.component();
            let (mut got, mut want) = ([px], [px]);
            live::composite_source_into(&mut got, 0, cs, sa, kind, (0, 0));
            oracle::composite_source_into(&mut want, 0, cs, sa, reference, (0, 0));
            assert_eq!(got.map(bits), want.map(bits), "{px:?} {cs:?} {sa:?}");
        }
    }
}

#[test]
fn a_panic_in_a_function_still_in_rust_comes_back_as_one() {
    fn refuse(_: f32, _: f32) -> f32 {
        panic!("no");
    }
    let kind = BlendKind::Separable(Separable::Rust(refuse));
    let blend = |kind| {
        let mut acc = [[0.5; 4]];
        live::composite_source_into(&mut acc, 0, [0.5; 3], 0.5, kind, (0, 0));
        acc
    };
    assert!(catch_unwind(|| blend(kind)).is_err());
    let next = blend(live::blend_kind(BlendMode::Normal));
    assert_eq!(next, [[0.5, 0.5, 0.5, 0.75]]);
}
