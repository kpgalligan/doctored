//! What an export makes of a document's metadata packets, in `blood/metadata_write.blood` against the Rust it replaced
//! (`common/metadata_write_oracle.rs`): the EXIF packet, the 8BIM filter, the JPEG segments and PNG chunks, and the splice of
//! them into an encoded stream, whole and into a sink that fails.

use std::io::SeekFrom;

use doctored_core::blood::probe_metadata::{
    jpeg_xmp_segments, resolution_from_exif, scan_report, xmp_normalized,
};
use doctored_core::blood::probe_writing::{self as live, Side, Splice, Stream};
use doctored_core::metadata::Resolution;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::webp::WebPEncoder;
use image::{ExtendedColorType, ImageEncoder};

use crate::capture_inputs::{capture, capture_file};
use crate::metadata_oracle::{sane, IPTC_ID};
use crate::metadata_write_oracle::{self as oracle, EncodeSidecar, MetadataInjector};
use crate::random_bits::{Random, EDGES};
use crate::tiff_inputs::{self, Field, Form};
use crate::tiff_view_oracle::Tiff;
use crate::writing_sink::Sink;
use crate::xmp_inputs;

const CAP: usize = 16 * 1024 * 1024;

// ------------------------------------------------------------------- EXIF --

/// The two sides' answers for one packet: the packet made, and whether it states the resolution.
fn same_exif(
    blob: &[u8],
    size: (u32, u32),
    dpi: Resolution,
    srgb: bool,
) -> Option<(Vec<u8>, bool)> {
    let got = live::exif_normalized(blob, size, dpi, srgb);
    let want = oracle::exif_normalized(blob, size.0, size.1, dpi, srgb)
        .map(|made| (made.bytes, made.states_resolution));
    assert!(
        got == want,
        "{size:?} {dpi:?} {srgb} in {:?}\n{got:?}\n{want:?}",
        blob.escape_ascii().to_string()
    );
    got
}

fn a_size(random: &mut Random) -> (u32, u32) {
    let mut one = || [0, 1, 300, 65_535, 65_536, u32::MAX][random.below(6)];
    (one(), one())
}

fn a_ppi(random: &mut Random) -> f32 {
    match random.below(12) {
        0 => EDGES[random.below(EDGES.len())],
        1 => f32::from_bits(random.next() as u32),
        2 => 300.0 + (random.unit() - 0.5) * 4.0e-4,
        3 => random.unit(),
        4 => 1.0 + random.unit() * 30_000.0,
        5 => 118.11,
        _ => [72.0, 300.0, 150.5, 254.0][random.below(4)],
    }
}

/// A document's resolution, made sane as an export's is most of the time.
pub fn a_resolution(random: &mut Random) -> Resolution {
    let x = a_ppi(random);
    let y = if random.below(3) == 0 {
        a_ppi(random)
    } else {
        x
    };
    let dpi = Resolution { x, y };
    if random.below(8) == 0 {
        dpi
    } else {
        sane(dpi)
    }
}

