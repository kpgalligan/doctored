//! What a PSD's import decides and computes around the document it builds, in `blood/psd_import_{rules,tree,plans,planes,words}.blood`,
//! `blood/blend_offered.blood` and `sanitize` of `blood/float_document.blood`, against the Rust they replaced (`common/psd_import_oracle.rs`,
//! `common/psd_import_words_oracle.rs`): every mode, fact and kind, trees of every nesting, planes of every compression and float, each
//! plan at its limits and every sentence. What the report says of the records is `blood_psd_import_report.rs`'.

use std::collections::HashMap;

use doctored_core::blood::probe_psd::{self as probe, BlendMode};
use doctored_core::blood::probe_psd_import as live;
use doctored_core::float_document::{admitted_blend, sanitize};
use doctored_core::style::LayerStyle;

use crate::psd16_fixture::{pack, zip_plane, zip_plane32, zlib_stored};
use crate::psd_container_oracle::Container;
use crate::psd_import_oracle::{self as old, Node};
use crate::psd_import_words_oracle as words;
use crate::psd_layer_pixels_oracle as pixels;
use crate::psd_raster_masks_oracle::MaskBudget;
use crate::psd_record_inputs::File;
use crate::psd_style_inputs as styles;
use crate::random_bits::{Random, EDGES};

fn modes() -> impl Iterator<Item = BlendMode> {
    (0..28).map(|code| BlendMode::from_c(code).unwrap())
}

#[test]
fn every_blend_mode_is_offered_where_it_was() {
    for number in (-3..40).chain([i32::MIN, i32::MAX, 256, 1 << 16]) {
        assert_eq!(
            live::map_psd_blend(number),
            old::map_psd_blend(number),
            "{number}"
        );
    }
    for mode in modes() {
        for group in [false, true] {
            assert_eq!(
                live::typed_blend(mode, group),
                old::typed_blend(mode, group),
                "{mode:?}"
            );
        }
        assert_eq!(admitted_blend(mode), old::admitted_blend(mode), "{mode:?}");
        for float in [false, true] {
            let refused = live::gray_refusal(mode, float).is_some();
            assert_eq!(refused, old::gray_refuses(mode, float), "{mode:?} {float}");
        }
        assert_eq!(
            live::lab_refusal(mode),
            old::lab_refusal(mode, live::mode_name),
            "{mode:?}"
        );
    }
}

/// The record facts of `psd_import_rules`, and what each kind of open makes of them.
#[test]
fn every_record_is_kept_or_dropped_as_it_was() {
    for facts in 0..32u32 {
        let is = |fact: u32| facts & fact != 0;
        let (empty, key, carried, fill, refused) = (is(1), is(2), is(4), is(8), is(16));
        let omitted = empty && key && !carried && !fill;
        let canvas = !omitted && (empty || fill);
        for kind in 0..6 {
            let dropped = match kind {
                4 | 5 => omitted || fill || (carried && refused),
                2 => omitted || (carried && refused),
                _ => omitted,
            };
            assert_eq!(
                live::fate(facts, kind),
                [omitted, canvas, dropped],
                "{facts} {kind}"
            );
        }
    }
}

fn file(color: u16, depth: u16, channels: u16, canvas: (u32, u32)) -> File {
    File {
        large: false,
        canvas,
        depth,
        color,
        channels,
        merged: false,
        resources: Vec::new(),
        composite: Vec::new(),
    }
}

#[test]
fn every_header_opens_as_the_same_kind_and_lab_files_are_admitted_the_same() {
    for color in 0..12u16 {
        for depth in [1, 8, 16, 32, 24] {
            for (channels, side) in [(1, 9), (2, 9), (3, 9), (4, 30_000), (3, 30_001)] {
                for large in [false, true] {
                    let mut of = file(color, depth, channels, (side, 1));
                    of.large = large;
                    let bytes = of.of(&[]);
                    let Ok(read) = Container::read(&bytes) else {
                        assert!(live::kind(&bytes).is_err(), "{color} {depth}");
                        continue;
                    };
                    let want = match (color, depth) {
                        (4, _) => 3,
                        (1, 8 | 16 | 32) => 4,
                        (9, 8 | 16) => 5,
                        (3, 32) => 2,
                        (3, 16) => 1,
                        _ => 0,
                    };
                    assert_eq!(live::kind(&bytes), Ok(want), "{color} {depth}");
                    let (new, want) = (live::lab_admission(&bytes), old::lab_admission(&read));
                    assert_eq!(new, want, "{color} {depth} {channels} {side} {large}");
                }
            }
        }
    }
}

