//! Indexed Color's palettes, maps, dithers and tables in `blood/` against the Rust they replaced
//! (`common/<module>_oracle.rs`), byte for byte: every palette's entries in their order, the median cut's boxes, the
//! nearest entry over every colour, every error a diffusion carries, and the files' tables both ways.

use doctored_core::blood::probe_colour::{self as live, Dithered, Nearest, Rgb};

use crate::indexed_act_oracle as act;
use crate::indexed_dither_oracle::{self as dither, Ordered};
use crate::indexed_palette_oracle::{self as want, Forced};
use crate::indexed_psd_records_oracle as records;
use crate::random_bits::{bit64, Random};

fn rgb(random: &mut Random) -> Rgb {
    let v = random.next();
    [v as u8, (v >> 8) as u8, (v >> 16) as u8]
}

/// Colours with repeats, near ones and equal lumas among them.
fn colours(random: &mut Random, count: usize) -> Vec<Rgb> {
    let step = [1, 1, 51, 17][random.below(4)];
    (0..count)
        .map(|_| rgb(random).map(|c| c / step * step))
        .collect()
}

/// Forced sets by place, with Custom's table.
fn forced(set: usize, table: &[Rgb]) -> Forced {
    match set {
        0 => Forced::None,
        1 => Forced::BlackWhite,
        2 => Forced::Primaries,
        3 => Forced::Web,
        _ => Forced::Custom(table.to_vec()),
    }
}

/// Rows of prepared pixels: few colours or many, flat areas, ramps, with transparent ones among them.
fn image(random: &mut Random, width: usize, height: usize) -> Vec<Vec<Option<Rgb>>> {
    let kind = random.below(5);
    let few = 1 + random.below(40);
    let some = colours(random, few);
    let holes = [0, 0, 7][random.below(3)];
    let (from, slope) = (rgb(random), rgb(random).map(|c| c % 9));
    (0..height)
        .map(|y| {
            (0..width)
                .map(|x| {
                    if holes > 0 && random.below(holes) == 0 {
                        return None;
                    }
                    Some(match kind {
                        0 => rgb(random),
                        1 => some[random.below(some.len())],
                        2 => some[(x / 9 + y / 5) % some.len()],
                        _ => std::array::from_fn(|c| {
                            from[c].wrapping_add(((x + y) / 2) as u8 * slope[c])
                        }),
                    })
                })
                .collect()
        })
        .collect()
}

#[test]
fn every_fixed_palette_matches() {
    for k in (0..=9).chain([usize::MAX]) {
        assert_eq!(live::cube(k), want::cube(k), "cube {k}");
    }
    assert_eq!(live::web(), want::web());
    assert_eq!(live::system_mac(), want::system_mac());
    assert_eq!(live::system_windows(), want::system_windows());
    assert_eq!(live::system_mac().len(), 256);
}

#[test]
fn the_forced_colours_and_the_uniform_palette_match() {
    let mut random = Random(3510);
    let (mut fitted, mut refused) = (0, 0);
    for round in 0..200 {
        let count = [0, 1, 2, random.below(300)][random.below(4)];
        let table = colours(&mut random, count);
        for set in 0..5 {
            let oracle = forced(set, &table);
            assert_eq!(
                live::forced(set, &table),
                oracle.colors(),
                "{round}: set {set}"
            );
            for transparent in [false, true] {
                let colors = (0..=260).chain([random.below(600), usize::MAX]);
                for colors in colors.filter(|c| round < 20 || c % 7 == round % 7) {
                    let palette = want::uniform(colors, &oracle, transparent);
                    fitted += usize::from(palette.is_ok());
                    refused += usize::from(palette.is_err());
                    assert_eq!(
                        live::uniform(colors, (set, &table), transparent),
                        palette,
                        "{round}: {colors} colours, set {set}, transparent {transparent}"
                    );
                }
            }
        }
    }
    assert!(fitted > 10_000 && refused > 1000, "{fitted}, {refused}");
}

