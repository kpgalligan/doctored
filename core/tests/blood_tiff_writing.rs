//! The layered TIFF as it is written, in `blood/` against the Rust it replaced (`common/tiff_layers_write_oracle.rs`): whole files byte for
//! byte in every mode, depth and order, with every optional part present and absent, each read back; every refusal and which comes first;
//! and each limit from both sides.

use std::collections::BTreeMap;

use doctored_core::blood::probe_tiff::{self as live, Block, Layered, Plane, Record};
use doctored_core::metadata::Resolution;

use crate::random_bits::Random;
use crate::tiff_layers_oracle::{locate_ordered, ByteOrder};
use crate::tiff_layers_write_oracle::{self as old, LayeredTiff, SpotCoverage, Strip};
use crate::tiff_spot_samples_oracle::{read_saved_planes, TiffSpotLayout};

type Refused = BTreeMap<String, usize>;

fn pick<T: Copy>(r: &mut Random, from: &[T]) -> T {
    from[r.below(from.len())]
}

fn bytes(r: &mut Random, n: usize) -> Vec<u8> {
    (0..n).map(|_| r.next() as u8).collect()
}

fn resolution(r: &mut Random) -> Resolution {
    let mut axis = || match r.below(8) {
        0 => pick(
            r,
            &[
                0.0,
                -1.0,
                f32::NAN,
                f32::INFINITY,
                429_496.7,
                429_496.75,
                1e9,
                1e-9,
            ],
        ),
        1 => f32::from_bits(r.next() as u32),
        _ => r.unit() * 1200.0,
    };
    Resolution {
        x: axis(),
        y: axis(),
    }
}

fn laid<'a>(file: &Layered<'a>) -> LayeredTiff<'a> {
    LayeredTiff {
        width: file.size.0,
        height: file.size.1,
        depth: file.depth,
        color: file.color,
        icc: file.icc,
        resolution: file.resolution,
        resources: file.resources,
        tail: file.tail,
        order: if file.little {
            ByteOrder::Little
        } else {
            ByteOrder::Big
        },
        spots: file.spots,
    }
}

fn samples_of(color: u16) -> usize {
    match color {
        3 => 4,
        4 => 5,
        1 => 1,
        9 => 3,
        _ => 2,
    }
}

/// Both writers' answer, the live one held to the Rust's.
fn same(
    file: &Layered<'_>,
    info_len: usize,
    info: &live::Append<'_>,
    strip_len: Option<usize>,
    strip: &live::Append<'_>,
    refused: &mut Refused,
) -> Option<Vec<u8>> {
    let got = live::write_with(file, info_len, info, strip_len, strip);
    let want = old::write_with(&laid(file), info_len, info, strip_len, strip);
    assert_eq!(got, want);
    match got {
        Ok(made) => {
            assert_eq!(made.capacity(), made.len());
            Some(made)
        }
        Err(why) => {
            *refused.entry(why).or_default() += 1;
            None
        }
    }
}

fn tail(r: &mut Random) -> Vec<Block> {
    let n = pick(r, &[0, 0, 0, 1, 2, 5]);
    (0..n)
        .map(|_| {
            let length = r.below(9);
            (pick(r, &[*b"Patt", *b"Pat2", *b"LMsk"]), bytes(r, length))
        })
        .collect()
}

