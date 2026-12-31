//! The Indexed Color painting edge rule in `blood/` against the Rust it replaced (`common/indexed_edge_oracle.rs`), byte
//! for byte: every mode's full-strength colour, the coverage rule, and whole planes under every ink with their refusals.

use doctored_core::blood::probe::blend::BlendMode;
use doctored_core::blood::probe_colour::{self as live, Reindexed, Rgb};
use doctored_core::indexed_edge::EdgeInk;

use crate::effect_inputs::modes;
use crate::indexed_edge_oracle::{self as want, EdgeInput};
use crate::random_bits::Random;

fn rgb(random: &mut Random) -> Rgb {
    let v = random.next();
    let near = random.below(4) == 0;
    [v as u8, (v >> 8) as u8, (v >> 16) as u8].map(|c| if near { 120 + c % 16 } else { c })
}

#[test]
fn a_modes_full_strength_colour_matches() {
    let mut random = Random(3520);
    for mode in modes() {
        for s in 0..=255u8 {
            for ink in 0..=255u8 {
                let (s, ink) = ([s, 255 - s, s], [ink, ink, ink ^ 0x35]);
                assert_eq!(
                    live::blend_target(s, ink, mode),
                    want::blend_target(s, ink, mode),
                    "{mode:?}: {ink:?} over {s:?}"
                );
            }
        }
        for _ in 0..40_000 {
            let (s, ink) = (rgb(&mut random), rgb(&mut random));
            let target = want::blend_target(s, ink, mode);
            assert_eq!(
                live::blend_target(s, ink, mode),
                target,
                "{mode:?}: {ink:?} over {s:?}"
            );
        }
    }
}

#[test]
fn a_changed_pixel_takes_the_ink_where_it_did() {
    let mut random = Random(3521);
    let mut taken = 0;
    let mut check = |c: Rgb, s: Rgb, ink: Rgb| {
        let takes = want::takes_ink(c, s, ink);
        assert_eq!(
            live::takes_ink(c, s, ink),
            takes,
            "{c:?} over {s:?}, {ink:?}"
        );
        taken += u32::from(takes);
    };
    // One channel through every code, and the rule's own boundary in it.
    for c in 0..=255u8 {
        for s in (0..=255u8).step_by(5) {
            for ink in 0..=255u8 {
                check([c, 9, 9], [s, 9, 9], [ink, 9, 9]);
            }
        }
    }
    for _ in 0..1_000_000 {
        let (s, ink) = (rgb(&mut random), rgb(&mut random));
        // Along the line from the backdrop to the ink, about where the rule turns.
        let k = random.below(256) as i32;
        let near = std::array::from_fn(|i| {
            (i32::from(s[i]) + (i32::from(ink[i]) - i32::from(s[i])) * k / 255) as u8
        });
        let any = rgb(&mut random);
        check([near, any][random.below(2)], s, ink);
    }
    assert!(taken > 1_000_000, "{taken}");
}

#[test]
fn a_plane_re_indexes_as_it_did() {
    let mut random = Random(3522);
    let every: Vec<BlendMode> = modes().collect();
    let (mut kept, mut refusals) = (0, 0);
    for round in 0..500 {
        let entries = [2, 3, 16, 256, 0, 1, 257, 2 + random.below(254)][random.below(8)];
        let palette: Vec<Rgb> = (0..entries).map(|_| rgb(&mut random)).collect();
        let transparent = match random.below(4) {
            0 | 1 => None,
            _ if random.below(12) == 0 => Some(255),
            _ => Some(random.below(entries.clamp(1, 256)) as u8),
        };
        let size = (random.below(40) as u32, random.below(14) as u32);
        let count = size.0 as usize * size.1 as usize;
        let color = rgb(&mut random);
        let ink = match random.below(6) {
            0 | 1 => EdgeInk::Fixed(color),
            2 | 3 => EdgeInk::Blend(color, every[random.below(every.len())]),
            4 => EdgeInk::Own,
            _ => EdgeInk::Clear,
        };
        let mut plane: Vec<u8> = (0..count)
            .map(|_| random.below(entries.clamp(1, 256)) as u8)
            .collect();
        match random.below(25) {
            0 => plane.push(0),
            1 if count > 0 => plane[random.below(count)] = 255,
            _ => {}
        }
        let before = (random.below(4) > 0).then_some(&plane[..]);
        let after: Vec<[u8; 4]> = (0..count)
            .map(|i| {
                let old = palette
                    .get(usize::from(plane[i]))
                    .copied()
                    .unwrap_or([0; 3]);
                let clear = Some(plane[i]) == transparent;
                let alpha = [0, 127, 128, 255, random.next() as u8][random.below(5)];
                let mixed = std::array::from_fn(|c| {
                    let k = random.below(256) as i32;
                    (i32::from(old[c]) + (i32::from(color[c]) - i32::from(old[c])) * k / 255) as u8
                });
                let [r, g, b] = [old, color, mixed, rgb(&mut random)][random.below(4)];
                match random.below(3) {
                    // Unchanged, but for its alpha now and then.
                    0 => [old[0], old[1], old[2], if clear { 0 } else { 255 }],
                    1 => [old[0], old[1], old[2], alpha],
                    _ => [r, g, b, alpha],
                }
            })
            .collect();
        let background = rgb(&mut random);
        let refused = (random.below(20) == 0).then(|| random.below(14) as u32);
        let request = Reindexed {
            palette: &palette,
            transparent,
            size,
            before,
            ink,
            background,
        };
        let input = EdgeInput {
            palette: &palette,
            transparent,
            width: size.0,
            height: size.1,
            before,
            ink: match ink {
                EdgeInk::Fixed(c) => want::EdgeInk::Fixed(c),
                EdgeInk::Blend(c, mode) => want::EdgeInk::Blend(c, mode),
                EdgeInk::Own => want::EdgeInk::Own,
                EdgeInk::Clear => want::EdgeInk::Clear,
            },
            background,
        };
        let width = size.0 as usize;
        let made = want::reindex(&input, |y, row| {
            if refused == Some(y) {
                return Err(format!("row {y} refused"));
            }
            row.copy_from_slice(&after[y as usize * width..][..width]);
            Ok(())
        });
        let got = live::reindex(&request, &after, refused);
        assert_eq!(
            got, made,
            "{round}: {ink:?}, {entries} entries, {transparent:?}, {size:?}"
        );
        refusals += usize::from(made.is_err());
        kept += made.map_or(0, |out| {
            out.iter().zip(&plane).filter(|(a, b)| a == b).count()
        });
        if (1..=256).contains(&entries) {
            assert_eq!(
                live::clear_index(&palette, transparent, background),
                want::clear_index(&palette, transparent, background)
            );
        }
    }
    assert!(kept > 10_000 && refusals > 50, "{kept}, {refusals}");
}
