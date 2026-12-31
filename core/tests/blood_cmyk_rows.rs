//! A styled CMYK record's row in `blood/cmyk_style_row.blood`, with the landings of `blood/style_composite.blood`, against
//! the Rust they replaced (`common/cmyk_style_row_oracle.rs`, `common/style_composite_landing_oracle.rs`), bit for bit:
//! every effect on ink under every blend mode at 8 and 16 bits, and every path a record takes.

use std::sync::Arc;

use doctored_core::blood::probe::blend::BlendMode;
use doctored_core::blood::probe::brush::{ink_level, InkSampler};
use doctored_core::blood::probe_effects::{self as live, Drawn, Ink, Op, Over, Record};
use doctored_core::blood::probe_styles::{Field, Sampler};
use doctored_core::style::{BlendIf, BlendIfChannel, BlendIfRange, EffectKind, Knockout};
use serde_json::{json, Map, Value};

use crate::cmyk_composite_oracle::over_mode;
use crate::cmyk_style_row_oracle::{self as rows, InkColor, InkTone, Kernel, StyledInk};
use crate::effect_inputs::{effect, modes, oracle_of, over, rendered, scene, DEPTHS, KINDS};
use crate::job_oracle::{Job, JobContext};
use crate::random_bits::{bit, bits, Random, EDGES};
use crate::style_composite_landing_oracle as landing;
use crate::style_gradient_oracle::GradientSampler;
use crate::style_inputs::{coverage, fill, share};
use crate::style_shape_oracle::{Contribution, Part, Placement, PlaneColor};

type Pixel = Option<([f32; 4], f32, f32)>;

/// A clip member's ink and alpha at each sample of the row.
type Member = Vec<([f32; 4], f32)>;

const KIND: [EffectKind; KINDS] = EffectKind::ALL;

/// An ink a document holds, or now and then one it does not.
fn ink<const N: usize>(random: &mut Random, odd: bool) -> [f32; N] {
    std::array::from_fn(|_| match random.below(8) {
        0 if odd => random.component(),
        0 | 1 => [0.0, 1.0][random.below(2)],
        2..=4 => random.below(256) as f32 / 255.0,
        5 => random.below(65536) as f32 / 65535.0,
        _ => random.unit(),
    })
}

fn row(random: &mut Random, n: usize, odd: bool) -> Vec<[f32; 5]> {
    let clear = random.below(3) == 0;
    (0..n)
        .map(|_| match random.below(5) {
            0 if clear => [0.0; 5],
            1 => {
                let mut p: [f32; 5] = ink(random, odd);
                p[4] = 1.0;
                p
            }
            _ => ink(random, odd),
        })
        .collect()
}

fn row_bits(row: &[[f32; 5]]) -> Vec<[u32; 5]> {
    row.iter().map(|p| bits(*p)).collect()
}

/// A contribution's colour in both forms.
fn ink_color<'a>(
    random: &mut Random,
    c: &Contribution,
    samplers: &'a [(Sampler, GradientSampler)],
) -> (Ink<'a>, InkColor) {
    let kind = match &c.color {
        PlaneColor::Gradient(_) => 1,
        PlaneColor::Pattern(_) => 2,
        PlaneColor::Solid => random.below(3),
    };
    if kind == 1 && !samplers.is_empty() {
        let (sampler, oracle) = &samplers[random.below(samplers.len())];
        let stops: Vec<[f32; 4]> = (0..oracle.fill.stops.len())
            .map(|_| ink(random, false))
            .collect();
        return (
            Ink::Gradient(sampler, stops.clone()),
            InkColor::Gradient(oracle.clone(), stops),
        );
    }
    if kind == 2 {
        let (w, h) = (1 + random.below(9) as u32, 1 + random.below(9) as u32);
        let texels = (0..w * h)
            .map(|_| {
                let p: [f32; 5] = ink(random, false);
                [p[0] * p[4], p[1] * p[4], p[2] * p[4], p[3] * p[4], p[4]]
            })
            .collect();
        let angle = [0.0, 30.0][random.below(2)];
        let level = Arc::new(ink_level(
            texels,
            w,
            h,
            1.0 / (1.0 + random.below(3) as f64),
            angle,
        ));
        let origin = (
            random.below(20) as f64 - 10.0,
            f64::from(random.unit()) * 9.0,
        );
        let oracle = rows::InkSampler {
            level: level.clone(),
            origin,
        };
        return (
            Ink::Pattern(InkSampler { level, origin }),
            InkColor::Pattern(oracle),
        );
    }
    let solid = ink(random, false);
    (Ink::Solid(solid), InkColor::Solid(solid))
}