/// An EXIF packet a camera might write, with its resolution in one of the shapes a file has it: the two numbers apart, shared, one
/// over the other, over a directory, over the header or over another tag's value.
fn exif(random: &mut Random) -> Vec<u8> {
    let form = Form {
        little: random.below(2) == 0,
        big: false,
    };
    let scalar = |random: &mut Random, tag: u16| -> Field {
        let value = [1, 2, 3, 6, 8, 300, 4000][random.below(7)];
        match random.below(9) {
            0..=4 => form.shorts(tag, &[value]),
            5 | 6 => form.longs(tag, &[u32::from(value)]),
            7 => form.shorts(tag, &[value, 1, 1]),
            _ => (tag, 1, 1, vec![value as u8]),
        }
    };
    let mut ifd0: Vec<Field> = Vec::new();
    for tag in [256, 257, 274, 296] {
        if random.below(4) > 0 {
            ifd0.push(scalar(random, tag));
        }
    }
    for tag in [271, 306] {
        if random.below(3) == 0 {
            ifd0.push((tag, 2, 9, b"a camera\0".to_vec()));
        }
    }
    let ratio = |random: &mut Random| {
        let whole = [72, 300, 118, 0, 3_000_000][random.below(5)];
        let over = [1, 1, 10_000, 0][random.below(4)];
        [form.long(whole), form.long(over)].concat()
    };
    for tag in [282, 283] {
        if random.below(8) > 0 {
            let value = ratio(random);
            ifd0.push(match random.below(14) {
                0 => (tag, 5, 2, [value.clone(), value].concat()),
                1 => (tag, 10, 1, value),
                2 => form.longs(tag, &[72]),
                _ => (tag, 5, 1, value),
            });
        }
    }
    let has_sub = random.below(3) > 0;
    if has_sub {
        let kind = if random.below(9) == 0 { 13 } else { 4 };
        ifd0.push((34_665, kind, 1, form.long(0)));
    }
    ifd0.sort_by_key(|field| field.0);
    let mut sub: Vec<Field> = Vec::new();
    for tag in [40_961, 40_962, 40_963] {
        if random.below(4) > 0 {
            sub.push(scalar(random, tag));
        }
    }
    if random.below(3) == 0 {
        sub.push((37_500, 7, 12, vec![0xAB; 12]));
    }
    let mut out = form.file(&[0x55; 16], &[ifd0.clone(), sub]);
    let number = |bytes: &[u8]| {
        let four: [u8; 4] = bytes[..4].try_into().unwrap();
        if form.little {
            u32::from_le_bytes(four)
        } else {
            u32::from_be_bytes(four)
        }
    };
    let first = number(&out[4..]) as usize;
    let link = first + 2 + 12 * ifd0.len();
    let sub_at = number(&out[link..]);
    // The second directory is the Exif one, or a thumbnail's, or both; or the pointer names a place that is neither.
    if random.below(3) > 0 {
        out[link..link + 4].copy_from_slice(&form.long(0));
    }
    let field = |i: usize| first + 2 + 12 * i + 8;
    let place = |tag: u16| ifd0.iter().position(|f| f.0 == tag).map(field);
    if let Some(at) = place(34_665) {
        let to = match random.below(12) {
            0 => first as u32,
            1 => first as u32 + 12,
            2 => 2,
            3 => out.len() as u32 - 2,
            _ => sub_at,
        };
        out[at..at + 4].copy_from_slice(&form.long(to));
    }
    if let (Some(x), Some(y)) = (place(282), place(283)) {
        let at_x = number(&out[x..]);
        let odd = |random: &mut Random| {
            let entry = 2 + 12 * random.below(ifd0.len() + 1);
            match random.below(6) {
                0 => 0,
                1 => 4,
                2 => (first + entry) as u32,
                3 => (first + entry + 8) as u32 - 4,
                4 => sub_at + 6,
                _ => 16 + random.below(40) as u32,
            }
        };
        match random.below(10) {
            0..=2 => {
                let shared = out[x..x + 4].to_vec();
                out[y..y + 4].copy_from_slice(&shared);
            }
            3 => {
                let near = at_x + [1, 4, 7, 8][random.below(4)];
                out[y..y + 4].copy_from_slice(&form.long(near));
            }
            4 => {
                let to = odd(random);
                out[x..x + 4].copy_from_slice(&form.long(to));
            }
            5 => {
                let to = odd(random);
                out[y..y + 4].copy_from_slice(&form.long(to));
            }
            _ => {}
        }
    }
    out
}

