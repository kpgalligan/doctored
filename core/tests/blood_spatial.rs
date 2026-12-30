//! The filters' combine steps and the spatial blurs in `blood/` against the Rust they replaced
//! (`common/<module>_oracle.rs`), bit for bit: values, refusals, checkpoints, reports and cancels.

use doctored_core::blood::probe::sampling as live;

use crate::filter_kernels_oracle::{self, FilterKind, SampleRange};
use crate::kernel_parity::{plane, plane_bits, same_run, size, visible};
use crate::random_bits::{bit64, bits, bits64, Random};
use crate::sampling_disc_oracle::{self, DiscWeight};
use crate::sampling_offset_oracle::{self, OffsetEdge};
use crate::sampling_oracle::ColorRange;
use crate::sampling_radial_oracle::{self, Frame, RadialMethod, RadialQuality};
use crate::{sampling_motion_oracle, sampling_oracle};

fn range(visible: live::Visible) -> SampleRange {
    match visible {
        None => SampleRange::Unit,
        Some((min, max)) => SampleRange::Extended {
            visible: ColorRange { min, max },
        },
    }
}

#[test]
fn a_range_finishes_the_same() {
    let mut random = Random(320);
    for _ in 0..400_000 {
        let visible = visible(&mut random);
        let want = range(visible);
        assert_eq!(bit64(live::alpha_floor(visible)), bit64(want.alpha_floor()));
        let channel = random.below(3);
        let v = match random.below(4) {
            0 => f64::from_bits(random.next()),
            1 => f64::from(random.component()),
            _ => f64::from(random.unit()) * 12.0 - 2.0,
        };
        assert_eq!(
            bits64(live::finishes(visible, channel, v)),
            bits64([
                want.color(v),
                want.resampled(channel, v),
                want.display_bounded(channel, v)
            ]),
            "{v:?} in {visible:?}"
        );
        let p = random.components();
        assert_eq!(
            bits(live::range_straight(visible, p)),
            bits(want.straight(p)),
            "{p:?} in {visible:?}"
        );
    }
}

#[test]
fn a_combine_step_matches() {
    let mut random = Random(321);
    for _ in 0..1_500_000 {
        let visible = visible(&mut random);
        let (mut source, low): ([f32; 4], [f32; 4]) = (random.components(), random.components());
        let a = f64::from(random.unit()) * [0.02, 1.0, 5.0][random.below(3)];
        let b = f64::from(random.unit()) * [0.0, 0.05, 1.0][random.below(3)];
        if random.below(4) == 0 {
            // Reduce Noise's correction undoes the sample, which leaves what binary64 rounded.
            let (dy, du) = ((1.0 - a) * f64::from(low[0]), b * f64::from(low[1]));
            let dv = b * f64::from(low[2]);
            (source[0], source[2]) = (-(dy + dv) as f32, -(dy + du) as f32);
        }
        let (code, kind) = match random.below(5) {
            0 => (0, FilterKind::GaussianBlur),
            1 => (
                1,
                FilterKind::UnsharpMask {
                    amount: a,
                    threshold: b,
                },
            ),
            2 => (2, FilterKind::HighPass),
            3 => (
                3,
                FilterKind::ReduceNoise {
                    luminance: 0.4,
                    detail: a,
                    color: b,
                },
            ),
            _ => (4, FilterKind::DustAndScratches { threshold: a }),
        };
        assert_eq!(
            bits(live::evaluated((code, a, b), source, low, visible)),
            bits(filter_kernels_oracle::evaluated_in(
                kind,
                source,
                low,
                &range(visible)
            )),
            "{kind:?} of {source:?} over {low:?} in {visible:?}"
        );
    }
}

