//! The ten layer effects in `blood/style_fx_*.blood` against the Rust they replaced (`common/style_fx_*_oracle.rs`), byte
//! for byte: every plane an effect emits, where it lands and the colours of its gradient or its tile, with checkpoints,
//! reports and cancels. A plane is bytes at every depth, so what a depth changes is the shape it comes from.

use doctored_core::blood::probe_effects::{self as live, Emitted};
use doctored_core::style::{
    BevelEmboss, BevelStyle, BevelTechnique, Effect, GlowSource, InnerGlow, OuterGlow, Satin,
};

use crate::effect_inputs::{effect, emitted, modes, over, rendered, scene, DEPTHS, KINDS};
use crate::kernel_parity::same_run;
use crate::random_bits::{bit, bits, Random, EDGES};
use crate::style_inputs::px;
use crate::{
    style_fx_bevel_emboss_oracle as bevel, style_fx_inner_glow_oracle as inner_glow,
    style_fx_satin_oracle as satin, style_shape_oracle as shapes,
};

/// `effect` over a shape of up to `most` pixels each way, both ways; answers what it emitted.
fn same_effect(
    random: &mut Random,
    case: &str,
    effect: &Effect,
    most: usize,
    depth: u32,
) -> Vec<Emitted> {
    let (over, scene) = (over(random, most, depth), scene(random));
    let mut along = |from: i64, extent: u32| from - 1 + random.below(extent as usize + 2) as i64;
    let places: Vec<(i64, i64)> = (0..12)
        .map(|_| {
            let x = along(over.origin.0, over.size.0);
            (x, along(over.origin.1, over.size.1))
        })
        .collect();
    let case = format!(
        "{case} at {depth} bits, {:?} from {:?}, {scene:?}, {effect:?}",
        over.size, over.origin
    );
    let made = same_run(
        random,
        &case,
        |control| live::render(effect, &over, &scene, &places, control),
        |job| {
            let made = rendered(effect, &over, &scene, job)?;
            Ok(made.iter().map(|c| emitted(c, &places)).collect::<Vec<_>>())
        },
    );
    made.unwrap_or_default()
}

/// `rounds` effects of the `kind`th kind under every blend mode at every depth; answers how many drew something.
fn same_kind(seed: u64, kind: usize, rounds: usize) -> usize {
    let mut random = Random(seed);
    let modes: Vec<_> = modes().collect();
    let mut drawn = 0;
    for round in 0..rounds {
        let made = effect(&mut random, kind, modes[round % modes.len()]);
        let depth = DEPTHS[round / modes.len() % 3];
        let out = same_effect(&mut random, &format!("{round}"), &made, 36, depth);
        drawn += usize::from(out.iter().any(|e| e.coverage.iter().any(|&v| v != 0)));
    }
    drawn
}

macro_rules! kinds {
    ($($name:ident: $kind:literal, $rounds:literal, $least:literal;)*) => {$(
        #[test]
        fn $name() {
            let drawn = same_kind(3400 + $kind, $kind, $rounds);
            assert!(drawn > $least, "{drawn}");
        }
    )*};
}

kinds! {
    a_drop_shadow_matches: 0, 6000, 3000;
    an_outer_glow_matches: 1, 6000, 3000;
    a_stroke_matches: 2, 9000, 4000;
    a_pattern_overlay_matches: 3, 4000, 2500;
    a_gradient_overlay_matches: 4, 4000, 2500;
    a_color_overlay_matches: 5, 2000, 1200;
    a_satin_matches: 6, 6000, 2500;
    an_inner_glow_matches: 7, 6000, 3000;
    an_inner_shadow_matches: 8, 6000, 3000;
    a_bevel_matches: 9, 12000, 5000;
}

/// Choke 100 % alone, whose partial pixels, a thin line of a band, are all its Divide reaches.
#[test]
fn a_fully_choked_inner_glow_matches() {
    let mut random = Random(3425);
    for round in 0..12_000 {
        let glow = Effect::InnerGlow(InnerGlow {
            opacity: 1.0,
            choke: 1.0,
            size: [random.unit() * 6.0, random.below(26) as f32][random.below(2)],
            source: [GlowSource::Edge, GlowSource::Center][round % 2],
            range: [random.unit(), random.below(101) as f32 / 100.0][random.below(2)],
            ..Default::default()
        });
        same_effect(&mut random, &format!("choked {round}"), &glow, 30, 8);
    }
}

#[test]
fn every_effect_matches_at_the_dialogs_largest_size() {
    let mut random = Random(3420);
    let modes: Vec<_> = modes().collect();
    for round in 0..3 * KINDS {
        let mut made = effect(&mut random, round % KINDS, modes[round % modes.len()]);
        let full = [0.0, 0.5, 1.0][round / KINDS];
        match &mut made {
            Effect::DropShadow(fx) => (fx.size, fx.spread, fx.opacity) = (250.0, full, 1.0),
            Effect::InnerShadow(fx) => (fx.size, fx.choke, fx.opacity) = (250.0, full, 1.0),
            Effect::OuterGlow(fx) => (fx.size, fx.spread, fx.opacity) = (250.0, full, 1.0),
            Effect::InnerGlow(fx) => (fx.size, fx.choke, fx.opacity) = (250.0, full, 1.0),
            Effect::Stroke(fx) => (fx.size, fx.opacity) = (250.0, 1.0),
            Effect::Satin(fx) => (fx.size, fx.distance, fx.opacity) = (250.0, 250.0 * full, 1.0),
            Effect::BevelEmboss(fx) => {
                (fx.size, fx.soften, fx.highlight_opacity) = (250.0, 16.0, 1.0);
            }
            _ => {}
        }
        same_effect(&mut random, &format!("largest {round}"), &made, 20, 8);
    }
}

