//! The byte native file's reader in Blood (`blood/drdc_read.blood`, `native_words.blood`) against the Rust it replaced
//! (`common/drdc_read_oracle.rs`): whole files of every version and word without a retained source, each cut at every length, each byte
//! and number spoilt, what each says and every refusal; then the checks of a word, of a last table and of sums, by themselves.

use std::collections::BTreeMap;
use std::os::unix::fs::FileExt;
use std::panic::resume_unwind;
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;

use doctored_core::blood::probe_drdc_read as live;
use doctored_core::doc::{DrDocument, LayerKind};
use doctored_core::doc_guide::GuideOrientation;
use doctored_core::icc::IccProfile;
use doctored_core::job_control::DrJobControl;
use doctored_core::style::GlobalLight;

use crate::drdc_inputs::{any, file, one_in, spoil};
use crate::drdc_read_oracle::{self as oracle, FileRead, BEYOND};
use crate::native_inputs::Table;
use crate::random_bits::Random;

/// How often each sentence was heard, its numbers left out.
#[derive(Default)]
struct Heard(BTreeMap<String, usize>);

impl Heard {
    fn note<T>(&mut self, made: &Result<T, String>) {
        let why = made.as_ref().err().map_or("opened", String::as_str);
        // What `serde_json` and `png` say besides goes on past these.
        let why = why.split_inclusive(": ").take(2).collect::<String>();
        let why = why.replace(|c: char| c.is_ascii_digit(), "");
        *self.0.entry(why).or_default() += 1;
    }
    fn each(&self, sentences: &[&str], least: usize) {
        for why in sentences {
            let heard = self.0.get(*why).copied().unwrap_or(0);
            assert!(heard >= least, "{why}: {heard} of {:#?}", self.0);
        }
    }
}

/// What the document says, against what the file did.
fn same(made: &DrDocument, said: &FileRead, case: &dyn Fn() -> String) {
    assert_eq!((made.width, made.height), said.size, "{}", case());
    let light = said
        .light
        .map(|(angle, altitude)| GlobalLight { angle, altitude }.sane());
    assert_eq!(made.global_light, light.unwrap_or_default(), "{}", case());
    assert_eq!(made.layers.len(), said.layers.len(), "{}", case());
    for (got, want) in made.layers.iter().zip(&said.layers) {
        let held = &got.mask_properties;
        let mask = got.mask.as_ref().map(|m| (m.dimensions(), m.samples()));
        let mut read = want.clone();
        read.meta = got.meta.as_deref().map(str::to_string);
        assert_eq!(
            (
                &got.name,
                got.offset,
                got.opacity.to_bits(),
                got.blend.to_c()
            ),
            (&want.name, want.offset, want.opacity, want.blend),
            "{}",
            case()
        );
        assert_eq!(read, *want, "{}", case());
        assert_eq!(
            (got.pixels.dimensions(), mask),
            (want.size, want.mask.clone()),
            "{}",
            case()
        );
        assert_eq!(
            (
                got.visible,
                got.mask_enabled,
                got.clipped,
                got.open,
                got.style.is_some()
            ),
            (
                want.visible,
                want.mask_enabled,
                want.clipped,
                want.open,
                want.styled
            ),
            "{}",
            case()
        );
        assert_eq!(
            (
                held.offset,
                held.linked,
                held.density.to_bits(),
                held.feather.to_bits()
            ),
            (want.mask_offset, want.linked, want.density, want.feather),
            "{}",
            case()
        );
        assert_eq!(
            (
                held.outside_coverage,
                got.kind == LayerKind::Group,
                got.depth,
                got.locks,
                got.link
            ),
            (want.outside, want.group, want.depth, want.locks, want.link),
            "{}",
            case()
        );
        assert_eq!(
            (got.label, got.reference),
            (want.label, want.reference),
            "{}",
            case()
        );
        assert!(want.id.is_none_or(|id| id == got.id), "{}", case());
    }
    let channels = made.channels.iter().map(|c| oracle::ChannelRead {
        name: c.name.clone(),
        color: c.overlay_color,
        opacity: c.overlay_opacity.to_bits(),
        selected: c.color_indicates_selected,
        ink: c
            .spot
            .map(|ink| (ink.lab().map(f64::to_bits), ink.solidity())),
    });
    assert_eq!(channels.collect::<Vec<_>>(), said.channels, "{}", case());
    let ppi = [made.resolution.x.to_bits(), made.resolution.y.to_bits()];
    assert_eq!(ppi, said.resolution, "{}", case());
    let profile = said.profile.as_deref().and_then(IccProfile::parse);
    let profile = profile.map_or_else(IccProfile::srgb, Arc::new);
    assert_eq!(made.profile.bytes(), profile.bytes(), "{}", case());
    let held = &made.metadata;
    let packets = [&held.exif, &held.xmp, &held.iptc].map(|p| p.as_deref().map(<[u8]>::to_vec));
    assert_eq!(packets, said.packets, "{}", case());
    let origin = [made.ruler_origin.0.to_bits(), made.ruler_origin.1.to_bits()];
    assert_eq!(origin, said.origin, "{}", case());
    // The model's order, each place once.
    let mut guides = said.guides.clone();
    guides
        .sort_by(|a, b| (a.0.cmp(&b.0)).then(f64::from_bits(a.1).total_cmp(&f64::from_bits(b.1))));
    guides.dedup_by(|a, b| a.0 == b.0 && f64::from_bits(a.1) == f64::from_bits(b.1));
    let found = made.guides.iter().map(|g| {
        let across = g.orientation == GuideOrientation::Vertical;
        (u8::from(across), g.position.to_bits())
    });
    assert_eq!(found.collect::<Vec<_>>(), guides, "{}", case());
    let comps = said.comps.as_ref().map_or(0, |(comps, _)| comps.len());
    let marked = said
        .background
        .map(|(index, role)| (made.layers[index].id, role));
    let held = [comps, said.paths.0.len()];
    let want = (said.samplers.clone(), held, said.linear, marked);
    assert_eq!(live::rest(made), want, "{}", case());
    for (layer, warp) in said.warps.iter().map(|w| (&made.layers[w.layer], w)) {
        let held = layer.warp.as_ref().expect("the layer has its warp");
        let displacements = held.field.displacements.iter().map(|d| d.map(f64::to_bits));
        assert!(
            displacements.eq(warp.displacements.iter().copied()),
            "{}",
            case()
        );
    }
    let pictured = made.layers.iter().filter(|l| l.generated.is_some()).count();
    assert_eq!(pictured, said.variations.len(), "{}", case());
}

