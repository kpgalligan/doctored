//! Photoshop's descriptor structure, and the layer comps written in it, in `blood/` against the Rust they replaced
//! (`common/psd_descriptor_oracle.rs`, `common/psd_comp_records_replaced_oracle.rs`): every tree and every refusal's words over bodies of
//! every item type, cut at every length, with every four bytes of them at each length's and count's edges, and spoilt; each cap from
//! both sides; and the bytes written of every tree.

use doctored_core::blood::probe_psd as live;
use doctored_core::blood::probe_psd_styles::{self as styles, FxColours};
use doctored_core::style::LayerStyle;
use live::BlendMode;

use crate::psd_comp_records_replaced_oracle as comps;
use crate::psd_descriptor_oracle::{self as oracle, Descriptor, Item, RefItem};
use crate::psd_layer_effects_oracle as effects;
use crate::psd_patterns_oracle::PatternTable;
use crate::psd_style_inputs::Reads;
use crate::random_bits::Random;
use crate::tiff_inputs::spoil;

// ---------------------------------------------------------------- the trees --

/// The kind of each value of a tree in its order, as the port numbers them.
fn kinds(item: &Item, out: &mut Vec<usize>) {
    out.push(match item {
        Item::Long(_) => 0,
        Item::Double(_) => 1,
        Item::Bool(_) => 2,
        Item::Text(_) => 3,
        Item::Object(_) => 4,
        Item::Unit(..) => 5,
        Item::Enum(..) => 6,
        Item::EnumStringId(..) => 7,
        Item::List(_) => 8,
        Item::Other => 9,
        Item::Reference(_) => 10,
    });
    match item {
        Item::Object(d) => d.items.iter().for_each(|(_, item)| kinds(item, out)),
        Item::List(values) => values.iter().for_each(|item| kinds(item, out)),
        Item::Reference(items) => out.extend(items.iter().map(|item| match item {
            RefItem::Enumerated { .. } => 11,
            RefItem::Other => 12,
        })),
        _ => {}
    }
}

const IDS: [&[u8]; 12] = [
    b"null",
    b"Hrzn",
    b"Lefx",
    b"Md  ",
    b"list",
    b"Comp",
    b"",
    b"a",
    b"abc",
    b"fillOpacity",
    b"\xFF\0\x80x",
    b"passThrough",
];

fn id(random: &mut Random) -> Vec<u8> {
    match random.below(8) {
        0 => (0..random.below(9)).map(|_| random.next() as u8).collect(),
        _ => IDS[random.below(IDS.len())].to_vec(),
    }
}

fn number(random: &mut Random) -> f64 {
    const EDGES: [u64; 9] = [
        0,
        1 << 63,
        0x7FF0_0000_0000_0000,
        0xFFF0_0000_0000_0000,
        0x7FF8_0000_0000_0000,
        0x7FF0_0000_0000_0001,
        0xFFF8_1234_5678_9ABC,
        0x0000_0000_0000_0001,
        0x7FEF_FFFF_FFFF_FFFF,
    ];
    match random.below(4) {
        0 => f64::from_bits(EDGES[random.below(EDGES.len())]),
        1 => f64::from_bits(random.next()),
        _ => random.below(1000) as f64 / 8.0,
    }
}

fn text(random: &mut Random) -> String {
    let mut out = String::new();
    for _ in 0..random.below(7) {
        out.push(match random.below(6) {
            0 => '\0',
            1 => char::from_u32(0x1_0000 + random.below(0x10_0000) as u32).unwrap(),
            2 => char::from_u32(0xE000 + random.below(0x2000) as u32).unwrap(),
            3 => char::from_u32(0x80 + random.below(0xD000) as u32).unwrap(),
            _ => char::from(32 + random.below(90) as u8),
        });
    }
    out
}

