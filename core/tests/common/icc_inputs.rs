//! ICC profiles for the parity tests (`blood_icc_files.rs`, `blood_icc_colours.rs`): the repository's fixtures, the system's own
//! and made ones of every table type, and the ways one is spoilt.

use std::path::Path;

use crate::icc_lut_builders::{build, tag_desc, tag_wtpt};
use crate::random_bits::Random;

fn pick<T: Copy>(random: &mut Random, from: &[T]) -> T {
    from[random.below(from.len())]
}

fn gather(folder: &Path, found: &mut Vec<(String, Vec<u8>)>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            gather(&path, found);
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("icc") || e.eq_ignore_ascii_case("icm"))
        {
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            if found.iter().all(|(_, held)| *held != bytes) {
                found.push((path.display().to_string(), bytes));
            }
        }
    }
}

/// Every different profile of the repository's fixtures, then of the folders macOS and its applications keep them in, where
/// they exist.
pub fn profiles() -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    for folder in [
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures"),
        "/System/Library/ColorSync/Profiles",
        "/Library/ColorSync/Profiles",
        "/Library/Application Support/Adobe/Color/Profiles",
    ] {
        gather(Path::new(folder), &mut found);
    }
    found
}

fn fixed(v: f64) -> [u8; 4] {
    ((v * 65536.0).round() as i32).to_be_bytes()
}

/// A `curv` or `para` of each kind, some of them falling or without a value somewhere.
pub fn curve(random: &mut Random) -> Vec<u8> {
    let unit = |random: &mut Random| f64::from(random.unit());
    if random.below(2) == 0 {
        let mut out = b"curv\0\0\0\0".to_vec();
        let count = pick(random, &[0u32, 1, 1, 2, 3, 17, 256]);
        out.extend(count.to_be_bytes());
        let gamma = pick(random, &[0u16, 1, 256, 461, 563, 1024]);
        let falls = random.below(4) == 0;
        for i in 0..count {
            let v = match count {
                1 => gamma,
                _ if falls => random.next() as u16,
                _ => (f64::from(i) / f64::from(count - 1) * 65535.0).round() as u16,
            };
            out.extend(v.to_be_bytes());
        }
        return out;
    }
    let mut out = b"para\0\0\0\0".to_vec();
    let kind = random.below(5);
    out.extend((kind as u16).to_be_bytes());
    out.extend([0, 0]);
    // sRGB's own, near enough, or anything small of either sign.
    let given = if random.below(3) > 0 {
        [2.4, 0.947_87, 0.052_13, 0.077_4, 0.040_45, 0.0, 0.0]
    } else {
        std::array::from_fn(|_| unit(random) * 4.0 - 1.0)
    };
    for v in &given[..[1, 3, 4, 5, 7][kind]] {
        out.extend(fixed(*v));
    }
    out
}

fn matrix(random: &mut Random, offsets: bool) -> Vec<u8> {
    let identity = random.below(3) == 0;
    (0..if offsets { 12 } else { 9 })
        .flat_map(|i| {
            fixed(if identity {
                f64::from(u8::from(i % 4 == 0 && i < 9))
            } else {
                f64::from(random.unit()) * 1.4 - 0.3
            })
        })
        .collect()
}

/// A smooth value of a table's grid position, or noise.
fn node(random: &mut Random, smooth: bool, at: usize, of: usize) -> f64 {
    let noise = f64::from(random.unit());
    if smooth {
        (at as f64 / of as f64 + 0.02 * noise).min(1.0)
    } else {
        noise
    }
}

fn samples(random: &mut Random, count: usize, width: usize, out: &mut Vec<u8>) {
    let smooth = random.below(2) == 0;
    for i in 0..count {
        let v = node(random, smooth, i, count);
        if width == 1 {
            out.push((v * 255.0).round() as u8);
        } else {
            out.extend(((v * 65535.0).round() as u16).to_be_bytes());
        }
    }
}

