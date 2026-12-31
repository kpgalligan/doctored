//! The layer styles' colour kernels in `blood/` against the Rust they replaced (`common/<module>_oracle.rs`), bit for
//! bit: the gradient, a glow's ramp, the Shape Burst, Blend If and the shadow inside the layer, with checkpoints and cancels.

use std::sync::Arc;

use doctored_core::blood::probe::blend::{blend_kind, BlendMode};
use doctored_core::blood::probe_styles::{self as live, Field, Glow, Placed, Sampler};
use doctored_core::style::{
    BlendIf, BlendIfChannel, BlendIfRange, GradientFill, StrokePosition, MAX_EXTRA_RANGES,
};

use crate::blend_oracle;
use crate::kernel_parity::{same_run, size};
use crate::random_bits::{bit, bits, Random, EDGES};
use crate::style_inputs::{coverage, fill, origin, px, share, GRADIENT_STYLES};
use crate::{
    style_blend_if_oracle as weights, style_glow_gradient_oracle as glow,
    style_gradient_oracle as gradient, style_inside_layer_oracle as inside,
    style_stroke_fill_oracle as burst,
};

/// A box's corner or side, or a place in it.
fn length(random: &mut Random) -> f32 {
    match random.below(10) {
        0 => EDGES[random.below(EDGES.len())],
        1..=6 => random.below(600) as f32 - 100.0,
        7 => random.below(1200) as f32 / 2.0,
        _ => random.unit() * 900.0 - 100.0,
    }
}

fn field(random: &mut Random) -> Field {
    let size = size(random, 12);
    Field {
        origin: (random.below(9) as i64 - 6, random.below(9) as i64 - 6),
        size,
        t: (0..size.0 * size.1).map(|_| random.next() as u16).collect(),
    }
}

/// Stop colours in the caller's unit, which are the document's to choose.
fn colors(random: &mut Random, fill: &GradientFill) -> Vec<[f32; 4]> {
    let odd = random.below(8) == 0;
    fill.stops
        .iter()
        .map(|_| match odd {
            true => random.components(),
            false => std::array::from_fn(|_| random.unit()),
        })
        .collect()
}

/// A place on a ramp: any, a stop's or beside it, or an edge.
fn place(random: &mut Random, fill: &GradientFill) -> f32 {
    match random.below(6) {
        0 => EDGES[random.below(EDGES.len())],
        1 if !fill.stops.is_empty() => {
            let at = fill.stops[random.below(fill.stops.len())].position;
            [at.next_down(), at, at.next_up()][random.below(3)]
        }
        _ => random.unit() * 1.1 - 0.05,
    }
}

fn shade<const N: usize>((color, opacity): ([f32; N], f32)) -> ([u32; N], u32) {
    (bits(color), bit(opacity))
}

