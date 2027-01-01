//! A PSD's paths and vector masks in `blood/` against the Rust they replaced (`common/psd_paths_oracle.rs`,
//! `psd_vector_mask_bake_oracle.rs`): every path kept and every sentence in its order, over resource runs of every id, name, operation and
//! number, cut at every length and spoilt; each of the document's caps from both sides; every shape's sentences and resources on the way
//! out; and every vector mask, carried, written or drawn.

use doctored_core::blood::probe_psd_records as live;
use doctored_core::doc_path::{ClippingPath, PathEntry, PathKind, WORK_PATH_NAME};
use doctored_core::path_geometry::{Anchor, FillRule, PathShape, Subpath, SubpathOp};
use doctored_core::psd_vector_mask_bake::{vmsk_bake, vmsk_bakes};

use crate::psd_path_records_oracle::{encode, encode_clipping, encode_vmsk};
use crate::psd_paths_oracle as paths;
use crate::psd_record_inputs::{self as inputs, resource, OPS};
use crate::psd_vector_mask_bake_oracle as bakes;
use crate::random_bits::Random;
use crate::tiff_inputs::spoil;

// ------------------------------------------------------------- what is read --

/// A path without its id, its numbers as their bits.
type Plain = (String, bool, String, Option<Vec<u8>>);

fn shown(shape: &PathShape) -> String {
    let bits = |p: [f64; 2]| p.map(f64::to_bits);
    let anchor = |a: &Anchor| {
        (
            bits(a.point),
            bits(a.handle_in),
            bits(a.handle_out),
            a.smooth,
        )
    };
    let subpath = |s: &Subpath| (s.closed, s.anchors.iter().map(anchor).collect::<Vec<_>>());
    let subpaths: Vec<_> = shape.subpaths.iter().map(subpath).collect();
    format!("{:?} {:?} {subpaths:?}", shape.fill_rule, shape.ops)
}

fn plain(entry: &PathEntry) -> Plain {
    (
        entry.name.clone(),
        entry.kind == PathKind::Work,
        shown(&entry.shape),
        entry.clipping.as_ref().map(|c| c.tail.clone()),
    )
}

/// Holds a run's paths and sentences to the oracle's; answers how many of each.
fn same(run: &[u8], canvas: (u32, u32), what: impl FnOnce() -> String) -> (usize, Vec<String>) {
    let (got, said) = live::run_paths(run, canvas);
    let (want, wanted) = paths::run_paths(run, canvas);
    let note = what();
    assert_eq!(said, wanted, "{note}");
    // A document keeps a flat TIFF's and counts their room.
    let room = |said: &[String]| said.iter().map(String::capacity).collect::<Vec<_>>();
    assert_eq!(room(&said), room(&wanted), "{note}: {said:?}");
    let (got, want): (Vec<Plain>, Vec<Plain>) = (
        got.iter().map(plain).collect(),
        want.iter().map(plain).collect(),
    );
    assert_eq!(got, want, "{note}");
    (got.len(), said)
}

const CANVASES: [(u32, u32); 4] = [(64, 48), (1, 1), (300_000, 300), (4093, 2731)];

/// A name as a resource may hold it, from none to its 255 bytes, UTF-8 or not.
fn name(random: &mut Random) -> Vec<u8> {
    match random.below(12) {
        0 => Vec::new(),
        1 => b" \t\xE2\x80\x83".to_vec(),
        2 => WORK_PATH_NAME.as_bytes().to_vec(),
        3 => vec![b'n'; [254, 255][random.below(2)]],
        // Each byte a U+FFFD: three times as long once it is text.
        4 => vec![0xFF; [84, 85, 86, 255][random.below(4)]],
        5 => inputs::some_bytes(random, 9),
        6 => "\u{85} Pfad \u{3000}".as_bytes().to_vec(),
        7 => "é漢🎨".as_bytes()[..random.below(10)].to_vec(),
        n => format!("Path {}", n % 3).into_bytes(),
    }
}

