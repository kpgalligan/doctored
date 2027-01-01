//! Typed native files of every version, mode and depth with any of their words, each holding what its words claim
//! (`blood_typed_read.rs`). The words are found from what the file holds, as a writer's are, so a file here is one that opens but where
//! a mode or a depth has no such thing.

use std::io::Cursor;
use std::sync::OnceLock;

use doctored_core::blood::probe_drdc::Table as Small;
use doctored_core::blood::probe_typed::Table as Typed;
use doctored_core::blood::probe_typed_read as live;
use doctored_core::icc::IccProfile;
use doctored_core::job_control::DrJobControl;
use doctored_core::source_transform::SourceTransform;
use doctored_core::style::LayerStyle;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use serde_json::{json, Value};

use crate::cmyk_fixture::press_profile;
use crate::drdc_inputs::{any, comps, one_in, paths, png, variations, warps, TAG};
use crate::native_inputs::{attachment, original_descriptor, Table};
use crate::random_bits::Random;
use crate::source_transform_oracle::bounds;
use crate::typed_tables_oracle::claimed;

/// The modes of a document, by the word of each but the first two.
pub const RGB16: u32 = 0;
pub const RGB32: u32 = 32;
pub const CMYK: u32 = 82;
pub const MODES: [u32; 8] = [RGB16, RGB32, CMYK, 106, 107, 108, 109, 110];

/// The words a file may be asked for, in its order: all that are no mode's and that no other word brings with it.
pub const WORDS: [u32; 57] = [
    116, 115, 114, 113, 112, 111, 105, 104, 103, 102, 101, 100, 99, 98, 97, 96, 95, 94, 93, 92, 91,
    90, 89, 79, 75, 71, 70, 68, 78, 67, 66, 64, 62, 60, 58, 57, 55, 54, 52, 47, 48, 50, 44, 42, 39,
    36, 35, 32, 29, 26, 27, 30, 31, 33, 34, 37, 25,
];

/// The words in a file's order, those that are only read and a mode's with them.
pub const ORDER: [u32; 75] = [
    46, 82, 83, 84, 85, 86, 87, 88, 106, 109, 110, 107, 108, 116, 115, 114, 113, 112, 111, 105,
    104, 103, 102, 101, 100, 99, 98, 97, 96, 95, 94, 93, 92, 91, 90, 89, 79, 75, 71, 70, 68, 78,
    67, 66, 64, 62, 60, 58, 57, 55, 54, 52, 47, 48, 50, 44, 42, 40, 39, 36, 35, 32, 29, 26, 27, 30,
    31, 33, 34, 37, 25, 0, 0, 0, 0,
];

/// Where a channel came from, as a camera's file says.
const PROVENANCE: &str = r#"{"alignment":"oriented_full_image_bilinear","coverage_mapping":"identity_unorm","encoded_precision":"not_inspected","exif_orientation":1,"kind":"camera_auxiliary","name":"a depth map","orientation_applied":true,"precision_basis":"decoded_auxiliary_buffer","source_bits":8,"source_format":"one_component8","source_height":1,"source_width":1,"version":1}"#;

const FULL: [u8; 4] = [0, 0, 255, 255];

/// A style that holds what `word` claims, and as little else as may be.
fn style(word: u32) -> String {
    let tile = json!({"name": "W", "width": 1, "height": 1, "rgba": "BwcHBw=="});
    let stops = json!([{"position": 0, "color": "#102030"}, {"position": 1, "color": "#ffffff"}]);
    let stroke = |more: Value| {
        let mut gradient = json!({"style": "linear", "stops": stops});
        for (key, value) in more.as_object().expect("an object") {
            gradient[key] = value.clone();
        }
        json!([{"type": "stroke", "size": 2, "fill_type": "gradient", "gradient": gradient}])
    };
    let effects = match word {
        89 => json!([{"type": "drop_shadow", "size": 2}, {"type": "drop_shadow", "size": 3}]),
        90 => json!([{"type": "pattern_overlay", "pattern": tile}]),
        93 => json!([{"type": "pattern_overlay", "angle": 30, "pattern": tile}]),
        115 => {
            let mut wide = tile;
            wide["native"] = json!({"kind": "rgb16", "data": "AQACAAMA//8="});
            json!([{"type": "pattern_overlay", "pattern": wide}])
        }
        94 => stroke(json!({"dither": true})),
        103 => stroke(json!({"smoothness": 0.25})),
        104 => stroke(json!({"stops": [
            {"position": 0, "color": "#102030", "midpoint": 0.3},
            {"position": 1, "color": "#ffffff"}]})),
        95 => {
            json!([{"type": "stroke", "fill_type": "pattern", "pattern_fill": {"scale": 0.5}}])
        }
        96 => json!([{"type": "inner_shadow", "size": 2, "contour": {"preset": "cone"}}]),
        97 => json!([{"type": "drop_shadow", "size": 2, "noise": 0.5}]),
        98 => json!([{"type": "bevel_emboss", "size": 2, "texture_enabled": true,
            "texture": {"depth": 0.5}}]),
        99 => json!([{"type": "outer_glow", "size": 2, "fill_type": "gradient", "jitter": 0.5}]),
        100 => json!([{"type": "color_overlay", "color": "#000000", "linear": [1.5, 0.25, 0.0]}]),
        50 => {
            let json = json!({"fill_opacity": 0.25, "knockout": "shallow"});
            return canonical(&json);
        }
        _ => return canonical(&json!({"fill_opacity": 0.5})),
    };
    canonical(&json!({"effects": effects}))
}

