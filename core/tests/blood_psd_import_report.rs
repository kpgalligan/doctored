//! What the import report says of a file's records and of the file, in `blood/psd_import_report.blood`, against the Rust it replaced
//! (`common/psd_import_report_oracle.rs`): walks of random records of every kind, note, mode and depth, line by line in order, and the file's own
//! lines under every flag.

use doctored_core::blood::probe_psd_import::{self as live, Marks, PlainFolder, PlainRecord};
use doctored_core::blood::probe_psd_records::{self as records, PlainNote};
use doctored_core::style::Knockout;

use crate::psd_container_oracle::Container;
use crate::psd_import_report_oracle as old;
use crate::psd_record_inputs::{resource, File, Record};
use crate::psd_style_inputs as styles;
use crate::random_bits::Random;

fn text(random: &mut Random) -> String {
    const TEXTS: [&str; 7] = ["", "a", "is not 1", "é漢🎨", "$x ${y}", "a “b” c", "{z}\n"];
    TEXTS[random.below(7)].into()
}

fn style(random: &mut Random) -> Result<PlainNote, String> {
    Ok(match random.below(6) {
        0 => return Err(text(random)),
        1 => PlainNote::StyleDeclined(text(random)),
        2 | 3 => PlainNote::MaskAbsent,
        _ => {
            let mut style = styles::style(random);
            style.knockout = [Knockout::None, Knockout::Shallow, Knockout::Deep][random.below(3)];
            let names = ["drop_shadow", "satin", "stroke"];
            let names = (0..random.below(4))
                .map(|_| names[random.below(3)])
                .collect();
            PlainNote::Style(style, names, std::array::from_fn(|_| random.below(2) == 0))
        }
    })
}

fn marks(random: &mut Random) -> Marks {
    const KEYS: [&[u8; 4]; 14] = [
        b"levl", b"SoCo", b"PtFl", b"lfx2", b"TySh", b"SoLd", b"vmsk", b"knko", b"iOpa", b"lspf",
        b"clbl", b"infx", b"lyid", b"blnc",
    ];
    let mut blocks = Vec::new();
    for _ in 0..random.below(4) {
        let len = [4, 4, 1, 9][random.below(4)];
        let body = (0..len).map(|_| random.below(3) as u8 * 4).collect();
        blocks.push((*KEYS[random.below(14)], body));
    }
    Marks {
        blocks,
        flags: [0, 1, 8, 24, 25][random.below(5)],
        raster: random.below(2) == 0,
    }
}

fn record(random: &mut Random, group: bool) -> PlainRecord {
    let at = |random: &mut Random| [-3, 0, 0, 2, 8, 9, 10][random.below(7)];
    let mut bounds: [i32; 4] = std::array::from_fn(|_| at(random));
    let empty = random.below(2) == 0;
    if empty {
        bounds = [bounds[0], bounds[1], bounds[0], bounds[1]];
    } else if bounds[0] == bounds[2] && bounds[1] == bounds[3] {
        bounds[3] += 1;
    }
    let mut of = PlainRecord {
        bounds,
        marks: marks(random),
        carried: None,
        declined: None,
        fill: None,
        style: style(random),
        mask: match random.below(6) {
            0 => PlainNote::MaskFromPath,
            1 => PlainNote::MaskDropped("mask outside default is not 0 or 255"),
            2 => PlainNote::Mask(random.below(2) == 0, random.below(2) == 0),
            _ => PlainNote::MaskAbsent,
        },
        blend: random.below(28) as i32,
        scene: group && random.below(3) == 0,
    };
    if group {
        return of;
    }
    match random.below(5) {
        0 if empty => {
            let refusal = (random.below(2) == 0).then(|| text(random));
            of.carried = Some((["Curves", "Hue/Saturation"][random.below(2)], refusal));
        }
        1 => {
            let losses = (0..random.below(3)).map(|_| text(random)).collect();
            let kind = random.below(4);
            let wide = random.below(2) == 0;
            of.fill = Some(PlainNote::Fill(kind, random.below(3), wide, losses));
        }
        // A declined body is a pixel-less record's with a key.
        2 if empty => {
            let (key, kind) = [
                (b"levl", "Levels"),
                (b"PtFl", "Pattern Fill"),
                (b"SoCo", "Solid Color Fill"),
                (b"GdFl", "Gradient Fill"),
            ][random.below(4)];
            of.marks.blocks.insert(0, (*key, vec![0; 4]));
            of.declined = Some((*key, kind, text(random)));
        }
        _ => {}
    }
    of
}

/// Folders by id, of any nesting.
fn folders(random: &mut Random, count: usize) -> Vec<PlainFolder> {
    (1..=count as u32)
        .map(|id| {
            let parent = match random.below(8) {
                0 => 0,
                1 => random.below(id as usize) as u32,
                _ => id - 1,
            };
            (id, parent, [0, 0, 5][random.below(3)], 0)
        })
        .collect()
}