/// What is so of any packet an export writes: it is as long as it was, upright and without a thumbnail, and it states the
/// document's resolution when it is said to.
fn reads_back(blob: &[u8], made: &[u8], states: bool, dpi: Resolution) {
    assert_eq!(made.len(), blob.len());
    let t = Tiff::new(made).unwrap();
    let (entries, link) = t.ifd(t.ifd0).unwrap();
    assert_eq!(t.u32_at(link), Some(0));
    for e in entries.iter().filter(|e| e.tag == 274) {
        assert_eq!(t.scalar(e), Some(1));
    }
    if states && sane(dpi) == dpi {
        // A ppi within 1e-4 of a whole one is written whole.
        let near = |v: f32| (f64::from(v) - f64::from(v.round())).abs() < 1.0e-4;
        let whole = |v: f32| if near(v) { v.round() } else { v };
        let stated = Resolution {
            x: whole(dpi.x),
            y: whole(dpi.y),
        };
        let read = resolution_from_exif(made).map(sane);
        assert!(
            read == Some(dpi) || read == Some(stated),
            "{read:?} {dpi:?}"
        );
    }
}

#[test]
fn exif_packets_are_rewritten_the_same() {
    let mut random = Random(4401);
    // Packets refused, written without a resolution, and written with one.
    let mut told = [0; 3];
    let mut take = |random: &mut Random, blob: &[u8]| {
        let (size, dpi, srgb) = (a_size(random), a_resolution(random), random.below(2) == 0);
        let made = same_exif(blob, size, dpi, srgb);
        told[match &made {
            None => 0,
            Some((_, states)) => 1 + usize::from(*states),
        }] += 1;
        if let Some((made, states)) = made {
            reads_back(blob, &made, states, dpi);
        }
    };
    for round in 0..80_000 {
        let whole = if round % 4 == 0 {
            capture_file(&mut random, false)
        } else {
            exif(&mut random)
        };
        for _ in 0..2 {
            take(&mut random, &whole);
        }
        for _ in 0..5 {
            let mut bytes = whole.clone();
            tiff_inputs::spoil(&mut random, &mut bytes);
            take(&mut random, &bytes);
        }
        if round % 400 == 0 {
            for end in 0..whole.len() {
                take(&mut random, &whole[..end]);
            }
        }
    }
    assert!(told.iter().all(|&n| n > 20_000), "{told:?}");
}

#[test]
fn a_packet_that_already_states_the_resolution_is_kept_the_same() {
    // A trio no edit can reach (its unit is a BYTE, or a count of 2) that states the document's ppi or another.
    let mut told = [0; 3];
    for little in [false, true] {
        let form = Form { little, big: false };
        for unit in [
            (296, 1, 1, vec![2]),
            (296, 3, 2, [form.short(2), form.short(2)].concat()),
            form.shorts(296, &[3]),
            form.shorts(296, &[1]),
        ] {
            for (n, d) in [
                (300, 1),
                (3_000_000, 10_000),
                (30_000, 254),
                (299, 1),
                (0, 1),
            ] {
                for kinds in [[5, 5], [5, 10], [10, 5]] {
                    let ratio = [form.long(n), form.long(d)].concat();
                    let two = [ratio.clone(), ratio.clone()].concat();
                    let fields = vec![
                        (282, kinds[0], 2, two.clone()),
                        (283, kinds[1], 2, two),
                        unit.clone(),
                    ];
                    let blob = form.file(&[], &[fields]);
                    for ppi in [300.0, 299.0, 118.1102] {
                        let dpi = sane(Resolution { x: ppi, y: ppi });
                        let made = same_exif(&blob, (10, 10), dpi, true);
                        told[made.map_or(0, |(_, states)| 1 + usize::from(states))] += 1;
                    }
                }
            }
        }
    }
    assert!(told[0] > 100 && told[1] == 0 && told[2] > 4, "{told:?}");
}

#[test]
fn a_large_packet_and_a_full_directory_are_rewritten_the_same() {
    for little in [false, true] {
        let form = Form { little, big: false };
        for count in [997, 998, 999, 1000, 1001] {
            let mut fields: Vec<Field> = (0..count - 1)
                .map(|i| form.shorts(1000 + i, &[i]))
                .collect();
            fields.insert(0, form.shorts(274, &[6]));
            let blob = form.file(&[], &[fields]);
            let made = same_exif(&blob, (1, 1), Resolution::default(), true);
            assert_eq!(made.is_some(), count <= 1000);
        }
        let ratio = [form.long(72), form.long(1)].concat();
        let fields = vec![
            form.shorts(274, &[8]),
            (282, 5, 1, ratio.clone()),
            (283, 5, 1, ratio),
        ];
        let blob = form.file(&vec![7; CAP - 200], &[fields]);
        let dpi = Resolution { x: 300.0, y: 150.5 };
        assert!(same_exif(&blob, (1, 1), dpi, false).unwrap().1);
    }
}