// -------------------------------------------------------------- the tree --

/// Layers and folders as a walk numbers them, top-down: each layer's folder or 0, and the folders by id.
fn nested(random: &mut Random, nodes: usize, deepest: usize) -> (Vec<u32>, Vec<live::PlainFolder>) {
    let (mut parents, mut folders, mut open) = (Vec::new(), Vec::new(), vec![0]);
    for _ in 0..nodes {
        match random.below(4) {
            0 | 1 if open.len() <= deepest => {
                let id = folders.len() as u32 + 1;
                let locks = [0, 0, 1, 6, 1 << 31][random.below(5)];
                folders.push((id, *open.last().unwrap(), locks, parents.len()));
                open.push(id);
            }
            2 if open.len() > 1 => {
                open.pop();
            }
            _ => parents.push(*open.last().unwrap()),
        }
    }
    (parents, folders)
}

fn old_steps(
    parents: &[u32],
    folders: &[live::PlainFolder],
) -> Vec<(Result<usize, u32>, u16, u32)> {
    let some = |id: u32| (id > 0).then_some(id);
    let layers: Vec<Option<u32>> = parents.iter().map(|&id| some(id)).collect();
    let groups: HashMap<u32, (Option<u32>, usize)> = folders
        .iter()
        .map(|&(id, parent, _, start)| (id, (some(parent), start)))
        .collect();
    let locks: HashMap<u32, u32> = folders.iter().map(|f| (f.0, f.2)).collect();
    let mut out = Vec::new();
    let tree = old::PsdTree::build(&layers, &groups);
    tree.emit(
        None,
        0,
        0,
        &|id| locks[&id],
        &mut |node, depth, dissolved| {
            let node = match node {
                Node::Layer(index) => Ok(index),
                Node::Group(id) => Err(id),
            };
            out.push((node, depth, dissolved));
        },
    );
    out
}

#[test]
fn trees_of_every_nesting_are_walked_the_same() {
    let mut random = Random(41501);
    let (mut dissolved, mut empty) = (0, 0);
    for round in 0..20_000 {
        let deepest = [0, 1, 3, 9, 10, 11, 12, 30, 128][random.below(9)];
        let nodes = if round % 200 == 0 {
            2048
        } else {
            random.below(60)
        };
        let (parents, folders) = nested(&mut random, nodes, deepest);
        let want = old_steps(&parents, &folders);
        assert_eq!(
            live::steps(&parents, &folders),
            want,
            "{parents:?} {folders:?}"
        );
        dissolved += usize::from(want.len() < parents.len() + folders.len());
        empty += usize::from(parents.is_empty() && !folders.is_empty());
    }
    assert!(dissolved > 500 && empty > 50, "{dissolved} {empty}");
    // A chain of folders alone, to the walk's own limit.
    for deep in 1..=128u32 {
        let folders: Vec<_> = (1..=deep).map(|id| (id, id - 1, id % 3, 0)).collect();
        let parents = vec![deep, deep, 0];
        assert_eq!(
            live::steps(&parents, &folders),
            old_steps(&parents, &folders),
            "{deep}"
        );
    }
    // Records whose folder is not there, or is itself, are in no one's list.
    for folders in [
        vec![(1, 9, 0, 0)],
        vec![(1, 1, 0, 0)],
        vec![(2, 0, 1, 1), (5, 2, 0, 1)],
    ] {
        let parents = [0, 7, 2, 5];
        assert_eq!(
            live::steps(&parents, &folders),
            old_steps(&parents, &folders)
        );
    }
}

// ------------------------------------------------------------ the Blend If --

