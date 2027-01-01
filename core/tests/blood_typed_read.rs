//! The typed native file's reader in Blood (`blood/precision_native_read.blood`, `precision_native_attach.blood`) against the Rust it
//! replaced (`common/typed_read_oracle.rs`, `typed_read_tables_oracle.rs`): whole files of every mode and depth with every word
//! alone, in pairs and together (`common/typed_inputs.rs`), each cut at every length, each byte spoilt, every chain of words, each
//! working limit, cancel and shrunken file; what each says, its reads, its checkpoints, what it reserves and every refusal; then the
//! checks between tables by themselves.

use std::collections::BTreeMap;
use std::os::unix::fs::FileExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use doctored_core::blood::probe_native::Input;
use doctored_core::blood::probe_typed_read::{self as live, FileRead, Opened};
use doctored_core::icc::IccProfile;
use doctored_core::job_control::DrJobControl;
use doctored_core::style::LayerStyle;
use serde_json::json;

use crate::drdc_inputs::{any, one_in, spoil};
use crate::job_oracle::controlled;
use crate::native_inputs::Table;
use crate::random_bits::Random;
use crate::typed_inputs::{file, Asked, CMYK, MODES, ORDER, RGB16, RGB32, WORDS};
use crate::typed_read_tables_oracle as oracle;

const LIMIT: u64 = u64::MAX / 2;

/// What may be said of a file whose records and tables are right: what only the document, its planes, its JSON or its mode can
/// find. Each is Rust's own still.
const LATER: [&str; 8] = [
    "A gradient stop \"color\" (give the stop's \"ink\") is unavailable in a CMYK document",
    "A warp is unavailable in a CMYK document",
    "Blend If on the Red channel is unavailable in a Grayscale document.",
    "Color Lookup is unavailable in a Grayscale document.",
    "WARP pixel target must be plain raster",
    "a Grayscale document's layer style colours must be gray",
    "embedded source requires raster fallback",
    "“Lab Color” has no matrix/TRC model this build can decode",
];

/// How often each sentence was heard, its numbers left out.
#[derive(Default)]
struct Heard(BTreeMap<String, usize>);

