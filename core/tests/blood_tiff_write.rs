//! What `blood/tiff_encode.blood` works out for the `tiff` crate's encoder, against the Rust it replaced
//! (`common/tiff_encode_oracle.rs`): whole files of every colour type, with and without spot channels and packets, read back, and
//! into a sink that fails at each of its calls.

use std::io::Cursor;

use doctored_core::blood::probe_metadata::scan_report;
use doctored_core::blood::probe_writing::{self as live, Samples, Side, Spots};
use doctored_core::metadata::Resolution;
use doctored_core::pixels::RgbaImage;
use tiff::decoder::{Decoder, DecodingResult};
use tiff::tags::Tag;

use crate::blood_metadata_write::{a_resolution, sidecar, theirs};
use crate::random_bits::{Random, EDGES};
use crate::tiff_encode_oracle as oracle;
use crate::tiff_view_oracle::Tiff;
use crate::writing_sink::Sink;

type Size = (u32, u32);

fn wanted(samples: &Samples, size: Size, out: &mut Sink, side: &Side) -> Result<(), String> {
    let side = &theirs(side);
    match samples {
        Samples::Rgba8(s) => {
            let image = RgbaImage::from_raw(size.0, size.1, s.clone()).ok_or("not an image")?;
            oracle::encode(&image, out, side)
        }
        Samples::Rgba16(s) => oracle::encode_rgba16(s, size, out, side),
        Samples::Cmyk8(s) => oracle::encode_cmyk8(s, size, out, side),
        Samples::Cmyk16(s) => oracle::encode_cmyk16(s, size, out, side),
        Samples::Gray8(s, alpha) => oracle::encode_gray8(s, *alpha, size, out, side),
        Samples::Gray16(s, alpha) => oracle::encode_gray16(s, *alpha, size, out, side),
        Samples::Lab8(s, alpha) => oracle::encode_cielab8(s, *alpha, size, out, side),
        Samples::Lab16(s, alpha) => oracle::encode_cielab16(s, *alpha, size, out, side),
        Samples::Palette8(s, alpha, map) => {
            oracle::encode_palette8(s, *alpha, map, size, out, side)
        }
        Samples::Bilevel(s) => oracle::encode_bilevel(s, size, out, side),
    }
}

/// Writes one file both ways into copies of `sink`.
fn same(samples: &Samples, size: Size, side: &Side, sink: &Sink) -> (Result<(), String>, Sink) {
    let (mut got, mut want) = (sink.clone(), sink.clone());
    let answer = live::tiff(samples, size, &mut got, side);
    assert_eq!(answer, wanted(samples, size, &mut want, side), "{size:?}");
    assert_eq!(got.calls, want.calls, "{size:?}");
    assert!(got == want, "{size:?} {side:?}");
    (answer, got)
}

/// Random samples, `count` a pixel, for each of the ten kinds of file.
fn samples(random: &mut Random, kind: usize, (width, height): Size) -> Samples {
    let pixels = width as usize * height as usize;
    let alpha = random.below(2) == 0;
    let mut eight =
        |count: usize| -> Vec<u8> { (0..pixels * count).map(|_| random.next() as u8).collect() };
    let wide = |bytes: Vec<u8>| -> Vec<u16> {
        let two = |b: &[u8; 2]| u16::from_ne_bytes(*b);
        bytes.as_chunks().0.iter().map(two).collect()
    };
    let one = 1 + usize::from(alpha);
    let three = 3 + usize::from(alpha);
    match kind {
        0 => Samples::Rgba8(eight(4)),
        1 => Samples::Rgba16(wide(eight(8))),
        2 => Samples::Cmyk8(eight(4)),
        3 => Samples::Cmyk16(wide(eight(8))),
        4 => Samples::Gray8(eight(one), alpha),
        5 => Samples::Gray16(wide(eight(2 * one)), alpha),
        6 => Samples::Lab8(eight(three), alpha),
        7 => Samples::Lab16(wide(eight(2 * three)), alpha),
        8 => Samples::Palette8(eight(one), alpha, (0..768).map(|v| v * 85).collect()),
        _ => {
            let bytes = (width as usize).div_ceil(8) * height as usize;
            Samples::Bilevel((0..bytes).map(|_| random.next() as u8).collect())
        }
    }
}

