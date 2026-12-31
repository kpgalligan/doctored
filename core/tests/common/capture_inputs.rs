//! TIFF streams of capture fields for the parity tests of what reads, relocates and rewrites them (`blood_metadata.rs`,
//! `blood_metadata_write.rs`).

use crate::random_bits::Random;
use crate::tiff_inputs::{Field, Form};

/// A field of any type of a few values.
pub fn field(random: &mut Random, form: Form, tag: u16) -> Field {
    let kind = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 18][random.below(17)];
    let width = match kind {
        1 | 2 | 6 | 7 | 14 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        _ => 8,
    };
    let count = [0, 1, 1, 1, 2, 3, 9][random.below(7)];
    let mut bytes = Vec::new();
    for _ in 0..count {
        let value = [0, 1, 2, 3, 6, 72, 300, 65_535][random.below(8)];
        match width {
            1 => bytes.push([b'a', 0, 0xE9, b' ', b'Z'][random.below(5)]),
            2 => bytes.extend(form.short(value as u16)),
            4 => bytes.extend(form.long(value)),
            _ => bytes.extend([form.long(value), form.long(random.below(4) as u32)].concat()),
        }
    }
    (tag, kind, count, bytes)
}

/// An IFD0 of capture fields, with the shapes a reader takes more often than not.
pub fn capture(random: &mut Random, form: Form) -> Vec<Field> {
    let tags = [
        254, 256, 258, 270, 271, 272, 274, 282, 283, 296, 305, 315, 338, 33_432, 34_377, 33_723,
        34_675, 700, 40_000, 50_706,
    ];
    let mut out: Vec<Field> = Vec::new();
    for tag in tags {
        if random.below(3) > 0 {
            continue;
        }
        let ratio = [
            form.long(random.below(900) as u32),
            form.long(random.below(3) as u32),
        ]
        .concat();
        out.push(match (tag, random.below(4)) {
            (_, 0) => field(random, form, tag),
            (274, _) => form.shorts(tag, &[random.below(10) as u16]),
            (282 | 283, _) => (tag, 5, 1, ratio),
            (296, _) => form.shorts(tag, &[1 + random.below(3) as u16]),
            (338, _) => form.shorts(tag, &[random.below(3) as u16, 2]),
            (33_723 | 34_377 | 34_675 | 700, _) => {
                let kind = [1, 7, 7, 4][random.below(4)];
                let len = random.below(7) * if kind == 4 { 4 } else { 1 };
                let count = if kind == 4 { len / 4 } else { len };
                (tag, kind, count as u64, vec![tag as u8; len])
            }
            _ => (tag, 2, 5, b" ab\0c".to_vec()),
        });
    }
    if random.below(12) == 0 {
        // A tag twice.
        let again = field(random, form, 271);
        out.push(again);
    }
    out
}

/// The Exif, GPS and Interop directories' fields.
pub fn child(random: &mut Random, form: Form, tags: &[u16], few: usize) -> Vec<Field> {
    let mut out = Vec::new();
    for &tag in tags {
        if random.below(few) == 0 {
            out.push(match random.below(3) {
                0 => field(random, form, tag),
                1 => (tag, 7, 6, b"\x01R98\0 ".to_vec()),
                _ => (tag, 5, 1, [form.long(28), form.long(10)].concat()),
            });
        }
    }
    out
}

/// A TIFF with the directories its IFD0 points at in its samples, which start at byte 16, and up to two images.
pub fn capture_file(random: &mut Random, big: bool) -> Vec<u8> {
    let form = Form {
        little: random.below(2) == 0,
        big,
    };
    // `Form::file` lays a chain; a child is one of its images, its link cut and IFD0 pointed at it.
    let interop = child(random, form, &[1, 2, 4096, 4097, 9], 2);
    let gps = child(random, form, &[0, 1, 2, 16, 31, 32], 3);
    let exif_tags = [
        33_434, 33_437, 34_855, 34_864, 34_869, 34_870, 36_864, 36_867, 37_377, 37_386, 37_396,
        37_500, 37_510, 37_520, 37_888, 40_960, 40_961, 40_962, 40_963, 41_483, 41_486, 41_728,
        41_985, 41_989, 42_016, 42_032, 42_035, 42_036, 42_080, 42_240, 42_241, 59_932,
    ];
    let mut exif = child(random, form, &exif_tags, 4);
    let pointer = |random: &mut Random, tag: u16| -> Field {
        let kind = if big {
            [4, 13, 16, 18][random.below(4)]
        } else {
            // 13 points at nothing in a classic stream.
            [4, 4, 4, 4, 4, 4, 4, 13][random.below(8)]
        };
        let bytes = if kind == 4 || kind == 13 {
            form.long(0)
        } else {
            form.wide(0)
        };
        (tag, kind, 1, bytes)
    };
    if random.below(2) == 0 {
        exif.push(pointer(random, 40_965));
    }
    let mut ifd0 = capture(random, form);
    for tag in [34_665, 34_853] {
        if random.below(3) > 0 {
            ifd0.push(pointer(random, tag));
        }
    }
    let mut chain = vec![ifd0.clone(), exif.clone(), gps, interop];
    let linked = random.below(3) == 0;
    if linked {
        chain.push(vec![form.longs(256, &[1])]);
    }
    let mut out = form.file(&[8; 24], &chain);
    // Where each directory of the chain starts, and the link after it.
    let (count_width, entry_width) = if big { (8, 20) } else { (2, 12) };
    let number = |out: &[u8], at: usize, width: usize| -> usize {
        let bytes = &out[at..at + width];
        let step = |v: usize, b: &u8| v << 8 | usize::from(*b);
        if form.little {
            bytes.iter().rev().fold(0, step)
        } else {
            bytes.iter().fold(0, step)
        }
    };
    let wide = if big { 8 } else { 4 };
    let mut at = number(&out, if big { 8 } else { 4 }, wide);
    let mut starts = Vec::new();
    let mut links = Vec::new();
    for fields in &chain {
        starts.push(at);
        links.push(at + count_width + entry_width * fields.len());
        at = number(&out, *links.last().unwrap(), wide);
    }
    let mut point = |directory: usize, fields: &[Field], tag: u16, to: usize| {
        let Some(i) = fields.iter().position(|f| f.0 == tag) else {
            return;
        };
        let field = starts[directory] + count_width + entry_width * i + if big { 12 } else { 8 };
        let bytes = if matches!(fields[i].1, 4 | 13) {
            form.long(to as u32)
        } else {
            form.wide(to as u64)
        };
        out[field..field + bytes.len()].copy_from_slice(&bytes);
    };
    // Now and then at a directory already walked.
    let gps_at = if random.below(12) == 0 {
        starts[1]
    } else {
        starts[2]
    };
    let interop_at = if random.below(12) == 0 {
        starts[0]
    } else {
        starts[3]
    };
    point(0, &ifd0, 34_665, starts[1]);
    point(0, &ifd0, 34_853, gps_at);
    point(1, &exif, 40_965, interop_at);
    let next = if linked { starts[4] } else { 0 };
    out[links[0]..links[0] + wide].copy_from_slice(&form.wide(next as u64));
    out
}