/// A path's records, some of them off.
fn records(random: &mut Random, canvas: (u32, u32)) -> Vec<u8> {
    let shape = inputs::shape(random, canvas);
    let inverted = random.below(9) == 0;
    let mut body = encode(&shape, canvas, inverted).unwrap_or_default();
    let count = body.len() / 26;
    if count > 2 && random.below(4) == 0 {
        let at = 26 * random.below(count);
        match random.below(7) {
            0 => body[at + 1] = random.below(10) as u8,
            1 => body[at + 3] = random.below(5) as u8,
            2 => body[at + 5] = random.below(6) as u8,
            3 => body[at + 2 + random.below(24)] = random.next() as u8,
            4 => drop(body.drain(at..at + 26)),
            // The furthest a fixed-point number reaches, either way.
            5 => body[at + 2..at + 6].copy_from_slice(&[0x7F, 0xFF, 0xFF, 0xFF]),
            _ => body[at + 2..at + 6].copy_from_slice(&[0x80, 0, 0, 0]),
        }
    }
    body.resize(body.len() + [0, 0, 1, 2, 25][random.below(5)], 0);
    body
}

const IDS: [u16; 12] = [
    1025, 1999, 2000, 2001, 2002, 2500, 2996, 2997, 2998, 2999, 3000, 1006,
];

/// A run of resources, most of them paths, the clipping path's among them one time in two.
fn run(random: &mut Random, canvas: (u32, u32)) -> Vec<u8> {
    let (mut out, mut names) = (Vec::new(), vec![b"Path 1".to_vec()]);
    for _ in 0..random.below(7) {
        let id = match random.below(3) {
            0 => IDS[random.below(12)],
            _ => 2000 + random.below(998) as u16,
        };
        let name = name(random);
        out.extend(resource(id, &name, &records(random, canvas)));
        names.push(name);
    }
    if random.below(2) == 0 {
        let name = &names[random.below(names.len())];
        let tail = match random.below(6) {
            0 => Vec::new(),
            1 => vec![0, 0, 0, 0, 0, 1],
            2 => vec![7; [63, 64, 65, 66][random.below(4)]],
            _ => inputs::some_bytes(random, 9),
        };
        let mut body = encode_clipping(name, &tail).unwrap();
        match random.below(9) {
            0 => body[0] = body[0].saturating_add(200),
            1 => body.clear(),
            2 => body.truncate(1 + name.len()),
            _ => {}
        }
        let clipping = resource(2999, b"", &body);
        if random.below(2) == 0 {
            out.extend(clipping);
        } else {
            out.splice(0..0, clipping);
        }
    }
    out
}

#[test]
fn a_files_paths_are_kept_and_reported_the_same() {
    let mut random = Random(41311);
    let (mut kept, mut met) = (0, std::collections::BTreeMap::<String, usize>::new());
    for round in 0..60_000 {
        let canvas = CANVASES[round % 4];
        let run = run(&mut random, canvas);
        let (paths, said) = same(&run, canvas, || format!("round {round}"));
        kept += paths;
        for text in said {
            // A sentence by its last words, after the names and numbers in it.
            let words: String = text.chars().filter(|c| !c.is_ascii_digit()).collect();
            let from = words.rfind(['”', '(']).unwrap_or(0);
            *met.entry(words[from..].to_string()).or_default() += 1;
        }
    }
    assert!(kept > 50_000, "{kept}");
    for words in [
        "fewer knots",
        "no subpath length record",
        "subpath's kind",
        "unknown selector",
        "starts from all pixels",
        "(nonzero).",
        "at least one anchor",
        "it has no name",
        "the work path's.",
        "longer than",
        "another path has its name",
        "could not be read; no clipping",
        "bytes after its name",
        "not one of the file's imported paths",
    ] {
        let count: usize = met
            .iter()
            .filter(|(k, _)| k.contains(words))
            .map(|(_, n)| n)
            .sum();
        assert!(count > 20, "{words}: {met:#?}");
    }
}

