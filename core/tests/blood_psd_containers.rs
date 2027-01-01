//! A layered container's framing, resources, admissions and stored composite, and the colour samplers and locks beside them, in
//! `blood/` against the Rust they replaced (`common/psd_{container,samplers,locks,framing_replaced}_oracle.rs`): every answer and every
//! refusal's words over the fixtures and files written here of every kind, depth, colour mode and compression, cut at every length, with
//! every section's, block's and resource's length at its edges, and spoilt.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use doctored_core::blood::probe_psd as live;
use doctored_core::doc_sampler::ColorSampler;
use doctored_core::psd_container::Container as LiveContainer;

use crate::psd_container_oracle::{self as oracle, Container};
use crate::psd_framing_replaced_oracle as framing;
use crate::psd_locks_oracle as locks;
use crate::psd_samplers_oracle as samplers;
use crate::random_bits::Random;
use crate::tiff_inputs::{spoil, Form};

fn bytes(random: &mut Random, most: usize) -> Vec<u8> {
    let len = random.below(most + 1);
    (0..len).map(|_| random.next() as u8).collect()
}

// ------------------------------------------------------- what a file answers --

const TAIL_KEYS: [&[u8; 4]; 7] = [
    b"Lr16", b"Lr32", b"Mt32", b"Patt", b"Mt16", b"FMsk", b"ABCD",
];
const RESOURCES: [u16; 8] = [1005, 1037, 1038, 1039, 1049, 1073, 1025, 0];

/// Everything a container answers of its own sections.
macro_rules! answers {
    ($c:expr) => {{
        let c = $c;
        let names = TAIL_KEYS.map(|key| c.tail_block(*key));
        let found = RESOURCES.map(|id| c.resource(id));
        let light = c.global_light().map(|light| light.map(|l| [l.angle, l.altitude]));
        let resolution = c.resolution().map(|r| r.map(|r| [r.x.to_bits(), r.y.to_bits()]));
        let samplers = c.color_samplers();
        let gray = c.duotone_gray().map(|gray| format!("{gray:?}"));
        format!(
            "{c:?}\n{:?}\n{names:?}\n{found:?}\n{light:?}\n{resolution:?}\n{samplers:?}\n{gray:?}\n{:?}\n{:?}\n{:?}\n{:?} {:?} {}",
            c.layer_info(),
            c.support_refusal(),
            [c.cmyk_admission(), c.cmyk_layered_admission()],
            [c.profile_bytes(), c.cmyk_profile_bytes()],
            c.sample_bytes(),
            c.kind.large(),
            c.color_name(),
        )
    }};
}

/// What is read of the stored composite, its samples last.
macro_rules! composites {
    ($c:expr) => {{
        let c = $c;
        let codes = |v: u16| v.to_be_bytes();
        let rgba = c
            .composite16()
            .map(|p| p.into_iter().flatten().flat_map(codes).collect());
        let inks = c
            .cmyk_composite()
            .map(|p| p.into_iter().flatten().flat_map(codes).collect());
        [c.composite().map(|image| image.into_raw()), rgba, inks]
    }};
}

/// Holds the port to the oracle on one file, and answers whether it is a container and how many of its composites read.
fn same(bytes: &[u8]) -> Option<usize> {
    let (got, want) = (LiveContainer::read(bytes), Container::read(bytes));
    let (got, want) = match (got, want) {
        (Ok(got), Ok(want)) => (got, want),
        (got, want) => {
            assert_eq!(format!("{got:?}"), format!("{want:?}"), "{bytes:?}");
            return None;
        }
    };
    assert_eq!(answers!(&got), answers!(&want), "{bytes:?}");
    let (read, wanted) = (composites!(&got), composites!(&want));
    assert_eq!(read, wanted, "{bytes:?}");
    // A 32-bit file's planes are its importer's to read.
    let side = got.kind.max_side();
    if got.depth == 32 && got.width <= side && got.height <= side {
        for kept in 1..=usize::from(got.channels.min(4)) {
            assert_eq!(
                got.composite_planes(kept, 4),
                want.composite_planes(kept, 4)
            );
        }
    }
    Some(read.iter().filter(|made| made.is_ok()).count())
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if path.is_dir() {
            files(&path, out);
        } else if matches!(extension, "psd" | "psb" | "tif" | "tiff") {
            out.push(path);
        }
    }
}