/// Gradients over a shape, some reading a field of their own.
fn samplers(random: &mut Random, over: &Over) -> Vec<(Sampler, GradientSampler)> {
    (0..3)
        .map(|_| {
            let of = fill(random, 5);
            let area = (
                random.unit() * 20.0 - 10.0,
                random.unit() * 20.0 - 10.0,
                1.0 + random.below(50) as f32,
                1.0 + random.below(50) as f32,
            );
            let divisor = [255.0, 65535.0][random.below(2)];
            let field = (random.below(2) == 0).then(|| Field {
                origin: over.origin,
                size: over.size,
                t: over.coverage.iter().map(|_| random.next() as u16).collect(),
            });
            let mut oracle = GradientSampler::new(&of, area.0, area.1, area.2, area.3)
                .with_dither_divisor(divisor);
            if let Some(field) = &field {
                oracle = oracle.with_burst(Arc::new(crate::style_gradient_oracle::BurstField {
                    origin: field.origin,
                    w: field.size.0,
                    h: field.size.1,
                    t: Arc::from(field.t.as_slice()),
                }));
            }
            let live = Sampler::new(&of, area, divisor, false, field.as_ref());
            (live, oracle)
        })
        .collect()
}

fn blend_if(random: &mut Random) -> Option<BlendIf> {
    if random.below(2) == 0 {
        return None;
    }
    let channels = [
        BlendIfChannel::Gray,
        BlendIfChannel::Cyan,
        BlendIfChannel::Magenta,
        BlendIfChannel::Yellow,
        BlendIfChannel::Black,
    ];
    let ramp = |random: &mut Random| {
        let mut ramp: [u8; 4] = std::array::from_fn(|_| random.next() as u8);
        ramp.sort_unstable();
        [ramp, [0, 0, 255, 255]][random.below(2)]
    };
    let mut ranges: Vec<BlendIfRange> = Vec::new();
    for channel in channels {
        if random.below(2) == 0 {
            ranges.push(BlendIfRange {
                channel,
                this_layer: ramp(random),
                underlying: ramp(random),
            });
        }
    }
    let (first, rest) = ranges.split_first()?;
    BlendIf::from_ranges(*first, rest).ok()
}

/// Adjustments of each kind a styled record may be: native ones, and one an RGB kernel runs.
fn ops() -> Vec<Op> {
    let of = |op: &str, params: Value| {
        let params: Map<String, Value> = params.as_object().cloned().unwrap_or_default();
        Op::parse(op, &params).expect("the op parses")
    };
    vec![
        of("levels", json!({"gamma": 1.7, "k": {"black": 0.1}})),
        of("curves", json!({"cmyk": [[0, 20], [128, 90], [255, 255]]})),
        of(
            "curves",
            json!({"c_map": (0..256).map(|i| 255 - i).collect::<Vec<i32>>()}),
        ),
        of("hue_saturation", json!({"hue": 40.0, "saturation": 0.3})),
        of("threshold", json!({"level": 0.4})),
        of("invert", json!({})),
    ]
}

/// What a record is made of.
struct Setup<'a> {
    over: Option<&'a Over>,
    contributions: Vec<Contribution>,
    mode: BlendMode,
    depth: u32,
    odd: bool,
}