/// A `mft1` or `mft2`.
pub fn mft(random: &mut Random, width: usize, inputs: usize, outputs: usize) -> Vec<u8> {
    let grid = 2 + random.below(if inputs == 4 { 3 } else { 5 });
    let mut out = if width == 1 { *b"mft1" } else { *b"mft2" }.to_vec();
    out.extend([0, 0, 0, 0, inputs as u8, outputs as u8, grid as u8, 0]);
    out.extend(matrix(random, false));
    let (before, after) = if width == 1 {
        (256, 256)
    } else {
        (2 + random.below(6), 2 + random.below(6))
    };
    if width == 2 {
        out.extend((before as u16).to_be_bytes());
        out.extend((after as u16).to_be_bytes());
    }
    let tone = |random: &mut Random, entries: usize, out: &mut Vec<u8>| {
        let linear = random.below(2) == 0;
        for k in 0..entries {
            let x = k as f64 / (entries - 1) as f64;
            let v = if linear { x } else { x * x };
            if width == 1 {
                out.push((v * 255.0).round() as u8);
            } else {
                out.extend(((v * 65535.0).round() as u16).to_be_bytes());
            }
        }
    };
    (0..inputs).for_each(|_| tone(random, before, &mut out));
    samples(random, grid.pow(inputs as u32) * outputs, width, &mut out);
    (0..outputs).for_each(|_| tone(random, after, &mut out));
    out
}

/// A `mAB ` or `mBA ` with some of its elements.
pub fn mab(random: &mut Random, reversed: bool, inputs: usize, outputs: usize) -> Vec<u8> {
    let mut out = if reversed { *b"mBA " } else { *b"mAB " }.to_vec();
    out.extend([0, 0, 0, 0, inputs as u8, outputs as u8, 0, 0]);
    out.resize(32, 0);
    let (a, b) = if reversed {
        (outputs, inputs)
    } else {
        (inputs, outputs)
    };
    let run = |random: &mut Random, count: usize, out: &mut Vec<u8>| {
        for _ in 0..count {
            out.extend(curve(random));
            out.resize(out.len().next_multiple_of(4), 0);
        }
    };
    let place = |out: &mut Vec<u8>, field: usize| {
        let at = out.len() as u32;
        out[field..field + 4].copy_from_slice(&at.to_be_bytes());
    };
    // B, the matrix with its M curves, the CLUT and A: the CLUT must be there where the channels change.
    if random.below(8) > 0 {
        place(&mut out, 12);
        run(random, b, &mut out);
    }
    let with_matrix = random.below(2) == 0;
    if with_matrix {
        place(&mut out, 16);
        out.extend(matrix(random, true));
    }
    if with_matrix != (random.below(8) == 0) {
        place(&mut out, 20);
        run(random, 3, &mut out);
    }
    if inputs != outputs || random.below(3) > 0 {
        place(&mut out, 24);
        let grid: Vec<u8> = (0..inputs)
            .map(|_| 2 + random.below(if inputs == 4 { 3 } else { 5 }) as u8)
            .collect();
        let width = 1 + random.below(2);
        out.extend(&grid);
        out.resize(out.len() + 16 - inputs, 0);
        out.extend([width as u8, 0, 0, 0]);
        let count = grid.iter().map(|&g| usize::from(g)).product::<usize>() * outputs;
        samples(random, count, width, &mut out);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    if random.below(3) > 0 {
        place(&mut out, 28);
        run(random, a, &mut out);
    }
    out
}

/// A table of any type for a direction.
pub fn table(random: &mut Random, from_pcs: bool, channels: usize) -> Vec<u8> {
    let (inputs, outputs) = if from_pcs {
        (3, channels)
    } else {
        (channels, 3)
    };
    match random.below(5) {
        0 => mft(random, 1, inputs, outputs),
        1 | 2 => mft(random, 2, inputs, outputs),
        _ => mab(random, from_pcs, inputs, outputs),
    }
}

/// A whole profile: RGB with its tables or its matrix and curves, CMYK or Gray, some with less than they need.
pub fn profile(random: &mut Random) -> Vec<u8> {
    let space = pick(random, &[b"RGB ", b"RGB ", b"CMYK", b"CMYK", b"GRAY"]);
    let class = pick(random, &[b"prtr", b"prtr", b"mntr", b"scnr", b"spac"]);
    let pcs = pick(random, &[b"Lab ", b"Lab ", b"XYZ "]);
    let version = pick(random, &[[2, 0x20, 0, 0], [4, 0x20, 0, 0]]);
    let mut tags: Vec<(&[u8; 4], Vec<u8>)> = vec![(b"desc", tag_desc("Made"))];
    if random.below(3) > 0 {
        let white = std::array::from_fn(|_| 0.7 + f64::from(random.unit()) * 0.4);
        tags.push((b"wtpt", tag_wtpt(white)));
    }
    if space == b"GRAY" && random.below(8) > 0 {
        tags.push((b"kTRC", curve(random)));
    }
    if space == b"RGB " && random.below(3) == 0 {
        for (sig, near) in [
            (b"rXYZ", [0.436, 0.222, 0.014]),
            (b"gXYZ", [0.385, 0.717, 0.097]),
            (b"bXYZ", [0.143, 0.061, 0.714]),
        ] {
            let moved = near.map(|v| v + f64::from(random.unit()) * 0.02);
            tags.push((sig, tag_wtpt(moved)));
        }
        let shared = curve(random);
        for sig in [b"rTRC", b"gTRC", b"bTRC"] {
            tags.push((
                sig,
                if random.below(2) == 0 {
                    shared.clone()
                } else {
                    curve(random)
                },
            ));
        }
    } else if space != b"GRAY" {
        let channels = if space == b"RGB " { 3 } else { 4 };
        for (from_pcs, sigs) in [
            (false, [b"A2B0", b"A2B1", b"A2B2"]),
            (true, [b"B2A0", b"B2A1", b"B2A2"]),
        ] {
            for sig in sigs {
                if random.below(5) > 1 {
                    tags.push((sig, table(random, from_pcs, channels)));
                }
            }
        }
    }
    if random.below(4) == 0 {
        tags.push((pick(random, &[b"D2B0", b"D2B3", b"B2D1"]), vec![0; 8]));
    }
    build(version, class, space, pcs, &tags)
}

/// Where each tag's entry lies in the table, with its data's offset and length.
pub fn entries(bytes: &[u8]) -> Vec<(usize, usize, usize)> {
    let long = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().expect("four bytes"));
    (0..long(128) as usize)
        .map(|i| 132 + 12 * i)
        .map(|at| (at, long(at + 4) as usize, long(at + 8) as usize))
        .collect()
}