// ------------------------------------------------------------------- 8BIM --

const PATHS: [[u16; 2]; 3] = [[1025, 1025], [2999, 2999], [2000, 2997]];

/// An 8BIM run of a few resources, those an export drops and the paths among them.
fn run(random: &mut Random) -> Vec<u8> {
    let ids: [u16; 23] = [
        0x03ED, 0x040F, 0x0422, 0x0424, 0x03EE, 0x03EF, 0x0415, 0x041D, 0x0435, 0x0404, 0x03EC,
        0x03F0, 1025, 1026, 1999, 2000, 2500, 2997, 2998, 2999, 3000, 0, 0xFFFF,
    ];
    let mut out = Vec::new();
    for _ in 0..random.below(6) {
        out.extend(b"8BIM");
        out.extend(ids[random.below(ids.len())].to_be_bytes());
        let name = [0, 0, 1, 2, 5, 255][random.below(6)];
        out.push(name as u8);
        out.extend(std::iter::repeat_n(b'n', name));
        if name % 2 == 0 {
            out.push(0);
        }
        let data = random.below(12);
        out.extend((data as u32).to_be_bytes());
        out.extend((0..data).map(|_| random.next() as u8));
        if data % 2 == 1 {
            out.push([0, 9][random.below(2)]);
        }
    }
    out
}

/// Both filters both ways; what the export's leaves.
fn same_run(blob: &[u8]) -> Option<Vec<u8>> {
    let got = live::iptc_filtered(blob);
    assert_eq!(got, oracle::iptc_filtered(blob), "{blob:?}");
    let keep = |id: u16| !PATHS.iter().any(|r| (r[0]..=r[1]).contains(&id));
    let rest = live::filtered_run(blob, &PATHS);
    assert_eq!(rest, oracle::filtered_run(blob, keep), "{blob:?}");
    assert_eq!(got.is_some(), rest.is_some());
    got
}

#[test]
fn an_8bim_run_is_filtered_the_same() {
    let mut random = Random(4402);
    // Runs left whole, cut, emptied and malformed.
    let mut left = [0; 4];
    for round in 0..150_000 {
        let whole = run(&mut random);
        let kept = same_run(&whole).expect("a run made whole walks");
        left[if kept == whole {
            0
        } else if kept.is_empty() {
            2
        } else {
            1
        }] += 1;
        assert_eq!(same_run(&kept).as_deref(), Some(&kept[..]));
        for _ in 0..3 {
            let mut bytes = whole.clone();
            tiff_inputs::spoil(&mut random, &mut bytes);
            left[3] += usize::from(same_run(&bytes).is_none());
        }
        if round % 1000 == 0 {
            for end in 0..whole.len() {
                same_run(&whole[..end]);
            }
        }
    }
    assert!(left.iter().all(|&n| n > 5000), "{left:?}");
    // A resource as large as a run may be, one byte short of it, and an odd one without its pad.
    let mut large = b"8BIM\x04\x04\0\0".to_vec();
    large.extend((CAP as u32 - 12).to_be_bytes());
    large.resize(CAP, 3);
    assert_eq!(same_run(&large).map(|run| run.len()), Some(CAP));
    assert_eq!(same_run(&large[..CAP - 1]), None);
    assert_eq!(same_run(b"8BIM\x04\x04\0\0\0\0\0\x01a"), None);
    assert!(same_run(b"8BIM\x04\x04\0\0\0\0\0\x01a\0").is_some());
    assert_eq!(same_run(b"8BIM\x04\x04\0\0\xFF\xFF\xFF\xFF"), None);
    assert_eq!(same_run(b""), Some(Vec::new()));
}