/// Opens `bytes` both ways.
struct Opened {
    _folder: tempfile::TempDir,
    path: String,
    file: std::fs::File,
    len: usize,
    heard: Heard,
    opened: usize,
    beyond: usize,
}

/// What may be said of a file whose records and tables are right: its planes do not decode, or a warp's layer is no plain raster.
const LATER: [&str; 3] = [
    "failed to decode ",
    "decoded layer dimensions changed after preflight",
    "WARP pixel target must be plain raster",
];

impl Opened {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a file");
        Opened {
            file: std::fs::File::create(&path).unwrap(),
            len: 0,
            path: path.to_str().unwrap().into(),
            _folder: folder,
            heard: Heard::default(),
            opened: 0,
            beyond: 0,
        }
    }

    /// Makes `bytes` the whole file, in place: to cut it to nothing and make it again each time is most of a test's time, and another
    /// program busy on the disk makes that ten times as long.
    fn put(&mut self, bytes: &[u8]) {
        self.file.write_all_at(bytes, 0).unwrap();
        if bytes.len() < self.len {
            self.file.set_len(bytes.len() as u64).unwrap();
        }
        self.len = bytes.len();
    }

    fn both(&mut self, bytes: &[u8]) {
        self.put(bytes);
        let (made, _) = live::open(&self.path, None, &DrJobControl::default());
        let said = oracle::parse(bytes);
        let case = || bytes.escape_ascii().to_string();
        match (&made, &said) {
            (_, Err(why)) if why == BEYOND => self.beyond += 1,
            (Ok(made), Ok(said)) => {
                same(made, said, &case);
                self.opened += 1;
            }
            (Err(why), Ok(_)) => {
                assert!(
                    LATER.iter().any(|later| why.starts_with(later)),
                    "{why}: {}",
                    case()
                )
            }
            (made, Err(why)) => {
                assert_eq!(made.as_ref().err(), Some(why), "{}", case());
            }
        }
        self.heard.note(&said);
    }
}

