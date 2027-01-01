//! The walk of a PSD's layer records in `blood/` against the Rust it replaced (`common/psd_group_records_oracle.rs`): every record's state,
//! channels, mask, markers and bodies, the folders' pairing, the metadata view byte for byte, and every refusal's words, over the records
//! of every layered fixture and of files written here in every colour mode and depth and as a PSB; cut at every length, with each of their
//! lengths and counts at its edges and every byte of small ones spoilt, and spoilt at random; and each cap from both sides.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use doctored_core::blood::probe_psd_records::{self as live, Kind};
use doctored_core::blood::probe_psd_styles::{fill_decode, read_tables, FxColours};

use crate::psd_container_oracle::Container;
use crate::psd_group_records_oracle::{Record as Framed, Walk};
use crate::psd_paths_oracle::run_paths;
use crate::psd_raster_masks_oracle::MaskRecord;
use crate::psd_record_inputs::{self as inputs, info, Record};
use crate::random_bits::Random;
use crate::tiff_inputs::spoil;

fn state<'a>(r: &Framed<'a>, folder: bool) -> live::State<'a> {
    let g = &r.group;
    live::State {
        // A layer's own are the other reader's (`psd_layer_records`).
        opacity: if folder { g.opacity.to_bits() } else { 0 },
        blend: g.blend,
        flags: if folder {
            [g.visible, g.open, g.clipped, g.scene]
        } else {
            [false; 4]
        },
        parent: g.parent,
        mask: format!("{:?}", g.mask),
        features: g.features.predicates(),
        locks: g.features.locks(),
        adjustment: g.features.adjustment_key(),
        label: g.label,
        reference: g.reference,
        bodies: [g.shmd, g.vmsk, g.bake],
    }
}

/// Whether a fill's body decodes, of a file without a profile or patterns (`psd_fill_layer`, whose own test has every fill).
fn decodes(r: &Framed<'_>, color: u16) -> bool {
    let colours = match color {
        4 => FxColours::Cmyk,
        _ => FxColours::Rgb(None),
    };
    let (key, body) = r.adjustment_block.unwrap();
    fill_decode(key, body, &read_tables(&[]), colours).is_ok()
}

fn wanted<'a>(info: &'a [u8], kind: Kind) -> Result<live::Walk<'a>, String> {
    let room = (kind.canvas, kind.path_anchors);
    let mut walk = Walk::read(info, kind.sample_bytes, room, kind.large, kind.color)?;
    // What the decoding after the walk did to a shape layer whose fill does not decode: it stays its pixels, without its vector mask.
    for r in &mut walk.layers {
        let shape = r.fill_record && r.group.vmsk.is_some() && !r.pixels.is_empty();
        if shape && !decodes(r, kind.color) {
            r.group.vmsk = None;
            r.group.mask = MaskRecord::Dropped(
                "vector, real-user (-3), or advanced mask behavior is unsupported",
            );
        }
    }
    let layer = |r: &Framed<'a>| {
        let channels = r.pixels.channels.iter().map(|c| (c.kind, c.bytes));
        (state(r, false), r.pixels.bounds, channels.collect())
    };
    Ok(live::Walk {
        groups: walk.groups.iter().map(|r| state(r, true)).collect(),
        layers: walk.layers.iter().map(layer).collect(),
        dividers: walk.divider_features.predicates(),
        background: walk.bottom.as_ref().map(|b| b.background),
        view: walk.metadata_psd(),
    })
}

/// How often each answer was met: a whole walk, or a refusal by its words without their numbers.
#[derive(Default)]
struct Met(BTreeMap<String, usize>);

