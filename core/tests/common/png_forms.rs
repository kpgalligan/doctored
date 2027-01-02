//! PNGs in every form the format has, for the tests of what reads one: each colour type and depth, interlaced or not, palettes and
//! tRNS of any size, every filter, the image data in many IDATs, and the chunks around it, sound and not.

use crate::random_bits::Random;

pub const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// The colour types with the depths each may have.
pub const KINDS: [(u8, u8); 15] = [
    (0, 1),
    (0, 2),
    (0, 4),
    (0, 8),
    (0, 16),
    (2, 8),
    (2, 16),
    (3, 1),
    (3, 2),
    (3, 4),
    (3, 8),
    (4, 8),
    (4, 16),
    (6, 8),
    (6, 16),
];

pub fn chunk(kind: &[u8], data: &[u8]) -> Vec<u8> {
    let body = [kind, data].concat();
    let length = (data.len() as u32).to_be_bytes();
    [&length[..], &body, &crc32fast::hash(&body).to_be_bytes()].concat()
}

/// A PNG as its chunks' types and data.
pub type Chunks = Vec<(Vec<u8>, Vec<u8>)>;

pub fn joined(chunks: &Chunks) -> Vec<u8> {
    let chunks = chunks.iter().map(|(kind, data)| chunk(kind, data));
    std::iter::once(SIGNATURE.to_vec())
        .chain(chunks)
        .flatten()
        .collect()
}

/// The chunks of a sound file.
pub fn cut(png: &[u8]) -> Chunks {
    let mut out = Vec::new();
    let mut rest = &png[8.min(png.len())..];
    while let Some((length, more)) = rest.split_first_chunk::<4>() {
        let length = u32::from_be_bytes(*length) as usize;
        if more.len() < length + 8 {
            break;
        }
        out.push((more[..4].to_vec(), more[4..4 + length].to_vec()));
        rest = &more[length + 8..];
    }
    out
}

pub struct Form {
    pub size: (usize, usize),
    pub kind: (u8, u8),
    pub interlaced: bool,
}

impl Form {
    fn bits(&self) -> usize {
        let samples = [1, 0, 3, 1, 2, 0, 4][usize::from(self.kind.0)];
        samples * usize::from(self.kind.1)
    }

    /// The sizes of the pictures whose rows follow one another: the seven passes' or the one.
    fn passes(&self) -> Vec<(usize, usize)> {
        let (w, h) = self.size;
        if !self.interlaced {
            return vec![(w, h)];
        }
        // Where each pass starts and how far it steps, across and down.
        let starts = [
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ];
        let sizes = starts.map(|(x, y, dx, dy)| {
            let count = |size: usize, at: usize, step| size.saturating_sub(at).div_ceil(step);
            (count(w, x, dx), count(h, y, dy))
        });
        sizes.into_iter().filter(|(w, h)| w * h > 0).collect()
    }

    /// Filtered rows of random samples, smooth ones or one value, each row's filter one of `filters`.
    pub fn rows(&self, random: &mut Random, filters: &[u8]) -> Vec<u8> {
        let (flat, style) = (random.next() as u8, random.below(3));
        let mut out = Vec::new();
        for (w, h) in self.passes() {
            for y in 0..h {
                out.push(filters[random.below(filters.len())]);
                let line = (w * self.bits()).div_ceil(8);
                out.extend((0..line).map(|x| match style {
                    0 => random.next() as u8,
                    1 => (x / 3 + y) as u8,
                    _ => flat,
                }));
            }
        }
        out
    }

    pub fn header(&self) -> Vec<u8> {
        let [w, h] = [self.size.0, self.size.1].map(|n| (n as u32).to_be_bytes());
        let (colour, depth) = self.kind;
        let rest = [depth, colour, 0, 0, self.interlaced.into()];
        [&w[..], &h, &rest].concat()
    }
}

/// An EXIF packet of one entry, the orientation.
pub fn exif(orientation: u16) -> Vec<u8> {
    let [a, b] = orientation.to_be_bytes();
    let head = b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01";
    [&head[..], &[a, b, 0, 0, 0, 0, 0, 0]].concat()
}

fn zlib(data: &[u8], level: u8) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(data, level)
}

/// One of the chunks a file may have before its image data.
fn ancillary(random: &mut Random, icc: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let words = |words: &[u32]| words.iter().flat_map(|n| n.to_be_bytes()).collect();
    let text = [&b"XML:com.adobe.xmp\0"[..], b"Comment\0", b"\0", b"k"][random.below(4)];
    let (kind, data): (&[u8], Vec<u8>) = match random.below(16) {
        0 => (b"gAMA", words(&[[45_455, 100_000, 0][random.below(3)]])),
        1 => (
            b"cHRM",
            words(&[
                31_270, 32_900, 64_000, 33_000, 30_000, 60_000, 15_000, 6_000,
            ]),
        ),
        2 => (b"sRGB", vec![random.below(5) as u8]),
        3 | 4 => {
            let name = [&b"ICC"[..], b""][random.below(2)];
            (b"iCCP", [name, &[0, 0], &zlib(icc, 6)].concat())
        }
        5 => (b"pHYs", [words(&[2835, 2835]), vec![1]].concat()),
        6 => (b"tEXt", [text, b"a text"].concat()),
        7 => (b"zTXt", [text, &[0], &zlib(b"a longer text", 9)].concat()),
        8 => {
            let (flag, data) = if random.below(2) == 0 {
                (0, b"<x/>".to_vec())
            } else {
                (1, zlib(b"<x/>", 1))
            };
            (b"iTXt", [text, &[flag, 0, 0, 0], &data].concat())
        }
        9 | 10 => (b"eXIf", exif(1 + random.below(9) as u16)),
        11 => (b"cICP", vec![1, 13, 0, 1]),
        12 => (b"bKGD", vec![0; [1, 2, 6][random.below(3)]]),
        13 => (b"sBIT", vec![8; 1 + random.below(4)]),
        14 => (b"tIME", vec![7, 226, 1, 1, 0, 0, 0]),
        _ => (b"abCd", vec![7; random.below(20)]),
    };
    (kind.to_vec(), data)
}