/// Several [`Opened`] at once, each with a file of its own, that take the files they are handed as they come: another program that
/// flushes the disk holds up every write, and a thread that only waits leaves the processor to the others.
struct Openers {
    files: mpsc::SyncSender<Vec<u8>>,
    at_work: Vec<JoinHandle<Opened>>,
}

impl Openers {
    fn new() -> Self {
        let (files, waiting) = mpsc::sync_channel::<Vec<u8>>(64);
        let waiting = Arc::new(Mutex::new(waiting));
        let work = || {
            let waiting = waiting.clone();
            std::thread::spawn(move || {
                let mut opened = Opened::new();
                loop {
                    let next = waiting.lock().unwrap().recv();
                    let Ok(bytes) = next else { return opened };
                    opened.both(&bytes);
                }
            })
        };
        Openers {
            files,
            at_work: (0..6).map(|_| work()).collect(),
        }
    }

    /// Every one of them gone is a failure, which [`Openers::done`] tells.
    fn both(&mut self, bytes: &[u8]) {
        let _ = self.files.send(bytes.to_vec());
    }

    /// What they opened and heard, all together; what one of them failed with fails the test.
    fn done(self) -> Opened {
        drop(self.files);
        let mut all = Opened::new();
        for each in self.at_work {
            let each = each.join().unwrap_or_else(|why| resume_unwind(why));
            all.opened += each.opened;
            all.beyond += each.beyond;
            for (why, count) in each.heard.0 {
                *all.heard.0.entry(why).or_default() += count;
            }
        }
        all
    }
}

/// Every version with every word that may stand in it and needs no source, one by one and together.
fn files(random: &mut Random) -> Vec<Table> {
    let mut made = Vec::new();
    for version in 1..=10 {
        made.push(file(random, version, &[]));
        made.push(file(random, version, &[45]));
        for word in [113, 112, 92, 91, 74, 59, 53, 43, 41, 38, 28] {
            made.push(file(random, version, &[45, word]));
        }
        for word in [43, 41, 38, 28] {
            made.push(file(random, version, &[word]));
        }
        made.push(file(random, version, &[43, 41, 38]));
        made.push(file(
            random,
            version,
            &[45, 113, 112, 91, 74, 59, 43, 41, 38],
        ));
    }
    made.push(file(
        random,
        10,
        &[45, 113, 112, 91, 74, 59, 53, 43, 41, 38, 28],
    ));
    made.push(file(random, 10, &[43, 41, 38, 28]));
    made
}

#[test]
fn whole_files_are_read_the_same() {
    let (mut random, mut opened) = (Random(4800), Openers::new());
    for _ in 0..60 {
        for made in files(&mut random) {
            opened.both(&made.bytes);
        }
    }
    let opened = opened.done();
    assert!(
        opened.opened > 6000 && opened.beyond == 0,
        "{} {:#?}",
        opened.opened,
        opened.heard.0
    );
}

#[test]
fn whole_files_cut_at_every_length_are_refused_the_same() {
    let (mut random, mut opened) = (Random(4801), Openers::new());
    let mut cuts = 0;
    for made in files(&mut random) {
        for end in 0..made.bytes.len() {
            opened.both(&made.bytes[..end]);
            cuts += 1;
        }
    }
    opened.done();
    assert!(cuts > 100_000, "{cuts}");
}

#[test]
fn whole_files_spoilt_at_every_byte_are_refused_the_same() {
    let (mut random, mut opened) = (Random(4802), Openers::new());
    let made = files(&mut random);
    // Every file's words and header, and every byte of each version's file with the most in it.
    for (i, made) in made.iter().enumerate() {
        let whole = i % 19 == 18 || i >= 190;
        let most = if whole { made.bytes.len() } else { 60 };
        for at in 0..most.min(made.bytes.len()) {
            for value in [0, 1, 2, 0x7F, 0xFF, made.bytes[at] ^ 0x80] {
                let mut bytes = made.bytes.clone();
                bytes[at] = value;
                opened.both(&bytes);
            }
        }
    }
    let opened = opened.done();
    assert!(opened.opened > 20_000, "{}", opened.opened);
}

