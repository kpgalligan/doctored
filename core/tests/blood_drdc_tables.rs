//! The native file's small tables in Blood (`blood/{evaluation,mask_outside,label,identity,background,reference,spot_channel,sampler,
//! source_refusal,source_transform,comps}_native.blood`) against the Rust they replaced (`common/native_tables_oracle.rs`): what each is
//! written as, whole, stopped and past a bound, and what each is read as, from memory and from files.

use std::collections::BTreeMap;

use doctored_core::blood::probe_drdc::{self as live, Asked, Table};
use doctored_core::blood::probe_native::{Input, Read};
use doctored_core::job_control::DrJobControl;

use crate::job_oracle::controlled;
use crate::native_tables_oracle as oracle;
use crate::random_bits::Random;

const KINDS: usize = 11;

fn below(random: &mut Random, n: usize) -> usize {
    (random.next() % n as u64) as usize
}

fn one_in(random: &mut Random, n: usize) -> bool {
    below(random, n) == 0
}

/// A record's index: mostly the next after `last`, now and then any.
fn index(random: &mut Random, last: &mut usize) -> usize {
    *last = match below(random, 24) {
        0 => below(random, 12),
        1 => *last,
        2 => u32::MAX as usize - below(random, 2),
        _ => *last + 1 + below(random, 3) / 2,
    };
    *last
}

fn lab(random: &mut Random) -> [u64; 3] {
    let edges = [0.0, -0.0, 100.0, -128.0, 127.0, 53.25, 0.1 + 0.2, 1e-310];
    let mut lab = [0.0; 3];
    lab[0] = edges[below(random, 3)];
    for v in &mut lab[1..] {
        *v = edges[below(random, 8)];
    }
    lab.map(|v: f64| if v.abs() > 127.9 { -v.abs() } else { v }.to_bits())
}

/// An ink `SpotInk` takes.
fn ink(random: &mut Random) -> [u64; 3] {
    let mut lab = lab(random);
    for v in &mut lab {
        let held = f64::from_bits(*v);
        *v = held.clamp(-128.0, 127.0).to_bits();
    }
    lab[0] = f64::from_bits(lab[0]).clamp(0.0, 100.0).to_bits();
    lab
}

fn map(random: &mut Random) -> [u64; 9] {
    let mut m = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    for (i, v) in m.iter_mut().enumerate() {
        let by = (random.next() % 2001) as f64 / 1000.0 - 1.0;
        *v += by * [0.3, 0.3, 50.0, 0.3, 0.3, 50.0, 1e-3, 1e-3, 0.1][i];
    }
    match below(random, 12) {
        0 => m = [0.0; 9],
        1 => m[below(random, 9)] = f64::NAN,
        2 => m[below(random, 9)] = -0.0,
        3 => m[8] = -1.0,
        _ => {}
    }
    m.map(f64::to_bits)
}

fn text(random: &mut Random) -> String {
    let n = [0, 3, 40, 4095, 4096, 4097, 1][below(random, 7)];
    let n = if one_in(random, 8) {
        n
    } else {
        1 + below(random, 30)
    };
    let mut text = "é".repeat(below(random, 2).min(n / 2));
    while text.len() < n {
        text.push(char::from(b'a' + below(random, 26) as u8));
    }
    if one_in(random, 40) && text.pop().is_some() {
        text.push('\0');
    }
    text
}

