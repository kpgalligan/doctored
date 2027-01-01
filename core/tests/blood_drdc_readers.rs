//! The readers of the native file's larger tables in Blood (`blood/{comps,generated,path,warp}_native.blood`) against the Rust they
//! replaced (`common/native_readers_oracle.rs`), at both depths: what each says, what is left, every refusal, the reads and the
//! checkpoints. With them what they ask of a warp's field (`warp.blood`), a mask (`doc_mask.blood`) and a stack (`doc_group.blood`).

use std::collections::BTreeMap;
use std::sync::Arc;

use doctored_core::blood::probe_drdc_read::{self as live, Fallback, Offered};
use doctored_core::blood::probe_native::{Input, Read};
use doctored_core::job_control::DrJobControl;
use doctored_core::warp::{WarpField, WarpFilter};

use crate::drdc_inputs::{any, comps, one_in, paths, spoil, variations, warps, NUMBERS, TAG};
use crate::job_oracle::controlled;
use crate::native_inputs::Table;
use crate::native_readers_oracle::{self as oracle, over};
use crate::random_bits::{Random, EDGES};
use crate::warp_field_oracle as field;

const CAP: u64 = 1_600_000_000;

/// A table and what it is asked with, which a file's other records say.
#[derive(Clone, Debug)]
enum Asked {
    Comps {
        records: usize,
        ids: bool,
    },
    Variations {
        ink: bool,
        offered: Vec<Option<Offered>>,
    },
    Paths {
        layers: usize,
        sample_bytes: usize,
    },
    Warps {
        sample_bytes: u64,
        cap: u64,
        fallbacks: Vec<Option<Fallback>>,
    },
}

/// What a table is read as, whichever it is, and the reads of a file.
fn read(
    input: Input<'_>,
    asked: &Asked,
    job: &DrJobControl,
) -> (Read<String>, Read<String>, [u64; 2]) {
    fn told<T: std::fmt::Debug>(made: (Read<T>, u64)) -> (Read<String>, u64) {
        (
            made.0.map(|(made, after)| (format!("{made:?}"), after)),
            made.1,
        )
    }
    let other = DrJobControl::default();
    let (got, want) = match asked {
        Asked::Comps { records, ids } => (
            told(live::comps(input, *records, *ids, job)),
            told(over(input, |r| oracle::comps(r, *records, *ids, &other))),
        ),
        Asked::Variations { ink, offered } => (
            told(live::variations(input, *ink, offered)),
            told(over(input, |r| oracle::variations(r, *ink, offered))),
        ),
        Asked::Paths {
            layers,
            sample_bytes,
        } => (
            told(live::paths(input, *layers, *sample_bytes)),
            told(over(input, |r| oracle::paths(r, *layers, *sample_bytes))),
        ),
        Asked::Warps {
            sample_bytes,
            cap,
            fallbacks,
        } => (
            told(live::warps(input, *sample_bytes, *cap, fallbacks)),
            told(over(input, |r| {
                oracle::warps(r, *sample_bytes, *cap, fallbacks)
            })),
        ),
    };
    (got.0, want.0, [got.1, want.1])
}

#[derive(Default)]
struct Heard(BTreeMap<String, usize>);

impl Heard {
    fn both(&mut self, bytes: &[u8], asked: &Asked) -> bool {
        let (got, want, _) = read(Input::Bytes(bytes), asked, &DrJobControl::default());
        assert_eq!(got, want, "{asked:?} {}", bytes.escape_ascii());
        let why = got.as_ref().err().map_or("read", String::as_str);
        let why = match why.find("payload: ").or(why.find("json: ")) {
            Some(at) => &why[..at],
            None => why,
        };
        *self.0.entry(why.to_string()).or_default() += 1;
        got.is_ok()
    }
    fn each(&self, sentences: &[&str], least: usize) {
        for why in sentences {
            let heard = self.0.get(*why).copied().unwrap_or(0);
            assert!(heard >= least, "{why}: {heard} of {:#?}", self.0);
        }
    }
}

