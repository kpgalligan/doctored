//! A PSD's planes, masks and feature markers in `blood/` against the Rust they replaced
//! (`common/psd_{zip,layer_pixels,raster_masks,feature_markers}_oracle.rs`): the prediction of every row both ways, every channel's framing and
//! samples, what each mask body is, the decode envelope, and what every run of blocks discloses, with every refusal's words, over whole
//! channels, channels cut at every length and spoilt ones, and each cap from both sides.

use doctored_core::blood::probe_psd as live;
use doctored_core::psd_zip as live_zip;
use live::VectorMaskRole as Role;

use crate::psd_feature_markers_oracle::FeatureMarkers;
use crate::psd_layer_pixels_oracle as pixels;
use crate::psd_raster_masks_oracle as masks;
use crate::psd_zip_oracle as zip;
use crate::random_bits::Random;
use crate::tiff_inputs::spoil;

fn bytes(random: &mut Random, len: usize) -> Vec<u8> {
    (0..len).map(|_| random.next() as u8).collect()
}

// ---------------------------------------------------------------------- ZIP --

#[test]
fn a_predicted_plane_is_undone_and_made_the_same() {
    let mut random = Random(41201);
    let mut read = 0;
    for _ in 0..12_000 {
        let sample_bytes = [1, 2, 4][random.below(3)];
        // Now and then a row that is no whole samples.
        let row_bytes = random.below(9) * sample_bytes + random.below(9) / 8;
        let rows = random.below(6);
        let plane = bytes(&mut random, row_bytes * rows);
        let encoded = miniz_oxide::deflate::compress_to_vec_zlib(&plane, 1);
        let unpack = [
            live_zip::unpack_zip8 as fn(&[u8], usize, usize, bool) -> Result<Vec<u8>, String>,
            live_zip::unpack_zip16,
            live_zip::unpack_zip32,
        ];
        let wanted = [
            zip::unpack_zip8 as fn(&[u8], usize, usize, bool) -> Result<Vec<u8>, String>,
            zip::unpack_zip16,
            zip::unpack_zip32,
        ];
        let which = sample_bytes / 2;
        let mut same = |encoded: &[u8], row_bytes: usize, rows: usize| {
            for predicted in [false, true] {
                let got = unpack[which](encoded, row_bytes, rows, predicted);
                let want = wanted[which](encoded, row_bytes, rows, predicted);
                assert_eq!(got, want, "{encoded:?} {row_bytes} {rows}");
                read += usize::from(got.is_ok());
                let form = (row_bytes, rows, sample_bytes, predicted);
                assert_eq!(
                    live::unpack_zip_rows(encoded, form.0, form.1, form.2, form.3),
                    zip::unpack_zip_rows(encoded, form.0, form.1, form.2, form.3),
                );
            }
        };
        same(&encoded, row_bytes, rows);
        same(&encoded, row_bytes, rows + 1);
        same(&encoded, row_bytes, rows.saturating_sub(1));
        same(&encoded, usize::MAX / 2, 3);
        for end in 0..encoded.len().min(20) {
            same(&encoded[..end], row_bytes, rows);
        }
        for _ in 0..6 {
            let mut bytes = encoded.clone();
            spoil(&mut random, &mut bytes);
            same(&bytes, row_bytes, rows);
        }
        let width = 1 + random.below(9);
        let samples = bytes(&mut random, 4 * width * rows);
        let got = live::zip_predicted32(&samples, width);
        assert_eq!(got, zip::zip_predicted32(&samples, width));
        assert_eq!(
            live_zip::unpack_zip32(&got, 4 * width, rows, true),
            Ok(samples)
        );
    }
    assert!(read > 20_000, "{read}");
    for head in 0..=u16::MAX {
        let head = head.to_be_bytes();
        assert_eq!(live::zip_header(&head), zip::validate_zip_header(&head));
    }
    for short in [&[][..], &[0x78]] {
        assert_eq!(live::zip_header(short), zip::validate_zip_header(short));
    }
}

