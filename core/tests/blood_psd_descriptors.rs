//! Photoshop's descriptor structure, and the layer comps written in it, in `blood/` against the Rust they replaced
//! (`common/psd_descriptor_oracle.rs`, `common/psd_comp_records_replaced_oracle.rs`): every tree and every refusal's words over bodies of
//! every item type, cut at every length, with every four bytes of them at each length's and count's edges, and spoilt; each cap from
//! both sides; and the bytes written of every tree.

use doctored_core::blood::probe_psd as live;
use live::BlendMode;

use crate::psd_comp_records_replaced_oracle as comps;
use crate::psd_descriptor_oracle::{self as oracle, Descriptor, Item, RefItem};
use crate::random_bits::Random;
use crate::tiff_inputs::spoil;

// ---------------------------------------------------------------- the trees --

/// An oracle's tree as the core's own.
fn live_tree(d: &Descriptor) -> live::Descriptor {
    live::Descriptor {
        class: d.class.clone(),
        items: live_items(&d.items),
    }
}

fn live_items(items: &[(Vec<u8>, Item)]) -> Vec<(Vec<u8>, live::Item)> {
    items
        .iter()
        .map(|(key, item)| (key.clone(), live_item(item)))
        .collect()
}

fn live_item(item: &Item) -> live::Item {
    match item {
        Item::Long(v) => live::Item::Long(*v),
        Item::Double(v) => live::Item::Double(*v),
        Item::Bool(v) => live::Item::Bool(*v),
        Item::Text(v) => live::Item::Text(v.clone()),
        Item::Object(v) => live::Item::Object(live_tree(v)),
        Item::Unit(unit, v) => live::Item::Unit(*unit, *v),
        Item::Enum(a, b) => live::Item::Enum(a.clone(), b.clone()),
        Item::EnumStringId(a, b) => live::Item::EnumStringId(a.clone(), b.clone()),
        Item::List(v) => live::Item::List(v.iter().map(live_item).collect()),
        Item::Other => live::Item::Other,
        Item::Reference(v) => live::Item::Reference(v.iter().map(live_reference).collect()),
    }
}