/// Numbers where a width, a sign or a limit of a profile turns.
const EDGES: [u32; 20] = [
    0,
    1,
    2,
    3,
    4,
    5,
    12,
    31,
    32,
    127,
    128,
    255,
    256,
    4095,
    4096,
    4097,
    0x7FFF_FFFF,
    0x8000_0000,
    0xFFFF_FFFC,
    0xFFFF_FFFF,
];

/// Spoils a profile in a few places, mostly inside a tag: a type, a count, an offset, a grid point, a parameter, a tag's own
/// place or length, the header, or the file's end. One in three keeps the header true to the file.
pub fn spoil(random: &mut Random, bytes: &mut Vec<u8>) {
    let tags = entries(bytes);
    for _ in 0..1 + random.below(3) {
        let len = bytes.len();
        let (entry, offset, size) = tags[random.below(tags.len())];
        let near = |random: &mut Random| {
            let ends = [len, size, offset, offset + size];
            let v = ends[random.below(4)] + random.below(9);
            v.saturating_sub(random.below(14)) as u32
        };
        // A tag's first bytes hold its type, its counts and its offsets.
        let most = size.min([4, 12, 56, size][random.below(4)]).max(1);
        let within = offset + random.below(most);
        let v = if random.below(2) == 0 {
            near(random)
        } else {
            pick(random, &EDGES)
        };
        match random.below(12) {
            0..=2 if within < len => bytes[within] = random.next() as u8,
            3 if within < len => bytes[within] = pick(random, &[0, 1, 2, 3, 4, 5, 9, 254, 255]),
            4 | 5 if within + 4 <= len => {
                let at = within & !3;
                bytes[at..at + 4].copy_from_slice(&v.to_be_bytes());
            }
            6 if within + 2 <= len => {
                let at = within & !1;
                bytes[at..at + 2].copy_from_slice(&(v as u16).to_be_bytes());
            }
            7 if entry + 12 <= len => {
                let at = entry + pick(random, &[4, 8]);
                bytes[at..at + 4].copy_from_slice(&v.to_be_bytes());
            }
            8 if within + 4 <= len => {
                let kind = pick(
                    random,
                    &[
                        b"curv", b"para", b"mft1", b"mft2", b"mAB ", b"mBA ", b"mpet", b"XYZ ",
                    ],
                );
                bytes[within & !3..(within & !3) + 4].copy_from_slice(kind);
            }
            9 if len > 132 => bytes[random.below(132)] = random.next() as u8,
            10 if entry + 12 <= len => {
                // Another tag's data under this one's name.
                let (_, other, size) = tags[random.below(tags.len())];
                bytes[entry + 4..entry + 8].copy_from_slice(&(other as u32).to_be_bytes());
                bytes[entry + 8..entry + 12].copy_from_slice(&(size as u32).to_be_bytes());
            }
            _ => bytes.truncate(random.below(len + 1)),
        }
    }
    if random.below(3) == 0 && bytes.len() >= 4 {
        let len = bytes.len() as u32;
        bytes[..4].copy_from_slice(&len.to_be_bytes());
    }
}