// ------------------------------------------------------------- the channels --

fn packbits(random: &mut Random, row: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < row.len() {
        if row.len() - at > 1 && row[at] == row[at + 1] {
            out.extend([255, row[at]]);
            at += 2;
        } else {
            let count = (1 + random.below(4)).min(row.len() - at);
            out.push(count as u8 - 1);
            out.extend(&row[at..at + count]);
            at += count;
        }
        if random.below(20) == 0 {
            out.push(128);
        }
    }
    out
}

/// A channel's bytes from its compression word on, of `rows` rows.
fn channel(random: &mut Random, rows: usize, row_bytes: usize, large: bool) -> Vec<u8> {
    let mut plane = bytes(random, rows * row_bytes);
    if random.below(3) == 0 {
        plane.iter_mut().for_each(|b| *b &= 1);
    }
    let word = if random.below(40) == 0 {
        4
    } else {
        random.below(4) as u16
    };
    let mut out = word.to_be_bytes().to_vec();
    match word {
        1 => {
            let rows: Vec<_> = if row_bytes == 0 {
                vec![Vec::new(); rows]
            } else {
                plane
                    .chunks(row_bytes)
                    .map(|row| packbits(random, row))
                    .collect()
            };
            for row in &rows {
                let count = (row.len() as u32).to_be_bytes();
                out.extend(&count[if large { 0 } else { 2 }..]);
            }
            out.extend(rows.concat());
        }
        2 | 3 => out.extend(miniz_oxide::deflate::compress_to_vec_zlib(&plane, 1)),
        _ => out.extend(plane),
    }
    out
}

/// A record's rectangle and its channels.
type Record = ([i32; 4], Vec<(i16, Vec<u8>)>, bool);

fn record(random: &mut Random, color: u16, sample_bytes: usize) -> Record {
    let large = random.below(3) == 0;
    let (w, h) = match random.below(8) {
        0 => (0, 0),
        _ => (random.below(7), random.below(6)),
    };
    let (top, left) = (random.below(9) as i32 - 4, random.below(9) as i32 - 4);
    let bounds = [top, left, top + h as i32, left + w as i32];
    let last = [3, 1, 3, 3, 4][usize::from(color)];
    let mut kinds: Vec<i16> = (-1..last).collect();
    match random.below(12) {
        0 => drop(kinds.remove(random.below(kinds.len()))),
        1 => kinds.push(last),
        2 => kinds.push(-2),
        3 => kinds.push(0),
        4 | 5 => drop(kinds.remove(0)),
        _ => {}
    }
    let empty = w == 0 && h == 0;
    let (rows, row_bytes) = if empty { (0, 0) } else { (h, w * sample_bytes) };
    let channels = kinds
        .into_iter()
        .map(|kind| (kind, channel(random, rows, row_bytes, large)));
    (bounds, channels.collect(), large)
}

fn live_layer(r: &Record) -> live::LayerPixels<'_> {
    live::LayerPixels {
        bounds: r.0,
        channels: r
            .1
            .iter()
            .map(|(kind, bytes)| live::Channel { kind: *kind, bytes })
            .collect(),
        large: r.2,
    }
}

fn oracle_layer(r: &Record) -> pixels::LayerPixels<'_> {
    pixels::LayerPixels {
        bounds: r.0,
        channels: r
            .1
            .iter()
            .map(|(kind, bytes)| pixels::Channel { kind: *kind, bytes })
            .collect(),
        large: r.2,
    }
}

