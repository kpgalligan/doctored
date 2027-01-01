//! A PSD's layers and groups read in `blood/` against the `psd` crate 0.3.5 they were ported from, which is the oracle as it stands:
//! every layer, group and refusal, over every layered fixture, the views the import makes of them, and files written here with every
//! blend mode, divider, channel, compression and nesting, each cut at every length, with each of its lengths and counts spoilt, and
//! spoilt at random.
//!
//! Where the crate panics, the import answered one sentence, and so must the port, without a panic of its own.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, set_hook, take_hook, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Once;

use doctored_core::blood::probe_psd as live;
use doctored_core::ffi::dr_string_free;
use doctored_core::ffi_psd::dr_psd_import_report;
use serde_json::Value;

use crate::common::cpath;
use crate::random_bits::Random;
use crate::tiff_inputs::spoil;

const MALFORMED: &str = "PSD layer parser refused malformed or unsupported data";

// --------------------------------------------------------------- the oracle --

thread_local! {
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// Whether the crate panics, without a word of it on stderr.
fn caught<T>(work: impl FnOnce() -> T) -> Option<T> {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let before = take_hook();
        set_hook(Box::new(move |info| {
            if !QUIET.get() {
                before(info);
            }
        }));
    });
    QUIET.set(true);
    let made = catch_unwind(AssertUnwindSafe(work));
    QUIET.set(false);
    made.ok()
}

fn number(bytes: &[u8], at: usize) -> Option<usize> {
    let four = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes(four.try_into().unwrap()) as usize)
}

/// The file with no image resources and a composite of empty rows. The crate reads both, after the layers, and refuses the
/// file for them; the port does not read them, and the view the import hands it has nothing in them to refuse. A file whose sections
/// do not fit in it stays as it is: the crate refuses it before it reads any.
fn without_what_is_not_read(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut at = 26;
    for _ in 0..2 {
        at += 4 + number(bytes, at)?;
    }
    let end = at + 4 + number(bytes, at)?;
    let section = bytes.get(at..end)?;
    let mut out = [&bytes[..26], &[0; 8], section, &[0, 1]].concat();
    let rows = number(bytes, 14)?.min(30_000);
    out.resize(out.len() + 2 * rows * usize::from(bytes[13]), 0);
    Some(out)
}

/// What the import made of the crate's answer.
fn crate_reads(bytes: &[u8]) -> Result<live::Read, String> {
    let bytes = without_what_is_not_read(bytes).unwrap_or_else(|| bytes.to_vec());
    let psd = caught(|| psd::Psd::from_bytes(&bytes))
        .ok_or(MALFORMED)?
        .map_err(|e| format!("PSD layer parser refused this file: {e}"))?;
    let layer = |l: &psd::PsdLayer| {
        let flags = [l.visible(), l.is_clipping_mask()];
        let (name, blend) = (l.name().to_string(), l.blend_mode() as i32);
        (name, l.opacity(), flags, blend, l.parent_id())
    };
    let first = psd.layers().as_ptr() as usize;
    let mut groups: Vec<live::Group> = psd
        .groups()
        .iter()
        .map(|(&id, g)| {
            // The crate says where a group's layers start by where they are, an empty group's too.
            let held = psd.get_group_sub_layers(&id).unwrap();
            let start = (held.as_ptr() as usize - first) / size_of::<psd::PsdLayer>();
            let name = g.name().to_string();
            (id, name, g.parent_id(), start, start + held.len())
        })
        .collect();
    groups.sort_unstable();
    Ok(live::Read {
        depth: format!("{:?}", psd.depth()),
        color_mode: format!("{:?}", psd.color_mode()),
        layers: psd.layers().iter().map(layer).collect(),
        groups,
    })
}

/// How often each answer was met: a whole read, or a refusal by its words without their numbers.
#[derive(Default)]
struct Met(BTreeMap<String, usize>);