#[test]
fn a_gradients_place_and_colour_match() {
    let mut random = Random(3200);
    let mut inner = [0; 6];
    for round in 0..150_000 {
        let fill = fill(&mut random, [3, 3, 12][round % 3]);
        let area = [(); 4].map(|()| length(&mut random));
        let area = (area[0], area[1], area[2], area[3]);
        let divisor = [255.0, 65535.0][random.below(2)];
        let bracketed = random.below(3) == 0;
        let attached = (random.below(5) == 0).then(|| field(&mut random));
        let got = Sampler::new(&fill, area, divisor, bracketed, attached.as_ref());
        let mut want = gradient::GradientSampler::new(&fill, area.0, area.1, area.2, area.3)
            .with_dither_divisor(divisor);
        if bracketed {
            want = want.with_classic_bound(gradient::fill_bound(fill.style));
        }
        if let Some(field) = &attached {
            want = want.with_burst(Arc::new(gradient::BurstField {
                origin: field.origin,
                w: field.size.0,
                h: field.size.1,
                t: Arc::from(field.t.as_slice()),
            }));
        }
        let colors = colors(&mut random, &fill);
        let case = || format!("{fill:?} over {area:?} / {divisor}, {bracketed}, {attached:?}");
        for _ in 0..12 {
            let at = match random.below(3) {
                0 => (length(&mut random), length(&mut random)),
                1 => (
                    random.below(20) as f32 - 8.0 + 0.5,
                    random.below(20) as f32 - 8.0 + 0.5,
                ),
                _ => (
                    area.0 + random.below(200) as f32 + 0.5,
                    area.1 + random.below(200) as f32 + 0.5,
                ),
            };
            let t = want.t(at.0, at.1);
            assert_eq!(bit(got.t(at.0, at.1)), bit(t), "{at:?} of {}", case());
            inner[fill.style as usize] += usize::from(t > 0.0 && t < 1.0);
            for t in [t, place(&mut random, &fill)] {
                assert_eq!(
                    shade(got.color::<4>(t, &colors)),
                    shade(want.color_with(t, |i| colors[i])),
                    "{t:?} of {}, {colors:?}",
                    case()
                );
                let three = |i: usize| [colors[i][0], colors[i][1], colors[i][2]];
                assert_eq!(
                    shade(got.color::<3>(t, &colors)),
                    shade(want.color_with(t, three)),
                    "{t:?} of {}, three of {colors:?}",
                    case()
                );
            }
        }
    }
    assert!(inner.iter().all(|&n| n > 5_000), "{inner:?}");
}

#[test]
fn a_linear_ramp_matches() {
    let mut random = Random(3201);
    for style in GRADIENT_STYLES {
        let bracket =
            gradient::fill_bound(style) == crate::gradient_field_oracle::ClassicBound::Bracket;
        assert_eq!(live::fill_bracket(style), bracket, "{style:?}");
    }
    for _ in 0..200_000 {
        let fill = fill(&mut random, 12);
        let (t, colors) = (place(&mut random, &fill), colors(&mut random, &fill));
        assert_eq!(
            shade(live::gradient_color::<4>(&fill, t, &colors)),
            shade(gradient::gradient_color_with(&fill, t, |i| colors[i])),
            "{t:?} of {fill:?}, {colors:?}"
        );
        assert_eq!(
            shade(live::gradient_color::<0>(&fill, t, &colors)),
            shade(gradient::gradient_color_with(&fill, t, |_| [])),
            "{t:?} of {fill:?}"
        );
        assert_eq!(
            shade(live::authored_color(&fill, t)),
            shade(gradient::gradient_color(&fill, t)),
            "{t:?} of {fill:?}"
        );
    }
}

const POSITIONS: [StrokePosition; 3] = [
    StrokePosition::Outside,
    StrokePosition::Inside,
    StrokePosition::Center,
];

#[test]
fn a_gradients_box_matches() {
    let mut random = Random(3202);
    let four = |b: (f32, f32, f32, f32)| bits([b.0, b.1, b.2, b.3]);
    for _ in 0..200_000 {
        let fill = fill(&mut random, 1);
        let wide = random.below(4) == 0;
        let mut whole = || match wide {
            true => (random.next() >> 34) as i64 - (1 << 29),
            false => random.below(300) as i64 - 100,
        };
        let (x, y) = (whole(), whole());
        let bounds = (x, y, x + whole().abs(), y + whole().abs());
        let mut side = || whole().unsigned_abs() as u32;
        let (layer, canvas) = ((side(), side()), (side(), side()));
        let offset = (whole() as i32, whole() as i32);
        let offset = [offset, (0, 0)][random.below(2)];
        let bounds = [None, Some(bounds)][random.below(2)];
        let placed = Placed {
            bounds,
            layer,
            canvas,
            offset,
        };
        let (position, size) = (POSITIONS[random.below(3)], px(&mut random, 60.0));
        let shape = gradient::Shape {
            lw: layer.0,
            lh: layer.1,
            bounds,
        };
        let context = gradient::RenderContext {
            canvas,
            layer_offset: offset,
        };
        let want = [
            gradient::gradient_box(&fill, &shape, &context),
            burst::stroke_box(&fill, (position, size), &shape, &context),
        ];
        assert_eq!(
            live::gradient_boxes(&fill, placed, position, size).map(four),
            want.map(four),
            "{placed:?}, {position:?} at {size:?}, aligned {}",
            fill.align_with_layer
        );
    }
}