/// A table of kind `which`, mostly one a file may have.
fn table(random: &mut Random, which: usize) -> Table {
    let n = [0, 1, 2, 3, 7][below(random, 5)];
    let mut last = below(random, 2);
    let mut at = |random: &mut Random| index(random, &mut last);
    match which {
        0 => Table::Evaluation(one_in(random, 2)),
        1 => Table::Outside((0..n).map(|_| at(random)).collect()),
        2 => {
            let label = |r: &mut Random| [0, 8, 255, 1, 7, 4][below(r, 40).min(5)];
            Table::Labels((0..n).map(|_| (at(random), label(random))).collect())
        }
        3 => {
            let id = |r: &mut Random| match below(r, 30) {
                0 => 0,
                1 => u64::MAX,
                2..5 => 7,
                _ => r.next(),
            };
            Table::Ids((0..n).map(|_| id(random)).collect())
        }
        4 => Table::Background(
            (!one_in(random, 4)).then(|| (at(random), 1 + below(random, 2) as u32)),
        ),
        5 => {
            let v = |r: &mut Random| [0, -1, i32::MIN, i32::MAX, r.next() as i32][below(r, 5)];
            let entry = |r: &mut Random| (v(r), v(r));
            Table::References((0..n).map(|_| (at(random), entry(random))).collect())
        }
        6 => {
            let entry = |r: &mut Random| (ink(r), below(r, 101) as u8);
            let entries = (0..n).map(|_| {
                let (i, (lab, solidity)) = (at(random), entry(random));
                (i, lab, solidity)
            });
            Table::Spots(entries.collect())
        }
        7 => {
            let n = [11, 10, n][below(random, 12).min(2)];
            let size = |r: &mut Random| [0, 2, 255, 1, 3, 5][below(r, 90).min(5)];
            let place = |r: &mut Random| [r.next() as u32, 3, 4, 0][below(r, 4)];
            let entry = |r: &mut Random| [place(r), place(r), size(r)];
            Table::Samplers((0..n).map(|_| entry(random)).collect())
        }
        8 => {
            let n = n.min(3);
            Table::Refusals((0..n).map(|_| (at(random) as u32, text(random))).collect())
        }
        9 => Table::Maps((0..n).map(|_| (at(random) as u32, map(random))).collect()),
        _ => {
            let n = [0, 1, 90, 65_535, 65_536, 65_537, 200_000][below(random, 7)];
            Table::Comps((0..n).map(|i| (i % 251) as u8).collect())
        }
    }
}

/// What a file that may hold `table` is asked with: now and then too few records for it.
fn asked(random: &mut Random, which: usize) -> Asked {
    let records = [12, 12, 12, 30, 3, 1, 0][below(random, 7)];
    let masters: Vec<_> = (0..[12, 12, 30, 2, 0][below(random, 5)])
        .map(|i| [(40, 30), (1, 1), (9_999, 9_999), (100_000, 2)][i % 4])
        .collect();
    let bindings = if masters.is_empty() {
        0
    } else {
        [14, 14, 3][below(random, 3)]
    };
    let identity = [1.0, -0.0, 0.0, 1.0, 0.0, 0.0];
    let bindings = (0..bindings)
        .filter(|i| i % 9 != 7)
        .map(|layer| {
            let moved = [1.0, 0.0, 0.0, 1.0, 0.0, 5e-324];
            let matrix = if one_in(random, 30) { moved } else { identity };
            (layer, layer % masters.len(), matrix)
        })
        .collect();
    Asked {
        which,
        records,
        canvas: [[0, 9], [4, 4], [u32::MAX, u32::MAX]][below(random, 9).min(2)],
        masters,
        bindings,
    }
}

/// A table written both ways after `before` bytes: the answer, the bytes and the checkpoints.
fn written(table: &Table, before: usize, bound: u64, cancel: u64) -> (Result<(), String>, Vec<u8>) {
    let (mut got, mut want) = (vec![9; before], vec![9; before]);
    let run = |control: &DrJobControl| live::write_table(table, &mut got, bound, control);
    let (made, control) = controlled(cancel, run);
    let run = |control: &DrJobControl| oracle::write(table, &mut want, bound, control);
    let (due, job) = controlled(cancel, run);
    assert_eq!(made, due, "{table:?} {before} {bound} {cancel}");
    assert_eq!(got, want, "{table:?} {before} {bound} {cancel}");
    assert_eq!(control.checkpoints(), job.checkpoints(), "{table:?}");
    (made, got)
}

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

#[test]
fn small_tables_are_written_the_same() {
    let mut random = Random(4700);
    let mut heard = Heard::default();
    for round in 0..44_000 {
        let table = table(&mut random, round % KINDS);
        assert_eq!(live::table_size(&table), oracle::size(&table), "{table:?}");
        let (made, bytes) = written(&table, round % 5, u64::MAX, 0);
        heard.note(&made);
        if made.is_ok() && round % 7 == 0 {
            // The bound a field meets, and the one before it.
            for back in [0, 1, 5, 9] {
                let bound = (bytes.len() as u64).saturating_sub(back);
                heard.note(&written(&table, round % 5, bound, 0).0);
            }
        }
        if round % 110 < KINDS {
            for stop in 1..=12 {
                let control = DrJobControl::default();
                let _ = live::write_table(&table, &mut Vec::new(), u64::MAX, &control);
                if stop <= control.checkpoints() {
                    heard.note(&written(&table, 0, u64::MAX, stop).0);
                }
            }
        }
    }
    // The JSON of the comps at its cap, which neither side reads.
    for over in [0, 1] {
        let payload = Table::Comps(vec![b' '; (8 << 20) + over]);
        heard.note(&written(&payload, 0, u64::MAX, 0).0);
    }
    heard.each(
        &[
            "layer identities must be unique and non-zero",
            "too many color samplers (max 10)",
            "color sampler sample size must be 1, 3 or 5",
            "source profile refusal indices must be unique and sorted",
            "source profile refusal requires 1–4096 bytes of UTF-8 without NUL",
            "projective source binding indices must be unique and sorted",
            "source transform is nonfinite or singular",
            "high-depth native encoding exceeds its admitted size",
            "operation cancelled",
        ],
        30,
    );
    heard.each(&["layer comps exceed the .doctored payload cap"], 1);
}