fn item(random: &mut Random, depth: usize) -> Item {
    match random.below(if depth == 0 { 9 } else { 14 }) {
        0 => Item::Long(random.next() as i32),
        1 => Item::Double(number(random)),
        2 => Item::Bool(random.below(2) == 0),
        3 => Item::Text(text(random)),
        4 => Item::Unit(
            *[b"#Prc", b"#Ang", b"\0\xFFab"][random.below(3)],
            number(random),
        ),
        5 => Item::Enum(id(random), id(random)),
        6 => Item::EnumStringId(id(random), id(random)),
        7 => Item::Other,
        8 => {
            let named = |random: &mut Random| match random.below(4) {
                0 => RefItem::Other,
                _ => RefItem::Enumerated {
                    class: id(random),
                    kind: id(random),
                    value: id(random),
                },
            };
            Item::Reference((0..random.below(4)).map(|_| named(random)).collect())
        }
        9..=11 => Item::Object(tree(random, depth - 1)),
        _ => Item::List(
            (0..random.below(5))
                .map(|_| item(random, depth - 1))
                .collect(),
        ),
    }
}

fn tree(random: &mut Random, depth: usize) -> Descriptor {
    let class = id(random);
    let items = (0..random.below(6)).map(|_| (id(random), item(random, depth)));
    Descriptor {
        class,
        items: items.collect(),
    }
}

/// A value of each type the writer has no item for, as it lies in a file.
fn foreign(random: &mut Random) -> Vec<u8> {
    let data: Vec<u8> = (0..random.below(7)).map(|_| random.next() as u8).collect();
    let counted = |code: &[u8]| {
        let mut out = code.to_vec();
        out.extend((data.len() as u32).to_be_bytes());
        out.extend(&data);
        out
    };
    let named = |code: &[u8], ids: usize| {
        let mut out = code.to_vec();
        out.extend([0, 0, 0, 2, 0xD8, 0, 0, 65]);
        for _ in 0..ids {
            out.extend(counted(b""));
            if data.is_empty() {
                out.extend(b"Clss");
            }
        }
        out
    };
    let reference = |items: &[Vec<u8>]| {
        let count = (items.len() as u32).to_be_bytes();
        [&b"obj "[..], &count, &items.concat()].concat()
    };
    match random.below(10) {
        0 => counted(b"tdta"),
        1 => counted(b"alis"),
        2 => b"comp01234567".to_vec(),
        3 => named(b"type", 1),
        4 => named(b"GlbC", 1),
        5 => reference(&[named(b"prop", 2), named(b"Clss", 1)]),
        6 => reference(&[[named(b"rele", 1), vec![1, 2, 3, 4]].concat()]),
        7 => reference(&[b"Idnt1234".to_vec(), b"indx5678".to_vec()]),
        8 => reference(&[[named(b"name", 1), vec![0, 0, 0, 1, 0, 66]].concat()]),
        _ => b"ObAr\0\0\0\0".to_vec(),
    }
}

/// A body of a random tree, sometimes with a value the writer does not write among its items.
fn body(random: &mut Random) -> Vec<u8> {
    let depth = random.below(4);
    let mut bytes = oracle::write(&tree(random, depth));
    if random.below(2) == 0 {
        let count = 1 + random.below(3) as u32;
        bytes = b"\0\0\0\x10\0\0\0\x01\0\0\0\0\0\0null".to_vec();
        bytes.extend((count + 1).to_be_bytes());
        for _ in 0..count {
            bytes.extend(b"\0\0\0\0Key ");
            bytes.extend(foreign(random));
        }
        let last = Descriptor {
            class: Vec::new(),
            items: vec![(b"Last".to_vec(), item(random, depth))],
        };
        // Its one item, past the version, the name, the class and the count.
        bytes.extend(&oracle::write(&last)[18..]);
    }
    bytes
}

// --------------------------------------------------------------- the reader --

/// Reads `bytes` each way, and holds the port's trees and words to the oracle's: a tree by the bytes it is written as, every number, text
/// and id among them, and by the kind of each of its values, what the writer skips too.
fn same_with(bytes: &[u8], ids: &[[u8; 4]]) -> bool {
    let shown = |(tree, used): (Descriptor, usize)| {
        let mut found = Vec::new();
        tree.items
            .iter()
            .for_each(|(_, item)| kinds(item, &mut found));
        (oracle::write_with_string_ids(&tree, ids), used, found)
    };
    let got = live::descriptor_rewritten(bytes, false, ids);
    assert_eq!(got, oracle::read_prefix(bytes).map(shown), "{bytes:?}");
    let got = live::descriptor_rewritten(bytes, true, ids);
    let wanted = oracle::read_with_references(bytes).map(|tree| {
        // This reader says nothing of what it used.
        let used = got.as_ref().map_or(0, |(_, used, _)| *used);
        shown((tree, used))
    });
    assert_eq!(got, wanted, "{bytes:?}");
    got.is_ok()
}