fn canonical(json: &Value) -> String {
    let style = LayerStyle::from_json(&json.to_string()).expect("a style");
    style.to_json()
}

/// An adjustment whose description carries what `word` claims, or a plain one.
fn adjustment(word: u32) -> String {
    let (op, params) = match word {
        71 => {
            let node = |i: usize| if i == 0 { 0.0f32 } else { 1.0 };
            let table: Vec<u8> = (0..8)
                .flat_map(|i| [node(i & 1), node(i >> 1 & 1), node(i >> 2)])
                .flat_map(f32::to_le_bytes)
                .collect();
            let params = json!({"kind": "3d", "size": 2, "table": base64(&table),
                "abstract_profile": "AAAA"});
            ("color_lookup", params)
        }
        62 => ("levels", json!({"output_black": 0.1, "output_white": 0.8})),
        64 => {
            let map: Vec<u32> = (0..256).map(|i| 255 - i).collect();
            ("curves", json!({"rgb_map": map}))
        }
        111 => {
            let stops =
                json!([{"position": 0, "color": "#203060"}, {"position": 1, "color": "#f0d090"}]);
            (
                "gradient_map",
                json!({"method": "classic", "gradient": {"stops": stops}}),
            )
        }
        _ => ("invert", json!({})),
    };
    json!({"type": "adjust", "evaluation": "precision_v1", "op": op, "params": params}).to_string()
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for part in bytes.chunks(3) {
        let word = part.iter().fold(0, |w, &b| w << 8 | u32::from(b)) << (8 * (3 - part.len()));
        for i in 0..4 {
            let digit = DIGITS[(word >> (18 - 6 * i)) as usize & 63];
            out.push(if i <= part.len() { digit.into() } else { '=' });
        }
    }
    out
}

/// A description that carries what `word` claims, or a plain text's.
fn description(word: u32) -> String {
    match word {
        102 => format!(r#"{{"type":"shape","version":1,"more":"{}"}}"#, "x".repeat(65_530)),
        103 => r#"{"type":"fill","version":1,"fill":"gradient","gradient":{"smoothness":0.5}}"#.into(),
        104 => r#"{"type":"fill","version":1,"fill":"gradient","gradient":{"stops":[{"midpoint":0.25}]}}"#.into(),
        105 => r#"{"type":"fill","version":1,"fill":"gradient","gradient":{"align_with_layer":true}}"#.into(),
        92 => TAG.into(),
        _ => r#"{"type":"text","version":1,"text":"é"}"#.into(),
    }
}

type Masked = ((i32, i32), (u32, u32), bool);

/// A record as it will be written, its children first in what it has of them.
#[derive(Default)]
struct Node {
    kind: u8,
    size: (u32, u32),
    offset: (i32, i32),
    /// Its place, its size and whether it is linked.
    mask: Option<Masked>,
    /// A mask that covers what is outside itself.
    outside: bool,
    children: Vec<Node>,
    description: Option<String>,
    adjustment: String,
    style: Option<String>,
    source: bool,
    warped: bool,
    pictured: bool,
    /// The pixels of an Indexed or a Bitmap document's one layer.
    pixels: Option<Vec<u16>>,
    index: usize,
}

fn raster(random: &mut Random) -> Node {
    Node {
        size: (1 + random.below(3) as u32, 1 + random.below(3) as u32),
        offset: (random.below(5) as i32 - 2, random.below(5) as i32 - 2),
        ..Node::default()
    }
}

fn png16(random: &mut Random, (w, h): (u32, u32), given: Option<&[u16]>) -> Vec<u8> {
    let random = |_| [0, 65535, 257, 30_000][random.below(4)];
    let pixels: Vec<u16> = match given {
        Some(given) => given.to_vec(),
        None => (0..w * h * 4).map(random).collect(),
    };
    let bytes: Vec<u8> = pixels.iter().flat_map(|v| v.to_ne_bytes()).collect();
    let mut out = Vec::new();
    PngEncoder::new(Cursor::new(&mut out))
        .write_image(&bytes, w, h, ExtendedColorType::Rgba16)
        .expect("a picture");
    out
}

/// Gives every record its place in the tables, and hands it to `visit` there.
fn postorder(nodes: &mut [Node], index: &mut usize, visit: &mut dyn FnMut(&mut Node)) {
    for node in nodes {
        postorder(&mut node.children, index, visit);
        node.index = *index;
        *index += 1;
        visit(node);
    }
}

/// What a file is asked to be.
pub struct Asked<'a> {
    pub mode: u32,
    /// The body's version where it is not the descriptions' or the sources' own: 11, 12 or 13.
    pub version: u32,
    /// The source table's, or 0.
    pub sources: u32,
    pub words: &'a [u32],
}

