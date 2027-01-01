//! TIFF files for the parity tests of what reads one (`blood_tiff_files.rs`): a builder of whole files in either order and
//! either form, and the ways a file is spoilt.

use crate::random_bits::Random;

/// A tag, its type, its count and its value's bytes, as they lie in the file.
pub type Field = (u16, u16, u64, Vec<u8>);

/// How a file lays its numbers.
#[derive(Clone, Copy, Debug)]
pub struct Form {
    pub little: bool,
    /// BigTIFF.
    pub big: bool,
}

impl Form {
    pub fn short(self, v: u16) -> Vec<u8> {
        self.laid(&v.to_be_bytes())
    }

    pub fn long(self, v: u32) -> Vec<u8> {
        self.laid(&v.to_be_bytes())
    }

    /// An offset or a count of the form's own width.
    pub fn wide(self, v: u64) -> Vec<u8> {
        if self.big {
            self.laid(&v.to_be_bytes())
        } else {
            self.long(v as u32)
        }
    }

    fn laid(self, bytes: &[u8]) -> Vec<u8> {
        let mut out = bytes.to_vec();
        if self.little {
            out.reverse();
        }
        out
    }

    pub fn shorts(self, tag: u16, values: &[u16]) -> Field {
        let bytes = values.iter().flat_map(|&v| self.short(v)).collect();
        (tag, 3, values.len() as u64, bytes)
    }

    pub fn longs(self, tag: u16, values: &[u32]) -> Field {
        let bytes = values.iter().flat_map(|&v| self.long(v)).collect();
        (tag, 4, values.len() as u64, bytes)
    }

    /// A chain of directories, each one's fields, over `data`, which starts at byte 16.
    pub fn file(self, data: &[u8], directories: &[Vec<Field>]) -> Vec<u8> {
        let inline = if self.big { 8 } else { 4 };
        let mut out = if self.little { *b"II" } else { *b"MM" }.to_vec();
        out.extend(self.short(if self.big { 43 } else { 42 }));
        if self.big {
            out.extend(self.short(8));
            out.extend(self.short(0));
        }
        let mut link = out.len();
        out.extend(self.wide(0));
        out.resize(16, 0);
        out.extend_from_slice(data);
        for fields in directories {
            let mut laid = Vec::new();
            for (tag, kind, count, value) in fields {
                let mut field = value.clone();
                if value.len() > inline {
                    field = self.wide(out.len() as u64);
                    out.extend_from_slice(value);
                    out.resize(out.len().next_multiple_of(2), 0);
                }
                field.resize(inline, 0);
                laid.extend(self.short(*tag));
                laid.extend(self.short(*kind));
                laid.extend(self.wide(*count));
                laid.extend(field);
            }
            let at = self.wide(out.len() as u64);
            out[link..link + at.len()].copy_from_slice(&at);
            if self.big {
                out.extend(self.wide(fields.len() as u64));
            } else {
                out.extend(self.short(fields.len() as u16));
            }
            out.extend(laid);
            link = out.len();
            out.extend(self.wide(0));
        }
        out
    }
}

/// Either order, either width.
pub const FORMS: [Form; 4] = [
    Form {
        little: true,
        big: false,
    },
    Form {
        little: false,
        big: false,
    },
    Form {
        little: true,
        big: true,
    },
    Form {
        little: false,
        big: true,
    },
];

