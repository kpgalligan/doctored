//! The filters over a neighbourhood in `blood/` (Reduce Noise, Surface Blur, Presence and its Dehaze, Smart
//! Sharpen, a local's detail) and the tone guide against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit: values, refusals, checkpoints, reports and cancels.

use doctored_core::blood::probe::detail::{self as live, Around, Sharpen};

use crate::filter_kernels_oracle::SampleRange;
use crate::filter_neighborhood_oracle::{self, Neighborhood};
use crate::kernel_parity::{plane, plane_bits, same_run, size, visible};
use crate::local_detail_oracle::{self, LocalDetail};
use crate::random_bits::{bit, bit64, bits, bits64, Random};
use crate::sampling_oracle::ColorRange;
use crate::sampling_presence_oracle::{self, Presence};
use crate::sampling_smart_sharpen_oracle::{self, SharpenRemove, SmartSharpen, TonalFade};
use crate::{adjust_guide_oracle, sampling_dehaze_oracle, sampling_surface_oracle};

pub fn range(visible: live::Visible) -> SampleRange {
    match visible {
        None => SampleRange::Unit,
        Some((min, max)) => SampleRange::Extended {
            visible: ColorRange { min, max },
        },
    }
}

/// The range a float layer holding `plane` has, or `None` at 8 and 16 bits; now and then a range that is
/// not the plane's.
pub fn range_of(random: &mut Random, plane: &[[f32; 4]]) -> live::Visible {
    match random.below(8) {
        0..4 => None,
        4 => visible(random),
        _ => {
            let finite = plane.iter().filter(|p| p.iter().all(|v| v.is_finite()));
            let mut range = ([0.0_f32; 3], [0.0_f32; 3]);
            for p in finite {
                for c in 0..3 {
                    range.0[c] = range.0[c].min(p[c]);
                    range.1[c] = range.1[c].max(p[c]);
                }
            }
            Some(range)
        }
    }
}

/// A picture with regions, edges and texture, the content these filters are for, or `plane`'s.
pub fn picture(random: &mut Random, size: (u32, u32)) -> Vec<[f32; 4]> {
    if random.below(3) == 0 {
        return plane(random, size);
    }
    let edge = random.below(size.0 as usize + 1) as u32;
    let sides: [[f32; 3]; 2] = std::array::from_fn(|_| std::array::from_fn(|_| random.unit()));
    let (noise, haze) = (
        random.unit() * [0.0, 0.03, 0.2][random.below(3)],
        random.unit(),
    );
    let gain = [1.0, 1.0, 1.0, 6.0][random.below(4)];
    let holes = random.below(3) == 0;
    (0..size.1)
        .flat_map(|y| (0..size.0).map(move |x| (x, y)))
        .map(|(x, y)| {
            let side = sides[usize::from(x + y / 3 >= edge)];
            let ramp = haze * y as f32 / size.1 as f32;
            let grain = (random.unit() - 0.5) * noise;
            let [r, g, b] = side.map(|v| {
                let own = (random.unit() - 0.5) * noise * 0.5;
                (v * (1.0 - ramp) + 0.9 * ramp + grain + own) * gain
            });
            let alpha = match random.below(6) {
                0 if holes => 0.0,
                1 if holes => random.unit(),
                _ => 1.0,
            };
            [r, g, b, alpha]
        })
        .collect()
}

fn wide(values: Vec<f32>) -> Vec<u32> {
    values.into_iter().map(bit).collect()
}

/// A percentage: 0, an end, a whole one or any.
pub fn percent(random: &mut Random, low: f64, high: f64) -> f64 {
    match random.below(8) {
        0 | 1 => 0.0,
        2 => low,
        3 => high,
        4 | 5 => (low + f64::from(random.unit()) * (high - low)).round(),
        _ => low + f64::from(random.unit()) * (high - low),
    }
}