#[test]
fn whole_files_spoilt_at_random_are_refused_the_same() {
    let (mut random, mut opened) = (Random(4803), Openers::new());
    for _ in 0..8 {
        for made in files(&mut random) {
            for _ in 0..120 {
                opened.both(&spoil(&mut random, &made));
            }
        }
    }
    opened.done().heard.each(
        &[
            "opened",
            "unexpected end of file",
            "invalid canvas size",
            "invalid layer count  (max )",
            "layer name length  out of range",
            "layer PNG length  out of range",
            "failed to inspect layer pixels: Format error decoding Png: ",
            "invalid independent mask dimensions",
            "layer mask length does not match independent dimensions",
            "layer mask length  does not match the layer's  pixels",
            "layer meta too large: length  out of range (max )",
            "layer style too large: length  out of range (max )",
            "layer nesting deeper than  levels ()",
            "unsupported layer kind ",
            "invalid mask link flag",
            "invalid mask properties or feather extent",
            "malformed layer group structure",
            "invalid channel count : too many channels (max )",
            "channel name length  out of range",
            "channel PNG length  out of range",
            "ICC profile too large: length  out of range (max )",
            "EXIF packet too large: length  out of range (max )",
            "XMP packet too large: length  out of range (max )",
            "IPTC packet too large: length  out of range (max )",
            "invalid guide count ",
            "unsupported guide orientation ",
            "native layer ids have trailing bytes",
        ],
        8,
    );
}

/// Every word there is, those that are only read and the identities' with them, and some there are not.
const WORDS: [u32; 48] = [
    0, 1, 9, 10, 11, 12, 13, 14, 15, 24, 28, 38, 41, 43, 45, 46, 49, 51, 53, 56, 59, 61, 63, 65,
    69, 71, 72, 73, 74, 79, 88, 89, 90, 91, 92, 93, 96, 100, 104, 105, 106, 111, 112, 113, 114,
    115, 116, 117,
];

#[test]
fn a_files_words_are_followed_the_same() {
    let (mut random, mut opened) = (Random(4804), Openers::new());
    let body = file(&mut random, 10, &[]).bytes[8..].to_vec();
    let mut of = |words: &[u32]| {
        let words = words.iter().flat_map(|w| w.to_le_bytes());
        let bytes: Vec<u8> = (b"DRDC".iter().copied())
            .chain(words)
            .chain(body.clone())
            .collect();
        opened.both(&bytes);
    };
    for a in WORDS {
        of(&[a]);
        of(&[a, 10]);
        for b in WORDS {
            of(&[a, b, 10]);
            of(&[45, a, b, 10]);
            of(&[45, a, b]);
        }
    }
    for _ in 0..40_000 {
        let mut words: Vec<u32> = (0..2 + random.below(6))
            .map(|_| any(&mut random, &WORDS))
            .collect();
        if !one_in(&mut random, 4) {
            words.sort_by(|a, b| b.cmp(a));
            words.insert(0, 45);
        }
        words.push(any(&mut random, &[10, 10, 4, 14, 89, 90]));
        of(&words);
    }
    opened.done().heard.each(
        &[
            "invalid native smart object contents word",
            "invalid native mask outside byte body version",
            "unsupported DRDC version ",
            "unsupported DRDC version  in the RGBA reader; use the preserving high-depth document reader (no RGBA fallback)",
            "invalid native knockout word",
            "invalid native levels word",
            "invalid native curves word",
            "invalid native look word",
        ],
        100,
    );
}

#[test]
fn a_file_that_shrinks_once_open_is_refused() {
    let (mut random, mut opened) = (Random(4805), Opened::new());
    for made in files(&mut random) {
        for cut in (0..made.bytes.len()).step_by(41) {
            opened.put(&made.bytes);
            let (made, reads) =
                live::open(&opened.path, Some(cut as u64), &DrJobControl::default());
            let why = made.err().expect("the file is not all there");
            assert!(why.contains("native file shrank during read"), "{why}");
            assert!(reads > 0);
        }
    }
}

// ------------------------------------------------------------- by themselves --

