//! Bitmap and Indexed Color PSD files around their one plane (`blood/bitmap_psd.blood`, `blood/indexed_psd.blood`) against the Rust they replaced: what an open
//! and its report admit, the plane, every sentence, the figures and the whole file.

use doctored_core::blood::probe_small_files as live;
use doctored_core::blood::probe_small_files::LayeredContainer as Kind;

use crate::bitmap_psd_oracle as bitmap;
use crate::indexed_psd_oracle as indexed;
use crate::psd_container_oracle::Container;
use crate::psd_export_encode_oracle::{encode_plane, resource};
use crate::psd_framing_replaced_oracle::LayeredContainer;
use crate::random_bits::Random;

const KINDS: [(Kind, LayeredContainer); 3] = [
    (Kind::Psd, LayeredContainer::Psd),
    (Kind::Psb, LayeredContainer::Psb),
    (Kind::Tiff, LayeredContainer::Tiff),
];

/// A file of either mode, now and then with a field the open refuses.
fn file(r: &mut Random, color: u16) -> Vec<u8> {
    let large = r.below(3) == 0;
    let (w, h) = (1 + r.below(20) as u32, 1 + r.below(6) as u32);
    let channels = [1, 1, 1, 2, 3][r.below(5)];
    let depth = if r.below(40) == 0 {
        [1, 8, 16, 32][r.below(4)]
    } else if color == 0 {
        1
    } else {
        8
    };
    let mut out = b"8BPS".to_vec();
    out.extend([0, if large { 2 } else { 1 }, 0, 0, 0, 0, 0, 0]);
    out.extend((channels as u16).to_be_bytes());
    out.extend([h, w].map(u32::to_be_bytes).concat());
    out.extend([depth, color].map(u16::to_be_bytes).concat());
    let colors = [1, 2, 3, 200, 256][r.below(5).max(r.below(5))];
    let table: Vec<u8> = (0..if color == 0 {
        0
    } else {
        768 - usize::from(r.below(40) == 0)
    })
        .map(|_| r.next() as u8)
        .collect();
    out.extend((table.len() as u32).to_be_bytes());
    out.extend(table);
    let mut resources = resource(1005, &[0, 72, 0, 0, 0, 1, 0, 1, 0, 72, 0, 0, 0, 1, 0, 1]);
    if r.below(4) > 0 {
        resources.extend(resource(1046, &(colors as u16).to_be_bytes()));
        resources.extend(resource(1047, &(r.below(260) as u16).to_be_bytes()));
    }
    if r.below(30) == 0 {
        resources.extend(resource(1046, &[0, 4]));
    }
    out.extend((resources.len() as u32).to_be_bytes());
    out.extend(resources);
    let layers = layer_section(r, large);
    out.extend(layers);
    let row = if color == 0 { w.div_ceil(8) } else { w } as usize;
    let most = if color == 0 || r.below(20) == 0 {
        256
    } else {
        colors
    };
    let samples: Vec<u8> = (0..row * h as usize * channels)
        .map(|i| (r.below(3) * i % most) as u8)
        .collect();
    if r.below(3) == 0 {
        out.extend([0, 0]);
        out.extend(samples);
    } else {
        out.extend(encode_plane(
            &samples,
            row as u32,
            h * channels as u32,
            large,
        ));
    }
    if r.below(30) == 0 {
        out.push(0);
    }
    out
}