/// A record over one row, both ways: its pixels, its backdrop, its members and its settings at random.
fn same_row(random: &mut Random, case: &str, setup: Setup<'_>, ops: &[Op]) -> bool {
    let Setup {
        over,
        contributions,
        mode,
        depth,
        odd,
    } = setup;
    let owned = over.map(|over| samplers(random, over)).unwrap_or_default();
    let mut listed = Vec::new();
    let (mut below, mut interior) = ((Vec::new(), Vec::new()), (Vec::new(), Vec::new()));
    for (i, mut c) in contributions.into_iter().enumerate() {
        c.instance = (i % 2) as u8;
        let (ink, color) = ink_color(random, &c, &owned);
        listed.push((
            Drawn {
                kind: c.kind,
                below: c.placement == Placement::Below,
                instance: c.instance,
                coverage: c.coverage.clone(),
                blend: c.blend,
                opacity: c.opacity,
                shift: c.shift,
                knocked_out: c.knocked_out_by_shape,
            },
            ink,
        ));
        let list = match c.placement {
            Placement::Below => &mut below,
            Placement::Interior => &mut interior,
        };
        list.0.push(c);
        list.1.push(color);
    }
    let size = over.map_or((30, 30), |over| over.size);
    let n = 1 + random.below(size.0 as usize + 12);
    let step = [1, 1, 1, 2, 3][random.below(5)];
    let origin = (random.below(40) as i32 - 20, random.below(40) as i32 - 20);
    let place = over.map_or((0, 0), |over| over.origin);
    let y = i64::from(origin.1) + place.1 + random.below(size.1 as usize + 4) as i64 - 2;
    let x0 = i64::from(origin.0) + place.0 + random.below(16) as i64 - 8;
    let pixels: Vec<Pixel> = (0..n)
        .map(|_| {
            (random.below(7) != 0).then(|| {
                let alpha = ink::<1>(random, odd)[0];
                let mask = [1.0, share(random)][random.below(2)];
                (ink(random, odd), alpha, mask)
            })
        })
        .collect();
    let pixel = |x: i64, _: i64| -> Pixel {
        let k = (x - x0).div_euclid(step);
        usize::try_from(k)
            .ok()
            .and_then(|k| pixels.get(k).copied().flatten())
    };
    let sanitized = |v: f32| {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            1.0
        }
    };
    let opacity = [1.0, sanitized(share(random))][random.below(2)];
    let of_fill = [1.0, sanitized(share(random))][random.below(2)];
    let occluding = [of_fill, 0.0, 1.0][random.below(3)];
    let knockout = [
        Knockout::None,
        Knockout::None,
        Knockout::Shallow,
        Knockout::Deep,
    ][random.below(4)];
    let grouped =
        random.below(3) == 0 && interior.0.iter().any(|c| rows::is_grouped_interior(c.kind));
    let tone = (random.below(3) == 0).then(|| &ops[random.below(ops.len())]);
    let code_max = if depth == 8 { 255.0 } else { 65535.0 };
    let blend_if = blend_if(random);
    let count = random.below(4);
    let members: Option<Vec<Member>> = (random.below(3) == 0).then(|| {
        (0..count)
            .map(|_| {
                (0..n)
                    .map(|_| (ink(random, odd), ink::<1>(random, odd)[0]))
                    .collect()
            })
            .collect()
    });
    let render = |i: usize, unit: &mut [[f32; 5]]| {
        let Some(member) = members.as_ref().map(|all| &all[i]) else {
            return;
        };
        for (k, (px, (ink, alpha))) in unit.iter_mut().zip(member).enumerate() {
            over_mode(px, *ink, *alpha, BlendMode::Multiply, (k as i64, y));
        }
    };
    let b0 = (random.below(3) != 0).then(|| {
        let short = n - random.below(2) * random.below(n);
        row(random, short, odd)
    });
    let acc = row(random, n, odd);
    let case = format!(
        "{case}: {n} from {x0} by {step} on {y}, {mode:?} at {depth} bits, fill {of_fill}, \
         {opacity}, {knockout:?}, grouped {grouped}, toned {}, members {:?}, {blend_if:?}",
        tone.is_some(),
        members.as_ref().map(Vec::len)
    );

    let mut got = acc.clone();
    let record = Record {
        planes: over.map(|over| (over, listed)),
        fill: of_fill,
        occluding_fill: occluding,
        opacity,
        mode,
        blend_if,
        knockout,
        grouped,
        code_max,
        tone: tone.map(|op| (op, depth)),
    };
    let mut live_render = render;
    let live_members: live::Members<'_> = members.as_ref().map(|all| {
        (
            all.len(),
            &mut live_render as &mut dyn FnMut(usize, &mut [[f32; 5]]),
        )
    });
    let along = (y, x0, step);
    live::styled_row(
        &mut got,
        b0.as_deref(),
        along,
        origin,
        &record,
        &pixel,
        live_members,
    );

    // The oracle's tone is the live op, which `blood_cmyk_ops.rs` holds to its own Rust.
    let same = |params: &Op| -> Box<dyn Fn([f32; 4], u32) -> [f32; 4]> {
        let at = ops
            .iter()
            .position(|op| std::ptr::eq(op, params))
            .unwrap_or(0);
        let copy = self::ops().swap_remove(at);
        Box::new(move |ink, bits| copy.apply(ink, bits))
    };
    let styled = StyledInk {
        planes: over.map(|over| rows::RenderedEffects {
            shape: oracle_of(over, &scene(&mut Random(0))).0,
            below: below.0,
            interior: interior.0,
        }),
        below: below.1,
        interior: interior.1,
        fill: of_fill,
        occluding_fill: occluding,
        opacity,
        mode,
        blend_if,
        knockout,
        grouped,
        code_max,
        tone: tone.map(|op| InkTone {
            kernel: Kernel(same(op)),
            depth_bits: depth,
        }),
    };
    let mut want = acc.clone();
    let mut oracle_render = render;
    let oracle_members: rows::MembersRow<'_> = members.as_ref().map(|all| {
        (
            all.len(),
            &mut oracle_render as &mut dyn FnMut(usize, &mut [[f32; 5]]),
        )
    });
    rows::composite_styled_row(
        &mut want,
        b0.as_deref(),
        y,
        x0,
        step,
        origin,
        &styled,
        &pixel,
        oracle_members,
        &mut Vec::new(),
    );
    let (got, want) = (row_bits(&got), row_bits(&want));
    if let Some(k) = (0..n).find(|&k| got[k] != want[k]) {
        panic!("{case}, sample {k}: {:?} for {:?}", got[k], want[k]);
    }
    want != row_bits(&acc)
}

