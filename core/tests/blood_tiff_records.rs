//! What a flat TIFF's 8BIM run and extra samples say of its spot channels and its paths, in `blood/` against the Rust it replaced
//! (`common/tiff_spot_oracle.rs`, `common/tiff_paths_oracle.rs`): the channels kept, every loss line in its order and with its room, the
//! figures a save and an open are charged, and the runs that lose or gain path resources.

use std::collections::BTreeSet;
use std::sync::Arc;

use doctored_core::blood::probe_tiff::{self as live, ResourceBlock};

use crate::psd_container_oracle::resource_in;
use crate::psd_record_inputs::{resource, vmsk};
use crate::psd_spot_records_oracle::{encode_resources, DISPLAY_INFO};
use crate::random_bits::Random;
use crate::tiff_inputs::{spoil, Field, Form};
use crate::tiff_paths_oracle as old_paths;
use crate::tiff_spot_oracle as old_spots;
use crate::tiff_spot_samples_oracle::TiffSpotLayout;

fn pick<T: Copy>(r: &mut Random, from: &[T]) -> T {
    from[r.below(from.len())]
}

fn bytes(r: &mut Random, n: usize) -> Vec<u8> {
    (0..n).map(|_| r.next() as u8).collect()
}

fn name(r: &mut Random) -> String {
    match r.below(8) {
        0 => String::new(),
        1 => "é日本😀".repeat(1 + r.below(60)),
        2 => "x".repeat(pick(r, &[254, 255, 256, 300, 5000])),
        3 => " padded \u{a0}".into(),
        _ => format!("Spot “{}”", r.below(20)),
    }
}

// --------------------------------------------------------- the spot channels --

/// A run that describes `count` channels, or nearly.
fn described(r: &mut Random, count: usize, led: bool) -> Vec<u8> {
    let count = match r.below(12) {
        0 => count + 1,
        1 => count.saturating_sub(1),
        _ => count,
    };
    let inks: Vec<(String, [f64; 3], u8)> = (0..count)
        .map(|_| {
            let lab = [
                r.below(101) as f64,
                r.below(256) as f64 - 128.0,
                r.below(256) as f64 - 128.0,
            ];
            (name(r), lab, r.below(101) as u8)
        })
        .collect();
    let inks: Vec<(&str, [f64; 3], u8)> = inks
        .iter()
        .map(|(n, lab, s)| (n.as_str(), *lab, *s))
        .collect();
    let mut run = encode_resources(&inks, led != (r.below(12) == 0));
    // A record that is another kind, another space or past the ink's range.
    if r.below(3) == 0 {
        let at = resource_in(&run, DISPLAY_INFO).unwrap().map(|body| {
            let at = body.as_ptr() as usize - run.as_ptr() as usize;
            (at + 4, (body.len() - 4) / 13)
        });
        if let Some((at, records)) = at.filter(|(_, records)| *records > 0) {
            let record = at + 13 * r.below(records);
            match r.below(4) {
                0 => run[record + 12] = r.below(4) as u8,
                1 => run[record + 1] = r.below(9) as u8,
                2 => run[record + 2] = 0xFF,
                _ => {
                    let at = record + 2 + r.below(10);
                    run[at] = r.next() as u8;
                }
            }
        }
    }
    let other = [
        resource(1005, b"", &bytes(r, 4)),
        resource(1028, b"n", &bytes(r, 3)),
    ]
    .concat();
    match r.below(10) {
        0 => [other.clone(), run].concat(),
        1 => [run, other].concat(),
        // A resource twice.
        2 => [run.clone(), run].concat(),
        3 => other,
        4 => {
            run.truncate(run.len().saturating_sub(1 + r.below(9)));
            run
        }
        _ => run,
    }
}