#[test]
fn a_neighborhood_matches() {
    let mut random = Random(620);
    for case in 0..1500 {
        let size = size(&mut random, [24, 60, 200][case % 3]);
        let plane = picture(&mut random, size);
        let around = match random.below(10) {
            0 | 1 => Around::Gaussian([0.0, 0.3, 1.0, 3.9, 4.0, 9.5][random.below(6)]),
            2 => Around::Gaussian(f64::from(random.unit()) * 12.0),
            3 => Around::Rank([0.0, 0.99, 1.0, 2.3, 4.0][random.below(5)]),
            _ => Around::Denoise(
                match random.below(5) {
                    0 => [0.0, 1.0 / 3.0, 0.5, 2.0, 64.0][random.below(5)],
                    _ => f64::from(random.unit()) * 4.0,
                },
                match random.below(5) {
                    0 => [0.0, 1e-200, 1e-9, 0.1, 0.25][random.below(5)],
                    _ => f64::from(random.unit()) * 0.25,
                },
                random.below(3) > 0,
                random.below(3) > 0,
            ),
        };
        let visible = range_of(&mut random, &plane);
        let of = match around {
            Around::Gaussian(sigma) => Neighborhood::Gaussian { sigma },
            Around::Rank(radius) => Neighborhood::Rank { radius },
            Around::Denoise(sigma, luminance, luma, chroma) => Neighborhood::Denoise {
                sigma,
                luminance,
                luma,
                chroma,
            },
        };
        same_run(
            &mut random,
            &format!("{around:?} over {size:?} in {visible:?}"),
            |job| live::neighborhood(around, (&plane, size), visible, job).map(plane_bits),
            |job| {
                let read = |i: usize| plane[i];
                filter_neighborhood_oracle::neighborhood_plane_in(
                    of,
                    size,
                    &range(visible),
                    read,
                    job,
                )
                .map(plane_bits)
            },
        );
    }
}

/// A picture about 0 in a range from −1 to 2, where a mean of 0 is one code exactly: what binary64
/// rounded in mapping it back is all that is left.
#[test]
fn a_surface_blur_about_zero_matches() {
    let mut random = Random(631);
    let visible = Some(([-1.0; 3], [2.0; 3]));
    for _ in 0..120 {
        let size = size(&mut random, 30);
        let step = (1 + random.below(300)) as f32 * 3.0 / 65535.0;
        let stripes = 1 + random.below(3) as u32;
        let plane: Vec<[f32; 4]> = (0..size.0 * size.1)
            .map(|i| {
                let (x, y) = (i % size.0, i / size.0);
                let [r, g, b] = [x, y, x + y].map(|k| ((k / stripes) % 3) as f32 - 1.0);
                [r * step, g * step, b * step, 1.0]
            })
            .collect();
        let radius = 1 + random.below(6) as u32;
        let threshold = 2.0 + f64::from(random.unit()) * 20.0;
        same_run(
            &mut random,
            &format!("surface {radius}, {threshold} of {step} in {size:?}"),
            |job| {
                live::surface((&plane, size), radius, threshold, None, visible, job).map(plane_bits)
            },
            |job| {
                let read = |i: usize| plane[i];
                let range = range(visible);
                sampling_surface_oracle::surface_plane_in(
                    read, size, radius, threshold, &range, job,
                )
                .map(plane_bits)
            },
        );
    }
}

#[test]
fn a_surface_blur_matches() {
    let mut random = Random(621);
    for case in 0..500 {
        let size = size(&mut random, [12, 40, 170][case % 3]);
        let plane = picture(&mut random, size);
        let radius = match random.below(6) {
            0 => [1, 2, 100][random.below(3)],
            _ => 1 + random.below(20),
        } as u32;
        let threshold = match random.below(4) {
            0 => [2.0, 15.0, 102.0, 255.0][random.below(4)],
            _ => 2.0 + f64::from(random.unit()) * 60.0,
        };
        let visible = range_of(&mut random, &plane);
        let rows = (visible.is_none() && random.below(2) == 0).then(|| {
            let start = random.below(size.1 as usize) as u32;
            start..start + 1 + random.below((size.1 - start) as usize) as u32
        });
        same_run(
            &mut random,
            &format!("surface {radius}, {threshold} of {rows:?} in {size:?}, {visible:?}"),
            |job| {
                let band = rows.clone();
                live::surface((&plane, size), radius, threshold, band, visible, job).map(plane_bits)
            },
            |job| {
                let read = |i: usize| plane[i];
                match rows.clone() {
                    None => sampling_surface_oracle::surface_plane_in(
                        read,
                        size,
                        radius,
                        threshold,
                        &range(visible),
                        job,
                    ),
                    Some(rows) => {
                        let most = rows.end - rows.start;
                        sampling_surface_oracle::surface_band(
                            read, size, radius, threshold, rows, most, job,
                        )
                    }
                }
                .map(plane_bits)
            },
        );
    }
}