fn same(bytes: &[u8]) -> bool {
    same_with(bytes, &[*b"list"])
}

const CODES: [&[u8; 4]; 20] = [
    b"long", b"doub", b"bool", b"TEXT", b"Objc", b"GlbO", b"UntF", b"enum", b"VlLs", b"tdta",
    b"alis", b"comp", b"type", b"GlbC", b"obj ", b"ObAr", b"Enmr", b"prop", b"rele", b"name",
];

/// One of the codes in `bytes` made another.
fn recoded(random: &mut Random, bytes: &mut [u8]) {
    let places: Vec<usize> = (0..bytes.len().saturating_sub(3))
        .filter(|&at| CODES.iter().any(|code| bytes[at..at + 4] == code[..]))
        .collect();
    if !places.is_empty() {
        let at = places[random.below(places.len())];
        bytes[at..at + 4].copy_from_slice(CODES[random.below(CODES.len())]);
    }
}

#[test]
fn descriptors_read_the_same_whole_and_spoilt() {
    let mut random = Random(41001);
    let (mut whole, mut refused) = (0, 0);
    for _ in 0..6000 {
        let body = body(&mut random);
        whole += usize::from(same(&body));
        for _ in 0..70 {
            let mut bytes = body.clone();
            if random.below(3) == 0 {
                recoded(&mut random, &mut bytes);
            } else {
                spoil(&mut random, &mut bytes);
            }
            refused += usize::from(!same(&bytes));
        }
    }
    assert!(whole > 3000 && refused > 150_000, "{whole} {refused}");
}

#[test]
fn descriptors_read_the_same_cut_anywhere_and_at_every_length() {
    let mut random = Random(41002);
    let edges = [
        0,
        1,
        2,
        3,
        4,
        5,
        16,
        17,
        4095,
        4096,
        4097,
        0x7FFF_FFFF,
        0x8000_0000,
        u32::MAX,
    ];
    let mut read = 0;
    for _ in 0..250 {
        let body = body(&mut random);
        for end in 0..=body.len() {
            read += usize::from(same(&body[..end]));
        }
        if body.len() > 300 {
            continue;
        }
        // Wherever a length or a count stands, each of its edges, and those of what is left of the body.
        for at in 0..body.len().saturating_sub(3) {
            let left = (body.len() - at - 4) as u32;
            for value in edges
                .into_iter()
                .chain([left, left + 1, left / 2, left / 2 + 1])
            {
                let mut bytes = body.clone();
                bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
                read += usize::from(same(&bytes));
            }
        }
    }
    assert!(read > 20_000, "{read}");
}

/// `count` of `one` after a head, in a descriptor of one item.
fn counted(code: &[u8; 4], count: u32, held: u32, one: &[u8]) -> Vec<u8> {
    let mut out = b"\0\0\0\x10\0\0\0\x01\0\0\0\0\0\0null\0\0\0\x01\0\0\0\0Key ".to_vec();
    out.extend(code);
    out.extend(count.to_be_bytes());
    for _ in 0..held {
        out.extend(one);
    }
    out
}