#[test]
fn a_blend_if_keeps_the_same_ranges_in_gray_and_lab() {
    let mut random = Random(41502);
    let mut changed = 0;
    for _ in 0..40_000 {
        let mut style = LayerStyle::default();
        if random.below(20) != 0 {
            let mut blend_if = styles::blend_if(&mut random, 8);
            // Often a copy: two channels' ranges alike.
            let ranges: Vec<_> = blend_if.ranges().collect();
            if random.below(2) == 0 && ranges.len() > 1 {
                let (first, mut second) = (ranges[0], ranges[1]);
                (second.this_layer, second.underlying) = (first.this_layer, first.underlying);
                let rest: Vec<_> = [second]
                    .into_iter()
                    .chain(ranges[2..].iter().copied())
                    .collect();
                blend_if = doctored_core::style::BlendIf::from_ranges(first, &rest).unwrap();
            }
            style.blend_if = Some(blend_if);
        }
        let gray = old::gray_copied(&style).blend_if;
        let lab = old::lab_copied(&style).blend_if;
        assert_eq!(
            live::copied(&style, false).blend_if,
            gray,
            "{:?}",
            style.blend_if
        );
        assert_eq!(
            live::copied(&style, true).blend_if,
            lab,
            "{:?}",
            style.blend_if
        );
        changed += usize::from(gray != style.blend_if || lab != style.blend_if);
    }
    assert!(changed > 1_000, "{changed}");
}

// -------------------------------------------------------------- the planes --

fn sample(random: &mut Random) -> f32 {
    match random.below(4) {
        0 => EDGES[random.below(EDGES.len())],
        1 => f32::from_bits(random.next() as u32),
        2 => 1.0,
        _ => random.unit(),
    }
}

/// A plane of so many big-endian bytes a sample, as its compression word and what follows. A Raw one may be short or long.
fn plane(random: &mut Random, w: usize, h: usize, bytes: usize, word: usize) -> Vec<u8> {
    let floats: Vec<f32> = (0..w * h).map(|_| sample(random)).collect();
    let codes: Vec<u16> = (0..w * h)
        .map(|_| [0, 1, 32767, 32768, 65534, 65535, random.next() as u16][random.below(7)])
        .collect();
    let stored: Vec<u8> = match bytes {
        4 => floats.iter().flat_map(|v| v.to_be_bytes()).collect(),
        2 => codes.iter().flat_map(|v| v.to_be_bytes()).collect(),
        _ => codes.iter().map(|v| *v as u8).collect(),
    };
    let mut out = vec![0, word as u8];
    match (word, bytes) {
        (0, _) => {
            out.extend(&stored);
            if random.below(20) == 0 {
                out.truncate(2 + random.below(stored.len() + 1));
            } else if random.below(20) == 0 {
                out.extend([9; 7]);
            }
        }
        (1, _) => {
            let rows: Vec<Vec<u8>> = stored.chunks(w * bytes).map(pack).collect();
            rows.iter()
                .for_each(|r| out.extend((r.len() as u16).to_be_bytes()));
            rows.iter().for_each(|r| out.extend(r));
        }
        (_, 4) => return zip_plane32(&floats, w, word == 3),
        (_, 2) => return zip_plane(&codes, w, word == 3),
        _ => {
            let mut body = stored;
            if word == 3 {
                for row in body.chunks_mut(w) {
                    for i in (1..row.len()).rev() {
                        row[i] = row[i].wrapping_sub(row[i - 1]);
                    }
                }
            }
            out.extend(zlib_stored(&body));
        }
    }
    // Now and then one that does not decode.
    if word > 0 && random.below(25) == 0 {
        let at = 2 + random.below(out.len() - 2);
        out[at] ^= 1 << random.below(8);
    }
    out
}

/// Equal, any NaN of one being any NaN of the other.
fn same(new: &[[f32; 4]], old: &[[f32; 4]]) -> bool {
    let alike = |(a, b): (&f32, &f32)| a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan());
    new.len() == old.len() && new.iter().flatten().zip(old.iter().flatten()).all(alike)
}