/// A flat TIFF with extra samples, most of them what the reader takes, and its run.
fn flat(r: &mut Random) -> (Vec<u8>, Vec<u8>) {
    let form = Form {
        little: r.below(2) == 0,
        big: r.below(40) == 0,
    };
    let odd = r.below(3) == 0;
    let (photometric, colours) = match (odd, r.below(6)) {
        (true, 0) => (pick(r, &[0, 1, 3, 8]), 3),
        (_, 1..=3) => (5, 4),
        _ => (2, 3),
    };
    let extra = pick(r, &[0, 1, 1, 2, 2, 3, 5, 51]) as u16;
    let samples = colours + extra;
    let depth = if odd {
        pick(r, &[8, 16, 1, 32])
    } else {
        pick(r, &[8, 16])
    };
    // A canvas past the channel caps is only said.
    let (w, h) = if r.below(12) == 0 {
        pick(
            r,
            &[(10_000, 10_000), (20_000, 30_000), (65_536, 65_537), (0, 4)],
        )
    } else {
        (1 + r.below(6) as u32, 1 + r.below(6) as u32)
    };
    let compression = if odd {
        pick(r, &[1, 5, 8, 32773, 7, 34712])
    } else {
        1
    };
    let length =
        (u64::from(w) * u64::from(h) * u64::from(samples) * u64::from(depth) / 8).min(4000);
    let data = bytes(r, length as usize);
    let held = r.below(8) > 0;
    let at = if held {
        16
    } else {
        pick(r, &[9_000_000, 100_000])
    };
    let mut fields: Vec<Field> = vec![
        form.longs(256, &[w]),
        form.longs(257, &[h]),
        form.shorts(258, &vec![depth; samples.into()]),
        form.shorts(259, &[compression]),
        form.shorts(262, &[photometric]),
        form.longs(273, &[at]),
        form.shorts(277, &[samples]),
        form.longs(278, &[h]),
        form.longs(279, &[length as u32]),
    ];
    let first = pick(r, &[0u16, 0, 1, 2, 2, 3]);
    if extra > 0 && r.below(6) > 0 {
        let mut values = vec![0; extra.into()];
        values[0] = first;
        if odd && r.below(3) == 0 {
            values = (0..extra).map(|_| r.below(4) as u16).collect();
        }
        fields.push(form.shorts(338, &values));
    }
    if r.below(4) == 0 {
        fields.push(form.shorts(274, &[pick(r, &[1, 3, 6, 8, 0, 9, 300])]));
    }
    if r.below(8) == 0 {
        fields.push(form.shorts(284, &[pick(r, &[1, 2, 2, 3])]));
    }
    if r.below(8) == 0 {
        fields.push(form.shorts(332, &[pick(r, &[1, 2])]));
    }
    if r.below(8) == 0 {
        fields.push(form.shorts(339, &vec![pick(r, &[1, 3]); samples.into()]));
    }
    let transparent = extra > 0 && matches!(first, 1 | 2);
    let run = described(
        r,
        usize::from(extra) - usize::from(transparent),
        transparent,
    );
    if !run.is_empty() {
        fields.push((34377, 1, run.len() as u64, run.clone()));
    }
    fields.sort_by_key(|field| field.0);
    (form.file(&data, &[fields]), run)
}

/// Holds a file's records to the Rust's; answers how many are kept and the losses.
fn same_spots(file: &[u8], run: Option<&[u8]>, case: &str) -> Option<(usize, Vec<String>)> {
    let got = live::spot_records(file, run);
    let want = old_spots::tiff_spot_records(file, run).map(|(layout, read)| {
        let kept = read.kept.into_iter();
        let kept = kept.map(|(index, name, ink)| (index, name, ink.lab(), ink.solidity()));
        (
            (
                [layout.width, layout.height],
                [layout.colour, layout.bytes, layout.samples],
                layout.transparency,
                [layout.planar, layout.upright, layout.compression_read],
            ),
            (kept.collect(), read.alpha, read.losses),
        )
    });
    assert_eq!(got, want, "{case}");
    if let Some(run) = run {
        let described = old_spots::tiff_spot_extras_accounted(file, Some(run));
        assert_eq!(live::spots_described(file, run), described, "{case}");
    }
    let (_, (kept, _, losses)) = got?;
    // A document that keeps one of these counts its room.
    for (got, want) in losses.iter().zip(want?.1 .2) {
        if got.starts_with("Spot channels in this TIFF") {
            assert_eq!(got.capacity(), want.capacity(), "{case}: {got}");
        }
    }
    Some((kept.len(), losses))
}