#[test]
fn a_disc_plane_matches() {
    let mut random = Random(322);
    for _ in 0..320 {
        let size = size(&mut random, 40);
        let plane = plane(&mut random, size);
        let most = 1 + random.below(14) as u32;
        let even = random.below(3) == 0;
        let constant = f64::from(random.unit()) * f64::from(most);
        let radii: Vec<f64> = (0..plane.len())
            .map(|_| match random.below(12) {
                _ if even => constant,
                0 => f64::NAN,
                1 => -1.0,
                2 => f64::from(most) + 3.0,
                3 | 4 => random.below(most as usize + 1) as f64,
                _ => f64::from(random.unit()) * f64::from(most),
            })
            .collect();
        let blind = random.below(4) == 0;
        let held: Vec<f64> = (0..plane.len())
            .map(|_| match random.below(20) {
                _ if blind => 0.0,
                0 => f64::NAN,
                1 => 2.0,
                n if n < 9 => 0.0,
                _ => f64::from(random.unit()),
            })
            .collect();
        let (brightness, threshold) = (
            f64::from(random.unit()) * 100.0,
            [0.0, 128.0, 200.0, 254.9, 255.0][random.below(5)],
        );
        let kind = random.below(3);
        let floor = range(visible(&mut random)).alpha_floor();
        let case = format!("weight {kind} within {most} over {size:?}");
        same_run(
            &mut random,
            &case,
            |job| {
                let weight = match kind {
                    0 => live::Weight::Even,
                    1 => live::Weight::Highlight(brightness, threshold),
                    _ => live::Weight::Held(&held),
                };
                live::disc_plane(&plane, size, &radii, most, weight, floor, job).map(plane_bits)
            },
            |job| {
                let of = |i: usize| held[i];
                let weight = match kind {
                    0 => DiscWeight::Even,
                    1 => DiscWeight::Highlight {
                        brightness,
                        threshold,
                    },
                    _ => DiscWeight::Held(&of),
                };
                let radius = |x: usize, y: usize| radii[y * size.0 as usize + x];
                let read = |i: usize| plane[i];
                sampling_disc_oracle::disc_plane(read, size, radius, most, weight, floor, job)
                    .map(plane_bits)
            },
        );
    }
}

/// A frame inside the plane, none, or one that is refused.
fn frame(random: &mut Random, (w, h): (u32, u32)) -> Option<[u32; 4]> {
    let mut below = |n: u32| random.below(n as usize) as u32;
    match below(8) {
        0 | 1 => None,
        2 => Some([below(w), below(h), w, h + 1]),
        3 => Some([0, 0, 0, h]),
        _ => {
            let (x, y) = (below(w), below(h));
            Some([x, y, 1 + below(w - x), 1 + below(h - y)])
        }
    }
}

fn framed(frame: Option<[u32; 4]>) -> Option<Frame> {
    frame.map(|[x, y, width, height]| Frame {
        x,
        y,
        width,
        height,
    })
}

fn terms(ask: live::Radial) -> (RadialMethod, RadialQuality) {
    let method = if ask.zoom {
        RadialMethod::Zoom
    } else {
        RadialMethod::Spin
    };
    let quality = match ask.quality {
        0 => RadialQuality::Draft,
        1 => RadialQuality::Good,
        _ => RadialQuality::Best,
    };
    (method, quality)
}

fn radial(random: &mut Random, size: (u32, u32)) -> live::Radial {
    live::Radial {
        amount: 1 + random.below(100) as u32,
        zoom: random.below(2) == 0,
        quality: random.below(3) as u8,
        frame: frame(random, size),
    }
}

#[test]
fn a_radial_plan_matches() {
    let mut random = Random(323);
    for _ in 0..4_000 {
        let size = size(&mut random, 3000);
        let mut ask = radial(&mut random, size);
        if random.below(30) == 0 {
            ask.amount = 101;
        }
        let cap = match random.below(3) {
            0 => random.next() >> (20 + random.below(30)),
            _ => u64::MAX,
        };
        let (method, quality) = terms(ask);
        let frame = framed(ask.frame);
        assert_eq!(
            live::radial_work(size, ask, cap),
            sampling_radial_oracle::radial_plan(size, ask.amount, method, quality, frame, cap),
            "{ask:?} over {size:?} under {cap}"
        );
    }
}