#[test]
fn a_run_cut_anywhere_or_spoilt_gives_the_same_paths() {
    let mut random = Random(41312);
    let (mut cuts, mut kept) = (0, 0);
    for round in 0..120 {
        let canvas = CANVASES[round % 4];
        let bytes = run(&mut random, canvas);
        for end in 0..bytes.len() {
            kept += same(&bytes[..end], canvas, || {
                format!("round {round} cut at {end}")
            })
            .0;
        }
        cuts += bytes.len();
        for at in 0..bytes.len().min(900) {
            for value in [0, 255, bytes[at] ^ 1, random.next() as u8] {
                let mut spoilt = bytes.clone();
                spoilt[at] = value;
                same(&spoilt, canvas, || {
                    format!("round {round}: {value} at {at}")
                });
            }
        }
    }
    for round in 0..4_000 {
        let canvas = CANVASES[round % 4];
        let bytes = run(&mut random, canvas);
        for k in 0..30 {
            let mut spoilt = bytes.clone();
            spoil(&mut random, &mut spoilt);
            kept += same(&spoilt, canvas, || format!("round {round}, spoilt {k}")).0;
        }
    }
    assert!(cuts > 60_000 && kept > 50_000, "{cuts} {kept}");
}

/// A closed subpath of `count` anchors in the canvas.
fn ring(count: usize) -> Subpath {
    let corner = |i: usize| {
        let point = [(i % 7) as f64, (i % 11) as f64];
        Anchor {
            point,
            handle_in: point,
            handle_out: point,
            smooth: false,
        }
    };
    Subpath {
        anchors: (0..count).map(corner).collect(),
        closed: true,
    }
}

fn of(subpaths: Vec<Subpath>, ops: Option<Vec<SubpathOp>>) -> PathShape {
    PathShape {
        subpaths,
        fill_rule: FillRule::NonZero,
        ops,
    }
}

#[test]
fn each_cap_of_a_documents_paths_is_met_the_same_from_both_sides() {
    let canvas = (64, 48);
    let path = |id: u16, shape: &PathShape| {
        let name = format!("P{id}");
        resource(id, name.as_bytes(), &encode(shape, canvas, false).unwrap())
    };
    let small = of(vec![ring(2)], None);
    let work = resource(1025, b"", &encode(&small, canvas, false).unwrap());
    for (count, with_work, kept, said) in [
        (256, false, 256, 0),
        (257, false, 256, 1),
        (256, true, 256, 1),
    ] {
        let mut run: Vec<u8> = (0..count).flat_map(|i| path(2000 + i, &small)).collect();
        if with_work {
            run.extend(&work);
        }
        let (paths, losses) = same(&run, canvas, || format!("{count} paths"));
        assert_eq!((paths, losses.len()), (kept, said));
    }
    // A shape's subpaths and anchors, and the document's anchors.
    for (shape, kept) in [
        (of(vec![ring(1); 4_096], None), 1),
        (of(vec![ring(1); 4_097], None), 0),
        (of(vec![ring(32_768)], None), 1),
        (of(vec![ring(32_768), ring(1)], None), 0),
    ] {
        assert_eq!(
            same(&path(2000, &shape), canvas, || "a shape's cap".into()).0,
            kept
        );
    }
    for (last, kept) in [(32_768, 2), (32_767, 3)] {
        let sizes = [32_768, last, 1];
        let of_size = |(i, &n): (usize, &usize)| path(2000 + i as u16, &of(vec![ring(n)], None));
        let run: Vec<u8> = sizes.iter().enumerate().flat_map(of_size).collect();
        assert_eq!(same(&run, canvas, || "the anchors' cap".into()).0, kept);
    }
    // Every id from 1999 to 3000, each alone.
    for id in 1999..=3000 {
        let run = path(id, &small);
        let expected = usize::from((2000..=2997).contains(&id));
        assert_eq!(same(&run, canvas, || format!("id {id}")).0, expected);
    }
    // Names of every length.
    for length in 0..=255 {
        for letter in [b'a', 0xC3] {
            let body = encode(&small, canvas, false).unwrap();
            same(
                &resource(2000, &vec![letter; length], &body),
                canvas,
                || format!("{length}"),
            );
        }
    }
}