/// Every effect's own planes on ink, under every blend mode at both depths a CMYK document has.
#[test]
fn every_effect_on_ink_matches() {
    let mut random = Random(3500);
    let (all, ops) = (modes().collect::<Vec<_>>(), ops());
    let mut moved = 0;
    for round in 0..KINDS * all.len() * 60 {
        let (kind, mode) = (round % KINDS, all[round / KINDS % all.len()]);
        let depth = [8, 16][round / (KINDS * all.len()) % 2];
        let shape = over(&mut random, 24, DEPTHS[round % 2]);
        let scene = scene(&mut random);
        let mut contributions = Vec::new();
        for _ in 0..1 + random.below(2) {
            let made = effect(&mut random, kind, mode);
            let job = Job::default();
            let planes = rendered(&made, &shape, &scene, JobContext::new(&job));
            contributions.extend(planes.unwrap_or_default());
        }
        let setup = Setup {
            over: Some(&shape),
            contributions,
            mode: [mode, BlendMode::Normal, all[random.below(all.len())]][random.below(3)],
            depth,
            odd: false,
        };
        moved += usize::from(same_row(&mut random, &format!("{round}"), setup, &ops));
    }
    assert!(moved > 9000, "{moved}");
}

/// Contributions of any kind and coverage, stacked in any order, and records with none; with inks no document holds.
#[test]
fn any_record_matches() {
    let mut random = Random(3501);
    let (all, ops) = (modes().collect::<Vec<_>>(), ops());
    let mut moved = 0;
    for round in 0..60_000 {
        let shape = over(&mut random, 20, 8);
        let contributions = (0..random.below(5))
            .map(|_| {
                let below = random.below(2) == 0;
                let kind = KIND[random.below(KINDS)];
                let mut plane = coverage(&mut random, shape.size);
                // An inside band never passes the shape it is part of.
                if kind == EffectKind::Stroke && !below {
                    for (v, &s) in plane.iter_mut().zip(&shape.coverage) {
                        *v = (*v).min(s);
                    }
                }
                if random.below(40) == 0 {
                    plane.pop();
                }
                Contribution {
                    kind,
                    part: Part::Main,
                    coverage: plane,
                    color: PlaneColor::Solid,
                    blend: all[random.below(all.len())],
                    opacity: share(&mut random),
                    placement: [Placement::Interior, Placement::Below][usize::from(below)],
                    shift: if below && random.below(2) == 0 {
                        (random.below(30) as i32 - 15, random.below(30) as i32 - 15)
                    } else {
                        (0, 0)
                    },
                    knocked_out_by_shape: below && random.below(2) == 0,
                    instance: 0,
                }
            })
            .collect();
        let setup = Setup {
            over: (random.below(5) != 0).then_some(&shape),
            contributions,
            mode: all[round % all.len()],
            depth: [8, 16][random.below(2)],
            odd: round % 3 == 0,
        };
        let setup = Setup {
            contributions: match setup.over {
                Some(_) => setup.contributions,
                None => Vec::new(),
            },
            ..setup
        };
        moved += usize::from(same_row(&mut random, &format!("{round}"), setup, &ops));
    }
    assert!(moved > 40_000, "{moved}");
}