#[test]
fn the_fixtures_containers_read_the_same_whole_and_spoilt() {
    let mut paths = Vec::new();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    files(&root, &mut paths);
    paths.sort();
    let mut random = Random(41101);
    let (mut containers, mut read, mut spoilt) = (0, 0, 0);
    for path in paths {
        let file = std::fs::read(&path).unwrap();
        let whole = same(&file);
        containers += usize::from(whole.is_some());
        read += whole.unwrap_or(0);
        // The header, the resources and the first records are spoilt; the pixels after them are copied for each.
        for _ in 0..if file.len() > 200_000 { 6 } else { 60 } {
            let mut head = file[..file.len().min(60 + random.below(4000))].to_vec();
            let rest = head.len();
            spoil(&mut random, &mut head);
            head.extend(&file[rest..]);
            spoilt += usize::from(same(&head).is_some());
        }
    }
    assert!(
        containers > 140 && read > 90 && spoilt > 5000,
        "{containers} {read} {spoilt}"
    );
}

// ------------------------------------------------------------- files written --

/// A file, and where each length in it is, with its width.
#[derive(Clone, Default)]
struct Written {
    bytes: Vec<u8>,
    sizes: Vec<(usize, usize)>,
}

impl Written {
    fn size(&mut self, width: usize, value: usize) {
        self.sizes.push((self.bytes.len(), width));
        self.bytes
            .extend(&(value as u64).to_be_bytes()[8 - width..]);
    }

    fn body(&mut self, width: usize, body: &Self) {
        self.size(width, body.bytes.len());
        let from = self.bytes.len();
        self.bytes.extend(&body.bytes);
        self.sizes
            .extend(body.sizes.iter().map(|&(at, width)| (from + at, width)));
    }

    fn raw(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }
}

fn plain(bytes: &[u8]) -> Written {
    Written {
        bytes: bytes.to_vec(),
        sizes: Vec::new(),
    }
}

fn resource(id: u16, name: &[u8], body: &[u8]) -> Written {
    let mut out = plain(b"8BIM");
    out.raw(&id.to_be_bytes());
    out.size(1, name.len());
    out.raw(name);
    out.raw(&[0][..(name.len() + 1) % 2]);
    out.body(4, &plain(body));
    out.raw(&[0][..body.len() % 2]);
    out
}

fn sampler_body(random: &mut Random) -> Vec<u8> {
    let version = random.below(5) as u32;
    let count = [0, 1, 2, 3, 9, 10, 11, 13][random.below(8)];
    let size = [12, 10, 12, 14 + 2 * random.below(2), 12][version as usize];
    let mut out = version.to_be_bytes().to_vec();
    out.extend((count as u32).to_be_bytes());
    for _ in 0..count {
        let mut record = vec![0; size - 10];
        let at = if version == 1 {
            record.clear();
            0
        } else {
            size - 12
        };
        record.truncate(at);
        for _ in 0..2 {
            let v = match random.below(9) {
                0 => f32::NAN,
                1 => f32::INFINITY,
                2 => -0.0,
                3 => -0.5,
                4 => random.below(40) as f32 + 0.999,
                _ => random.below(9) as f32,
            };
            let word = if version == 1 {
                (v * 32.0) as i32 as u32
            } else {
                v.to_bits()
            };
            record.extend(word.to_be_bytes());
        }
        record.extend(([0, -1, -1, 2, 7][random.below(5)] as i16).to_be_bytes());
        record.resize(size, 0);
        out.extend(record);
    }
    if random.below(12) == 0 {
        out.push(0);
    }
    out
}