// ---------------------------------------------------------- what is written --

fn entry(random: &mut Random, canvas: (u32, u32), k: usize) -> PathEntry {
    let mut shape = inputs::shape(random, canvas);
    if random.below(6) == 0 {
        shape.fill_rule = FillRule::EvenOdd;
    }
    if random.below(5) == 0 && !shape.subpaths.is_empty() {
        let past = [128.0, -128.0, 127.999_999_97, 1e300][random.below(4)];
        shape.subpaths[0].anchors[0].handle_out[random.below(2)] = past * f64::from(canvas.0);
    }
    if shape.ops.is_none() && shape.fill_rule == FillRule::NonZero && random.below(6) == 0 {
        shape.ops = Some(Vec::new());
        shape.subpaths.clear();
    }
    let work = k == 0 && random.below(3) == 0;
    PathEntry {
        id: 1,
        name: if work {
            WORK_PATH_NAME.into()
        } else {
            format!("Pfad é{k}")
        },
        kind: if work {
            PathKind::Work
        } else {
            PathKind::Saved
        },
        shape,
        clipping: (!work && random.below(3) == 0).then(|| ClippingPath {
            tail: inputs::some_bytes(random, 8),
        }),
    }
}

#[test]
fn a_documents_paths_are_reported_the_same_on_the_way_out_and_read_back() {
    let mut random = Random(41313);
    let (mut said, mut read) = (0, 0);
    for round in 0..20_000 {
        let canvas = CANVASES[round % 4];
        let entries: Vec<PathEntry> = (0..random.below(5))
            .map(|k| entry(&mut random, canvas, k))
            .collect();
        let losses = live::path_export_losses(&entries, canvas);
        assert_eq!(
            losses,
            paths::export_losses(&entries, canvas),
            "round {round}"
        );
        said += losses.len();
        let mut run = Vec::new();
        for (id, name, body) in live::path_resources(&entries, canvas) {
            run.extend(resource(id, name.as_bytes(), &body));
        }
        read += same(&run, canvas, || format!("round {round}, read back")).0;
    }
    assert!(said > 10_000 && read > 15_000, "{said} {read}");
}

// -------------------------------------------------------- the vector masks --

/// Holds every reading of a `vmsk` body to the oracle's; answers whether it is carried and whether it bakes.
fn same_mask(body: &[u8], canvas: (u32, u32)) -> [bool; 2] {
    let got = live::vmsk_shape(body, canvas);
    let want = paths::vmsk_shape(body, canvas)
        .map(|(shape, flags)| (shape, flags & 4 == 0, flags & 2 == 0));
    let plain = |mask: &Option<(PathShape, bool, bool)>| {
        mask.as_ref().map(|(shape, a, b)| (shown(shape), *a, *b))
    };
    assert_eq!(plain(&got), plain(&want), "{canvas:?} {body:?}");
    assert_eq!(
        vmsk_bakes(body, canvas),
        bakes::bakes(body, canvas),
        "{body:?}"
    );
    let drawn = live::bake(body, canvas);
    let wanted = bakes::Bake::read(body, canvas).map(|(b, _, _)| (b.shape, b.full, b.invert));
    assert_eq!(plain(&drawn), plain(&wanted), "{canvas:?} {body:?}");
    [got.is_some(), drawn.is_some()]
}

#[test]
fn vector_masks_are_carried_and_folded_the_same() {
    let mut random = Random(41314);
    let (mut carried, mut drawn) = ([0; 2], [0; 2]);
    for round in 0..120_000 {
        let canvas = CANVASES[round % 4];
        let mut body = inputs::vmsk(&mut random, canvas);
        if round % 3 == 0 {
            spoil(&mut random, &mut body);
        }
        let [held, bakes] = same_mask(&body, canvas);
        carried[usize::from(held)] += 1;
        drawn[usize::from(bakes)] += 1;
    }
    assert!(
        carried.iter().chain(&drawn).all(|&n| n > 15_000),
        "{carried:?} {drawn:?}"
    );
    for round in 0..60 {
        let canvas = CANVASES[round % 4];
        let body = inputs::vmsk(&mut random, canvas);
        for end in 0..body.len() {
            same_mask(&body[..end], canvas);
        }
    }
}

