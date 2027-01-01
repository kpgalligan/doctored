//! PSD and PSB files of layer records for the parity tests of what reads them (`blood_psd_groups.rs`, `blood_psd_comps.rs`,
//! `blood_psd_spots.rs`): records of every block, mask, divider and nesting, whole or odd, and where a file's lengths and counts lie.

use doctored_core::path_geometry::{Anchor, FillRule, PathShape, Subpath, SubpathOp};

use crate::psd_descriptor_oracle::{self, Descriptor, Item};
use crate::psd_path_records_oracle::encode_vmsk;
use crate::random_bits::Random;

/// Bytes as they are written, and where their lengths and counts are, each with its width.
#[derive(Clone, Default)]
pub struct Written {
    pub bytes: Vec<u8>,
    pub sizes: Vec<(usize, usize)>,
}

impl Written {
    pub fn raw(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    pub fn size(&mut self, width: usize, value: usize) {
        self.sizes.push((self.bytes.len(), width));
        self.raw(&(value as u64).to_be_bytes()[8 - width..]);
    }

    pub fn body(&mut self, bytes: &[u8]) {
        self.size(4, bytes.len());
        self.raw(bytes);
    }

    pub fn append(&mut self, other: &Self) {
        let from = self.bytes.len();
        self.raw(&other.bytes);
        let moved = other.sizes.iter().map(|&(at, width)| (from + at, width));
        self.sizes.extend(moved);
    }
}

/// One layer record: its rectangle, its channels' ids, compressions and data, and its extra data.
#[derive(Clone, Debug)]
pub struct Record {
    pub rect: [i32; 4],
    pub channels: Vec<(i16, u16, Vec<u8>)>,
    pub blend: [u8; 4],
    /// Opacity, clipping, flags and filler.
    pub bytes: [u8; 4],
    pub mask: Vec<u8>,
    pub ranges: Vec<u8>,
    pub pascal: Vec<u8>,
    pub blocks: Vec<([u8; 4], [u8; 4], Vec<u8>)>,
}

impl Record {
    pub fn named(name: &str) -> Self {
        Self {
            rect: [0; 4],
            channels: Vec::new(),
            blend: *b"norm",
            bytes: [255, 0, 8, 0],
            mask: Vec::new(),
            ranges: Vec::new(),
            pascal: name.as_bytes().to_vec(),
            blocks: Vec::new(),
        }
    }

    pub fn with(mut self, key: &[u8; 4], body: Vec<u8>) -> Self {
        self.blocks.push((*b"8BIM", *key, body));
        self
    }