/// Holds one record's admission and, once it is admitted, its samples to the oracle's, and answers whether it decoded.
fn same_record(r: &Record, color: u16, sample_bytes: usize) -> bool {
    let (got, want) = (live_layer(r), oracle_layer(r));
    assert_eq!(got.is_empty(), want.is_empty());
    assert_eq!(got.dimensions(), want.dimensions());
    let admitted = got.validate(color, sample_bytes as u64);
    assert_eq!(admitted, want.validate(color, sample_bytes as u64), "{r:?}");
    // A kind past the colours is no pixel's component: the Rust panicked on it, as the port does. No import lets one come so far.
    if admitted.is_err() || r.1.iter().any(|(kind, _)| *kind > 3) {
        return false;
    }
    let decoded = match (color, sample_bytes) {
        (4, _) => {
            let made = got.decode_cmyk(sample_bytes);
            assert_eq!(made, want.decode_cmyk(sample_bytes), "{r:?}");
            made.is_ok()
        }
        (1, 1 | 2) => {
            let made = got.decode_gray(sample_bytes);
            assert_eq!(made, want.decode_gray(sample_bytes), "{r:?}");
            made.is_ok()
        }
        (_, 2) => {
            let made = got.decode16();
            assert_eq!(made, want.decode16(), "{r:?}");
            made.is_ok()
        }
        _ => true,
    };
    if sample_bytes == 1 && color != 4 {
        assert_eq!(got.decode(color), want.decode(color), "{r:?}");
    }
    if let Ok((w, h)) = got.dimensions() {
        for (_, bytes) in r.1.iter().filter(|(kind, _)| *kind >= -1) {
            let (row_bytes, h) = (w as usize * sample_bytes, h as usize);
            assert_eq!(
                live::plane_bytes(bytes, row_bytes, h, sample_bytes, r.2),
                pixels::plane_bytes(bytes, row_bytes, h, sample_bytes, r.2),
            );
        }
    }
    decoded
}

#[test]
fn a_records_channels_are_admitted_and_decoded_the_same() {
    let mut random = Random(41202);
    let (mut whole, mut spoilt) = (0, 0);
    for round in 0..12_000 {
        let color = [1, 3, 4][random.below(3)];
        let sample_bytes = [1, 2, 4][random.below(if color == 4 { 2 } else { 3 })];
        let made = record(&mut random, color, sample_bytes);
        whole += usize::from(same_record(&made, color, sample_bytes));
        if round < 400 {
            for at in 0..made.1.len() {
                for end in 0..made.1[at].1.len() {
                    let mut cut = made.clone();
                    cut.1[at].1.truncate(end);
                    same_record(&cut, color, sample_bytes);
                }
            }
        }
        for _ in 0..20 {
            let mut other = made.clone();
            if random.below(6) == 0 {
                let edge = [i32::MIN, i32::MAX, 30_000, 30_001, 300_000, 300_001, 0, -1];
                other.0[random.below(4)] = edge[random.below(8)];
            } else if !other.1.is_empty() {
                let at = random.below(other.1.len());
                spoil(&mut random, &mut other.1[at].1);
            }
            spoilt += usize::from(same_record(&other, color, sample_bytes));
        }
    }
    assert!(whole > 4000 && spoilt > 20_000, "{whole} {spoilt}");
}

#[test]
fn a_rectangles_sides_and_pixels_hold_from_both_sides() {
    for large in [false, true] {
        for (w, h) in [
            (29_999, 1),
            (30_000, 1),
            (30_001, 1),
            (1, 30_000),
            (1, 30_001),
            (300_000, 1),
            (300_001, 1),
            (1, 300_001),
            (10_000, 10_000),
            (10_000, 10_001),
            (0, 1),
            (1, 0),
            (-1, 1),
            (i32::MAX, 1),
        ] {
            for at in [0, -7, i32::MIN] {
                let r = (
                    [at, at, at.wrapping_add(h), at.wrapping_add(w)],
                    Vec::new(),
                    large,
                );
                same_record(&r, 3, 1);
            }
        }
        same_record(
            &([i32::MIN, i32::MIN, i32::MAX, i32::MAX], Vec::new(), large),
            3,
            1,
        );
    }
}

// ------------------------------------------------------------- the envelope --

fn peak(random: &mut Random) -> [u64; 9] {
    std::array::from_fn(|_| match random.below(5) {
        0 => 0,
        1 => u64::MAX >> random.below(6),
        _ => random.next() >> (20 + random.below(40)),
    })
}