#[test]
fn a_files_spot_channels_are_kept_and_reported_the_same() {
    let mut r = Random(4170);
    let (mut kept, mut none, mut said) = (0, 0, BTreeSet::new());
    for round in 0..400_000 {
        let (mut file, run) = flat(&mut r);
        let (mut run, whole) = ((r.below(50) > 0).then_some(run), round % 2 == 0);
        if !whole {
            spoil(&mut r, &mut file);
            if let Some(run) = run.as_mut().filter(|_| r.below(2) == 0) {
                spoil(&mut r, run);
            }
        }
        match same_spots(&file, run.as_deref(), &format!("round {round}")) {
            Some((n, losses)) => {
                kept += usize::from(n > 0);
                // The sentences by their shape: no name and no number.
                said.extend(losses.iter().map(|line| {
                    let line = line.split('“').next().unwrap_or_default();
                    line.replace(|c: char| c.is_ascii_digit(), "#")
                }));
            }
            None => none += 1,
        }
    }
    assert!(kept > 40_000 && none > 20_000, "{kept} {none}");
    for part in [
        "are not read: its samples are planar.",
        "are not read: it is stored rotated (Orientation #).",
        "are not read: its compression is not one Doctored reads.",
        "(the file ends inside its image data)",
        "do not match its # saved channels",
        "exceed Doctored's channel limits",
    ] {
        assert!(
            said.iter().any(|line| line.contains(part)),
            "{part}: {said:#?}"
        );
    }
}

#[test]
fn a_description_cut_at_every_length_or_spoilt_in_any_byte_keeps_the_same() {
    let mut r = Random(4171);
    let mut kept = 0;
    for round in 0..700 {
        let (file, run) = flat(&mut r);
        if run.len() > 2000 {
            continue;
        }
        for cut in 0..run.len() {
            let found = same_spots(
                &file,
                Some(&run[..cut]),
                &format!("round {round} cut {cut}"),
            );
            kept += found.map_or(0, |found| found.0);
        }
        for cut in 0..file.len() {
            same_spots(
                &file[..cut],
                Some(&run),
                &format!("round {round} file cut {cut}"),
            );
        }
        for at in 0..run.len() {
            for v in [0, 1, 0xFF, run[at] ^ 0x80, run[at].wrapping_add(1)] {
                let mut spoilt = run.clone();
                spoilt[at] = v;
                let found = same_spots(
                    &file,
                    Some(&spoilt),
                    &format!("round {round} byte {at} as {v}"),
                );
                kept += found.map_or(0, |found| found.0);
            }
        }
    }
    assert!(kept > 150_000, "{kept}");
}

#[test]
fn spot_figures_and_samples_are_the_same() {
    for count in [0, 1, 2, 51, 52, 56] {
        for transparency in [false, true] {
            assert_eq!(
                live::spot_extras(count, transparency),
                old_spots::extra_samples(count, transparency)
            );
        }
    }
    let mut r = Random(4172);
    for _ in 0..200_000 {
        let side = |r: &mut Random| pick(r, &[0, 1, 300, 10_000, 65_535, u32::MAX, r.0 as u32]);
        let size = (side(&mut r), side(&mut r));
        let few = |r: &mut Random| r.below(60) as u64;
        let large = |r: &mut Random| {
            let few = few(r);
            pick(r, &[few, r.0 >> 20, r.0 >> 1, u64::MAX / 3])
        };
        let (count, units) = (few(&mut r), large(&mut r));
        let (sample, colour) = (1 + r.below(4) as u64, 3 + r.below(2) as u64);
        let got = live::spot_scratch((count, units), size, sample, colour);
        assert_eq!(
            got,
            old_spots::scratch_bytes((count, units), size, sample, colour)
        );
    }
    for _ in 0..30_000 {
        let (file, _) = flat(&mut r);
        let (n, size) = (r.below(60), (r.next() as u32, r.below(70_000) as u32));
        let want = TiffSpotLayout::of(&file).map(|layout| old_spots::read_bytes(&layout, n, size));
        assert_eq!(live::spot_read_bytes(&file, n as u64, size), want);
    }
    let codes: Vec<u16> = (0..=255).collect();
    let (wide, narrow) = live::spot_samples(&codes);
    assert_eq!(wide, codes.iter().map(|v| v * 257).collect::<Vec<_>>());
    assert_eq!(narrow, codes.iter().map(|&v| v as u8).collect::<Vec<_>>());
    for length in 0..70 {
        for clear in 0..=length {
            let eight: Vec<[u8; 4]> = (0..length)
                .map(|i| [0, 0, 0, if i == clear { 254 } else { 255 }])
                .collect();
            let deep: Vec<[u16; 4]> = (0..length)
                .map(|i| [0, 0, 0, if i == clear { 65534 } else { 65535 }])
                .collect();
            assert_eq!(live::transparent8(&eight), eight.iter().any(|p| p[3] < 255));
            assert_eq!(
                live::transparent16(&deep),
                deep.iter().any(|p| p[3] < u16::MAX)
            );
        }
    }
}