#[test]
fn a_records_planes_decode_the_same_at_32_bits_and_in_lab() {
    let mut random = Random(41503);
    let (mut decoded, mut refused) = (0, 0);
    for round in 0..40_000 {
        let (w, h) = (1 + random.below(9), 1 + random.below(7));
        let bounds = [-2, 3, h as i32 - 2, w as i32 + 3];
        let form = round % 4;
        let bytes = [4, 4, 1, 2][form];
        let kinds: Vec<i16> = match random.below(6) {
            0 => vec![0, 1, 2],
            1 => vec![-1],
            2 => vec![-3, -2, 2, 0, 1],
            3 => vec![0, 0, -1, 1, 2],
            _ => vec![-1, 0, 1, 2],
        };
        let planes: Vec<Vec<u8>> = kinds
            .iter()
            .map(|_| {
                let word = random.below(4);
                plane(&mut random, w, h, bytes, word)
            })
            .collect();
        let old_raw = pixels::LayerPixels {
            bounds,
            channels: (kinds.iter().zip(&planes))
                .map(|(&kind, bytes)| pixels::Channel { kind, bytes })
                .collect(),
            large: false,
        };
        let new_raw = probe::LayerPixels {
            bounds,
            channels: (kinds.iter().zip(&planes))
                .map(|(&kind, bytes)| probe::Channel { kind, bytes })
                .collect(),
            large: false,
        };
        if bytes == 4 {
            let gray = form == 1;
            let want = if gray {
                old::decode_gray32(&old_raw)
            } else {
                old::decode32(&old_raw)
            };
            match (live::decode32(&new_raw, gray), want) {
                (Ok(new), Ok(want)) => {
                    assert!(same(&new, &want), "{kinds:?} {planes:?}");
                    decoded += 1;
                }
                (new, want) => {
                    assert_eq!(new.err(), want.err(), "{kinds:?} {planes:?}");
                    refused += 1;
                }
            }
        } else {
            let want = old::decode_lab(&old_raw, bytes);
            assert_eq!(
                live::decode_lab(&new_raw, bytes),
                want,
                "{kinds:?} {planes:?}"
            );
            decoded += usize::from(want.is_ok());
            refused += usize::from(want.is_err());
        }
    }
    assert!(decoded > 20_000 && refused > 500, "{decoded} {refused}");
}

#[test]
fn saved_composites_are_read_the_same_in_every_mode() {
    let mut random = Random(41504);
    let (mut read, mut refused, mut below) = (0, 0, 0);
    for round in 0..40_000 {
        let canvas = (1 + random.below(7) as u32, 1 + random.below(5) as u32);
        let (color, depth) = [(3, 32), (1, 32), (9, 8), (9, 16), (4, 8), (4, 16)][round % 6];
        let base = [0u16, 1, 0, 3, 4, 0, 0, 0, 0, 3][usize::from(color)];
        let mut of = file(color, depth, base + random.below(4) as u16, canvas);
        of.merged = random.below(3) != 0;
        of.large = random.below(4) == 0;
        let word = [0, 2, 3, 0, 1][random.below(if of.large { 4 } else { 5 })];
        let (w, rows) = (
            canvas.0 as usize,
            (canvas.1 * u32::from(of.channels)) as usize,
        );
        of.composite = plane(&mut random, w, rows, usize::from(depth) / 8, word);
        // The count's sign is a record's, so the merged alpha needs one.
        let bytes = of.of(&[crate::psd_record_inputs::Record::named("a")]);
        let old_file = Container::read(&bytes).unwrap();
        let outcome = match color {
            1 | 3 => match (live::composite32(&bytes), old::composite32(&old_file)) {
                (Ok(new), Ok(want)) => {
                    assert!(same(&new, &want), "{of:?}");
                    let translucent = old::below_full(want.iter().map(|p| p[3]), 1.0);
                    assert_eq!(live::below_full32(&new), translucent, "{of:?}");
                    below += usize::from(translucent);
                    true
                }
                (new, want) => {
                    assert_eq!(new.err(), want.err(), "{of:?}");
                    false
                }
            },
            9 => {
                let (new, want) = (live::lab_composite(&bytes), old::lab_composite(&old_file));
                assert_eq!(new, want, "{of:?}");
                let translucent = want.map(|p| old::below_full(p.iter().map(|p| p[3]), u16::MAX));
                let new = new.map(|p| live::below_full16(&p));
                assert_eq!(new, translucent);
                new.is_ok()
            }
            _ => {
                let new = live::merged_alpha_translucent(&bytes);
                assert_eq!(new, old::merged_alpha_translucent(&old_file), "{of:?}");
                below += usize::from(new == Ok(true));
                new.is_ok()
            }
        };
        read += usize::from(outcome);
        refused += usize::from(!outcome);
    }
    assert!(
        read > 20_000 && refused > 500 && below > 1_000,
        "{read} {refused} {below}"
    );
}