#[test]
fn a_glows_place_matches() {
    let mut random = Random(3203);
    for _ in 0..8_000 {
        let fill = fill(&mut random, 6);
        let (jitter, stream, at) = (
            share(&mut random),
            random.below(9) as u64,
            origin(&mut random),
        );
        for v in 0..=255 {
            let mut draw = crate::rng_oracle::SplitMix64::at(
                glow::GLOW_JITTER_SEED,
                at.0 as u64,
                at.1 as u64,
                stream,
            );
            let t = glow::glow_t(v, jitter, &mut draw);
            let got = live::glow_t(&fill, v, jitter, stream, at);
            assert_eq!(
                (bit(got.0), bit(got.1)),
                (bit(t), bit(glow::smooth_t(&fill, t))),
                "{v} by {jitter:?} at {at:?}, {fill:?}"
            );
        }
    }
}

#[test]
fn a_glows_ramp_matches() {
    let mut random = Random(3204);
    for round in 0..900 {
        let (w, h) = size(&mut random, 70);
        let fill = fill(&mut random, 6);
        let planes = [(); 3].map(|()| coverage(&mut random, (w, h)));
        let shorter = &planes[1][..random.below(planes[1].len() + 1)];
        let cap_plane = [None, Some(&planes[2][..]), Some(shorter)][random.below(3)];
        let k = [8.25 / 2.0, 8.25, f64::from(random.unit())][random.below(3)];
        let glow = Glow {
            plane: &planes[0],
            source: [None, Some(&planes[1][..]), Some(shorter)][random.below(3)],
            w: if random.below(40) == 0 { 0 } else { w },
            origin: origin(&mut random),
            jitter: share(&mut random),
            stream: random.below(9) as u64,
            cap: [None, Some((k, cap_plane))][random.below(2)],
        };
        same_run(
            &mut random,
            &format!("{round}: {w} x {h}, {fill:?} by {:?}", glow.jitter),
            |control| live::glow_ramp(&fill, glow, control),
            |job| {
                let mut plane = glow.plane.to_vec();
                let cap = glow.cap.map(|(k, plane)| glow_cap(k, plane));
                let field = glow::ramp_field_with_job(
                    &mut plane,
                    glow.source,
                    glow.w,
                    glow.origin,
                    &fill,
                    glow.jitter,
                    glow.stream,
                    cap,
                    job,
                )?;
                Ok((plane, field))
            },
        );
    }
}

fn glow_cap(k: f64, plane: Option<&[u8]>) -> glow::GlowCap<'_> {
    glow::GlowCap { k, plane }
}

