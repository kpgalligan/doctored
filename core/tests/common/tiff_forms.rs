//! TIFF files in every form a reader of the core may meet (`blood_codec_tiff.rs`): orders, widths, chunks, planes, compressions, predictors,
//! sample depths and types, and what the samples are of.

use crate::random_bits::Random;
use crate::tiff_inputs::Form;

/// What the samples are: PhotometricInterpretation, samples a pixel, ExtraSamples, bits and SampleFormat.
pub type Kind = (u16, u16, &'static [u16], u16, u16);

/// Everything some open takes, and as much that none does.
pub const KINDS: [Kind; 41] = [
    (1, 1, &[], 1, 1),
    (0, 1, &[], 1, 1),
    (1, 1, &[], 2, 1),
    (1, 1, &[], 4, 1),
    (1, 1, &[], 8, 1),
    (0, 1, &[], 8, 1),
    (1, 1, &[], 12, 1),
    (1, 1, &[], 16, 1),
    (1, 1, &[], 32, 1),
    (1, 1, &[], 64, 1),
    (1, 1, &[], 8, 2),
    (1, 1, &[], 16, 2),
    (1, 1, &[], 32, 2),
    (1, 1, &[], 16, 3),
    (1, 1, &[], 32, 3),
    (1, 1, &[], 64, 3),
    (1, 1, &[], 24, 3),
    (1, 2, &[1], 8, 1),
    (1, 2, &[2], 16, 1),
    (1, 2, &[1], 32, 3),
    (1, 2, &[], 16, 1),
    (2, 3, &[], 8, 1),
    (2, 3, &[], 16, 1),
    (2, 3, &[], 32, 3),
    (2, 4, &[2], 8, 1),
    (2, 4, &[1], 16, 1),
    (2, 4, &[2], 16, 3),
    (2, 4, &[0], 16, 1),
    (2, 5, &[2, 0], 8, 1),
    (3, 1, &[], 4, 1),
    (3, 1, &[], 8, 1),
    (3, 2, &[2], 8, 1),
    (5, 4, &[], 8, 1),
    (5, 4, &[], 16, 1),
    (5, 5, &[1], 8, 1),
    (5, 6, &[2, 0], 16, 1),
    (5, 4, &[], 4, 1),
    (6, 3, &[], 8, 1),
    (8, 3, &[], 8, 1),
    (9, 4, &[2], 16, 1),
    (32844, 1, &[], 16, 1),
];

/// None, Fax 4, LZW, JPEG, Deflate under both its numbers, PackBits, and one nobody reads.
pub const COMPRESSIONS: [u16; 8] = [1, 4, 5, 7, 8, 32946, 32773, 50001];

/// How the samples lie in the file.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub form: Form,
    pub compression: u16,
    pub predictor: u16,
    pub planar: bool,
    pub tiled: bool,
}

/// LZW with no string of more than one byte: a clear code in time for every code to have 9 bits.
fn lzw(bytes: &[u8]) -> Vec<u8> {
    let mut codes = Vec::new();
    for run in bytes.chunks(250) {
        codes.push(256u16);
        codes.extend(run.iter().map(|b| u16::from(*b)));
    }
    codes.push(257);
    let (mut out, mut held, mut bits) = (Vec::new(), 0u32, 0);
    for code in codes {
        held = held << 9 | u32::from(code);
        bits += 9;
        while bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    out.push((held << (8 - bits)) as u8);
    out
}

fn packbits(bytes: &[u8]) -> Vec<u8> {
    bytes
        .chunks(128)
        .flat_map(|run| std::iter::once(run.len() as u8 - 1).chain(run.iter().copied()))
        .collect()
}

fn jpeg(bytes: &[u8], width: u32, height: u32, samples: u16) -> Vec<u8> {
    let colour = match samples {
        1 => image::ExtendedColorType::L8,
        3 => image::ExtendedColorType::Rgb8,
        _ => return bytes.to_vec(),
    };
    let mut out = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90);
    image::ImageEncoder::write_image(encoder, bytes, width, height, colour).unwrap();
    out
}