fn resources(random: &mut Random) -> Written {
    let mut out = Written::default();
    for _ in 0..random.below(5) {
        let id = RESOURCES[random.below(RESOURCES.len())];
        let body = match id {
            1005 => {
                let ppi = |v: u32| v.to_be_bytes();
                let axis = |random: &mut Random| match random.below(6) {
                    0 => {
                        [0, 65535, 65536, 30000 << 16, (30000 << 16) + 1, u32::MAX][random.below(6)]
                    }
                    1 => random.next() as u32,
                    _ => (random.below(600) as u32 + 1) << 16,
                };
                let mut body = [ppi(axis(random)), [0; 4], ppi(axis(random)), [0; 4]].concat();
                body.truncate(16 - random.below(12) / 11);
                body
            }
            1037 | 1049 => (random.next() as i32 >> random.below(32)).to_be_bytes()
                [..4 - random.below(9) / 8]
                .to_vec(),
            1073 => sampler_body(random),
            _ => bytes(random, 9),
        };
        let most = if random.below(3) == 0 { 6 } else { 0 };
        let name = bytes(random, most);
        let made = resource(id, &name, &body);
        let from = out.bytes.len();
        out.raw(&made.bytes);
        out.sizes
            .extend(made.sizes.iter().map(|&(at, width)| (from + at, width)));
    }
    out
}

/// The layer and mask section: the records where the depth keeps them, a global mask and tail blocks.
fn layer_section(random: &mut Random, depth: u16, large: bool) -> Written {
    let wide = if large { 8 } else { 4 };
    let mut out = Written::default();
    if random.below(8) == 0 {
        return out;
    }
    let count = random.next() as i16 >> random.below(16);
    let info = [&count.to_be_bytes()[..], &bytes(random, 9)].concat();
    let ordinary = depth == 8 || random.below(4) == 0;
    out.body(wide, &plain(if ordinary { &info } else { &[] }));
    if random.below(8) == 0 {
        return out;
    }
    out.body(4, &plain(&bytes(random, 5)));
    for _ in 0..random.below(4) {
        let key = match random.below(3) {
            0 if depth == 32 => b"Lr32",
            0 => b"Lr16",
            _ => TAIL_KEYS[random.below(TAIL_KEYS.len())],
        };
        let signature = if random.below(if large { 3 } else { 20 }) == 0 {
            b"8B64"
        } else {
            b"8BIM"
        };
        out.raw(signature);
        out.raw(key);
        let body = match random.below(3) {
            0 => info.clone(),
            1 => Vec::new(),
            _ => bytes(random, 9),
        };
        out.body(
            if large && framing::LONG_LENGTH_KEYS.contains(key) {
                8
            } else {
                4
            },
            &plain(&body),
        );
        out.raw(&[0; 3][..body.len().wrapping_neg() & 3]);
    }
    out
}

fn packbits(random: &mut Random, row: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < row.len() {
        let same = row[at..]
            .iter()
            .take(128)
            .take_while(|&&b| b == row[at])
            .count();
        if same > 1 {
            out.extend([(257 - same) as u8, row[at]]);
            at += same;
        } else {
            let count = (1 + random.below(4)).min(row.len() - at);
            out.push(count as u8 - 1);
            out.extend(&row[at..at + count]);
            at += count;
        }
        if random.below(20) == 0 {
            out.push(128);
        }
    }
    out
}