impl Met {
    /// Holds the port to the crate on one file.
    fn same(&mut self, bytes: &[u8], what: impl FnOnce() -> String) {
        let (got, want) = (live::psd_layers(bytes), crate_reads(bytes));
        assert_eq!(got, want, "{}", what());
        let answer = match got {
            Ok(_) => "read".into(),
            Err(why) => why.replace(|c: char| c.is_ascii_digit(), ""),
        };
        *self.0.entry(answer).or_default() += 1;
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

// ------------------------------------------------------------ files written --

/// A file as it is written, and where its lengths and counts are, each with its width.
#[derive(Clone, Default)]
struct Written {
    bytes: Vec<u8>,
    sizes: Vec<(usize, usize)>,
}

impl Written {
    fn raw(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    fn size(&mut self, width: usize, value: usize) {
        self.sizes.push((self.bytes.len(), width));
        self.raw(&(value as u64).to_be_bytes()[8 - width..]);
    }

    fn body(&mut self, bytes: &[u8]) {
        self.size(4, bytes.len());
        self.raw(bytes);
    }

    fn append(&mut self, other: &Self) {
        let from = self.bytes.len();
        self.raw(&other.bytes);
        let moved = other.sizes.iter().map(|&(at, width)| (from + at, width));
        self.sizes.extend(moved);
    }
}

/// One layer record: its rectangle, its channels' ids, compressions and data, and its extra data.
#[derive(Clone)]
struct Record {
    rect: [i32; 4],
    channels: Vec<(i16, u16, Vec<u8>)>,
    blend: [u8; 4],
    bytes: [u8; 4],
    mask: Vec<u8>,
    ranges: Vec<u8>,
    pascal: Vec<u8>,
    blocks: Vec<([u8; 4], [u8; 4], Vec<u8>)>,
}

impl Record {
    fn named(name: &str) -> Self {
        Self {
            rect: [0; 4],
            channels: Vec::new(),
            blend: *b"norm",
            bytes: [255, 0, 8, 0],
            mask: Vec::new(),
            ranges: Vec::new(),
            pascal: name.as_bytes().to_vec(),
            blocks: Vec::new(),
        }
    }

    fn with(mut self, key: &[u8; 4], body: Vec<u8>) -> Self {
        self.blocks.push((*b"8BIM", *key, body));
        self
    }

    fn divider(self, kind: i32) -> Self {
        self.with(b"lsct", kind.to_be_bytes().to_vec())
    }
}

fn unicode(units: &[u16]) -> Vec<u8> {
    let mut out = (units.len() as u32).to_be_bytes().to_vec();
    out.extend(units.iter().flat_map(|unit| unit.to_be_bytes()));
    out
}

fn text(name: &str) -> Vec<u8> {
    unicode(&name.encode_utf16().collect::<Vec<_>>())
}

/// A file of `records` in their stored order, the bottom one first.
fn file(depth: u16, mode: u16, records: &[Record]) -> Written {
    let mut info = Written::default();
    info.size(2, records.len());
    for r in records {
        for side in r.rect {
            info.raw(&side.to_be_bytes());
        }
        info.size(2, r.channels.len());
        for (id, _, data) in &r.channels {
            info.raw(&id.to_be_bytes());
            info.size(4, data.len() + 2);
        }
        info.raw(b"8BIM");
        info.raw(&r.blend);
        info.raw(&r.bytes);
        let mut extra = Written::default();
        extra.body(&r.mask);
        extra.body(&r.ranges);
        extra.size(1, r.pascal.len());
        extra.raw(&r.pascal);
        extra.raw(&[0; 3][..(4 - (r.pascal.len() + 1) % 4) % 4]);
        for (signature, key, body) in &r.blocks {
            extra.raw(signature);
            extra.raw(key);
            extra.body(body);
            if key == b"luni" && body.len() >= 4 {
                extra.sizes.push((extra.bytes.len() - body.len(), 4));
            }
        }
        info.size(4, extra.bytes.len());
        info.append(&extra);
    }
    for (_, compression, data) in records.iter().flat_map(|r| &r.channels) {
        info.size(2, usize::from(*compression));
        info.raw(data);
    }
    if !info.bytes.len().is_multiple_of(2) {
        info.raw(&[0]);
    }
    let mut out = Written::default();
    out.raw(b"8BPS\0\x01\0\0\0\0\0\0\0\x03");
    out.raw(&[0, 0, 0, 2, 0, 0, 0, 3]);
    out.raw(&depth.to_be_bytes());
    out.raw(&mode.to_be_bytes());
    out.size(4, 0);
    out.size(4, 0);
    out.size(4, info.bytes.len() + 8);
    out.size(4, info.bytes.len());
    out.append(&info);
    out.raw(&[0; 9]);
    out
}

const BLENDS: [&[u8; 4]; 28] = [
    b"pass", b"norm", b"diss", b"dark", b"mul ", b"idiv", b"lbrn", b"dkCl", b"lite", b"scrn",
    b"div ", b"lddg", b"lgCl", b"over", b"sLit", b"hLit", b"vLit", b"lLit", b"pLit", b"hMix",
    b"diff", b"smud", b"fsub", b"fdiv", b"hue ", b"sat ", b"colr", b"lum ",
];

fn random_bytes(random: &mut Random, most: usize) -> Vec<u8> {
    let len = random.below(most + 1);
    (0..len).map(|_| random.next() as u8).collect()
}

fn random_units(random: &mut Random) -> Vec<u16> {
    let mut units = Vec::new();
    for _ in 0..random.below(7) {
        match random.below(12) {
            0..=4 => units.push(32 + random.below(90) as u16),
            5..=7 => units.push(random.below(0xD800) as u16),
            8 | 9 => {
                units.push(0xD800 + random.below(0x400) as u16);
                units.push(0xDC00 + random.below(0x400) as u16);
            }
            10 => units.push(0),
            _ => units.push(0xE000 + random.below(0x2000) as u16),
        }
    }
    if random.below(40) == 0 {
        units.push(0xD800 + random.below(0x800) as u16);
    }
    units
}

fn random_record(random: &mut Random) -> Record {
    let mut r = Record::named("");
    r.pascal = match random.below(4) {
        0 => random_bytes(random, 9),
        1 => "é漢🎨".as_bytes()[..random.below(10)].to_vec(),
        _ => b"Layer 12345"[..random.below(12)].to_vec(),
    };
    r.blend = *BLENDS[random.below(28)];
    r.bytes = std::array::from_fn(|_| random.next() as u8);
    r.bytes[1] &= 1;
    let sections = [random.below(3) == 0, random.below(3) == 0];
    r.mask = random_bytes(random, if sections[0] { 36 } else { 0 });
    r.ranges = random_bytes(random, if sections[1] { 40 } else { 0 });
    let rows = random.below(4) as i32;
    let top = random.below(9) as i32 - 4;
    r.rect = [top, -3, top + rows, 5];
    for _ in 0..random.below(5) {
        let id = random.below(6) as i16 - 3;
        let kinds = if random.below(9) == 0 { 7 } else { 5 };
        let compression = [0, 0, 1, 1, 1, 2, 3][random.below(kinds)];
        let table = if compression == 1 {
            2 * r.rect[2].abs_diff(top) as usize + 4
        } else {
            0
        };
        let mut data = random_bytes(random, 12);
        if random.below(20) > 0 {
            data.resize(data.len() + table, 0);
        }
        r.channels.push((id, compression, data));
    }
    for _ in 0..random.below(4) {
        let signature = if random.below(5) == 0 {
            *b"8B64"
        } else {
            *b"8BIM"
        };
        let (key, mut body) = match random.below(6) {
            0..=2 => (*b"luni", unicode(&random_units(random))),
            3 => {
                let kind = random.below(6) as i32 - 1;
                let mut body = kind.to_be_bytes().to_vec();
                body.resize([4, 12, 16, 16, 20, 8][random.below(6)], 0);
                (*b"lsct", body)
            }
            _ => (*b"lclr", random_bytes(random, 9)),
        };
        if key == *b"luni" {
            body.resize(body.len() + [0, 0, 2, 3][random.below(4)], 0);
        }
        r.blocks.push((signature, key, body));
    }
    r
}

/// Records nested at random, mostly balanced: a folder is stored above what it holds, its bounding divider below.
fn nested(random: &mut Random, depth: usize, out: &mut Vec<Record>) {
    for _ in 0..random.below(4) {
        if depth < 5 && random.below(3) == 0 {
            out.push(random_record(random).divider(3));
            nested(random, depth + 1, out);
            let open = 1 + random.below(2) as i32;
            out.push(random_record(random).divider(open));
        } else {
            out.push(random_record(random));
        }
    }
}

// --------------------------------------------------------------- the tests --

fn files(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if path.is_dir() {
            files(&path, out);
        } else if matches!(kind, "psd" | "psb" | "tif" | "tiff") {
            out.push(path);
        }
    }
}

/// Every layered fixture, and the view the import hands the reader of each, whole, cut and spoilt.
#[test]
fn every_fixture_reads_the_same() {
    let mut list = Vec::new();
    files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
        &mut list,
    );
    list.sort();
    let mut random = Random(4901);
    let (mut met, mut viewed) = (Met::default(), Met::default());
    let (mut psds, mut views, mut layers, mut groups) = (0, 0, 0, 0);
    for path in &list {
        let bytes = std::fs::read(path).unwrap();
        let name = path.display();
        if bytes.starts_with(b"8BPS") {
            psds += 1;
            met.same(&bytes, || format!("{name}"));
            // The layer section's own part of it, spoilt where its records are.
            let from = 26 + 4 + number(&bytes, 26).unwrap();
            let from = from + 4 + number(&bytes, from).unwrap();
            let head = [&bytes[..26], &[0; 8]].concat();
            let most = (bytes.len() - from).min(6000);
            for round in 0..150 {
                let mut records = bytes[from..from + most].to_vec();
                spoil(&mut random, &mut records);
                let file = [&head, &records, &bytes[from + most..]].concat();
                met.same(&file, || format!("{name}, spoiling {round}"));
            }
        }
        // A 16-bit file's records are in a tail block, and a PSB's or a TIFF's are no PSD's: the import makes one of them.
        let Ok(view) = live::psd_view(&bytes) else {
            continue;
        };
        views += 1;
        let read = live::psd_layers(&view).unwrap();
        layers += read.layers.len();
        groups += read.groups.len();
        viewed.same(&view, || format!("the view of {name}"));
        let step = 1 + view.len() / 3000;
        for end in (0..view.len()).step_by(step) {
            viewed.same(&view[..end], || format!("the view of {name} to {end}"));
        }
        for round in 0..400 {
            let mut spoilt = view.clone();
            spoil(&mut random, &mut spoilt);
            viewed.same(&spoilt, || format!("the view of {name}, spoiling {round}"));
        }
    }
    assert!(psds > 120 && views > 120, "{psds} PSDs, {views} views");
    assert!(
        layers > 400 && groups > 20,
        "{layers} layers, {groups} groups"
    );
    met.holds(
        50,
        &["read", MALFORMED, "Unknown blending mode", "version of"],
    );
    viewed.holds(1000, &["read", MALFORMED]);
}

#[test]
fn each_header_byte_reads_the_same() {
    let mut met = Met::default();
    let whole = file(8, 3, &[Record::named("Layer")]).bytes;
    for at in 0..26 {
        for value in 0..=255 {
            let mut bytes = whole.clone();
            bytes[at] = value;
            met.same(&bytes, || format!("byte {at} as {value}"));
        }
    }
    for side in [14, 18] {
        for value in [
            0u32,
            1,
            29_999,
            30_000,
            30_001,
            300_000,
            0x8000_0000,
            u32::MAX,
        ] {
            let mut bytes = whole.clone();
            bytes[side..side + 4].copy_from_slice(&value.to_be_bytes());
            met.same(&bytes, || format!("side {side} as {value}"));
        }
    }
    for depth in [1, 8, 16, 32] {
        for mode in 0..=10 {
            let bytes = file(depth, mode, &[Record::named("Layer")]).bytes;
            met.same(&bytes, || format!("depth {depth}, mode {mode}"));
        }
    }
    met.holds(
        1,
        &[
            "'The first four bytes (indices -) of a PSD must always equal [, , , ],\n         which in string form is 'BPS'.'.",
            "'Bytes  and  (indices -) must always be [, ], Representing a PSD version of .'.",
            "'Bytes - (indices -) must be zeroes'.",
            "'Invalid channel count: . Must be  <= channel count <= '.",
            "'Invalid height: . Must be  <= height <= ,'.",
            "'Invalid width: . Must be  <= width <= ,'.",
            "'Depth  is invalid. Must be , ,  or '.",
            "'Invalid color mode . Must be , , , , , ,  or '.",
        ],
    );
}

#[test]
fn each_mode_flag_and_name_reads_the_same() {
    let mut met = Met::default();
    for blend in BLENDS {
        let mut r = Record::named("Layer");
        r.blend = *blend;
        met.same(&file(8, 3, &[r.clone()]).bytes, || format!("{blend:?}"));
        for at in 0..4 {
            let mut other = r.clone();
            other.blend[at] ^= 0x20;
            met.same(&file(8, 3, &[other]).bytes, || format!("near {blend:?}"));
        }
    }
    assert_eq!(met.count("read"), 28);
    for at in 0..4 {
        for value in 0..=255 {
            let mut r = Record::named("Layer");
            r.bytes[at] = value;
            met.same(&file(8, 3, &[r]).bytes, || format!("byte {at} as {value}"));
        }
    }
    // A Pascal name of every length, its padding with it, and every pair of bytes as one.
    for len in 0..=255 {
        let mut r = Record::named("");
        r.pascal = (0..len).map(|i| i as u8).collect();
        let records = [r, Record::named("above")];
        met.same(&file(8, 3, &records).bytes, || format!("{len} bytes"));
    }
    for pair in 0..=0xFFFF_u16 {
        let mut r = Record::named("");
        r.pascal = [b"a", &pair.to_be_bytes()[..], &[0xA0]].concat();
        met.same(&file(8, 3, &[r]).bytes, || format!("{pair:x}"));
    }
    // Every UTF-16 unit alone, and after and before each kind of surrogate.
    for unit in 0..=0xFFFF_u16 {
        let sides: &[[u16; 2]] = match unit {
            0xD7F0..=0xE00F => &[[97, 98], [0xD83C, 98], [97, 0xDFA8], [0xD83C, 0xDFA8]],
            _ => &[[97, 98]],
        };
        for [before, after] in sides {
            let units = [*before, unit, *after];
            let r = Record::named("old").with(b"luni", unicode(&units));
            met.same(&file(8, 3, &[r]).bytes, || format!("{units:x?}"));
        }
    }
    met.holds(
        28,
        &[
            "read",
            MALFORMED,
            "Unknown blending mode: [\n    ,\n    ,\n    ,\n    ,\n]'.",
        ],
    );
}

#[test]
fn each_channel_and_its_rows_read_the_same() {
    let mut met = Met::default();
    for id in i16::MIN..=i16::MAX {
        let mut r = Record::named("Layer");
        r.channels = vec![(id, 0, vec![1, 2])];
        met.same(&file(8, 3, &[r]).bytes, || format!("channel {id}"));
    }
    let edges = [
        i32::MIN,
        i32::MIN + 1,
        -70_000,
        -3,
        -1,
        0,
        1,
        2,
        3,
        4,
        70_000,
        i32::MAX - 1,
        i32::MAX,
    ];
    for compression in [0, 1, 2, 3, 4, 255, 256, u16::MAX] {
        for len in 0..9 {
            for top in edges {
                for bottom in edges {
                    let mut r = Record::named("Layer");
                    r.rect = [top, 0, bottom, 4];
                    r.channels = vec![(0, compression, vec![7; len]), (0, 0, vec![1])];
                    let bytes = file(8, 3, &[r]).bytes;
                    met.same(&bytes, || {
                        format!("compression {compression}, {len} bytes, rows {top} to {bottom}")
                    });
                }
            }
        }
    }
    met.holds(
        100,
        &[
            "read",
            MALFORMED,
            "invalid channel id",
            "invalid layer channel compression",
        ],
    );
}

#[test]
fn each_divider_and_nesting_reads_the_same() {
    let mut met = Met::default();
    for kind in -2..=6 {
        for len in 0..=24 {
            let mut body = i32::to_be_bytes(kind).to_vec();
            body.extend(*b"8BIMpass\0\0\0\x01\0\0\0\0\0\0\0\0");
            body.truncate(len);
            let records = [
                Record::named("end").divider(3),
                Record::named("held"),
                Record::named("it")
                    .with(b"lsct", body)
                    .with(b"luni", text("named")),
                Record::named("top"),
            ];
            met.same(&file(8, 3, &records).bytes, || {
                format!("divider {kind} of {len}")
            });
        }
    }
    // Every order of six records, each a layer, an open or closed folder, or a divider's end.
    for code in 0..4usize.pow(6) {
        let records: Vec<Record> = (0..6)
            .map(|i| match code / 4usize.pow(i) % 4 {
                0 => Record::named(&format!("layer {i}")),
                kind => Record::named(&format!("divider {i}")).divider(kind as i32),
            })
            .collect();
        met.same(&file(8, 3, &records).bytes, || format!("order {code}"));
    }
    // The last of two dividers and of two names, and a divider's own after it.
    for (first, last) in [(1, 0), (0, 1), (2, 9), (9, 2), (3, 3)] {
        let r = Record::named("a").divider(first).with(b"luni", text("b"));
        let r = r.divider(last).with(b"luni", text("c"));
        let records = [Record::named("end").divider(3), r];
        met.same(&file(8, 3, &records).bytes, || {
            format!("{first} then {last}")
        });
    }
    // Folders a thousand deep, and one that is never closed.
    let mut deep: Vec<Record> = (0..1000)
        .map(|i| Record::named(&format!("end {i}")).divider(3))
        .collect();
    deep.push(Record::named("held"));
    deep.extend((0..1000).map(|i| Record::named(&format!("folder {i}")).divider(1)));
    met.same(&file(8, 3, &deep).bytes, || "a thousand deep".into());
    met.same(&file(8, 3, &deep[500..]).bytes, || "never closed".into());
    met.holds(100, &["read", MALFORMED]);
}

#[test]
fn a_count_of_layers_reads_the_same_either_side_of_its_sign() {
    let mut met = Met::default();
    let records = vec![Record::named("x"); 33_000];
    let whole = file(8, 3, &records).bytes;
    for count in [0, 1, -1, 2, -2, 32_767, -32_767, i16::MIN] {
        let mut bytes = whole.clone();
        bytes[42..44].copy_from_slice(&count.to_be_bytes());
        met.same(&bytes, || format!("a count of {count}"));
        assert_eq!(
            live::psd_layers(&bytes).unwrap().layers.len(),
            usize::from(count.unsigned_abs())
        );
    }
    assert_eq!(met.count("read"), 8);
}

/// Each length and count at its edges, and the whole cut at every length.
#[test]
fn each_length_and_count_reads_the_same() {
    let mut met = Met::default();
    let mut random = Random(4902);
    let (mut sizes, mut cuts) = (0, 0);
    for round in 0..120 {
        let mut records = Vec::new();
        nested(&mut random, 0, &mut records);
        let whole = file(8, 3, &records);
        for end in 0..=whole.bytes.len() {
            cuts += 1;
            met.same(&whole.bytes[..end], || format!("file {round} to {end}"));
        }
        for &(at, width) in &whole.sizes {
            sizes += 1;
            let held = &whole.bytes[at..at + width];
            let value = held.iter().fold(0u64, |v, &b| v << 8 | u64::from(b));
            let left = (whole.bytes.len() - at) as u64;
            let near = [value, left].map(|v| [v.wrapping_sub(1), v + 1, v + 2, v + 4, v * 2]);
            let top = 1u64 << (8 * width - 1);
            let edges = [
                0,
                1,
                2,
                3,
                4,
                left,
                top - 1,
                top,
                top + 1,
                2 * top - 2,
                2 * top - 1,
            ];
            for value in near.iter().flatten().chain(&edges) {
                let mut bytes = whole.bytes.clone();
                bytes[at..at + width].copy_from_slice(&value.to_be_bytes()[8 - width..]);
                met.same(&bytes, || format!("file {round}, {value} at {at}"));
            }
        }
    }
    assert!(sizes > 3000 && cuts > 20_000, "{sizes} sizes, {cuts} cuts");
    met.holds(1000, &["read", MALFORMED]);
    met.holds(
        10,
        &["invalid layer channel compression", "invalid channel id"],
    );
}

#[test]
fn files_spoilt_at_random_read_the_same() {
    let mut met = Met::default();
    let mut random = Random(4903);
    for round in 0..6000 {
        let mut records = Vec::new();
        nested(&mut random, 0, &mut records);
        let depth = [1, 8, 16, 32][random.below(4)];
        let mode = [0, 1, 2, 3, 4, 7, 8, 9][random.below(8)];
        let whole = file(depth, mode, &records).bytes;
        met.same(&whole, || format!("file {round}"));
        for spoiling in 0..60 {
            let mut bytes = whole.clone();
            spoil(&mut random, &mut bytes);
            met.same(&bytes, || format!("file {round}, spoiling {spoiling}"));
        }
    }
    met.holds(50_000, &["read", MALFORMED]);
    met.holds(
        100,
        &[
            "Unknown blending mode",
            "invalid layer channel compression",
            "invalid channel id",
            "you provided",
            "in string form",
            "version of",
            "must be zeroes",
            "Invalid height",
            "Invalid width",
        ],
    );
}

// ---------------------------------------------------------------- the import --

fn report(bytes: &[u8]) -> Value {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("spoilt.psd");
    std::fs::write(&path, bytes).unwrap();
    let text = unsafe { dr_psd_import_report(cpath(&path).as_ptr(), ptr::null_mut()) };
    assert!(!text.is_null());
    let said = unsafe { std::ffi::CStr::from_ptr(text) }.to_str().unwrap();
    let value = serde_json::from_str(said).unwrap();
    unsafe { dr_string_free(text) };
    value
}

/// The two refusals a file reaches through the import, past the import's own walk, in the words they always had.
#[test]
fn the_import_says_what_the_crate_said() {
    let fixture = "tests/fixtures/psd_10c/nested.psd";
    let whole = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(fixture)).unwrap();
    assert_eq!(report(&whole)["layered_available"], Value::Bool(true));
    let find = |what: &[u8]| whole.windows(what.len()).position(|w| w == what).unwrap();
    let refusal = |at: usize, with: &[u8]| {
        let mut bytes = whole.clone();
        bytes[at..at + with.len()].copy_from_slice(with);
        report(&bytes)["layered_refusal"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let key = refusal(find(b"8BIMnorm") + 4, b"nor?");
    assert!(
        key.ends_with(
            "PSD layer parser refused this file: Failed to parse PSD layer: 'Unknown blending mode: [\n    110,\n    111,\n    114,\n    63,\n]'."
        ),
        "{key}"
    );
    let name = refusal(find(b"8BIMluni") + 16, &[0xD8, 0x00]);
    assert!(name.ends_with(MALFORMED), "{name}");
}
