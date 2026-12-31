//! The layer styles' plane kernels in `blood/` against the Rust they replaced (`common/<module>_oracle.rs`), bit for bit:
//! the plane primitives, the anti-aliased band, the soft matte, Noise and the contours, with checkpoints, reports and
//! cancels.

use doctored_core::blood::probe_styles::{self as live, Table};
use doctored_core::style::{Contour, ContourPreset};

use crate::kernel_parity::{same_run, size, wide_bits};
use crate::random_bits::{bit, bit64, bits, bits64, Random, EDGES};
use crate::style_inputs::{contour, coverage, origin, px, share, unit};
use crate::{
    style_aa_band_oracle as band, style_contour_oracle as contours, style_matte_oracle as matte,
    style_noise_oracle as noise, style_plane_ops_oracle as planes,
};

/// A number a style may hold, or any at all.
fn number(random: &mut Random) -> f32 {
    match random.below(6) {
        0 => EDGES[random.below(EDGES.len())],
        1 => f32::from_bits(random.next() as u32),
        2 | 3 => random.below(1000) as f32 / 4.0,
        _ => random.unit() * 300.0 - 20.0,
    }
}

#[test]
fn a_size_and_its_spread_match() {
    let mut random = Random(3100);
    let check = |size: f32, spread: f32| {
        let case = format!("{size:?}, {spread:?}");
        assert_eq!(
            live::blur_reach(size),
            planes::blur_reach(size),
            "reach of {case}"
        );
        let (dilate, sigma) = planes::spread_split(size, spread);
        let split = live::spread_split(size, spread);
        assert_eq!(bits([split.0, split.1]), bits([dilate, sigma]), "{case}");
        let want = (
            matte::law_applies(size, spread),
            matte::law_split(size, spread),
            matte::law_reach(size, spread),
        );
        assert_eq!(live::law(size, spread), want, "the law of {case}");
    };
    for size in (0..=1000).map(|k| k as f32 / 4.0).chain(EDGES) {
        for spread in (0..=100).map(|k| k as f32 / 100.0).chain(EDGES) {
            check(size, spread);
        }
    }
    for _ in 0..1_000_000 {
        check(number(&mut random), share(&mut random));
    }
}

#[test]
fn a_shadow_lands_where_it_did() {
    let mut random = Random(3101);
    let check = |angle: f32, distance: f32| {
        assert_eq!(
            live::light_offset(angle, distance),
            planes::light_offset(angle, distance),
            "{distance:?} at {angle:?}"
        );
    };
    for angle in -360..=360 {
        for distance in 0..=250 {
            check(angle as f32, distance as f32);
        }
    }
    for angle in EDGES {
        for distance in EDGES {
            check(angle, distance);
        }
    }
    for _ in 0..1_000_000 {
        check(number(&mut random), number(&mut random));
    }
}

#[test]
fn a_plane_moved_grown_and_banded_matches() {
    let mut random = Random(3102);
    let mut grown = 0;
    for round in 0..500 {
        let (w, h) = size(&mut random, 60);
        let mut plane = coverage(&mut random, (w, h));
        let radius = px(&mut random, 24.0);
        let case = format!("{round}: {w} x {h} by {radius:?}");
        let by = (
            random.below(3 * w as usize) as i32 - w as i32 * 3 / 2,
            random.below(3 * h as usize) as i32 - h as i32 * 3 / 2,
        );
        let by = [by, (i32::MIN, i32::MAX), (0, 0)][[0, 0, 0, 0, 1, 2][random.below(6)]];
        let fill = random.next() as u8;
        assert_eq!(
            live::shift(&plane, (w, h), by, fill),
            planes::shift_plane(&plane, w, h, by.0, by.1, fill),
            "{case}, moved {by:?}"
        );
        // A plane that is not the size it is said to be is left as it is.
        if random.below(20) == 0 {
            plane.pop();
        }
        for outward in [true, false] {
            let after = same_run(
                &mut random,
                &format!("{case}, outward {outward}"),
                |control| live::grow(&plane, (w, h), radius, outward, control),
                |job| {
                    let mut out = plane.clone();
                    if outward {
                        planes::dilate_plane_with_job(&mut out, w, h, radius, job)?;
                    } else {
                        planes::erode_plane_with_job(&mut out, w, h, radius, job)?;
                    }
                    Ok(out)
                },
            );
            grown += usize::from(after.as_ref() != Some(&plane));
            same_run(
                &mut random,
                &format!("{case}, outside {outward}"),
                |control| live::stroke_band(&plane, (w, h), radius, outward, control),
                |job| {
                    if outward {
                        planes::outside_stroke_band(&plane, w, h, radius, job)
                    } else {
                        planes::inside_stroke_band(&plane, w, h, radius, job)
                    }
                },
            );
        }
    }
    assert!(grown > 400, "{grown}");
}