#[test]
fn a_radial_plane_matches() {
    let mut random = Random(324);
    for _ in 0..420 {
        let size = size(&mut random, 60);
        let plane = plane(&mut random, size);
        let ask = radial(&mut random, size);
        let visible = visible(&mut random);
        let center = (f64::from(random.unit()), f64::from(random.unit()));
        let case = format!("{ask:?} about {center:?} over {size:?}, {visible:?}");
        same_run(
            &mut random,
            &case,
            |job| live::radial_plane(&plane, size, ask, center, visible, job).map(plane_bits),
            |job| {
                let (method, quality) = terms(ask);
                sampling_radial_oracle::radial_plane(
                    |i| plane[i],
                    size,
                    ask.amount,
                    method,
                    quality,
                    center,
                    framed(ask.frame),
                    &range(visible),
                    job,
                )
                .map(plane_bits)
            },
        );
    }
}

#[test]
fn one_exact_sample_matches() {
    let mut random = Random(325);
    let size = (23, 17);
    let plane = plane(&mut random, size);
    let within = (size.0 as usize, size.1 as usize);
    for _ in 0..600_000 {
        let mut place = |n: u32| match random.below(8) {
            0 => f64::from(random.component()),
            1 => random.below(n as usize) as f64 + 0.5,
            _ => f64::from(random.unit()) * f64::from(n + 6) - 3.0,
        };
        let q = (place(size.0), place(size.1));
        for interpolate in [false, true] {
            assert_eq!(
                bits64(live::sample_exact(&plane, within, q, interpolate)),
                bits64(sampling_radial_oracle::sample_exact(
                    &|i| plane[i],
                    within,
                    q,
                    interpolate
                )),
                "{q:?}, {interpolate}"
            );
        }
    }
}

#[test]
fn a_motion_plane_matches() {
    let mut random = Random(326);
    for _ in 0..300 {
        let size = size(&mut random, 40);
        let plane = plane(&mut random, size);
        let visible = visible(&mut random);
        let angle = match random.below(3) {
            0 => random.below(9) as f64 * 45.0 - 180.0,
            _ => f64::from(random.unit()) * 720.0 - 360.0,
        };
        let distance = 1 + random.below(60) as u32;
        let case = format!("{distance} at {angle} over {size:?}, {visible:?}");
        same_run(
            &mut random,
            &case,
            |job| live::motion_plane(&plane, size, angle, distance, visible, job).map(plane_bits),
            |job| {
                let (range, read) = (range(visible), |i: usize| plane[i]);
                sampling_motion_oracle::motion_plane(read, size, angle, distance, &range, job)
                    .map(plane_bits)
            },
        );
    }
}

#[test]
fn an_offset_plane_matches() {
    let mut random = Random(327);
    for _ in 0..2_500 {
        let size = size(&mut random, 50);
        let plane = plane(&mut random, size);
        let mut by = || match random.below(8) {
            0 => 268_435_456 - random.below(9) as i64,
            1 => -268_435_456 + random.below(9) as i64,
            _ => random.below(160) as i64 - 80,
        };
        let by = (by(), by());
        let (edge, fill) = (random.below(4) as u8, random.component());
        let within = frame(&mut random, size);
        let case = format!("{by:?} edge {edge} within {within:?} over {size:?}");
        // A move keeps every bit of a sample.
        let raw = |plane: Vec<[f32; 4]>| plane.into_iter().map(|p| p.map(f32::to_bits));
        same_run(
            &mut random,
            &case,
            |job| {
                let out = live::offset_plane(&plane, size, by, (edge, fill), within, job)?;
                Ok(raw(out).collect::<Vec<_>>())
            },
            |job| {
                let edge = match edge {
                    0 => OffsetEdge::Transparent,
                    1 => OffsetEdge::Fill(fill),
                    2 => OffsetEdge::Repeat,
                    _ => OffsetEdge::Wrap,
                };
                let (within, read) = (framed(within), |i: usize| plane[i]);
                let out = sampling_offset_oracle::offset_plane(
                    read, size, by.0, by.1, edge, within, job,
                )?;
                Ok(raw(out).collect::<Vec<_>>())
            },
        );
    }
}

/// The oracle's own consistency: its range's floor is the constant the geometry shares.
#[test]
fn the_extended_floor_is_the_geometry_s() {
    let extended = live::alpha_floor(Some(([0.0; 3], [1.0; 3])));
    assert_eq!(extended, f64::from(sampling_oracle::EXTENDED_ALPHA_FLOOR));
}