/// Spot channels for a file of `colour` samples.
fn spots(random: &mut Random, colour: usize, (width, height): Size) -> Spots {
    let pixels = width as usize * height as usize;
    let planes: Vec<Vec<u16>> = (0..random.below(5))
        .map(|_| (0..pixels).map(|_| random.next() as u16).collect())
        .collect();
    let alpha = colour == 3 && random.below(2) == 0;
    let mut extra_samples = vec![0; planes.len()];
    if alpha {
        extra_samples.insert(0, 2);
    }
    Spots {
        resources: vec![7; random.below(3) * 10],
        extra_samples,
        planes,
    }
}

fn a_size(random: &mut Random) -> Size {
    let mut one = || [1, 2, 3, 7, 8, 9, 17][random.below(7)];
    (one(), one())
}

/// Whether the packet's own ImageWidth and ImageLength are the image's, as the writer of a file without spot channels lays them
/// over its own. A type no edit in place can reach keeps the packet's old size, and the file is then no image: the Rust's
/// answer too.
pub fn states_its_size(side: &Side, size: Size) -> bool {
    let Some(t) = side.exif.as_deref().and_then(Tiff::new) else {
        return true;
    };
    let (entries, _) = t.ifd(t.ifd0).unwrap();
    let is = |tag: u16, value: u32| {
        let mut held = entries.iter().filter(|e| e.tag == tag);
        held.all(|e| e.count == 1 && t.scalar(e) == Some(value))
    };
    is(256, size.0) && is(257, size.1)
}

/// Every sample of the file, and how many each pixel has.
fn decoded(bytes: &[u8]) -> (Vec<u16>, usize) {
    let mut decoder = Decoder::new(Cursor::new(bytes)).unwrap();
    let count = decoder.find_tag_unsigned::<u16>(Tag::SamplesPerPixel);
    let samples = match decoder.read_image().unwrap() {
        DecodingResult::U8(s) => s.into_iter().map(u16::from).collect(),
        DecodingResult::U16(s) => s,
        _ => panic!("neither 8 nor 16 bits"),
    };
    (samples, count.unwrap().unwrap().into())
}

#[test]
fn every_kind_of_file_is_written_the_same() {
    let mut random = Random(4410);
    let mut spotted = [0; 4];
    for round in 0..12_000 {
        let kind = round % 10;
        let size = a_size(&mut random);
        let samples = samples(&mut random, kind, size);
        let mut side = sidecar(&mut random, size);
        side.paths = vec![0x20; random.below(3) * 14];
        // Only the RGB and the CMYK writers look at them.
        if random.below(2) == 0 {
            let colour = if kind == 2 || kind == 3 { 4 } else { 3 };
            side.spots = Some(spots(&mut random, colour, size));
        }
        let (answer, whole) = same(&samples, size, &side, &Sink::default());
        assert_eq!(answer, Ok(()));
        if !states_its_size(&side, size) {
            continue;
        }
        // Read back: the packets, but for what a TIFF's own fields are, and the samples.
        let read = scan_report(&whole.bytes);
        assert_eq!(read.icc.as_deref(), side.icc.as_deref());
        assert_eq!(read.metadata.xmp.as_deref(), side.xmp.as_deref());
        let resources = side.spots.as_ref().map_or(&[][..], |s| &s.resources);
        let run = [
            side.iptc.as_deref().unwrap_or_default(),
            &side.paths,
            resources,
        ]
        .concat();
        assert_eq!(read.metadata.iptc.as_deref().unwrap_or_default(), run);
        let input: Vec<u16> = match &samples {
            Samples::Rgba8(s) | Samples::Cmyk8(s) => s.iter().map(|&v| v.into()).collect(),
            Samples::Rgba16(s) | Samples::Cmyk16(s) => s.clone(),
            Samples::Bilevel(s) => {
                assert!(whole.bytes.windows(s.len()).any(|w| w == s));
                continue;
            }
            Samples::Gray8(s, _) | Samples::Lab8(s, _) | Samples::Palette8(s, ..) => {
                let head = whole.bytes.windows(s.len()).any(|w| w == s);
                assert!(head);
                continue;
            }
            Samples::Gray16(s, _) | Samples::Lab16(s, _) => {
                let bytes: Vec<u8> = s.iter().flat_map(|v| v.to_ne_bytes()).collect();
                assert!(whole.bytes.windows(bytes.len()).any(|w| w == bytes));
                continue;
            }
        };
        let Some(spots) = &side.spots else {
            assert_eq!(decoded(&whole.bytes), (input, 4));
            continue;
        };
        spotted[kind] += usize::from(spots.planes.len() > 1);
        let (colour, eight) = (if kind > 1 { 4 } else { 3 }, kind % 2 == 0);
        let first = colour + spots.extra_samples.len() - spots.planes.len();
        let count = colour + spots.extra_samples.len();
        // The crate's decoder reads no more than its colour type has, so the samples are looked for as they lie: one strip.
        let mut lie = Vec::new();
        for p in 0..input.len() / 4 {
            lie.extend(&input[p * 4..p * 4 + first]);
            lie.extend(spots.planes.iter().map(|plane| plane[p]));
        }
        assert_eq!(lie.len(), count * input.len() / 4);
        let bytes: Vec<u8> = if eight {
            lie.iter().map(|&v| v as u8).collect()
        } else {
            lie.iter().flat_map(|v| v.to_ne_bytes()).collect()
        };
        assert!(whole.bytes.windows(bytes.len()).any(|w| w == bytes));
    }
    assert!(spotted.iter().all(|&n| n > 200), "{spotted:?}");
}