#[test]
fn an_airlight_and_its_veil_match() {
    let mut random = Random(622);
    let mut lit = 0;
    for case in 0..400 {
        let size = size(&mut random, [10, 40, 150][case % 3]);
        let plane = picture(&mut random, size);
        let light = same_run(
            &mut random,
            &format!("airlight of {size:?}"),
            |job| live::airlight(&plane, job).map(|light| light.map(bits64)),
            |job| {
                let read = |i: usize| sampling_dehaze_oracle::unit_rgb(plane[i]);
                sampling_dehaze_oracle::airlight(read, plane.len(), job)
                    .map(|light| light.map(bits64))
            },
        );
        let Some(Some(light)) = light else { continue };
        lit += 1;
        let mut light = light.map(f64::from_bits);
        if random.below(4) == 0 {
            light[random.below(3)] = [0.0, 0.02, 0.05, 1.0][random.below(4)];
        }
        let radius = 1 + random.below(24) as u32;
        same_run(
            &mut random,
            &format!("veil of {size:?} under {light:?} at {radius}"),
            |job| live::veil((&plane, size), light, radius, job).map(wide),
            |job| {
                let read = |i: usize| sampling_dehaze_oracle::unit_rgb(plane[i]);
                sampling_dehaze_oracle::veil(read, size, light, radius, job).map(wide)
            },
        );
    }
    assert!(lit > 300);
}

/// Pixels the haze model takes to about 0, where binary64's rounding shows, and any others.
#[test]
fn a_dehazed_pixel_matches() {
    let mut random = Random(632);
    for _ in 0..1_500_000 {
        let light: [f64; 3] = std::array::from_fn(|_| match random.below(6) {
            0 => [0.0, 1.0][random.below(2)],
            _ => f64::from(random.unit()),
        });
        let amount = percent(&mut random, -100.0, 100.0);
        let veiled = [0.0, 1.0, random.unit(), random.unit()][random.below(4)];
        let mut p: [f32; 4] = random.components();
        if random.below(2) == 0 {
            let t = (1.0 - 0.95 * (amount / 100.0) * f64::from(veiled)).max(0.1);
            let mix = 0.6 * -amount / 100.0;
            let share = if amount > 0.0 {
                1.0 - t
            } else {
                -mix / (1.0 - mix)
            };
            for c in 0..3 {
                p[c] = (light[c] * share) as f32;
            }
            p[3] = 1.0;
        }
        let visible = [None, Some(([0.0; 3], [1.0; 3]))][random.below(2)];
        let want = sampling_dehaze_oracle::dehaze_in(p, light, veiled, amount, &range(visible));
        let got = live::dehazed(p, light, veiled, amount, visible.is_some());
        assert_eq!(
            bits(got),
            bits(want),
            "{p:?} under {light:?}, {veiled} by {amount}"
        );
    }
}

/// The two bands' deltas in binary64.
#[test]
fn presence_deltas_match() {
    let mut random = Random(633);
    for _ in 0..1_000_000 {
        let amounts = std::array::from_fn(|_| percent(&mut random, -100.0, 100.0));
        let bases: [f32; 3] = std::array::from_fn(|_| (random.unit() - 0.5) * 0.4);
        let luma = f64::from(random.unit()) * 1.4 - 0.2;
        let want = [
            sampling_presence_oracle::texture(bases[0], bases[1], amounts[0]),
            sampling_presence_oracle::clarity(bases[1], bases[2], luma, amounts[1]),
        ];
        let got = live::presence_deltas(amounts, bases, luma);
        assert_eq!(
            bits64(got),
            bits64(want),
            "{amounts:?} of {bases:?} at {luma}"
        );
    }
}

#[test]
fn a_base_delta_matches() {
    let mut random = Random(623);
    for case in 0..300 {
        let size = size(&mut random, [10, 50, 200][case % 3]);
        let plane = picture(&mut random, size);
        let radius = [1, 2, 6, 40, 192, 1 + random.below(30)][random.below(6)] as u32;
        let level = [0.05, 0.1, 0.0, f64::from(random.unit())][random.below(4)];
        let visible = range_of(&mut random, &plane);
        same_run(
            &mut random,
            &format!("base {radius}, {level} of {size:?} in {visible:?}"),
            |job| live::base_delta((&plane, size), radius, level, visible, job).map(wide),
            |job| {
                let read = |i: usize| plane[i];
                sampling_presence_oracle::base_delta_in(
                    read,
                    size,
                    radius,
                    level,
                    &range(visible),
                    job,
                )
                .map(wide)
            },
        );
    }
}