fn live_reference(item: &RefItem) -> live::RefItem {
    match item {
        RefItem::Other => live::RefItem::Other,
        RefItem::Enumerated { class, kind, value } => live::RefItem::Enumerated {
            class: class.clone(),
            kind: kind.clone(),
            value: value.clone(),
        },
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

/// Reads `bytes` each way, and holds the port's trees and words to the oracle's. A tree's doubles are compared by the bits it is
/// written back with.
fn same(bytes: &[u8]) -> bool {
    let shown = |tree: &live::Descriptor| {
        (
            format!("{tree:?}"),
            live::descriptor_write(tree, &[*b"list"]),
        )
    };
    let wanted = |tree: &Descriptor| {
        let written = oracle::write_with_string_ids(tree, &[*b"list"]);
        (format!("{tree:?}"), written)
    };
    let got = live::descriptor_read(bytes).map(|(d, used)| (shown(&d), used));
    let want = oracle::read_prefix(bytes).map(|(d, used)| (wanted(&d), used));
    assert_eq!(got, want, "{bytes:?}");
    let got = live::descriptor_read_with_references(bytes).map(|d| shown(&d));
    let want = oracle::read_with_references(bytes).map(|d| wanted(&d));
    assert_eq!(got, want, "{bytes:?}");
    got.is_ok()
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
        assert!(live::descriptor_read_whole(&body).is_err());
        let read = live::descriptor_read_with_references(&body);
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
            assert_eq!(live::descriptor_write(&live_tree(&whole), &[]), body);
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
    let mut random = Random(41003);
    for round in 0..30_000 {
        let tree = tree(&mut random, round % 5);
        let ids: Vec<[u8; 4]> = [*b"list", *b"Comp", *b"null"][..random.below(4)].to_vec();
        let got = live::descriptor_write(&live_tree(&tree), &ids);
        assert_eq!(got, oracle::write_with_string_ids(&tree, &ids), "{tree:?}");
        same(&got);
    }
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
        effects: some(random).then(|| tree(random, 1).items),
    }
}

fn live_setting(s: &comps::Setting) -> live::Setting {
    live::Setting {
        comps: s.comps.clone(),
        enabled: s.enabled,
        offset: s.offset,
        blend: s.blend,
        effects: s.effects.as_deref().map(live_items),
    }
}

/// A chain's states, every number as its bits and every style as the codec writes it.
type States = Vec<(Vec<i32>, [bool; 2], [u64; 5], i32, Option<Vec<u8>>)>;

fn same_chain(shmd: &[u8]) -> Result<bool, String> {
    let got: Result<Option<States>, String> = live::comp_chain(shmd).map(|chain| {
        chain.map(|states| {
            let state = |s: live::ChainState<(Option<Vec<u8>>, u64)>| {
                let numbers = [s.offset.0, s.offset.1, s.opacity, s.fill].map(f64::to_bits);
                let [h, v, opacity, fill] = numbers;
                let (style, at) = s.style;
                let numbers = [h, v, opacity, fill, at];
                (
                    s.comps,
                    [s.visible, s.unread],
                    numbers,
                    s.blend as i32,
                    style,
                )
            };
            states.into_iter().map(state).collect()
        })
    });
    let style = |style: Option<&Descriptor>, fill: f64| (style.map(oracle::write), fill.to_bits());
    let want: Result<Option<States>, String> = comps::chain(shmd, style).map(|chain| {
        chain.map(|states| {
            let state = |s: comps::ChainState<(Option<Vec<u8>>, u64)>| {
                let numbers = [s.offset.0, s.offset.1, s.opacity, s.fill].map(f64::to_bits);
                let [h, v, opacity, fill] = numbers;
                let (style, at) = s.style;
                let numbers = [h, v, opacity, fill, at];
                (
                    s.comps,
                    [s.visible, s.unread],
                    numbers,
                    s.blend as i32,
                    style,
                )
            };
            states.into_iter().map(state).collect()
        })
    });
    assert_eq!(got, want, "{shmd:?}");
    assert_eq!(got.is_err(), comps::settings_unreadable(shmd));
    got.map(|chain| chain.is_some_and(|states| states.iter().any(|s| s.4.is_some())))
}

/// A `shmd` of one `cmls` item around a tree.
fn shmd_of(tree: &Descriptor) -> Vec<u8> {
    crate::psd_comp_records_oracle::framed(oracle::write(tree))
}

#[test]
fn a_records_comp_settings_read_as_the_same_chain_and_are_written_the_same() {
    let mut random = Random(41005);
    let (mut styled, mut words) = (0, std::collections::BTreeMap::<String, usize>::new());
    for round in 0..12_000 {
        let settings: Vec<_> = (0..random.below(6)).map(|_| setting(&mut random)).collect();
        let (layer, origin) = (
            random.next() as i32,
            (number(&mut random), number(&mut random)),
        );
        let given = settings.iter().map(live_setting).collect();
        let body = comps::write_shmd(layer, origin, settings);
        assert_eq!(live::comp_write_shmd(layer, origin, given), body);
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
fn every_blend_mode_of_a_comp_is_written_and_read_the_same() {
    for mode in MODES {
        let setting = |effects| comps::Setting {
            comps: vec![1],
            enabled: true,
            offset: None,
            blend: Some((25.0, 75.0, mode)),
            effects,
        };
        let given = vec![live_setting(&setting(Some(Vec::new())))];
        let body = comps::write_shmd(3, (0.0, -0.0), vec![setting(Some(Vec::new()))]);
        assert_eq!(live::comp_write_shmd(3, (0.0, -0.0), given), body);
        assert_eq!(same_chain(&body), Ok(true));
        let chain = live::comp_chain(&body).unwrap().unwrap();
        assert_eq!(chain[0].blend, mode);
    }
}