    pub fn divider(self, kind: u32) -> Self {
        self.with(b"lsct", kind.to_be_bytes().to_vec())
    }
}

/// The layer information of `records` in their stored order, the bottom one first, `large` as a PSB has it.
pub fn info(records: &[Record], large: bool) -> Written {
    let mut info = Written::default();
    info.size(2, records.len());
    for r in records {
        for side in r.rect {
            info.raw(&side.to_be_bytes());
        }
        info.size(2, r.channels.len());
        for (id, _, data) in &r.channels {
            info.raw(&id.to_be_bytes());
            info.size(if large { 8 } else { 4 }, data.len() + 2);
        }
        info.raw(b"8BIM");
        info.raw(&r.blend);
        info.raw(&r.bytes);
        let mut extra = Written::default();
        extra.body(&r.mask);
        extra.body(&r.ranges);
        extra.size(1, r.pascal.len());
        extra.raw(&r.pascal);
        extra.raw(&[0; 3][..(4 - (r.pascal.len() + 1) % 4) % 4]);
        for (signature, key, body) in &r.blocks {
            extra.raw(signature);
            extra.raw(key);
            extra.body(body);
            if key == b"luni" && body.len() >= 4 {
                extra.sizes.push((extra.bytes.len() - body.len(), 4));
            }
        }
        info.size(4, extra.bytes.len());
        info.append(&extra);
    }
    for (_, compression, data) in records.iter().flat_map(|r| &r.channels) {
        info.size(2, usize::from(*compression));
        info.raw(data);
    }
    if !info.bytes.len().is_multiple_of(2) {
        info.raw(&[0]);
    }
    info
}

/// What a file is beside its records.
#[derive(Clone, Debug)]
pub struct File {
    pub large: bool,
    pub canvas: (u32, u32),
    pub depth: u16,
    pub color: u16,
    pub channels: u16,
    /// The records' count is negative: the first saved channel is the merged alpha.
    pub merged: bool,
    pub resources: Vec<u8>,
    pub composite: Vec<u8>,
}

impl File {
    pub fn of(&self, records: &[Record]) -> Vec<u8> {
        let mut info = info(records, self.large).bytes;
        if self.merged {
            let count = -(records.len() as i16);
            info[..2].copy_from_slice(&count.to_be_bytes());
        }
        let wide = |out: &mut Vec<u8>, v: usize| {
            let bytes = (v as u64).to_be_bytes();
            out.extend_from_slice(&bytes[if self.large { 0 } else { 4 }..]);
        };
        let mut out = b"8BPS\0".to_vec();
        out.push(if self.large { 2 } else { 1 });
        out.extend([0; 6]);
        out.extend(self.channels.to_be_bytes());
        out.extend(self.canvas.1.to_be_bytes());
        out.extend(self.canvas.0.to_be_bytes());
        out.extend(self.depth.to_be_bytes());
        out.extend(self.color.to_be_bytes());
        out.extend([0; 4]);
        out.extend((self.resources.len() as u32).to_be_bytes());
        out.extend_from_slice(&self.resources);
        let mut section = Vec::new();
        if self.depth == 8 {
            wide(&mut section, info.len());
            section.extend_from_slice(&info);
            section.extend([0; 4]);
        } else {
            wide(&mut section, 0);
            section.extend([0; 4]);
            section.extend(b"8BIM");
            section.extend(if self.depth == 16 { b"Lr16" } else { b"Lr32" });
            wide(&mut section, info.len());
            section.extend_from_slice(&info);
            section.resize(section.len().next_multiple_of(4), 0);
        }
        wide(&mut out, section.len());
        out.extend(section);
        out.extend_from_slice(&self.composite);
        out
    }
}

/// An image resource.
pub fn resource(id: u16, name: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = b"8BIM".to_vec();
    out.extend(id.to_be_bytes());
    out.push(name.len() as u8);
    out.extend_from_slice(name);
    if name.len().is_multiple_of(2) {
        out.push(0);
    }
    out.extend((body.len() as u32).to_be_bytes());
    out.extend_from_slice(body);
    if !body.len().is_multiple_of(2) {
        out.push(0);
    }
    out
}

pub fn some_bytes(random: &mut Random, most: usize) -> Vec<u8> {
    let len = random.below(most + 1);
    (0..len).map(|_| random.next() as u8).collect()
}

pub const BLENDS: [&[u8; 4]; 28] = [
    b"pass", b"norm", b"diss", b"dark", b"mul ", b"idiv", b"lbrn", b"dkCl", b"lite", b"scrn",
    b"div ", b"lddg", b"lgCl", b"over", b"sLit", b"hLit", b"vLit", b"lLit", b"pLit", b"hMix",
    b"diff", b"smud", b"fsub", b"fdiv", b"hue ", b"sat ", b"colr", b"lum ",
];

pub const OPS: [SubpathOp; 4] = [
    SubpathOp::Unite,
    SubpathOp::Subtract,
    SubpathOp::Intersect,
    SubpathOp::Exclude,
];

/// A shape on `canvas`: up to four subpaths, mostly of two anchors or more, with operations one time in two.
pub fn shape(random: &mut Random, canvas: (u32, u32)) -> PathShape {
    let coordinate = |random: &mut Random, side: u32| match random.below(40) {
        0 => 127.9 * f64::from(side),
        1 => -127.9 * f64::from(side),
        _ => (f64::from(random.unit()) * 1.5 - 0.25) * f64::from(side),
    };
    let point = |random: &mut Random| [coordinate(random, canvas.0), coordinate(random, canvas.1)];
    let subpaths: Vec<Subpath> = (0..random.below(5))
        .map(|_| Subpath {
            anchors: (0..if random.below(5) == 0 {
                1
            } else {
                2 + random.below(3)
            })
                .map(|_| Anchor {
                    point: point(random),
                    handle_in: point(random),
                    handle_out: point(random),
                    smooth: random.below(2) == 0,
                })
                .collect(),
            closed: random.below(3) != 0,
        })
        .collect();
    let one = OPS[random.below(4)];
    let ops = match random.below(6) {
        0 => Some(vec![one; subpaths.len()]),
        1 | 2 => Some(subpaths.iter().map(|_| OPS[random.below(4)]).collect()),
        _ => None,
    };
    let even_odd = ops.is_none() && random.below(3) == 0;
    PathShape {
        subpaths,
        fill_rule: if even_odd {
            FillRule::EvenOdd
        } else {
            FillRule::NonZero
        },
        ops,
    }
}

/// A `vmsk` body, or one spoilt a little: a word, an initial fill, a flag or a length that is off.
pub fn vmsk(random: &mut Random, canvas: (u32, u32)) -> Vec<u8> {
    let flags = [0, 0, 0, 1, 2, 4, 6][random.below(7)];
    let mut body = encode_vmsk(&shape(random, canvas), canvas, flags).unwrap_or_default();
    let records = body.len().saturating_sub(8) / 26;
    if records > 0 {
        let at = 8 + 26 * random.below(records);
        match random.below(14) {
            0 => body[8 + 26 + 3] = 1,
            1 => body[at + 5] = random.below(6) as u8,
            2 => body[at + 1] = random.below(10) as u8,
            3 => body[at + 3] = random.below(4) as u8,
            4 => body[3] = random.below(5) as u8,
            5 => body.truncate(2 * random.below(body.len() / 2)),
            _ => {}
        }
    }
    body
}

fn stroke(random: &mut Random) -> Vec<u8> {
    let item = match random.below(4) {
        0 => Item::Bool(true),
        1 => Item::Long(1),
        _ => Item::Bool(false),
    };
    let key: &[u8] = if random.below(6) == 0 {
        b"other"
    } else {
        b"strokeEnabled"
    };
    let mut body = psd_descriptor_oracle::write(&Descriptor {
        class: b"strokeStyle".to_vec(),
        items: vec![(key.to_vec(), item)],
    });
    if random.below(8) == 0 {
        body.truncate(random.below(body.len()));
    }
    even(body)
}

pub fn even(mut body: Vec<u8>) -> Vec<u8> {
    body.resize(body.len().next_multiple_of(2), 0);
    body
}

const KEYS: [&[u8; 4]; 34] = [
    b"SoCo", b"GdFl", b"PtFl", b"brit", b"levl", b"CgEd", b"lfx2", b"lfxs", b"lmfx", b"iOpa",
    b"knko", b"infx", b"clbl", b"lspf", b"fxrp", b"lclr", b"luni", b"vsms", b"lmgm", b"vmgm",
    b"vstk", b"vscg", b"vogk", b"TySh", b"SoLd", b"shmd", b"lrFX", b"lnk2", b"lyid", b"lnsr",
    b"nvrt", b"hue2", b"tsly", b"cinf",
];

fn block(random: &mut Random, key: &[u8; 4]) -> Vec<u8> {
    const POINTS: [f64; 8] = [
        0.0,
        2.5,
        -3.5,
        1e300,
        -3e9,
        f64::NAN,
        f64::INFINITY,
        0.499_999_999_9,
    ];
    match key {
        b"vstk" => stroke(random),
        b"lclr" => {
            let code = [0, 1, 7, 8, 255][random.below(5)];
            vec![
                random.below(30).saturating_sub(28) as u8,
                code,
                0,
                0,
                0,
                0,
                0,
                0,
            ]
        }
        b"fxrp" => {
            let (x, y) = (POINTS[random.below(8)], POINTS[random.below(8)]);
            let mut body = [x.to_be_bytes(), y.to_be_bytes()].concat();
            body.truncate([16, 16, 16, 8, 14][random.below(5)]);
            body
        }
        b"luni" => {
            let units: Vec<u16> = (0..random.below(6))
                .map(|_| 65 + random.below(40) as u16)
                .collect();
            let mut body = ((units.len() + random.below(30) / 29) as u32)
                .to_be_bytes()
                .to_vec();
            body.extend(units.iter().flat_map(|u| u.to_be_bytes()));
            body.resize(body.len() + 2 * random.below(2), 0);
            body
        }
        b"lspf" => vec![
            random.below(2) as u8,
            0,
            0,
            [0, 1, 2, 4, 8, 13][random.below(6)],
        ],
        b"iOpa" | b"knko" | b"infx" => {
            vec![
                [0, 1, 2, 128, 255][random.below(5)],
                random.below(9) as u8 / 8,
                0,
                0,
            ]
        }
        _ => even(some_bytes(random, 11)),
    }
}

/// A mask body and the channels beside it, as a file's own has them or not.
fn mask(random: &mut Random, r: &mut Record) {
    let mut body = Vec::new();
    for side in [[1, 1, 4, 5], [0; 4], [0, 0, 2, 2], [3, 3, 1, 1]][random.below(4)] {
        body.extend(i32::to_be_bytes(side));
    }
    body.extend([
        [0, 255, 255, 7][random.below(4)],
        [0, 1, 2, 3, 8, 9, 10, 16][random.below(8)],
        0,
        0,
    ]);
    match random.below(8) {
        0 => body.extend([2, 255, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 4, 0, 0]),
        1 => body = some_bytes(random, 40),
        2 => body.clear(),
        _ => {}
    }
    if body.len() == 36 || random.below(20) == 0 {
        body.resize(36, 0);
        r.channels
            .push((-3, random.below(5) as u16, some_bytes(random, 6)));
    }
    if random.below(8) != 0 {
        let word = [0, 1, 2, 3, 3, 0, 1, 4][random.below(8)];
        r.channels.push((-2, word, some_bytes(random, 6)));
    }
    r.mask = body;
}

/// A record of a file of colour mode `color`, with blocks of any kind. One in `odd` has something that refuses it.
pub fn record(random: &mut Random, canvas: (u32, u32), color: u16, odd: usize) -> Record {
    let mut r = Record::named(["", "a", "abc", "Layer 1", "Layer 12345"][random.below(5)]);
    r.blend = *BLENDS[random.below(28)];
    r.bytes = [
        random.next() as u8,
        [0, 0, 1, 255][random.below(4)],
        [8, 0, 2, 10, 24, 26, 25, 9][random.below(8)],
        random.below(2) as u8,
    ];
    if random.below(4) != 0 {
        let (top, left) = (random.below(9) as i32 - 4, random.below(9) as i32 - 4);
        r.rect = [
            top,
            left,
            top + 1 + random.below(3) as i32,
            left + 1 + random.below(3) as i32,
        ];
    }
    let planes: i16 = [0, 1, 0, 3, 4, 0, 0, 0, 1, 3][usize::from(color)];
    for id in -1..planes {
        if random.below(12) == 0 {
            continue;
        }
        r.channels
            .push((id, random.below(4) as u16, some_bytes(random, 5)));
    }
    if random.below(3) == 0 {
        mask(random, &mut r);
    }
    if random.below(3) == 0 {
        r.ranges = [0, 0, 255, 255].repeat(random.below(11));
        if random.below(2) == 0 && !r.ranges.is_empty() {
            let at = random.below(r.ranges.len());
            r.ranges[at] = random.next() as u8;
        }
    }
    for _ in 0..random.below(6) {
        let key = KEYS[random.below(KEYS.len())];
        let body = block(random, key);
        r = r.with(key, body);
    }
    if random.below(3) == 0 {
        let body = even(vmsk(random, canvas));
        let at = random.below(r.blocks.len() + 1);
        r.blocks.insert(at, (*b"8BIM", *b"vmsk", body));
    }
    if odd > 0 && random.below(odd) == 0 {
        spoil_record(random, &mut r);
    }
    r
}

/// One thing of a record made what the walk refuses, or nearly.
fn spoil_record(random: &mut Random, r: &mut Record) {
    match random.below(15) {
        13 => r.blocks.extend([
            (*b"8BIM", *b"lsct", vec![0; 4]),
            (*b"8BIM", *b"lsct", vec![0; 4]),
        ]),
        0 => r.channels.push((3 + random.below(2) as i16, 0, vec![0])),
        1 => r.channels.push((-1, 0, vec![0])),
        2 => r.channels.extend((0..55).map(|_| (9, 0, Vec::new()))),
        3 => r.blocks.push((*b"8BIM", *b"abcd", vec![1])),
        4 => r.blocks.push((*b"8BIX", *b"abcd", vec![])),
        5 => r.blocks.push((*b"8B64", *b"abcd", vec![1, 2])),
        6 => r.blocks.push((*b"8BIM", *b"lsdk", vec![0; 4])),
        7 => r
            .blocks
            .push((*b"8BIM", *b"lsct", vec![0; 2 * random.below(10)])),
        8 => r
            .blocks
            .push((*b"8BIM", *b"lsct", vec![0, 0, 0, random.below(6) as u8])),
        9 => r.blend = [random.next() as u8, b' ', 0xC3, 0x1F],
        10 => r
            .channels
            .iter_mut()
            .for_each(|c| c.1 = 4 + random.below(3) as u16),
        11 => r.rect = [0, 0, random.below(3) as i32, 30_001],
        12 => r.rect = [-2, i32::MIN, i32::MAX, 9],
        _ => r.blocks.push((*b"8BIM", *b"Lr16", vec![])),
    }
}

/// A folder's record: open or closed, its `lsct` of each form.
pub fn folder(random: &mut Random, mut r: Record) -> Record {
    let mut body = (1 + random.below(2) as u32).to_be_bytes().to_vec();
    if random.below(3) != 0 {
        body.extend(if random.below(40) == 0 {
            b"8BIX"
        } else {
            b"8BIM"
        });
        body.extend(BLENDS[random.below(28)]);
        if random.below(2) == 0 {
            body.extend((random.below(3) as u32).to_be_bytes());
        }
    }
    r.blocks.retain(|(_, key, _)| key != b"lsct");
    if random.below(2) == 0 {
        r.rect = [0; 4];
        r.channels.retain(|(id, _, _)| *id < -1);
    }
    let at = random.below(r.blocks.len() + 1);
    r.blocks.insert(at, (*b"8BIM", *b"lsct", body));
    r
}

/// Records in their stored order, the folders' closing dividers first: nested as deep as `deepest`, and out of balance one time in `odd`.
pub fn records(
    random: &mut Random,
    canvas: (u32, u32),
    color: u16,
    (deepest, odd): (usize, usize),
) -> Vec<Record> {
    let (mut out, mut open) = (Vec::new(), 0);
    for _ in 0..random.below(9) {
        match random.below(6) {
            0 | 1 if open < deepest => {
                let mut r = Record::named("</Layer group>").divider(3);
                if random.below(12) == 0 {
                    r = record(random, canvas, color, 0).divider(3);
                }
                out.push(r);
                open += 1;
            }
            2 if open > 0 => {
                let r = record(random, canvas, color, 0);
                let mut r = folder(random, r);
                if odd > 0 && random.below(odd) == 0 {
                    r.blend = [random.next() as u8, b' ', 0xC3, 0x1F];
                    r.blocks
                        .iter_mut()
                        .filter(|b| &b.1 == b"lsct")
                        .for_each(|b| b.2.truncate(4));
                }
                out.push(r);
                open -= 1;
            }
            _ => out.push(record(random, canvas, color, odd)),
        }
    }
    for _ in 0..open {
        let r = record(random, canvas, color, 0);
        out.push(folder(random, r));
    }
    if odd > 0 && random.below(odd) == 0 && !out.is_empty() {
        let at = random.below(out.len());
        if random.below(2) == 0 {
            out.remove(at);
        } else {
            let again = out[at].clone();
            out.insert(at, again);
        }
    }
    out
}