/// Every pass at every size a side can have, and at the sizes where a radius changes.
#[test]
fn presence_runs_the_same_passes() {
    let mut random = Random(624);
    let on = [0.0, -0.0, 1.0, -1.0, 100.0, -100.0];
    for side in (1..=12_000).chain((12_000..300_000).step_by(137)) {
        let amounts: [f64; 3] = std::array::from_fn(|_| on[random.below(on.len())]);
        let [texture, clarity, dehaze] = amounts;
        let short = 1 + random.below(side as usize) as u32;
        let size = [(side, short), (short, side)][random.below(2)];
        let radii = sampling_presence_oracle::presence_radii(size);
        let want = Presence {
            texture,
            clarity,
            dehaze,
        }
        .passes(radii)
        .map(|radius| radius.unwrap_or(0));
        assert_eq!(
            live::presence_passes(amounts, size),
            want,
            "{amounts:?} at {size:?}"
        );
    }
}

#[test]
fn presence_matches() {
    let mut random = Random(625);
    for case in 0..1200 {
        let size = size(&mut random, [12, 40, 160][case % 3]);
        let plane = picture(&mut random, size);
        let amounts = std::array::from_fn(|_| percent(&mut random, -100.0, 100.0));
        let visible = range_of(&mut random, &plane);
        let [texture, clarity, dehaze] = amounts;
        same_run(
            &mut random,
            &format!("presence {amounts:?} of {size:?} in {visible:?}"),
            |job| live::presence(amounts, (&plane, size), visible, job).map(plane_bits),
            |job| {
                let setting = Presence {
                    texture,
                    clarity,
                    dehaze,
                };
                setting
                    .plane_in(|i| plane[i], size, &range(visible), job)
                    .map(plane_bits)
            },
        );
    }
}

fn section(random: &mut Random) -> (f64, f64, u32) {
    (
        percent(random, 0.0, 100.0),
        percent(random, 0.0, 100.0),
        1 + random.below(12) as u32,
    )
}

fn setting(s: &Sharpen) -> SmartSharpen {
    let section = |(fade, tonal_width, radius)| TonalFade {
        fade,
        tonal_width,
        radius,
    };
    SmartSharpen {
        amount: s.amount,
        radius: s.radius,
        noise: s.noise,
        remove: [
            SharpenRemove::Gaussian,
            SharpenRemove::Lens,
            SharpenRemove::Motion,
        ][s.remove],
        angle: s.angle,
        shadows: section(s.shadows),
        highlights: section(s.highlights),
    }
}

fn sharpen(random: &mut Random) -> Sharpen {
    Sharpen {
        amount: [1.0, 100.0, 500.0, 1.0 + f64::from(random.unit()) * 499.0][random.below(4)],
        radius: match random.below(5) {
            0 => [0.1, 1.0, 3.9, 4.0, 12.0][random.below(5)],
            _ => 0.1 + f64::from(random.unit()) * 7.0,
        },
        noise: percent(random, 0.0, 100.0),
        remove: random.below(3),
        angle: [0.0, 90.0, -45.0, f64::from(random.unit()) * 360.0 - 180.0][random.below(4)],
        shadows: section(random),
        highlights: section(random),
    }
}

#[test]
fn smart_sharpen_matches() {
    let mut random = Random(626);
    for case in 0..1500 {
        let size = size(&mut random, [12, 40, 120][case % 3]);
        let plane = picture(&mut random, size);
        let ask = sharpen(&mut random);
        let visible = range_of(&mut random, &plane);
        same_run(
            &mut random,
            &format!("{ask:?} of {size:?} in {visible:?}"),
            |job| ask.plane((&plane, size), visible, job).map(plane_bits),
            |job| {
                setting(&ask)
                    .plane_in(|i| plane[i], size, &range(visible), job)
                    .map(plane_bits)
            },
        );
    }
}

/// The weight in binary64, which a sharpened pixel shows only in part.
#[test]
fn a_fade_weight_matches() {
    let mut random = Random(627);
    let luma = |random: &mut Random| match random.below(4) {
        0 => [0.0, 0.25, 0.5, 1.0][random.below(4)],
        _ => f64::from(random.unit()),
    };
    for _ in 0..500_000 {
        let ask = sharpen(&mut random);
        let of = setting(&ask);
        let (shadow, highlight) = (luma(&mut random), luma(&mut random));
        let want = sampling_smart_sharpen_oracle::fade_weight(
            &of.shadows,
            &of.highlights,
            shadow,
            highlight,
        );
        let got = ask.fade_weight(shadow, highlight);
        assert_eq!(bit64(got), bit64(want), "{ask:?} at {shadow}, {highlight}");
    }
}