#[test]
fn a_decodes_envelope_is_forecast_and_held_the_same() {
    let mut random = Random(41203);
    for _ in 0..200_000 {
        let [source_bytes, metadata_bytes, pixels, mask_pixels, largest, encoded, canvas_pixels, sample_bytes, planes] =
            peak(&mut random);
        let got = live::peak_forecast(live::PeakInputs {
            source_bytes,
            metadata_bytes,
            pixels,
            mask_pixels,
            largest,
            encoded,
            canvas_pixels,
            sample_bytes,
            planes,
        });
        let want = pixels::peak_forecast(pixels::PeakInputs {
            source_bytes,
            metadata_bytes,
            pixels,
            mask_pixels,
            largest,
            encoded,
            canvas_pixels,
            sample_bytes,
            planes,
        });
        assert_eq!(got, want);
    }
    let envelope = live::import_envelope_bytes();
    let (mut held, mut met) = (0, [0; 4]);
    for _ in 0..60_000 {
        let side = |random: &mut Random| [10, 1000, 9999, 10_000, 10_001, 30_001][random.below(6)];
        let layers: Vec<Record> = (0..random.below(7))
            .map(|_| {
                let (w, h) = (side(&mut random), side(&mut random));
                let (w, h) = if random.below(5) == 0 { (0, 0) } else { (w, h) };
                let channels = (0..random.below(4)).map(|kind| {
                    let len = random.below(40);
                    (kind as i16, vec![0; len])
                });
                ([0, 0, h, w], channels.collect(), random.below(2) == 0)
            })
            .collect();
        let flags: [Vec<bool>; 2] = std::array::from_fn(|_| {
            let count = (layers.len() + random.below(2)).saturating_sub(random.below(2));
            (0..count).map(|_| random.below(5) == 0).collect()
        });
        let flags = [&flags[0][..], &flags[1]];
        let groups = random.below(3);
        // Scratch that puts the peak just about the envelope.
        let canvas = [1, 1_000_000, 100_000_000][random.below(3)];
        let sizes = [
            random.below(1 << 20) as u64,
            99,
            canvas,
            1 + random.below(2) as u64,
            4,
            0,
        ];
        let budget = [
            random.below(1 << 24) as u64,
            random.below(1 << 24) as u64,
            7,
        ];
        let mut same = |scratch: u64| {
            let [source, metadata, canvas, sample_bytes, planes, _] = sizes;
            let got_layers: Vec<_> = layers.iter().map(live_layer).collect();
            let want_layers: Vec<_> = layers.iter().map(oracle_layer).collect();
            let [pixels_, largest, encoded] = budget;
            let got = live::admit(
                &got_layers,
                flags,
                groups,
                [source, metadata, canvas, sample_bytes, planes, scratch],
                live::MaskBudget {
                    pixels: pixels_,
                    largest,
                    encoded,
                },
            );
            let want = pixels::admit(
                &want_layers,
                flags[0],
                flags[1],
                groups,
                source as usize,
                metadata as usize,
                canvas,
                masks::MaskBudget {
                    pixels: pixels_,
                    largest,
                    encoded,
                },
                sample_bytes,
                planes,
                scratch,
                envelope,
            );
            assert_eq!(got, want);
            met[match &got {
                Ok(()) => 0,
                Err(why) if why.contains("envelope") => 1,
                Err(why) if why.contains("400 MP") => 2,
                Err(_) => 3,
            }] += 1;
            got.is_ok()
        };
        if same(0) {
            held += 1;
            // The most scratch that fits, by halves, and one more.
            let (mut fits, mut past) = (0, envelope + 1);
            while past - fits > 1 {
                let middle = fits + (past - fits) / 2;
                *if same(middle) { &mut fits } else { &mut past } = middle;
            }
        }
        same(u64::MAX);
        if held > 300 && met.iter().all(|&n| n > 50) {
            break;
        }
    }
    assert!(held > 300 && met.iter().all(|&n| n > 50), "{held} {met:?}");
}

// --------------------------------------------------------------- the masks --