/// A table of each kind in turn, with bytes after it that its reader leaves.
fn table(random: &mut Random, which: usize) -> (Table, Asked) {
    let wide = any(random, &[1, 2]);
    let (mut table, asked) = match which % 4 {
        0 => {
            let (records, ids) = (1 + random.below(5), !one_in(random, 3));
            (comps(random, records, ids), Asked::Comps { records, ids })
        }
        1 => {
            let (entries, ink) = (1 + random.below(3), one_in(random, 2));
            let (table, offered) = variations(random, entries, ink);
            (table, Asked::Variations { ink, offered })
        }
        2 => {
            let (masks, sample_bytes) = (random.below(4), wide as usize);
            let layers = masks + random.below(2);
            (
                paths(random, masks, sample_bytes),
                Asked::Paths {
                    layers,
                    sample_bytes,
                },
            )
        }
        _ => {
            let entries = 1 + random.below(3);
            let (table, fallbacks) = warps(random, entries, wide);
            (
                table,
                Asked::Warps {
                    sample_bytes: wide,
                    cap: CAP,
                    fallbacks,
                },
            )
        }
    };
    table.raw(&[0xEE; 3][..random.below(4)]);
    (table, asked)
}

/// Spoils what a table is asked with: a layer that offers or shows something else, fewer of them, or another document.
fn spoil_asked(random: &mut Random, asked: &mut Asked) {
    match asked {
        Asked::Comps { records, ids } => {
            *records = random.below(4);
            *ids = one_in(random, 2);
        }
        Asked::Variations { ink, offered } => match random.below(5) {
            0 => *ink = !*ink,
            1 => drop(offered.pop()),
            _ => {
                let at = random.below(offered.len());
                if let Some((raster, tagged, mask)) = &mut offered[at] {
                    match random.below(5) {
                        0 => raster.0 += 1,
                        1 => *tagged = false,
                        2 => *mask = None,
                        3 => mask.iter_mut().for_each(|(_, at)| at.1 = 1),
                        _ => mask.iter_mut().for_each(|(size, _)| size.1 += 1),
                    }
                }
            }
        },
        Asked::Paths {
            layers,
            sample_bytes,
        } => match random.below(2) {
            0 => *layers = layers.saturating_sub(1),
            _ => *sample_bytes = 3 - *sample_bytes,
        },
        Asked::Warps { cap, fallbacks, .. } => match random.below(5) {
            0 => drop(fallbacks.pop()),
            1 => *cap = any(random, &[0, 100, 300, 700]),
            kind => {
                let at = random.below(fallbacks.len());
                if kind == 2 {
                    fallbacks[at] = None;
                } else if let Some((pixels, mask)) = &mut fallbacks[at] {
                    match random.below(7) {
                        0 => *pixels = None,
                        1 => *mask = None,
                        2 => pixels.iter_mut().for_each(|p| p.0 .0 += 1),
                        3 => pixels.iter_mut().for_each(|p| p.1 .1 += 1),
                        4 => mask.iter_mut().for_each(|m| m.0 .1 .0 += 1),
                        5 => mask.iter_mut().for_each(|m| m.1 = !m.1),
                        _ => mask.iter_mut().for_each(|m| m.2 = 255 - m.2),
                    }
                }
            }
        },
    }
}