#[test]
fn an_exact_palettes_order_and_its_limit_match() {
    let mut random = Random(3511);
    let mut over = 0;
    for round in 0..150 {
        let size = (1 + random.below(60), 1 + random.below(12));
        let rows = image(&mut random, size.0, size.1);
        let budget = [0usize, 1, 2, 3, 16, 255, 256, 1000][random.below(8)];
        let finish = [budget, budget.saturating_sub(1), random.below(300)][random.below(3)];
        let mut exact = want::ExactColors::new(budget).unwrap();
        let within: Vec<bool> = rows
            .iter()
            .map(|row| {
                let mut within = true;
                // Its caller hands on every pixel, whatever one answers.
                for rgb in row.iter().flatten() {
                    within = exact.push(*rgb);
                }
                within
            })
            .collect();
        let palette = exact.finish(finish);
        let (got, made) = live::exact(&rows, budget, finish);
        assert_eq!(made, palette, "{round}: {budget}, then {finish}");
        // A row with no opaque pixel answers what the ones before it did.
        let opaque = rows.iter().map(|row| row.iter().any(Option::is_some));
        for ((got, want), _) in got.iter().zip(&within).zip(opaque).filter(|p| p.1) {
            assert_eq!(got, want, "{round}");
        }
        over += usize::from(palette.is_err());
    }
    assert!(over > 20 && over < 130, "{over}");
}

#[test]
fn a_median_cuts_entries_match_in_their_order() {
    let mut random = Random(3512);
    let mut entries_made = 0;
    for round in 0..45 {
        let size = (1 + random.below(300), 1 + random.below(120));
        let rows = match round {
            0 => Vec::new(),
            // Every count and range equal, so every choice is a tie.
            1 => vec![want::cube(6).into_iter().map(Some).collect()],
            2 => vec![(0..=255).map(|v| Some([v, v, v])).collect()],
            3 => vec![vec![Some([7, 7, 7]); 900]],
            _ => image(&mut random, size.0, size.1),
        };
        let mut histogram = live::Histogram::new();
        let mut oracle = want::ColorHistogram::new().unwrap();
        for row in &rows {
            histogram.push(row);
            row.iter().flatten().for_each(|rgb| oracle.push(*rgb));
        }
        for entries in [0, 1, 2, 3, 7, 16, 100, 255, 256, 2 + random.below(254)] {
            let cut = want::median_cut(&oracle, entries).unwrap();
            entries_made += cut.len();
            assert_eq!(
                histogram.median_cut(entries),
                cut,
                "{round}: {entries} entries"
            );
        }
        let count = random.below(20);
        let table = colours(&mut random, count);
        for set in 0..5 {
            let colors = [2, 3, 8, 256, 2 + random.below(300)][random.below(5)];
            let transparent = random.below(2) == 0;
            let palette = want::adaptive(&oracle, colors, &forced(set, &table), transparent);
            assert_eq!(
                histogram.adaptive(colors, (set, &table), transparent),
                palette,
                "{round}: {colors} colours, set {set}, transparent {transparent}"
            );
        }
    }
    assert!(entries_made > 10_000, "{entries_made}");
}

#[test]
fn transparency_and_matte_read_every_pixel_as_they_did() {
    let mut random = Random(3513);
    let check = |run: &[[u16; 4]], transparency: bool, matte: Option<Rgb>| {
        let prepared: Vec<Option<Rgb>> = run
            .iter()
            .map(|p| want::prepare(p.map(want::code8), transparency, matte))
            .collect();
        let got = live::prepare(run, transparency, matte);
        assert!(got == prepared, "{transparency}, {matte:?}");
    };
    // Every code at every alpha, over every code of the matte.
    let every: Vec<[u16; 4]> = (0..=255u16)
        .flat_map(|v| (0..=255u16).map(move |a| [v, v, v, a].map(|c| c * 257)))
        .collect();
    for m in (0..=255u8).step_by(3) {
        let matte = Some([m, m.saturating_add(1), m.saturating_add(2)]);
        check(&every, true, matte);
        check(&every, false, matte);
    }
    check(&every, true, None);
    check(&every, false, None);
    let wide: Vec<[u16; 4]> = (0..=65535u16)
        .map(|v| [v, v.wrapping_mul(7), !v, v.wrapping_mul(40_503)])
        .chain((0..=65535u16).map(|a| [a.wrapping_mul(40_503), 1, 2, a]))
        .collect();
    for matte in [None, Some(rgb(&mut random))] {
        check(&wide, true, matte);
        check(&wide, false, matte);
    }
    let codes: Vec<[u8; 4]> = wide.iter().map(|p| p.map(want::code8)).collect();
    assert_eq!(live::codes8(&wide), codes);
}

