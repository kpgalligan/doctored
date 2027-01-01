//! The retained sources' tables of a native file in Blood (`blood/native_{stream,sources,sources_raw,source_resources}.blood`) against
//! the Rust they replaced (`common/native_sources_oracle.rs`): what each table says and what is left of the reader after it, from
//! memory and from files, and what a table is written as, whole and stopped.

use std::collections::BTreeMap;

use doctored_core::blood::probe_native::{self as live, Input, Question, Tables, Trace};
use doctored_core::job_control::DrJobControl;

use crate::job_oracle::controlled;
use crate::native_inputs::{self as inputs, Table, VERSIONS};
use crate::native_sources_oracle as oracle;
use crate::random_bits::Random;

type Read = live::Read<Tables>;

/// Reads `bytes` both ways from memory.
fn same(bytes: &[u8], q: Question) -> Read {
    let got = live::parse(Input::Bytes(bytes), q);
    let want = oracle::parse(Input::Bytes(bytes), q);
    assert_eq!(got, want, "{q:?} {}", bytes.escape_ascii());
    got.0
}

/// The sentences refused with, and how often.
#[derive(Default)]
struct Heard(BTreeMap<String, usize>);

impl Heard {
    fn note<T>(&mut self, made: &Result<T, String>) {
        if let Err(why) = made {
            *self.0.entry(why.clone()).or_default() += 1;
        }
    }

    fn each(&self, sentences: &[&str], least: usize) {
        for why in sentences {
            let heard = self.0.get(*why).copied().unwrap_or(0);
            assert!(heard >= least, "{why}: {heard} of {:?}", self.0);
        }
    }
}

/// Every refusal of a source table but those the caps' own test reaches.
const REFUSALS: [&str; 47] = [
    "unexpected end of file",
    "invalid binary source base-table version",
    "unsupported native source-table version",
    "missing embedded source asset table",
    "invalid embedded source asset count",
    "embedded source slot exceeds its byte limit",
    "embedded source identity is not ASCII",
    "invalid embedded source identity or revision",
    "duplicate embedded source identity and revision",
    "unsupported embedded source depth or flags",
    "precision prototype dimensions exceed the supported pixel limit",
    "float native raster byte length differs from its dimensions",
    "embedded source PNG exceeds its byte limit",
    "invalid embedded source binding count",
    "invalid or duplicate embedded source reference",
    "unsupported embedded source sampling filter",
    "unsupported embedded source flags",
    "linked source path is not UTF-8",
    "linked source fingerprint is not ASCII",
    "source link requires an absolute path of at most 16 KiB without NUL",
    "source fingerprint requires exactly 64 lowercase hexadecimal SHA256 characters",
    "invalid linked source presence flag",
    "unreferenced embedded source asset",
    "retained RAW requires a genuine RGBA16 developed master",
    "retained RAW descriptor is not UTF-8",
    "invalid retained RAW presence flag",
    "missing retained RAW payload table",
    "invalid retained RAW payload count",
    "retained RAW payload exceeds its nonempty 256 MiB limit",
    "invalid retained RAW payload reference",
    "unreferenced retained RAW payload",
    "source attachment table must match asset count",
    "retained RAW requires genuine u16 master",
    "source descriptor is not UTF-8",
    "invalid source attachment presence flag",
    "source attachment reference count exceeds one to sixteen",
    "missing source binary resource pool",
    "invalid source binary resource count",
    "source binary resource exceeds its nonempty 256 MiB limit",
    "invalid source binary resource reference",
    "unreferenced source binary resource",
    "live filter table must match retained binding count",
    "live filter mask reference count exceeds its bound",
    "invalid live filter mask reference",
    "live-filter native version requires a live filter record",
    "invalid RAW descriptor: expected ident at line 1 column 2",
    "source attachment manifest disagrees with binary references",
];