/// Every refusal of a table but its JSON's own.
const REFUSALS: [&str; 50] = [
    "unexpected end of file",
    "unsupported native layer comp schema",
    "invalid native layer comp payload length",
    "invalid native layer comp payload encoding",
    "invalid native layer comp ",
    "native layer comps by id require a layer identity table",
    "invalid native layer comp reference",
    "invalid native generative variations table tag or schema",
    "invalid native generative variations word",
    "invalid native generative variations table: more entries than layers",
    "invalid native generative variations table: a layer is listed twice",
    "invalid native generative variations table: an entry names no generated raster",
    "invalid native generative variations table: an entry's colour model is not the document's",
    "invalid native generative variations table: generative fill native size must be 64…2048 on each side",
    "invalid native generative variations table: an entry's frame lies outside its raster",
    "invalid native generative variations table: an entry's count or selection is out of range",
    "invalid native generative variations table: a variation's size is out of range",
    "invalid native generative variations table: a variation's tag is too long",
    "invalid native generative variations table: a variation's tag is not UTF-8",
    "invalid native generative variations table: a generative variation is over 80 MiB",
    "invalid native generative variations table: a variation's PNG does not match its size",
    "invalid native path table tag or schema",
    "invalid native path table length",
    "invalid native path table ",
    "invalid native path table vector mask section",
    "invalid WARP table tag or schema",
    "invalid WARP entry count",
    "WARP indices must be unique and sorted",
    "invalid WARP target",
    "invalid WARP filter",
    "invalid WARP link flag",
    "invalid WARP outside coverage",
    "invalid WARP lattice dimensions",
    "warp displacement must be finite and within 30000 pixels",
    "warp field exceeds the non-folding contraction bound",
    "invalid warp plane presence flag",
    "warp original length overflow",
    "invalid warp original plane extent or length",
    "WARP original-plane presence contradicts target",
    "WARP layer index has no fallback",
    "WARP fallback mask properties differ",
    "WARP linked fallback mask missing",
    "WARP mask fallback missing",
    "WARP pixels require a raster fallback",
    "WARP fallback extent differs from field bounds",
    "WARP linked mask extent differs from field bounds",
    "WARP originals exceed native capacity",
    "WARP table cannot store an identity field",
    "warp destination exceeds signed coordinate bounds",
    "warp destination exceeds the native pixel limit",
];

#[test]
fn larger_tables_are_read_the_same() {
    let (mut random, mut heard) = (Random(4820), Heard::default());
    let mut whole = [0; 4];
    for round in 0..24_000 {
        let (table, asked) = table(&mut random, round);
        whole[round % 4] += usize::from(heard.both(&table.bytes, &asked));
        for _ in 0..8 {
            heard.both(&spoil(&mut random, &table), &asked);
        }
        for _ in 0..3 {
            let mut asked = asked.clone();
            spoil_asked(&mut random, &mut asked);
            heard.both(&table.bytes, &asked);
        }
    }
    edges(&mut heard);
    assert!(whole.iter().all(|&n| n > 5900), "{whole:?}");
    heard.each(&REFUSALS, 1);
}