/// A layer and mask section: none, an empty one, or a record with a name.
fn layer_section(r: &mut Random, large: bool) -> Vec<u8> {
    let field = |n: usize| {
        if large {
            (n as u64).to_be_bytes().to_vec()
        } else {
            (n as u32).to_be_bytes().to_vec()
        }
    };
    if r.below(2) == 0 {
        return field(0);
    }
    let count = [1i16, -1, 3, 0, i16::MIN][r.below(5)];
    let mut info = count.to_be_bytes().to_vec();
    info.extend([0; 16]);
    let channels = r.below(4);
    info.extend((channels as u16).to_be_bytes());
    info.extend(vec![0; channels * if large { 10 } else { 6 }]);
    info.extend(b"8BIMnorm\xff\0\0\0");
    let name = [
        &b"Index"[..],
        b"index",
        b"",
        b"caf\x8e",
        b"a long layer name",
    ][r.below(5)];
    let (mask, ranges) = (r.below(2) * 20, r.below(3) * 8);
    let mut extra = (mask as u32).to_be_bytes().to_vec();
    extra.extend(vec![1; mask]);
    extra.extend((ranges as u32).to_be_bytes());
    extra.extend(vec![2; ranges]);
    extra.push(name.len() as u8 + u8::from(r.below(9) == 0) * 40);
    extra.extend(name);
    info.extend((extra.len() as u32).to_be_bytes());
    info.extend(extra);
    let info = [&field(info.len())[..], &info].concat();
    [&field(info.len())[..], &info].concat()
}

/// What either side makes of a file.
fn same_read(bytes: &[u8]) -> bool {
    let container = Container::read(bytes);
    let of = |container: &Result<Container<'_>, String>| {
        container.as_ref().map(drop).map_err(String::clone)
    };
    let frames =
        of(&container).and_then(|()| bitmap::composite_frames(container.as_ref().unwrap()));
    assert_eq!(live::bitmap_frames(bytes), frames);
    let plane = of(&container).and_then(|()| bitmap::composite_plane(container.as_ref().unwrap()));
    let got = live::bitmap_plane(bytes);
    assert_eq!(got, plane);
    if let (Ok(got), Ok(want)) = (&got, &plane) {
        assert_eq!(got.capacity(), want.capacity());
    }
    let table =
        of(&container).and_then(|()| indexed::composite_frames(container.as_ref().unwrap()));
    assert_eq!(
        live::indexed_frames(bytes),
        table.map(|t| (t.palette, t.transparent))
    );
    let plane =
        of(&container).and_then(|()| indexed::composite_indices(container.as_ref().unwrap()));
    let read = live::indexed_plane(bytes);
    let room = |plane: &[Vec<u8>]| plane.iter().map(Vec::capacity).sum::<usize>();
    let planes = (read.as_ref().ok(), plane.as_ref().ok());
    if let (Some((palette, _, indices)), Some((table, want))) = planes {
        assert_eq!(
            room(std::slice::from_ref(indices)),
            room(std::slice::from_ref(want))
        );
        assert_eq!(palette.capacity(), table.palette.capacity());
    }
    assert_eq!(
        read,
        plane.map(|(t, indices)| (t.palette, t.transparent, indices))
    );
    let layers = container.map(|container| {
        let info = container.layer_info().ok();
        let name = info.and_then(|info| indexed::first_record_name(info, container.kind.large()));
        (u32::from(indexed::layer_count(&container)), name)
    });
    assert_eq!(live::indexed_layers(bytes), layers);
    got.is_ok() || read.is_ok()
}

#[test]
fn a_one_plane_file_opens_as_it_did() {
    let mut r = Random(4201);
    let mut read = 0;
    for round in 0..40_000 {
        let bytes = file(&mut r, [0, 2, 2][round % 3]);
        read += usize::from(same_read(&bytes));
    }
    assert!(read > 15_000, "{read}");
    for round in 0..12 {
        let bytes = file(&mut r, [0, 2, 2][round % 3]);
        for at in 0..bytes.len() {
            same_read(&bytes[..at]);
        }
        let mut held = bytes.clone();
        // The palette's own bytes are any value, so a few of them stand for all.
        for at in (0..held.len()).filter(|at| !(60..760).contains(at)) {
            for value in [0, 1, 2, 0x7F, 0x80, 0xFF, held[at] ^ 1] {
                let was = std::mem::replace(&mut held[at], value);
                same_read(&held);
                held[at] = was;
            }
        }
    }
    for round in 0..200_000 {
        let mut bytes = file(&mut r, [0, 2, 2][round % 3]);
        for _ in 0..1 + r.below(3) {
            let at = match r.below(3) {
                0 => r.below(26),
                1 => bytes.len() - 1 - r.below(bytes.len().min(80)),
                _ => r.below(bytes.len()),
            };
            bytes[at] = if r.below(2) == 0 {
                r.next() as u8
            } else {
                r.below(4) as u8
            };
        }
        same_read(&bytes);
    }
}