#[test]
fn source_tables_are_read_the_same() {
    let mut random = Random(4600);
    let mut heard = Heard::default();
    let mut read: BTreeMap<u32, usize> = BTreeMap::new();
    let mut dropped = 0;
    for round in 0..60_000 {
        let version = VERSIONS[round % VERSIONS.len()];
        let (table, q) = inputs::table(&mut random, version);
        let made = same(&table.bytes, q);
        heard.note(&made);
        if let Ok((tables, _)) = &made {
            *read.entry(version).or_default() += 1;
            dropped += tables.bindings.iter().filter(|b| b.dropped).count();
            heard.note(&tables.descriptors);
            heard.note(&tables.originals);
        }
        for _ in 0..9 {
            let (mut spoilt, mut q) = (table.clone(), q);
            inputs::spoil(&mut random, &mut spoilt, &mut q);
            let made = same(&spoilt.bytes, q);
            heard.note(&made);
            if let Ok((tables, _)) = &made {
                heard.note(&tables.descriptors);
            }
        }
    }
    assert!(
        read.len() == 10 && read.values().all(|&n| n > 1500),
        "{read:?}"
    );
    assert!(dropped > 5000, "{dropped}");
    heard.each(&REFUSALS, 15);
}

#[test]
fn a_source_table_cut_at_every_length_is_refused_the_same() {
    let mut random = Random(4601);
    let mut cuts = 0;
    for round in 0..600 {
        let (table, q) = inputs::table(&mut random, VERSIONS[round % VERSIONS.len()]);
        for end in 0..=table.bytes.len() {
            let _ = same(&table.bytes[..end], q);
            cuts += 1;
        }
    }
    assert!(cuts > 300_000, "{cuts}");
}

#[test]
fn every_byte_of_a_source_table_matters_the_same() {
    let mut random = Random(4602);
    for version in VERSIONS {
        let (table, q) = inputs::table(&mut random, version);
        for at in 0..table.bytes.len() {
            for value in [0, 1, 2, 0x7F, 0xFF, table.bytes[at] ^ 0x20] {
                let mut bytes = table.bytes.clone();
                bytes[at] = value;
                let _ = same(&bytes, q);
            }
        }
    }
}

/// Reads a file both ways; each side opens it afresh, `write` having written it.
fn same_file<'a>(write: &dyn Fn(), input: Input<'a>, q: Question) -> Read {
    write();
    let got = live::parse(input, q);
    write();
    let want = oracle::parse(input, q);
    assert_eq!(got, want, "{input:?} {q:?}");
    got.0
}

/// What a typed file's takes are admitted beside: the window, the bookkeeping, and this file's own bytes to spare.
const FIXED: u64 = 5 * 1024 * 1024;

