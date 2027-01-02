//! What `blood/tiff_encode.blood` works out for the `tiff` crate's encoder, against the Rust it replaced
//! (`common/tiff_encode_oracle.rs`): whole files of every colour type, with and without spot channels and packets, read back, and
//! into a sink that fails at each of its calls, for good or once; and EXIF blobs whole, cut and spoilt, which a file takes or not.

use std::io::Cursor;

use doctored_core::blood::probe_metadata::scan_report;
use doctored_core::blood::probe_writing::{self as live, Samples, Side, Spots};
use doctored_core::metadata::Resolution;
use doctored_core::pixels::RgbaImage;
use tiff::decoder::{Decoder, DecodingResult};
use tiff::tags::Tag;

use crate::blood_metadata_write::{a_resolution, sidecar, theirs};
use crate::capture_inputs::capture_file;
use crate::random_bits::{Random, EDGES};
use crate::tiff_encode_oracle as oracle;
use crate::tiff_inputs::{spoil, Form};
use crate::tiff_view_oracle::Tiff;
use crate::writing_sink::{Odd, Sink};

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

/// A failed write drops the encoder, which ends the open directory with what it has: so a sink that fails once shows what was in
/// it, and in what order it is given up.
#[test]
fn a_file_whose_sink_fails_once_is_the_same() {
    let mut random = Random(4415);
    let (mut refused, mut panics) = (0, 0);
    for round in 0..60 {
        let kind = round % 10;
        let size = a_size(&mut random);
        let samples = samples(&mut random, kind, size);
        let mut side = sidecar(&mut random, size);
        side.exif = Some(carried(&mut random));
        if kind < 4 && round % 20 < 10 {
            side.spots = Some(spots(&mut random, if kind > 1 { 4 } else { 3 }, size));
        }
        let (_, whole) = same(&samples, size, &side, &Sink::default());
        for short in [0, 1] {
            let calls = if short == 0 {
                whole.calls.len()
            } else {
                60.min(whole.bytes.len())
            };
            for at in 1..=calls {
                for odd in [Odd::Refuses, Odd::Interrupted, Odd::Full] {
                    let sink = Sink {
                        short,
                        odd: Some((at, odd)),
                        ..Sink::default()
                    };
                    let (answer, _) = same(&samples, size, &side, &sink);
                    refused += usize::from(answer.is_err());
                }
            }
        }
        let at = 1 + random.below(whole.calls.len());
        let mut sink = Sink {
            odd: Some((at, Odd::Panics)),
            ..Sink::default()
        };
        let run = || live::tiff(&samples, size, &mut sink, &side);
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_err();
        assert_eq!(panic.downcast_ref::<&str>(), Some(&"the disk is gone"));
        // The sink is asked for nothing more.
        assert!(sink.calls.len() == at && whole.calls.starts_with(&sink.calls));
        panics += 1;
    }
    assert!(refused > 3000 && panics == 60, "{refused}");
}

/// An EXIF blob of fields that all relocate, of any type, with the directories one may have.
fn carried(random: &mut Random) -> Vec<u8> {
    const TAGS: [&[u16]; 4] = [
        &[256, 269, 270, 271, 272, 274, 282, 296, 305, 315, 33_432],
        &[
            33_434, 34_855, 36_867, 37_377, 37_500, 37_510, 41_728, 42_036,
        ],
        &[0, 1, 2, 16, 31],
        &[1, 2, 4096, 4098],
    ];
    const POINTERS: [&[(u16, usize)]; 4] = [&[(34_665, 1), (34_853, 2)], &[(40_965, 3)], &[], &[]];
    let form = Form {
        little: random.below(2) == 0,
        big: false,
    };
    fn directory(random: &mut Random, form: Form, kind: usize, out: &mut Vec<u8>) -> u32 {
        let mut entries: Vec<(u16, Vec<u8>)> = Vec::new();
        for &(tag, child) in POINTERS[kind] {
            if random.below(3) > 0 {
                let at = directory(random, form, child, out);
                let parts = [form.short(tag), form.short(4), form.long(1), form.long(at)];
                entries.push((tag, parts.concat()));
            }
        }
        for &tag in TAGS[kind] {
            if random.below(2) == 0 {
                continue;
            }
            let kind = match tag {
                37_500 => [1, 7][random.below(2)],
                _ => 1 + random.below(12) as u16,
            };
            let width = match kind {
                1 | 2 | 6 | 7 => 1,
                3 | 8 => 2,
                5 | 10 | 12 => 8,
                _ => 4,
            };
            let count = [0, 1, 2, 3, 4, 5, 9][random.below(7)];
            let mut bytes: Vec<u8> = (0..count * width).map(|_| random.next() as u8).collect();
            let head = [form.short(tag), form.short(kind), form.long(count as u32)].concat();
            if bytes.len() > 4 {
                let at = out.len() as u32;
                out.append(&mut bytes);
                bytes = form.long(at);
            }
            bytes.resize(4, 0);
            entries.push((tag, [head, bytes].concat()));
        }
        // Not every writer sorts them.
        if random.below(4) > 0 {
            entries.sort();
        }
        let at = out.len() as u32;
        out.extend(form.short(entries.len() as u16));
        out.extend(entries.into_iter().flat_map(|e| e.1));
        out.extend(form.long(0));
        at
    }
    let mut out = [
        if form.little { b"II" } else { b"MM" }.to_vec(),
        form.short(42),
    ]
    .concat();
    out.extend([0; 4]);
    let at = directory(random, form, 0, &mut out);
    out[4..8].copy_from_slice(&form.long(at));
    out
}