#[test]
fn two_planes_subtract_and_one_inverts_as_they_did() {
    let a: Vec<u8> = (0..=255u8).flat_map(|a| [a; 256]).collect();
    let b: Vec<u8> = (0..256).flat_map(|_| 0..=255u8).collect();
    for b in [&b[..], &b[..1000]] {
        let mut want = [a.clone(), a.clone()];
        planes::subtract_planes(&mut want[0], b);
        planes::invert_plane(&mut want[1]);
        assert!(live::subtract_invert(&a, b) == want);
    }
}

#[test]
fn an_anti_aliased_band_matches() {
    let mut random = Random(3103);
    let mut searched = 0;
    for round in 0..900 {
        let (w, h) = size(&mut random, 48);
        let u = coverage(&mut random, (w, h));
        let n = px(&mut random, 20.0);
        assert_eq!(live::has_partial(&u), band::has_partial(&u));
        let terms = same_run(
            &mut random,
            &format!("{round}: {w} x {h} by {n:?}"),
            |control| live::aa_band(&u, (w, h), n, control),
            |job| band::aa_band_with_job(&u, w, h, n, job).map(|b| [b.full, b.partial]),
        );
        let [_, partial] = terms.unwrap_or_default();
        searched += partial.iter().filter(|&&b| (1..=254).contains(&b)).count();
    }
    assert!(searched > 10_000, "{searched}");
    for v in 0..=255 {
        assert_eq!(
            live::has_partial(&[0, v, 255]),
            band::has_partial(&[0, v, 255])
        );
    }
}

#[test]
fn a_law_matte_matches() {
    let mut random = Random(3104);
    let mut widths = [0; 3];
    for round in 0..400 {
        let (w, h) = size(&mut random, 48);
        let u = coverage(&mut random, (w, h));
        let (px, spread) = (px(&mut random, 40.0), share(&mut random));
        widths[(matte::law_split(px, spread).1 as usize).min(2)] += 1;
        for (binarized, of) in [
            (false, matte::LawBand::AntiAliased),
            (true, matte::LawBand::Binarized),
        ] {
            same_run(
                &mut random,
                &format!("{round}: {w} x {h}, {px:?} at {spread:?}, binarized {binarized}"),
                |control| {
                    live::law_matte(&u, (w, h), (px, spread), binarized, control).map(wide_bits)
                },
                |job| matte::law_matte_with_job(&u, w, h, px, spread, of, job).map(wide_bits),
            );
        }
    }
    assert!(widths[0] > 20 && widths[2] > 200, "{widths:?}");
    let empty = |control: &_| live::law_matte(&[], (0, 0), (8.0, 0.0), false, control);
    same_run(&mut random, "no pixel", empty, |job| {
        matte::law_matte_with_job(&[], 0, 0, 8.0, 0.0, matte::LawBand::AntiAliased, job)
    });
}

/// A coverage that is not the plane it is said to be is refused where a band is measured from it, and elsewhere read as far
/// as the plane goes.
#[test]
fn a_coverage_of_another_size_is_refused_as_it_was() {
    let mut random = Random(3110);
    let mut refused = 0;
    for round in 0..400 {
        let (w, h) = size(&mut random, 24);
        let extra = 1 + random.below(40) as u32;
        let u = coverage(&mut random, (w, h + extra));
        let (px, spread) = (px(&mut random, 20.0), share(&mut random));
        let case = format!("{round}: {} for {w} x {h}, {px:?} at {spread:?}", u.len());
        for binarized in [false, true] {
            let of =
                [matte::LawBand::AntiAliased, matte::LawBand::Binarized][usize::from(binarized)];
            let made = same_run(
                &mut random,
                &case,
                |control| {
                    live::law_matte(&u, (w, h), (px, spread), binarized, control).map(wide_bits)
                },
                |job| matte::law_matte_with_job(&u, w, h, px, spread, of, job).map(wide_bits),
            );
            refused += usize::from(made.is_none());
        }
        // A plane short of its size, too, which the band alone is asked about: the box pair would read past it.
        for u in [&u[..], &u[..random.below((w * h) as usize)]] {
            let terms = same_run(
                &mut random,
                &case,
                |control| live::aa_band(u, (w, h), px, control),
                |job| band::aa_band_with_job(u, w, h, px, job).map(|b| [b.full, b.partial]),
            );
            assert!(terms.is_none(), "{case}");
        }
    }
    assert!(refused > 200, "{refused}");
    let refusal = live::law_matte(&[7; 5], (2, 2), (6.0, 0.5), false, &Default::default());
    assert_eq!(
        refusal,
        Err("internal error: anti-aliased band plane size".into())
    );
}