/// Each word that is checked, with its two sentences as the modules of `core/src` had them; those checked one way have one.
const CLAIMS: [(u32, &str, &str); 27] = [
    (
        49,
        "invalid native knockout word",
        "native knockout styles require DRDC 49",
    ),
    (
        61,
        "invalid native levels word",
        "native per-channel levels require DRDC 61",
    ),
    (
        63,
        "invalid native curves word",
        "native curve maps require DRDC 63",
    ),
    (67, "invalid native float master word", ""),
    (
        71,
        "invalid native look word",
        "Color Lookup abstract looks require DRDC 71",
    ),
    (72, "invalid native float master word", ""),
    (73, "invalid native smart object contents word", ""),
    (
        79,
        "invalid native RAW locals word",
        "RAW sources with more than four local masks or over 512 MiB of resources require DRDC 79",
    ),
    (
        89,
        "invalid native stacked effects word",
        "native stacked layer effects require DRDC 89",
    ),
    (
        90,
        "invalid native pattern overlay word",
        "native pattern overlays require DRDC 90",
    ),
    (
        93,
        "invalid native pattern overlay angle word",
        "native pattern overlay angles require DRDC 93",
    ),
    (
        94,
        "invalid native gradient options word",
        "native shape burst and dithered gradients require DRDC 94",
    ),
    (
        95,
        "invalid native pattern stroke word",
        "native pattern strokes require DRDC 95",
    ),
    (
        96,
        "invalid native contour word",
        "native layer style contours require DRDC 96",
    ),
    (
        97,
        "invalid native noise word",
        "native layer style noise requires DRDC 97",
    ),
    (
        98,
        "invalid native texture word",
        "native bevel texture requires DRDC 98",
    ),
    (
        99,
        "invalid native glow gradient word",
        "native gradient glow requires DRDC 99",
    ),
    (
        100,
        "invalid native wide colour word",
        "native wide style colour requires DRDC 100",
    ),
    (
        101,
        "invalid native multichannel blend if word",
        "native multichannel blend if requires DRDC 101",
    ),
    (102, "invalid native large artwork description word", ""),
    (
        103,
        "invalid native gradient smoothness word",
        "native gradient smoothness requires DRDC 103",
    ),
    (
        104,
        "invalid native gradient midpoint word",
        "native gradient midpoints require DRDC 104",
    ),
    (
        105,
        "invalid native gradient fill alignment word",
        "native gradient fill alignment requires DRDC 105",
    ),
    (
        111,
        "invalid native gradient map method word",
        "native gradient map method requires DRDC 111",
    ),
    (
        114,
        "invalid native clipping path word",
        "native clipping path requires DRDC 114",
    ),
    (
        115,
        "invalid native pattern samples word",
        "native pattern samples require DRDC 115",
    ),
    (
        116,
        "invalid native subpath operations word",
        "native subpath operations require DRDC 116",
    ),
];

#[test]
fn a_word_and_what_it_claims_go_together() {
    for (word, invalid, missing) in CLAIMS {
        assert_eq!(live::claim(word, true, true), Ok(()), "{word}");
        assert_eq!(live::claim(word, false, false), Ok(()), "{word}");
        assert_eq!(
            live::claim(word, true, false),
            Err(invalid.into()),
            "{word}"
        );
        let lacking = if missing.is_empty() {
            Ok(())
        } else {
            Err(missing.into())
        };
        assert_eq!(live::claim(word, false, true), lacking, "{word}");
    }
}

#[test]
fn only_the_last_table_ends_a_file() {
    let tails = [
        (
            28,
            "native mask outside has trailing bytes",
            [38, 41, 43, 45].as_slice(),
        ),
        (38, "native evaluation has trailing bytes", &[41, 43, 45]),
        (41, "native layer labels have trailing bytes", &[43, 45]),
        (43, "native layer comps have trailing bytes", &[45]),
        (14, "embedded source document has trailing bytes", &[45]),
        (45, "native layer ids have trailing bytes", &[]),
    ];
    let all = [45, 43, 41, 38, 28, 116, 59];
    for (word, why, after) in tails {
        for chosen in 0..1_u32 << all.len() {
            let words = all.iter().enumerate().filter(|(i, _)| chosen >> i & 1 != 0);
            let words: Vec<_> = words.map(|(_, &word)| word).collect();
            let last = !words.iter().any(|w| after.contains(w));
            for remaining in [0, 1, usize::MAX] {
                let due = if last && remaining != 0 {
                    Err(why.into())
                } else {
                    Ok(())
                };
                assert_eq!(
                    live::ended(&words, word, remaining),
                    due,
                    "{word} {words:?}"
                );
            }
        }
    }
}