// --------------------------------------------------------------- builders --

#[test]
fn a_run_is_split_over_segments_the_same() {
    const FULL: usize = 65_519;
    let mut run = vec![0; CAP];
    let mut random = Random(4403);
    run.iter_mut().for_each(|b| *b = random.next() as u8);
    let mut lengths = vec![0, 1, 2, CAP - 1, CAP];
    for n in 1..4 {
        lengths.extend([n * FULL - 1, n * FULL, n * FULL + 1]);
    }
    for length in lengths {
        let got = live::jpeg_app13_iptc(&run[..length]);
        assert!(got == oracle::jpeg_app13_iptc(&run[..length]), "{length}");
        assert_eq!(got.len(), length.div_ceil(FULL));
        let joined: Vec<u8> = got
            .iter()
            .flat_map(|segment| &segment[4 + IPTC_ID.len()..])
            .copied()
            .collect();
        assert!(joined == run[..length]);
    }
}

#[test]
fn a_pngs_chunks_are_made_the_same() {
    let mut random = Random(4404);
    let both = |dpi: Resolution| {
        let got = live::png_phys(dpi);
        assert_eq!(got, oracle::png_phys(dpi), "{dpi:?}");
        got
    };
    for _ in 0..1_000_000 {
        let any = |random: &mut Random| f32::from_bits(random.next() as u32);
        both(Resolution {
            x: any(&mut random),
            y: any(&mut random),
        });
        both(a_resolution(&mut random));
    }
    for x in EDGES {
        for y in EDGES {
            both(Resolution { x, y });
        }
    }
    let mut packet = vec![0; CAP];
    packet.iter_mut().for_each(|b| *b = random.next() as u8);
    for length in [0, 1, 3, 255, 65_536, CAP - 1, CAP] {
        let packet = &packet[..length];
        assert!(live::png_itxt_xmp(packet) == oracle::png_itxt_xmp(packet));
    }
}

// --------------------------------------------------------------- injector --

/// What came of a stream spliced into a sink: the answer of each call the encoder made, how the splice finished, and the sink.
type Spliced = (Vec<String>, Result<(), String>, Sink);

/// What an encoder calls.
#[derive(Clone, Debug)]
enum Call {
    Write(Vec<u8>),
    /// `write` alone, which may take less.
    Part(Vec<u8>),
    Flush,
    Seek(SeekFrom),
}

fn drive(calls: &[Call], sink: &mut dyn Stream) -> Vec<String> {
    let told = |call: &Call| match call {
        Call::Write(bytes) => format!("{:?}", sink.write_all(bytes)),
        Call::Part(bytes) => format!("{:?}", sink.write(bytes)),
        Call::Flush => format!("{:?}", sink.flush()),
        Call::Seek(to) => format!("{:?}", sink.seek(*to)),
    };
    // An encoder goes no further than a call that failed; this one does, as the state after it is the injector's too.
    calls.iter().map(told).collect()
}

fn spliced(splice: Splice, extra: &[Vec<u8>], calls: &[Call], sink: &Sink) -> Spliced {
    let mut got_sink = sink.clone();
    let mut got = Vec::new();
    let finished = live::injected(splice, extra.to_vec(), &mut got_sink, &mut |out| {
        got = drive(calls, out);
    });
    let mut want_sink = sink.clone();
    let mut injector = match splice {
        Splice::Nowhere => MetadataInjector::passthrough(&mut want_sink),
        Splice::Jpeg => MetadataInjector::jpeg(&mut want_sink, extra.to_vec()),
        Splice::Png => MetadataInjector::png(&mut want_sink, extra.to_vec()),
    };
    let want = drive(calls, &mut injector);
    let want_finished = injector.finish().map(|_| ());
    assert_eq!(got, want, "{splice:?} {calls:?}");
    assert_eq!(finished, want_finished, "{splice:?} {calls:?}");
    assert!(got_sink == want_sink, "{splice:?} {calls:?}");
    (got, finished, got_sink)
}