/// What spoiling seldom meets: fields that move nothing, go too far or hold an original of a length past 64 bits, and a JSON that
/// is no UTF-8.
fn edges(heard: &mut Heard) {
    let warp = |displacements: [[f64; 2]; 4], at: i32, size: [u32; 2], length: u64| {
        let mut out = Table::default();
        out.raw(b"WARP");
        [1, 1, 0].into_iter().for_each(|v| out.u32(v));
        out.raw(&[1, 0, 0, 0]);
        out.u32(2);
        out.u32(2);
        displacements.iter().flatten().for_each(|&v| out.f64(v));
        out.raw(&[0, 1]);
        [at, 0].into_iter().for_each(|v| out.i32(v));
        size.into_iter().for_each(|v| out.u32(v));
        out.u64(length);
        out.raw(&vec![0; length.min(4_000_000) as usize]);
        out.bytes
    };
    let asked = |sample_bytes, shown| Asked::Warps {
        sample_bytes,
        cap: CAP,
        fallbacks: vec![Some((None, Some((shown, false, 0))))],
    };
    let shown = ((0, 0), (1, 1));
    heard.both(&warp([[0.0, -0.0]; 4], 0, [2, 2], 4), &asked(1, shown));
    heard.both(
        &warp([[30_000.0; 2]; 4], i32::MAX - 9, [9, 1], 9),
        &asked(1, shown),
    );
    // Every corner goes half its side out, so the plane is the widest a field may make of it.
    let (w, h) = (4_000_f64, 900_f64);
    let out = [[-w, -h], [w, -h], [-w, h], [w, h]].map(|d| d.map(|v| v * 0.125));
    heard.both(&warp(out, 0, [4_000, 900], 3_600_000), &asked(1, shown));
    let most = [u32::MAX; 2];
    for bytes in [1, 2] {
        heard.both(
            &warp([[1.0; 2]; 4], 0, most, u64::MAX),
            &asked(bytes, shown),
        );
    }
    let long = [
        [20_000.0, 9_000.0],
        [-20_000.0, 9_000.0],
        [20_000.0, -9_000.0],
        [-20_000.0, -9_000.0],
    ];
    heard.both(&warp(long, 0, [1_800, 2_000], 3_600_000), &asked(1, shown));
    wide_field(heard);
    for (table, asked) in [
        (
            &b"LCMP\x02\0\0\0\x01\0\0\0\xFF"[..],
            Asked::Comps {
                records: 1,
                ids: true,
            },
        ),
        (
            b"PATH\x01\0\0\0\x01\0\0\0\xFF",
            Asked::Paths {
                layers: 1,
                sample_bytes: 1,
            },
        ),
    ] {
        heard.both(table, &asked);
    }
}

/// A plane of one row whose field takes it past the pixel limit.
fn wide_field(heard: &mut Heard) {
    let (w, h) = (70_000_u32, 50_u32);
    let mut out = Table::default();
    out.raw(b"WARP");
    [1, 1, 0].into_iter().for_each(|v| out.u32(v));
    out.raw(&[1, 0, 0, 0]);
    out.u32(2);
    out.u32(2);
    // Sheared down along its width: each partial derivative is within the bound, and the box is tall.
    [[0.0, 0.0], [0.0, 30_000.0], [0.0, 0.0], [0.0, 30_000.0]]
        .iter()
        .flatten()
        .for_each(|&v| out.f64(v));
    out.raw(&[0, 1]);
    [0, 0].into_iter().for_each(|v| out.i32(v));
    out.u32(w);
    out.u32(h);
    out.u64(u64::from(w * h));
    out.raw(&vec![0; (w * h) as usize]);
    let fallbacks = vec![Some((None, Some((((0, 0), (1, 1)), false, 0))))];
    heard.both(
        &out.bytes,
        &Asked::Warps {
            sample_bytes: 1,
            cap: CAP,
            fallbacks,
        },
    );
}

#[test]
fn a_larger_table_cut_at_every_length_and_spoilt_at_every_byte_is_refused_the_same() {
    let (mut random, mut heard) = (Random(4821), Heard::default());
    let (mut cuts, mut spoilt) = (0, 0);
    for round in 0..600 {
        let (table, asked) = table(&mut random, round);
        for end in 0..table.bytes.len() {
            heard.both(&table.bytes[..end], &asked);
            cuts += 1;
        }
        if round < 48 {
            for at in 0..table.bytes.len() {
                for value in [0, 1, 2, 0x7F, 0xFF, table.bytes[at] ^ 0x20] {
                    let mut bytes = table.bytes.clone();
                    bytes[at] = value;
                    heard.both(&bytes, &asked);
                    spoilt += 1;
                }
            }
        }
    }
    assert!(cuts > 200_000 && spoilt > 100_000, "{cuts} {spoilt}");
}