impl Met {
    /// Holds the walk to the oracle's. What a record's blocks hold is decoded after it, and clears markers of it; the files here hold
    /// bodies no codec reads, but for the settings in `carried`.
    fn same(&mut self, info: &[u8], kind: Kind, what: impl FnOnce() -> String) -> bool {
        let (got, want) = (live::walk(info, kind), wanted(info, kind));
        let (got, want) = (got.map(uncarried), want.map(uncarried));
        if got != want {
            let first = got.as_ref().ok().zip(want.as_ref().ok()).map(|(g, w)| {
                let at = g.layers.iter().zip(&w.layers).position(|(a, b)| a != b);
                let group = g.groups.iter().zip(&w.groups).position(|(a, b)| a != b);
                let layer = at.map(|i| (i, &g.layers[i], &w.layers[i]));
                format!(
                    "{layer:?}\n{:?}",
                    group.map(|i| (i, &g.groups[i], &w.groups[i]))
                )
            });
            panic!(
                "{} {kind:?}: {first:?} {:?} {:?}",
                what(),
                got.err(),
                want.err()
            );
        }
        let answer = match &got {
            Ok(_) => "read".into(),
            Err(why) => why.replace(|c: char| c.is_ascii_digit(), ""),
        };
        *self.0.entry(answer).or_default() += 1;
        got.is_ok()
    }

    fn count(&self, holding: &str) -> usize {
        let met = self.0.iter().filter(|(answer, _)| answer.contains(holding));
        met.map(|(_, count)| count).sum()
    }

    fn holds(&self, least: usize, answers: &[&str]) {
        for answer in answers {
            assert!(self.count(answer) >= least, "{answer}: {:#?}", self.0);
        }
    }
}

/// The sentences a codec that reads a record's block takes away, left out of both: those of the styles, the adjustments and the fills.
const CARRIED: [&str; 8] = [
    "has layer-style metadata",
    "has adjustment/fill metadata",
    "Blend If range",
    "knockout",
    "fill-opacity",
    "clipping/interior blending",
    "additional clipping blending",
    "declares its raster pixels irrelevant",
];