#[test]
fn source_tables_of_a_file_are_read_the_same() {
    let mut random = Random(4603);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a table");
    let path = path.to_str().unwrap();
    let mut heard = Heard::default();
    let (mut whole, mut limits, mut shrunk) = (0, 0, 0);
    for round in 0..1200 {
        let (mut table, mut q) = inputs::table(&mut random, VERSIONS[round % VERSIONS.len()]);
        if round % 3 == 2 {
            inputs::spoil(&mut random, &mut table, &mut q);
        }
        // One file in forty is longer than the read-ahead, its table past the first of it, and takes a profile past half of it.
        let long = round % 40 == 0;
        if long {
            table = Table::default();
            table.raw(&vec![9; 1_048_570]);
            q = long_table(&mut table);
        }
        let write = || std::fs::write(path, &table.bytes).unwrap();
        let typed = |limit| Input::Typed {
            path,
            limit,
            cut: None,
        };
        let made = same_file(&write, typed(u64::MAX), q);
        heard.note(&made);
        let byte = same_file(&write, Input::Byte { path, cut: None }, q);
        assert_eq!(byte, made);
        let Ok((_, after)) = made else { continue };
        whole += 1;
        // The same answer from memory, but for the reads.
        let (tables, held) = same(&table.bytes, q).unwrap();
        assert_eq!((tables, held.held), (byte.unwrap().0, after.held));
        let taken = after.held - 4 * 1024 * 1024;
        if long || round % 10 == 0 {
            // A limit that lets each take through, and each that does not.
            let steps = if long { 1 } else { taken };
            for step in 0..=steps {
                let limit = FIXED + if long { taken - 1 + step } else { step };
                let made = same_file(&write, typed(limit), q);
                assert_eq!(made.is_ok(), step == steps, "{limit}");
                limits += 1;
            }
        }
        if !long && round % 20 == 1 {
            // A file another process cuts once it is open, at every length.
            for length in 0..table.bytes.len() as u64 {
                let cut = Some(length);
                let limit = u64::MAX;
                let made = same_file(&write, Input::Typed { path, limit, cut }, q);
                heard.note(&made);
                heard.note(&same_file(&write, Input::Byte { path, cut }, q));
                shrunk += 1;
            }
        }
        if long {
            for back in [1, 40, 1000, 600_000, 1_100_000] {
                let cut = Some(table.bytes.len() as u64 - back);
                heard.note(&same_file(&write, Input::Byte { path, cut }, q));
            }
        }
    }
    assert!(
        whole > 550 && limits > 4000 && shrunk > 10_000,
        "{whole} {limits} {shrunk}"
    );
    heard.each(
        &[
            "high-depth native file shrank during read",
            "native file shrank during read",
        ],
        1000,
    );
}

/// A table of two masters whose first profile is past half the read-ahead, after what `out` has.
fn long_table(out: &mut Table) -> Question {
    let from = out.bytes.len() as u64;
    out.raw(b"RSRC");
    out.u32(2);
    for (n, profile) in [(0, 600_000), (1, 500_000)] {
        out.slot(format!("master-{n}").as_bytes());
        out.slot(&vec![n; profile]);
        out.u32(2);
        out.u32(2);
        out.u64(700);
        out.raw(&[n; 700]);
    }
    out.u32(2);
    for n in 0..2 {
        out.u32(n);
        out.u32(n);
        out.raw(&[0; 4]);
        out.raw(&[0; 48]);
    }
    Question {
        from,
        records: 2,
        version: 14,
        claims: [false; 2],
    }
}

/// `head`, then so many zeros, which no page of memory is taken for until one is written.
struct Large {
    bytes: Vec<u8>,
    at: usize,
}

impl Large {
    fn new(most: usize) -> Large {
        Large {
            bytes: vec![0; most],
            at: 0,
        }
    }
    fn raw(&mut self, bytes: &[u8]) {
        self.bytes[self.at..self.at + bytes.len()].copy_from_slice(bytes);
        self.at += bytes.len();
    }
    fn u32(&mut self, value: usize) {
        self.raw(&(value as u32).to_le_bytes());
    }
    fn u64(&mut self, value: usize) {
        self.raw(&(value as u64).to_le_bytes());
    }
    /// The rest of a table refused or not after what was written, both ways.
    fn read(&self, q: Question) -> Result<usize, String> {
        let bytes = Input::Bytes(&self.bytes[..self.at]);
        let got = live::parse_alone(bytes, q);
        assert_eq!(got, oracle::parse_alone(bytes, q));
        got.0.map(|((assets, _), _)| assets)
    }
}

fn asked(version: u32, records: usize) -> Question {
    Question {
        from: 0,
        records,
        version,
        claims: [false; 2],
    }
}

const MIB: usize = 1024 * 1024;