fn mask_body(random: &mut Random) -> Vec<u8> {
    let side = |random: &mut Random| match random.below(9) {
        0 => [i32::MIN, i32::MAX, 30_001, -1][random.below(4)],
        _ => random.below(5) as i32,
    };
    let rectangle = |random: &mut Random, out: &mut Vec<u8>| {
        let (top, left) = (side(random), side(random));
        let (h, w) = if random.below(3) == 0 {
            (0, 0)
        } else {
            (side(random), side(random))
        };
        for v in [top, left, top.wrapping_add(h), left.wrapping_add(w)] {
            out.extend(v.to_be_bytes());
        }
    };
    let outside = |random: &mut Random| [0, 255, 255, 0, 1, 254][random.below(6)];
    let flags = |random: &mut Random| match random.below(4) {
        0 => random.next() as u8,
        1 => 8 | random.below(4) as u8,
        _ => random.below(4) as u8,
    };
    let mut out = Vec::new();
    rectangle(random, &mut out);
    out.extend([outside(random), flags(random)]);
    if random.below(2) == 0 {
        out.extend([0, 0]);
    } else {
        out.extend([flags(random), outside(random)]);
        rectangle(random, &mut out);
    }
    match random.below(9) {
        0 => out.clear(),
        1 => out.truncate(random.below(37)),
        2 => out.extend([0; 5]),
        _ => {}
    }
    out
}

const ROLES: [(Role, masks::VectorMaskRole); 4] = [
    (Role::None, masks::VectorMaskRole::None),
    (Role::Carried, masks::VectorMaskRole::Carried),
    (Role::Rendered, masks::VectorMaskRole::Rendered),
    (Role::Baked, masks::VectorMaskRole::Baked),
];

#[test]
fn a_records_mask_is_classified_and_decoded_the_same() {
    let mut random = Random(41204);
    let mut met = std::collections::BTreeMap::<String, usize>::new();
    let (mut decoded, mut framed) = (0, 0);
    for _ in 0..120_000 {
        let body = mask_body(&mut random);
        let large = random.below(3) == 0;
        let sample_bytes = [1, 2, 4][random.below(3)];
        let number = |at: usize| {
            let four = body.get(at..at + 4).map(|b| b.try_into().unwrap());
            four.map_or(0, i32::from_be_bytes)
        };
        let size = |at: usize| {
            let side = |a: i32, b: i32| (i64::from(b) - i64::from(a)).clamp(0, 9) as usize;
            (
                side(number(at), number(at + 8)),
                side(number(at + 4), number(at + 12)),
            )
        };
        let mut channels = Vec::new();
        for kind in [0, -2, -3, -2] {
            if random.below(3) > 0 {
                let (h, w) = size(if kind == -3 { 20 } else { 0 });
                let mut bytes = channel(&mut random, h, w * sample_bytes, large);
                match random.below(12) {
                    0 => spoil(&mut random, &mut bytes),
                    1 => bytes.truncate(random.below(4)),
                    _ => {}
                }
                channels.push((kind, bytes));
            }
        }
        let advanced = random.below(9) == 0;
        let (role, wanted) = ROLES[random.below(4)];
        let given: Vec<_> = channels
            .iter()
            .map(|(kind, bytes)| live::Channel { kind: *kind, bytes })
            .collect();
        let held: Vec<_> = channels
            .iter()
            .map(|(kind, bytes)| pixels::Channel { kind: *kind, bytes })
            .collect();
        let got = live::MaskRecord::classify(&body, &given, advanced, large, role).unwrap();
        let want = masks::MaskRecord::classify(&body, &held, advanced, large, wanted).unwrap();
        assert_eq!(
            format!("{got:?}"),
            format!("{want:?}"),
            "{body:?} {channels:?}"
        );
        assert_eq!(got.present(), want.present());
        let name = match &got {
            live::MaskRecord::Dropped(why) => (*why).to_string(),
            live::MaskRecord::Ordinary(mask) if mask_rendered(mask) => "rendered".into(),
            other => format!("{other:?}").split('(').next().unwrap().to_string(),
        };
        *met.entry(name).or_default() += 1;

        let admitted = got.validate(sample_bytes as u64);
        assert_eq!(
            admitted,
            want.validate(sample_bytes as u64),
            "{body:?} {channels:?}"
        );
        let (mut budget, mut kept) = (live::MaskBudget::default(), masks::MaskBudget::default());
        assert_eq!(budget.add(got, 12), kept.add(want, 12));
        assert_eq!(format!("{budget:?}"), format!("{kept:?}"));
        if admitted.is_err() {
            continue;
        }
        framed += 1;
        let typed = got.attach_typed(sample_bytes).map(|mask| {
            mask.map(|m| {
                let (w, h) = m.plane().dimensions();
                (w, h, m.plane().samples())
            })
        });
        assert_eq!(
            typed,
            want.attach_typed(sample_bytes),
            "{body:?} {channels:?}"
        );
        decoded += usize::from(typed.is_ok_and(|mask| mask.is_some()));
        assert_eq!(
            got.align_box((5, 4), sample_bytes),
            want.align_box((5, 4), sample_bytes),
        );
    }
    assert!(framed > 50_000 && decoded > 3000, "{framed} {decoded}");
    assert!(met.len() == 13 && met.values().all(|&n| n > 50), "{met:#?}");
}