/// An encoded stream's start, and something after it.
fn stream(random: &mut Random, splice: Splice) -> Vec<u8> {
    let few = |random: &mut Random| -> Vec<u8> {
        (0..random.below(30)).map(|_| random.next() as u8).collect()
    };
    let mut out = Vec::new();
    if splice == Splice::Png {
        out.extend(b"\x89PNG\r\n\x1a\n");
        let length = [13, 13, 13, 0, 1, 70_000][random.below(6)];
        out.extend((length as u32).to_be_bytes());
        out.extend(b"IHDR");
        out.extend(std::iter::repeat_n(6, length + 4));
    } else {
        out.extend([0xFF, 0xD8]);
        for _ in 0..random.below(5) {
            let marker = [0xE0, 0xE1, 0xE2, 0xEF, 0xFE, 0xDB, 0xF0][random.below(7)];
            let length = [0, 1, 2, 3, 40, 65_535][random.below(6)];
            out.extend([0xFF, marker]);
            out.extend((length as u16).to_be_bytes());
            out.extend(std::iter::repeat_n(marker, length.max(2) - 2));
        }
        out.extend([0xFF, 0xC0]);
    }
    out.extend(few(random));
    match random.below(12) {
        0 => out.truncate(random.below(out.len())),
        1 => {
            let at = random.below(out.len().min(24));
            out[at] ^= 1 << random.below(8);
        }
        2 => out.extend(vec![5; 140_000]),
        _ => {}
    }
    out
}

/// `stream` in the pieces an encoder writes it in.
fn pieces(random: &mut Random, stream: &[u8]) -> Vec<Call> {
    let most = [1, 2, 7, 100, 65_536, 65_537, 200_000][random.below(7)];
    // A long stream a byte at a time says no more than a short one.
    let most = if stream.len() > 2000 {
        most.max(600)
    } else {
        most
    };
    let mut calls = Vec::new();
    let mut rest = stream;
    while !rest.is_empty() {
        let (piece, after) = rest.split_at((1 + random.below(most)).min(rest.len()));
        rest = after;
        calls.push(if random.below(4) == 0 {
            Call::Part(piece.to_vec())
        } else {
            Call::Write(piece.to_vec())
        });
        match random.below(20) {
            0 => calls.push(Call::Flush),
            1 => calls.push(Call::Write(Vec::new())),
            2 if random.below(4) == 0 => calls.push(Call::Seek(SeekFrom::Start(3))),
            _ => {}
        }
    }
    calls
}

#[test]
fn a_stream_is_spliced_the_same() {
    let mut random = Random(4405);
    // Splices that finished, that never began, and that a sink stopped.
    let mut ends = [0; 3];
    for _ in 0..60_000 {
        let splice = [Splice::Jpeg, Splice::Jpeg, Splice::Png, Splice::Nowhere][random.below(4)];
        let stream = stream(&mut random, splice);
        let calls = pieces(&mut random, &stream);
        let extra: Vec<Vec<u8>> = (0..random.below(4))
            .map(|i| vec![0xA0 + i as u8; random.below(40)])
            .collect();
        let sink = Sink {
            short: [0, 0, 1, 9][random.below(4)],
            ..Sink::default()
        };
        let sink = if stream.len() > 2000 {
            Sink::default()
        } else {
            sink
        };
        let (_, finished, whole) = spliced(splice, &extra, &calls, &sink);
        ends[usize::from(finished.is_err())] += 1;
        // Then into a sink that fails at one of its calls.
        let good = random.below(whole.calls.len() + 1);
        let failing = Sink {
            good: Some(good),
            ..sink
        };
        let (told, ..) = spliced(splice, &extra, &calls, &failing);
        ends[2] += usize::from(told.iter().any(|told| told.contains("disk")));
    }
    assert!(ends.iter().all(|&n| n > 3000), "{ends:?}");
}