#[test]
fn every_lab_code_is_unmatted_the_same() {
    // Each alpha over every code of a coarse ramp, a pixel to a column.
    for depth in [8u16, 16] {
        let most = if depth == 8 { 255 } else { 65535u32 };
        let alphas = (0..=255)
            .chain((0..=most).step_by(769))
            .chain([most - 1, most]);
        for alpha in alphas.filter(|a| *a <= most) {
            let codes: Vec<u32> = (0..=60).map(|i| most * i / 60).collect();
            let canvas = (codes.len() as u32, 1);
            let mut of = file(9, depth, 4, canvas);
            of.merged = true;
            of.composite = vec![0, 0];
            for plane in 0..4 {
                for &code in &codes {
                    let code = if plane == 3 { alpha } else { code };
                    let bytes = (code as u16).to_be_bytes();
                    of.composite
                        .extend(&bytes[if depth == 8 { 1 } else { 0 }..]);
                }
            }
            let bytes = of.of(&[crate::psd_record_inputs::Record::named("a")]);
            let want = old::lab_composite(&Container::read(&bytes).unwrap());
            assert_eq!(live::lab_composite(&bytes), want, "{depth} {alpha}");
        }
    }
}

#[test]
fn an_alpha_below_full_is_found_wherever_it_is() {
    let mut random = Random(41505);
    assert!(!live::below_full8(&[]) && !live::below_full16(&[]) && !live::below_full32(&[]));
    for _ in 0..4_000 {
        let count = 1 + random.below(200);
        let at = random.below(count);
        let value = sample(&mut random);
        let mut floats = vec![[0.0, f32::NAN, 0.5, 1.0]; count];
        floats[at][3] = value;
        let want = old::below_full(floats.iter().map(|p| p[3]), 1.0);
        assert_eq!(live::below_full32(&floats), want, "{value:?}");
        let code = [0, 254, 255, 255][random.below(4)];
        let mut bytes = vec![[3, 0, 254, 255]; count];
        bytes[at][3] = code;
        assert_eq!(live::below_full8(&bytes), code < 255);
        let mut codes = vec![[3, 0, 65534, 65535]; count];
        codes[at][3] = u16::from(code) * 257;
        assert_eq!(live::below_full16(&codes), code < 255);
        bytes
            .iter_mut()
            .flatten()
            .for_each(|v| *v = random.next() as u8);
        let want: Vec<_> = bytes
            .iter()
            .map(|p| p.map(|v| u16::from(v) * 257))
            .collect();
        assert_eq!(live::widened(&bytes), want);
    }
}

#[test]
fn floats_are_repaired_and_counted_the_same() {
    let mut random = Random(41506);
    for _ in 0..20_000 {
        let channels = 1 + random.below(5);
        let count = random.below(60);
        let mut new: Vec<f32> = (0..count).map(|_| sample(&mut random)).collect();
        let (given, mut want) = (new.clone(), new.clone());
        let counts = (
            sanitize(&mut new, channels),
            old::sanitize(&mut want, channels),
        );
        assert_eq!(counts.0, counts.1, "{channels} {given:?}");
        let bits = |v: &[f32]| v.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
        assert_eq!(bits(&new), bits(&want), "{channels} {given:?}");
    }
}

// --------------------------------------------------------------- the plans --