#[test]
fn every_number_of_a_larger_table_meets_its_edges_the_same() {
    let (mut random, mut heard) = (Random(4822), Heard::default());
    for round in 0..80 {
        let (table, asked) = table(&mut random, round);
        for &(at, wide) in &table.numbers {
            let was = table.bytes[at..at + wide.min(4)].to_vec();
            let was = was.iter().rev().fold(0, |n, &b| n << 8 | u32::from(b));
            for value in NUMBERS
                .into_iter()
                .chain([was.wrapping_add(1), was.wrapping_sub(1)])
            {
                let mut bytes = table.bytes.clone();
                let value = u64::from(value).to_le_bytes();
                bytes[at..at + wide].copy_from_slice(&value[..wide]);
                heard.both(&bytes, &asked);
            }
        }
    }
}

#[test]
fn larger_tables_of_a_file_are_read_with_the_same_reads_and_limits() {
    let mut random = Random(4823);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a table");
    let path = path.to_str().unwrap();
    let mut refused = 0;
    for round in 0..4000 {
        let (table, asked) = table(&mut random, round);
        let bytes = match round % 12 {
            8.. => spoil(&mut random, &table),
            _ => table.bytes,
        };
        std::fs::write(path, &bytes).unwrap();
        let same = |input: Input<'_>| {
            let (got, want, reads) = read(input, &asked, &DrJobControl::default());
            assert_eq!(got, want, "{asked:?}");
            assert_eq!(reads[0], reads[1], "{asked:?}");
            got
        };
        let (cut, limit) = (None, u64::MAX);
        let made = same(Input::Typed { path, limit, cut });
        assert_eq!(made, same(Input::Byte { path, cut }));
        if let Ok((_, after)) = made {
            let fixed = after.held + 1024 * 1024;
            for limit in [fixed, fixed - 1, fixed - 9] {
                refused += usize::from(same(Input::Typed { path, limit, cut }).is_err());
            }
        }
    }
    assert!(refused > 3000, "{refused}");
}

/// A GVAR table whose pictures are big: the caps over one, over a layer's and over a document's, each from both sides. The pictures are
/// zeros past their heads.
#[test]
fn pictures_meet_their_caps_the_same() {
    let mut heard = Heard::default();
    let mut random = Random(4824);
    let head = &crate::drdc_inputs::png(&mut random, (1, 1), 4)[..24];
    let mib = 1 << 20;
    for (layers, lengths) in [
        (1, vec![80 * mib]),
        (1, vec![80 * mib + 1]),
        (1, vec![80 * mib, 80 * mib, 80 * mib, 16 * mib]),
        (1, vec![80 * mib, 80 * mib, 80 * mib, 16 * mib + 1]),
        (4, vec![64 * mib; 4]),
        (5, vec![64 * mib; 4]),
    ] {
        let mut out = Table::default();
        out.raw(b"GVAR");
        [1, layers].into_iter().for_each(|v| out.u32(v));
        for layer in 0..layers {
            let words = [layer, 1, 1, 0, 0, 1, 1, 0, 0, 1, 1, 64, 64];
            words.into_iter().for_each(|v| out.u32(v));
            out.raw(&[0]);
            [0, lengths.len() as u32]
                .into_iter()
                .for_each(|v| out.u32(v));
            for &length in &lengths {
                [1, 1].into_iter().for_each(|v| out.u32(v));
                out.slot(TAG.as_bytes());
                out.u32(length as u32);
                let from = out.bytes.len();
                out.bytes.resize(from + length, 0);
                out.bytes[from..from + 24].copy_from_slice(head);
            }
        }
        let offered = vec![Some(((1, 1), true, Some(((1, 1), (0, 0))))); layers as usize];
        // The pictures themselves are too long to tell, so what is heard is whether they are taken.
        let input = Input::Bytes(&out.bytes);
        let got = live::variations(input, false, &offered).0;
        let want = over(input, |r| oracle::variations(r, false, &offered)).0;
        assert!(got == want, "{layers} {lengths:?}");
        let why = got.err().unwrap_or("read".into());
        *heard.0.entry(why).or_default() += 1;
    }
    let of = "invalid native generative variations table: ";
    heard.each(&["read"], 3);
    for why in [
        "a generative variation is over 80 MiB",
        "a generative layer keeps at most 256 MiB of variations",
        "a document keeps at most 1 GiB of generative variations",
    ] {
        heard.each(&[&format!("{of}{why}")], 1);
    }
}