#[test]
fn a_source_tables_caps_are_the_same_from_both_sides() {
    // How many masters, and how many layers hold one.
    for (assets, bindings, records) in [
        (1023, 1023, 1023),
        (1024, 1024, 1024),
        (1025, 1025, 1025),
        (1, 7, 7),
        (1, 8, 7),
        (0, 1, 1),
        (1, 0, 1),
    ] {
        let mut out = Large::new(200_000);
        out.raw(b"RSRC");
        out.u32(assets);
        for n in 0..assets {
            out.u32(4);
            out.raw(format!("{n:04}").as_bytes());
            out.u32(0);
            out.u32(1);
            out.u32(1);
            out.u64(0);
        }
        out.u32(bindings);
        for n in 0..bindings {
            out.u32(n);
            out.u32(if n < assets { n } else { 0 });
            out.at += 52;
        }
        let good = (1..=1024).contains(&assets) && (1..=records).contains(&bindings);
        assert_eq!(
            out.read(asked(14, records)).is_ok(),
            good,
            "{assets} {bindings}"
        );
    }
    // A slot's length: an identity's, a profile's, a path's, and what follows is missing.
    let start = |out: &mut Large, advanced: bool| {
        out.raw(b"RSRC");
        out.u32(1);
        for _ in 0..1 + usize::from(advanced) {
            out.u32(1);
            out.raw(b"a");
        }
        if advanced {
            out.raw(&[16, 0, 0, 0]);
        }
    };
    let end = Err("unexpected end of file".to_string());
    let slot = Err("embedded source slot exceeds its byte limit".to_string());
    for (length, more) in [(128, true), (129, false), (127, true)] {
        let mut out = Large::new(1000);
        out.raw(b"RSRC");
        out.u32(1);
        out.u32(length);
        out.raw(&vec![b'a'; length]);
        assert_eq!(
            out.read(asked(14, 1)),
            if more { end.clone() } else { slot.clone() }
        );
    }
    for length in [16 * MIB, 16 * MIB + 1] {
        let mut out = Large::new(17 * MIB);
        start(&mut out, false);
        out.u32(length);
        out.at += length;
        let want = if length > 16 * MIB { &slot } else { &end };
        assert_eq!(&out.read(asked(14, 1)), want);
    }
    // The profiles together.
    for (count, last, want) in [
        (4, 16 * MIB, None),
        (5, 0, None),
        (
            5,
            1,
            Some("embedded source profile aggregate exceeds 64 MiB"),
        ),
    ] {
        let mut out = Large::new(66 * MIB);
        out.raw(b"RSRC");
        out.u32(count);
        for n in 0..count {
            out.u32(1);
            out.raw(&[b'a' + n as u8]);
            let length = if n == count - 1 { last } else { 16 * MIB };
            out.u32(length);
            out.at += length;
            out.u32(1);
            out.u32(1);
            out.u64(0);
        }
        let want = want.unwrap_or("unexpected end of file");
        assert_eq!(out.read(asked(14, 1)), Err(want.into()));
    }
    // A master's dimensions and its PNG's length.
    for (width, height, length, want) in [
        (10_000, 10_000, 1 << 30, "unexpected end of file"),
        (
            10_000,
            10_000,
            (1 << 30) + 1,
            "embedded source PNG exceeds its byte limit",
        ),
        (
            10_000,
            10_001,
            0,
            "precision prototype dimensions exceed the supported pixel limit",
        ),
    ] {
        let mut out = Large::new(1000);
        start(&mut out, false);
        out.u32(0);
        out.u32(width);
        out.u32(height);
        out.u64(length);
        assert_eq!(out.read(asked(14, 1)), Err(want.into()));
    }
    // A path's length.
    for length in [16 * 1024, 16 * 1024 + 1] {
        let mut out = Large::new(40_000);
        start(&mut out, true);
        out.u32(0);
        out.u32(1);
        out.u32(1);
        out.u64(0);
        out.u32(1);
        out.at += 60;
        out.raw(&[1]);
        out.u32(length);
        out.raw(&vec![b'/'; length]);
        out.raw(&[b'a'; 64]);
        assert_eq!(out.read(asked(16, 1)).is_ok(), length == 16 * 1024);
    }
}