#[test]
fn every_failing_call_of_a_splice_leaves_the_same() {
    let extra = [vec![1; 5], Vec::new(), vec![2; 9]];
    let jpeg = b"\xFF\xD8\xFF\xE0\0\x04ab\xFF\xFE\0\x02\xFF\xC0rest".to_vec();
    let png = [
        b"\x89PNG\r\n\x1a\n\0\0\0\x0DIHDR".as_slice(),
        &[7; 17],
        b"rest",
    ]
    .concat();
    for (splice, stream) in [(Splice::Jpeg, jpeg), (Splice::Png, png)] {
        for size in 1..=stream.len() {
            let calls: Vec<Call> = stream
                .chunks(size)
                .map(|piece| Call::Write(piece.to_vec()))
                .collect();
            let (_, finished, whole) = spliced(splice, &extra, &calls, &Sink::default());
            assert_eq!(finished, Ok(()));
            for good in 0..whole.calls.len() {
                let (.., cut) = spliced(splice, &extra, &calls, &Sink::failing(good));
                assert!(cut.bytes.len() < whole.bytes.len());
            }
        }
        // A stream cut before its splice is an error that says so.
        for end in 0..stream.len() {
            let calls = [Call::Write(stream[..end].to_vec())];
            let (_, finished, _) = spliced(splice, &extra, &calls, &Sink::default());
            let head = if splice == Splice::Jpeg { 16 } else { 33 };
            assert_eq!(finished.is_err(), end < head, "{end}");
        }
    }
}

// ------------------------------------------------------------ whole files --

/// A sidecar with each packet there or not, as an export of an image of `size` makes them.
pub fn sidecar(random: &mut Random, size: (u32, u32)) -> Side {
    let form = Form {
        little: random.below(2) == 0,
        big: false,
    };
    let dpi = a_resolution(random);
    let exif = form.file(&[9; 20], &[capture(random, form)]);
    let xmp = xmp_normalized(&xmp_inputs::packet(random, 2, 3), dpi);
    let run = run(random);
    let there = |random: &mut Random| random.below(3) > 0;
    let mut side = Side {
        icc: there(random).then(|| vec![3; random.below(300)]),
        exif: there(random)
            .then(|| live::exif_normalized(&exif, size, dpi, true))
            .flatten()
            .map(|made| made.0),
        xmp: there(random).then_some(xmp),
        iptc: there(random)
            .then(|| live::iptc_filtered(&run))
            .flatten()
            .filter(|run| !run.is_empty()),
        dpi: there(random).then_some(dpi),
        ..Side::default()
    };
    if random.below(20) == 0 {
        side.iptc = Some([b"8BIM\x04\x04\0\0\0\x03\0\0".as_slice(), &[4; 196_608]].concat());
    }
    if let Some(xmp) = &side.xmp {
        side.jpeg_xmp = jpeg_xmp_segments(xmp).unwrap_or_default();
    }
    side
}

/// The same sidecar for the oracle.
pub fn theirs(side: &Side) -> EncodeSidecar<'_> {
    let spots = side.spots.clone();
    EncodeSidecar {
        icc: side.icc.as_deref(),
        exif: side.exif.clone(),
        xmp: side.xmp.clone(),
        jpeg_xmp: side.jpeg_xmp.clone(),
        iptc: side.iptc.clone(),
        dpi: side.dpi,
        spots: spots.map(|s| crate::tiff_encode_oracle::TiffSpotPlanes {
            resources: s.resources,
            extra_samples: s.extra_samples,
            planes: s.planes,
        }),
        paths: side.paths.clone(),
    }
}