/// A composite of `rows` rows of `row_bytes`, its samples often 0 and the most, and its rows' counts among the lengths.
fn composite(random: &mut Random, rows: usize, row_bytes: usize, large: bool) -> Written {
    let sample = |random: &mut Random| match random.below(5) {
        0 => 0,
        1 | 2 => 255,
        _ => random.next() as u8,
    };
    let data: Vec<u8> = (0..rows * row_bytes).map(|_| sample(random)).collect();
    let word = match random.below(20) {
        0 => 4,
        k => k as u16 % 4,
    };
    let mut out = plain(&word.to_be_bytes());
    match word {
        1 => {
            let packed: Vec<_> = data
                .chunks(row_bytes)
                .map(|row| packbits(random, row))
                .collect();
            for row in &packed {
                out.size(if large { 4 } else { 2 }, row.len());
            }
            out.raw(&packed.concat());
        }
        2 | 3 => out.raw(&miniz_oxide::deflate::compress_to_vec_zlib(&data, 6)),
        _ => out.raw(&data),
    }
    out
}

fn container(random: &mut Random) -> Written {
    let large = random.below(3) == 0;
    let depth = [8, 8, 16, 16, 32, 1][random.below(6)];
    let color = [3, 3, 3, 1, 1, 4, 4, 0, 2, 7, 8, 9, 5][random.below(13)];
    let planes = if color == 4 {
        4
    } else if color == 3 {
        3
    } else {
        1
    };
    let channels = planes + random.below(3) - usize::from(random.below(12) == 0);
    let (w, h) = (1 + random.below(7), 1 + random.below(5));
    let mut out = plain(b"8BPS");
    out.raw(&[0, if large { 2 } else { 1 }, 0, 0, 0, 0, 0, 0]);
    out.size(2, channels);
    out.size(4, h);
    out.size(4, w);
    out.size(2, usize::from(depth));
    out.size(2, color);
    let table = bytes(random, 6);
    out.body(4, &plain(&table));
    let held = resources(random);
    out.body(4, &held);
    let layers = layer_section(random, depth, large);
    out.body(if large { 8 } else { 4 }, &layers);
    let row_bytes = w * usize::from(depth.max(8) / 8);
    let stored = composite(random, channels * h, row_bytes, large);
    let from = out.bytes.len();
    out.raw(&stored.bytes);
    out.sizes
        .extend(stored.sizes.iter().map(|&(at, width)| (from + at, width)));
    out
}

/// What a file's reads refuse it with.
fn refusals(bytes: &[u8]) -> Vec<String> {
    let c = match LiveContainer::read(bytes) {
        Ok(c) => c,
        Err(why) => return vec![why],
    };
    let wanted = RESOURCES.map(|id| c.resource(id).err());
    let made = [
        c.layer_info().err(),
        c.support_refusal(),
        c.cmyk_admission().err(),
        c.resolution().err(),
        c.composite().err(),
        c.composite16().err(),
        c.cmyk_composite().err(),
    ];
    made.into_iter().chain(wanted).flatten().collect()
}

#[test]
fn containers_written_here_read_the_same_whole_and_spoilt() {
    let mut random = Random(41102);
    let (mut read, mut spoilt) = (0, 0);
    let mut words = BTreeMap::<String, usize>::new();
    for _ in 0..5000 {
        let file = container(&mut random).bytes;
        read += same(&file).unwrap_or(0);
        for _ in 0..60 {
            let mut bytes = file.clone();
            spoil(&mut random, &mut bytes);
            spoilt += usize::from(same(&bytes).is_some());
            for why in refusals(&bytes) {
                *words.entry(why).or_default() += 1;
            }
        }
    }
    assert!(read > 1000 && spoilt > 100_000, "{read} {spoilt}");
    for why in [
        "not a PSD file",
        "unknown PSD version; only PSD (1) and PSB (2) are read",
        "invalid PSD reserved header bytes",
        "truncated PSD header",
        "truncated PSD section",
        "PSD section overflow",
        "PSD canvas exceeds the 100 MP editing limit or is empty",
        "invalid PSD channel count",
        "invalid PSD image resource signature",
        "truncated PSD resource name",
        "duplicate PSD image resource 1005",
        "truncated PSD layer record",
        "invalid PSD tagged layer block signature",
        "PSD 64-bit tagged layer blocks (8B64) are unsupported by the layer decoder",
        "truncated PSD tagged layer block",
        "PSD has too few color channels",
        "CMYK PSD has too few ink channels",
        "invalid PSD resolution resource",
        "PSD resolution is outside the supported 1–30000 PPI range",
        "PSD raw composite length mismatch",
        "truncated PSD RLE row table",
        "truncated PSD RLE row",
        "invalid PSD RLE row",
        "PSD RLE row has incorrect decoded width",
        "PSD plane has trailing RLE data",
        "PSD stored composite uses unsupported compression",
        "PSD ZIP composite could not be decompressed",
        "PSD ZIP channel has an invalid zlib header",
    ] {
        assert!(words.get(why).is_some_and(|&n| n > 2), "{why}");
    }
}