/// `RSRC` with `count` 16-bit masters, each bound to a layer, `each` what follows a master's pixels.
fn masters(out: &mut Large, count: usize, each: &dyn Fn(&mut Large, usize)) {
    out.raw(b"RSRC");
    out.u32(count);
    for n in 0..count {
        for _ in 0..2 {
            out.u32(4);
            out.raw(format!("{n:04}").as_bytes());
        }
        out.raw(&[16, 0, 0, 0]);
        out.u32(0);
        out.u32(1);
        out.u32(1);
        out.u64(0);
        each(out, n);
    }
    out.u32(count);
    for n in 0..count {
        out.u32(n);
        out.u32(n);
        out.raw(&[0; 53]);
    }
}

#[test]
fn a_files_payloads_are_capped_the_same_from_both_sides() {
    let one = "retained RAW payload exceeds its nonempty 256 MiB limit";
    let all = "retained RAW payload aggregate exceeds 512 MiB";
    let blob = "source binary resource exceeds its nonempty 256 MiB limit";
    let pool = "retained RAW and source resources exceed the 1 GiB aggregate limit";
    let quarter = 256 * MIB;
    let cases: [(u32, &[usize], Option<&str>); 10] = [
        (18, &[quarter], None),
        (18, &[quarter + 1], Some(one)),
        (18, &[1, 0], Some(one)),
        (19, &[quarter, quarter], None),
        (19, &[quarter, quarter - 1, 1], None),
        (19, &[quarter, quarter, 1], Some(all)),
        (21, &[quarter + 1], Some(blob)),
        (21, &[2, 0], Some(blob)),
        (22, &[quarter, quarter, quarter, quarter], None),
        (22, &[quarter, quarter, quarter, quarter, 1], Some(pool)),
    ];
    let mut out = Large::new(1025 * MIB);
    for (version, lengths, want) in cases {
        // Only the headers of the case before are not zeros, and each case writes its own over them or past them.
        let mut at = Vec::new();
        out.at = 0;
        if version >= 21 {
            out.u32(16 + version as usize - 21);
        }
        let raw = |out: &mut Large, n: usize| {
            out.raw(&[1]);
            out.u32(n);
            out.u32(0);
        };
        masters(&mut out, lengths.len(), &|out, n| {
            if version < 21 {
                raw(out, n);
            }
        });
        if version >= 21 {
            out.raw(b"ATCH");
            out.u32(lengths.len());
            for n in 0..lengths.len() {
                raw(&mut out, n);
                out.raw(&[0]);
            }
        }
        out.raw(if version < 21 { b"RRAW" } else { b"RBIN" });
        out.u32(lengths.len());
        for &length in lengths {
            at.push(out.at);
            out.u64(length);
            // A length past the cap is refused before what it counts is looked for.
            out.at += if length > quarter { 0 } else { length };
        }
        let made = out.read(asked(version, lengths.len()));
        match want {
            None => assert_eq!(made, Ok(lengths.len()), "{version} {lengths:?}"),
            Some(why) => assert_eq!(made, Err(why.into()), "{version} {lengths:?}"),
        }
        for place in at {
            out.bytes[place..place + 8].fill(0);
        }
    }
    // A descriptor's length, in each table, and a filter's.
    for (version, tag) in [(18, 0), (21, 0), (22, 1), (23, 2)] {
        for length in [65_536, 65_537] {
            let mut out = Large::new(200_000);
            if version >= 21 {
                out.u32(16 + (version as usize + 1) % 2);
            }
            masters(&mut out, 1, &|out, _| {
                if version == 18 {
                    out.raw(&[1]);
                    out.u32(0);
                    out.u32(length);
                    out.at += length;
                }
            });
            if version >= 21 {
                out.raw(b"ATCH");
                out.u32(1);
                out.raw(&[1]);
                out.u32(0);
                let own = if tag == 0 { length } else { 0 };
                out.u32(own);
                out.at += own;
                out.raw(&[u8::from(tag == 1)]);
                if tag == 1 {
                    out.u32(length);
                    out.at += length;
                    out.u32(1);
                    out.u32(0);
                }
            }
            out.raw(if version < 21 { b"RRAW" } else { b"RBIN" });
            out.u32(1);
            out.u64(1);
            out.raw(&[9]);
            if tag == 2 {
                out.raw(b"LFLT");
                out.u32(1);
                out.raw(&[1]);
                out.u32(length);
                out.at += length;
                out.u32(0);
            }
            let made = out.read(asked(version, 1));
            assert_eq!(made.is_ok(), length == 65_536, "{version} {tag}: {made:?}");
        }
    }
    // How many references an attachment has, how many a filter, and how many resources a pool.
    for (references, filters, pool) in [
        (16, 16, 17),
        (17, 0, 17),
        (0, 0, 1),
        (1, 17, 1),
        (1, 16, 17),
        (1, 1, 33),
        (1, 1, 34),
    ] {
        let mut out = Large::new(20_000);
        out.u32(16);
        masters(&mut out, 1, &|_, _| ());
        out.raw(b"ATCH");
        out.u32(1);
        out.raw(&[0, 1]);
        out.u32(0);
        out.u32(references);
        for n in 0..references {
            out.u32(n);
        }
        out.raw(b"RBIN");
        out.u32(pool);
        for _ in 0..pool {
            out.u64(1);
            out.raw(&[9]);
        }
        out.raw(b"LFLT");
        out.u32(1);
        out.raw(&[1]);
        out.u32(0);
        out.u32(filters);
        for n in 0..filters {
            out.u32(pool.saturating_sub(n + 1));
        }
        let made = out.read(asked(23, 1));
        let used = references + filters >= pool;
        let good = (1..=16).contains(&references) && filters <= 16 && pool <= 33 && used;
        assert_eq!(
            made.is_ok(),
            good,
            "{references} {filters} {pool}: {made:?}"
        );
        assert_eq!(
            made == Err("invalid source binary resource count".into()),
            pool > 33
        );
    }
}