#[test]
fn a_shape_burst_matches() {
    let mut random = Random(3205);
    for round in 0..600 {
        let (w, h) = size(&mut random, 60);
        let mut plane = coverage(&mut random, (w, h));
        if random.below(20) == 0 {
            plane.pop();
        }
        let (position, size) = (POSITIONS[round % 3], px(&mut random, 40.0));
        same_run(
            &mut random,
            &format!("{round}: {w} x {h}, {position:?} at {size:?}"),
            |control| live::burst_t(&plane, (w, h), position, size, control),
            |job| burst::burst_t(&plane, w, h, position, size, 1.0, job),
        );
    }
    // The law before it is a code, as the replaced closure had it.
    let law = |position, size: f32, d: f32, inside: bool| {
        let d = d.clamp(0.0, size + 1.0);
        match position {
            StrokePosition::Outside => 1.0 - d / (size + 1.0),
            StrokePosition::Inside => d / (size + 1.0),
            StrokePosition::Center if inside => (d + size / 2.0) / (size + 2.0),
            StrokePosition::Center => (size / 2.0 + 1.0 - d) / (size + 2.0),
        }
    };
    for _ in 0..500_000 {
        // A stroke of no size, or of one no number is, is refused before the law.
        let size = px(&mut random, 250.0).abs();
        if !size.is_finite() || size <= 0.0 {
            continue;
        }
        let d = match random.below(8) {
            0 => EDGES[random.below(EDGES.len())],
            _ => random.below(200) as f32 + random.below(200) as f32 * std::f32::consts::SQRT_2,
        };
        let (position, inside) = (POSITIONS[random.below(3)], random.below(2) == 0);
        assert_eq!(
            bit(live::burst_law(position, size, d, inside)),
            bit(law(position, size, d, inside)),
            "{d:?} of {size:?}, {position:?}, inside {inside}"
        );
    }
}

const CHANNELS: [BlendIfChannel; 8] = [
    BlendIfChannel::Gray,
    BlendIfChannel::Red,
    BlendIfChannel::Green,
    BlendIfChannel::Blue,
    BlendIfChannel::Cyan,
    BlendIfChannel::Magenta,
    BlendIfChannel::Yellow,
    BlendIfChannel::Black,
];

/// A ramp: full, ordered with its handles joined or split, or in any order.
fn ramp(random: &mut Random) -> [u8; 4] {
    let mut knees = [(); 4].map(|()| random.next() as u8);
    match random.below(8) {
        0 => return [0, 0, 255, 255],
        1 => return knees,
        2 => knees[1] = knees[0],
        3 => knees[3] = knees[2],
        _ => {}
    }
    knees.sort_unstable();
    knees
}

fn blend_if(random: &mut Random) -> BlendIf {
    let mut range = || BlendIfRange {
        channel: CHANNELS[random.below(8)],
        this_layer: ramp(random),
        underlying: ramp(random),
    };
    let first = range();
    let mut out = BlendIf::single(first.channel, first.this_layer, first.underlying);
    let rest = [(); MAX_EXTRA_RANGES].map(|()| range());
    let count = [0, 0, 1, 2, 7][random.below(5)];
    for (slot, range) in out.extra.iter_mut().zip(rest).take(count) {
        *slot = Some(range);
    }
    out
}

#[test]
fn a_blend_if_weight_matches() {
    let mut random = Random(3206);
    let mut partial = 0;
    for _ in 0..1_500_000 {
        let of = blend_if(&mut random);
        let (source, under): ([f32; 4], [f32; 4]) = (random.components(), random.components());
        let rgb = [source[0], source[1], source[2]];
        let backdrop = [under[0], under[1], under[2]];
        let want = [
            weights::source_weight(&of, rgb, under),
            weights::source_weight_16(&of, rgb, backdrop),
            weights::source_weight_float(&of, rgb, backdrop),
        ];
        partial += usize::from(want[0] > 0.0 && want[0] < 1.0);
        assert_eq!(
            bits(live::blend_if(&of, rgb, under)),
            bits(want),
            "{of:?} of {rgb:?} over {under:?}"
        );
        for code_max in [255.0, 65535.0] {
            assert_eq!(
                bit(live::blend_if_ink(&of, source, under, code_max)),
                bit(weights::source_weight_ink(&of, source, under, code_max)),
                "{of:?} of ink {source:?} over {under:?}, {code_max}"
            );
        }
    }
    assert!(partial > 100_000, "{partial}");
}