/// Every list of up to four operations over subpaths of one anchor or more, from either fill and with every flag.
#[test]
fn every_short_list_of_operations_folds_the_same() {
    let canvas = (16, 16);
    let mut tried = 0;
    for count in 0..=4_u32 {
        for choice in 0..8_usize.pow(count) {
            let picks: Vec<usize> = (0..count).map(|i| choice >> (3 * i) & 7).collect();
            let subpaths = picks.iter().map(|p| ring(if p & 4 != 0 { 1 } else { 3 }));
            let shape = of(
                subpaths.collect(),
                Some(picks.iter().map(|p| OPS[p & 3]).collect()),
            );
            for flags in [0, 1, 2, 4] {
                let mut body = encode_vmsk(&shape, canvas, flags & 6).unwrap();
                body[7] = flags as u8;
                for full in [0, 1] {
                    body[8 + 26 + 3] = full;
                    same_mask(&body, canvas);
                    tried += 1;
                }
            }
        }
    }
    assert!(tried > 35_000, "{tried}");
}

#[test]
fn a_baked_mask_draws_the_same_coverage() {
    let mut random = Random(41315);
    let (mut drawn, mut refused) = (0, 0);
    for round in 0..3_000 {
        let canvas = [(64, 48), (17, 9), (1, 1)][round % 3];
        let body = inputs::vmsk(&mut random, canvas);
        let got = vmsk_bake(&body, canvas);
        assert_eq!(got, bakes::vmsk_coverage(&body, canvas), "round {round}");
        match got {
            Some(Ok(coverage)) => {
                drawn += 1;
                let bytes: Vec<u8> = coverage
                    .iter()
                    .map(|&c| ((u32::from(c) * 255 + 32767) / 65535) as u8)
                    .collect();
                assert_eq!(live::coverage_bytes(&coverage), bytes);
            }
            _ => refused += 1,
        }
    }
    assert!(drawn > 1_000 && refused > 200, "{drawn} {refused}");
    let every: Vec<u16> = (0..=u16::MAX).collect();
    let bytes: Vec<u8> = every
        .iter()
        .map(|&c| ((u32::from(c) * 255 + 32767) / 65535) as u8)
        .collect();
    assert_eq!(live::coverage_bytes(&every), bytes);
    // A shape's caps, from both sides.
    for (subpaths, anchors, bakes) in [
        (4_096, 1, true),
        (4_097, 1, false),
        (1, 32_768, true),
        (1, 32_769, false),
    ] {
        let shape = of(vec![ring(anchors); subpaths], None);
        let mut body = encode_vmsk(&shape, (64, 48), 0).unwrap();
        body[8 + 26 + 3] = 1;
        assert_eq!(vmsk_bakes(&body, (64, 48)), bakes);
        same_mask(&body, (64, 48));
    }
}

#[test]
fn a_vector_mask_is_written_the_same_or_not_at_all() {
    let mut random = Random(41316);
    let mut written = [0; 2];
    for round in 0..40_000 {
        let canvas = CANVASES[round % 4];
        let shape = entry(&mut random, canvas, 1).shape;
        let flags = [random.below(2) == 0, random.below(2) == 0];
        let got = live::vmsk_body(&shape, flags, canvas);
        let want = paths::vmsk_body(&shape, flags[0], flags[1], canvas);
        assert_eq!(got, want, "round {round}: {shape:?}");
        written[usize::from(got.is_some())] += 1;
        if let Some(body) = got {
            same_mask(&body, canvas);
        }
    }
    assert!(written.iter().all(|&n| n > 5_000), "{written:?}");
}