/// A file of `w` by `h`, its strips of `rows` rows or its tiles of 16 by 16, and some tags beside the image's own.
pub fn file(
    random: &mut Random,
    kind: Kind,
    lay: Layout,
    (w, h, rows): (u32, u32, u32),
) -> Vec<u8> {
    let (photometric, samples, extras, bits, format) = kind;
    let Layout { form, .. } = lay;
    let (cw, ch) = if lay.tiled { (16, 16) } else { (w, rows) };
    let (planes, in_chunk) = if lay.planar {
        (samples, 1)
    } else {
        (1, samples)
    };
    let line = (cw as usize * usize::from(bits) * usize::from(in_chunk)).div_ceil(8);
    let chunks = w.div_ceil(cw) * h.div_ceil(ch);
    let (mut data, mut offsets, mut counts) = (Vec::new(), Vec::new(), Vec::new());
    for chunk in 0..chunks * u32::from(planes) {
        let down = chunk % chunks;
        let tall = if lay.tiled { ch } else { ch.min(h - down * ch) };
        let raw: Vec<u8> = (0..line * tall as usize)
            .map(|i| match random.below(5) {
                0 => random.next() as u8,
                _ => (i % 64) as u8,
            })
            .collect();
        let stored = match lay.compression {
            5 => lzw(&raw),
            7 if bits == 8 => jpeg(&raw, cw, tall, in_chunk),
            8 | 32946 => {
                doctored_core::blood::probe_codecs::deflate(&raw, 6, doctored_codecs::ZLIB)
            }
            32773 => packbits(&raw),
            _ => raw,
        };
        offsets.push(16 + data.len() as u32);
        counts.push(stored.len() as u32);
        data.extend(stored);
    }
    data.resize(data.len().next_multiple_of(2), 0);
    let per = |v: u16| vec![v; usize::from(samples)];
    let mut fields = vec![
        form.longs(256, &[w]),
        form.longs(257, &[h]),
        form.shorts(258, &per(bits)),
        form.shorts(259, &[lay.compression]),
        form.shorts(262, &[photometric]),
        form.shorts(277, &[samples]),
        (305, 2, 9, b"Doctored\0".to_vec()),
        form.shorts(339, &per(format)),
        form.shorts(284, &[1 + u16::from(lay.planar)]),
        (282, 5, 1, [form.long(300), form.long(1)].concat()),
        form.longs(50000, &[1, 70_000, u32::MAX]),
    ];
    if lay.predictor != 1 {
        fields.push(form.shorts(317, &[lay.predictor]));
    }
    if !extras.is_empty() {
        fields.push(form.shorts(338, extras));
    }
    if photometric == 3 {
        let map: Vec<u16> = (0..3usize << bits).map(|i| (i * 257) as u16).collect();
        fields.push(form.shorts(320, &map));
    }
    let chunk = if lay.tiled { [324, 325] } else { [273, 279] };
    if lay.tiled {
        fields.push(form.longs(322, &[cw]));
        fields.push(form.longs(323, &[ch]));
    } else {
        fields.push(form.longs(278, &[rows]));
    }
    if form.big && random.below(2) == 0 {
        let wide = offsets.iter().flat_map(|o| form.wide(u64::from(*o)));
        fields.push((chunk[0], 16, offsets.len() as u64, wide.collect()));
    } else {
        fields.push(form.longs(chunk[0], &offsets));
    }
    fields.push(form.longs(chunk[1], &counts));
    if random.below(2) == 0 {
        let profile: Vec<u8> = (0..random.below(40)).map(|i| i as u8 * 3).collect();
        fields.push((
            34675,
            [7, 1, 3][random.below(3)],
            profile.len() as u64,
            profile,
        ));
    }
    fields.sort_by_key(|field| field.0);
    let mut directories = vec![fields];
    if random.below(4) == 0 {
        directories.push(directories[0].clone());
        directories[1][0] = form.longs(256, &[w.min(3)]);
    }
    form.file(&data, &directories)
}

/// Every kind under every layout, `take` of every `of` of them.
pub fn all(random: &mut Random, take: usize, of: usize, mut each: impl FnMut(&str, Vec<u8>)) {
    let mut at = 0;
    for kind in KINDS {
        for compression in COMPRESSIONS {
            for bits in 0..48 {
                at += 1;
                let lay = Layout {
                    form: Form {
                        little: bits & 1 != 0,
                        big: bits & 2 != 0,
                    },
                    planar: bits & 4 != 0,
                    tiled: bits & 8 != 0,
                    predictor: 1 + bits / 16,
                    compression,
                };
                let size = (
                    1 + random.below(40) as u32,
                    1 + random.below(24) as u32,
                    1 + random.below(9) as u32,
                );
                if at % of == take {
                    each(
                        &format!("{kind:?} {lay:?} {size:?}"),
                        file(random, kind, lay, size),
                    );
                }
            }
        }
    }
}