impl Heard {
    fn note(&mut self, why: &str) {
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

/// What both make of files, in all.
#[derive(Default)]
struct Seen {
    heard: Heard,
    opened: usize,
    /// What the live reader refused of files whose records and tables are right.
    later: Heard,
    stopped: usize,
}

impl Seen {
    fn add(&mut self, other: Seen) {
        self.opened += other.opened;
        self.stopped += other.stopped;
        for (from, to) in [
            (other.heard, &mut self.heard),
            (other.later, &mut self.later),
        ] {
            for (why, count) in from.0 {
                *to.0.entry(why).or_default() += count;
            }
        }
    }
}

/// Fails where two are not the same, and shows where they part.
fn told_apart<T: PartialEq + std::fmt::Debug>(got: &T, want: &T, case: &dyn Fn() -> String) {
    if got == want {
        return;
    }
    let (got, want) = (format!("{got:?}"), format!("{want:?}"));
    let at = got.chars().zip(want.chars()).take_while(|(a, b)| a == b);
    let from = at.count().saturating_sub(90);
    let part = |text: &str| text.chars().skip(from).take(200).collect::<String>();
    panic!("{}\n got {}\nwant {}", case(), part(&got), part(&want));
}

fn same(made: &FileRead, said: &FileRead, case: &dyn Fn() -> String) {
    assert_eq!(made.records.len(), said.records.len(), "{}", case());
    let is_cmyk = said.mode.as_ref().is_some_and(|m| (82..=88).contains(&m.0));
    let viewed = !is_cmyk || said.profile == live::cmyk_view();
    for (got, want) in made.records.iter().zip(&said.records) {
        let mut want = want.clone();
        // A file with no identities gets new ones.
        if want.id == 0 {
            want.id = got.id;
        }
        // A picture goes with its document's own profile, and a CMYK one's is its view's.
        want.pictured &= viewed || got.pictured;
        // An adjustment's description is kept as its own parser words it.
        want.adjustment.clone_from(&got.adjustment);
        told_apart(got, &want, case);
    }
    let mut want = said.clone();
    want.records.clone_from(&made.records);
    // A profile is as long as it says it is.
    if let Some(profile) = IccProfile::parse(&want.profile) {
        want.profile = profile.bytes().to_vec();
    }
    // Where a channel came from is kept as its own parser words it.
    for channel in &mut want.channels {
        let text = channel.provenance.as_deref().map(serde_json::from_str);
        if let Some(Ok(value)) = text {
            let value: serde_json::Value = value;
            channel.provenance = Some(value.to_string());
        }
    }
    // The CMYK profile's word is the one a writer would give.
    if let (Some(got), Some(want), true) = (&made.mode, &mut want.mode, is_cmyk) {
        want.0 = got.0;
    }
    // A CMYK document's view is the built-in one whatever its file says.
    if is_cmyk {
        want.profile.clone_from(&made.profile);
        want.linear = made.linear;
    }
    told_apart(made, &want, case);
}

/// The live reader, or none where it panics.
fn run(input: Input<'_>, limit: u64, other: u64, control: &DrJobControl) -> Option<Opened> {
    catch_unwind(AssertUnwindSafe(|| {
        live::open(input, limit, other, control)
    }))
    .ok()
}

/// Runs under a job cancelled at checkpoint `stop`, or under one that is not for 0, and answers the checkpoints too.
fn under<T: Send>(stop: u64, run: impl FnOnce(&DrJobControl) -> T + Send) -> (T, u64) {
    if stop == 0 {
        let control = DrJobControl::default();
        let made = run(&control);
        return (made, control.checkpoints());
    }
    let (made, control) = controlled(stop, run);
    (made, control.checkpoints())
}

fn told(run: impl FnOnce() -> (oracle::Parsed, u64)) -> Option<(oracle::Parsed, u64)> {
    catch_unwind(AssertUnwindSafe(run)).ok()
}

/// How a file is read: under a limit, beside bytes held already, cancelled at a checkpoint unless that is 0; and whether it was
/// spoilt, so that its planes and its JSON may be anything.
#[derive(Clone, Copy)]
struct Terms {
    limit: u64,
    other: u64,
    stop: u64,
    spoilt: bool,
}

const PLAIN: Terms = Terms {
    limit: LIMIT,
    other: 0,
    stop: 0,
    spoilt: false,
};

/// Reads `input` both ways.
fn both(seen: &mut Seen, input: Input<'_>, bytes: &[u8], terms: Terms) {
    let Terms {
        limit,
        other,
        stop,
        spoilt,
    } = terms;
    let case = || {
        let shown = bytes[..bytes.len().min(4000)].escape_ascii();
        format!("limit {limit} other {other} stop {stop}: {shown}")
    };
    let (want, want_polls) = under(stop, |job| told(|| oracle::parse(input, limit, other, job)));
    let (got, got_polls) = under(stop, |job| run(input, limit, other, job));
    let (Some((said, reads)), Some(got)) = (&want, &got) else {
        assert_eq!(want.is_none(), got.is_none(), "{}", case());
        seen.heard.note("a panic");
        return;
    };
    match (&got.made, said) {
        (made, Err(why)) => {
            assert_eq!(made.as_ref().err(), Some(why), "{}", case());
            assert_eq!((got.reads, got_polls), (*reads, want_polls), "{}", case());
            seen.heard.note(why);
            seen.stopped += usize::from(stop != 0);
        }
        (Ok(made), Ok((said, reserved))) => {
            same(made, said, &case);
            assert!(got.reserved >= *reserved, "{}", case());
            // A document with no adjustment to prepare reserves that and no more.
            if made.records.iter().all(|r| r.kind != 3) {
                assert_eq!(got.reserved, *reserved, "{}", case());
            }
            seen.opened += 1;
        }
        (Err(why), Ok((_, reserved))) => {
            // It had come past the last admission, which every refusal of a record, a table or a word is before.
            assert!(got.reserved >= *reserved, "{why}: {}", case());
            assert!(got_polls >= want_polls, "{why}: {}", case());
            let known = |list: &[&str]| list.iter().any(|later| why.starts_with(later));
            // The caller makes a decoder's wording of a cancel the cancel's own.
            let asked = (why.ends_with("operation cancelled") && stop > want_polls)
                || (limit < LIMIT && why.starts_with("precision operation needs "));
            assert!(spoilt || asked || known(&LATER), "{why}: {}", case());
            seen.later.note(why);
        }
    }
}

fn memory(seen: &mut Seen, bytes: &[u8]) {
    both(seen, Input::Bytes(bytes), bytes, PLAIN);
}

/// Shares `count` pieces of work among threads and puts what they saw together. What a piece panics with fails the test.
fn shared(count: usize, work: impl Fn(usize, &mut Seen) + Sync) -> Seen {
    let (next, all) = (AtomicUsize::new(0), Mutex::new(Seen::default()));
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                let mut seen = Seen::default();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= count {
                        break;
                    }
                    work(i, &mut seen);
                }
                all.lock().expect("no piece failed").add(seen);
            });
        }
    });
    all.into_inner().expect("no piece failed")
}

const SOURCES: [u32; 6] = [0, 15, 17, 19, 22, 24];

/// What a word needs of the source table to be in a file at all.
fn sources_for(random: &mut Random, words: &[u32]) -> u32 {
    let pooled = words.contains(&79);
    let advanced = words.iter().any(|w| matches!(w, 67 | 78));
    let any_of = |random: &mut Random, of: &[u32]| any(random, of);
    match (pooled, words.contains(&78), advanced) {
        (true, ..) => any_of(random, &[22, 24]),
        (_, true, _) => any_of(random, &[19, 22, 24]),
        (.., true) => any_of(random, &[17, 19, 22, 24]),
        _ if words.iter().any(|w| matches!(w, 52 | 57 | 66 | 68 | 70)) => {
            any_of(random, &SOURCES[1..])
        }
        _ if one_in(random, 3) => any(random, &SOURCES),
        _ => 0,
    }
}