#[test]
fn a_file_cut_short_by_its_sink_is_the_same() {
    let mut random = Random(4411);
    let mut cuts = 0;
    for round in 0..120 {
        let kind = round % 10;
        let size = a_size(&mut random);
        let samples = samples(&mut random, kind, size);
        let mut side = sidecar(&mut random, size);
        if kind < 4 && round % 20 < 10 {
            side.spots = Some(spots(&mut random, if kind > 1 { 4 } else { 3 }, size));
        }
        let (_, whole) = same(&samples, size, &side, &Sink::default());
        for good in 0..whole.calls.len() {
            let (answer, _) = same(&samples, size, &side, &Sink::failing(good));
            cuts += usize::from(answer.is_err());
        }
        let short = Sink {
            short: 3,
            ..Sink::default()
        };
        assert_eq!(same(&samples, size, &side, &short).1.bytes, whole.bytes);
    }
    assert!(cuts > 5000, "{cuts}");
}

#[test]
fn a_spot_file_of_several_strips_is_written_the_same() {
    let mut random = Random(4412);
    let mut strips = Vec::new();
    // A row over a strip's 8 MiB, one just under a half of it, and images of a few strips and of one to the row.
    for (kind, size, planes) in [
        (0, (1_700_000, 3), 2),
        (1, (300_000, 5), 4),
        (1, (1500, 1000), 3),
        (2, (2000, 1500), 1),
        (3, (1024, 1025), 0),
        (3, (1024, 1024), 0),
        (0, (1024, 2048), 1),
        (0, (1024, 2049), 1),
    ] {
        let input = samples(&mut random, kind, size);
        let pixels = (size.0 * size.1) as usize;
        let plane = |i: usize| (0..pixels).map(|p| (p * (i + 3)) as u16).collect();
        let planes: Vec<Vec<u16>> = (0..planes).map(plane).collect();
        for alpha in [false, true] {
            if alpha && kind > 1 {
                continue;
            }
            let side = Side {
                spots: Some(Spots {
                    resources: vec![1; 12],
                    extra_samples: vec![0; planes.len() + usize::from(alpha)],
                    planes: planes.clone(),
                }),
                ..Side::default()
            };
            let (answer, whole) = same(&input, size, &side, &Sink::default());
            assert_eq!(answer, Ok(()));
            let mut decoder = Decoder::new(Cursor::new(&whole.bytes)).unwrap();
            strips.push(decoder.get_tag_u32_vec(Tag::StripOffsets).unwrap().len());
        }
    }
    assert!(
        strips.contains(&1) && strips.contains(&2) && strips.contains(&5),
        "{strips:?}"
    );
}

