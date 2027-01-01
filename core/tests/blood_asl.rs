//! Photoshop's style libraries (`.asl`) in `blood/` against the Rust they replaced (`common/asl_oracle.rs`, `asl_write_oracle.rs`): every
//! style, its blending and what is left out of it, in the same order and words, of libraries whole, odd, cut at every length and with
//! every byte spoilt; every library written, byte for byte, and read back; and the caps from both sides.

use doctored_core::blood::probe_psd_styles as live;
use doctored_core::style::LayerStyle;

use crate::asl_oracle as oracle;
use crate::asl_write_oracle::{self as writer, AslPreset};
use crate::blood_psd_styles::fixtures;
use crate::psd_descriptor_oracle::{self as descriptor, Descriptor, Item};
use crate::psd_style_inputs::{self as inputs, Reads};
use crate::random_bits::Random;
use crate::tiff_inputs::spoil;

/// What a library read as: each style's name, its style, its blending and what was left out.
fn shown(style: live::Style) -> String {
    let (name, style, blending, dropped) = style;
    let style = style.map(|s| format!("{} {s:?}", s.to_json()));
    format!("{name:?} {blending:?} {dropped:#?} {style:?}")
}

/// A library each way; answers the styles that were read and those that were not, or `None` of a refused one.
fn same(bytes: &[u8]) -> Option<[usize; 2]> {
    let got = live::asl_read(bytes);
    let want = oracle::read(bytes).map(|styles| {
        let style = |s: oracle::AslStyle| (s.name, s.style, s.blending, s.dropped);
        styles.into_iter().map(style).collect::<Vec<_>>()
    });
    let count = got.as_ref().ok().map(|styles| {
        let read = styles.iter().filter(|s| s.1.is_some()).count();
        [read, styles.len() - read]
    });
    let each = |r: Result<Vec<live::Style>, String>| {
        r.map(|styles| styles.into_iter().map(shown).collect::<Vec<_>>())
    };
    assert_eq!(each(got), each(want));
    count
}

fn object(class: &[u8], items: inputs::Items) -> Descriptor {
    Descriptor {
        class: class.to_vec(),
        items,
    }
}

/// A style record: an identity and a style, at times without what each must hold.
fn record(reads: &mut Reads, name: &str) -> Vec<u8> {
    let mut identity = Vec::new();
    if reads.odd > 0 && reads.random.below(40) == 0 {
        reads.put(&mut identity, b"Nm  ", Item::Long(1));
    }
    if reads.odd == 0 || reads.random.below(40) != 0 {
        identity.push((b"Nm  ".to_vec(), Item::Text(name.into())));
    }
    let mut styl = vec![(
        b"documentMode".to_vec(),
        Item::Object(object(b"documentMode", Vec::new())),
    )];
    let lefx = Item::Object(object(b"Lefx", reads.effects()));
    reads.put(&mut styl, b"Lefx", lefx);
    if reads.random.below(3) != 0 {
        let options = Item::Object(object(b"blendOptions", reads.blend_options()));
        reads.put(&mut styl, b"blendOptions", options);
    }
    let mut out = descriptor::write(&object(b"null", identity));
    out.extend(descriptor::write(&object(b"Styl", styl)));
    out
}

/// A library of `records`, its lengths counting their padding or not, over a pattern section.
fn library(random: &mut Random, patterns: &[u8], records: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0, 2];
    out.extend(b"8BSL");
    out.extend([0, 3]);
    out.extend((patterns.len() as u32).to_be_bytes());
    out.extend(patterns);
    out.extend((records.len() as u32).to_be_bytes());
    for record in records {
        let mut record = record.clone();
        if random.below(2) == 0 {
            record.resize(record.len().next_multiple_of(4), 0);
        }
        out.extend((record.len() as u32).to_be_bytes());
        out.extend(record);
        if random.below(9) != 0 {
            out.resize(out.len().next_multiple_of(4), 0);
        }
    }
    out
}

const NAMES: [&str; 4] = ["Soft Drop", "", "Стиль \u{1F3A8}", "a/b: c"];

fn any_library(random: &mut Random, odd: usize, most: usize) -> Vec<u8> {
    let patterns = inputs::table().concat();
    let mut reads = Reads::new(random.next(), odd, 0);
    let records: Vec<Vec<u8>> = (0..1 + random.below(most))
        .map(|_| record(&mut reads, NAMES[random.below(4)]))
        .collect();
    library(random, &patterns, &records)
}

#[test]
fn libraries_read_the_same_whole_and_spoilt() {
    let mut random = Random(41221);
    let (mut met, mut refused) = ([[0; 2]; 3], 0);
    for round in 0..9_000 {
        let bytes = any_library(&mut random, [0, 90, 12][round % 3], 3);
        match same(&bytes) {
            Some([read, not]) => {
                met[round % 3][0] += read;
                met[round % 3][1] += not;
            }
            None => refused += 1,
        }
        for _ in 0..12 {
            let mut spoilt = bytes.clone();
            spoil(&mut random, &mut spoilt);
            refused += usize::from(same(&spoilt).is_none());
        }
    }
    assert!(
        met[0][0] > 2_500 && met[1][0] > 2_500 && met[2][0] > 1_500,
        "{met:?}"
    );
    assert!(met[2][1] > 500 && refused > 10_000, "{met:?} {refused}");
}