fn of(random: &mut Random, mode: u32, version: u32, words: &[u32]) -> (Table, Vec<u32>) {
    let single = matches!(mode, 108 | 110);
    // A CMYK document has no retained source: a file that says so is refused once it is read.
    let sources = if single || version < 13 || (mode == CMYK && !one_in(random, 8)) {
        0
    } else {
        sources_for(random, words)
    };
    let asked = Asked {
        mode,
        version,
        sources,
        words,
    };
    file(random, &asked)
}

/// Every mode with no word and with each alone, and every version.
fn files(random: &mut Random) -> Vec<(Table, Vec<u32>)> {
    let mut made = Vec::new();
    for mode in MODES {
        for version in [11, 12, 13, 20] {
            made.push(of(random, mode, version, &[]));
        }
        for word in WORDS {
            made.push(of(random, mode, 13, &[word]));
        }
        made.push(of(random, mode, 20, &WORDS));
    }
    made
}

#[test]
fn whole_files_are_read_the_same() {
    let seen = shared(36, |round, seen| {
        let mut random = Random(41_900 + round as u64);
        for (made, _) in files(&mut random) {
            memory(seen, &made.bytes);
        }
        // Words in pairs, each pair in some mode of each round, and a few more at once.
        for (i, &a) in WORDS.iter().enumerate() {
            for &b in &WORDS[i + 1..] {
                if (i + round) % 4 == 0 {
                    let mode = any(&mut random, &[RGB16, RGB16, RGB32, 82, 106, 107, 109]);
                    memory(seen, &of(&mut random, mode, 13, &[a, b]).0.bytes);
                }
            }
        }
        for _ in 0..200 {
            let words: Vec<u32> = (WORDS.into_iter())
                .filter(|_| one_in(&mut random, 6))
                .collect();
            let mode = any(&mut random, &MODES);
            memory(seen, &of(&mut random, mode, 13, &words).0.bytes);
        }
    });
    println!(
        "{} opened, {:#?} {:#?}",
        seen.opened, seen.heard.0, seen.later.0
    );
    assert!(seen.opened > 30_000, "{}", seen.opened);
}

fn spoilt(seen: &mut Seen, bytes: &[u8]) {
    let terms = Terms {
        spoilt: true,
        ..PLAIN
    };
    both(seen, Input::Bytes(bytes), bytes, terms);
}

#[test]
fn whole_files_cut_at_every_length_are_refused_the_same() {
    let mut random = Random(41_910);
    let made: Vec<_> = (0..3).flat_map(|_| files(&mut random)).collect();
    let seen = shared(made.len(), |i, seen| {
        let bytes = &made[i].0.bytes;
        // A large file's records and tables, and one cut in 61 of the rest.
        for end in (0..bytes.len()).filter(|end| bytes.len() < 5000 || end % 61 == 0) {
            memory(seen, &bytes[..end]);
        }
    });
    assert_eq!(seen.opened, 0);
    let cuts: usize = seen.heard.0.values().sum();
    assert!(cuts > 2_000_000, "{cuts}");
}

#[test]
fn whole_files_spoilt_at_every_byte_are_read_the_same() {
    let mut random = Random(41_911);
    let made: Vec<_> = files(&mut random);
    let seen = shared(made.len(), |i, seen| {
        let bytes = &made[i].0.bytes;
        // The profile's own bytes are its parser's to read.
        let (head, whole) = (4 + 4 * made[i].1.len() + 36, i % 3 == 0);
        let profile = u32::from_le_bytes(bytes[head - 4..head].try_into().expect("a length"));
        let after = head + profile as usize;
        let most = if whole { 6000 } else { after + 60 };
        for at in (0..head + 40).chain(after..bytes.len().min(most)) {
            for value in [0, 1, 2, 0xFF, bytes[at] ^ 0x80] {
                let mut bytes = bytes.clone();
                bytes[at] = value;
                spoilt(seen, &bytes);
            }
        }
    });
    println!(
        "{} opened, {:#?} {:#?}",
        seen.opened, seen.heard.0, seen.later.0
    );
}

#[test]
fn whole_files_spoilt_at_random_are_read_the_same() {
    let seen = shared(24, |round, seen| {
        let mut random = Random(41_920 + round as u64);
        for (made, _) in files(&mut random) {
            for _ in 0..25 {
                spoilt(seen, &spoil(&mut random, &made));
            }
        }
    });
    println!(
        "{} opened, {:#?} {:#?}",
        seen.opened, seen.heard.0, seen.later.0
    );
}

/// A file of its own that a thread rewrites in place, since to make thousands anew is most of a test's time.
struct Kept {
    _folder: tempfile::TempDir,
    path: String,
    file: std::fs::File,
}