#[test]
fn a_descriptors_caps_hold_from_both_sides() {
    for count in [4095u32, 4096, 4097] {
        let fits = count < 4097;
        assert_eq!(same(&counted(b"VlLs", count, count, b"bool\x01")), fits);
        assert!(!same(&counted(b"VlLs", count, count - 1, b"bool\x01")));
        let object = counted(b"Objc", 1, 1, b"\0\0\0\0\0\0null");
        let mut many = object[..object.len()].to_vec();
        many.extend(count.to_be_bytes());
        for _ in 0..count {
            many.extend(b"\0\0\0\0Flagbool\0");
        }
        assert_eq!(same(&many), fits);
        let body = counted(b"obj ", count, count, b"Idnt\0\0\0\x07");
        assert!(live::descriptor_rewritten(&body, false, &[]).is_err());
        let read = live::descriptor_rewritten(&body, true, &[]);
        assert_eq!(read.is_ok(), fits);
        same(&body);
    }
    // Objects in objects, lists in lists, and the two in turn.
    for levels in 14..20 {
        for kind in 0..3 {
            let mut item = Item::Bool(true);
            for level in 0..levels {
                item = if kind == 0 || (kind == 2 && level % 2 == 0) {
                    Item::Object(Descriptor {
                        class: b"null".to_vec(),
                        items: vec![(b"Next".to_vec(), item)],
                    })
                } else {
                    Item::List(vec![item])
                };
            }
            let whole = Descriptor {
                class: b"null".to_vec(),
                items: vec![(b"Root".to_vec(), item)],
            };
            let body = oracle::write(&whole);
            assert_eq!(same(&body), levels <= 16, "{levels} of {kind}");
            if levels <= 16 {
                let (written, ..) = live::descriptor_rewritten(&body, false, &[]).unwrap();
                assert_eq!(written, body);
            }
            // The refusal comes before what is missing.
            for end in body.len() - 30..body.len() {
                same(&body[..end]);
            }
        }
    }
    for version in [0u32, 15, 17, 0x1000_0000] {
        assert!(!same(&version.to_be_bytes()));
    }
    // A long text, every surrogate alone among its units.
    let mut units: Vec<u8> = (0..=u16::MAX).flat_map(u16::to_be_bytes).collect();
    units.extend([0xDB, 0xFF, 0, 0]);
    let mut body = counted(b"TEXT", units.len() as u32 / 2, 0, b"");
    body.extend(units);
    assert!(same(&body));
}

// --------------------------------------------------------------- the writer --

#[test]
fn descriptors_are_written_the_same() {
    let (mut random, mut read) = (Random(41003), 0);
    for round in 0..30_000 {
        let tree = tree(&mut random, round % 5);
        let ids: Vec<[u8; 4]> = [*b"list", *b"Comp", *b"null"][..random.below(4)].to_vec();
        // An id of no bytes is written as one of the next four, so not every tree's body reads; what does is written again.
        read += usize::from(same_with(&oracle::write_with_string_ids(&tree, &ids), &ids));
    }
    assert!(read > 10_000, "{read}");
}

// --------------------------------------------------------------- the comps --

const MODES: [BlendMode; 28] = [
    BlendMode::Normal,
    BlendMode::Multiply,
    BlendMode::Screen,
    BlendMode::Overlay,
    BlendMode::SoftLight,
    BlendMode::HardLight,
    BlendMode::Darken,
    BlendMode::Lighten,
    BlendMode::Difference,
    BlendMode::Exclusion,
    BlendMode::ColorDodge,
    BlendMode::ColorBurn,
    BlendMode::Addition,
    BlendMode::Subtract,
    BlendMode::Dissolve,
    BlendMode::LinearBurn,
    BlendMode::DarkerColor,
    BlendMode::LighterColor,
    BlendMode::VividLight,
    BlendMode::LinearLight,
    BlendMode::PinLight,
    BlendMode::HardMix,
    BlendMode::Divide,
    BlendMode::Hue,
    BlendMode::Saturation,
    BlendMode::Color,
    BlendMode::Luminosity,
    BlendMode::PassThrough,
];

fn comp(random: &mut Random) -> comps::FileComp {
    comps::FileComp {
        name: text(random),
        comment: if random.below(2) == 0 {
            String::new()
        } else {
            text(random)
        },
        id: random.next() as i32,
        captured: random.below(8) as i32,
    }
}

fn same_comps(body: &[u8]) -> bool {
    let got = live::comps_read(body);
    let want = comps::read_comps(body);
    assert_eq!(format!("{got:?}"), format!("{want:?}"), "{body:?}");
    got.is_ok()
}