#[test]
fn an_exif_blob_is_written_or_left_out_the_same() {
    let mut random = Random(4416);
    let pixel = Samples::Gray8(vec![1], false);
    let mut counts = [0; 3];
    let mut both = |blob: &[u8]| {
        let side = Side {
            exif: Some(blob.to_vec()),
            ..Side::default()
        };
        let (_, file) = same(&pixel, (1, 1), &side, &Sink::default());
        // Without a blob it is 192 bytes: a header, a byte and its padding, two resolutions and a directory.
        counts[0] += 1;
        counts[1] += usize::from(file.bytes.len() > 250);
        counts[2] += usize::from(directories(&file.bytes) > 1);
    };
    for round in 0..40_000 {
        let whole = if round % 4 == 0 {
            capture_file(&mut random, round % 200 == 0)
        } else {
            carried(&mut random)
        };
        both(&whole);
        for _ in 0..5 {
            let mut bytes = whole.clone();
            spoil(&mut random, &mut bytes);
            both(&bytes);
        }
        if round % 400 == 0 {
            for end in 0..whole.len() {
                both(&whole[..end]);
            }
        }
        if round % 1000 == 0 {
            for at in 0..whole.len() {
                for value in [0, 1, 4, 13, 0x7F, 0xFF, whole[at] ^ 0x80] {
                    let mut bytes = whole.clone();
                    bytes[at] = value;
                    both(&bytes);
                }
            }
        }
    }
    // Every type an EXIF field has, at counts from either side of what lies in the directory, in both byte orders.
    for little in [false, true] {
        let form = Form { little, big: false };
        for kind in 0..20 {
            for count in (0..=9).chain([255, 256, 65_535, 65_536, 70_000]) {
                let width = match kind {
                    3 | 8 => 2,
                    4 | 9 | 11 | 13 => 4,
                    5 | 10 | 12 | 16..=18 => 8,
                    _ => 1,
                };
                let bytes = (0..count * width).map(|i| (i * 7 + 1) as u8).collect();
                both(&form.file(&[], &[vec![(270, kind, count as u64, bytes)]]));
            }
        }
    }
    let [all, longer, nested] = counts;
    assert!(
        all > 250_000 && longer > all / 20 && nested > all / 100,
        "{counts:?}"
    );
}

/// How many directories IFD0 points at, itself among them.
fn directories(file: &[u8]) -> usize {
    let t = Tiff::new(file).unwrap();
    let (entries, _) = t.ifd(t.ifd0).unwrap();
    1 + entries
        .iter()
        .filter(|e| e.tag == 34_665 || e.tag == 34_853)
        .count()
}

/// Files at the edge of a classic TIFF's offsets, whose samples nobody reads: the sink only counts them.
#[test]
fn a_file_at_four_gibibytes_is_written_or_refused_the_same() {
    /// What was written, but for the bytes, and where the next would go.
    #[derive(Default, PartialEq)]
    struct Count(Vec<(char, u64)>, u64);
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let small = bytes.iter().take(64).filter(|_| bytes.len() < 64);
            let sum = small.fold(bytes.len() as u64, |s, &b| s * 257 + u64::from(b));
            self.0.push(('w', sum));
            self.1 += bytes.len() as u64;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    impl std::io::Seek for Count {
        fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
            let std::io::SeekFrom::Start(at) = to else {
                unreachable!("the encoder knows where it is")
            };
            self.0.push(('s', at));
            self.1 = at;
            Ok(at)
        }
    }
    // Its pages are never touched.
    let most = vec![0u8; (1 << 32) + (1 << 21)];
    let side = Side::default();
    let mut said = Vec::new();
    // The directory before the edge, on it, the strips past it; and a Bitmap's one strip.
    for height in [65_534, 65_535, 65_536, 65_551, 65_553, 65_568] {
        let size = (65_536, height);
        let samples = &most[..65_536 * height as usize];
        let (mut got, mut want) = (Count::default(), Count::default());
        let answer = live::gray8(samples, size, &mut got, &side);
        let wanted = oracle::encode_gray8(samples, false, size, &mut want, &theirs(&side));
        assert_eq!(answer, wanted, "{height}");
        assert!(got == want, "{height}");
        said.push(answer);
        if height < 65_536 {
            let size = (1 << 19, height);
            let (mut got, mut want) = (Count::default(), Count::default());
            let answer = live::bilevel(samples, size, &mut got, &side);
            let wanted = oracle::encode_bilevel(samples, size, &mut want, &theirs(&side));
            assert_eq!(answer, wanted, "{height}");
            assert!(got == want, "{height}");
        }
    }
    let size = (524_280, 65_537);
    let (mut got, mut want) = (Count::default(), Count::default());
    let answer = live::bilevel(&most[..u32::MAX as usize], size, &mut got, &side);
    let wanted =
        oracle::encode_bilevel(&most[..u32::MAX as usize], size, &mut want, &theirs(&side));
    assert!(answer == wanted && got == want && answer.is_err());
    assert!(said[0].is_ok() && said[5].is_err(), "{said:?}");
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