/// The side limit, past what either container's canvas may have, with no composite to read.
#[test]
fn a_side_is_refused_as_it_was() {
    for version in [1, 2] {
        for side in [30_000u32, 30_001, 300_000, 300_001] {
            for [w, h] in [[side, 1], [1, side]] {
                for (depth, color) in [(1u16, 0u16), (8, 2)] {
                    let mut bytes =
                        vec![b'8', b'B', b'P', b'S', 0, version, 0, 0, 0, 0, 0, 0, 0, 1];
                    bytes.extend([h, w].map(u32::to_be_bytes).concat());
                    bytes.extend([depth, color].map(u16::to_be_bytes).concat());
                    bytes.extend([0; 16]);
                    for word in [
                        &[][..],
                        &[0],
                        &[0, 0],
                        &[0, 1],
                        &[0, 2],
                        &[0, 3],
                        &[0, 4],
                        &[1, 0],
                    ] {
                        same_read(&[&bytes[..], word].concat());
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------- the sentences --

#[test]
fn the_sentences_and_the_figures_are_the_same() {
    for channels in 0..=60u16 {
        assert_eq!(
            live::import_losses(channels.into(), false),
            bitmap::import_losses(channels)
        );
        assert_eq!(
            live::import_losses(channels.into(), true),
            indexed::import_losses(channels)
        );
    }
    let sides = [
        1,
        29_999,
        30_000,
        30_001,
        299_999,
        300_000,
        300_001,
        u32::MAX,
    ];
    for (kind, named) in KINDS {
        for w in sides {
            for h in sides {
                let case = format!("{kind:?} {w} {h}");
                assert_eq!(
                    live::export_refusal(kind, [w, h], false),
                    bitmap::export_refusal(named, (w, h)),
                    "{case}"
                );
                assert_eq!(
                    live::export_refusal(kind, [w, h], true),
                    indexed::export_refusal(named, (w, h)),
                    "{case}"
                );
            }
        }
    }
    for facts in 0..64u32 {
        let has = |bit: u32| facts & bit != 0;
        let layers = usize::from(has(32));
        for profile in [
            None,
            Some(""),
            Some("Dot Gain 20%"),
            Some("grå “x” \u{1F3A8}"),
        ] {
            let [losses, observations] = live::bitmap_export_words(facts, profile);
            assert_eq!(
                losses,
                bitmap::export_losses([has(1), has(2), has(8)], profile)
            );
            assert_eq!(observations.len(), layers);
        }
        for channels in [0, 1, 52, usize::MAX] {
            let [losses, observations] = live::indexed_export_words(facts, channels);
            let held = [has(1), has(2), has(4), has(8), has(16)];
            assert_eq!(losses, indexed::export_losses(held, channels));
            assert_eq!(observations.len(), layers);
        }
    }
    let mut r = Random(4202);
    let edges = [0, 1, 127, 128, 129, 1024, 30_000, 300_000, u32::MAX];
    for round in 0..200_000 {
        let mut side = || {
            if r.below(4) == 0 {
                edges[r.below(9)]
            } else {
                (r.next() >> (32 + r.below(32))) as u32
            }
        };
        let (w, h, resources) = (side(), side(), side() as usize);
        let large = round % 2 == 0;
        let case = format!("{w} {h} {large} {resources}");
        assert_eq!(
            live::bitmap_figures([w, h], large, resources),
            bitmap::figures((w, h), large, resources as u64),
            "{case}"
        );
        assert_eq!(
            live::indexed_figures([w, h], large, resources),
            indexed::figures((w, h), large, resources as u64),
            "{case}"
        );
    }
}

// --------------------------------------------------------------- the files --

#[test]
fn a_file_is_the_same_bytes_and_reads_back() {
    let mut r = Random(4203);
    for round in 0..20_000 {
        let large = round % 2 == 0;
        let (w, h) = (1 + r.below(70) as u32, 1 + r.below(9) as u32);
        let shared = resource(1005, &vec![1; r.below(40)]);
        let row = w.div_ceil(8) as usize;
        let packed: Vec<u8> = (0..row * h as usize)
            .map(|i| {
                if r.below(3) == 0 {
                    r.next() as u8
                } else {
                    (i / 9) as u8
                }
            })
            .collect();
        let got = live::bitmap_file([w, h], large, &shared, &packed).unwrap();
        let want = bitmap::file((w, h), large, &shared, &packed).unwrap();
        assert_eq!(
            (&got, got.capacity()),
            (&want, want.capacity() - 8 + if large { 8 } else { 4 })
        );
        let back = live::bitmap_plane(&got).unwrap();
        let clear = |plane: &[u8]| -> Vec<bool> {
            (0..h as usize)
                .flat_map(|y| (0..w as usize).map(move |x| (y, x)))
                .map(|(y, x)| plane[y * row + x / 8] & 0x80 >> (x % 8) != 0)
                .collect()
        };
        assert_eq!(clear(&back), clear(&packed));

        let colors = [2, 3, 5, 255, 256][r.below(5)];
        let palette: Vec<[u8; 3]> = (0..colors)
            .map(|_| [r.next() as u8, r.next() as u8, r.next() as u8])
            .collect();
        let transparent = [None, Some(0), Some((colors - 1) as u8)][r.below(3)];
        let indices: Vec<u8> = (0..(w * h) as usize)
            .map(|i| {
                if r.below(3) == 0 {
                    r.below(colors) as u8
                } else {
                    (i / 9 % colors) as u8
                }
            })
            .collect();
        let got =
            live::indexed_file([w, h], large, &shared, &palette, transparent, &indices).unwrap();
        let want =
            indexed::file((w, h), large, &shared, (&palette, transparent), &indices).unwrap();
        assert_eq!((&got, got.capacity()), (&want, want.capacity()));
        assert_eq!(
            live::indexed_plane(&got),
            Ok((palette, transparent, indices))
        );
        let [worst, _] = live::indexed_figures([w, h], large, shared.len()).unwrap();
        assert!(got.len() as u64 <= worst);
    }
    // The resources' one 32-bit field, from both sides; a table's own two are 28 bytes of it.
    let most = u32::MAX as usize;
    let why = Some("PSD image resources exceed the format's 4 GiB section".to_string());
    for (resources, indexed, refused) in [
        (most, false, false),
        (most + 1, false, true),
        (most - 28, true, false),
        (most - 27, true, true),
    ] {
        assert_eq!(
            live::resources_refusal(resources, indexed),
            why.clone().filter(|_| refused)
        );
    }
}

#[test]
fn every_palette_and_transparent_index_is_written_and_read_back() {
    let mut r = Random(4204);
    for colors in 1..=256usize {
        let palette: Vec<[u8; 3]> = (0..colors)
            .map(|_| [r.next() as u8, r.next() as u8, r.next() as u8])
            .collect();
        let any = (r.below(colors)) as u8;
        for transparent in [None, Some(0), Some(any), Some((colors - 1) as u8)] {
            let indices = [0, any, (colors - 1) as u8];
            let got = live::indexed_file([3, 1], false, &[], &palette, transparent, &indices);
            let want = indexed::file((3, 1), false, &[], (&palette, transparent), &indices);
            assert_eq!(got, want, "{colors} {transparent:?}");
            // The writer takes the palette it is given; an open holds it to 2 colours at least.
            let want = if colors == 1 {
                Err("an Indexed Color palette holds 2 to 256 colours".to_owned())
            } else {
                Ok((palette.clone(), transparent, indices.to_vec()))
            };
            assert_eq!(live::indexed_plane(&got.unwrap()), want);
        }
    }
}