/// A whole 9,000-pixel plane polls inside its runs, and an empty one is refused or left as it was.
#[test]
fn a_large_and_an_empty_plane_match() {
    let mut random = Random(3421);
    let mode = modes().next().expect("a mode");
    for kind in 0..KINDS {
        for _ in 0..3 {
            let made = effect(&mut random, kind, mode);
            same_effect(&mut random, "large", &made, 110, 16);
        }
        for _ in 0..12 {
            let made = effect(&mut random, kind, mode);
            let nothing = live::Over {
                layer: (0, 0),
                size: (0, 0),
                origin: (0, 0),
                coverage: Vec::new(),
                bounds: None,
            };
            let scene = scene(&mut random);
            same_run(
                &mut random,
                &format!("empty, {made:?}"),
                |control| live::render(&made, &nothing, &scene, &[], control),
                |job| {
                    let out = rendered(&made, &nothing, &scene, job)?;
                    Ok(out.iter().map(|c| emitted(c, &[])).collect::<Vec<_>>())
                },
            );
        }
    }
}

#[test]
fn a_law_without_a_plane_is_still_refused() {
    let nothing = live::Over {
        layer: (0, 0),
        size: (0, 0),
        origin: (0, 0),
        coverage: Vec::new(),
        bounds: None,
    };
    let scene = scene(&mut Random(1));
    let glow = |size| {
        Effect::OuterGlow(OuterGlow {
            size,
            opacity: 1.0,
            spread: 0.0,
            ..Default::default()
        })
    };
    let refused = live::render(&glow(5.0), &nothing, &scene, &[], &Default::default());
    assert_eq!(refused, Err("box sum needs a non-empty plane".into()));
}

#[test]
fn an_effects_numbers_match() {
    let mut random = Random(3422);
    let sized = |random: &mut Random| match random.below(4) {
        0 => EDGES[random.below(EDGES.len())],
        1 => f32::from_bits(random.next() as u32),
        _ => px(random, 260.0),
    };
    for _ in 0..400_000 {
        let (size, other) = (sized(&mut random), sized(&mut random));
        let (reach, sigma) = live::satin_numbers(size, other);
        let want = (
            satin::satin_reach(size, other),
            bit(satin::satin_sigma(size)),
        );
        assert_eq!((reach, sigma), want, "a satin of {size:?}, {other:?}");
        for source in [GlowSource::Edge, GlowSource::Center] {
            let choke = [other, 1.0, 0.0][random.below(3)];
            assert_eq!(
                live::full_choke(size, choke, source),
                (
                    inner_glow::full_choke_applies(size, choke, source),
                    inner_glow::full_choke_reach(size)
                ),
                "{size:?} at {choke:?}, {source:?}"
            );
        }
    }
    let styles = [
        BevelStyle::OuterBevel,
        BevelStyle::InnerBevel,
        BevelStyle::Emboss,
        BevelStyle::PillowEmboss,
    ];
    let techniques = [
        BevelTechnique::Smooth,
        BevelTechnique::ChiselHard,
        BevelTechnique::ChiselSoft,
    ];
    let plausible = |v: f32| !(v.is_finite() && v.abs() > 1.0e6);
    for round in 0..600_000 {
        let fx = BevelEmboss {
            style: styles[round % 4],
            technique: techniques[round % 3],
            size: sized(&mut random),
            soften: sized(&mut random),
            ..Default::default()
        };
        // Past a million pixels the sum of the reaches overflows, which a debug build of the Rust refuses.
        if plausible(fx.size) && plausible(fx.soften) {
            assert_eq!(live::bevel_reach(&fx), bevel::reach(&fx), "{fx:?}");
        }
    }
}

#[test]
fn a_bevels_light_matches() {
    let mut random = Random(3423);
    let shape = over(&mut random, 4, 8);
    let check = |angle: f32, altitude: f32| {
        let fx = BevelEmboss {
            angle,
            altitude,
            use_global_light: false,
            ..Default::default()
        };
        let scene = scene(&mut Random(2));
        let context = shapes::RenderContext {
            light: scene.light,
            canvas: scene.canvas,
            layer_offset: scene.offset,
        };
        assert_eq!(
            bits(live::bevel_light(&fx, &shape, &scene)),
            bits(bevel::light_vector(&fx, &context).into()),
            "{angle:?}, {altitude:?}"
        );
    };
    for angle in -360..=360 {
        for altitude in 0..=90 {
            check(angle as f32, altitude as f32);
        }
    }
    for angle in EDGES {
        for altitude in EDGES {
            check(angle, altitude);
        }
    }
    for _ in 0..2_000_000 {
        check(random.unit() * 720.0 - 360.0, random.unit() * 90.0);
    }
}

/// The settings that keep an effect from drawing are the adapter's, and answer nothing on either side.
#[test]
fn an_effect_turned_off_by_its_settings_draws_nothing() {
    let mut random = Random(3424);
    for opacity in [0.0, -0.0, -1.0, f32::NAN] {
        let effects = [
            Effect::Satin(Satin {
                opacity,
                ..Default::default()
            }),
            Effect::InnerGlow(InnerGlow {
                opacity,
                ..Default::default()
            }),
            Effect::OuterGlow(OuterGlow {
                opacity,
                ..Default::default()
            }),
        ];
        for made in effects {
            assert!(same_effect(&mut random, "off", &made, 20, 8).is_empty());
        }
    }
}