/// The numbers a percentage or a radius comes to, in binary64.
#[test]
fn a_sharpens_numbers_match() {
    let mut random = Random(634);
    for case in 0..400_000 {
        let sharpness = percent(&mut random, -100.0, 100.0);
        let noise = percent(&mut random, 0.0, 100.0);
        let detail = LocalDetail {
            sharpness,
            noise_reduction: noise,
        };
        let want = [
            detail.denoise().map_or(0.0, |(of, _)| match of {
                Neighborhood::Denoise { luminance, .. } => luminance,
                of => unreachable!("{of:?}"),
            }),
            detail.sharpen().map_or(0.0, |s| s.amount),
            detail.soften().map_or(0.0, |of| match of {
                Neighborhood::Gaussian { sigma } => sigma,
                of => unreachable!("{of:?}"),
            }),
        ];
        let got = live::local_numbers(sharpness, noise);
        assert_eq!(bits64(got), bits64(want), "{sharpness}, {noise}");
        // Every tenth of a pixel first.
        let radius = match case {
            0..640 => f64::from(case + 1) / 10.0,
            _ => 0.1 + f64::from(random.unit()) * 63.9,
        };
        let (level, lens, motion) = live::sharpen_numbers(noise, radius);
        let full = sampling_smart_sharpen_oracle::NOISE_LEVEL_AT_FULL;
        assert_eq!(bit64(level), bit64(noise / 100.0 * full), "{noise}");
        let reach = sampling_smart_sharpen_oracle::lens_reach(radius);
        let length = sampling_smart_sharpen_oracle::motion_distance(radius);
        assert_eq!((lens, motion), (reach, length), "{radius}");
    }
}

#[test]
fn a_locals_detail_matches() {
    let mut random = Random(628);
    for case in 0..500 {
        let size = size(&mut random, [12, 40, 120][case % 3]);
        let plane = picture(&mut random, size);
        let (sharpness, noise_reduction) = match random.below(12) {
            0 => [
                (100.5, 0.0),
                (-100.000_001, 3.0),
                (0.0, -0.5),
                (f64::NAN, 0.0),
                (0.0, f64::INFINITY),
            ][random.below(5)],
            _ => (
                percent(&mut random, -100.0, 100.0),
                percent(&mut random, 0.0, 100.0),
            ),
        };
        let visible = range_of(&mut random, &plane);
        same_run(
            &mut random,
            &format!("detail {sharpness}, {noise_reduction} of {size:?} in {visible:?}"),
            |job| {
                let ask = (sharpness, noise_reduction);
                live::local_detail(ask, (&plane, size), visible, job).map(plane_bits)
            },
            |job| {
                let detail = LocalDetail {
                    sharpness,
                    noise_reduction,
                };
                detail.validate()?;
                detail
                    .plane_in(|i| plane[i], size, &range(visible), job)
                    .map(plane_bits)
            },
        );
    }
}

#[test]
fn a_visible_range_matches() {
    let mut random = Random(629);
    for case in 0..500 {
        let size = size(&mut random, [8, 90, 180][case % 3]);
        let mut plane = plane(&mut random, size);
        if random.below(5) == 0 {
            plane.iter_mut().for_each(|p| p[3] = 0.0);
        }
        let of = |(min, max): ([f32; 3], [f32; 3])| (min.map(bit), max.map(bit));
        same_run(
            &mut random,
            &format!("the visible range of {size:?}"),
            |job| live::visible_range(&plane, job).map(of),
            |job| {
                local_detail_oracle::visible_range(plane.iter().copied(), job)
                    .map(|r| of((r.min, r.max)))
            },
        );
    }
}

#[test]
fn a_tone_guide_matches() {
    let mut random = Random(630);
    for case in 0..1200 {
        let size = size(&mut random, [12, 60, 200][case % 3]);
        let plane = picture(&mut random, size);
        let radius = match random.below(4) {
            0 => [0.0, 1.0, 6.0, 6.01, 12.0, 24.0, 24.01, 1000.0][random.below(8)],
            1 => [-1.0, f32::NAN, f32::INFINITY][random.below(3)],
            _ => random.unit() * 60.0,
        };
        let bytes = random.below(2) == 0;
        let (w, h) = size;
        same_run(
            &mut random,
            &format!("the guide of {size:?} at {radius}, bytes {bytes}"),
            |job| live::guide((&plane, size), radius, bytes, job).map(wide),
            |job| {
                let read = |i: usize| plane[i];
                let guide = if bytes {
                    adjust_guide_oracle::tone_plane_with_job(w, h, radius, &read, job)?
                } else {
                    adjust_guide_oracle::precision_plane(w, h, radius, &read, job)?
                };
                let at = |y| (0..w).map(move |x| (x, y));
                Ok((0..h)
                    .flat_map(at)
                    .map(|(x, y)| bit(guide.at(x, y)))
                    .collect())
            },
        );
    }
}