#[test]
fn every_open_is_planned_the_same() {
    let mut random = Random(41507);
    let size = |random: &mut Random| match random.below(8) {
        0 => 0,
        1 => u64::MAX,
        2 => u64::MAX / [2, 4, 8, 10, 16, 64][random.below(6)] + random.below(3) as u64,
        3 => 1 << random.below(64),
        _ => random.next() % 1_000_000_000,
    };
    let sides = [0, 1, 9, 10_000, 10_001, 30_000, 30_001, 300_000, 300_001];
    let (mut planned, mut refused) = (0, 0);
    for _ in 0..60_000 {
        let canvas = match random.below(4) {
            0 => (sides[random.below(9)] as u32, sides[random.below(9)] as u32),
            _ => (
                1 + random.below(5_000) as u32,
                1 + random.below(5_000) as u32,
            ),
        };
        let layers: Vec<live::Counted> = (0..random.below(6))
            .map(|_| {
                let (top, left) = (random.below(9) as i32 - 4, random.below(9) as i32 - 4);
                let side = |random: &mut Random| match random.below(12) {
                    0 => sides[random.below(9)],
                    1 => -1,
                    _ => 1 + random.below(4_000) as i32,
                };
                let bounds = [top, left, top + side(&mut random), left + side(&mut random)];
                let bounds = if random.below(6) == 0 {
                    [top, left, top, left]
                } else {
                    bounds
                };
                // A pixel-less record is omitted or the canvas, and a fill the canvas whatever it is.
                let empty = bounds[0] == bounds[2] && bounds[1] == bounds[3];
                let omitted = empty && random.below(2) == 0;
                let canvas = !omitted && (empty || random.below(8) == 0);
                let encoded = random.below(5_000);
                (bounds, [random.below(2) == 0, omitted, canvas], encoded)
            })
            .collect();
        let old_layers: Vec<old::Counted> = layers
            .iter()
            .map(
                |&(bounds, [large, omitted, canvas], encoded)| old::Counted {
                    bounds,
                    encoded: encoded as u64,
                    omitted,
                    canvas,
                    large,
                },
            )
            .collect();
        let sizes: [u64; 6] = std::array::from_fn(|k| match k {
            3 => 1 + random.below(2) as u64,
            _ => size(&mut random),
        });
        let fills = random.below(2) == 0;
        let of = old::Asked {
            canvas,
            source_bytes: sizes[0],
            metadata_bytes: sizes[1],
            groups: sizes[2],
            sample_bytes: sizes[3],
            spot_bytes: sizes[4],
            fill_bytes: sizes[5],
            fills,
        };
        let masks = MaskBudget {
            pixels: size(&mut random),
            largest: size(&mut random),
            encoded: size(&mut random),
        };
        let new_masks = probe::MaskBudget {
            pixels: masks.pixels,
            largest: masks.largest,
            encoded: masks.encoded,
        };
        for storage in 0..3 {
            let want = match storage {
                0 => old::layered_plan(&of, &old_layers, masks, 2),
                1 => old::layered_plan(&of, &old_layers, masks, 4),
                _ => old::cmyk_plan(&of, &old_layers, masks),
            };
            let new = live::layered_plan((canvas, sizes, fills), &layers, new_masks, storage);
            assert_eq!(
                new, want,
                "{storage} {canvas:?} {sizes:?} {layers:?} {masks:?}"
            );
            planned += usize::from(want.is_ok());
            refused += usize::from(want.is_err());
        }
        for (float, bytes) in [(false, 2), (true, 4)] {
            let want = old::composite_plan(canvas, sizes[0], bytes);
            assert_eq!(live::composite_plan(canvas, sizes[0] as usize, float), want);
        }
    }
    assert!(planned > 50_000 && refused > 5_000, "{planned} {refused}");
}

// ----------------------------------------------------------- the sentences --