#[test]
fn a_unit_value_rounds_to_the_same_byte() {
    let mut random = Random(3105);
    let mut values: Vec<f64> = (0..=510)
        .map(|k| f64::from(k) / 510.0)
        .flat_map(|v| [v.next_down(), v, v.next_up()])
        .collect();
    values.extend(EDGES.map(f64::from));
    values.extend((0..1_000_000).map(|_| unit(&mut random) * 1.2 - 0.1));
    let want: Vec<u8> = values.iter().map(|&v| matte::law_byte(v)).collect();
    assert_eq!(live::law_bytes(&values), want);
}

#[test]
fn a_members_blur_matches() {
    let mut random = Random(3106);
    let member = |random: &mut Random| {
        let gamma = [1.0, 1.0, 0.5, 2.2, random.unit() * 3.0, share(random)][random.below(6)];
        (
            [0.5, 0.4, random.unit()][random.below(3)],
            random.below(2) == 0,
            gamma,
        )
    };
    let of = |(ratio, scaled, gamma)| matte::Matte {
        ratio,
        range: if scaled {
            matte::MatteRange::Scale
        } else {
            matte::MatteRange::None
        },
        gamma,
    };
    for _ in 0..200_000 {
        let (member, size, spread) = (member(&mut random), number(&mut random), share(&mut random));
        let (got, want) = (
            live::matte_split(member, size, spread),
            of(member).split(size, spread),
        );
        assert_eq!(
            bits([got.0, got.1]),
            bits([want.0, want.1]),
            "{member:?} at {size:?}, {spread:?}"
        );
    }
    let every: Vec<u8> = (0..=255).collect();
    for round in 0..600 {
        let member = member(&mut random);
        let (dimensions, plane) = if round % 3 == 0 {
            ((256, 1), every.clone())
        } else {
            let dimensions = size(&mut random, 80);
            (dimensions, coverage(&mut random, dimensions))
        };
        let (w, h) = dimensions;
        let sigma = if random.below(3) == 0 {
            [0.0, -1.0, f32::NAN][random.below(3)]
        } else {
            px(&mut random, 16.0).min(16.0)
        };
        same_run(
            &mut random,
            &format!("{round}: {w} x {h}, {member:?} at {sigma:?}"),
            |control| live::matte_blur(member, &plane, (w, h), sigma, control),
            |job| {
                let mut out = plane.clone();
                of(member).blur_with_job(&mut out, w, h, sigma, job)?;
                Ok(out)
            },
        );
    }
}

#[test]
fn a_grain_of_noise_matches() {
    let mut random = Random(3107);
    for _ in 0..20_000 {
        let (stream, at) = (
            random.next() >> [0, 60][random.below(2)],
            origin(&mut random),
        );
        let amount = share(&mut random);
        let unit = noise::noise_unit(stream, at.0, at.1);
        for v in 0..=255 {
            let (grain, value) = live::noise_value(v, amount, stream, at);
            assert_eq!(
                (bit(grain), value),
                (bit(unit), noise::noise_value(v, amount, unit)),
                "{v} by {amount:?} at {at:?} of {stream}"
            );
        }
    }
}

#[test]
fn a_noised_plane_matches() {
    let mut random = Random(3108);
    for round in 0..600 {
        let (w, h) = size(&mut random, 90);
        let plane = coverage(&mut random, (w, h));
        let (at, stream) = (origin(&mut random), random.below(8) as u64);
        let amount = share(&mut random);
        let cap: [u8; 256] = std::array::from_fn(|c| (c * 9).min(255) as u8);
        let lut: [u8; 256] = std::array::from_fn(|_| random.next() as u8);
        let map = [None, Some(&lut)][random.below(2)];
        let below = [None, Some((map, &cap))][random.below(2)];
        let w = if random.below(40) == 0 { 0 } else { w };
        same_run(
            &mut random,
            &format!(
                "{round}: {w} x {h} at {at:?} by {amount:?}, below {}",
                below.is_some()
            ),
            |control| live::noise(&plane, w, at, (amount, stream), below, control),
            |job| {
                let mut out = plane.clone();
                match below {
                    None => noise::apply_noise_with_job(&mut out, w, at, amount, stream, job)?,
                    Some((map, cap)) => noise::apply_noise_below_with_job(
                        &mut out, w, at, amount, stream, map, cap, job,
                    )?,
                }
                Ok(out)
            },
        );
    }
}