impl Kept {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("a file");
        Kept {
            file: std::fs::File::create(&path).expect("a file"),
            path: path.to_str().expect("a path").into(),
            _folder: folder,
        }
    }
    fn put(&self, bytes: &[u8]) {
        self.file
            .write_all_at(bytes, 0)
            .expect("the file is written");
        self.file.set_len(bytes.len() as u64).expect("and as long");
    }
}

thread_local! {
    static KEPT: Kept = Kept::new();
}

#[test]
fn whole_files_are_read_from_disk_under_every_limit_and_cancel_the_same() {
    let mut random = Random(41_912);
    let made: Vec<_> = (0..2).flat_map(|_| files(&mut random)).collect();
    let seen = shared(made.len(), |i, seen| {
        let bytes = &made[i].0.bytes;
        KEPT.with(|kept| {
            kept.put(bytes);
            let read = |seen: &mut Seen, limit, other, stop| {
                let (path, cut) = (kept.path.as_str(), None);
                let terms = Terms {
                    limit,
                    other,
                    stop,
                    spoilt: false,
                };
                both(seen, Input::Typed { path, limit, cut }, bytes, terms);
                both(seen, Input::Bytes(bytes), bytes, terms);
            };
            read(seen, LIMIT, 0, 0);
            // Each admission asks for more than the one before, so a limit between two of them stops at the second.
            let control = DrJobControl::default();
            let whole = live::open(Input::Bytes(bytes), LIMIT, 0, &control).reserved;
            let least = 5 << 20;
            for part in 0..24 {
                let near = least + part * (bytes.len() as u64 + 64) / 23;
                read(seen, near, 0, 0);
                read(seen, near + 77, 77, 0);
            }
            for limit in [0, 1, whole - 1, whole, whole + 1] {
                read(seen, limit, 0, 0);
            }
            let polls = control.checkpoints();
            for stop in (1..=polls).filter(|stop| *stop < 30 || stop % 7 == 0) {
                read(seen, LIMIT, 0, stop);
            }
        });
    });
    println!(
        "{} opened, {:#?} {:#?}",
        seen.opened, seen.heard.0, seen.later.0
    );
    seen.heard.each(
        &[
            "operation cancelled",
            "precision working limit must be positive",
            "precision operation needs  bytes including retained inputs; working limit is  bytes",
        ],
        300,
    );
}

#[test]
fn a_files_words_are_followed_the_same() {
    // A body that any chain may end at, and the words before it.
    let bodies = [RGB16, RGB32, CMYK].map(|mode| {
        let mut random = Random(41_914);
        let (made, words) = of(&mut random, mode, 13, &[]);
        made.bytes[4 + 4 * words.len()..].to_vec()
    });
    let every: Vec<u32> = (ORDER.iter().copied())
        .filter(|&word| word != 0)
        .chain([0, 11, 12, 13, 14, 15, 17, 19, 20, 22, 24, 45, 118, 1 << 31])
        .collect();
    let seen = shared(every.len() + 64, |i, seen| {
        let mut random = Random(41_930 + i as u64);
        let chain = |seen: &mut Seen, words: &[u32], body: usize| {
            let words = words.iter().flat_map(|w| w.to_le_bytes());
            let bytes: Vec<u8> = (b"DRDC".iter().copied())
                .chain(words)
                .chain(bodies[body].iter().copied())
                .collect();
            spoilt(seen, &bytes);
        };
        let Some(&a) = every.get(i) else {
            // Words in their order, or nearly, and one of them now and then twice.
            for _ in 0..20_000 {
                let mut words: Vec<u32> = (ORDER.iter().copied())
                    .filter(|&word| word != 0 && one_in(&mut random, 9))
                    .collect();
                if !one_in(&mut random, 4) && words.first() != Some(&46) {
                    words.insert(0, 46);
                }
                if !words.is_empty() && one_in(&mut random, 3) {
                    let (from, to) = (random.below(words.len()), random.below(words.len()));
                    let word = words[from];
                    words.insert(to, word);
                }
                let body = random.below(3);
                chain(seen, &words, body);
            }
            return;
        };
        for body in 0..3 {
            chain(seen, &[a], body);
            chain(seen, &[46, a], body);
            for &b in &every {
                chain(seen, &[a, b], body);
                chain(seen, &[46, a, b], body);
                chain(seen, &[46, 40, a, b], body);
                chain(seen, &[46, 82, a, b], body);
            }
        }
    });
    println!("{} opened, {:#?}", seen.opened, seen.heard.0);
}