/// Reads `bytes` both ways from memory, and compares the checkpoints.
fn read(bytes: &[u8], asked: &Asked, cancel: u64) -> Read<Table> {
    let run = |control: &DrJobControl| live::read_table(Input::Bytes(bytes), asked, control);
    let (got, control) = controlled(cancel, run);
    let run = |control: &DrJobControl| oracle::read(Input::Bytes(bytes), asked, control);
    let (want, job) = controlled(cancel, run);
    assert_eq!(got, want, "{asked:?} {}", bytes.escape_ascii());
    assert_eq!(control.checkpoints(), job.checkpoints(), "{asked:?}");
    got.0
}

/// Every refusal of a small table but those of the file under it.
const REFUSALS: [&str; 32] = [
    "unexpected end of file",
    "unsupported native evaluation schema",
    "invalid native evaluation policy",
    "unsupported native mask outside schema",
    "invalid native mask outside count",
    "invalid native mask outside reference order or index",
    "unsupported native layer label schema",
    "invalid native layer label count",
    "invalid native layer label reference order or index",
    "invalid native layer label code",
    "unsupported native layer identity schema",
    "invalid native layer identity count",
    "invalid native layer identity value",
    "unsupported native background mark schema",
    "invalid native background mark index",
    "invalid native background mark role",
    "unsupported native layer reference schema",
    "invalid native layer reference count",
    "invalid native layer reference order or index",
    "invalid native layer reference point",
    "unsupported native spot channel schema",
    "invalid native spot channel count",
    "invalid native spot channel order or index",
    "invalid native spot channel ink",
    "invalid native color sampler count",
    "invalid native color sampler sample size",
    "invalid source profile refusal table count",
    "invalid or duplicate source profile refusal asset",
    "source profile refusal length is out of range",
    "source profile refusal is not UTF-8",
    "invalid projective source table count",
    "invalid or duplicate projective source target",
];

/// Those fewer inputs reach.
const RARE: [&str; 6] = [
    "invalid native color sampler table tag or schema",
    "invalid source profile refusal table tag or schema",
    "invalid projective source table tag or schema",
    "projective source target has no retained binding",
    "projective source legacy slot is not identity",
    "source transform crosses the horizon or exceeds supported bounds",
];

/// The table as the oracle writes it, and bytes after it that its reader leaves.
fn stored(random: &mut Random, which: usize) -> (Vec<u8>, Asked) {
    let asked = asked(random, which);
    let mut bytes = Vec::new();
    // What a writer refuses is no file, so another is tried.
    while oracle::write(
        &table(random, which),
        &mut bytes,
        u64::MAX,
        &DrJobControl::default(),
    )
    .is_err()
        || bytes.is_empty()
    {
        bytes.clear();
    }
    if which == 3 && !one_in(random, 4) {
        // As many records as the table has.
        let records = (bytes.len() - 12) / 8;
        return (bytes, Asked { records, ..asked });
    }
    bytes.extend(vec![0xEE; below(random, 3)]);
    (bytes, asked)
}

