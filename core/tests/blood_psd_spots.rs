//! A PSD's spot channels read in `blood/` against the Rust they replaced (`common/psd_spot_oracle.rs`): the channels kept with their names
//! and inks, every sentence, and each plane's coverage, over files of every mode, depth, compression and list, with and without a merged
//! alpha, as a PSB too, cut at every length and spoilt; and the channel caps from both sides.

use doctored_core::blood::probe_psd_records as live;

use crate::psd_container_oracle::Container;
use crate::psd_record_inputs::{resource, some_bytes, File};
use crate::psd_spot_oracle::{self as spots, SpotRecords};
use crate::psd_spot_records_oracle::encode_resources;
use crate::random_bits::Random;
use crate::tiff_inputs::spoil;

fn plain(read: SpotRecords) -> live::Spots {
    let kept = read.kept.into_iter();
    let kept = kept.map(|(index, name, ink)| (index, name, ink.lab(), ink.solidity()));
    (kept.collect(), read.alpha, read.losses)
}

/// Holds a file's spot channels to the oracle's; answers how many are kept and the sentences.
fn same(bytes: &[u8], what: impl FnOnce() -> String) -> (usize, Vec<String>) {
    let got = live::spots(bytes);
    let want = Container::read(bytes).map(|container| {
        let read = container.spot_records();
        let plane = |saved: usize| container.spot_plane(saved, container.sample_bytes() as usize);
        let planes: Vec<_> = read
            .kept
            .iter()
            .map(|(saved, _, _)| *saved)
            .chain([60])
            .map(plane)
            .collect();
        let observation = read.observation();
        (plain(read), observation, planes)
    });
    assert_eq!(got, want, "{}", what());
    // A document keeps the sentence and counts its room.
    let room = |made: &Result<(live::Spots, Option<String>, _), String>| {
        let made = made.as_ref().ok()?;
        let said = made.0 .2.iter().chain(&made.1);
        Some(said.map(String::capacity).collect::<Vec<_>>())
    };
    assert_eq!(room(&got), room(&want));
    got.map_or_else(|_| (0, Vec::new()), |(read, _, _)| (read.0.len(), read.2))
}

const NAMES: [&str; 7] = [
    "PANTONE 185 C",
    "",
    "é漢🎨",
    "Spot 1",
    "Transparency",
    "a\0b",
    "a\0\0\0",
];

/// The saved channels' resources, whole or off.
fn resources(random: &mut Random, count: usize, led: bool) -> Vec<u8> {
    let inks: Vec<(&str, [f64; 3], u8)> = (0..count)
        .map(|_| {
            // Each limit of an ink, a step past it, or anywhere.
            let part = |random: &mut Random| match random.below(6) {
                0 => [-128.25, -128.0, 127.0, 127.25][random.below(4)],
                _ => random.below(1040) as f64 / 4.0 - 130.0,
            };
            let lightness = [random.below(440) as f64 / 4.0, 100.0, 100.25, -0.25];
            let lab = [
                lightness[random.below(9).saturating_sub(5)],
                part(random),
                part(random),
            ];
            (NAMES[random.below(7)], lab, random.below(104) as u8)
        })
        .collect();
    let mut out = encode_resources(&inks, led);
    if random.below(3) == 0 && !out.is_empty() {
        // A kind, a colour space or a version off in the DisplayInfo, which is the third.
        let find = |id: u16| {
            let id = id.to_be_bytes();
            out.windows(6)
                .position(|w| w[..4] == *b"8BIM" && w[4..] == id)
        };
        let at = find(1077).unwrap() + 12;
        let record = at + 4 + 13 * random.below(count + usize::from(led));
        match random.below(5) {
            0 => out[record + 12] = random.below(4) as u8,
            1 => out[record + 1] = random.below(9) as u8,
            2 => out[record + 2 + random.below(6)] = random.next() as u8,
            3 => out[at + 3] = 2,
            _ => out[record + 11] = 101,
        }
    }
    match random.below(12) {
        0 => out.extend(resource(1077, b"", &[0, 0, 0, 1])),
        1 => {
            // Only the Pascal names, in no one encoding.
            let mut body = Vec::new();
            for _ in 0..count + usize::from(led) {
                let name = some_bytes(random, 6);
                body.push(name.len() as u8);
                body.extend(name);
            }
            let display = [
                vec![0, 0, 0, 1],
                [0, 7, 19, 136, 0, 0, 0, 0, 0, 0, 0, 50, 2].repeat(count + usize::from(led)),
            ];
            out = [
                resource(1006, b"", &body),
                resource(1077, b"", &display.concat()),
            ]
            .concat();
        }
        _ => {}
    }
    out
}

/// One row as PackBits.
fn packed(random: &mut Random, width: usize) -> Vec<u8> {
    let (mut out, mut left) = (Vec::new(), width);
    while left > 0 {
        let n = 1 + random.below(left.min(128));
        if random.below(2) == 0 {
            out.push(n as u8 - 1);
            out.extend((0..n).map(|_| random.next() as u8));
        } else if n > 1 {
            out.extend([(257 - n) as u8, random.next() as u8]);
        } else {
            out.extend([128, 0, random.next() as u8]);
        }
        left -= n;
    }
    out
}

/// A composite of `channels` planes, `word` its compression.
fn composite(random: &mut Random, file: &File, word: u16) -> Vec<u8> {
    let mut out = word.to_be_bytes().to_vec();
    let (rows, width) = (
        usize::from(file.channels) * file.canvas.1 as usize,
        file.canvas.0 as usize * usize::from(file.depth / 8),
    );
    if word != 1 {
        out.extend((0..rows * width).map(|_| random.next() as u8));
        return out;
    }
    let rows: Vec<Vec<u8>> = (0..rows).map(|_| packed(random, width)).collect();
    for row in &rows {
        let count = (row.len() as u32).to_be_bytes();
        out.extend(&count[if file.large { 0 } else { 2 }..]);
    }
    out.extend(rows.concat());
    out
}