fn mask_rendered(mask: &impl std::fmt::Debug) -> bool {
    format!("{mask:?}").contains("rendered: true")
}

#[test]
fn a_float_masks_coverage_is_the_same_at_every_edge() {
    let mut random = Random(41205);
    // A 1-row mask of big-endian f32, every code of a u16 and about it, and any bits at all.
    let mut values: Vec<u32> = Vec::new();
    for code in 0..=65535u32 {
        for half in [0.0, 0.5] {
            let v = ((f64::from(code) + half) / 65535.0) as f32;
            values.extend([v.to_bits(), v.to_bits() + 1, v.to_bits().saturating_sub(1)]);
        }
    }
    values.extend((0..200_000).map(|_| random.next() as u32));
    values.extend(crate::random_bits::EDGES.map(f32::to_bits));
    for run in values.chunks(30_000) {
        let mut body = Vec::new();
        for v in [0, 0, 1, run.len() as i32] {
            body.extend(v.to_be_bytes());
        }
        body.extend([0, 0, 0, 0]);
        let mut bytes = vec![0, 0];
        bytes.extend(run.iter().flat_map(|v| v.to_be_bytes()));
        let given = [live::Channel {
            kind: -2,
            bytes: &bytes,
        }];
        let held = [pixels::Channel {
            kind: -2,
            bytes: &bytes,
        }];
        let none = ROLES[0];
        let got = live::MaskRecord::classify(&body, &given, false, false, none.0).unwrap();
        let want = masks::MaskRecord::classify(&body, &held, false, false, none.1).unwrap();
        let got = got.attach_typed(4).unwrap().unwrap().plane().samples();
        assert_eq!(got, want.attach_typed(4).unwrap().unwrap().2);
    }
}

#[test]
fn the_masks_budget_holds_from_both_sides() {
    const MOST: u64 = 6_800_000_000;
    let cases = [
        vec![MOST],
        vec![MOST + 1],
        vec![MOST - 5, 5, 1],
        vec![u64::MAX, 1],
        vec![1, u64::MAX, 3],
    ];
    for canvases in cases {
        let (mut got, mut want) = (live::MaskBudget::default(), masks::MaskBudget::default());
        for canvas in canvases {
            let made = got.add(live::MaskRecord::FromPath, canvas);
            assert_eq!(made, want.add(masks::MaskRecord::FromPath, canvas));
            assert_eq!(format!("{got:?}"), format!("{want:?}"));
        }
    }
}

// --------------------------------------------------------------- the markers --

