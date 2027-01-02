//! OpenEXR files for the parity tests of what reads them, by the `exr` crate itself: every compression it writes, scan lines
//! and tiles in each order, one level, mips and rips, several parts, samples of every type, windows anywhere.

use std::io::Cursor;

use exr::math::RoundingMode;
use exr::prelude::*;

use crate::random_bits::{Random, EDGES};

/// A float with any bits, or one a picture holds.
pub fn float(random: &mut Random) -> f32 {
    match random.below(5) {
        0 => f32::from_bits(random.next() as u32),
        1 => EDGES[random.below(EDGES.len())],
        _ => random.unit() * 3.0 - 0.5,
    }
}

fn samples(random: &mut Random, kind: usize, count: usize) -> FlatSamples {
    // Runs of one value, for the codings that count them.
    let mut held = (0, 0.0);
    let mut next = |random: &mut Random| {
        if held.0 == 0 {
            held = (1 + random.below(9) * random.below(2), float(random));
        }
        held.0 -= 1;
        held.1
    };
    match kind {
        0 => FlatSamples::F16((0..count).map(|_| f16::from_f32(next(random))).collect()),
        1 => FlatSamples::F32((0..count).map(|_| next(random)).collect()),
        _ => FlatSamples::U32(
            (0..count)
                .map(|_| random.next() as u32 >> random.below(32))
                .collect(),
        ),
    }
}

/// The channels' names of a part, one of which may lack what makes it a picture.
fn names(random: &mut Random) -> Vec<&'static str> {
    match random.below(12) {
        0..=3 => vec!["R", "G", "B", "A"],
        4..=6 => vec!["R", "G", "B"],
        7 => vec!["A", "B", "G", "R", "Z", "diffuse.R"],
        8 => vec!["B", "G", "R", "r", "a"],
        9 => vec!["Y"],
        10 => vec!["R", "G", "A"],
        _ => vec!["left.R", "left.G", "left.B", "R", "G", "B"],
    }
}

pub const COMPRESSIONS: [Compression; 8] = [
    Compression::Uncompressed,
    Compression::RLE,
    Compression::ZIP1,
    Compression::ZIP16,
    Compression::PIZ,
    Compression::PXR24,
    Compression::B44,
    Compression::B44A,
];

pub fn layer(
    random: &mut Random,
    size: (usize, usize),
    compression: Compression,
) -> Layer<AnyChannels<Levels<FlatSamples>>> {
    let (kind, one_kind) = (random.below(3), random.below(3) > 0);
    let blocks = match random.below(3) {
        0 => Blocks::ScanLines,
        _ => Blocks::Tiles(Vec2(1 + random.below(20), 1 + random.below(20))),
    };
    let levels = if blocks == Blocks::ScanLines {
        0
    } else {
        random.below(3)
    };
    let rounding = [RoundingMode::Down, RoundingMode::Up][random.below(2)];
    let channels = names(random).into_iter().map(|name| {
        let kind = if one_kind { kind } else { random.below(3) };
        let of = |random: &mut Random, (w, h): (usize, usize)| samples(random, kind, w * h);
        let halved = |side: usize, level: u32| match rounding {
            RoundingMode::Down => (side >> level).max(1),
            RoundingMode::Up => side.div_ceil(1 << level).max(1),
        };
        let count = |side: usize| match rounding {
            RoundingMode::Down => side.ilog2() + 1,
            RoundingMode::Up => side.next_power_of_two().ilog2() + 1,
        };
        let (w, h) = size;
        let data = match levels {
            0 => Levels::Singular(of(random, size)),
            1 => Levels::Mip {
                rounding_mode: rounding,
                level_data: (0..count(w.max(h)))
                    .map(|k| of(random, (halved(w, k), halved(h, k))))
                    .collect(),
            },
            _ => Levels::Rip {
                rounding_mode: rounding,
                level_data: RipMaps {
                    level_count: Vec2(count(w) as usize, count(h) as usize),
                    map_data: (0..count(h))
                        .flat_map(|y| (0..count(w)).map(move |x| (x, y)))
                        .map(|(x, y)| of(random, (halved(w, x), halved(h, y))))
                        .collect(),
                },
            },
        };
        AnyChannel::new(name, data)
    });
    let channels: SmallVec<[_; 4]> = channels.collect();
    let order = [
        LineOrder::Increasing,
        LineOrder::Decreasing,
        LineOrder::Unspecified,
    ];
    let order = if blocks == Blocks::ScanLines {
        order[random.below(2)]
    } else {
        order[random.below(3)]
    };
    let encoding = Encoding {
        compression,
        blocks,
        line_order: order,
    };
    let mut own = LayerAttributes::default();
    let far = [0, 0, 3, -7, 40_000, 1_073_000_000, -1_073_000_000];
    own.layer_position = Vec2(far[random.below(7)], far[random.below(7)]);
    Layer::new(size, own, encoding, AnyChannels::sort(channels))
}

/// A file of the library's, its first part of `size`.
pub fn file(random: &mut Random, size: (usize, usize), compression: Compression) -> Vec<u8> {
    let parts = 1 + random.below(3) * random.below(2);
    let mut layers: SmallVec<[_; 2]> = SmallVec::new();
    for part in 0..parts {
        let size = if part == 0 {
            size
        } else {
            (1 + random.below(9), 1 + random.below(9))
        };
        let mut layer = layer(random, size, compression);
        if parts > 1 || random.below(2) == 0 {
            let name = ["beauty", "Z pass", "caf\u{e9}"][part.min(2)];
            layer.attributes.layer_name = Text::new_or_none(name);
        }
        layers.push(layer);
    }
    let (w, h) = (
        size.0 + random.below(5),
        size.1.saturating_sub(random.below(4)).max(1),
    );
    let at = [0, 0, 5, -5, 1_073_000_000, -1_073_000_000];
    let window = IntegerBounds::new((at[random.below(6)], at[random.below(6)]), (w, h));
    let mut shared = ImageAttributes::new(window);
    if random.below(2) == 0 {
        let point = |random: &mut Random| Vec2(random.unit(), random.unit());
        shared.chromaticities = Some(attribute::Chromaticities {
            red: point(random),
            green: point(random),
            blue: point(random),
            white: point(random),
        });
    }
    if random.below(3) == 0 {
        shared.pixel_aspect = float(random);
    }
    let image = Image {
        attributes: shared,
        layer_data: layers,
    };
    let mut out = Cursor::new(Vec::new());
    let written = image.write().non_parallel().to_buffered(&mut out);
    // The library writes no pixel of an odd shape.
    written.map_or_else(|_| Vec::new(), |()| out.into_inner())
}