#[test]
fn files_are_laid_the_same_around_any_parts() {
    let mut r = Random(4166);
    let (mut refused, mut written, mut read) = (Refused::new(), 0, [0; 4]);
    for round in 0..200_000 {
        let odd = round % 4 == 0;
        let depth = if odd {
            pick(&mut r, &[8, 16, 32, 0, 1, 24, 64])
        } else {
            pick(&mut r, &[8, 16, 32])
        };
        let color = match depth {
            32 if !odd => 3,
            _ if odd => pick(&mut r, &[3, 4, 1, 9, 0, 2, 8]),
            _ => pick(&mut r, &[3, 4, 1, 9]),
        };
        let size = (1 + r.below(6) as u32, 1 + r.below(6) as u32);
        let size = if odd && r.below(8) == 0 {
            (size.0 * r.below(2) as u32, 0)
        } else {
            size
        };
        let little = if odd {
            r.below(2) == 0
        } else {
            depth == 32 && r.below(2) == 0
        };
        let spots = if matches!(color, 3 | 4) && depth < 32 || odd {
            pick(&mut r, &[0, 0, 1, 2, 9])
        } else {
            0
        };
        let (icc, resources) = (r.below(6), r.below(6));
        let (icc, resources) = (bytes(&mut r, icc), bytes(&mut r, resources));
        let tail = if little && !odd {
            Vec::new()
        } else {
            tail(&mut r)
        };
        let file = Layered {
            size,
            depth,
            color,
            icc: &icc,
            resolution: resolution(&mut r),
            resources: &resources,
            tail: &tail,
            little,
            spots,
        };
        let samples = samples_of(color) + usize::from(spots);
        let strip = size.0 as usize * size.1 as usize * samples * usize::from(depth / 8);
        let more = usize::from(odd && r.below(4) == 0);
        let strip = bytes(&mut r, strip + more);
        let info = r.below(40);
        let info = bytes(&mut r, info);
        let append = |part: &[u8], short: bool| {
            let part = part.to_vec();
            move |out: &mut Vec<u8>| {
                out.extend_from_slice(&part[..part.len() - usize::from(short && !part.is_empty())]);
                Ok(())
            }
        };
        let (bad_info, bad_strip) = (odd && r.below(9) == 0, odd && r.below(9) == 0);
        let (add_info, add_strip) = (append(&info, bad_info), append(&strip, bad_strip));
        let flat = (r.below(5) > 0).then_some(strip.len());
        let Some(made) = same(&file, info.len(), &add_info, flat, &add_strip, &mut refused) else {
            continue;
        };
        written += 1;
        // Read back: whatever this crate's scan takes, it finds as it was.
        let Some((order, found)) = locate_ordered(&made) else {
            continue;
        };
        read[usize::from(little) + 2 * usize::from(flat.is_some())] += 1;
        assert_eq!(order == ByteOrder::Little, little);
        assert_eq!(
            (found.width, found.height, found.depth, found.color),
            (size.0, size.1, depth, color)
        );
        assert_eq!(found.info, info);
        assert_eq!(
            (found.icc.unwrap_or(&[]), found.resources),
            (&icc[..], &resources[..])
        );
        assert_eq!(found.strip, flat.map(|_| &strip[..]));
    }
    assert!(
        written > 120_000 && read.iter().all(|&n| n > 1000),
        "{written} {read:?} {refused:#?}"
    );
    for why in [
        "layered TIFF export writes only 8-, 16- or 32-bit channels",
        "a 32-bit layered TIFF is written only for RGB",
        "a little-endian layered TIFF is written only at 32 bits, with no document-level blocks",
        "layered TIFF export writes only RGB, CMYK, gray or Lab",
        "layered TIFF spot channels are written only for RGB or CMYK at 8 or 16 bits",
        "layered TIFF flat image does not match the canvas",
        "internal error: the layered TIFF strip does not match the canvas",
        "internal error: the layered TIFF layer information changed length",
    ] {
        assert!(refused.contains_key(why), "{why}: {refused:#?}");
    }
}