const KEYS: [&[u8; 4]; 48] = [
    b"lrFX",
    b"lfx2",
    b"lfxs",
    b"lmfx",
    b"SoCo",
    b"GdFl",
    b"PtFl",
    b"brit",
    b"levl",
    b"curv",
    b"expA",
    b"vibA",
    b"hue ",
    b"hue2",
    b"blnc",
    b"blwh",
    b"phfl",
    b"mixr",
    b"clrL",
    b"nvrt",
    b"post",
    b"thrs",
    b"grdm",
    b"selc",
    b"tySh",
    b"TySh",
    b"Txt2",
    b"plLd",
    b"PlLd",
    b"SoLd",
    b"SoLE",
    b"lnkD",
    b"lnk2",
    b"lnk3",
    b"lnkE",
    b"vstk",
    b"vscg",
    b"vogk",
    b"knko",
    b"lspf",
    b"clbl",
    b"infx",
    b"iOpa",
    b"luni",
    b"lsct",
    b"Hue ",
    b"lnk4",
    b"\0\0\0\0",
];

fn marked(random: &mut Random, got: &mut live::FeatureMarkers, want: &mut FeatureMarkers) {
    let flag = random.below(2) == 0;
    match random.below(16) {
        0..=7 => {
            // The keys whose body is read, half the time.
            let key = KEYS[if random.below(2) == 0 {
                38 + random.below(5)
            } else {
                random.below(48)
            }];
            let body = match random.below(6) {
                0 => vec![0; 4],
                1 => vec![255, 0, 0, 0],
                2 => bytes(random, 5),
                3 => (1u32 << random.below(32)).to_be_bytes().to_vec(),
                4 => [0x8000_0000u32, 0x0D, 0x0F, 7, 0x8000_000D][random.below(5)]
                    .to_be_bytes()
                    .to_vec(),
                _ => bytes(random, 4),
            };
            got.block(key, &body);
            want.block(key, &body);
        }
        8 | 9 => {
            let mut ranges = [0, 0, 255, 255].repeat(random.below(6));
            if random.below(3) == 0 && !ranges.is_empty() {
                let at = random.below(ranges.len());
                ranges[at] = random.next() as u8;
            }
            got.ranges(&ranges);
            want.ranges(&ranges);
        }
        10 => {
            let flags = random.next() as u8;
            got.flags(flags, flag);
            want.flags(flags, flag);
        }
        11 => {
            got.background();
            want.background();
        }
        12 => {
            got.carry_adjustment();
            want.carry_adjustment();
        }
        13 => {
            got.carry_fill();
            want.carry_fill();
        }
        14 => {
            let (a, b) = (random.below(2) == 0, random.below(2) == 0);
            got.carry_style(flag, a, b);
            want.carry_style(flag, a, b);
        }
        _ => {
            let a = random.below(2) == 0;
            got.carry_knockout(flag, a);
            want.carry_knockout(flag, a);
        }
    }
}

#[test]
fn what_a_records_blocks_disclose_is_the_same() {
    let mut random = Random(41206);
    let same = |got: &live::FeatureMarkers, want: &FeatureMarkers| {
        assert_eq!(got.locks(), want.locks());
        assert_eq!(got.adjustment_key(), want.adjustment_key());
        assert_eq!(got.predicates(), want.predicates());
    };
    for key in KEYS {
        for body in [
            &[][..],
            &[0; 4],
            &[255, 0, 0, 0],
            &[0, 0, 0, 1],
            &[1, 0, 0, 0],
            &[0; 5],
        ] {
            let (mut got, mut want) = Default::default();
            live::FeatureMarkers::block(&mut got, key, body);
            FeatureMarkers::block(&mut want, key, body);
            same(&got, &want);
        }
    }
    for _ in 0..30_000 {
        let mut summary: (live::FeatureMarkers, FeatureMarkers) = Default::default();
        for _ in 0..3 {
            let (mut got, mut want) = Default::default();
            for _ in 0..random.below(9) {
                marked(&mut random, &mut got, &mut want);
                same(&got, &want);
            }
            summary.0.merge(got);
            summary.1.merge(want);
            same(&summary.0, &summary.1);
        }
    }
}
