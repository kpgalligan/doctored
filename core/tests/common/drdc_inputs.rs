//! Byte native files of every version and with every table that stands without a source, valid ones and spoilt, and the larger tables
//! by themselves (`blood_drdc_read.rs`, `blood_drdc_readers.rs`).

use std::io::Cursor;
use std::sync::Arc;

use doctored_core::blood::probe_drdc_read::{tag_refusal, Fallback, Offered, Placed, Rect};
use doctored_core::icc::IccProfile;
use doctored_core::style::LayerStyle;
use doctored_core::warp::{WarpField, WarpFilter};
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};

use crate::native_inputs::Table;
use crate::random_bits::{Random, EDGES};
use crate::warp_field_oracle as field;

/// Whether a stored style says anything.
pub fn style_kept(json: &str) -> bool {
    LayerStyle::from_json_lenient(json).is_ok_and(|style| !style.is_identity())
}

/// Whether a layer's meta is a generated tag.
pub fn is_tag(meta: &str) -> bool {
    tag_refusal(meta).is_none()
}

pub const TAG: &str = r#"{"type":"generated","version":1,"feature":"generative_fill","provider":"gemini","model":"gemini-nano-banana-2.1","prompt":"a red boat"}"#;

pub fn one_in(random: &mut Random, n: usize) -> bool {
    random.below(n) == 0
}

/// One of `values`.
pub fn any<T: Copy>(random: &mut Random, values: &[T]) -> T {
    values[random.below(values.len())]
}

impl Table {
    pub fn f32(&mut self, value: f32) {
        self.u32(value.to_bits());
    }
    pub fn f64(&mut self, value: f64) {
        self.u64(value.to_bits());
    }
    pub fn i32(&mut self, value: i32) {
        self.u32(value as u32);
    }
    /// A slot that may be absent.
    fn opt(&mut self, value: Option<&[u8]>) {
        self.u8(value.is_some().into());
        if let Some(bytes) = value {
            self.slot(bytes);
        }
    }
    /// A table's tag, its schema and its count.
    fn head(&mut self, tag: &[u8; 4], count: usize) {
        self.raw(tag);
        self.u32(1);
        self.u32(count as u32);
    }
    /// The bytes of `other`, its numbers with them.
    pub fn append(&mut self, other: &Table) {
        let at = self.bytes.len();
        self.raw(&other.bytes);
        self.numbers
            .extend(other.numbers.iter().map(|&(from, wide)| (at + from, wide)));
    }
}

/// A picture of `channels` bytes a pixel.
pub fn png(random: &mut Random, (w, h): (u32, u32), channels: u32) -> Vec<u8> {
    let kind = match channels {
        4 => ExtendedColorType::Rgba8,
        3 => ExtendedColorType::Rgb8,
        _ => ExtendedColorType::L8,
    };
    let pixels: Vec<u8> = (0..w * h * channels)
        .map(|_| any(random, &[0, 255, 90]))
        .collect();
    let mut out = Vec::new();
    PngEncoder::new(Cursor::new(&mut out))
        .write_image(&pixels, w, h, kind)
        .unwrap();
    out
}

fn number(random: &mut Random) -> f32 {
    match random.below(3) {
        0 => any(random, &EDGES),
        1 => f32::from_bits(random.next() as u32),
        _ => random.unit(),
    }
}

fn place(random: &mut Random) -> i32 {
    match random.below(12) {
        0 => any(random, &[i32::MIN, i32::MAX, -1]),
        _ => random.below(9) as i32 - 4,
    }
}

fn text(random: &mut Random) -> Vec<u8> {
    let held = [
        "a layer",
        "",
        "é層🖌",
        r#"{"type":"note"}"#,
        "\0",
        r#"{"fill_opacity":0.5}"#,
    ];
    match random.below(8) {
        0 => vec![0xFF, b'a', 0xC3, 0x28, 0xE5, 0xB1],
        _ => any(random, &held).as_bytes().to_vec(),
    }
}