#[test]
fn what_an_appender_refuses_is_the_files_refusal() {
    let file = Layered {
        size: (1, 1),
        depth: 8,
        color: 1,
        icc: &[],
        resolution: Resolution::default(),
        resources: &[],
        tail: &[],
        little: false,
        spots: 0,
    };
    let fine = |out: &mut Vec<u8>| {
        out.push(1);
        Ok(())
    };
    let fails = |_: &mut Vec<u8>| Err("no row".to_string());
    for (info, strip) in [(true, false), (false, true), (false, false)] {
        let parts: [&live::Append<'_>; 2] = [&fine, &fails];
        let (info, strip) = (parts[usize::from(!info)], parts[usize::from(!strip)]);
        let mut refused = Refused::new();
        assert!(same(&file, 1, info, Some(1), strip, &mut refused).is_none());
        assert_eq!(refused.keys().next().map(String::as_str), Some("no row"));
    }
}

/// A file of 4 GiB is only said: what no entry holds is refused before anything is laid, and no part is made that long.
#[test]
fn a_file_past_the_formats_offsets_is_refused_the_same() {
    let none = |_: &mut Vec<u8>| Err("appended".to_string());
    let top = u32::MAX as usize;
    let mut seen = BTreeMap::<String, usize>::new();
    // A gray file, 8 + its strip + 16 of resolution + 48 of block head + its information + the directory.
    for (width, height, depth) in [
        (65_535, 65_537, 8),
        (65_536, 65_536, 8),
        (65_535, 65_535, 8),
        (u32::MAX, 1, 8),
        (u32::MAX, u32::MAX, 16),
        (1, 1, 8),
        (40_000, 50_000, 16),
    ] {
        let strip = (width as usize)
            .wrapping_mul(height as usize)
            .wrapping_mul(usize::from(depth / 8));
        for info in [
            0,
            1,
            top - 500,
            top - 260,
            top - 259,
            top - 258,
            top - 250,
            top - 249,
            top - 248,
            top - 247,
            top - 246,
            top - 245,
            top - 244,
            top - 243,
            top - 242,
            top - 241,
            top - 240,
            top - 200,
            top,
            top + 1,
        ] {
            for flat in [None, Some(strip)] {
                let file = Layered {
                    size: (width, height),
                    depth,
                    color: 1,
                    icc: &[],
                    resolution: Resolution::default(),
                    resources: &[],
                    tail: &[],
                    little: false,
                    spots: 0,
                };
                // One that fits would be made as long as it says: only its refusal is asked for.
                let fits = 8 + flat.unwrap_or(0) as u128 + info as u128 + 300 < 1 << 20;
                let mut refused = Refused::new();
                let length = |out: &mut Vec<u8>| -> Result<(), String> {
                    if fits {
                        out.resize(out.len() + info, 0);
                        return Ok(());
                    }
                    none(out)
                };
                same(&file, info, &length, flat, &none, &mut refused);
                for why in refused.into_keys() {
                    *seen.entry(why).or_default() += 1;
                }
            }
        }
    }
    assert!(
        seen.contains_key("layered TIFF export exceeds the TIFF format's 4 GiB limit"),
        "{seen:#?}"
    );
    assert!(seen.contains_key("appended"), "{seen:#?}");
}

// --------------------------------------------------------- the spot channels --

fn record(r: &mut Random) -> Record {
    let n = r.below(4);
    Record {
        bounds: [0, 1, r.below(9) as i32, r.below(9) as i32],
        channels: (0..n)
            .map(|id| {
                let length = 2 + r.below(9);
                (id as i16, bytes(r, length))
            })
            .collect(),
        blend: *b"norm",
        opacity: r.next() as u8,
        clipping: 0,
        flags: 8,
        mask: None,
        name: "é".repeat(r.below(4)),
        divider: None,
        adjustment: None,
        blocks: Vec::new(),
        ranges: Vec::new(),
    }
}

fn plane(r: &mut Random, size: (u32, u32), eight: bool) -> Plane {
    let n = size.0 as usize * size.1 as usize;
    let edge = [0u16, 1, 127, 128, 255, 256, 32767, 32768, 65534, 65535];
    let mut value = || {
        if r.below(3) == 0 {
            pick(r, &edge)
        } else {
            r.next() as u16
        }
    };
    let values: Vec<u16> = (0..n).map(|_| value()).collect();
    Plane {
        size,
        samples: if eight {
            Ok(values.iter().map(|&v| v as u8).collect())
        } else {
            Err(values)
        },
    }
}

#[test]
fn files_with_spot_channels_are_written_the_same_and_read_back() {
    let mut r = Random(4167);
    let (mut refused, mut written, mut read) = (Refused::new(), 0, 0);
    for round in 0..60_000 {
        let odd = round % 3 == 0;
        let depth = if odd {
            pick(&mut r, &[8, 16, 32, 8, 16])
        } else {
            pick(&mut r, &[8, 16])
        };
        let color = if odd {
            pick(&mut r, &[3, 4, 1, 9, 2])
        } else {
            pick(&mut r, &[3, 4])
        };
        // A plane is stored in tiles, so some canvases are wider and taller than one.
        let size = if round % 500 == 1 {
            (200 + r.below(400) as u32, 1 + r.below(3) as u32)
        } else if round % 500 == 2 {
            (1 + r.below(3) as u32, 200 + r.below(400) as u32)
        } else {
            (1 + r.below(7) as u32, 1 + r.below(7) as u32)
        };
        let pixels = size.0 as usize * size.1 as usize;
        let count = pick(&mut r, &[0, 1, 1, 2, 3, 7]);
        let planes: Vec<Plane> = (0..count)
            .map(|_| {
                let size = match (odd, r.below(6)) {
                    (true, 0) => (size.0 + 1, size.1),
                    // As many samples, in other rows.
                    (true, 1) => (size.1, size.0),
                    _ => size,
                };
                let eight = r.below(2) == 0;
                plane(&mut r, size, eight)
            })
            .collect();
        let pixel = samples_of(color) * usize::from(depth / 8);
        let short = odd && r.below(6) == 0;
        let strip = bytes(&mut r, pixels * pixel - usize::from(short));
        let records: Vec<Record> = (0..r.below(3)).map(|_| record(&mut r)).collect();
        let tail = tail(&mut r);
        let (icc, resources) = (r.below(6), r.below(6));
        let (icc, resources) = (bytes(&mut r, icc), bytes(&mut r, resources));
        let file = Layered {
            size,
            depth,
            color,
            icc: &icc,
            resolution: resolution(&mut r),
            resources: &resources,
            tail: &tail,
            little: false,
            spots: 0,
        };
        let row = pixel * size.0 as usize;
        // A row's source may answer too little for one, or refuse.
        let (bad, gone) = if odd {
            (r.below(20) as u32, r.below(20) as u32)
        } else {
            (99, 99)
        };
        let rows = |y: u32, out: &mut Vec<u8>| -> Result<(), String> {
            let at = y as usize * row;
            let end = (at + row).min(strip.len());
            out.extend_from_slice(&strip[at..end - usize::from(y == bad && end > at)]);
            if y == gone {
                Err("the row is gone".into())
            } else {
                Ok(())
            }
        };
        let (whole, merged) = (r.below(2) == 0, r.below(2) == 0);
        let spots: Vec<&Plane> = planes.iter().collect();
        let got = live::write_spots(
            &file,
            &records,
            merged,
            if whole { Ok(&strip) } else { Err(&rows) },
            &spots,
        );
        let coverage: Vec<SpotCoverage<'_>> = planes.iter().map(SpotCoverage).collect();
        let source = if whole {
            Strip::Samples(&strip)
        } else {
            Strip::Rows(&rows)
        };
        let want = old::write_spots(
            size.0,
            size.1,
            depth,
            color,
            &icc,
            file.resolution,
            &resources,
            &records,
            merged,
            source,
            &tail,
            &coverage,
        );
        assert_eq!(got, want, "round {round}");
        let made = match got {
            Ok(made) => made,
            Err(why) => {
                *refused.entry(why).or_default() += 1;
                continue;
            }
        };
        written += 1;
        let Some(layout) = TiffSpotLayout::of(&made).filter(|_| count > 0) else {
            continue;
        };
        read += 1;
        assert_eq!(layout.saved(), count);
        let saved: Vec<usize> = (0..count).collect();
        let back = read_saved_planes(&made, &layout, &saved).expect("its own file decodes");
        for (plane, back) in planes.iter().zip(back) {
            let want: Vec<u16> = match &plane.samples {
                Ok(v) if depth == 8 => v.iter().map(|&v| v.into()).collect(),
                Ok(v) => v.iter().map(|&v| u16::from(v) * 257).collect(),
                Err(v) if depth == 16 => v.clone(),
                // An 8-bit file narrows what it stores, whose tie turns the other way.
                Err(v) => v
                    .iter()
                    .map(|&v| 255 - ((u32::from(65535 - v) + 128) / 257) as u16)
                    .collect(),
            };
            assert_eq!(back, want);
        }
    }
    assert!(written > 40_000 && read > 25_000, "{written} {read}");
    for why in [
        "layered TIFF spot channels are written only for RGB or CMYK at 8 or 16 bits",
        "a layered TIFF spot plane does not match the canvas",
        "layered TIFF flat image does not match the canvas",
        "a 32-bit layered TIFF is written only for RGB",
        "layered TIFF export writes only RGB, CMYK, gray or Lab",
        "the row is gone",
    ] {
        assert!(refused.contains_key(why), "{why}: {refused:#?}");
    }
}

/// As many spot channels as a u16 counts, and one more: each over one plane of a sample.
#[test]
fn the_most_spot_channels_are_counted_the_same() {
    let mut r = Random(4168);
    let one = plane(&mut r, (1, 1), true);
    for count in [56, 65_530, 65_531, 65_532, 65_535, 65_536] {
        for color in [3, 4, 1] {
            // Records past the format's count refuse only once the channels are counted.
            for records in [0, 32_768] {
                let records: Vec<Record> = (0..records)
                    .map(|_| Record {
                        channels: Vec::new(),
                        ..record(&mut r)
                    })
                    .collect();
                let file = Layered {
                    size: (1, 1),
                    depth: 8,
                    color,
                    icc: &[],
                    resolution: Resolution::default(),
                    resources: &[],
                    tail: &[],
                    little: false,
                    spots: 0,
                };
                let strip = bytes(&mut r, samples_of(color));
                let got = live::write_spots(&file, &records, true, Ok(&strip), &vec![&one; count]);
                let coverage: Vec<SpotCoverage<'_>> =
                    (0..count).map(|_| SpotCoverage(&one)).collect();
                let want = old::write_spots(
                    1,
                    1,
                    8,
                    color,
                    &[],
                    file.resolution,
                    &[],
                    &records,
                    true,
                    Strip::Samples(&strip),
                    &[],
                    &coverage,
                );
                assert_eq!(
                    got,
                    want,
                    "{count} channels of {color}, {} records",
                    records.len()
                );
            }
        }
    }
}