#[test]
fn the_nearest_entry_of_every_colour_matches() {
    let mut random = Random(3514);
    // Every colour, on a palette with entries that tie.
    let mut colors = colours(&mut random, 14);
    colors.push(colors[3]);
    colors.push([colors[5][0] ^ 1, colors[5][1], colors[5][2]]);
    let mut map = Nearest::new(colors.clone(), Some(3)).unwrap();
    for r in 0..=255u8 {
        let row: Vec<Option<Rgb>> = (0..=65535u16)
            .map(|v| Some([r, (v >> 8) as u8, v as u8]))
            .collect();
        let nearest: Vec<u8> = row
            .iter()
            .flatten()
            .map(|&c| want::nearest_entry(&colors, Some(3), c))
            .collect();
        let (got, _) = map.image(Dithered::Plain, &[row], 0);
        assert!(got[0] == nearest, "red {r}");
    }
    for round in 0..3000 {
        let count = [0, 1, 2, 255, 256, 1 + random.below(300)][random.below(6)];
        let colors = colours(&mut random, count);
        let transparent = [None, Some(random.below(300)), Some(0)][random.below(3)];
        for _ in 0..40 {
            let c = rgb(&mut random);
            assert_eq!(
                live::nearest_entry(&colors, transparent, c),
                want::nearest_entry(&colors, transparent, c),
                "{round}: {c:?} among {count} without {transparent:?}"
            );
        }
    }
    for count in [0, 1, 257] {
        let colors = colours(&mut random, count);
        let refused = want::NearestMap::new(colors.clone(), None).err();
        assert!(refused.is_some());
        assert_eq!(Nearest::new(colors, None).err(), refused);
    }
}

#[test]
fn every_dither_and_every_error_it_carries_match() {
    let mut random = Random(3515);
    let mut carried = 0;
    for round in 0..40 {
        let count = [2, 3, 16, 255, 256, 2 + random.below(254)][random.below(6)];
        let colors = match round % 4 {
            0 => want::web(),
            1 => want::system_mac(),
            _ => colours(&mut random, count),
        };
        let transparent = [None, Some(random.below(colors.len()))][random.below(2)];
        let mut map = Nearest::new(colors.clone(), transparent).unwrap();
        let mut oracle = want::NearestMap::new(colors.clone(), transparent).unwrap();
        for _ in 0..12 {
            let size = (1 + random.below(70), 1 + random.below(24));
            let rows = image(&mut random, size.0, size.1);
            let fill = random.next() as u8;
            // Every amount, and the two ends past which it is held.
            let amount = [random.below(103) as u32, 75, 100, u32::MAX][random.below(4)];
            let how = match random.below(7) {
                0 => Dithered::Plain,
                1 => Dithered::Pattern,
                2 => Dithered::Noise,
                n => Dithered::Diffusion(amount, n % 2 == 0),
            };
            let case = format!("{round}: {how:?} on {} colours, {size:?}", colors.len());
            let (got, errors) = map.image(how, &rows, fill);
            let mut diffusion = match how {
                Dithered::Diffusion(amount, exact) => {
                    Some(want::Diffusion::new(size.0 as u32, amount, exact).unwrap())
                }
                _ => None,
            };
            for (y, row) in rows.iter().enumerate() {
                let mut line = vec![9; row.len()];
                match (diffusion.as_mut(), how) {
                    (Some(diffusion), _) => {
                        diffusion.row(&mut oracle, row, fill, &mut line);
                        let bits =
                            |e: &[[f64; 3]]| e.iter().map(|e| e.map(bit64)).collect::<Vec<_>>();
                        assert_eq!(
                            bits(&errors[y]),
                            bits(&diffusion.current),
                            "{case}, row {y}"
                        );
                        carried += diffusion.current.iter().filter(|e| e[0] != 0.0).count();
                    }
                    (None, Dithered::Plain) => want::plain_row(&mut oracle, row, fill, &mut line),
                    (None, how) => {
                        let kind = [Ordered::Pattern, Ordered::Noise]
                            [usize::from(matches!(how, Dithered::Noise))];
                        dither::ordered_row(&mut oracle, kind, y as u32, row, fill, &mut line);
                    }
                }
                assert_eq!(got[y], line, "{case}, row {y}");
            }
        }
    }
    assert!(carried > 50_000, "{carried}");
}