// ------------------------------------------------------------------ the paths --

const IDS: [u16; 14] = [
    1025, 2000, 2001, 2002, 2500, 2997, 2999, 1024, 1026, 1999, 2998, 3000, 1036, 1077,
];

/// A run of any resources, path resources among them.
fn run(r: &mut Random) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..r.below(7) {
        let id = if r.below(20) == 0 {
            r.next() as u16
        } else {
            pick(r, &IDS)
        };
        let body = match id {
            2999 => {
                let name = pick(r, &["Path 1", "é", "none"]);
                [&[name.len() as u8], name.as_bytes(), &[0, 0, 1, 0, 0]].concat()
            }
            1025 | 2000..=2997 if r.below(5) > 0 => {
                vmsk(r, (40, 30)).get(8..).unwrap_or(&[]).to_vec()
            }
            _ => {
                let length = r.below(30);
                bytes(r, length)
            }
        };
        let name = pick(r, &["", "Path 1", "é", "a longer name"]);
        out.extend(resource(id, name.as_bytes(), &body));
    }
    out
}

fn blocks(r: &mut Random) -> Vec<ResourceBlock> {
    (0..r.below(5))
        .map(|i| {
            let length = r.below(9);
            ResourceBlock {
                id: 2000 + i as u16,
                name: name(r),
                body: bytes(r, length),
            }
        })
        .collect()
}

/// A TIFF that is only a canvas and an orientation.
fn canvas(r: &mut Random) -> Vec<u8> {
    let form = Form {
        little: r.below(2) == 0,
        big: r.below(9) == 0,
    };
    let mut fields = Vec::new();
    for tag in [256, 257] {
        if r.below(12) > 0 {
            fields.push(form.longs(tag, &[pick(r, &[40, 30, 1, 0, 65_536])]));
        }
    }
    if r.below(3) == 0 {
        fields.push(form.shorts(274, &[pick(r, &[1, 2, 6, 8, 0, 9])]));
    }
    form.file(&[], &[fields])
}

/// Holds everything asked of a run to the Rust's; answers whether it held paths.
fn same_paths(r: &mut Random, run: Option<&[u8]>, case: &str) -> bool {
    let shared = run.map(Arc::<[u8]>::from);
    let left = old_paths::without_paths(shared).map(|run| run.to_vec());
    assert_eq!(live::canvas_moved(run), left, "{case}");
    for orientation in [1, 2, 6, 8] {
        let line = old_paths::jpeg_report_line(run, orientation);
        let (got, said) = live::jpeg_opened(run, orientation);
        assert_eq!(said, line, "{case}");
        // A typed open keeps it, and its document counts its room.
        assert_eq!(
            said.map(|s| s.capacity()),
            line.as_ref().map(String::capacity)
        );
        let want = if line.is_some() {
            left.clone()
        } else {
            run.map(<[u8]>::to_vec)
        };
        assert_eq!(got, want, "{case}");
    }
    let file = canvas(r);
    let (got, want) = (
        live::path_lines(&file, run),
        old_paths::report_lines(&file, run),
    );
    assert_eq!(got, want, "{case}");
    for (got, want) in got.iter().zip(&want) {
        if got.starts_with("Paths in this TIFF") {
            assert_eq!(got.capacity(), want.capacity(), "{case}: {got}");
        }
    }
    let blocks = blocks(r);
    let own = old_paths::run_of(&blocks);
    assert_eq!(live::path_run(&blocks), own, "{case}");
    let mut side = crate::metadata_write_oracle::EncodeSidecar {
        iptc: run.map(<[u8]>::to_vec),
        ..crate::metadata_write_oracle::EncodeSidecar::NONE
    };
    old_paths::attach(&mut side, own.clone());
    let attached = live::attached(run.map(<[u8]>::to_vec), own);
    assert_eq!(attached, (side.iptc, side.paths), "{case}");
    old_paths::holds_paths(run)
}