#[test]
fn a_files_payloads_are_copied_under_the_same_checkpoints() {
    let mut random = Random(4604);
    let (mut polls, mut stopped) = (0, 0);
    for round in 0..600 {
        let (table, q) = inputs::table(&mut random, VERSIONS[round % VERSIONS.len()]);
        let (got, control) = controlled(0, |job| live::copies(&table.bytes, q, job));
        let job = DrJobControl::default();
        assert_eq!(got, oracle::copies(&table.bytes, q, &job));
        assert_eq!(control.checkpoints(), job.checkpoints());
        polls += job.checkpoints();
        for at in 1..=job.checkpoints() {
            let (got, _) = controlled(at, |job| live::copies(&table.bytes, q, job));
            let (want, _) = controlled(at, |job| oracle::copies(&table.bytes, q, job));
            assert_eq!(got, want);
            stopped += usize::from(got == Err("operation cancelled".into()));
        }
    }
    assert!(polls > 1000 && stopped > 1000, "{polls} {stopped}");
}

// ------------------------------------------------------- the tables removed --

/// A `SOCT` table, or a `SOSM` one, with its count of assets or layers.
fn removed(random: &mut Random, stack: bool, allowed: [bool; 2]) -> (Table, usize) {
    let mut out = Table::default();
    let most = 1 + random.below(6);
    let entries: Vec<usize> = (0..most)
        .filter(|&n| n == 0 || random.below(3) > 0)
        .collect();
    out.raw(if stack { b"SOSM" } else { b"SOCT" });
    out.u32(1);
    out.u32(entries.len() as u32);
    let mut full = Vec::new();
    for &n in &entries {
        out.u32(n as u32);
        if stack {
            out.u32(1 + random.below(9) as u32);
            continue;
        }
        if allowed[1] && !full.is_empty() && random.below(3) == 0 {
            out.u32(4);
            out.u64(full[random.below(full.len())]);
            continue;
        }
        out.u32(1 + random.below(if allowed[0] { 3 } else { 2 }) as u32);
        let contents = 4 + random.below(20);
        out.u64(4 + contents as u64);
        out.raw([b"DRDC", b"RZDC"][random.below(2)]);
        out.raw(&vec![7; contents]);
        full.push(n as u64);
    }
    out.raw(&inputs::bytes(random, 5));
    (out, most)
}