#[test]
fn containers_read_the_same_cut_anywhere_and_at_every_length_and_count() {
    let mut random = Random(41103);
    let mut read = 0;
    for _ in 0..600 {
        let file = container(&mut random);
        for end in 0..file.bytes.len() {
            read += usize::from(same(&file.bytes[..end]).is_some());
        }
        for &(at, width) in &file.sizes {
            let mut eight = [0; 8];
            eight[8 - width..].copy_from_slice(&file.bytes[at..at + width]);
            let (value, left) = (
                u64::from_be_bytes(eight),
                (file.bytes.len() - at - width) as u64,
            );
            let most = u64::MAX >> (64 - 8 * width);
            let edges = [
                0,
                1,
                2,
                3,
                4,
                5,
                7,
                8,
                9,
                11,
                12,
                16,
                32,
                56,
                57,
                30_000,
                30_001,
                300_000,
                300_001,
                value.wrapping_sub(1),
                value + 1,
                value + 2,
                value + 3,
                value + 4,
                left,
                left + 1,
                most,
                most - 1,
                most - at as u64,
                most - (at + width) as u64,
                most / 2,
                most / 2 + 1,
            ];
            for edge in edges {
                let mut bytes = file.bytes.clone();
                bytes[at..at + width].copy_from_slice(&edge.to_be_bytes()[8 - width..]);
                read += usize::from(same(&bytes).is_some());
            }
        }
    }
    assert!(read > 20_000, "{read}");
}

/// A header of a file that says nothing of its composite.
fn head(version: u16, channels: u16, height: u32, width: u32, depth: u16, color: u16) -> Vec<u8> {
    let mut out = b"8BPS".to_vec();
    out.extend(version.to_be_bytes());
    out.extend([0; 6]);
    out.extend(channels.to_be_bytes());
    out.extend(height.to_be_bytes());
    out.extend(width.to_be_bytes());
    out.extend(depth.to_be_bytes());
    out.extend(color.to_be_bytes());
    out.extend([0; 16]);
    out
}

#[test]
fn every_kind_depth_and_mode_is_admitted_the_same_at_each_side() {
    for version in 0..4 {
        for color in 0..11 {
            for depth in [0, 1, 8, 15, 16, 32, 264] {
                for channels in [0, 1, 2, 3, 4, 5, 56, 57] {
                    same(&head(version, channels, 2, 2, depth, color));
                }
                for (h, w) in [
                    (30_000, 1),
                    (30_001, 1),
                    (1, 30_001),
                    (300_000, 300),
                    (300_001, 1),
                    (1, 300_001),
                    (10_000, 10_000),
                    (10_000, 10_001),
                    (u32::MAX, u32::MAX),
                    (1, u32::MAX),
                    (0, 1),
                    (1, 0),
                ] {
                    same(&head(version, 4, h, w, depth, color));
                }
            }
        }
    }
}

// ------------------------------------------------------------- layered TIFFs --