fn file(random: &mut Random) -> File {
    let color = [1, 3, 4, 8, 9, 7][[0, 1, 1, 2, 2, 3, 4, 5][random.below(8)]];
    let base = [0, 1, 0, 3, 4, 0, 0, 3, 1, 3][usize::from(color)];
    let merged = random.below(2) == 0;
    let count = random.below(4);
    // One more than the file has, now and then.
    let listed = count + random.below(9) / 8;
    let mut file = File {
        large: random.below(3) == 0,
        canvas: (1 + random.below(6) as u32, 1 + random.below(4) as u32),
        depth: [8, 16, 16, 8, 32][random.below(5)],
        color,
        channels: base + count as u16 + u16::from(merged),
        merged,
        resources: resources(random, listed, merged),
        composite: Vec::new(),
    };
    let word = [0, 0, 1, 1, 1, 2, 3, 4][random.below(8)];
    file.composite = composite(random, &file, word);
    file
}

#[test]
fn a_files_spot_channels_are_kept_and_reported_the_same() {
    let mut random = Random(41331);
    let (mut kept, mut met) = (0, std::collections::BTreeMap::<String, usize>::new());
    for round in 0..60_000 {
        let mut file = file(&mut random);
        if random.below(6) == 0 {
            let at = random.below(file.composite.len().max(1));
            file.composite.truncate(at);
        }
        // A record, so that its negative count says the first saved channel is the merged alpha.
        let records = [crate::psd_record_inputs::Record::named("L")];
        let (channels, said) = same(&file.of(&records), || format!("round {round}: {file:?}"));
        kept += channels;
        for text in said {
            let words: String = text.chars().filter(|c| !c.is_ascii_digit()).collect();
            *met.entry(words[words.rfind('”').unwrap_or(0)..].to_string())
                .or_default() += 1;
        }
    }
    assert!(kept > 10_000, "{kept}");
    for words in [
        "do not match its",
        "stores its ink in colour space",
        "an ink Doctored cannot hold",
        "is ZIP-compressed",
        "raw composite length mismatch",
        "truncated PSD RLE row",
        "trailing RLE data",
        "unsupported compression",
        "truncated PSD composite",
    ] {
        let count: usize = met
            .iter()
            .filter(|(k, _)| k.contains(words))
            .map(|(_, n)| n)
            .sum();
        assert!(
            count > 10 || words.contains("trailing"),
            "{words}: {met:#?}"
        );
    }
}

#[test]
fn a_file_cut_anywhere_or_spoilt_keeps_the_same_spot_channels() {
    let mut random = Random(41332);
    let records = [crate::psd_record_inputs::Record::named("L")];
    let mut kept = 0;
    for round in 0..4_000 {
        let file = file(&mut random);
        let bytes = file.of(&records);
        if round < 120 {
            for end in 0..bytes.len() {
                same(&bytes[..end], || format!("round {round} cut at {end}"));
            }
            for at in 0..bytes.len() {
                for value in [0, 255, bytes[at] ^ 1, random.next() as u8] {
                    let mut spoilt = bytes.clone();
                    spoilt[at] = value;
                    same(&spoilt, || format!("round {round}: {value} at {at}"));
                }
            }
        }
        for k in 0..50 {
            let mut spoilt = bytes.clone();
            spoil(&mut random, &mut spoilt);
            kept += same(&spoilt, || format!("round {round}, spoilt {k}")).0;
        }
    }
    assert!(kept > 12_000, "{kept}");
}

#[test]
fn a_runs_channels_meet_the_caps_the_same_from_both_sides() {
    let ink = ("S", [50.0, 0.0, 0.0], 40);
    for (count, canvas) in [
        (1, (1, 1)),
        (256, (1, 1)),
        (257, (1, 1)),
        (256, (0, 9)),
        (257, (0, 0)),
        (9, (10_000, 10_000)),
        (10, (10_000, 10_000)),
        (1, (u32::MAX, u32::MAX)),
        (2, (u32::MAX, 1 << 31)),
        (1, (30_000, 30_000)),
        (1, (30_001, 30_000)),
        (3, (20_000, 15_000)),
        (4, (20_000, 15_000)),
    ] {
        let run = encode_resources(&vec![ink; count], false);
        let got = live::spot_candidates(&run, count, false, canvas);
        let mut read = SpotRecords {
            kept: Vec::new(),
            alpha: count,
            losses: Vec::new(),
        };
        let resource = |id| {
            crate::psd_container_oracle::resource_in(&run, id)
                .ok()
                .flatten()
        };
        read.kept = spots::spot_candidates(resource, count, false, canvas, &mut read);
        assert_eq!(got, plain(read), "{count} {canvas:?}");
    }
    for n in [0, 1, 57] {
        let want = [
            spots::channel_limit_loss(n),
            spots::planes_unreadable_loss("é: why"),
        ];
        assert_eq!(live::spot_losses(n, "é: why"), want);
    }
}

#[test]
fn a_name_is_cut_at_the_same_character() {
    for letter in ["a", "é", "漢", "🎨"] {
        for lead in ["", "b", "bc", "bcd"] {
            for length in [0, 1, 65_530, 65_536, 65_537, 65_540, 70_000] {
                let name = format!("{lead}{}", letter.repeat(length / letter.len()));
                assert_eq!(live::native_name(&name), spots::native_name(&name));
            }
        }
    }
}