#[test]
fn comps_are_refused_the_same() {
    let mut heard = Heard::default();
    let entry = |more: &str| format!(r#"{{"name":"l"{more}}}"#);
    let long = |n: usize| "n".repeat(n);
    let wide = |n: usize| format!("{}{}", "\u{3000}".repeat(n / 3), long(n % 3));
    let comp = |name: &str, comment: &str, captures: bool, entries: &str| {
        format!(
            r#"{{"name":"{name}","comment":"{comment}","captures":{{"visibility":{captures},"position":false,"appearance":false}},"entries":[{entries}]}}"#
        )
    };
    let plain = |name: &str| comp(name, "", true, "");
    let named = |n: usize| {
        (0..n)
            .map(|i| plain(&format!("c{i}")))
            .collect::<Vec<_>>()
            .join(",")
    };
    let two = |a: &str, b: &str| comp("c", "", true, &format!("{},{}", entry(a), entry(b)));
    let of = |more: &str| comp("c", "", true, &entry(more));
    let lists = [
        String::new(),
        named(64),
        named(65),
        plain(""),
        plain(" \\t\u{2003}\u{85}"),
        plain("\u{180E}"),
        plain("\u{FEFF}"),
        plain(&long(128)),
        plain(&long(129)),
        plain(&wide(129)),
        plain(&format!("{}x", wide(126))),
        comp("c", &long(1024), true, ""),
        comp("c", &long(1025), true, ""),
        comp("c", "", false, ""),
        format!("{},{}", plain("a"), plain("a")),
        format!("{},{},{}", plain("a"), plain("ab"), plain("b")),
        format!("{},{}", plain("ab"), plain("a")),
        of(r#","id":5"#),
        of(r#","layer":1"#),
        of(r#","layer":2"#),
        of(r#","layer":null"#),
        of(r#","id":0"#),
        of(r#","id":0,"layer":0"#),
        two(r#","id":5"#, r#","id":5"#),
        two(r#","id":0"#, r#","id":0"#),
        two(r#","layer":1"#, r#","layer":1"#),
        two(r#","layer":1"#, r#","layer":0"#),
        two(r#","id":18446744073709551615"#, r#","id":1"#),
        of(r#","opacity":0.5"#),
        of(r#","blend":1"#),
        of(r#","style":"{}""#),
        of(r#","opacity":0.5,"style":"{}""#),
        of(r#","opacity":0.5,"blend":4294967295,"style":"x""#),
        of(r#","opacity":1e39,"blend":1"#),
        of(r#","opacity":-1e39,"blend":1,"style":"""#),
        of(r#","opacity":3.5e38,"blend":1"#),
        comp("c", "", true, &format!(r#"{{"name":"{}"}}"#, long(65_536))),
        comp("c", "", true, &format!(r#"{{"name":"{}"}}"#, long(65_537))),
    ];
    for schema in [1, 2, 3] {
        for inner in [1, 2] {
            for list in &lists {
                let json = format!(r#"{{"schema":{inner},"comps":[{list}]}}"#);
                let mut out = Table::default();
                out.raw(b"LCMP");
                out.u32(schema);
                out.slot(json.as_bytes());
                for ids in [false, true] {
                    heard.both(&out.bytes, &Asked::Comps { records: 2, ids });
                }
            }
        }
    }
    // The payload at its cap and past it, which the file holds.
    for over in [0, 1] {
        let mut json = format!(r#"{{"schema":1,"comps":[{}]}}"#, plain("c"));
        json.push_str(&" ".repeat((8 << 20) + over - json.len()));
        let mut out = Table::default();
        out.raw(b"LCMP");
        out.u32(1);
        out.slot(json.as_bytes());
        heard.both(
            &out.bytes,
            &Asked::Comps {
                records: 2,
                ids: false,
            },
        );
    }
    // A JSON number past f32 is refused before its opacity is asked for, so no file reaches that sentence.
    heard.each(
        &[
            "read",
            "unsupported native layer comp schema",
            "native layer comps by id require a layer identity table",
            "invalid native layer comp count",
            "invalid native layer comp name or comment",
            "duplicate native layer comp name",
            "invalid native layer comp capture set",
            "invalid native layer comp reference",
            "invalid native layer comp entry name",
            "invalid native layer comp appearance",
            "invalid native layer comp payload length",
        ],
        1,
    );
}

#[test]
fn comps_stop_at_the_same_checkpoints() {
    let mut random = Random(4825);
    let mut stopped = 0;
    for _ in 0..40 {
        let table = comps(&mut random, 3, true);
        let input = Input::Bytes(&table.bytes);
        let whole = DrJobControl::default();
        let _ = over(input, |r| oracle::comps(r, 3, true, &whole));
        for at in 1..=whole.checkpoints() + 1 {
            let (got, seen) = controlled(at, |job| live::comps(input, 3, true, job).0);
            let run = |job: &DrJobControl| over(input, |r| oracle::comps(r, 3, true, job)).0;
            let (want, due) = controlled(at, run);
            assert_eq!(got, want);
            assert_eq!(seen.checkpoints(), due.checkpoints());
            stopped += usize::from(got == Err("operation cancelled".into()));
        }
    }
    assert!(stopped > 80, "{stopped}");
}

// ------------------------------------------------------ a warp, a mask, a stack --

fn rect(random: &mut Random) -> live::Rect {
    let place = |r: &mut Random| {
        let far = r.next() as i32;
        any(r, &[0, -7, 4000, i32::MIN, i32::MAX, far])
    };
    let side = |r: &mut Random| {
        let far = r.next() as u32;
        any(r, &[0, 1, 2, 3, 40, 640, 9_999, 30_000, u32::MAX, far])
    };
    (place(random), place(random), side(random), side(random))
}

fn warp(random: &mut Random) -> WarpField {
    let side = |r: &mut Random| any(r, &[2, 2, 3, 3, 4, 7, 16, 1, 17, 0]);
    let (columns, rows) = (side(random), side(random));
    let scale = any(random, &[0.0, 0.01, 1.0, 9.0, 400.0, 29_000.0]);
    let all = [scale * f64::from(random.unit()), -scale];
    let wild = one_in(random, 12);
    let most = any(random, &[0.0, 0.1, 1.0]);
    let count = (columns * rows) as usize + usize::from(one_in(random, 40));
    let edges = [
        f64::NAN,
        f64::INFINITY,
        30_000.0,
        30_000.000_000_01,
        -30_000.0,
        -0.0,
        5e-324,
    ];
    let displacements = (0..count)
        .map(|_| {
            [0, 1].map(|i| match (wild, random.below(9)) {
                (true, 0) => edges[random.below(7)],
                _ => all[i] + most * scale * (f64::from(random.unit()) - 0.5),
            })
        })
        .collect();
    WarpField {
        columns,
        rows,
        displacements: Arc::new(displacements),
        filter: WarpFilter::Bilinear,
    }
}

#[test]
fn a_warp_is_checked_and_bounded_the_same() {
    let mut random = Random(4826);
    let mut heard: BTreeMap<String, usize> = BTreeMap::new();
    for _ in 0..200_000 {
        let (held, rect) = (warp(&mut random), rect(&mut random));
        let got = live::warped(&held, rect);
        assert_eq!(got, field::warped(&held, rect), "{held:?} {rect:?}");
        let why = got.bounds.err().unwrap_or("bounded".into());
        *heard.entry(why).or_default() += 1;
    }
    assert!(
        heard.len() == 7 && heard.values().all(|&n| n > 500),
        "{heard:#?}"
    );
}

#[test]
fn a_node_has_the_same_range() {
    let mut random = Random(4827);
    let mut found = 0;
    for _ in 0..6000 {
        let held = warp(&mut random);
        let size = |r: &mut Random| 1 + r.below(900) as u32;
        let rects: Vec<_> = (0..1 + random.below(2))
            .map(|_| (0, 0, size(&mut random), size(&mut random)))
            .collect();
        if field::validate(&held).is_err() {
            continue;
        }
        let (node, component) = (random.below(held.displacements.len()), random.below(2));
        let bits = |range: Option<[f64; 2]>| range.map(|r| r.map(f64::to_bits));
        let got = live::node_range(&held, &rects, node, component);
        let want = field::node_range(&held, &rects, node, component);
        assert_eq!(
            bits(got),
            bits(want),
            "{held:?} {rects:?} {node} {component}"
        );
        found += usize::from(got.is_some());
    }
    assert!((1000..5500).contains(&found), "{found}");
}

#[test]
fn a_masks_numbers_are_the_same() {
    let mut random = Random(4828);
    let mut valid = 0;
    for _ in 0..1_000_000 {
        let number = |r: &mut Random| match r.below(5) {
            4 => any(r, &[1000.0, 1000.0_f32.next_up(), 999.5]),
            0 => any(r, &EDGES),
            1 => f32::from_bits(r.next() as u32),
            2 => r.unit(),
            _ => r.unit() * 1000.5,
        };
        let (density, feather) = (number(&mut random), number(&mut random));
        let outside = any(&mut random, &[0, 255, 0, 255, 1, 254]);
        let side = |r: &mut Random| {
            let far = r.next() as u32;
            any(r, &[0, 1, 40, 9_000, 10_000, 100_000_000, u32::MAX, far])
        };
        let size = (side(&mut random), side(&mut random));
        let (sigma, padded, fits) = live::mask(density, feather, outside, size);
        let case = (density, feather, outside, size);
        let want = field::sigma(feather);
        assert!(
            sigma.to_bits() == want.to_bits() || sigma.is_nan() && want.is_nan(),
            "{case:?}"
        );
        assert_eq!(padded, field::padded_dimensions(feather, size), "{case:?}");
        assert_eq!(
            fits,
            field::valid_mask(density, feather, outside, size),
            "{case:?}"
        );
        valid += usize::from(fits);
    }
    assert!(valid > 30_000, "{valid}");
}

#[test]
fn a_stack_is_one_the_same() {
    // Every stack of up to five entries at depths 0 to 3.
    let mut made = 0;
    for count in 0..=5_u32 {
        for code in 0..8_u32.pow(count) {
            let entries: Vec<_> = (0..count)
                .map(|i| code >> (3 * i) & 7)
                .map(|e| ((e & 3) as u16, e & 4 != 0))
                .collect();
            let got = live::structure(&entries);
            assert_eq!(got, field::validate_structure(&entries), "{entries:?}");
            made += usize::from(got);
        }
    }
    assert!(made == 513, "{made}");
    let mut random = Random(4829);
    for _ in 0..200_000 {
        // A chain down to some depth and back, each step one or seldom two.
        let deepest = random.below(13) as u16;
        let mut entries: Vec<_> = (0..=deepest).rev().map(|d| (d, true)).collect();
        entries.insert(0, (deepest, false));
        if one_in(&mut random, 2) {
            let at = random.below(entries.len());
            entries[at] = (
                any(&mut random, &[0, 1, 9, 10, 11, u16::MAX]),
                one_in(&mut random, 2),
            );
        }
        assert_eq!(
            live::structure(&entries),
            field::validate_structure(&entries),
            "{entries:?}"
        );
    }
}