#[test]
fn sums_of_planes_meet_their_caps_the_same() {
    let mut random = Random(4806);
    let side = |random: &mut Random| {
        any(random, &[1, 7, 9_999, 10_000, 65_536, u32::MAX]).saturating_sub(random.below(2) as u32)
    };
    let (mut refused, rounds) = ([0; 2], 100_000);
    for _ in 0..rounds {
        let parts: Vec<[u32; 2]> = (0..random.below(5))
            .map(|_| [side(&mut random), side(&mut random)])
            .collect();
        let masks = any(
            &mut random,
            &[0, 6_700_000_000, 6_800_000_000, 6_800_000_001, u64::MAX],
        );
        let total = (parts.iter()).fold(masks, |n, &[w, h]| {
            n.saturating_add(u64::from(w) * u64::from(h))
        });
        let got = live::mask_pixels(masks, &parts);
        assert_eq!(
            got,
            crate::drdc_capacity_oracle::mask_pixels(total),
            "{masks} {parts:?}"
        );
        refused[0] += usize::from(got.is_err());
        let near = |random: &mut Random| {
            any(
                random,
                &[
                    0,
                    1,
                    399_999_999,
                    400_000_000,
                    1_600_000_000,
                    u64::MAX / 4,
                    u64::MAX,
                ],
            )
        };
        let (originals, totals) = (near(&mut random), [near(&mut random), near(&mut random)]);
        let canvas = [
            1 + random.below(10_000) as u32,
            1 + random.below(10_000) as u32,
        ];
        let planes = random.below(10);
        let held: Vec<_> = (0..random.below(3))
            .map(|_| {
                let size = (
                    1 + random.below(9_999) as u32,
                    1 + random.below(9_999) as u32,
                );
                (size, any(&mut random, &[8, 16, 32]))
            })
            .collect();
        let sources = held.iter().fold(0u64, |sum, &((w, h), depth)| {
            sum.saturating_add(u64::from(w) * u64::from(h) * u64::from(depth / 8) * 4)
        });
        let want = crate::drdc_capacity_oracle::warp_decoded_capacity(
            originals,
            totals[0].saturating_mul(4),
            totals[1],
            u64::from(canvas[0]) * u64::from(canvas[1]) * planes as u64,
            sources,
        );
        let got = live::warp_capacity(originals, totals, canvas, planes, &held);
        assert_eq!(
            got, want,
            "{originals} {totals:?} {canvas:?} {planes} {held:?}"
        );
        refused[1] += usize::from(got.is_err());
    }
    assert!(
        refused.iter().all(|n| (rounds / 20..rounds).contains(n)),
        "{refused:?}"
    );
}

#[test]
fn a_reopen_is_planned_the_same() {
    let mut random = Random(4807);
    let (mut planned, mut overflowed) = (0, 0);
    for _ in 0..200_000 {
        let huge = one_in(&mut random, 6);
        let bytes = |random: &mut Random| match random.below(8) {
            0 if huge => u64::MAX - random.next() % 400_000_000,
            _ => random.next() % 1_000_000_000,
        };
        let some = |r: &mut Random| (0..r.below(4)).map(|_| bytes(r)).collect::<Vec<_>>();
        let quarters = |r: &mut Random| some(r).iter().map(|n| n / 4).collect::<Vec<_>>();
        let side = |random: &mut Random| {
            let wide = random.next() as u32;
            any(random, &[1, 640, 10_000, u32::MAX, wide])
        };
        let (written, widths): (Vec<u64>, _) = (some(&mut random), random.below(4));
        let counted = live::Counted {
            total: bytes(&mut random).saturating_add(3_000_000_000 * random.next() % 2),
            absent: quarters(&mut random),
            written,
            adopted: quarters(&mut random),
            widths: (0..widths).map(|_| side(&mut random)).collect(),
            channels: one_in(&mut random, 2).then(|| side(&mut random)),
            assets: (0..random.below(3))
                .map(|_| {
                    let size = (side(&mut random), side(&mut random));
                    (size, any(&mut random, &[8, 16, 32]))
                })
                .collect(),
            bounds: [bytes(&mut random), bytes(&mut random) / 2],
        };
        let got = live::reopen_plan(&counted);
        assert_eq!(
            got,
            crate::drdc_reopen_plan_oracle::plan(&counted),
            "{counted:?}"
        );
        planned += usize::from(got.is_ok());
        overflowed += usize::from(got == Err("native reopen plan overflow".into()));
    }
    assert!(
        planned > 40_000 && overflowed > 20_000,
        "{planned} {overflowed}"
    );
}