fn uncarried(mut walk: live::Walk<'_>) -> live::Walk<'_> {
    let clear = |(losses, observations): &mut (Vec<String>, Vec<String>)| {
        for said in [losses, observations] {
            said.retain(|text| !CARRIED.iter().any(|held| text.contains(held)));
        }
    };
    walk.groups.iter_mut().for_each(|g| clear(&mut g.features));
    walk.layers
        .iter_mut()
        .for_each(|l| clear(&mut l.0.features));
    clear(&mut walk.dividers);
    walk
}

const CANVAS: (u32, u32) = (16, 12);

fn kind(random: &mut Random) -> Kind {
    Kind {
        canvas: CANVAS,
        path_anchors: [0, 0, 0, 65_530, 65_536][random.below(5)],
        sample_bytes: [1, 2, 4][random.below(3)],
        large: random.below(3) == 0,
        color: [1, 3, 3, 4, 9, 8][random.below(6)],
    }
}

#[test]
fn records_of_every_kind_are_walked_the_same() {
    let (mut random, mut met) = (Random(41301), Met::default());
    for round in 0..60_000 {
        let kind = kind(&mut random);
        let deep = [3, 3, 14][round % 3];
        let odd = [0, 30][round % 2];
        let records = inputs::records(&mut random, CANVAS, kind.color, (deep, odd));
        let bytes = info(&records, kind.large).bytes;
        met.same(&bytes, kind, || format!("round {round}: {records:?}"));
    }
    assert!(met.count("read") > 20_000, "{:#?}", met.0);
    met.holds(
        15,
        &[
            "unknown or duplicate channel ID",
            "too many channels",
            "-bit-length block",
            "odd PSD additional layer block",
            "invalid PSD additional layer signature",
            "nested section-divider",
            "unsupported PSD section-divider length",
            "unknown PSD section-divider type",
            "duplicate PSD section-divider",
            "invalid PSD section-divider blend signature",
            "unsupported PSD group blend key",
            "unsupported compression",
            "bounding divider has an unsupported mask",
            "unmatched closing divider",
            "missing its closing divider",
            "Unicode name exceeds",
        ],
    );
}

#[test]
fn records_are_walked_the_same_cut_anywhere_and_with_anything_spoilt() {
    let (mut random, mut met) = (Random(41302), Met::default());
    let (mut cuts, mut places) = (0, 0);
    for round in 0..260 {
        let kind = kind(&mut random);
        let records = inputs::records(&mut random, CANVAS, kind.color, (3, 0));
        let whole = info(&records, kind.large);
        let bytes = &whole.bytes;
        for end in 0..bytes.len() {
            met.same(&bytes[..end], kind, || {
                format!("round {round} cut at {end}")
            });
        }
        cuts += bytes.len();
        for &(at, width) in &whole.sizes {
            places += 1;
            let held = bytes[at..at + width]
                .iter()
                .fold(0u64, |v, b| v << 8 | u64::from(*b));
            for value in [
                0,
                1,
                held.wrapping_sub(1),
                held + 1,
                held + 2,
                held + 4,
                0x7FFF,
                0x8000,
                0xFFFF,
                0xFFFF_FFFF,
                0x8000_0000,
                u64::MAX,
                u64::MAX - at as u64,
            ] {
                let mut spoilt = bytes.clone();
                spoilt[at..at + width].copy_from_slice(&value.to_be_bytes()[8 - width..]);
                met.same(&spoilt, kind, || format!("round {round}: {value} at {at}"));
            }
        }
        if round < 40 && bytes.len() < 1500 {
            for at in 0..bytes.len() {
                for value in [0, 255, bytes[at] ^ 1, bytes[at] ^ 0x80, random.next() as u8] {
                    let mut spoilt = bytes.clone();
                    spoilt[at] = value;
                    met.same(&spoilt, kind, || format!("round {round}: {value} at {at}"));
                }
            }
        }
    }
    assert!(cuts > 60_000 && places > 4_000, "{cuts} {places}");
    met.holds(
        20,
        &[
            "read",
            "truncated PSD layer record",
            "omits compression",
            "blend signature",
        ],
    );
}

#[test]
fn spoilt_records_are_walked_the_same() {
    let (mut random, mut met) = (Random(41303), Met::default());
    for round in 0..7_000 {
        let kind = kind(&mut random);
        let records = inputs::records(&mut random, CANVAS, kind.color, (4, 0));
        let bytes = info(&records, kind.large).bytes;
        for k in 0..40 {
            let mut spoilt = bytes.clone();
            spoil(&mut random, &mut spoilt);
            met.same(&spoilt, kind, || format!("round {round}, spoilt {k}"));
        }
    }
    met.holds(300, &["read", "truncated PSD layer record", "unclaimed"]);
}

fn rgb() -> Kind {
    Kind {
        canvas: CANVAS,
        path_anchors: 0,
        sample_bytes: 1,
        large: false,
        color: 3,
    }
}

/// `deep` folders, each in the one before.
fn nested(deep: usize, masked: bool) -> Vec<Record> {
    let mut out = vec![Record::named("</Layer group>").divider(3); deep];
    for _ in 0..deep {
        let mut r = Record::named("").divider(1);
        if masked {
            r.channels.push((-2, 0, vec![1]));
            r.mask = [[0; 4], [0; 4], [0, 0, 0, 1], [0, 0, 0, 1], [255, 0, 0, 0]].concat();
        }
        out.push(r);
    }
    out
}

#[test]
fn each_limit_of_the_walk_refuses_the_same_from_both_sides() {
    let mut met = Met::default();
    let mut same = |records: &[Record], read: bool| {
        let bytes = info(records, false).bytes;
        assert_eq!(met.same(&bytes, rgb(), || "a limit".into()), read);
    };
    for masked in [false, true] {
        for deep in [9, 10, 11, 127, 128, 129] {
            same(&nested(deep, masked), deep <= 128);
        }
    }
    let layer = Record::named("");
    same(&vec![layer.clone(); 1024], true);
    same(&vec![layer.clone(); 1025], false);
    same(&vec![layer.clone(); 2048], false);
    same(&vec![layer.clone(); 2049], false);
    // 1,023 layers in a folder are as many rows as a document holds.
    for (layers, read) in [(1023, true), (1024, false)] {
        let mut records = vec![Record::named("").divider(3)];
        records.extend(vec![layer.clone(); layers]);
        records.push(Record::named("").divider(2));
        same(&records, read);
    }
    // The blocks of a file, and the bytes around and in them.
    for (blocks, read) in [(65_536, true), (65_537, false)] {
        let mut r = layer.clone();
        r.blocks = vec![(*b"8BIM", *b"abcd", Vec::new()); blocks];
        same(&[layer.clone(), r], read);
    }
    for (over, read) in [(0, true), (2, false)] {
        let mut r = layer.clone();
        // The mask's and the ranges' lengths, an empty name of four bytes, the same of the first record, and a block's head.
        r = r.with(b"abcd", vec![0; (64 << 20) - 12 - 12 - 12 + over]);
        same(&[layer.clone(), r], read);
    }
    // 400 million pixels of layers, each folder one.
    let big = |w, h| Record {
        rect: [0, 0, h, w],
        ..layer.clone()
    };
    let mut full = vec![big(10_000, 10_000); 4];
    same(&full, true);
    full.push(big(1, 1));
    same(&full, false);
    let mut full = vec![big(10_000, 10_000); 3];
    full.push(big(9_999, 10_000));
    full.push(big(9_999, 1));
    full.extend(nested(1, false));
    same(&full, true);
    full.push(big(1, 1));
    same(&full, false);
    same(&[big(30_000, 1), big(1, 30_000)], true);
    same(&[big(30_001, 1)], false);
    met.holds(
        1,
        &[
            "nesting exceeds",
            "-row native layer limit",
            "too many layer records",
            "-block limit",
            "MiB limit",
            "MP native limit",
        ],
    );
}

/// The anchors of the vector masks a file carries, with its paths' own, at the document's cap from both sides: one past it is drawn or
/// dropped.
#[test]
fn the_vector_masks_share_the_documents_anchors_the_same() {
    let (mut random, mut met) = (Random(41304), Met::default());
    let mut carried = [0; 3];
    for round in 0..4_000 {
        let mut kind = kind(&mut random);
        kind.path_anchors = 65_536 - random.below(16);
        let mut records = Vec::new();
        for _ in 0..1 + random.below(4) {
            let body = inputs::even(inputs::vmsk(&mut random, CANVAS));
            let mut r = Record::named("").with(b"vmsk", body);
            if random.below(3) == 0 {
                r = r.with(
                    [b"SoCo", b"GdFl", b"PtFl", b"levl"][random.below(4)],
                    Vec::new(),
                );
            }
            records.push(r);
        }
        let bytes = info(&records, kind.large).bytes;
        met.same(&bytes, kind, || format!("round {round}"));
        for layer in live::walk(&bytes, kind).unwrap().layers {
            let [_, vmsk, bake] = layer.0.bodies;
            carried[if vmsk.is_some() {
                0
            } else if bake.is_some() {
                1
            } else {
                2
            }] += 1;
        }
    }
    assert!(carried.iter().all(|&n| n > 800), "{carried:?}");
}

fn gather(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            gather(&path, out);
        } else if path.extension().is_some_and(|e| {
            ["psd", "psb", "tif", "tiff"]
                .iter()
                .any(|known| e == *known)
        }) {
            out.push(path);
        }
    }
}