#[test]
fn the_removed_tables_are_passed_over_the_same() {
    let mut random = Random(4605);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a table");
    let path = path.to_str().unwrap();
    let mut heard = Heard::default();
    let mut passed = [0; 2];
    for round in 0..60_000 {
        let stack = round % 3 == 0;
        let allowed = [random.below(2) == 0, random.below(2) == 0];
        let (table, count) = removed(&mut random, stack, allowed);
        let mut read = |input: Input, count: usize, allowed: [bool; 2]| {
            let made = match stack {
                true => {
                    let got = live::skip_stack(input, count);
                    assert_eq!(got, oracle::skip_stack(input, count), "{input:?}");
                    got.0.map(|_| ())
                }
                false => {
                    let [float, aliases] = allowed;
                    let got = live::skip_contents(input, count, float, aliases);
                    let want = oracle::skip_contents(input, count, float, aliases);
                    assert_eq!(got, want, "{input:?}");
                    got.0.map(|_| ())
                }
            };
            heard.note(&made);
            made.is_ok()
        };
        let whole = read(Input::Bytes(&table.bytes), count, allowed);
        assert!(whole);
        passed[usize::from(stack)] += 1;
        for _ in 0..5 {
            let (mut spoilt, mut q) = (table.clone(), asked(0, count));
            q.claims = allowed;
            inputs::spoil(&mut random, &mut spoilt, &mut q);
            read(Input::Bytes(&spoilt.bytes), q.records, q.claims);
        }
        if round < 1500 {
            for end in 0..table.bytes.len() {
                read(Input::Bytes(&table.bytes[..end]), count, allowed);
            }
        }
        if round < 300 {
            std::fs::write(path, &table.bytes).unwrap();
            read(Input::Byte { path, cut: None }, count, allowed);
            let limit = u64::MAX;
            let cut = None;
            read(Input::Typed { path, limit, cut }, count, allowed);
        }
    }
    assert!(passed[0] > 30_000 && passed[1] > 15_000);
    heard.each(
        &[
            "unexpected end of file",
            "invalid smart object contents table tag or schema",
            "invalid smart object contents table count",
            "invalid or duplicate smart object contents asset",
            "invalid smart object contents alias",
            "unsupported smart object contents kind",
            "smart object contents length is out of range",
            "smart object contents are not a DRDC document",
            "invalid stack mode table tag or schema",
            "invalid stack mode table count",
            "invalid or duplicate stack mode record",
            "invalid stack mode code",
        ],
        300,
    );
}

// ------------------------------------------------------------ what is written --

