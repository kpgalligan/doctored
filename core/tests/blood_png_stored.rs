//! A stored PNG behind a short IDAT length: Blood's recognition of it, the mending of a flat one, the stored size
//! and the walk of full blocks (`blood/png_rows8_read.blood`, `blood/precision_png.blood`) against the Rust they replaced.

use doctored_core::blood::probe_files as live;

use crate::kernel_parity::same_run;
use crate::png_rows8_read_oracle::{self as read8, StoredBlocks};
use crate::random_bits::Random;

const BLOCK: usize = 65_535;
/// Where the IDAT of a PNG with no other chunk before it starts, and where its first block does.
const IDAT: usize = 33;
const STREAM: usize = IDAT + 8 + 2;

fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let body = [&kind[..], data].concat();
    let length = (data.len() as u32).to_be_bytes();
    [&length[..], &body, &crc32fast::hash(&body).to_be_bytes()].concat()
}

/// A stored PNG of random samples with `between` before its IDAT, sound, or with that length one block short.
fn stored(
    random: &mut Random,
    (w, h, channels): (usize, usize, usize),
    between: &[u8],
    short: bool,
) -> Vec<u8> {
    let row = channels * w + 1;
    let mut rows: Vec<u8> = (0..row * h).map(|_| random.next() as u8).collect();
    rows.iter_mut().step_by(row).for_each(|filter| *filter = 0);
    let mut stream = vec![0x78, 0x01];
    let count = rows.len().div_ceil(BLOCK);
    for (i, block) in rows.chunks(BLOCK).enumerate() {
        let length = block.len() as u16;
        stream.push(u8::from(i + 1 == count));
        stream.extend(length.to_le_bytes());
        stream.extend((!length).to_le_bytes());
        stream.extend(block);
    }
    // The checksum is the chunk's CRC to keep, not this walk's to read.
    stream.extend([1, 2, 3, 4]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let [w, h] = [w, h].map(|v| (v as u32).to_be_bytes());
    let colour = if channels == 4 { 6 } else { 0 };
    png.extend(chunk(
        b"IHDR",
        &[&w[..], &h, &[8, colour, 0, 0, 0]].concat(),
    ));
    png.extend(between);
    let at = png.len();
    png.extend(chunk(b"IDAT", &stream));
    if short {
        let length = (stream.len() - BLOCK) as u32;
        png[at..at + 4].copy_from_slice(&length.to_be_bytes());
    }
    png.extend(chunk(b"IEND", &[]));
    png
}

/// What both make of `png`: its form, and the file mended. Every poll of both is compared and may stop them.
fn same(random: &mut Random, png: &[u8], case: &str) -> (u32, bool) {
    let mut form = 0;
    for channels in [4, 1] {
        let told = same_run(
            random,
            &format!("{case}, {channels} channels"),
            |control| live::writer_form(png, channels, control),
            |job| Ok(read8::writer_form(png, channels, job)?.map_or(0, |form| form as u32 + 1)),
        );
        form = form.max(told.expect("bytes read"));
    }
    let mended = same_run(
        random,
        &format!("{case}, mended"),
        |control| live::mended(png, control),
        |job| {
            let mut png = png.to_vec();
            read8::mend_flat_png(&mut png, job).map(|()| png)
        },
    );
    (form, mended.expect("bytes read") != png)
}

/// Filtered rows of one to four whole blocks.
const WHOLE: [(usize, usize, usize); 8] = [
    (321, 51, 4),
    (64, 255, 4),
    (1, 13_107, 4),
    (254, 257, 1),
    (4, 13_107, 1),
    (321, 102, 4),
    (64, 765, 4),
    (254, 1028, 1),
];

#[test]
fn a_short_length_is_told_and_mended_the_same() {
    let mut random = Random(5230);
    let words = [chunk(b"tEXt", b"a\0b"), chunk(b"pHYs", &[0; 9])].concat();
    for size in WHOLE {
        let rgba = size.2 == 4;
        let png = stored(&mut random, size, &[], true);
        let case = format!("{size:?}");
        assert_eq!(same(&mut random, &png, &case), (2, rgba), "{case}");
        let png = stored(&mut random, size, &[], false);
        assert_eq!(same(&mut random, &png, &case), (1, false), "{case}, sound");
        // Behind other chunks only a flat file is the writer's.
        let png = stored(&mut random, size, &words, true);
        assert_eq!(same(&mut random, &png, &case), (0, rgba), "{case}, flat");
    }
    for size in [(320, 51, 4), (321, 50, 4), (254, 256, 1), (1, 1, 4)] {
        let png = stored(&mut random, size, &[], false);
        let case = format!("{size:?}, no whole blocks");
        assert_eq!(same(&mut random, &png, &case), (1, false), "{case}");
    }
}

#[test]
fn a_near_miss_is_refused_the_same() {
    let mut random = Random(5231);
    let words = chunk(b"tEXt", b"words");
    let mut told = [0; 3];
    let mut mended = 0;
    for round in 0..9000 {
        let size = WHOLE[random.below(WHOLE.len())];
        let flat = random.below(3) == 0;
        let between: &[u8] = if flat { &words } else { &[] };
        let mut png = stored(&mut random, size, between, true);
        let start = STREAM + between.len();
        let row = size.2 * size.0 + 1;
        let blocks = row * size.1 / BLOCK;
        let last = start + (blocks - 1) * (BLOCK + 5);
        let end = png.len();
        // One byte of a part the recognition reads, or the whole of a number.
        let at = match random.below(9) {
            0 => random.below(start),
            1 => start + random.below(blocks) * (BLOCK + 5) + random.below(5),
            2 => {
                let filter = random.below(size.1) * row;
                start + filter + (filter / BLOCK + 1) * 5
            }
            3 => last + 5 + random.below(12),
            4 => end - 1 - random.below(20),
            5 => random.below(end),
            6 => {
                // A CRC that holds where the short length puts it: a sound chunk, and not this damage.
                let crc = crc32fast::hash(&png[start - 6..last + 9]);
                png[last + 9..last + 13].copy_from_slice(&crc.to_be_bytes());
                let whole = crc32fast::hash(&png[start - 6..end - 16]);
                png[end - 16..end - 12].copy_from_slice(&whole.to_be_bytes());
                end
            }
            7 => {
                png.truncate(end - 1 - random.below(30));
                end
            }
            _ => {
                png.extend([0; 12]);
                end
            }
        };
        if at < end {
            png[at] = match random.below(3) {
                0 => png[at],
                1 => png[at] ^ (1 << random.below(8)),
                _ => random.next() as u8,
            };
        }
        let (form, is) = same(&mut random, &png, &format!("{round}: {size:?}, byte {at}"));
        told[form as usize] += 1;
        mended += u32::from(is);
    }
    assert!(
        told[0] > 1000 && told[2] > 1000 && mended > 500,
        "{told:?}, {mended}"
    );
}

#[test]
fn a_headers_numbers_never_wrap() {
    // Rows whose product passes 2^64, and ones that fill whole blocks by wrapping.
    let mut random = Random(5232);
    let ends = [
        0,
        1,
        2,
        3,
        51,
        255,
        65_535,
        1 << 30,
        1 << 31,
        u32::MAX - 1,
        u32::MAX,
    ];
    for w in ends {
        for h in ends {
            for channels in [4, 1] {
                let mut png = stored(&mut random, (64, 255, channels), &[], channels == 4);
                png[16..20].copy_from_slice(&w.to_be_bytes());
                png[20..24].copy_from_slice(&h.to_be_bytes());
                same(&mut random, &png, &format!("{w} × {h}"));
            }
        }
    }
}

#[test]
fn a_stored_size_is_the_same() {
    let mut random = Random(5233);
    let around =
        |at: u64| (0..40).flat_map(move |by| [at.saturating_sub(by), at.saturating_add(by)]);
    let blocks = (0..300).flat_map(|n| around(n * BLOCK as u64));
    let overflow = (u64::MAX / 65_540) * BLOCK as u64;
    let sizes = blocks.chain(around(u64::MAX)).chain(around(overflow));
    let any = (0..200_000).map(|_| random.next() >> random.below(64));
    let mut none = 0;
    for raw in sizes.chain(any) {
        let want = read8::stored_zlib_bytes(raw);
        assert_eq!(live::stored_zlib_bytes(raw), want, "{raw}");
        none += u32::from(want.is_none());
    }
    assert!(none > 40, "{none}");
}

#[test]
fn rows_come_out_of_full_blocks_the_same() {
    let mut random = Random(5234);
    for round in 0..400 {
        let blocks = 1 + random.below(4);
        // The last block cut now and then, so that a read fails.
        let cut = if round % 4 == 0 {
            random.below(BLOCK)
        } else {
            0
        };
        let held = blocks * (BLOCK + 5) - cut;
        let bytes: Vec<u8> = (0..held).map(|_| random.next() as u8).collect();
        let most = [3, 1285, BLOCK - 1, BLOCK, BLOCK + 1, 3 * BLOCK][random.below(6)];
        let mut left = blocks * BLOCK;
        let mut lengths = Vec::new();
        while left > 0 {
            let row = (1 + random.below(most)).min(left);
            lengths.push(row);
            left -= row;
        }
        let mut whole = StoredBlocks {
            input: &bytes[..],
            left: 0,
        };
        let read = |&length: &usize| {
            let mut row = vec![0; length];
            whole.fill(&mut row).map(|()| row)
        };
        let want: std::io::Result<Vec<_>> = lengths.iter().map(read).collect();
        let got = live::stored_rows(&bytes, &lengths);
        let said = |made: std::io::Result<Vec<Vec<u8>>>| made.map_err(|e| e.to_string());
        assert!(said(got) == said(want), "round {round}");
    }
}