#[test]
fn the_records_of_every_fixture_are_walked_the_same() {
    let mut files = Vec::new();
    gather(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &mut files,
    );
    files.sort();
    let (mut random, mut met, mut walked) = (Random(41305), Met::default(), 0);
    for file in &files {
        let bytes = std::fs::read(file).unwrap();
        let Ok(container) = Container::read(&bytes) else {
            continue;
        };
        let Ok(info) = container.layer_info() else {
            continue;
        };
        let canvas = (container.width, container.height);
        let (paths, _) = run_paths(container.resources, canvas);
        let kind = Kind {
            canvas,
            path_anchors: paths.iter().map(|p| p.shape.anchor_count()).sum(),
            sample_bytes: container.sample_bytes(),
            large: container.kind.large(),
            color: container.color,
        };
        walked +=
            usize::from(met.same(info, kind, || file.display().to_string()) && !info.is_empty());
        // The records, whose channels' data most of a file is.
        let front = info.len().min(40_000);
        for k in 0..if info.len() > 300_000 { 20 } else { 200 } {
            let mut head = info[..front].to_vec();
            spoil(&mut random, &mut head);
            head.extend_from_slice(&info[front..]);
            met.same(&head, kind, || format!("{} spoilt {k}", file.display()));
        }
    }
    assert!(walked > 100, "{walked} of {}", files.len());
    met.holds(500, &["read", "truncated PSD layer record"]);
}