/// Spoils a field: a byte of any, a number made one a branch looks for, or a whole f64.
fn spoil(random: &mut Random, bytes: &mut [u8]) {
    let at = below(random, bytes.len());
    match below(random, 5) {
        0 => bytes[at] = random.next() as u8,
        1 => bytes[at] ^= 1 << below(random, 8),
        2 => {
            let word = at / 4 * 4;
            if let Some(field) = bytes.get_mut(word..word + 4) {
                let value = [0, 1, 2, 3, 11, 12, 13, 4096, 4097, u32::MAX][below(random, 10)];
                field.copy_from_slice(&value.to_le_bytes());
            }
        }
        3 if bytes.len() >= 20 => {
            // An identity made another's, or none.
            let place = 12 + 8 * below(random, (bytes.len() - 12) / 8);
            let value: [u8; 8] = bytes[12..20].try_into().unwrap();
            let value = if one_in(random, 2) { [0; 8] } else { value };
            bytes[place..place + 8].copy_from_slice(&value);
        }
        _ => {
            let edges = [100.0_f64, 127.0, -128.0, f64::NAN, f64::INFINITY, -1e-9];
            let value = f64::from_bits(edges[below(random, 6)].to_bits() + random.next() % 2);
            // An entry's numbers follow its index, which follows the table's head.
            let places = (bytes.len().saturating_sub(16)) / 8;
            if places > 0 {
                let place = 16 + 8 * below(random, places);
                bytes[place..place + 8].copy_from_slice(&value.to_le_bytes());
            }
        }
    }
}

#[test]
fn small_tables_are_read_the_same() {
    let mut random = Random(4701);
    let mut heard = Heard::default();
    let mut whole = [0; KINDS - 1];
    for round in 0..40_000 {
        let which = round % (KINDS - 1);
        let (bytes, asked) = stored(&mut random, which);
        let made = read(&bytes, &asked, 0);
        whole[which] += usize::from(made.is_ok());
        heard.note(&made);
        for _ in 0..9 {
            let mut bytes = bytes.clone();
            for _ in 0..1 + below(&mut random, 2) {
                spoil(&mut random, &mut bytes);
            }
            heard.note(&read(&bytes, &asked, 0));
        }
        if round % 100 < KINDS - 1 {
            for stop in 1..=4 {
                let control = DrJobControl::default();
                let _ = oracle::read(Input::Bytes(&bytes), &asked, &control);
                if stop <= control.checkpoints() {
                    heard.note(&read(&bytes, &asked, stop));
                }
            }
        }
    }
    assert!(whole.iter().all(|&n| n > 500), "{whole:?}");
    heard.each(&REFUSALS, 30);
    heard.each(&RARE, 5);
    heard.each(&["operation cancelled"], 100);
}

#[test]
fn a_small_table_cut_at_every_length_and_spoilt_at_every_byte_is_refused_the_same() {
    let mut random = Random(4702);
    let mut cuts = 0;
    for round in 0..2000 {
        let (bytes, asked) = stored(&mut random, round % (KINDS - 1));
        if bytes.len() > 600 {
            continue;
        }
        for end in 0..=bytes.len() {
            let _ = read(&bytes[..end], &asked, 0);
            cuts += 1;
        }
        if round < 200 {
            for at in 0..bytes.len() {
                for value in [0, 1, 2, 0x7F, 0xFF, bytes[at] ^ 0x20] {
                    let mut bytes = bytes.clone();
                    bytes[at] = value;
                    let _ = read(&bytes, &asked, 0);
                }
            }
        }
    }
    assert!(cuts > 100_000, "{cuts}");
}

#[test]
fn small_tables_of_a_file_are_read_the_same() {
    let mut random = Random(4703);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a table");
    let path = path.to_str().unwrap();
    let mut refused = 0;
    for round in 0..3000 {
        let (mut bytes, asked) = stored(&mut random, round % (KINDS - 1));
        if round % 3 == 2 {
            spoil(&mut random, &mut bytes);
        }
        std::fs::write(path, &bytes).unwrap();
        let same = |input: Input<'_>| {
            let control = DrJobControl::default();
            let got = live::read_table(input, &asked, &control);
            assert_eq!(got, oracle::read(input, &asked, &control), "{asked:?}");
            got.0
        };
        let (cut, limit) = (None, u64::MAX);
        let made = same(Input::Typed { path, limit, cut });
        assert_eq!(made, same(Input::Byte { path, cut }));
        assert_eq!(made, read(&bytes, &asked, 0));
        // A take is refused past the limit: what the reader holds beside its window, and one byte less.
        if let Ok((_, after)) = made {
            let fixed = after.held + 1024 * 1024;
            for limit in [fixed, fixed - 1] {
                let made = same(Input::Typed { path, limit, cut });
                refused += usize::from(made.is_err());
            }
        }
    }
    assert!(refused > 500, "{refused}");
}