#[test]
fn every_word_of_a_report_and_every_refusal_is_the_same() {
    let listed = |precision: &str, note: &str, limits: &[&str]| -> Vec<String> {
        let head = [precision, words::LAYERED_NOTE, note];
        head.iter()
            .chain(limits)
            .map(|text| (*text).to_string())
            .collect()
    };
    let rgb = (words::STORED_COMPOSITE_NOTE, words::GENERAL_LIMITATIONS);
    let gray = (words::GRAY_COMPOSITE_NOTE, words::GRAY_GENERAL_LIMITATIONS);
    let of = [
        ("rgba8", rgb),
        ("rgba16", rgb),
        ("rgba32", rgb),
        (
            "cmyk",
            (words::CMYK_COMPOSITE_NOTE, words::CMYK_GENERAL_LIMITATIONS),
        ),
        ("gray", gray),
        (
            "lab",
            (words::LAB_COMPOSITE_NOTE, words::LAB_GENERAL_LIMITATIONS),
        ),
    ];
    for (kind, (precision, (note, limits))) in of.into_iter().enumerate() {
        assert_eq!(live::words(kind, false), listed(precision, note, limits));
    }
    let mut want = listed(
        "gray",
        words::GRAY_COMPOSITE_NOTE,
        &[words::DUOTONE_FIRST_LIMITATION],
    );
    want.extend(
        words::GRAY_GENERAL_LIMITATIONS[1..]
            .iter()
            .map(|text| text.to_string()),
    );
    want[2..].iter_mut().enumerate().for_each(|(i, text)| {
        // The layered note and the Duotone's own limitation are as they stand.
        if i != 1 {
            *text = words::duotone_worded(text);
        }
    });
    assert_eq!(live::words(4, true), want);

    let mut random = Random(41508);
    const PIECES: [&str; 10] = [
        "Grayscale document",
        "Grayscale layer",
        "Grayscale ",
        "Grayscale",
        " document",
        "é漢🎨",
        "${x}$y",
        "\u{201c}a\u{201d}",
        "Duotone document",
        "\"\\\n\0",
    ];
    for _ in 0..20_000 {
        let text: String = (0..random.below(6))
            .map(|_| PIECES[random.below(10)])
            .collect();
        assert_eq!(
            live::duotone_worded(&text),
            words::duotone_worded(&text),
            "{text:?}"
        );
        let (path, detail) = (&text, PIECES[random.below(10)]);
        let want = [
            format!("PSD {path}: {detail}"),
            format!("PSD {path}: {detail}; inspect the saved-composite option"),
            format!("PSD {path}: {detail}; explicitly choose the stored composite if available"),
            format!("PSD {path}: no layer pixels could be imported; explicitly choose the stored composite if available"),
            format!("PSD {path}: malformed layer group structure"),
            "unknown PSD import mode; use 0 (layers) or 1 (stored composite)".into(),
            format!("PSD {path}: 16-bit PSD opens only as a 16-bit document"),
            format!("PSD {path}: 32-bit PSD opens only as a 32-bit float document"),
            format!("PSD {path}: this is a Grayscale file; open it as a Grayscale document"),
            format!("PSD {path}: this is an {detail}-bit file; open it as an 8-bit document"),
            format!("PSD {path}: this is an {detail}-bit file, not a 32-bit one"),
            format!("PSD {path}: a {detail} file is not Grayscale"),
            format!("\"{detail}\" is not a Gray working space"),
        ];
        assert_eq!(live::refusals(path, detail), want);
        let kind = [
            "Pattern Fill",
            "Gradient Fill",
            "Fill",
            " Fill Fill",
            "",
            "é Fill ",
        ][random.below(6)];
        let want = format!(
            "{path} is a Photoshop {} fill layer, which Doctored does not read at 32 bits; open the stored composite.",
            kind.trim_end_matches(" Fill")
        );
        assert_eq!(live::float_fill(path, kind), want);
        assert_eq!(
            live::unused_profile(path),
            crate::psd_import_report_oracle::unused_profile(path)
        );
        assert_eq!(live::duotone_inks(path), format!("This file opens as a Duotone document: its {path} inks are kept, and its gray channel opens as a Grayscale file's does."));
    }
}

/// The view an import asks is always 8-bit RGB, so nothing but this reaches the sentence.
#[test]
fn a_view_of_any_other_mode_and_depth_is_refused_by_name() {
    const MODES: [(u32, &str); 8] = [
        (0, "Bitmap"),
        (1, "Grayscale"),
        (2, "Indexed"),
        (3, "Rgb"),
        (4, "Cmyk"),
        (7, "Multichannel"),
        (8, "Duotone"),
        (9, "Lab"),
    ];
    for (color, mode) in MODES {
        for (depth, bits) in [(1, "One"), (8, "Eight"), (16, "Sixteen"), (32, "ThirtyTwo")] {
            let want = if depth == 8 && matches!(color, 1 | 3) {
                Ok(())
            } else {
                Err(format!("PSD a/b.psd: unsupported {mode} color at depth {bits}; only 8-bit RGB and grayscale PSDs are supported"))
            };
            assert_eq!(live::unsupported("a/b.psd", color, depth), want);
        }
    }
}