#[test]
fn a_jpeg_a_png_and_a_webp_are_written_the_same() {
    const RGB: [u8; 90] = [77; 90];
    let mut random = Random(4406);
    let mut packets = [0; 4];
    for round in 0..6000 {
        let side = sidecar(&mut random, (6, 5));
        let (segments, chunks) = (side.jpeg_segments(), side.png_chunks());
        assert!(segments == theirs(&side).jpeg_segments());
        assert!(chunks == theirs(&side).png_chunks());
        let (icc, exif) = (&side.icc, &side.exif);
        let encode = |splice: Splice, out: &mut dyn Stream| {
            let told = match splice {
                Splice::Jpeg => {
                    let mut encoder = JpegEncoder::new_with_quality(out, 90);
                    icc.iter()
                        .for_each(|p| encoder.set_icc_profile(p.clone()).unwrap());
                    exif.iter()
                        .for_each(|p| encoder.set_exif_metadata(p.clone()).unwrap());
                    encoder.write_image(&RGB, 6, 5, ExtendedColorType::Rgb8)
                }
                Splice::Png => {
                    let mut encoder = PngEncoder::new(out);
                    icc.iter()
                        .for_each(|p| encoder.set_icc_profile(p.clone()).unwrap());
                    exif.iter()
                        .for_each(|p| encoder.set_exif_metadata(p.clone()).unwrap());
                    encoder.write_image(&RGB, 6, 5, ExtendedColorType::Rgb8)
                }
                Splice::Nowhere => {
                    let mut encoder = WebPEncoder::new_lossless(out);
                    icc.iter()
                        .for_each(|p| encoder.set_icc_profile(p.clone()).unwrap());
                    exif.iter()
                        .for_each(|p| encoder.set_exif_metadata(p.clone()).unwrap());
                    encoder.write_image(&RGB, 6, 5, ExtendedColorType::Rgb8)
                }
            };
            told.map_err(|e| e.to_string())
        };
        for (splice, extra) in [
            (Splice::Jpeg, &segments),
            (Splice::Png, &chunks),
            (Splice::Nowhere, &Vec::new()),
        ] {
            let both = |sink: &Sink| {
                let (mut got, mut want) = (sink.clone(), sink.clone());
                let mut answers = [Ok(()), Ok(())];
                let finished = live::injected(splice, extra.clone(), &mut got, &mut |out| {
                    answers[0] = encode(splice, out);
                });
                let mut injector = match splice {
                    Splice::Nowhere => MetadataInjector::passthrough(&mut want),
                    Splice::Jpeg => MetadataInjector::jpeg(&mut want, extra.clone()),
                    Splice::Png => MetadataInjector::png(&mut want, extra.clone()),
                };
                answers[1] = encode(splice, &mut injector);
                let want_finished = injector.finish().map(|_| ());
                assert_eq!(answers[0], answers[1]);
                assert_eq!(finished, want_finished);
                assert!(got == want, "{splice:?} {side:?}");
                (answers[0].clone(), got)
            };
            let (answer, whole) = both(&Sink::default());
            assert_eq!(answer, Ok(()));
            if round % 40 == 0 {
                for good in 0..whole.calls.len() {
                    let _ = both(&Sink::failing(good));
                }
            }
            if splice == Splice::Nowhere {
                let exif = side.exif.as_deref().unwrap_or_default();
                assert!(whole
                    .bytes
                    .windows(exif.len().max(1))
                    .any(|w| exif.is_empty() || w == exif));
                continue;
            }
            // The file read back has what was attached.
            let read = scan_report(&whole.bytes);
            assert_eq!(read.warnings, Vec::<String>::new());
            assert_eq!(read.metadata.exif.as_deref(), side.exif.as_deref());
            if splice == Splice::Png || side.jpeg_xmp.len() == 1 {
                assert_eq!(read.metadata.xmp.as_deref(), side.xmp.as_deref());
            }
            if splice == Splice::Jpeg {
                assert_eq!(read.metadata.iptc.as_deref(), side.iptc.as_deref());
            }
            let there = [
                side.exif.is_some(),
                side.xmp.is_some(),
                side.iptc.is_some(),
                side.dpi.is_some(),
            ];
            packets
                .iter_mut()
                .zip(there)
                .for_each(|(n, there)| *n += usize::from(there));
        }
    }
    assert!(packets.iter().all(|&n| n > 2000), "{packets:?}");
}