#[test]
fn a_file_with_a_word_more_or_less_is_refused_the_same() {
    let mut random = Random(41_918);
    let made: Vec<_> = (0..2).flat_map(|_| files(&mut random)).collect();
    let seen = shared(made.len(), |i, seen| {
        let (made, words) = &made[i];
        let rest = &made.bytes[4 + 4 * words.len()..];
        let with = |seen: &mut Seen, words: &[u32]| {
            let words = words.iter().flat_map(|w| w.to_le_bytes());
            let start = made.bytes[..4].iter().copied();
            let bytes: Vec<u8> = start.chain(words).chain(rest.iter().copied()).collect();
            spoilt(seen, &bytes);
        };
        let place = |word: u32| ORDER.iter().position(|&w| w == word);
        for (at, &word) in words.iter().enumerate() {
            let mut fewer = words.clone();
            fewer.remove(at);
            with(seen, &fewer);
            if (82..=88).contains(&word) {
                for other in 82..=88 {
                    fewer.insert(at, other);
                    with(seen, &fewer);
                    fewer.remove(at);
                }
            }
        }
        for &word in ORDER
            .iter()
            .filter(|&&word| word != 0 && !words.contains(&word))
        {
            let mut more = words.clone();
            let at = more.iter().position(|&w| place(w) > place(word));
            more.insert(at.unwrap_or(more.len()), word);
            with(seen, &more);
        }
    });
    seen.heard.each(
        &[
            "a CMYK adjustment layer requires DRDC ",
            "a CMYK alpha channel or vector mask requires DRDC ",
            "a CMYK layer group, clipping mask, blend mode or fill opacity requires DRDC ",
            "a CMYK layer mask requires DRDC ",
            "a CMYK layer style requires DRDC ",
            "a CMYK stacked layer effect requires DRDC ",
            "a CMYK text, shape or fill layer requires DRDC ",
            "invalid native CMYK channel word",
            "invalid native CMYK description word",
            "invalid native CMYK edit word",
            "invalid native CMYK effects word",
            "invalid native CMYK stacked effects word",
            "invalid native CMYK structure word",
            "invalid native knockout word",
            "invalid native levels word",
            "invalid native curves word",
            "invalid native look word",
            "invalid native float master word",
            "invalid native float RAW master word",
            "invalid native smart object contents word",
            "native knockout styles require DRDC ",
            "native per-channel levels require DRDC ",
            "native curve maps require DRDC ",
            "Color Lookup abstract looks require DRDC ",
            "native stacked layer effects require DRDC ",
        ],
        2,
    );
    println!("{} opened, {:#?}", seen.opened, seen.heard.0);
}

#[test]
fn a_file_that_shrinks_once_open_is_refused() {
    let mut random = Random(41_913);
    let made = files(&mut random);
    let seen = shared(made.len(), |i, seen| {
        let bytes = &made[i].0.bytes;
        KEPT.with(|kept| {
            for cut in (0..bytes.len()).step_by(97) {
                kept.put(bytes);
                let (path, limit, cut) = (kept.path.as_str(), LIMIT, Some(cut as u64));
                let control = DrJobControl::default();
                let made = live::open(Input::Typed { path, limit, cut }, LIMIT, 0, &control);
                let why = made.made.expect_err("the file is not all there");
                let known = why.contains("high-depth native file shrank during read");
                assert!(
                    known || LATER.iter().any(|later| why.starts_with(later)),
                    "{why}"
                );
                seen.heard.note(&why);
            }
        });
    });
    seen.heard
        .each(&["high-depth native file shrank during read"], 10_000);
}

#[test]
fn the_files_have_every_word() {
    let mut random = Random(41_901);
    let mut opened: BTreeMap<u32, usize> = BTreeMap::new();
    for _ in 0..3 {
        for (made, words) in files(&mut random) {
            let control = DrJobControl::default();
            let opened_now = live::open(Input::Bytes(&made.bytes), LIMIT, 0, &control);
            for word in words {
                *opened.entry(word).or_default() += usize::from(opened_now.made.is_ok());
            }
        }
    }
    let missing: Vec<_> = (ORDER.iter())
        .filter(|&&word| word != 0 && opened.get(&word).copied().unwrap_or(0) < 2)
        .collect();
    assert!(missing.is_empty(), "{missing:?} of {opened:?}");
}

// ------------------------------------------------------------------ the caps --

/// A record's or a channel's PNG up to its pixels, which the reader looks no further than.
fn png_head(w: u32, h: u32) -> Vec<u8> {
    let mut head = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    head.extend(w.to_be_bytes());
    head.extend(h.to_be_bytes());
    head.extend([16, 6, 0, 0, 0]);
    let mut crc = u32::MAX;
    for &byte in &head[12..] {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ ((crc & 1) * 0xEDB8_8320);
        }
    }
    head.extend((!crc).to_be_bytes());
    head
}

/// A body of version 13 up to its records: how many its root has and it declares, and its canvas.
fn opened(roots: u32, declared: u32, canvas: (u32, u32)) -> Table {
    let mut out = Table::default();
    out.raw(b"DRDC");
    for word in [46, 13, 1, 1, canvas.0, canvas.1, roots, declared] {
        out.u32(word);
    }
    out.slot(IccProfile::srgb().bytes());
    out.f32(72.0);
    out.f32(72.0);
    out.raw(&[0; 3]);
    out
}

fn start(out: &mut Table, kind: u8, name: &[u8]) {
    out.raw(&[kind, 1, 0, 0]);
    out.f32(1.0);
    out.slot(name);
    out.raw(&[0; 9]);
}