#[test]
fn a_blend_if_ramp_matches() {
    let mut random = Random(3207);
    for _ in 0..3_000 {
        let knees = ramp(&mut random).map(f32::from);
        let wide = knees.map(|k| k * 257.0);
        let shifted = [
            knees[0] - 0.5,
            knees[1] - 0.5,
            knees[2] + 0.5,
            knees[3] + 0.5,
        ];
        for v in (0..=255).map(|v| v as f32).chain(EDGES) {
            let wide_v = random.next() as u16;
            for (v, knees) in [(v, knees), (v, shifted), (f32::from(wide_v), wide)] {
                assert_eq!(
                    bit(live::blend_if_ramp(v, knees)),
                    bit(weights::ramp_weight_at(v, knees)),
                    "{v:?} on {knees:?}"
                );
            }
        }
    }
}

const MODES: std::ops::RangeInclusive<i32> = 0..=27;

#[test]
fn the_weights_on_the_ring_match() {
    let shape: Vec<u8> = (0..=255u8).flat_map(|s| [s; 256]).collect();
    let shadow: Vec<u8> = (0..256).flat_map(|_| 0..=255u8).collect();
    for scale in EDGES.into_iter().chain([0.75, 0.33, 0.1]) {
        let got = live::inside_weights(&shape, &shadow, scale);
        for ((&s, &cov), got) in shape.iter().zip(&shadow).zip(got) {
            let want = inside::inside_layer_weights(s, cov, scale).unwrap_or((0.0, 0.0));
            assert_eq!(
                bits(got),
                bits([want.0, want.1]),
                "{cov} on {s} at {scale:?}"
            );
        }
    }
    for mode in MODES.filter_map(BlendMode::from_c) {
        for adjusted in [false, true] {
            assert_eq!(
                live::inside_applies(mode, adjusted),
                inside::inside_layer_applies(mode, adjusted),
                "{mode:?}"
            );
        }
    }
}

/// `X` and the landing over `N` planes.
fn same_landing<const N: usize>(random: &mut Random) {
    let (t0, now, shadowed): ([f32; N], [f32; N], [f32; N]) = (
        random.components(),
        random.components(),
        random.components(),
    );
    let a = match random.below(10) {
        0 => random.component(),
        _ => (1 + random.below(254)) as f32 / 255.0,
    };
    let clamp = random.below(2) == 0;
    let case = format!("{t0:?}, {now:?}, {shadowed:?} at {a:?}, {clamp}");
    let open = inside::open_inside(t0, now, a, clamp);
    assert_eq!(
        bits(live::open_inside(t0, now, a, clamp)),
        bits(open),
        "{case}"
    );
    assert_eq!(
        bits(live::land_inside(now, open, shadowed, a, clamp)),
        bits(inside::land_inside(now, open, shadowed, a, clamp)),
        "{case}, landed"
    );
}

#[test]
fn a_shadow_inside_the_layer_matches() {
    let mut random = Random(3208);
    for _ in 0..1_000_000 {
        same_landing::<4>(&mut random);
        same_landing::<5>(&mut random);
    }
    for mode in MODES.filter_map(BlendMode::from_c) {
        for _ in 0..60_000 {
            let (t0, now): ([f32; 4], [f32; 4]) = (random.components(), random.components());
            let cs: [f32; 3] = random.components();
            let (s, cov) = (1 + random.below(254) as u8, 1 + random.below(255) as u8);
            let scale = share(&mut random);
            let Some((a, sa)) = inside::inside_layer_weights(s, cov, scale) else {
                unreachable!("{cov} on {s} is on the ring")
            };
            let (clamp, xy) = (random.below(2) == 0, (random.below(64) as i64, -3));
            let mut want = [now];
            let kind = blend_oracle::blend_kind(mode);
            inside::shadow_inside(&mut want, 0, t0, (a, sa), cs, kind, clamp, xy);
            assert_eq!(
                bits(live::shadow_inside(
                    now,
                    t0,
                    [a, sa],
                    cs,
                    blend_kind(mode),
                    clamp,
                    xy
                )),
                bits(want[0]),
                "{mode:?} of {cs:?} over {now:?} on {t0:?}, {a:?} and {sa:?}, {clamp}"
            );
        }
    }
}