/// Every pair of a shape's and a plane's byte through both rules of where a contribution lands.
#[test]
fn a_contributions_alpha_matches() {
    let mut random = Random(3502);
    let shape = Over {
        layer: (256, 256),
        size: (256, 256),
        origin: (0, 0),
        coverage: (0..=255u8).flat_map(|s| [s; 256]).collect(),
        bounds: None,
    };
    let plane: Vec<u8> = (0..256).flat_map(|_| 0..=255u8).collect();
    let numbers = |random: &mut Random| match random.below(4) {
        0 => EDGES[random.below(EDGES.len())],
        1 => 1.0,
        _ => random.unit(),
    };
    for round in 0..240 {
        let c = Drawn {
            kind: KIND[round % KINDS],
            below: (round / KINDS).is_multiple_of(2),
            instance: 0,
            coverage: plane.clone(),
            blend: BlendMode::Normal,
            opacity: 1.0,
            shift: match random.below(3) {
                0 => (0, 0),
                _ => (random.below(40) as i32 - 20, random.below(40) as i32 - 20),
            },
            knocked_out: (round / 40).is_multiple_of(2),
        };
        let oracle = Contribution {
            kind: c.kind,
            part: Part::Main,
            coverage: c.coverage.clone(),
            color: PlaneColor::Solid,
            blend: c.blend,
            opacity: 1.0,
            placement: [Placement::Interior, Placement::Below][usize::from(c.below)],
            shift: c.shift,
            knocked_out_by_shape: c.knocked_out,
            instance: 0,
        };
        let of = oracle_of(&shape, &scene(&mut random)).0;
        let (scale, fill) = (numbers(&mut random), numbers(&mut random));
        // One place in seven of each plane, another seventh each round.
        let places: Vec<(i64, i64)> = (round % 7..65536)
            .step_by(7)
            .map(|i| ((i % 256) as i64, (i / 256) as i64))
            .collect();
        let got = live::landings(&shape, &c, &places, scale, fill);
        for (&at, got) in places.iter().zip(got) {
            let want = [
                landing::contribution_alpha(&of, &oracle, at, scale, fill),
                landing::band_ink_alpha(&of, Some(&oracle), at, scale, fill),
                landing::band_ink_alpha(&of, None, at, scale, fill),
            ];
            assert_eq!(
                got.map(bit),
                want.map(bit),
                "{:?} below {} at {at:?}, {scale:?}, {fill:?}",
                c.kind,
                c.below
            );
        }
    }
}