#[test]
fn a_dithers_threshold_matches_in_binary64() {
    let mut random = Random(3516);
    let check = |x: u32, y: u32| {
        for (noise, kind) in [(false, Ordered::Pattern), (true, Ordered::Noise)] {
            assert_eq!(
                bit64(live::dither_threshold(noise, x, y)),
                bit64(dither::threshold(kind, x, y)),
                "{kind:?} at {x}, {y}"
            );
        }
    };
    for x in 0..300 {
        for y in 0..300 {
            check(x, y);
        }
    }
    for _ in 0..300_000 {
        check(random.next() as u32, random.next() as u32);
    }
    check(u32::MAX, u32::MAX);
}

#[test]
fn an_act_file_reads_and_writes_as_it_did() {
    let mut random = Random(3517);
    let parsed = |bytes: &[u8]| act::parse_act(bytes).map(|t| (t.colors, t.transparent));
    let mut bytes: Vec<u8> = (0..1000).map(|_| random.next() as u8).collect();
    for length in 0..=1000 {
        assert_eq!(
            live::parse_act(&bytes[..length]),
            parsed(&bytes[..length]),
            "{length} bytes"
        );
    }
    bytes.truncate(772);
    let mut read = 0;
    for word in 0..=65535u16 {
        for (count, transparent) in [
            (word, 0xFFFF),
            (word, 5),
            (256, word),
            (2, word),
            (100, word),
        ] {
            bytes[768..770].copy_from_slice(&count.to_be_bytes());
            bytes[770..].copy_from_slice(&transparent.to_be_bytes());
            let table = parsed(&bytes);
            read += usize::from(table.is_ok());
            assert_eq!(live::parse_act(&bytes), table, "{count}, {transparent}");
        }
    }
    assert!(read > 500, "{read}");
    for count in (0..=300).chain([65535, 65536, 65540]) {
        let colors = colours(&mut random, count);
        for transparent in [None, Some(0), Some(255), Some(random.next() as u8)] {
            let table = act::ColorTable {
                colors: colors.clone(),
                transparent,
            };
            assert_eq!(
                live::encode_act((colors.clone(), transparent)),
                act::encode_act(&table),
                "{count} colours, {transparent:?}"
            );
        }
    }
}

#[test]
fn a_psds_table_reads_and_writes_as_it_did() {
    let mut random = Random(3518);
    let read = |mode: &[u8], count: Option<&[u8]>, index: Option<&[u8]>| {
        let table = records::read_table(mode, count, index).map(|t| (t.palette, t.transparent));
        assert_eq!(
            live::read_table(mode, count, index),
            table,
            "{count:?}, {index:?}"
        );
    };
    let mode: Vec<u8> = (0..800).map(|_| random.next() as u8).collect();
    for length in [0, 1, 767, 769, 800] {
        read(&mode[..length], None, None);
    }
    let mode = &mode[..768];
    for word in 0..=65535u16 {
        let body = word.to_be_bytes();
        read(mode, Some(&body), None);
        read(mode, None, Some(&body));
        read(mode, Some(&[0, 9]), Some(&body));
    }
    for body in [&[][..], &[1], &[0, 7, 9, 9]] {
        read(mode, Some(body), Some(body));
        read(mode, None, Some(body));
    }
    for count in 0..=300 {
        let colors = colours(&mut random, count);
        assert_eq!(
            live::color_mode_data(&colors),
            records::color_mode_data(&colors)
        );
    }
    for index in (0..=255).map(Some).chain([None]) {
        for len in [usize::from(index.unwrap_or(0)), 256, 257, 65536, usize::MAX] {
            let bodies = [records::count_body(len), records::transparent_body(index)];
            assert_eq!(live::table_bodies(len, index), bodies, "{len}, {index:?}");
        }
    }
}