const STYLES: [&str; 4] = [r#"{"fill_opacity":0.5}"#, "{}", "no style", ""];

/// A layer as a file of any version may have it.
#[derive(Clone)]
struct Layer {
    size: (u32, u32),
    offset: (i32, i32),
    group: bool,
    depth: u16,
    mask: Option<(u32, u32)>,
    mask_offset: (i32, i32),
    linked: bool,
    outside: u8,
    meta: Option<Vec<u8>>,
    generated: bool,
}

/// A whole file with the words of `words` it can have at `version`. It opens, unless what its tables name is not there.
pub fn file(random: &mut Random, version: u32, words: &[u32]) -> Table {
    let has = |word: u32| words.contains(&word);
    let ids = has(45);
    let canvas = (1 + random.below(5) as u32, 1 + random.below(5) as u32);
    let mut layers = layers(random, version, canvas);
    let mut warp = None;
    if has(53) && ids {
        // The first layer shows what the field makes of its original.
        let (table, fallbacks) = loop {
            let made = warps(random, 1, 1);
            // What lies outside a mask is another table's to say.
            let outside = made.1[0].and_then(|(_, mask)| mask).map(|mask| mask.2);
            if outside != Some(255) || has(28) {
                break made;
            }
        };
        let (pixels, mask) = fallbacks[0].unwrap();
        let first = &mut layers[0];
        if first.depth == 0 && version >= 10 {
            first.group = false;
            first.meta = None;
            if let Some((at, size)) = pixels {
                (first.offset, first.size) = (at, size);
            }
            first.mask = mask.map(|((at, size), linked, outside)| {
                (first.mask_offset, first.linked, first.outside) = (at, linked, outside);
                size
            });
        }
        warp = Some(table);
    }
    let pictured = (has(92) && ids && version >= 10).then(|| {
        let (table, offered) = variations(random, 1, false);
        let (raster, _, _) = offered[0].unwrap();
        let first = &mut layers[0];
        if warp.is_none() && first.depth == 0 {
            first.group = false;
            (first.size, first.mask, first.mask_offset) = (raster, Some(raster), (0, 0));
            first.outside = 0;
            first.generated = true;
        }
        table
    });
    let mut out = Table::default();
    out.raw(any(random, &[b"DRDC", b"DRDC", b"RZDC"]));
    for &word in words {
        if ids || matches!(word, 43 | 41 | 38 | 28) {
            out.u32(word);
        }
    }
    out.u32(version);
    out.u32(canvas.0);
    out.u32(canvas.1);
    out.u32(layers.len() as u32);
    if version >= 4 {
        out.f32(number(random));
        out.f32(number(random));
    }
    for layer in &layers {
        put_layer(random, &mut out, version, canvas, layer);
    }
    let channels = random.below(3);
    if version >= 5 {
        out.u32(channels as u32);
        for _ in 0..channels {
            out.slot(&text(random));
            out.raw(&random.next().to_le_bytes()[..3]);
            out.f32(number(random));
            out.u8(any(random, &[0, 1, 9]));
            out.slot(&png(random, canvas, 1));
        }
    }
    if version >= 6 {
        out.f32(number(random));
        out.f32(any(random, &[72.0, 300.0, 0.0, 30_001.0]));
        let profile = IccProfile::srgb();
        let profile = any(random, &[&profile.bytes()[..], b"no profile"]);
        out.opt(one_in(random, 12).then_some(profile));
        for _ in 0..3 {
            let packet = text(random);
            out.opt(one_in(random, 3).then_some(&packet));
        }
    }
    if version >= 8 {
        let side = f64::from(canvas.0);
        let edges = [
            0.0,
            -0.0,
            side,
            side + 1.0,
            -3.5,
            f64::NAN,
            1.000_04,
            1.000_06,
        ];
        for _ in 0..2 {
            out.f64(any(random, &edges));
        }
        let count = random.below(4);
        out.u32(count as u32);
        for _ in 0..count {
            out.u8(random.below(2) as u8);
            out.f64(any(random, &edges));
        }
    }
    if has(28) {
        let masked: Vec<_> = (0..layers.len())
            .filter(|&i| layers[i].mask.is_some() && layers[i].outside == 255)
            .collect();
        let none = [0];
        let listed = if masked.is_empty() {
            &none[..]
        } else {
            &masked
        };
        out.head(b"MOUT", listed.len());
        listed.iter().for_each(|&i| out.u32(i as u32));
    }
    if has(38) {
        out.head(b"EVAL", 1);
    }
    if has(41) {
        out.head(b"LLBL", layers.len());
        for i in 0..layers.len() as u32 {
            out.u32(i);
            out.u32(1 + random.below(7) as u32);
        }
    }
    if has(43) {
        out.append(&comps(random, layers.len(), ids));
    }
    if ids {
        out.append(&warp.unwrap_or_default());
        let counts = (layers.len(), channels);
        put_tables(random, &mut out, words, canvas, counts, pictured);
    }
    out
}

fn layers(random: &mut Random, version: u32, canvas: (u32, u32)) -> Vec<Layer> {
    let count = 1 + random.below(4);
    let mut layers: Vec<Layer> = Vec::new();
    for _ in 0..count {
        let size = (1 + random.below(4) as u32, 1 + random.below(4) as u32);
        let offset = (place(random), place(random));
        layers.push(Layer {
            size,
            offset,
            group: false,
            depth: 0,
            mask: one_in(random, 2).then_some(match version {
                10.. => (1 + random.below(4) as u32, 1 + random.below(4) as u32),
                _ => size,
            }),
            mask_offset: (place(random), place(random)),
            linked: one_in(random, 2),
            outside: any(random, &[0, 255]),
            meta: one_in(random, 2).then(|| text(random)),
            generated: false,
        });
    }
    if version >= 7 && one_in(random, 2) {
        // Everything so far goes into a group, now and then into one more.
        for _ in 0..1 + random.below(2) {
            layers.iter_mut().for_each(|l| l.depth += 1);
            let mut group = layers[0].clone();
            group.group = true;
            group.depth = 0;
            group.size = (1, 1);
            group.mask = group
                .mask
                .map(|own| if version >= 10 { own } else { canvas });
            layers.push(group);
        }
    }
    layers
}

fn put_layer(
    random: &mut Random,
    out: &mut Table,
    version: u32,
    canvas: (u32, u32),
    layer: &Layer,
) {
    out.slot(&text(random));
    out.i32(layer.offset.0);
    out.i32(layer.offset.1);
    out.f32(number(random));
    out.u32(any(random, &[0, 1, 26, 27, 28, 29, u32::MAX]));
    out.u8(any(random, &[0, 1, 2]));
    let channels = if one_in(random, 10) { 3 } else { 4 };
    out.slot(&png(random, layer.size, channels));
    if version >= 2 {
        let mask = layer.mask.map(|size| match (version, layer.group) {
            (10.., _) => size,
            (_, true) => canvas,
            _ => layer.size,
        });
        out.u8(mask.is_some().into());
        out.u8(random.below(2) as u8);
        if let Some((w, h)) = mask {
            out.u32(w * h);
            if version >= 10 {
                out.u32(w);
                out.u32(h);
            }
            let samples: Vec<_> = (0..w * h).map(|_| random.next() as u8).collect();
            out.raw(&samples);
        }
        match layer.generated {
            true => out.opt(Some(TAG.as_bytes())),
            false => out.opt(layer.meta.as_deref()),
        }
    }
    if version >= 3 {
        out.u8(random.below(2) as u8);
    }
    if version >= 4 {
        let style = any(random, &STYLES);
        out.opt(one_in(random, 3).then_some(style.as_bytes()));
    }
    if version >= 7 {
        out.u32(any(random, &[0, 7, 8, u32::MAX]));
        out.u32(random.below(3) as u32);
        out.numbers.push((out.bytes.len(), 2));
        out.raw(&layer.depth.to_le_bytes());
        out.u8(layer.group.into());
        out.u8(random.below(2) as u8);
    }
    if version >= 10 && layer.mask.is_some() {
        out.i32(layer.mask_offset.0);
        out.i32(layer.mask_offset.1);
        out.u8(layer.linked.into());
        out.f32(any(random, &[1.0, 0.0, -0.0, 0.25]));
        out.f32(any(random, &[0.0, 1000.0, 2.5, 1e-9]));
    }
}

/// The tables after the comps, in the file's order, each for its word; `counts` are the layers' and the channels'.
fn put_tables(
    random: &mut Random,
    out: &mut Table,
    words: &[u32],
    canvas: (u32, u32),
    counts: (usize, usize),
    pictured: Option<Table>,
) {
    let has = |word: u32| words.contains(&word);
    let (layers, channels) = counts;
    if has(59) {
        out.head(b"CSMP", 2);
        for _ in 0..2 {
            out.u32(random.below(7) as u32);
            out.u32(canvas.1 - 1);
            out.u8(any(random, &[1, 3, 5]));
        }
    }
    if has(74) {
        out.append(&paths(random, 0, 1));
    }
    out.append(&pictured.unwrap_or_default());
    if has(91) {
        out.head(b"LREF", 1);
        out.u32(random.below(layers) as u32);
        out.i32(1 + place(random).max(0));
        out.i32(place(random));
    }
    if has(112) {
        out.head(b"SPOT", 1);
        out.u32(channels.saturating_sub(1) as u32);
        [53.25, -0.0, 127.0].into_iter().for_each(|v| out.f64(v));
        out.u8(random.below(101) as u8);
    }
    if has(113) {
        out.head(b"LBKG", random.below(layers));
        out.u32(1 + random.below(2) as u32);
    }
    out.head(b"LIDS", layers);
    (0..layers as u64).for_each(|i| out.u64(7 + 3 * i));
}

// --------------------------------------------------------- the larger tables --

/// A table of comps, of the schema that goes with a file with or without identities.
pub fn comps(random: &mut Random, records: usize, ids: bool) -> Table {
    let schema = if ids && !one_in(random, 3) { 2 } else { 1 };
    let comp = |random: &mut Random, n: usize| {
        let mut entries: Vec<String> = Vec::new();
        for i in 0..records.min(1 + random.below(4)) {
            let address = match (schema, random.below(5)) {
                (1, 0) => r#""layer":null,"#.into(),
                (1, _) => format!(r#""layer":{i},"#),
                (_, 0) => String::new(),
                (_, 1) => r#""id":0,"#.into(),
                _ => format!(r#""id":{},"#, 7 + 3 * i),
            };
            let more = any(
                random,
                &[
                    "",
                    r#","visible":true,"offset":[3,-4]"#,
                    r#","opacity":0.5,"blend":3"#,
                    r#","opacity":1,"blend":99,"style":"{}""#,
                ],
            );
            entries.push(format!(r#"{{{address}"name":"layer {i} é"{more}}}"#));
        }
        let captures = any(
            random,
            &[[true, false, false], [true; 3], [false, false, true]],
        );
        let [visibility, position, appearance] = captures;
        format!(
            r#"{{"name":"comp {n}","comment":"as it was","captures":{{"visibility":{visibility},"position":{position},"appearance":{appearance}}},"entries":[{}]}}"#,
            entries.join(",")
        )
    };
    let listed: Vec<_> = (0..1 + random.below(3)).map(|n| comp(random, n)).collect();
    let json = format!(r#"{{"schema":{schema},"comps":[{}]}}"#, listed.join(","));
    let mut out = Table::default();
    out.raw(b"LCMP");
    out.u32(schema);
    out.slot(json.as_bytes());
    out
}

fn shape(random: &mut Random) -> String {
    let anchors = any(
        random,
        &[
            "[1,2],[3.5,-4]",
            r#"{"x":1,"y":2,"in":[0,1],"smooth":true}"#,
        ],
    );
    let subpath = format!(r#"{{"anchors":[{anchors}],"closed":true}}"#);
    let subpaths = match random.below(3) {
        0 => String::new(),
        1 => subpath,
        _ => format!("{subpath},{subpath}"),
    };
    format!(r#""fill_rule":"evenodd","subpaths":[{subpaths}]"#)
}

/// A table of paths with vector masks of the first `masks` layers at `sample_bytes` a sample.
pub fn paths(random: &mut Random, masks: usize, sample_bytes: usize) -> Table {
    let listed: Vec<_> = (0..(1 - masks.min(1)) + random.below(3))
        .map(|n| format!(r#"{{"name":"path {n}","kind":"saved",{}}}"#, shape(random)))
        .collect();
    let mut planes: Vec<(u32, u32)> = Vec::new();
    let mut records = Vec::new();
    for layer in 0..masks {
        let raster = match random.below(3) {
            0 => "null".to_string(),
            kind => {
                let plane = match kind {
                    1 => "null".into(),
                    _ => {
                        planes.push((1 + random.below(3) as u32, 1 + random.below(3) as u32));
                        format!("P{}", planes.len() - 1)
                    }
                };
                let (x, y) = (place(random), place(random));
                let feather = any(random, &[0.0, 2.5, 1000.0]);
                format!(
                    r#"{{"plane":{plane},"x":{x},"y":{y},"linked":true,"density":0.5,"feather":{feather},"outside":255,"enabled":false}}"#
                )
            }
        };
        records.push(format!(
            r#"{{"layer":{layer},"enabled":true,"linked":false,"raster":{raster},{}}}"#,
            shape(random)
        ));
    }
    let mut json = format!(
        r#"{{"paths":[{}],"vector_masks":[{}]}}"#,
        listed.join(","),
        records.join(",")
    );
    // The planes are named in some order, and seldom one twice.
    let turn = random.below(4);
    for i in 0..planes.len() {
        let named = match (turn, i) {
            (0, 1) if one_in(random, 4) => 0,
            (0, _) => i,
            _ => (i + turn) % planes.len(),
        };
        json = json.replace(&format!("P{i}"), &named.to_string());
    }
    let mut out = Table::default();
    out.raw(b"PATH");
    out.u32(1);
    out.slot(json.as_bytes());
    out.u32(planes.len() as u32);
    for (w, h) in planes {
        out.u32(w);
        out.u32(h);
        let samples: Vec<_> = (0..(w * h) as usize * sample_bytes)
            .map(|_| random.next() as u8)
            .collect();
        out.raw(&samples);
    }
    out
}

/// A table of pictures for the first `entries` layers, and what the layers offer, one more than it lists.
pub fn variations(random: &mut Random, entries: usize, ink: bool) -> (Table, Vec<Option<Offered>>) {
    let mut out = Table::default();
    out.head(b"GVAR", entries);
    let mut offered = Vec::new();
    for layer in 0..entries as u32 {
        let raster = (2 + random.below(4) as u32, 2 + random.below(4) as u32);
        out.u32(layer);
        let within = [0, 1, raster.0 - 1, raster.1 - 1];
        for word in [raster.0, raster.1]
            .into_iter()
            .chain([0, 0, raster.0, raster.1])
            .chain(within)
            .chain([64, 2048])
        {
            out.u32(word);
        }
        out.u8(if ink { any(random, &[1, 2]) } else { 0 });
        let items = 1 + random.below(3);
        out.u32(random.below(items) as u32);
        out.u32(items as u32);
        for _ in 0..items {
            let size = (1 + random.below(3) as u32, 1 + random.below(3) as u32);
            out.u32(size.0);
            out.u32(size.1);
            out.slot(TAG.as_bytes());
            out.slot(&png(random, size, 4));
        }
        offered.push(Some((raster, true, Some((raster, (0, 0))))));
    }
    offered.push(None);
    (out, offered)
}

/// A field that moves something, and may be one over `rect`.
fn lattice(random: &mut Random, rect: Rect) -> WarpField {
    let (columns, rows) = (2 + random.below(3) as u32, 2 + random.below(3) as u32);
    loop {
        let most = any(random, &[1.0, 4.0]);
        let all = [3.0 * f64::from(random.unit()), -2.0];
        let displacements = (0..columns * rows)
            .map(|_| match random.below(3) {
                0 => all,
                _ => [0, 1].map(|i| all[i] + most * f64::from(random.unit()) - most / 2.0),
            })
            .collect();
        let held = WarpField {
            columns,
            rows,
            displacements: Arc::new(displacements),
            filter: any(random, &[WarpFilter::Bilinear, WarpFilter::Bicubic]),
        };
        if field::bounds(&held, rect).is_ok() && !field::identity(&held) {
            return held;
        }
    }
}

fn placed((x, y, w, h): Rect) -> Placed {
    ((x, y), (w, h))
}

/// A table of warps of the first `entries` layers at `sample_bytes` a sample, and what the layers show.
pub fn warps(
    random: &mut Random,
    entries: usize,
    sample_bytes: u64,
) -> (Table, Vec<Option<Fallback>>) {
    let mut out = Table::default();
    out.head(b"WARP", entries);
    let mut fallbacks = Vec::new();
    for layer in 0..entries as u32 {
        let rect = |random: &mut Random| {
            let side = |random: &mut Random| 3 + random.below(6) as u32;
            (
                place(random) % 50,
                place(random) % 50,
                side(random),
                side(random),
            )
        };
        let source = rect(random);
        let held = lattice(random, source);
        let of_mask = one_in(random, 3);
        // A linked mask rides with the pixels, and so lies where the field takes it too.
        let linked = !of_mask && one_in(random, 2);
        let outside = any(random, &[0, 255]);
        out.u32(layer);
        out.u8(of_mask.into());
        out.u8((held.filter == WarpFilter::Bicubic).into());
        out.u8(linked.into());
        out.u8(outside);
        out.u32(held.columns);
        out.u32(held.rows);
        held.displacements
            .iter()
            .flatten()
            .for_each(|&v| out.f64(v));
        for (here, channels) in [(!of_mask, 4), (of_mask || linked, 1)] {
            out.u8(here.into());
            if here {
                out.i32(source.0);
                out.i32(source.1);
                out.u32(source.2);
                out.u32(source.3);
                let length = u64::from(source.2 * source.3) * channels * sample_bytes;
                out.u64(length);
                let samples: Vec<_> = (0..length).map(|_| random.next() as u8).collect();
                out.raw(&samples);
            }
        }
        let shown = placed(field::bounds(&held, source).unwrap());
        let mask = (of_mask || linked).then_some((shown, linked, outside));
        fallbacks.push(Some(((!of_mask).then_some(shown), mask)));
    }
    (out, fallbacks)
}

// ------------------------------------------------------------------- spoiling --

/// The numbers a reader branches at.
pub const NUMBERS: [u32; 30] = [
    0,
    1,
    2,
    3,
    4,
    9,
    10,
    11,
    16,
    17,
    24,
    25,
    64,
    65,
    128,
    129,
    255,
    256,
    257,
    1024,
    1025,
    65_536,
    65_537,
    1 << 24,
    (1 << 24) + 1,
    80 << 20,
    1 << 30,
    (1 << 30) + 1,
    i32::MAX as u32,
    u32::MAX,
];

/// Spoils a table: a number made another, a byte, or some bytes put in or taken out.
pub fn spoil(random: &mut Random, table: &Table) -> Vec<u8> {
    let mut bytes = table.bytes.clone();
    for _ in 0..1 + random.below(2) {
        let at = random.below(bytes.len());
        match random.below(10) {
            0 => bytes[at] = random.next() as u8,
            1 => bytes[at] ^= 1 << random.below(8),
            2 => {
                let end = (at + 1 + random.below(6)).min(bytes.len());
                bytes.drain(at..end);
            }
            3 => {
                bytes.splice(at..at, random.next().to_le_bytes());
            }
            kind => {
                let (from, wide) = any(random, &table.numbers);
                let value = match (wide, kind) {
                    (8, 4) => {
                        let edges = [f64::NAN, f64::INFINITY, 30_000.0, 30_000.1, -0.0, 0.0, 2.5];
                        any(random, &edges).to_bits()
                    }
                    (8, 5) => random.next(),
                    (8, _) => u64::from(any(random, &NUMBERS)),
                    (_, 4) => u64::from(any(random, &EDGES).to_bits()),
                    (_, 5) => random.next() >> random.below(64),
                    _ => u64::from(any(random, &NUMBERS)),
                };
                if let Some(field) = bytes.get_mut(from..from + wide) {
                    field.copy_from_slice(&value.to_le_bytes()[..wide]);
                }
            }
        }
        if bytes.is_empty() {
            bytes.push(0);
        }
    }
    bytes
}