#[test]
fn a_runs_path_resources_are_found_dropped_and_written_the_same() {
    let mut r = Random(4173);
    let (mut held, mut kept) = (0, 0);
    same_paths(&mut r, None, "no run");
    for round in 0..150_000 {
        let mut run = run(&mut r);
        if round % 3 == 0 {
            spoil(&mut r, &mut run);
        }
        let paths = same_paths(&mut r, Some(&run), &format!("round {round}"));
        held += usize::from(paths);
        kept += usize::from(!paths);
    }
    assert!(held > 50_000 && kept > 20_000, "{held} {kept}");
    for round in 0..120 {
        let run = run(&mut r);
        for cut in 0..run.len().min(3000) {
            same_paths(
                &mut r,
                Some(&run[..cut]),
                &format!("round {round} cut {cut}"),
            );
        }
        for at in 0..run.len().min(400) {
            for v in [0, 7, 0xFF, run[at] ^ 1] {
                let mut spoilt = run.clone();
                spoilt[at] = v;
                same_paths(
                    &mut r,
                    Some(&spoilt),
                    &format!("round {round} byte {at} as {v}"),
                );
            }
        }
    }
    // Every id there is: one resource, a path's or not.
    for id in 0..=u16::MAX {
        let run = resource(id, b"", &[1, 2]);
        let left = old_paths::without_paths(Some(Arc::from(&run[..]))).map(|run| run.to_vec());
        assert_eq!(live::canvas_moved(Some(&run)), left, "{id}");
    }
}

#[test]
fn every_geometry_edit_moves_the_canvas_or_does_not_as_it_did() {
    // Each edit's request, and whether it moves the canvas.
    let mut cases: Vec<(String, bool)> = vec![
        (r#"{"op":"resize","width":4,"height":5,"filter":"bilinear"}"#.into(), false),
        (r#"{"op":"crop","x":0,"y":0,"width":4,"height":5}"#.into(), true),
        (r#"{"op":"canvas_size","width":9,"height":9,"x":1,"y":1}"#.into(), true),
        (r#"{"op":"straighten","matrix":[1,0,0,1,0,0],"filter":"bilinear","x":0,"y":0,"width":4,"height":4}"#.into(), true),
        (r#"{"op":"affine_set","layers":[0],"matrix":[1,0,0,1,2,3],"filter":"bilinear"}"#.into(), false),
        (r#"{"op":"perspective_set","layers":[0],"source_rect":[0,0,4,4],"quad":[0,0,4,0,4,4,0,4],"filter":"bilinear"}"#.into(), false),
    ];
    for (op, shape) in [
        ("affine", r#""matrix":[1,0,0,1,0,0]"#),
        ("perspective", r#""quad":[0,0,4,0,4,4,0,4]"#),
    ] {
        let target = r#""layer":0,"target":"pixels","filter":"bilinear""#;
        cases.push((format!(r#"{{"op":"{op}",{target},{shape}}}"#), false));
    }
    for op in [
        "rotate90",
        "rotate180",
        "rotate270",
        "flip_horizontal",
        "flip_vertical",
    ] {
        cases.push((format!(r#"{{"op":"{op}"}}"#), true));
    }
    for (degrees, moves) in [
        ("0", false),
        ("360", false),
        ("-720", false),
        ("90", true),
        ("180", true),
        ("0.01", true),
        ("359.999", true),
    ] {
        cases.push((
            format!(r#"{{"op":"rotate_canvas","degrees":{degrees},"filter":"bilinear"}}"#),
            moves,
        ));
    }
    for (request, moves) in cases {
        assert_eq!(live::moves_canvas(&request), Ok(moves), "{request}");
    }
}