/// Some of a tree's items gone, doubled, renamed or made another type, in place.
fn rearranged(random: &mut Random, d: &mut Descriptor) {
    if d.items.is_empty() {
        return;
    }
    let at = random.below(d.items.len());
    match random.below(7) {
        0 => drop(d.items.remove(at)),
        1 => d.items.push(d.items[at].clone()),
        2 => d.items[at].0 = id(random),
        3 => d.items[at].1 = item(random, 1),
        4 => d.items.insert(at, (b"comment".to_vec(), Item::Long(1))),
        _ => match &mut d.items[at].1 {
            Item::Object(inner) => rearranged(random, inner),
            Item::List(items) if !items.is_empty() => {
                let at = random.below(items.len());
                match &mut items[at] {
                    Item::Object(inner) => rearranged(random, inner),
                    other => *other = Item::Bool(true),
                }
            }
            other => *other = Item::Double(f64::NAN),
        },
    }
}

#[test]
fn the_comp_list_reads_and_writes_the_same() {
    let mut random = Random(41004);
    let (mut read, mut refused) = (0, 0);
    for round in 0..3000 {
        let list: Vec<_> = (0..random.below(6)).map(|_| comp(&mut random)).collect();
        let given: Vec<_> = list
            .iter()
            .map(|c| live::FileComp {
                name: c.name.clone(),
                comment: c.comment.clone(),
                id: c.id,
                captured: c.captured,
            })
            .collect();
        let body = comps::write_comps(&list);
        assert_eq!(live::comps_write(&given), body);
        assert!(same_comps(&body));
        if round < 60 {
            (0..body.len()).for_each(|end| assert!(!same_comps(&body[..end])));
        }
        for _ in 0..40 {
            let mut bytes = body.clone();
            if random.below(2) == 0 {
                let mut tree = oracle::read(&body).unwrap();
                rearranged(&mut random, &mut tree);
                bytes = oracle::write(&tree);
            } else {
                spoil(&mut random, &mut bytes);
            }
            if same_comps(&bytes) {
                read += 1;
            } else {
                refused += 1;
            }
        }
    }
    assert!(read > 20_000 && refused > 20_000, "{read} {refused}");
}

fn setting(random: &mut Random) -> comps::Setting {
    let some = |random: &mut Random| random.below(3) > 0;
    let point = |random: &mut Random| (number(random), number(random));
    comps::Setting {
        comps: (0..random.below(4)).map(|_| random.next() as i32).collect(),
        enabled: random.below(2) == 0,
        offset: some(random).then(|| point(random)),
        blend: some(random).then(|| {
            let (opacity, fill) = point(random);
            let finite = |v: f64| {
                if !random.0.is_multiple_of(9) && !v.is_finite() {
                    50.0
                } else {
                    v
                }
            };
            (finite(opacity), finite(fill), MODES[random.below(28)])
        }),
        effects: some(random).then(|| match random.below(3) {
            0 => tree(random, 1).items,
            _ => Reads::new(random.next(), [0, 90][random.below(2)], 0).effects(),
        }),
    }
}

/// A chain's states, every number as its bits and every style as the import makes it: its JSON, or why it makes none.
type States = Vec<(
    Vec<i32>,
    [bool; 2],
    [u64; 4],
    i32,
    Result<Option<String>, String>,
)>;

fn same_chain(shmd: &[u8]) -> Result<bool, String> {
    let bits = |offset: (f64, f64), opacity: f64, fill: f64| {
        [offset.0, offset.1, opacity, fill].map(f64::to_bits)
    };
    let table = styles::read_tables(&[]);
    let chain = styles::comp_chain(shmd, FxColours::Rgb(None), &table);
    let got: Result<Option<States>, String> = chain.map(|chain| {
        chain.map(|states| {
            let state = |s: live::ChainState<Result<Option<LayerStyle>, String>>| {
                let applied = (s.opacity / 100.0).clamp(0.0, 1.0) as f32;
                assert_eq!(s.applied.to_bits(), applied.to_bits());
                (
                    s.comps,
                    [s.visible, s.unread],
                    bits(s.offset, s.opacity, s.fill),
                    s.blend as i32,
                    s.style.map(|style| style.map(|s| s.to_json())),
                )
            };
            states.into_iter().map(state).collect()
        })
    });
    let patterns = PatternTable::default();
    let style = |style: Option<&Descriptor>, fill: f64| {
        effects::comp_style(style, fill, FxColours::Rgb(None), &patterns)
            .map(|style| style.map(|s| s.to_json()))
    };
    let want: Result<Option<States>, String> = comps::chain(shmd, style).map(|chain| {
        chain.map(|states| {
            let state = |s: comps::ChainState<Result<Option<String>, String>>| {
                (
                    s.comps,
                    [s.visible, s.unread],
                    bits(s.offset, s.opacity, s.fill),
                    s.blend as i32,
                    s.style,
                )
            };
            states.into_iter().map(state).collect()
        })
    });
    assert_eq!(got, want, "{shmd:?}");
    assert_eq!(got.is_err(), comps::settings_unreadable(shmd));
    assert_eq!(got.is_err(), styles::settings_unreadable(shmd));
    // And the style each state holds as it lies in the file, whether or not the import makes one of it.
    let held = comps::chain(shmd, |style, _| style.map(oracle::write));
    let held = held.map(|chain| chain.into_iter().flatten().map(|s| s.style).collect());
    assert_eq!(live::comp_chain_styles(shmd), held, "{shmd:?}");
    got.map(|chain| chain.is_some_and(|states| states.iter().any(|s| s.4 != Ok(None))))
}