fn press() -> &'static [u8] {
    static PRESS: OnceLock<Vec<u8>> = OnceLock::new();
    PRESS.get_or_init(|| press_profile("a press"))
}

/// A whole file of `asked`, with the words it has.
pub fn file(random: &mut Random, asked: &Asked<'_>) -> (Table, Vec<u32>) {
    let has = |word: u32| asked.words.contains(&word);
    let (float, cmyk) = (asked.mode == RGB32, asked.mode == CMYK);
    let single = matches!(asked.mode, 108 | 110);
    let canvas = (1 + random.below(5) as u32, 1 + random.below(5) as u32);
    let sourced = asked.sources >= 15;
    let job = DrJobControl::default();

    // --- the records
    let mut roots: Vec<Node> = vec![raster(random)];
    let mut more = Vec::new();
    if single {
        // One raster at the origin, whose pixels are the plane's.
        let count = canvas.0 * canvas.1;
        let codes: Vec<u8> = (0..count).map(|_| random.below(2) as u8).collect();
        let value = |&code: &u8| match asked.mode {
            108 => [u16::from(code) * 257 * 9, 514, 771, 65535],
            _ => {
                let ink = u16::from(code) * 65535;
                [ink, ink, ink, 65535]
            }
        };
        roots[0].pixels = Some(codes.iter().flat_map(value).collect());
        (roots[0].size, roots[0].offset) = (canvas, (0, 0));
        more = codes;
    }
    let mut warp = None;
    if has(54) && !single {
        // The record shows what the field makes of its original.
        let (table, fallbacks) = warps(random, 1, 2);
        let (pixels, mask) = fallbacks[0].expect("an entry");
        let mut node = raster(random);
        if let Some((at, size)) = pixels {
            (node.offset, node.size) = (at, size);
        }
        if let Some(((at, size), linked, outside)) = mask {
            node.mask = Some((at, size, linked));
            node.outside = outside == 255;
        }
        node.warped = true;
        roots.push(node);
        warp = Some(table);
    }
    let mut pictures = None;
    if has(92) && !single {
        let (table, offered) = variations(random, 1, cmyk);
        let (size, _, _) = offered[0].expect("an entry");
        let mut node = raster(random);
        node.size = size;
        node.mask = Some(((0, 0), size, true));
        node.description = Some(description(92));
        node.pictured = true;
        roots.push(node);
        pictures = Some(table);
    }
    let descriptions: Vec<u32> = [102, 103, 104, 105]
        .into_iter()
        .filter(|&w| has(w))
        .collect();
    if !single {
        for &word in &descriptions {
            let mut node = raster(random);
            node.description = Some(description(word));
            roots.push(node);
        }
        if descriptions.is_empty() && asked.version == 20 {
            roots[0].description = Some(description(0));
        }
        for word in [62, 64, 71, 111] {
            if has(word) && (!cmyk || word == 111) {
                roots.push(Node {
                    kind: 3,
                    adjustment: adjustment(word),
                    ..Node::default()
                });
            }
        }
        if has(37) || (asked.version >= 12 && one_in(random, 4)) {
            roots.push(Node {
                kind: 3,
                adjustment: adjustment(0),
                ..Node::default()
            });
        }
        let words = [
            89, 90, 93, 94, 95, 96, 97, 98, 99, 100, 103, 104, 115, 50, 36,
        ];
        for word in words.into_iter().filter(|&word| has(word)) {
            // A smoothness or a midpoint is a description's as well.
            if descriptions.contains(&word) && one_in(random, 2) {
                continue;
            }
            let mut node = raster(random);
            node.style = Some(style(word));
            roots.push(node);
        }
    }
    let master = (1 + random.below(3) as u32, 1 + random.below(3) as u32);
    let (tx, ty) = (random.below(5) as f64 - 2.0, random.below(5) as f64 - 2.0);
    let map = [1.0, 0.0, tx, 0.0, 1.0, ty, 0.0, 0.0, 1.0];
    if sourced {
        let mut node = raster(random);
        let of = |map| bounds(master, map).expect("a map");
        let (x, y, w, h) = match has(52) {
            true => of(SourceTransform::Projective(map)),
            false => of(SourceTransform::Affine([1.0, 0.0, 0.0, 1.0, tx, ty])),
        };
        (node.offset, node.size, node.source) = ((x, y), (w, h), true);
        roots.push(node);
    }
    if !single && (has(55) || one_in(random, 3)) {
        // Some of what there is goes into a group, and that now and then into another.
        for _ in 0..1 + random.below(3) {
            let at = random.below(roots.len());
            let children = roots.split_off(at);
            let kept = random.below(children.len() + 1);
            let mut children = children;
            let after = children.split_off(kept);
            roots.push(Node {
                kind: 1 + random.below(2) as u8,
                children,
                ..Node::default()
            });
            roots.extend(after);
        }
    }
    if asked.version >= 13 && !single && (has(29) || one_in(random, 3)) {
        let mask = |node: &mut Node| {
            if node.mask.is_none() && !node.warped && (has(29) || one_in(random, 2)) {
                let size = (1 + random.below(3) as u32, 1 + random.below(3) as u32);
                node.mask = Some((
                    (random.below(4) as i32, -(random.below(4) as i32)),
                    size,
                    one_in(random, 2),
                ));
            }
        };
        postorder(&mut roots, &mut 0, &mut { mask });
    }
    let mut records = 0;
    postorder(&mut roots, &mut records, &mut |_| ());
    let mut facts = Vec::new();
    postorder(&mut roots, &mut 0, &mut |node| {
        facts.push((node.index, node.kind, node.mask.is_some()));
    });

    // --- what its tables say of them
    let kind = |index: usize| facts[index].1;
    let pick = |random: &mut Random, least: bool| -> Vec<usize> {
        let mut some: Vec<_> = (0..records).filter(|_| one_in(random, 2)).collect();
        if some.is_empty() && least {
            some.push(random.below(records));
        }
        some
    };
    let mut styles = Vec::new();
    let mut texts = Vec::new();
    let mut found = [0; 4];
    let mut outside = Vec::new();
    postorder(&mut roots, &mut 0, &mut |node| {
        if let Some(json) = &node.style {
            let held = LayerStyle::from_json(json).expect("a style");
            styles.push((node.index, json.clone(), live::style_carries(115, &held)));
        }
        if let Some(text) = &node.description {
            texts.push((node.index, text.clone()));
        }
        if node.source {
            found[0] = node.index;
        }
        if node.warped {
            found[1] = node.index;
        }
        if node.pictured {
            found[2] = node.index;
        }
        // A warped mask's own, and any other now and then.
        if node.outside || (!node.warped && !node.pictured && node.mask.is_some() && has(29)) {
            outside.push(node.index);
        }
    });
    let [source_at, warp_at, picture_at, _] = found;
    let modes: Vec<(u32, bool)> = {
        let word = [26, 27, 30, 31, 33, 34, 37].into_iter().find(|&w| has(w));
        let code = |word| match word {
            26 | 37 => 1,
            27 => 3,
            30 => 10,
            31 => 13,
            33 => 23,
            _ => 14,
        };
        let chosen = pick(random, true);
        (0..records)
            .map(|i| match word {
                Some(37) if kind(i) == 3 => (1, true),
                Some(word) if kind(i) < 2 && (chosen.contains(&i) || word != 37) => {
                    (code(word), false)
                }
                _ => (0, kind(i) == 3),
            })
            .collect()
    };
    let channels = if asked.version < 13 || asked.mode == 110 {
        0
    } else {
        (random.below(3)).max(usize::from(has(112) || has(25)))
    };
    let mut ranges: Vec<(usize, Vec<[u8; 9]>)> = Vec::new();
    if has(35) || has(101) {
        // A plate's in another document now and then, which its reader refuses.
        let first = if cmyk || one_in(random, 9) { 4 } else { 1 };
        let range = |channel: u8, a: u8| {
            let [e, f, g, h] = FULL;
            [channel, a, 20, 200, 255, e, f, g, h]
        };
        for index in pick(random, true) {
            ranges.push((
                index,
                match has(101) {
                    true => vec![range(0, 1), range(first, 3)],
                    false => vec![range(first, 3)],
                },
            ));
        }
    }

    // --- the words
    let mut words: Vec<u32> = vec![46];
    let versions = [22, 24].contains(&asked.sources);
    let described = versions || !texts.is_empty();
    let version = match (versions, described) {
        (true, _) => asked.sources,
        (_, true) => 20,
        _ if sourced => asked.sources,
        _ => asked.version,
    };
    let held = |word: u32| {
        (styles.iter()).any(|(_, json, _)| {
            live::style_carries(word, &LayerStyle::from_json(json).expect("a style"))
        }) || (texts.iter()).any(|(_, text)| live::text_carries(word, text))
    };
    for word in [115, 105, 104, 103, 102, 100, 99, 98, 97, 96, 95, 94, 93, 90] {
        if held(word) {
            words.push(word);
        }
    }
    if held(89) && !cmyk {
        words.push(89);
    }
    let mut adjusted = Vec::new();
    postorder(&mut roots, &mut 0, &mut |node| {
        for word in [62, 64, 71, 111] {
            if node.kind == 3 && live::text_carries(word, &node.adjustment) {
                adjusted.push(word);
            }
        }
    });
    words.extend(adjusted);
    if !ranges.is_empty() {
        words.push(35);
        words.extend((ranges.iter().any(|(_, r)| r.len() > 1)).then_some(101));
    }
    let keyed = |json: &str| {
        let held = LayerStyle::from_json(json).expect("a style");
        live::style_numbers(&held).1[1]
    };
    if styles.iter().any(|(_, json, _)| keyed(json)) {
        words.push(50);
    }
    if !styles.is_empty() {
        words.push(36);
    }
    if let Some((word, _)) = claimed(&modes) {
        words.push(word);
    }
    if !outside.is_empty() {
        words.push(29);
    }
    let clipped = if has(32) {
        pick(random, true)
    } else {
        Vec::new()
    };
    if !clipped.is_empty() {
        words.push(32);
    }
    let groups: Vec<usize> = (0..records).filter(|&i| matches!(kind(i), 1 | 2)).collect();
    if has(55) && !groups.is_empty() {
        words.push(55);
    }
    words.extend(warp.is_some().then_some(54));
    words.extend(pictures.is_some().then_some(92));
    if float {
        words.extend([40, 39]);
    }
    for word in [113, 91, 75, 60, 58, 47, 48, 44, 42, 39, 25, 112] {
        let may = match word {
            25 | 112 => channels > 0,
            39 => !float && !cmyk,
            _ => true,
        };
        if has(word) && may {
            words.push(word);
        }
    }
    let clipping = has(114);
    let ops = has(116);
    if clipping || ops {
        words.push(75);
        words.extend(clipping.then_some(114));
        words.extend(ops.then_some(116));
    }
    let advanced = asked.sources >= 17;
    let pooled = versions;
    let raw = asked.sources == 19 || (pooled && (has(78) || has(79) || one_in(random, 2)));
    let depth: u8 = match (advanced, has(67) || has(78)) {
        (true, true) => 32,
        (true, false) if !raw => any(random, &[8, 16]),
        _ => 16,
    };
    if sourced {
        words.extend((depth == 32).then_some(67));
        words.extend((depth == 32 && raw).then_some(78));
        words.extend((pooled && has(79)).then_some(79));
        words.extend(has(52).then_some(52));
        words.extend(has(57).then_some(57));
        if has(66) || has(68) || has(70) {
            words.push(66);
            words.extend(has(68).then_some(68));
            words.extend(has(70).then_some(70));
        }
    }
    let masked = facts.iter().any(|&(_, kind, mask)| mask || kind == 3);
    let parted = facts.iter().any(|&(_, kind, _)| matches!(kind, 1 | 2))
        || !clipped.is_empty()
        || claimed(&modes).is_some()
        || !styles.is_empty();
    let effects = !ranges.is_empty()
        || (styles.iter()).any(|(_, json, _)| {
            let held = LayerStyle::from_json(json).expect("a style");
            live::style_numbers(&held).1.iter().any(|&on| on)
        });
    if cmyk {
        words.push(match (held(89), described && !texts.is_empty()) {
            (true, _) => 88,
            (_, true) => 87,
            _ if effects => 86,
            _ if channels > 0 => 85,
            _ if parted => 84,
            _ if masked => 83,
            _ => 82,
        });
    } else if asked.mode > 100 {
        words.push(asked.mode);
    }
    words.sort_by_key(|word| ORDER.iter().position(|w| w == word));
    words.dedup();
    let has = |word: u32| words.contains(&word);

    // --- the body
    let srgb = IccProfile::srgb();
    let gray = live::gray_profile();
    let gray_depth = match asked.mode {
        110 => 8,
        109 => any(random, &[8, 16]),
        _ => any(random, &[8, 16]),
    };
    let profile: Vec<u8> = match asked.mode {
        106 | 109 | 110 => live::gray_twin(&gray, gray_depth).expect("a twin"),
        107 => live::lab_twin(),
        CMYK => live::cmyk_view(),
        _ => srgb.bytes().to_vec(),
    };
    let mut out = Table::default();
    out.raw(any(random, &[b"DRDC", b"DRDC", b"RZDC"]));
    for &word in &words {
        out.u32(word);
    }
    out.u32(version);
    out.u32(if float {
        2
    } else if cmyk {
        3
    } else {
        1
    });
    out.u32(1);
    out.u32(canvas.0);
    out.u32(canvas.1);
    out.u32(roots.len() as u32);
    out.u32(records as u32);
    out.slot(&profile);
    out.f32(any(random, &[72.0, 300.0, 144.5]));
    out.f32(any(random, &[72.0, 1.0, 30_000.0]));
    for _ in 0..3 {
        let there = one_in(random, 4);
        out.u8(there.into());
        if there {
            out.slot(any(random, &[&b""[..], b"II*\0exif", b"\xFF\0"]));
        }
    }
    for node in &roots {
        put_record(random, &mut out, node, version, (float, cmyk));
    }
    if version >= 13 {
        out.u32(channels as u32);
        for i in 0..channels {
            out.slot(any(random, &["", "a channel", "é層🖌"]).as_bytes());
            let n = canvas.0 * canvas.1;
            out.u64(u64::from(n) * 2);
            let samples: Vec<u8> = (0..n * 2).map(|_| (random.next() >> i) as u8).collect();
            out.raw(&samples);
        }
    }
    if version == 20 {
        out.u32(if sourced { asked.sources } else { 13 });
    }
    if sourced {
        let form = SourceForm {
            version: asked.sources,
            depth,
            raw,
            masks: has(79),
            layer: source_at,
            size: master,
            at: if has(52) { (0.0, 0.0) } else { (tx, ty) },
        };
        put_sources(random, &mut out, &form);
    }

    // --- the tables
    let typed = |out: &mut Table, table: Typed| {
        let mut bytes = Vec::new();
        crate::typed_tables_oracle::write(&table, &mut bytes, u64::MAX, &job).expect("a table");
        put(out, &bytes);
    };
    let small = |out: &mut Table, table: Small| {
        let mut bytes = Vec::new();
        crate::native_tables_oracle::write(&table, &mut bytes, u64::MAX, &job).expect("a table");
        put(out, &bytes);
    };
    if matches!(version, 20 | 22 | 24) {
        typed(&mut out, Typed::Artwork(texts));
    }
    if has(25) {
        let settings = (0..channels).map(|i| {
            let opacity = any(random, &[0.25f32, 1.0, 0.0]).to_bits();
            let provenance = one_in(random, 2).then(|| PROVENANCE.to_string());
            ([i as u8, 2, 3], opacity, i == 1, provenance)
        });
        typed(&mut out, Typed::Channels(settings.collect()));
    }
    if claimed(&modes).is_some() {
        typed(&mut out, Typed::Modes(modes));
    }
    if has(29) {
        small(&mut out, Small::Outside(outside));
    }
    if has(32) {
        typed(&mut out, Typed::Clipped(clipped));
    }
    if has(35) {
        typed(&mut out, Typed::BlendIf(ranges));
    }
    if has(36) {
        typed(&mut out, Typed::Styles(styles));
    }
    if has(39) {
        small(&mut out, Small::Evaluation(true));
    }
    if float {
        let (operator, white) = any(random, &[(0, 4.0f32), (1, 2.5)]);
        typed(&mut out, Typed::Float(operator, white.to_bits()));
    }
    if has(42) {
        let labels = pick(random, true).into_iter();
        let labels = labels.map(|i| (i, 1 + random.below(7) as u8)).collect();
        small(&mut out, Small::Labels(labels));
    }
    if has(44) {
        out.append(&comps(random, records, true));
    }
    if has(47) {
        let locks = (0..records).map(|_| (random.below(8) as u32, random.below(3) as u32));
        typed(&mut out, Typed::Locks(locks.collect()));
    }
    if has(48) {
        let at = |random: &mut Random| any(random, &[0.0f64, 1.0, 0.5, -3.0, 99.0]).to_bits();
        let origin = [at(random), at(random)];
        let guides = (0..random.below(4))
            .map(|i| (i as u8 % 2, at(random)))
            .collect();
        typed(&mut out, Typed::Guides(Some((origin, guides))));
    }
    if has(52) {
        small(
            &mut out,
            Small::Maps(vec![(source_at as u32, map.map(f64::to_bits))]),
        );
    }
    if let Some(mut table) = warp {
        table.bytes[12..16].copy_from_slice(&(warp_at as u32).to_le_bytes());
        out.append(&table);
    }
    if has(55) {
        typed(&mut out, Typed::Closed(groups));
    }
    if has(57) {
        small(
            &mut out,
            Small::Refusals(vec![(0, "no such profile é".into())]),
        );
    }
    if has(58) {
        typed(&mut out, Typed::Light([45.5f32, 10.0].map(f32::to_bits)));
    }
    if has(60) {
        small(
            &mut out,
            Small::Samplers(vec![[0, canvas.1 - 1, 3], [canvas.0 - 1, 0, 1]]),
        );
    }
    if has(66) {
        out.raw(b"SOCT");
        out.u32(1);
        out.u32(1);
        out.u32(0);
        out.u32(if has(68) { 3 } else { 1 });
        out.u64(8);
        out.raw(b"DRDC\x07\x07\x07\x07");
    }
    if has(70) {
        out.raw(b"SOSM");
        out.u32(1);
        out.u32(1);
        out.u32(source_at as u32);
        out.u32(1 + random.below(3) as u32);
    }
    if has(75) {
        if clipping || ops {
            let op = if ops { r#","op":"subtract""# } else { "" };
            let clip = if clipping { r#","clipping":{}"# } else { "" };
            put_paths(&mut out, op, clip);
        } else {
            out.append(&paths(random, 0, 2));
        }
    }
    if let Some(mut table) = pictures {
        table.bytes[12..16].copy_from_slice(&(picture_at as u32).to_le_bytes());
        out.append(&table);
    }
    if has(91) {
        let points = pick(random, true).into_iter();
        let points = points.map(|i| (i, (1 + random.below(9) as i32, -(random.below(5) as i32))));
        small(&mut out, Small::References(points.collect()));
    }
    if has(112) {
        let lab = [53.25, -3.0, 127.0].map(f64::to_bits);
        small(
            &mut out,
            Small::Spots(vec![(channels - 1, lab, random.below(101) as u8)]),
        );
    }
    if has(113) {
        let entry = (random.below(records), 1 + random.below(2) as u32);
        small(&mut out, Small::Background(Some(entry)));
    }
    if cmyk {
        typed(
            &mut out,
            Typed::Cmyk(any(random, &[8, 16]), press().to_vec()),
        );
    }
    if matches!(asked.mode, 106 | 109 | 110) {
        typed(&mut out, Typed::Gray(gray_depth, gray));
    }
    if asked.mode == 109 {
        let curve: [Option<u64>; 13] = std::array::from_fn(|i| match i {
            0 => Some(0.0f64.to_bits()),
            12 => Some(100.0f64.to_bits()),
            _ => None,
        });
        let ink = (
            "an ink é".to_string(),
            [20.0f64, 1.0, -2.0].map(f64::to_bits),
            curve,
        );
        typed(&mut out, Typed::Duotone((vec![ink], Vec::new())));
    }
    if asked.mode == 107 {
        typed(&mut out, Typed::Lab(any(random, &[8, 16])));
    }
    let size = [canvas.0, canvas.1];
    if asked.mode == 108 {
        typed(
            &mut out,
            Typed::Indexed(vec![[0, 2, 3], [9, 2, 3]], None, size, more),
        );
    } else if asked.mode == 110 {
        let stride = canvas.0.div_ceil(8) as usize;
        let mut packed = vec![0u8; stride * canvas.1 as usize];
        for (i, &bit) in more.iter().enumerate() {
            let (x, y) = (i % canvas.0 as usize, i / canvas.0 as usize);
            packed[y * stride + x / 8] |= bit << (7 - x % 8);
        }
        typed(&mut out, Typed::Bitmap(size, packed));
    }
    small(
        &mut out,
        Small::Ids((0..records as u64).map(|i| 7 + 3 * i).collect()),
    );
    (out, words)
}

/// A table's bytes, some of its numbers named for a spoiling.
fn put(out: &mut Table, bytes: &[u8]) {
    let at = out.bytes.len();
    out.numbers
        .extend((0..bytes.len() / 4).take(12).map(|i| (at + 4 * i, 4)));
    out.raw(bytes);
}

fn put_paths(out: &mut Table, op: &str, clip: &str) {
    let json = format!(
        r#"{{"paths":[{{"name":"p","kind":"saved"{clip},"subpaths":[{{"anchors":[[1,2],[3.5,-4]],"closed":true{op}}}]}}],"vector_masks":[]}}"#
    );
    out.raw(b"PATH");
    out.u32(1);
    out.slot(json.as_bytes());
    out.u32(0);
}

fn put_record(
    random: &mut Random,
    out: &mut Table,
    node: &Node,
    version: u32,
    (float, cmyk): (bool, bool),
) {
    out.u8(node.kind);
    out.u8(random.below(2) as u8);
    out.numbers.push((out.bytes.len(), 2));
    out.raw(&[0, 0]);
    out.f32(any(random, &[1.0, 0.5, 0.0, -0.0, f32::MIN_POSITIVE]));
    out.slot(any(random, &["", "a layer", "é層🖌", "\0"]).as_bytes());
    out.i32(node.offset.0);
    out.i32(node.offset.1);
    if version >= 13 {
        out.u8(node.mask.is_some().into());
        if let Some((at, size, linked)) = node.mask {
            out.u8(random.below(2) as u8);
            out.u8(linked.into());
            out.raw(&[0, 0]);
            out.i32(at.0);
            out.i32(at.1);
            out.u32(size.0);
            out.u32(size.1);
            out.f32(any(random, &[1.0, 0.25, 0.0]));
            out.f32(any(random, &[0.0, 1.5, 1000.0]));
            out.u64(u64::from(size.0 * size.1) * 2);
            let samples = (0..size.0 * size.1 * 2).map(|_| random.next() as u8);
            out.raw(&samples.collect::<Vec<_>>());
        }
    }
    match node.kind {
        0 => {
            let (w, h) = node.size;
            out.u32(w);
            out.u32(h);
            if float {
                out.u64(u64::from(w * h) * 16);
                let samples = (0..w * h).flat_map(|_| [random.unit() * 9.0, -0.5, 65504.0, 1.0]);
                let samples: Vec<u8> = samples.flat_map(f32::to_le_bytes).collect();
                out.raw(&samples);
            } else if cmyk {
                out.u64(u64::from(w * h) * 10);
                let samples = (0..w * h * 10).map(|_| random.next() as u8);
                out.raw(&samples.collect::<Vec<_>>());
            } else {
                let png = png16(random, node.size, node.pixels.as_deref());
                out.u64(png.len() as u64);
                out.raw(&png);
            }
        }
        3 => out.slot(node.adjustment.as_bytes()),
        _ => {
            out.u32(node.children.len() as u32);
            for child in &node.children {
                put_record(random, out, child, version, (float, cmyk));
            }
        }
    }
}

struct SourceForm {
    version: u32,
    depth: u8,
    raw: bool,
    masks: bool,
    layer: usize,
    size: (u32, u32),
    at: (f64, f64),
}

/// A source table of one master with one record.
fn put_sources(random: &mut Random, out: &mut Table, form: &SourceForm) {
    let advanced = form.version >= 17;
    let pooled = form.version >= 22;
    let (w, h) = form.size;
    if pooled {
        out.u32(17);
    }
    out.raw(b"RSRC");
    out.u32(1);
    out.slot(b"a-master");
    if advanced {
        out.slot(b"a-revision");
        out.u8(form.depth);
        out.raw(&[0; 3]);
    }
    out.slot(IccProfile::srgb().bytes());
    out.u32(w);
    out.u32(h);
    let pixels = match form.depth {
        8 => png(random, form.size, 4),
        16 => png16(random, form.size, None),
        _ => {
            let samples = (0..w * h).flat_map(|_| [random.unit(), 2.0, -1.0, 1.0]);
            samples.flat_map(f32::to_le_bytes).collect()
        }
    };
    out.u64(pixels.len() as u64);
    out.raw(&pixels);
    let original = b"a camera's file";
    let descriptor = original_descriptor(random).to_json().expect("a descriptor");
    if form.version == 19 {
        out.u8(form.raw.into());
        if form.raw {
            out.u32(0);
            out.slot(descriptor.as_bytes());
        }
    }
    out.u32(1);
    out.u32(form.layer as u32);
    out.u32(0);
    out.u8(random.below(4) as u8);
    out.raw(&[0; 3]);
    for value in [1.0, 0.0, 0.0, 1.0, form.at.0, form.at.1] {
        out.f64(value);
    }
    if advanced {
        let linked = one_in(random, 2);
        out.u8(linked.into());
        if linked {
            out.slot("/a path/é".as_bytes());
            out.raw(&[b'a'; 64]);
        }
    }
    if form.version == 19 {
        out.raw(b"RRAW");
        out.u32(1);
        out.u64(original.len() as u64);
        out.raw(original);
    }
    if !pooled {
        return;
    }
    let mut pool: Vec<Vec<u8>> = Vec::new();
    out.raw(b"ATCH");
    out.u32(1);
    let raw = form.raw && form.depth != 8;
    out.u8(raw.into());
    if raw {
        out.u32(0);
        out.slot(descriptor.as_bytes());
        pool.push(original.to_vec());
    }
    let attached = form.masks || !raw || one_in(random, 2);
    out.u8(attached.into());
    if attached {
        let count = if form.masks { 5 } else { 1 };
        let (descriptor, resources) = attachment(random, count, raw.then_some(form.size));
        out.slot(descriptor.to_json().expect("a descriptor").as_bytes());
        out.u32(count as u32);
        for resource in resources {
            out.u32(pool.len() as u32);
            pool.push(resource);
        }
    }
    out.raw(b"RBIN");
    out.u32(pool.len() as u32);
    for blob in &pool {
        out.u64(blob.len() as u64);
        out.raw(blob);
    }
    if form.version == 24 {
        // A filter drops its binding.
        out.raw(b"LFLT");
        out.u32(1);
        out.u8(1);
        out.slot(b"{\"a filter\":1}");
        out.u32(1);
        out.u32(0);
    }
}