#[test]
fn source_tables_are_written_the_same() {
    let mut random = Random(4606);
    let mut heard = Heard::default();
    let mut versions: BTreeMap<u32, usize> = BTreeMap::new();
    let (mut stops, mut failures, mut bounds, mut back) = (0, 0, 0, 0);
    for round in 0..9000 {
        let owner = [8, 16][round % 2];
        let bound = inputs::bound(&mut random, owner);
        let fallback = match random.below(4) {
            0 => 400_000_000 - random.below(60) as u64,
            1 => random.next(),
            _ => random.below(1 << 20) as u64,
        };
        let sizes = live::table_sizes(owner, &bound, fallback);
        assert_eq!(sizes, oracle::table_sizes(owner, &bound, fallback));
        heard.note(&sizes);
        // What `out` holds before the table, and what may come of it.
        let written = |out: &Trace, most: u64, at: u64| {
            let run = |live: bool| {
                controlled(at, |job| {
                    let mut out = out.clone();
                    let made = match live {
                        true => live::encode(owner, &bound, &mut out, most, job),
                        false => oracle::encode(owner, &bound, &mut out, most, job),
                    };
                    (made, out)
                })
            };
            let ((got, control), (want, job)) = (run(true), run(false));
            assert!(got == want, "{round}: {:?} for {:?}", got.0, want.0);
            assert_eq!(control.checkpoints(), job.checkpoints(), "{round}");
            (got, job.checkpoints())
        };
        let start = Trace {
            bytes: inputs::bytes(&mut random, 9),
            ..Trace::default()
        };
        let ((made, whole), polls) = written(&start, u64::MAX, 0);
        heard.note(&made);
        assert_eq!(made.is_err(), sizes.is_err());
        let Ok((version, header, _, _, ref preflight)) = sizes else {
            continue;
        };
        heard.note(preflight);
        *versions.entry(version).or_default() += 1;
        if bound.is_empty() {
            assert!(whole == start);
            continue;
        }
        // The header's bytes are the table's but for the masters' pixels, whose own length counts among them.
        let pixels: u64 = (0..bound.len())
            .filter(|&n| !(0..n).any(|m| std::sync::Arc::ptr_eq(&bound[m].asset, &bound[n].asset)))
            .map(|n| {
                let mut out = Trace::default();
                let job = DrJobControl::default();
                live::put_pixels(&mut out, &bound[n].asset, u64::MAX, &job).unwrap();
                out.bytes.len() as u64 - 8
            })
            .sum();
        let length = (whole.bytes.len() - start.bytes.len()) as u64;
        assert_eq!(length, header + pixels, "{round}: version {version}");
        // It is read back.
        let q = Question {
            from: start.bytes.len() as u64,
            records: 20,
            version,
            claims: [true, owner == 16],
        };
        let (tables, after) = same(&whole.bytes, q).unwrap();
        assert_eq!((after.remaining, tables.bindings.len()), (0, bound.len()));
        assert_eq!(tables.descriptors, Ok(()));
        back += 1;
        let full = Trace {
            full: true,
            ..start.clone()
        };
        let _ = written(&full, u64::MAX, 0);
        if round % 30 < 2 {
            for at in 1..=polls {
                let ((made, _), _) = written(&start, u64::MAX, at);
                assert_eq!(made, Err("operation cancelled".into()));
                stops += 1;
            }
            for good in 0..whole.calls.len() {
                let failing = Trace {
                    good: Some(good),
                    ..start.clone()
                };
                let ((made, _), _) = written(&failing, u64::MAX, 0);
                assert!(made.unwrap_err().contains("the disk is full"));
                failures += 1;
            }
        }
        if round % 300 < 2 && whole.bytes.len() < 20_000 {
            for most in 0..=whole.bytes.len() as u64 {
                let ((made, _), _) = written(&start, most, 0);
                assert_eq!(made.is_ok(), most == whole.bytes.len() as u64);
                bounds += 1;
            }
        } else {
            let most = random.below(whole.bytes.len()) as u64;
            let ((made, _), _) = written(&start, most, 0);
            heard.note(&made);
        }
    }
    assert!(
        versions.len() == 10 && versions.values().all(|&n| n > 100),
        "{versions:?}"
    );
    assert!(stops > 10_000 && failures > 10_000 && bounds > 50_000 && back > 3000);
    heard.each(
        &[
            "embedded source encoding exceeds admitted byte bound",
            "retained RAW requires a genuine RGBA16 developed master",
            "host media cannot reinterpret a RAW source",
            "native fallback byte overflow",
            "embedded sources and layer fallbacks exceed the native pixel limit",
        ],
        20,
    );
}