#[test]
fn a_library_reads_the_same_cut_anywhere_and_with_any_byte_spoilt() {
    let mut random = Random(41222);
    let (mut length, mut read, mut refused) = (0, 0, 0);
    let mut met = |bytes: &[u8]| match same(bytes) {
        Some(_) => read += 1,
        None => refused += 1,
    };
    for _ in 0..14 {
        let bytes = loop {
            let mut reads = Reads::new(random.next(), 0, 0);
            let records = [record(&mut reads, "One"), record(&mut reads, "Two")];
            let bytes = library(&mut random, &inputs::table()[0], &records);
            if (600..4200).contains(&bytes.len()) {
                break bytes;
            }
        };
        length += bytes.len();
        for end in 0..bytes.len() {
            met(&bytes[..end]);
        }
        for at in 0..bytes.len() {
            for value in [0, 255, bytes[at] ^ 1, bytes[at] ^ 0x20] {
                let mut spoilt = bytes.clone();
                spoilt[at] = value;
                met(&spoilt);
            }
        }
    }
    assert!(
        length > 15_000 && read > 30_000 && refused > 20_000,
        "{length} {read} {refused}"
    );
}

#[test]
fn the_fixtures_libraries_read_the_same_whole_and_spoilt() {
    let mut random = Random(41223);
    let mut count = 0;
    for (name, bytes) in fixtures() {
        if !name.ends_with(".asl") {
            continue;
        }
        let met = same(&bytes).unwrap_or_else(|| panic!("{name} does not read"));
        count += met[0];
        for end in (0..bytes.len()).step_by(97) {
            same(&bytes[..end]);
        }
        for _ in 0..800 {
            let mut spoilt = bytes.clone();
            spoil(&mut random, &mut spoilt);
            same(&spoilt);
        }
    }
    assert!(count > 15, "{count}");
}

#[test]
fn a_librarys_caps_are_the_same_from_both_sides() {
    let mut random = Random(41224);
    let mut reads = Reads::new(7, 0, 0);
    let one = [record(&mut reads, "One")];
    let whole = library(&mut random, &[], &one);
    // The styles' count stands after an empty section.
    let counted = |count: u32| {
        let mut bytes = whole.clone();
        bytes[12..16].copy_from_slice(&count.to_be_bytes());
        bytes
    };
    for count in [0, 1, 2, 999, 1000, 1001, u32::MAX] {
        same(&counted(count));
    }
    let empty = library(&mut random, &[], &vec![one[0].clone(); 1000]);
    assert!(same(&empty).is_some());
    // 64 MiB is read and a byte more is not.
    let mut bytes = whole.clone();
    bytes.resize(64 << 20, 0);
    assert!(same(&bytes).is_some());
    bytes.push(0);
    assert!(same(&bytes).is_none());
    for head in [
        &b""[..],
        b"\0",
        b"\0\x02",
        b"\0\x02\x38BSL",
        b"\0\x038BSL\0\x03",
        b"\0\x028BSL\0\x04",
    ] {
        assert!(same(head).is_none());
    }
}

// --------------------------------------------------------------- written --

fn presets(random: &mut Random, count: usize) -> Vec<live::Preset> {
    (0..count)
        .map(|_| {
            let blending = (random.below(2) == 0)
                .then(|| (inputs::mode(random), [0.0, 1.0, 0.37, 0.5][random.below(4)]));
            let name = NAMES[random.below(4)].to_string();
            (name, inputs::style(random), blending)
        })
        .collect()
}

fn same_written(presets: &[live::Preset]) -> Result<(Vec<u8>, Vec<String>), String> {
    let given: Vec<AslPreset> = presets
        .iter()
        .map(|(name, style, blending)| AslPreset {
            name: name.clone(),
            style: style.clone(),
            blending: *blending,
        })
        .collect();
    let (got, want) = (live::asl_write(presets), writer::write(&given));
    assert!(got == want, "{:?}", got.map(|g| g.1));
    got
}

#[test]
fn libraries_are_written_byte_for_byte_and_read_back() {
    let mut random = Random(41225);
    let (mut styles, mut skipped, mut refused) = (0, 0, 0);
    for _ in 0..3_500 {
        let count = random.below(5);
        let presets = presets(&mut random, count);
        match same_written(&presets) {
            Ok((bytes, left)) => {
                skipped += left.len();
                let met = same(&bytes).expect("a library written here reads");
                assert_eq!(met[0] + met[1], count - left.len());
                styles += met[0];
            }
            Err(_) => refused += 1,
        }
    }
    assert!(
        styles > 1_000 && skipped > 300 && refused > 300,
        "{styles} {skipped} {refused}"
    );
}

#[test]
fn a_written_librarys_caps_are_the_same_from_both_sides() {
    let plain = |opacity: f32| {
        let mut style = LayerStyle::default();
        style.fill_opacity = opacity;
        ("Plain".to_string(), style, None)
    };
    for count in [1000, 1001] {
        let presets: Vec<_> = (0..count).map(|i| plain(i as f32 / 2000.0)).collect();
        assert_eq!(same_written(&presets).is_ok(), count == 1000);
    }
    // 63 tiles of 512 × 512 are 63 MiB, and the 64th's is past the cap.
    let tile = |i: u32| {
        let pixels = format!("{}", i);
        let mut rgba = vec![0u8; 512 * 512 * 4];
        rgba[..pixels.len()].copy_from_slice(pixels.as_bytes());
        let pattern = doctored_core::style::Pattern {
            source: doctored_core::style::PatternSource::Custom {
                name: pixels.clone(),
            },
            tile: live::shared(doctored_core::style::PatternTile {
                width: 512,
                height: 512,
                rgba: rgba.into(),
                samples: None,
            }),
        };
        let overlay = doctored_core::style::PatternOverlay {
            fill: doctored_core::style::PatternFill {
                pattern,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut style = LayerStyle::default();
        style.effects = vec![doctored_core::style::Effect::PatternOverlay(overlay)];
        (pixels, style, None)
    };
    for count in [63, 64] {
        let presets: Vec<_> = (0..count).map(tile).collect();
        assert_eq!(same_written(&presets).is_ok(), count == 63);
    }
}