/// A TIFF whose tag 37724 holds `blocks`, its resources and profile beside it.
fn layered_tiff(random: &mut Random) -> Vec<u8> {
    let depth = [8, 16, 32][random.below(3)];
    let photometric: u16 = [2, 2, 5, 1, 8][random.below(5)];
    let planes: usize = [3, 3, 4, 1, 3][[2, 2, 5, 1, 8]
        .iter()
        .position(|p| *p == photometric)
        .unwrap()];
    let form = Form {
        little: random.below(6) == 0,
        big: false,
    };
    let mut block = b"Adobe Photoshop Document Data Block\0".to_vec();
    let count = (random.next() as i16 >> random.below(16)).to_be_bytes();
    let info = [&count[..], &bytes(random, 9)].concat();
    let key = [b"Layr", b"Lr16", b"Lr32"][(depth / 16) as usize];
    let mut keys = vec![key];
    (0..random.below(3)).for_each(|_| keys.push(TAIL_KEYS[2 + random.below(5)]));
    for key in keys {
        let body = if key == b"Mt32" { &[][..] } else { &info };
        let laid = |code: &[u8]| -> Vec<u8> {
            let mut code = code.to_vec();
            if form.little {
                code.reverse();
            }
            code
        };
        block.extend(laid(b"8BIM"));
        block.extend(laid(key));
        block.extend(form.long(body.len() as u32));
        block.extend(body);
        block.extend(&[0; 3][..body.len().wrapping_neg() & 3]);
    }
    let held = resources(random).bytes;
    let mut fields = vec![
        form.longs(256, &[4]),
        form.longs(257, &[3]),
        form.shorts(258, &vec![depth; planes]),
        form.shorts(259, &[1]),
        form.shorts(262, &[photometric]),
        form.longs(273, &[16]),
        form.shorts(277, &[planes as u16]),
        form.longs(278, &[3]),
        form.longs(279, &[(12 * planes * usize::from(depth) / 8) as u32]),
        form.shorts(339, &vec![if depth == 32 { 3 } else { 1 }; planes]),
    ];
    if random.below(3) > 0 {
        fields.push((34377, 1, held.len() as u64, held));
    }
    if random.below(3) > 0 {
        let profile = bytes(random, 12);
        fields.push((34675, 7, profile.len() as u64, profile));
    }
    fields.push((37724, 7, block.len() as u64, block));
    form.file(&vec![9; 12 * planes * usize::from(depth) / 8], &[fields])
}

#[test]
fn layered_tiffs_read_the_same_whole_cut_and_spoilt() {
    let mut random = Random(41104);
    let (mut read, mut spoilt) = (0, 0);
    for round in 0..2500 {
        let file = layered_tiff(&mut random);
        read += usize::from(same(&file).is_some());
        if round < 120 {
            (0..file.len()).for_each(|end| {
                same(&file[..end]);
            });
        }
        for _ in 0..50 {
            let mut bytes = file.clone();
            spoil(&mut random, &mut bytes);
            spoilt += usize::from(same(&bytes).is_some());
        }
    }
    assert!(read > 1000 && spoilt > 20_000, "{read} {spoilt}");
}

// ------------------------------------------------------------- the resources --

#[test]
fn resource_runs_are_walked_the_same() {
    let mut random = Random(41105);
    let same = |run: &[u8]| {
        let got = live::resource_entries(run);
        assert_eq!(got, oracle::resource_entries(run), "{run:?}");
        for id in RESOURCES {
            assert_eq!(
                live::resource_in(run, id),
                oracle::resource_in(run, id),
                "{run:?}"
            );
        }
        got.is_ok_and(|found| !found.is_empty())
    };
    // The last body's pad byte missing.
    let run = resource(1037, b"", &[1]).bytes;
    assert!(!same(&run[..run.len() - 1]));
    let mut whole = 0;
    for round in 0..5000 {
        let run = resources(&mut random);
        whole += usize::from(same(&run.bytes));
        if round < 400 {
            (0..run.bytes.len()).for_each(|end| {
                same(&run.bytes[..end]);
            });
            for &(at, width) in &run.sizes {
                for value in (0..40).chain([255, 256, 65_535, 0x7FFF_FFFF, 0x8000_0000, u32::MAX]) {
                    let mut bytes = run.bytes.clone();
                    bytes[at..at + width].copy_from_slice(&value.to_be_bytes()[4 - width..]);
                    same(&bytes);
                }
            }
        }
        for _ in 0..40 {
            let mut bytes = run.bytes.clone();
            spoil(&mut random, &mut bytes);
            same(&bytes);
        }
    }
    assert!(whole > 3000, "{whole}");
}