#[test]
fn a_file_that_does_not_add_up_is_refused_the_same() {
    let mut random = Random(4413);
    let mut said = std::collections::BTreeSet::new();
    for _ in 0..4000 {
        let kind = [1, 2, 3, 9][random.below(4)];
        let size = a_size(&mut random);
        let mut input = samples(&mut random, kind, size);
        let mut side = Side {
            spots: Some(spots(&mut random, if kind > 1 { 4 } else { 3 }, size)),
            ..Side::default()
        };
        let spots = side.spots.as_mut().unwrap();
        match (random.below(5), &mut input) {
            (0, Samples::Cmyk8(s)) => s.truncate(random.below(s.len())),
            (0 | 1, Samples::Cmyk16(s) | Samples::Rgba16(s)) => s.push(1),
            (0 | 1, Samples::Bilevel(s)) => s.push(1),
            (2, Samples::Bilevel(s)) => s.truncate(random.below(s.len())),
            (2, _) => spots.extra_samples.push(0),
            (3, _) => drop(spots.extra_samples.pop()),
            (4, _) if !spots.planes.is_empty() => {
                let i = random.below(spots.planes.len());
                spots.planes[i].push(0);
            }
            _ => {}
        }
        if let (Err(why), sink) = same(&input, size, &side, &Sink::default()) {
            assert!(sink.calls.is_empty());
            said.insert(why);
        }
    }
    assert_eq!(said.len(), 4, "{said:?}");
    // No rows or no columns.
    for size in [(0, 0), (0, 9), (9, 0)] {
        for kind in [1, 2, 3, 9] {
            let input = samples(&mut random, kind, size);
            let _ = same(&input, size, &Side::default(), &Sink::default());
            let side = Side {
                spots: Some(Spots {
                    planes: vec![Vec::new()],
                    extra_samples: vec![0],
                    ..Spots::default()
                }),
                ..Side::default()
            };
            let _ = same(&input, size, &side, &Sink::default());
        }
    }
    // Dimensions whose product, four times over, wraps to none.
    let side = Side {
        spots: Some(Spots::default()),
        ..Side::default()
    };
    let (answer, _) = same(
        &Samples::Cmyk8(vec![0; 4]),
        (1 << 31, 1 << 31),
        &side,
        &Sink::default(),
    );
    assert!(answer.is_err());
}

#[test]
fn a_bitmaps_strip_is_refused_past_a_u32_the_same() {
    // The pages of neither plane are ever touched: the one is refused, and the other's sink takes nothing.
    let plane = Samples::Bilevel(vec![0; 1 << 32]);
    let (answer, sink) = same(
        &plane,
        (1 << 19, 1 << 16),
        &Side::default(),
        &Sink::default(),
    );
    assert_eq!(
        answer,
        Err("encoding TIFF failed: the strip is too large".into())
    );
    assert!(sink.calls.is_empty());
    drop(plane);
    let most = Samples::Bilevel(vec![0; u32::MAX as usize]);
    let (answer, _) = same(
        &most,
        (524_280, 65_537),
        &Side::default(),
        &Sink::failing(0),
    );
    assert!(answer.unwrap_err().contains("disk"));
}

#[test]
fn a_resolution_is_written_the_same() {
    let mut random = Random(4414);
    let input = Samples::Gray8(vec![1], false);
    let both = |dpi: Resolution| {
        let side = Side {
            dpi: Some(dpi),
            ..Side::default()
        };
        let (_, file) = same(&input, (1, 1), &side, &Sink::default());
        let read = scan_report(&file.bytes).resolution.unwrap();
        let near = |bits: u32, ppi: f32| (f32::from_bits(bits) - ppi).abs() <= ppi * 1.0e-6;
        let sane = crate::metadata_oracle::sane(dpi);
        assert!(near(read[0], sane.x) && near(read[1], sane.y), "{dpi:?}");
    };
    for x in EDGES {
        both(Resolution { x, y: 300.0 });
        both(Resolution { x: 72.0, y: x });
    }
    for _ in 0..60_000 {
        both(a_resolution(&mut random));
        let any = f32::from_bits(random.next() as u32);
        both(Resolution {
            x: any,
            y: any / 3.0,
        });
    }
}