const MODES: [(u16, u16); 13] = [
    (3, 8),
    (3, 16),
    (3, 32),
    (1, 8),
    (1, 16),
    (1, 32),
    (4, 8),
    (4, 16),
    (9, 8),
    (9, 16),
    (3, 1),
    (7, 8),
    (1, 1),
];

fn file(random: &mut Random, (color, depth): (u16, u16)) -> File {
    File {
        large: random.below(4) == 0,
        canvas: (8, 9),
        depth,
        color,
        channels: 1 + random.below(8) as u16,
        merged: random.below(2) == 0,
        resources: Vec::new(),
        composite: vec![0, 0],
    }
}

#[test]
fn a_walk_is_reported_line_by_line_the_same() {
    let mut random = Random(41511);
    let (mut lines, mut blends, mut dissolved) = (0, 0, 0);
    for round in 0..60_000 {
        let mode = MODES[round % 10];
        let bytes = file(&mut random, mode).of(&[]);
        let layers: Vec<_> = (0..random.below(6))
            .map(|_| record(&mut random, false))
            .collect();
        let groups: Vec<_> = (0..random.below(4))
            .map(|_| record(&mut random, true))
            .collect();
        let (mut layers, mut groups) = (layers, groups);
        if matches!(mode, (3, 8) | (4, _)) {
            // An 8-bit RGB and a CMYK document hold every style, so no importer refuses one.
            for of in layers.iter_mut().chain(&mut groups) {
                of.style = of.style.clone().or(Ok(PlainNote::MaskAbsent));
            }
        }
        let (first, second) = (text(&mut random), format!("B{}", text(&mut random)));
        let relabelled = (random.below(2) == 0).then_some((first.as_str(), second.as_str()));
        let dividers = marks(&mut random);
        let count = [0, 1, 9, 12, 14][random.below(5)];
        let deep = folders(&mut random, count);
        let container = Container::read(&bytes).unwrap();
        let want = old::record_lines(
            &container,
            &layers,
            &groups,
            relabelled,
            &dividers,
            &deep,
            live::mode_name,
        )
        .numbered();
        let new =
            live::record_lines(&bytes, &layers, &groups, relabelled, &dividers, &deep).unwrap();
        for (new, want) in new.iter().zip(&want) {
            for (new, want) in new.iter().zip(want) {
                assert_eq!(new, want, "round {round}");
            }
            assert_eq!(
                new.len(),
                want.len(),
                "round {round}: {layers:?} {groups:?}"
            );
        }
        lines += want[0].len() + want[1].len();
        let has = |what: &str| want[0].iter().filter(|line| line.1.contains(what)).count();
        blends += has("has the blend key");
        dissolved += has("beyond the 10-level");
    }
    assert!(
        lines > 400_000 && blends > 5_000 && dissolved > 1_000,
        "{lines} {blends} {dissolved}"
    );
}

#[test]
fn a_file_is_reported_the_same_under_every_flag() {
    let mut random = Random(41512);
    let (mut kept, mut lost) = (0, 0);
    for round in 0..30_000 {
        let mut of = file(&mut random, MODES[round % 13]);
        // Colour samplers, kept, skipped or refused, an older resource, and a run that is not one.
        match random.below(6) {
            0 | 1 => {
                let count = random.below(13);
                let mut body = vec![0, 0, 0, [2, 2, 2, 1][random.below(4)]];
                body.extend((count as u32).to_be_bytes());
                for _ in 0..count {
                    body.extend([0, 0, 0, 1]);
                    body.extend((random.below(400) as u32).to_be_bytes());
                    body.extend((random.below(400) as u32).to_be_bytes());
                    body.extend([0, random.below(5) as u8, 0, 0, 0, 0]);
                }
                body.truncate(body.len() - random.below(20) / 19 * 3);
                of.resources = resource(1073, b"", &body);
            }
            2 => of.resources = resource(1038, b"", &[0; 8]),
            3 => of.resources = vec![1, 2, 3],
            _ => {}
        }
        let bytes = of.of(&[Record::named("a")]);
        let container = Container::read(&bytes).unwrap();
        let (spots, observation, _) = match container.color {
            9 => ((Vec::new(), 0, Vec::new()), None, Vec::new()),
            _ => records::spots(&bytes).unwrap(),
        };
        let mut flags: [bool; 5] = std::array::from_fn(|_| random.below(2) == 0);
        // Only a file read through `Container::profile` can be one without a profile.
        flags[4] &= live::kind(&bytes).unwrap() < 3;
        let texts = [text(&mut random), text(&mut random)];
        let texts = texts.each_ref().map(String::as_str);
        let want = old::file_lines(&container, flags, texts, (spots.1, spots.2, observation));
        assert_eq!(
            live::file_lines(&bytes, flags, texts).unwrap(),
            want,
            "{of:?} {flags:?}"
        );
        kept += want.1.len();
        lost += want.0.len();
    }
    assert!(kept > 30_000 && lost > 10_000, "{kept} {lost}");
}