fn blank(out: &mut Table, name: &[u8], (w, h): (u32, u32)) {
    start(out, 0, name);
    out.u32(w);
    out.u32(h);
    let head = png_head(w, h);
    out.u64(head.len() as u64);
    out.raw(&head);
}

/// What both say of a file, which is the same.
fn said(out: &Table) -> String {
    let mut seen = Seen::default();
    spoilt(&mut seen, &out.bytes);
    let all = seen.heard.0.into_keys().chain(seen.later.0.into_keys());
    all.collect::<Vec<_>>().join("")
}

const ENDED: &str = "unexpected end of file";
#[test]
fn each_cap_is_met_from_both_sides() {
    let mut heard: Vec<(String, &str)> = Vec::new();
    let mut expect = |out: &Table, why: &'static str| heard.push((said(out), why));
    // Names, at 64 KiB.
    for (length, why) in [
        (65_536, ENDED),
        (
            65_537,
            "high-depth native layer name exceeds its byte limit",
        ),
    ] {
        let mut out = opened(1, 1, (1, 1));
        blank(&mut out, &vec![b'n'; length], (1, 1));
        expect(&out, why);
    }
    for (length, why) in [
        (65_536, ENDED),
        (
            65_537,
            "high-depth native channel name exceeds its byte limit",
        ),
    ] {
        let mut out = opened(1, 1, (1, 1));
        blank(&mut out, b"", (1, 1));
        out.u32(2);
        out.slot(&vec![b'n'; length]);
        out.u64(2);
        out.raw(&[0; 2]);
        expect(&out, why);
    }
    // A description, a profile and a packet, at 16 MiB, and a PNG, at 1 GiB.
    for (more, why) in [
        (0, ENDED),
        (
            1,
            "high-depth native adjustment description exceeds its byte limit",
        ),
    ] {
        let mut out = opened(1, 1, (1, 1));
        start(&mut out, 3, b"");
        out.u32((16 << 20) + more);
        expect(&out, why);
    }
    for (more, why) in [
        (0, ENDED),
        (1, "high-depth native profile exceeds its byte limit"),
    ] {
        let mut out = Table::default();
        out.raw(b"DRDC");
        for word in [46, 13, 1, 1, 1, 1, 1, 1, (16 << 20) + more] {
            out.u32(word);
        }
        expect(&out, why);
    }
    for (more, why) in [
        (0, ENDED),
        (1, "high-depth native metadata exceeds its byte limit"),
    ] {
        let mut out = opened(1, 1, (1, 1));
        let length = out.bytes.len();
        out.bytes.truncate(length - 3);
        out.raw(&[1]);
        out.u32((16 << 20) + more);
        expect(&out, why);
    }
    for (more, why) in [
        (0, ENDED),
        (1, "high-depth native PNG exceeds its byte limit"),
    ] {
        let mut out = opened(1, 1, (1, 1));
        start(&mut out, 0, b"");
        out.u32(1);
        out.u32(1);
        out.u64((1 << 30) + more);
        expect(&out, why);
    }
    // 1,024 records, and no more roots than records.
    let counted = "invalid high-depth native root or total record count";
    for (roots, declared, why) in [
        (1024, 1024, ENDED),
        (1024, 1025, counted),
        (1025, 1024, counted),
        (0, 1, counted),
        (0, 0, counted),
    ] {
        let mut out = opened(roots, declared, (1, 1));
        for _ in 0..1024 {
            blank(&mut out, b"", (1, 1));
        }
        expect(&out, why);
    }
    // Groups inside one another: 16 are, and the last has no group of its own.
    for (depth, why) in [
        (16, ENDED),
        (17, "high-depth native group nesting exceeds its limit"),
    ] {
        let mut out = opened(1, 30, (1, 1));
        for _ in 0..depth {
            start(&mut out, 1, b"");
            out.u32(1);
        }
        blank(&mut out, b"", (1, 1));
        expect(&out, why);
    }
    // A group's records, with those its file says it has.
    for (children, why) in [
        (3, ENDED),
        (
            4,
            "high-depth native child counts exceed the declared record total",
        ),
    ] {
        let mut out = opened(1, 4, (1, 1));
        start(&mut out, 1, b"");
        out.u32(children);
        expect(&out, why);
    }
    // 256 channels, and 9 of the largest canvas.
    let many = "typed native channel count exceeds its limit";
    for (canvas, count, why) in [
        ((1, 1), 256, ENDED),
        ((1, 1), 257, many),
        ((1, 1), u32::MAX, many),
        ((10_000, 10_000), 9, ENDED),
        ((10_000, 10_000), 10, many),
        ((9_999, 10_000), 10, many),
    ] {
        let mut out = opened(1, 1, canvas);
        blank(&mut out, b"", (1, 1));
        out.u32(count);
        expect(&out, why);
    }
    // A plane of 100 million pixels, and 8 GiB of them in all.
    let over = "high-depth native serialized pixels exceed the shared byte limit; remove layers or reduce dimensions";
    let plane = "precision prototype dimensions exceed the supported pixel limit";
    for (count, size, why) in [
        (1, (10_000, 10_001), plane),
        (1, (0, 1), plane),
        (10, (10_000, 10_000), ENDED),
        (11, (10_000, 10_000), over),
        (16, (8192, 8192), ENDED),
        (17, (8192, 8192), over),
    ] {
        let mut out = opened(count, count, (1, 1));
        for _ in 0..count {
            blank(&mut out, b"", size);
        }
        out.u32(0);
        // The identities' table is not there.
        expect(&out, why);
    }
    // A style's plane, with the pad its effects need: none of an opacity's.
    let shadow = json!({"effects": [{"type": "drop_shadow", "size": 2}]}).to_string();
    let wide = "typed layer style plane exceeds the pixel limit";
    for (json, why) in [(r#"{"fill_opacity":0.5}"#, ENDED), (shadow.as_str(), wide)] {
        let mut out = opened(1, 1, (1, 1));
        blank(&mut out, b"", (10_000, 10_000));
        out.bytes.splice(8..8, 36u32.to_le_bytes());
        out.u32(0);
        let style = LayerStyle::from_json(json).expect("a style").to_json();
        out.raw(b"LSTY");
        for word in [1, 1, 0] {
            out.u32(word);
        }
        out.slot(style.as_bytes());
        expect(&out, why);
    }
    // A mask's numbers.
    let mask = "invalid typed native mask properties or padded extent";
    for (size, density, feather, why) in [
        ((1, 1), 1.0, 1000.0, ENDED),
        ((1, 1), 1.0, 1000.1, mask),
        ((1, 1), 1.000_1, 0.0, mask),
        ((1, 1), f32::NAN, 0.0, mask),
        ((1, 1), 0.5, -0.0, ENDED),
        ((10_000, 10_000), 1.0, 0.0, ENDED),
        ((10_000, 10_000), 1.0, 1.0, mask),
    ] {
        let mut out = opened(1, 1, (1, 1));
        start(&mut out, 0, b"");
        let length = out.bytes.len();
        out.bytes[length - 1] = 1;
        out.raw(&[1, 1, 0, 0]);
        out.raw(&[0; 8]);
        out.u32(size.0);
        out.u32(size.1);
        out.f32(density);
        out.f32(feather);
        expect(&out, why);
    }
    for (got, want) in heard {
        assert_eq!(got, want);
    }
}

#[test]
fn records_that_are_declared_and_missing_are_found_last() {
    // A file may say it has more records than its root and its groups do: nothing is said of one that is not there but at the end.
    let mut random = Random(41_915);
    let missing = |bytes: &mut Vec<u8>, more: u8| {
        // The count of records, past the words, the version, the tags, the canvas and the roots.
        let words = (bytes[4..].as_chunks::<4>().0.iter())
            .take_while(|w| !matches!(w[0], 13 | 15 | 17 | 19 | 20 | 22 | 24))
            .count();
        let at = 4 + 4 * words + 24;
        bytes[at] += more;
        bytes[at]
    };
    for round in 0..400_u32 {
        let mode = any(&mut random, &[RGB16, RGB32, 106]);
        let (mut made, _) = of(&mut random, mode, 13, &[]);
        missing(&mut made.bytes, 1 + (round % 3) as u8);
        let mut seen = Seen::default();
        spoilt(&mut seen, &made.bytes);
        assert_eq!(
            (seen.opened, seen.heard.0.contains_key("a panic")),
            (0, false)
        );
    }
    // But a retained source bound to one stops both, as it always did: the host answers "internal error".
    let (made, _) = of(&mut random, RGB16, 13, &[57]);
    let mut bytes = made.bytes.clone();
    let last = missing(&mut bytes, 1) - 1;
    let mut seen = Seen::default();
    for &(at, wide) in made.numbers.iter().filter(|(_, wide)| *wide == 4) {
        let mut bytes = bytes.clone();
        bytes[at..at + wide].copy_from_slice(&u32::from(last).to_le_bytes());
        spoilt(&mut seen, &bytes);
    }
    assert_eq!(seen.heard.0.get("a panic"), Some(&1));
}

// ------------------------------------------------------------- by themselves --

#[test]
fn a_styles_plane_is_counted_the_same() {
    let mut random = Random(41_916);
    for _ in 0..200_000 {
        let side = |random: &mut Random| match random.below(3) {
            0 => random.next() as u32,
            1 => random.below(20_000) as u32,
            _ => any(random, &[0, 1, 10_000, u32::MAX, u32::MAX - 1]),
        };
        let (w, h, pad) = (side(&mut random), side(&mut random), side(&mut random));
        // `precision_style_render`'s own, before.
        let wide = |v: u32| u64::from(v).checked_add(u64::from(pad) * 2);
        let want = (wide(w).and_then(|w| w.checked_mul(wide(h)?)))
            .ok_or_else(|| "typed layer style plane arithmetic overflow".to_string());
        assert_eq!(live::plane_pixels((w, h), pad), want, "{w} {h} {pad}");
    }
}

#[test]
fn planes_beside_the_records_meet_their_caps_the_same() {
    const CAP: u64 = 8 << 30;
    let over = "WARP originals and fallback exceed native capacity";
    for (decoded, originals, why) in [
        (0, CAP, None),
        (1, CAP, Some(over)),
        (CAP, 0, None),
        (CAP, 1, Some(over)),
        (1, u64::MAX, Some("WARP decoded capacity overflow")),
    ] {
        let (made, sum) = live::warp_capacity(decoded, originals);
        assert_eq!(made.err().as_deref(), why);
        assert_eq!(sum, decoded.checked_add(originals).unwrap_or(decoded));
    }
    let mut random = Random(41_917);
    let mut refused = [0; 3];
    for _ in 0..100_000 {
        let parts: Vec<[u32; 2]> = (0..random.below(4))
            .map(|_| [0, 1].map(|_| any(&mut random, &[1, 7, 9_999, 10_000, 10_001])))
            .collect();
        let decoded = any(&mut random, &[0, CAP - 200_000_000, CAP - 2, CAP]);
        let masks = any(
            &mut random,
            &[0, 6_700_000_000, 6_799_999_999, 6_800_000_000],
        );
        let (mut sum, mut pixels) = (decoded, masks);
        let want = parts.iter().try_for_each(|&[w, h]| {
            pixels += crate::typed_plan_oracle::scalar_capacity((w, h), &mut sum)?;
            match pixels > 6_800_000_000 {
                true => Err("typed native mask pixel count exceeds its limit".to_string()),
                false => Ok(()),
            }
        });
        let (got, sums) = live::mask_parts(decoded, masks, &parts);
        assert_eq!(got, want, "{decoded} {masks} {parts:?}");
        if want.is_ok() {
            assert_eq!(sums, [pixels, sum], "{decoded} {masks} {parts:?}");
        }
        let kind = match want.err().as_deref() {
            None => 0,
            Some("typed native mask pixel count exceeds its limit") => 1,
            Some(_) => 2,
        };
        refused[kind] += 1;
    }
    assert!(refused.iter().all(|n| *n > 5_000), "{refused:?}");
}

#[test]
fn a_source_goes_with_its_record_or_not() {
    let map = [1.0, 0.0, 0.0, 1.0, 2.0, -3.0];
    let fits = |kind, at, size| live::source_fits(kind, (at, size), (4, 5), &map);
    assert_eq!(fits(0, (2, -3), (4, 5)), Ok(()));
    for kind in 1..4 {
        let why = "embedded source requires a raster fallback";
        assert_eq!(fits(kind, (2, -3), (4, 5)), Err(why.into()));
    }
    for (at, size) in [
        ((2, -2), (4, 5)),
        ((1, -3), (4, 5)),
        ((2, -3), (5, 5)),
        ((2, -3), (4, 4)),
    ] {
        let why = "invalid embedded source transform or fallback extent";
        assert_eq!(fits(0, at, size), Err(why.into()));
    }
}

#[test]
fn a_cmyk_documents_words_and_what_they_claim_go_together() {
    for word in 82..=88 {
        let rung = |which: u32, carries: bool| live::claim(which, &[46, word, 79], carries);
        let stacked = "a CMYK stacked layer effect requires DRDC 88";
        let missing = "invalid native CMYK stacked effects word";
        assert_eq!(rung(1, true).is_ok(), word == 88);
        assert_eq!(rung(1, true).err(), (word != 88).then(|| stacked.into()));
        assert_eq!(rung(1, false).err(), (word == 88).then(|| missing.into()));
        let channel = "a CMYK alpha channel or vector mask requires DRDC 85";
        assert_eq!(rung(2, true).err(), (word < 85).then(|| channel.into()));
        let missing = "invalid native CMYK channel word";
        assert_eq!(rung(2, false).err(), (word == 85).then(|| missing.into()));
        assert_eq!(rung(0, true), Ok(()));
    }
    let other: [&[u32]; 4] = [&[], &[46], &[46, 106], &[46, 40, 39]];
    for words in other {
        assert_eq!(
            live::claim(0, words, true),
            Err("invalid native blend-if channel".into())
        );
        assert_eq!(live::claim(0, words, false), Ok(()));
        assert_eq!(live::claim(1, words, false), Ok(()));
        let stacked = "native stacked layer effects require DRDC 89";
        assert_eq!(live::claim(1, words, true), Err(stacked.into()));
        assert_eq!(live::claim(2, words, true), Ok(()));
        let warp = words
            .contains(&40)
            .then(|| "warp is unavailable at 32-bit float".to_string());
        assert_eq!(live::claim(3, words, true).err(), warp);
    }
    assert_eq!(live::claim(1, &[46, 89], true), Ok(()));
    let word = "invalid native stacked effects word";
    assert_eq!(live::claim(1, &[46, 89], false), Err(word.into()));
}