/// A file with the resource `id` alone.
fn with_resource(id: u16, body: &[u8]) -> Vec<u8> {
    let run = resource(id, b"", body).bytes;
    let mut out = head(1, 3, 40, 40, 8, 3);
    out.truncate(30);
    out.extend((run.len() as u32).to_be_bytes());
    out.extend(run);
    out.extend([0; 6]);
    out
}

#[test]
fn samplers_read_and_write_the_same() {
    let mut random = Random(41106);
    let (mut kept, mut lost) = (0, 0);
    for round in 0..60_000 {
        let mut body = sampler_body(&mut random);
        if round % 3 == 0 {
            spoil(&mut random, &mut body);
        }
        let file = with_resource(1073, &body);
        let got = LiveContainer::read(&file)
            .unwrap()
            .color_samplers()
            .unwrap();
        let want = samplers::decode(&body, 40, 40);
        let shown = |s: &ColorSampler| (s.x, s.y, s.sample_size);
        assert_eq!(
            got.kept.iter().map(shown).collect::<Vec<_>>(),
            want.kept.iter().map(shown).collect::<Vec<_>>(),
            "{body:?}"
        );
        assert_eq!(
            (&got.losses, &got.observations),
            (&want.losses, &want.observations)
        );
        kept += got.kept.len();
        lost += got.losses.len();
        if round < 300 {
            (0..body.len()).for_each(|end| {
                same(&with_resource(1073, &body[..end]));
            });
        }
    }
    assert!(kept > 60_000 && lost > 10_000, "{kept} {lost}");
    same(&with_resource(1038, &[1, 2]));
    for _ in 0..20_000 {
        let side = |random: &mut Random| (random.next() as u32) >> random.below(32);
        let given: Vec<_> = (0..random.below(12))
            .map(|_| ColorSampler {
                x: side(&mut random),
                y: side(&mut random),
                sample_size: 3,
            })
            .collect();
        assert_eq!(live::samplers_encode(&given), samplers::encode(&given));
    }
}

#[test]
fn locks_and_the_containers_widths_are_the_same() {
    for bits in (0..64).chain([0x8000_0000, 0xFFFF_FFF8, u32::MAX]) {
        assert_eq!(live::lock_block(bits), locks::block(bits));
        assert_eq!(
            live::lock_background_body(bits),
            locks::background_body(bits)
        );
    }
    for code in -1..4 {
        let got = live::LayeredContainer::from_c(code);
        let want = framing::LayeredContainer::from_c(code);
        assert_eq!(format!("{got:?}"), format!("{want:?}"));
        if let (Some(got), Some(want)) = (got, want) {
            assert_eq!(got.name(), want.name());
            assert_eq!(got.large(), want.large());
            assert_eq!(got.max_side(), want.max_side());
            assert_eq!(got.max_file_bytes(), want.max_file_bytes());
        }
    }
    let mut random = Random(41107);
    for key in framing::LONG_LENGTH_KEYS {
        assert!(live::long_length(&key));
        for _ in 0..200 {
            let mut other = key;
            other[random.below(4)] = random.next() as u8;
            let want = framing::LONG_LENGTH_KEYS.contains(&other);
            assert_eq!(live::long_length(&other), want);
        }
    }
}