/// A PNG of `form` whose every other choice is `random`'s. One in a few dozen is not sound. `icc` is the profile it may hold.
pub fn file(random: &mut Random, form: &Form, icc: &[u8]) -> Chunks {
    let (colour, depth) = form.kind;
    let mut out: Chunks = vec![(b"IHDR".to_vec(), form.header())];
    let extra = [0, 0, 1, 2, 5][random.below(5)];
    for _ in 0..extra {
        out.push(ancillary(random, icc));
    }
    let most = 1 << depth.min(8);
    let entries = match (colour, random.below(5)) {
        (3, 0) => 1 + random.below(most),
        (3, _) => most,
        (2 | 6, 0) => 1 + random.below(256),
        _ => 0,
    };
    if entries > 0 {
        let palette = (0..entries * 3).map(|_| random.next() as u8).collect();
        out.push((b"PLTE".to_vec(), palette));
    }
    let alphas = match colour {
        0 => 2,
        2 => 6,
        3 => 1 + random.below(entries),
        _ => 0,
    };
    if alphas > 0 && random.below(3) == 0 {
        let mut data: Vec<u8> = (0..alphas).map(|_| random.next() as u8).collect();
        if colour != 3 && depth < 16 {
            data.iter_mut().step_by(2).for_each(|high| *high = 0);
        }
        out.push((b"tRNS".to_vec(), data));
    }
    let animated = random.below(24) == 0;
    if animated {
        let size = [form.size.0 as u32, form.size.1 as u32, 0, 0];
        let frame = size.iter().flat_map(|n| n.to_be_bytes());
        out.push((b"acTL".to_vec(), vec![0, 0, 0, 1, 0, 0, 0, 0]));
        let control = [0; 4].into_iter().chain(frame).chain([0, 1, 0, 30, 0, 0]);
        out.push((b"fcTL".to_vec(), control.collect()));
    }
    let filters: &[u8] = match random.below(12) {
        0 => &[0],
        1 => &[1],
        2 => &[2],
        3 => &[3],
        4 => &[4],
        5 => &[0, 1, 2, 3, 4, 5],
        _ => &[0, 1, 2, 3, 4],
    };
    let mut rows = form.rows(random, filters);
    match random.below(30) {
        0 => rows.truncate(random.below(rows.len())),
        1 => rows.extend([0; 40]),
        _ => {}
    }
    let data = zlib(&rows, [0, 1, 6, 9][random.below(4)]);
    let pieces = [1, 1, 2, 5, 30][random.below(5)];
    let mut left = &data[..];
    for _ in 1..pieces {
        let (piece, rest) = left.split_at(random.below(left.len() + 1));
        out.push((b"IDAT".to_vec(), piece.to_vec()));
        left = rest;
    }
    out.push((b"IDAT".to_vec(), left.to_vec()));
    if random.below(4) == 0 {
        out.push(ancillary(random, icc));
    }
    out.push((b"IEND".to_vec(), Vec::new()));
    out
}

/// `each` of `per` files of every form; `step` leaves all but one in so many out.
pub fn all(
    random: &mut Random,
    (per, step): (usize, usize),
    icc: &[u8],
    mut each: impl FnMut(&str, Vec<u8>),
) {
    for at in 0..per * 30 {
        let (kind, interlaced) = (KINDS[at % 15], at / 15 % 2 == 1);
        let size = match random.below(8) {
            0 => (1 + random.below(3), 1 + random.below(3)),
            1 => (1 + random.below(900), 1 + random.below(4)),
            _ => (1 + random.below(40), 1 + random.below(30)),
        };
        let form = Form {
            size,
            kind,
            interlaced,
        };
        let made = joined(&file(random, &form, icc));
        if at % step == 0 {
            each(&format!("{at} {kind:?} {interlaced} {size:?}"), made);
        }
    }
}

/// Spoils a file somewhere: its bytes as they lie, so that a checksum fails too, or one of its chunks with the checksums right.
pub fn spoil(random: &mut Random, png: &mut Vec<u8>) {
    if png.is_empty() {
        return;
    }
    for _ in 0..1 + random.below(3) {
        let at = random.below(png.len());
        match random.below(5) {
            0 if random.below(3) == 0 => png.truncate(at.max(1)),
            0 | 1 => png[at] ^= 1 << random.below(8),
            _ => {
                let mut chunks = cut(png);
                if chunks.is_empty() {
                    png[at] = random.next() as u8;
                    continue;
                }
                let n = random.below(chunks.len());
                match random.below(8) {
                    0 => drop(chunks.remove(n)),
                    1 => chunks.insert(n, chunks[random.below(chunks.len())].clone()),
                    2 => chunks[n].0[random.below(4)] ^= 1 << random.below(8),
                    3 => {
                        let to = random.below(chunks.len());
                        chunks.swap(n, to);
                    }
                    4 => {
                        let keep = random.below(chunks[n].1.len() + 1);
                        chunks[n].1.truncate(keep);
                    }
                    // A header more often than its one chunk in so many would be.
                    other => {
                        let data = &mut chunks[if other == 5 { 0 } else { n }].1;
                        if !data.is_empty() {
                            let at = random.below(data.len());
                            data[at] = [0, 1, 0xFF, random.next() as u8][random.below(4)];
                        }
                    }
                }
                *png = joined(&chunks);
            }
        }
    }
}