/// A `shmd` of one `cmls` item around a tree.
fn shmd_of(tree: &Descriptor) -> Vec<u8> {
    crate::psd_comp_records_oracle::framed(oracle::write(tree))
}

#[test]
fn a_records_comp_settings_read_as_the_same_chain() {
    let mut random = Random(41005);
    let (mut styled, mut words) = (0, std::collections::BTreeMap::<String, usize>::new());
    for round in 0..12_000 {
        let settings: Vec<_> = (0..random.below(6)).map(|_| setting(&mut random)).collect();
        let (layer, origin) = (
            random.next() as i32,
            (number(&mut random), number(&mut random)),
        );
        let body = comps::write_shmd(layer, origin, settings);
        styled += usize::from(same_chain(&body).unwrap_or(false));
        if round < 60 {
            (0..body.len()).for_each(|end| {
                let _ = same_chain(&body[..end]);
            });
        }
        let cmls = live_data(&body);
        for _ in 0..40 {
            let mut bytes = body.clone();
            // An empty id among the styles' is four bytes to a reader, so not every body written reads.
            let tree = oracle::read_with_references(&body[cmls..]);
            if let (Ok(mut tree), true) = (tree, random.below(4) > 0) {
                // The settings' own keys gone leave the chain's earlier values.
                for _ in 0..1 + random.below(3) {
                    rearranged(&mut random, &mut tree);
                }
                bytes = shmd_of(&tree);
            } else {
                spoil(&mut random, &mut bytes);
            }
            if let Err(why) = same_chain(&bytes) {
                *words.entry(why).or_default() += 1;
            }
        }
    }
    assert!(styled > 2000, "{styled}");
    for why in [
        "layer comp settings have no layerSettings",
        "layer comp setting is not an object",
        "layer comp setting has no compList",
        "layer comp setting names a non-integer comp",
        "layer comp setting has a non-finite opacity",
        "descriptor key Md has an unrecognized value",
        "descriptor key enab has an unexpected type",
        "descriptor key Lefx has an unexpected type",
        "descriptor key Hrzn has an unexpected type",
    ] {
        assert!(words.get(why).is_some_and(|&n| n > 3), "{why}: {words:#?}");
    }
}

/// Where the `cmls` item's data starts in a body `write_shmd` made.
fn live_data(body: &[u8]) -> usize {
    assert_eq!(&body[4..12], b"8BIMcmls");
    20
}

#[test]
fn every_blend_mode_of_a_comp_is_read_the_same() {
    for mode in MODES {
        let setting = |effects| comps::Setting {
            comps: vec![1],
            enabled: true,
            offset: None,
            blend: Some((25.0, 75.0, mode)),
            effects,
        };
        let body = comps::write_shmd(3, (0.0, -0.0), vec![setting(Some(Vec::new()))]);
        // A fill of 75 % is a style, whatever its effects.
        assert_eq!(same_chain(&body), Ok(true));
        let table = styles::read_tables(&[]);
        let chain = styles::comp_chain(&body, FxColours::Rgb(None), &table);
        let chain = chain.unwrap().unwrap();
        assert_eq!(chain[0].blend, mode);
    }
}