/// Holds every table of `contour` under `range` to the replaced ones.
fn same_tables(contour: &Contour, range: Option<f32>, cap: f64) {
    let case = format!("{contour:?} under {range:?}, capped at {cap}");
    let table = |of| live::contour_table(contour, range, of);
    assert_eq!(
        table(Table::Interior),
        contours::effect_lut(contour, true, range),
        "{case}"
    );
    assert_eq!(
        table(Table::Below(cap)),
        contours::below_lut(contour, true, range, cap),
        "{case}, below"
    );
    assert_eq!(
        table(Table::Bevel),
        contours::bevel_contour_lut(contour, true, range.unwrap_or(f32::NAN)),
        "{case}, the bevel's"
    );
    assert_eq!(
        live::contour_cap(range, cap),
        contours::below_cap_table(range, cap),
        "{case}, the cap"
    );
}

#[test]
fn every_preset_makes_the_same_tables() {
    let ranges = (0..=100).map(|k| k as f32 / 100.0).chain(EDGES);
    let ranges: Vec<Option<f32>> = ranges.map(Some).chain([None]).collect();
    for preset in ContourPreset::ALL {
        let contour = Contour::Preset(preset);
        assert_eq!(
            bits64(live::contour_values(&contour)),
            bits64(contours::curve_values(&contour)),
            "{preset:?}"
        );
        for &range in &ranges {
            for cap in [8.25, 8.25 / 2.0] {
                same_tables(&contour, range, cap);
            }
        }
    }
}

#[test]
fn a_custom_curve_makes_the_same_tables() {
    let mut random = Random(3109);
    for _ in 0..30_000 {
        let contour = contour(&mut random);
        assert_eq!(
            bits64(live::contour_values(&contour)),
            bits64(contours::curve_values(&contour)),
            "{contour:?}"
        );
        let range = [None, Some(share(&mut random))][random.below(2)];
        same_tables(
            &contour,
            range,
            [8.25, 8.25 / 2.0, unit(&mut random)][random.below(3)],
        );
    }
}

#[test]
fn a_table_reads_between_its_codes_as_it_did() {
    let mut random = Random(3110);
    for _ in 0..200 {
        let lut: [u8; 256] = std::array::from_fn(|_| random.next() as u8);
        let mut places: Vec<f64> = (0..=4100).map(|k| f64::from(k) / 16.0).collect();
        places.extend(EDGES.map(f64::from));
        places.extend((0..4000).map(|_| unit(&mut random) * 260.0 - 2.0));
        for at in places {
            assert_eq!(
                bit64(live::read_lut(&lut, at)),
                bit64(contours::read_lut(&lut, at)),
                "{at:?}"
            );
            let d = (at / 128.0 - 1.0) as f32;
            assert_eq!(
                bit(live::map_gloss(d, &lut)),
                bit(contours::map_gloss(d, &lut)),
                "gloss {d:?}"
            );
        }
    }
}

#[test]
fn a_plane_mapped_through_a_table_matches() {
    let mut random = Random(3111);
    for round in 0..600 {
        let (w, h) = size(&mut random, 90);
        let plane = coverage(&mut random, (w, h));
        let mut support = coverage(&mut random, (w, h));
        support.truncate(support.len() - random.below(support.len()) * random.below(2));
        let support = [None, Some(&support[..])][random.below(2)];
        let lut: [u8; 256] = std::array::from_fn(|_| random.next() as u8);
        let w = if random.below(20) == 0 { 0 } else { w };
        let case = format!("{round}: {w} x {h}, supported {}", support.is_some());
        same_run(
            &mut random,
            &case,
            |control| live::map_plane(&plane, w, &lut, support, control),
            |job| {
                let mut out = plane.clone();
                contours::map_plane_with_job(&mut out, w, &lut, support, job)?;
                Ok(out)
            },
        );
        let heights: Vec<f32> = plane.iter().map(|_| random.component()).collect();
        let all = |plane: Vec<f32>| plane.into_iter().map(bit).collect::<Vec<u32>>();
        same_run(
            &mut random,
            &case,
            |control| live::map_unit_plane(&heights, w, &lut, control).map(all),
            |job| {
                let mut out = heights.clone();
                contours::map_unit_plane_with_job(&mut out, w, &lut, job)?;
                Ok(all(out))
            },
        );
    }
}