/// Photoshop's layer block: each entry's signature, key and body.
pub fn layer_block(entries: &[(&[u8; 4], &[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut out = b"Adobe Photoshop Document Data Block\0".to_vec();
    for (signature, key, body) in entries {
        let little = *signature == b"MIB8";
        let turned = |code: &[u8; 4]| {
            let mut code = *code;
            if little {
                code.reverse();
            }
            code
        };
        out.extend_from_slice(*signature);
        out.extend(turned(key));
        let length = body.len() as u32;
        out.extend(if little {
            length.to_le_bytes()
        } else {
            length.to_be_bytes()
        });
        out.extend_from_slice(body);
        out.resize(out.len() + (body.len().wrapping_neg() & 3), 0);
    }
    out
}

fn pick<T: Copy>(random: &mut Random, from: &[T]) -> T {
    from[random.below(from.len())]
}

/// Where samples behind the directories start: past every file's own.
const BEHIND: u32 = 6000;

/// A directory of an image some reader of the core takes, or nearly.
pub fn directory(random: &mut Random, form: Form) -> Vec<Field> {
    let model = pick(random, &[2u16, 2, 5, 5, 1, 0, 8, 9, 3]);
    let colours: u16 = match model {
        5 => 4,
        2 | 8 | 9 => 3,
        _ => 1,
    };
    let samples = colours + pick(random, &[0, 0, 1, 1, 2, 3]);
    let depth = pick(random, &[1u16, 8, 8, 8, 16, 16, 32]);
    let (width, height) = (1 + random.below(20) as u32, 1 + random.below(20) as u32);
    let mut fields = vec![
        form.longs(256, &[width]),
        form.longs(257, &[height]),
        form.shorts(262, &[model]),
        form.shorts(277, &[samples]),
        form.shorts(258, &vec![depth; samples.into()]),
        form.shorts(259, &[pick(random, &[1, 1, 5, 8, 32773, 7])]),
    ];
    let row = (u32::from(samples) * width * u32::from(depth)).div_ceil(8);
    // The samples before the directories, or behind them.
    let base = pick(random, &[16u32, BEHIND]);
    if random.below(4) > 0 {
        let rows = 1 + random.below(height as usize + 2) as u32;
        let strips = height.div_ceil(rows);
        let at: Vec<u32> = (0..strips).map(|i| base + i * rows * row).collect();
        fields.push(if random.below(2) == 0 {
            form.longs(273, &at)
        } else {
            form.shorts(273, &at.iter().map(|&v| v as u16).collect::<Vec<_>>())
        });
        fields.push(form.longs(279, &vec![rows * row; strips as usize]));
        fields.push(form.longs(278, &[rows]));
    } else {
        let tile = pick(random, &[(16, 16), (7, 5), (64, 64), (0, 16)]);
        let count = if tile.0 == 0 {
            1
        } else {
            width.div_ceil(tile.0) * height.div_ceil(tile.1)
        };
        fields.push(form.longs(322, &[tile.0]));
        fields.push(form.longs(323, &[tile.1]));
        let at: Vec<u32> = (0..count).map(|i| base + i * 40).collect();
        fields.push(form.longs(324, &at));
    }
    let mut maybe = |random: &mut Random, field: Field| {
        if random.below(3) == 0 {
            fields.push(field);
        }
    };
    let format = if depth == 32 { 3 } else { 1 };
    maybe(random, form.shorts(339, &vec![format; samples.into()]));
    maybe(
        random,
        form.shorts(339, &[1, 2, 2, 1][..usize::from(samples).min(4)]),
    );
    let extras = pick(random, &[[0u16, 0], [1, 0], [2, 0], [2, 1]]);
    let extras = &extras[..1 + random.below(2)];
    maybe(random, form.shorts(338, extras));
    let small = pick(random, &[1u16, 2, 3]);
    maybe(random, form.shorts(284, &[small]));
    maybe(random, form.shorts(332, &[small]));
    maybe(random, form.shorts(266, &[small]));
    maybe(random, form.shorts(274, &[small]));
    let subfile = random.below(6) as u32;
    maybe(random, form.longs(254, &[subfile]));
    maybe(random, form.shorts(255, &[small]));
    maybe(random, form.longs(34665, &[8]));
    let icc = vec![random.below(3) as u8; 5 + random.below(9)];
    maybe(random, (34675, 7, icc.len() as u64, icc));
    maybe(random, (34377, 1, 9, vec![4; 9]));
    let ratio = [
        form.long(random.below(4000) as u32),
        form.long(random.below(20) as u32),
    ]
    .concat();
    maybe(random, (282, 5, 1, ratio.clone()));
    maybe(random, (283, 5, 1, ratio));
    if form.big {
        maybe(random, (256, 16, 1, form.wide(u64::from(width))));
    }
    if random.below(3) > 0 {
        let signature = if form.little != (random.below(8) == 0) {
            b"MIB8"
        } else {
            b"8BIM"
        };
        let key = match depth {
            16 => b"Lr16",
            32 => b"Lr32",
            _ => b"Layr",
        };
        let count = [random.below(2) as u8, 0];
        let body = [&count[..], &vec![7; random.below(9)]].concat();
        let mut entries = vec![(signature, key, body)];
        if random.below(2) == 0 {
            entries.insert(0, (signature, b"Patt", vec![1; random.below(7)]));
        }
        let block = layer_block(&entries);
        fields.push((
            37724,
            pick(random, &[7, 7, 1, 2]),
            block.len() as u64,
            block,
        ));
    }
    fields.sort_by_key(|field| field.0);
    fields
}

/// A whole file of up to four images.
pub fn file(random: &mut Random) -> Vec<u8> {
    let form = Form {
        little: random.below(2) == 0,
        big: random.below(5) == 0,
    };
    let data: Vec<u8> = (0..random.below(600))
        .map(|_| random.next() as u8)
        .collect();
    let first = directory(random, form);
    let mut directories = vec![first.clone()];
    for _ in 0..random.below(4) {
        directories.push(if random.below(2) == 0 {
            first.clone()
        } else {
            directory(random, form)
        });
    }
    let mut out = form.file(&data, &directories);
    // Samples behind the directories, all that they need or fewer.
    if random.below(2) == 0 {
        out.resize(BEHIND as usize + random.below(2000), 5);
    }
    out
}

/// Numbers where a width, a sign or a limit turns.
const EDGES: [u64; 22] = [
    0,
    1,
    2,
    3,
    4,
    5,
    7,
    8,
    9,
    16,
    0x7F,
    0xFF,
    0x100,
    1000,
    1001,
    4096,
    4097,
    0x7FFF_FFFF,
    0xFFFF_FFFC,
    0xFFFF_FFFF,
    0xFFFF_FFFF_FFFF_FFF8,
    u64::MAX,
];

/// Spoils a file in a few places: a byte, a number of 2, 4 or 8 bytes at an edge or pointing near the file's end, a piece
/// copied over another, a cut or a tail.
pub fn spoil(random: &mut Random, bytes: &mut Vec<u8>) {
    for _ in 0..1 + random.below(3) {
        let len = bytes.len();
        if len < 9 {
            return;
        }
        let at = random.below(len - 8);
        match random.below(12) {
            0 | 1 => bytes[at] = random.next() as u8,
            2 => bytes[at] ^= 1 << random.below(8),
            3..=8 => {
                let v = match random.below(3) {
                    0 => (len + random.below(9)).saturating_sub(random.below(40)) as u64,
                    1 => random.below(len) as u64,
                    _ => EDGES[random.below(EDGES.len())],
                };
                let width = [2, 4, 4, 8][random.below(4)];
                let mut laid = v.to_le_bytes()[..width].to_vec();
                if random.below(2) == 0 {
                    laid.reverse();
                }
                let at = if random.below(3) == 0 { at } else { at & !1 };
                bytes[at..at + width].copy_from_slice(&laid);
            }
            9 => {
                let from = random.below(len - 8);
                let piece = bytes[from..from + 8].to_vec();
                bytes[at..at + 8].copy_from_slice(&piece);
            }
            10 => bytes.truncate(random.below(len)),
            _ => bytes.extend(std::iter::repeat_n(0, random.below(20))),
        }
    }
}

/// `fields` with each of `tags` in turn as no 16-bit number, or as one that is stored in an odd way: past the width, in another type, a
/// list, none, and a list whose last is past the width.
pub fn awkward(form: Form, fields: &[Field], tags: &[u16], mut each: impl FnMut(Vec<Field>)) {
    for &tag in tags {
        let of = |kind, count, value: Vec<u8>| (tag, kind, count, value);
        for field in [
            form.longs(tag, &[1]),
            form.longs(tag, &[65_536 + 1]),
            form.longs(tag, &[u32::MAX]),
            form.longs(tag, &[1, 1, 65_536 + 1]),
            form.shorts(tag, &[1, 1]),
            of(1, 1, vec![1]),
            of(2, 2, vec![b'1', 0]),
            of(3, 0, Vec::new()),
            of(3, 9, vec![0; 3]),
            of(5, 1, [form.long(1), form.long(1)].concat()),
            of(8, 1, form.short(0xFFFF)),
            of(11, 1, 1f32.to_be_bytes().to_vec()),
        ] {
            let mut changed = fields.to_vec();
            changed.retain(|f| f.0 != tag);
            changed.push(field);
            changed.sort_by_key(|f| f.0);
            each(changed);
        }
    }
}
