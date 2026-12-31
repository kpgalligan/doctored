//! What reads a TIFF's directories in `blood/` against the Rust it replaced (`common/<module>_oracle.rs`), over whole
//! files: every answer, every refusal and every read made, for files of each form and order, cut at every length, spoilt
//! in a few hundred thousand ways, and with each limit at its edge.

use std::ops::Range;

use doctored_core::blood::probe_files as live;

use crate::bitmap_codec_oracle as bitmap;
use crate::random_bits::Random;
use crate::tiff_directory_oracle as directory;
use crate::tiff_inputs::{file, layer_block, spoil, Field, Form};
use crate::tiff_layer_block_oracle as block;
use crate::tiff_layers_oracle as layers;
use crate::tiff_pages_oracle as pages;
use crate::tiff_spot_samples_oracle as spot;
use crate::tiff_view_oracle::Tiff;

/// How many of the files a run compared had something for each reader.
#[derive(Debug, Default)]
struct Seen {
    directories: usize,
    layered: usize,
    blocks: usize,
    chains: usize,
    skipped: usize,
    stopped: usize,
    spots: usize,
    short: usize,
    bitmaps: usize,
}

type Reads = Vec<(u64, usize)>;

/// `run` over a reader of `bytes` that logs what it is asked, and the log.
fn logged<T>(bytes: &[u8], run: impl FnOnce(&mut live::Reader) -> T) -> (T, Reads) {
    let mut log = Vec::new();
    let answer = run(&mut live::logged(bytes, &mut log));
    (answer, log)
}

/// The tags the readers ask for, and one nothing does.
const TAGS: [u16; 21] = [
    254, 256, 257, 258, 259, 262, 266, 273, 274, 277, 278, 284, 322, 324, 332, 338, 339, 34377,
    34675, 37724, 9,
];

fn want_directory(read: &mut live::Reader, tags: &[u16], max: u32) -> Option<Vec<live::TagFacts>> {
    let found = directory::Directory::first(read)?;
    let facts = |&tag: &u16| {
        let entry = found.entry(tag).map(|e| (e.kind, e.count, e.at, e.value));
        (entry, found.scalar(tag), found.shorts(tag, max, read))
    };
    Some(tags.iter().map(facts).collect())
}

fn want_layers(bytes: &[u8]) -> Option<live::Layers<'_>> {
    let (order, found) = layers::locate_ordered(bytes)?;
    Some(live::Layers {
        little: order == layers::ByteOrder::Little,
        size: (found.width, found.height),
        model: (found.depth, found.color),
        parts: [
            Some(found.info),
            Some(found.blocks),
            Some(found.resources),
            found.icc,
            found.strip,
        ],
        resolution: found.resolution.map(|r| [r.x, r.y]),
    })
}

type View = Option<((bool, bool, usize), Option<live::Ifd>)>;

fn want_view(bytes: &[u8], whole: bool, at: usize) -> View {
    let t = if whole {
        Tiff::file(bytes)
    } else {
        Tiff::new(bytes)
    }?;
    let ends = |r: Range<usize>| [r.start, r.end];
    let ifd = t.ifd(at).map(|(entries, link)| {
        let entries = entries.iter();
        let entry = |e: &crate::tiff_view_oracle::Entry| {
            (e.tag, e.kind, e.count, e.field, t.data_range(e).map(ends))
        };
        (entries.map(entry).collect(), link)
    });
    Some(((t.big_endian, t.big, t.ifd0), ifd))
}

fn want_pages(bytes: &mut [u8], most: usize) -> Option<live::Pages> {
    let found = pages::read(bytes)?;
    let numbers = 1..=found.count();
    Some(live::Pages {
        count: found.count(),
        admitted: found.admitted().to_vec(),
        first: found.first_image_is_page_one(),
        sizes: numbers.clone().map(|n| found.size(n)).collect(),
        notes: found.notes(),
        patched: numbers
            .take(most + 1)
            .map(|n| pages::with_page(bytes, &found, n, <[u8]>::to_vec))
            .collect(),
    })
}

fn want_spot(bytes: &[u8], saved: &[usize], decode: bool) -> Option<live::SpotFacts> {
    let layout = spot::TiffSpotLayout::of(bytes)?;
    let not = || "not decoded".to_string();
    Some((
        (
            [layout.width, layout.height],
            [layout.colour, layout.bytes, layout.samples],
            layout.transparency,
            [layout.planar, layout.upright, layout.compression_read],
        ),
        spot::saved_chunks_held(bytes, &layout),
        if decode {
            spot::saved_planes_decode(bytes, &layout, saved)
        } else {
            Err(not())
        },
        if decode {
            spot::read_saved_planes(bytes, &layout, saved)
        } else {
            Err(not())
        },
    ))
}

fn want_bitmap(read: &mut live::Reader) -> Option<live::BitmapTiff> {
    let f = bitmap::tiff_facts(read)?;
    Some(((f.width, f.height), f.icc, f.white_is_zero))
}

/// Everything the core reads from `bytes` by itself, both ways. The `tiff` crate's decode runs where the layout is small,
/// since a spoilt file may ask it for a great deal.
fn same(random: &mut Random, bytes: &mut Vec<u8>, seen: &mut Seen, case: &str) {
    let max = [1, 2, 3, 64, 768][random.below(5)];
    let got = logged(bytes, |read| live::directory(read, &TAGS, max));
    let want = logged(bytes, |read| want_directory(read, &TAGS, max));
    assert_eq!(got, want, "{case}: directory, at most {max}");
    seen.directories += usize::from(got.0.is_some());

    let got = live::layers(bytes);
    assert_eq!(got, want_layers(bytes), "{case}: layers");
    seen.layered += usize::from(got.is_some());
    let size = [bytes.len() as u64, random.below(bytes.len() + 1) as u64][random.below(2)];
    let got = logged(bytes, |read| live::layered(read, size));
    let want = logged(bytes, |read| {
        (layers::in_reader(read, size), block::in_reader(read))
    });
    assert_eq!(got, want, "{case}: a layered file of {size}");
    seen.blocks += usize::from(got.0 .1);

    let at = [8, 16, random.below(bytes.len() + 3), usize::MAX - 3][random.below(4)];
    for whole in [false, true] {
        let first = want_view(bytes, whole, 0).map_or(0, |(head, _)| head.2);
        for at in [first, at] {
            let got = live::view(bytes, whole, at);
            assert_eq!(
                got,
                want_view(bytes, whole, at),
                "{case}: directory at {at}"
            );
        }
    }

    let before = bytes.clone();
    let got = live::pages(bytes, 3);
    assert!(*bytes == before, "{case}: the bytes come back");
    assert_eq!(got, want_pages(bytes, 3), "{case}: pages");
    if let Some(got) = got {
        seen.chains += 1;
        seen.skipped += usize::from(got.admitted.len() < got.count);
        seen.stopped += usize::from(got.notes.iter().any(|note| note.contains("damaged after")));
    }

    let small = spot::TiffSpotLayout::of(bytes).is_some_and(|l| l.read_bytes() < 1 << 16);
    let saved = [random.below(3), random.below(2)];
    let got = live::spot(bytes, &saved, small);
    let want = want_spot(bytes, &saved, small);
    assert_eq!(got, want, "{case}: spots {saved:?}");
    seen.spots += usize::from(got.is_some());
    seen.short += usize::from(got.is_some_and(|got| got.1.is_err()));

    let got = logged(bytes, |read| live::bitmap_tiff(read));
    let want = logged(bytes, |read| want_bitmap(read));
    assert_eq!(got.0, want.0, "{case}: bitmap");
    seen.bitmaps += usize::from(got.0.is_some());
}

/// The fixtures Photoshop wrote.
fn fixtures() -> Vec<(String, Vec<u8>)> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
    let folders = [
        "photoshop_spot_tiff",
        "psd_photoshop/tiff_little_endian_modes",
        "float_11f",
    ];
    let mut out = Vec::new();
    for folder in folders {
        for entry in std::fs::read_dir(format!("{root}{folder}")).expect("fixtures") {
            let path = entry.expect("an entry").path();
            if path.extension().is_some_and(|e| e == "tif" || e == "tiff") {
                out.push((
                    path.display().to_string(),
                    std::fs::read(&path).expect("a file"),
                ));
            }
        }
    }
    assert!(out.len() >= 40, "{}", out.len());
    out.sort();
    out
}

#[test]
fn every_photoshop_file_reads_the_same_and_from_its_path() {
    let mut random = Random(3601);
    let mut seen = Seen::default();
    for (path, mut bytes) in fixtures() {
        same(&mut random, &mut bytes, &mut seen, &path);
        let got = live::layered_file(&path);
        assert_eq!(
            got,
            (layers::has_layers(&path), block::has_layer_block(&path)),
            "{path}"
        );
    }
    assert!(
        seen.layered > 30 && seen.blocks > 30 && seen.spots > 5,
        "{seen:?}"
    );
    let missing = "/nowhere/at/all.tif";
    assert_eq!(live::layered_file(missing), (false, false));
}

#[test]
fn a_file_cut_at_every_length_reads_the_same() {
    let mut random = Random(3602);
    let mut seen = Seen::default();
    for round in 0..60 {
        let whole = file(&mut random);
        for end in 0..=whole.len() {
            let mut cut = whole[..end].to_vec();
            same(
                &mut random,
                &mut cut,
                &mut seen,
                &format!("{round}: cut at {end}"),
            );
        }
    }
    assert!(
        seen.directories > 1000 && seen.stopped > 1000 && seen.short > 20,
        "{seen:?}"
    );
}

/// `count` spoilt files from `seed`, a fifth of them whole.
fn spoilt(seed: u64, count: usize) {
    let mut random = Random(seed);
    let mut seen = Seen::default();
    let mut whole = file(&mut random);
    for round in 0..count {
        if round % 8 == 0 {
            whole = file(&mut random);
        }
        let mut bytes = whole.clone();
        if round % 5 != 0 {
            spoil(&mut random, &mut bytes);
        }
        same(
            &mut random,
            &mut bytes,
            &mut seen,
            &format!("seed {seed}, round {round}"),
        );
    }
    let least = [
        seen.directories,
        seen.layered,
        seen.blocks,
        seen.chains,
        seen.skipped,
        seen.stopped,
        seen.spots,
        seen.short,
        seen.bitmaps,
    ];
    assert!(least.iter().all(|&n| n > count / 1000), "{seen:?}");
}

#[test]
fn spoilt_files_read_the_same() {
    spoilt(3603, 300_000);
}

#[test]
fn more_spoilt_files_read_the_same() {
    spoilt(3604, 300_000);
}

#[test]
fn still_more_spoilt_files_read_the_same() {
    spoilt(3605, 300_000);
}

#[test]
fn spoilt_photoshop_files_read_the_same() {
    let mut random = Random(3606);
    let mut seen = Seen::default();
    let files: Vec<_> = fixtures()
        .into_iter()
        .filter(|(_, b)| b.len() < 60_000)
        .collect();
    assert!(files.len() > 10, "{}", files.len());
    for round in 0..12_000 {
        let (path, whole) = &files[random.below(files.len())];
        let mut bytes = whole.clone();
        // Half the damage falls on the last tenth, where these files keep their directory.
        if round % 2 == 0 {
            let from = bytes.len() - bytes.len() / 10;
            let mut tail = bytes.split_off(from);
            spoil(&mut random, &mut tail);
            bytes.extend(tail);
        } else {
            spoil(&mut random, &mut bytes);
        }
        same(
            &mut random,
            &mut bytes,
            &mut seen,
            &format!("{round}: {path}"),
        );
    }
    assert!(seen.layered > 1000 && seen.spots > 100, "{seen:?}");
}

/// A page of `width` × `height` with one strip, and more fields.
fn page(form: Form, width: u32, height: u32, more: Vec<Field>) -> Vec<Field> {
    let mut fields = vec![
        form.longs(256, &[width]),
        form.longs(257, &[height]),
        form.shorts(258, &[8]),
        form.shorts(262, &[1]),
        form.longs(273, &[16]),
    ];
    fields.extend(more);
    fields
}

#[test]
fn a_chain_past_each_limit_reads_the_same() {
    let mut random = Random(3607);
    let mut seen = Seen::default();
    for (little, big) in [(false, false), (true, false), (false, true), (true, true)] {
        let form = Form { little, big };
        // The most layers, one more, the most images, one more; then the most pixels, from both sides.
        for count in [1023, 1024, 1025, 4095, 4096, 4097] {
            let chain = vec![page(form, 3, 2, vec![]); count];
            let mut bytes = form.file(&[0; 8], &chain);
            same(
                &mut random,
                &mut bytes,
                &mut seen,
                &format!("{form:?}: {count} images"),
            );
        }
        let most = live::MAX_LAYER_PIXELS as u32;
        for (first, rest) in [
            (most - 6, 3),
            (most - 5, 3),
            (most, 1),
            (u32::MAX, u32::MAX),
        ] {
            let chain = [page(form, first, 1, vec![]), page(form, rest, 2, vec![])];
            let mut bytes = form.file(&[0; 8], &chain);
            same(
                &mut random,
                &mut bytes,
                &mut seen,
                &format!("{form:?}: {first} pixels"),
            );
        }
        // An Exif thumbnail, and one that is not smaller.
        for (width, height) in [(2, 1), (3, 1), (2, 2), (9, 9)] {
            let chain = [
                page(form, 3, 2, vec![form.longs(34665, &[8])]),
                page(form, width, height, vec![]),
            ];
            let mut bytes = form.file(&[0; 8], &chain);
            same(
                &mut random,
                &mut bytes,
                &mut seen,
                &format!("{form:?}: {width} × {height}"),
            );
        }
        // Each directory's length about both limits, 1,000 entries and 4,096.
        for count in [0u16, 1, 995, 996, 4091, 4092] {
            let more = (0..count).map(|i| form.shorts(40_000 + i, &[i])).collect();
            let mut bytes = form.file(&[0; 8], &[page(form, 3, 2, more), page(form, 3, 2, vec![])]);
            same(
                &mut random,
                &mut bytes,
                &mut seen,
                &format!("{form:?}: {count} more fields"),
            );
        }
    }
    assert!(seen.stopped >= 4 && seen.skipped > 10, "{seen:?}");
}

#[test]
fn a_chain_that_loops_reads_the_same() {
    let mut random = Random(3608);
    let mut seen = Seen::default();
    for round in 0..400 {
        let form = Form {
            little: round % 2 == 0,
            big: round % 4 < 2,
        };
        let count = 1 + random.below(5);
        let mut bytes = form.file(&[0; 8], &vec![page(form, 3, 2, vec![]); count]);
        // The last link names any directory, a byte near one, or the header.
        let mut starts = Vec::new();
        let mut at = want_view(&bytes, true, 0).expect("a file").0 .2;
        let mut link = 0;
        while at != 0 {
            starts.push(at);
            link = want_view(&bytes, true, at)
                .expect("a file")
                .1
                .expect("a directory")
                .1;
            let t = Tiff::file(&bytes).expect("a file");
            at = t.offset_at(link).expect("a link");
        }
        let to = starts[random.below(starts.len())] + [0, 0, 0, 1, 2][random.below(5)];
        let laid = form.wide(if round % 9 == 0 { 7 } else { to as u64 });
        bytes[link..link + laid.len()].copy_from_slice(&laid);
        same(
            &mut random,
            &mut bytes,
            &mut seen,
            &format!("{round}: back to {to}"),
        );
    }
    assert!(seen.stopped > 300, "{seen:?}");
}

#[test]
fn a_layer_block_past_each_limit_reads_the_same() {
    let mut random = Random(3609);
    let mut seen = Seen::default();
    for (little, big) in [(false, false), (true, false), (false, true), (true, true)] {
        let form = Form { little, big };
        let signature = if little { b"MIB8" } else { b"8BIM" };
        let image = |block: Vec<u8>, count: u64, kind: u16| {
            let mut fields = vec![
                form.longs(256, &[3]),
                form.longs(257, &[2]),
                form.shorts(258, &[8, 8, 8]),
                form.shorts(262, &[2]),
                form.shorts(277, &[3]),
            ];
            fields.push((37724, kind, count, block));
            form.file(&[0; 8], &[fields])
        };
        // The layers stand behind as many blocks as are walked, or one more.
        for before in [0, 1, 4094, 4095, 4096] {
            let mut entries: Vec<_> = (0..before).map(|_| (signature, b"Patt", vec![])).collect();
            entries.push((signature, b"Layr", vec![0, 1]));
            let block = layer_block(&entries);
            let count = block.len() as u64;
            let mut bytes = image(block, count, 7);
            same(
                &mut random,
                &mut bytes,
                &mut seen,
                &format!("{form:?}: behind {before}"),
            );
        }
        // The value's stated length about each part of it, and past what 32 or 64 bits hold.
        for body in [vec![], vec![1], vec![0, 0], vec![0, 1], vec![1, 0, 5]] {
            let block = layer_block(&[(signature, b"Patt", vec![9]), (signature, b"Layr", body)]);
            let whole = block.len() as u64;
            for count in (0..whole + 6).chain([0xFFFF_FFF0, 0xFFFF_FFFF, u64::MAX - 9, u64::MAX]) {
                for kind in [1, 7, 2] {
                    let mut bytes = image(block.clone(), count, kind);
                    let case = format!("{form:?}: {count} of {whole}, type {kind}");
                    same(&mut random, &mut bytes, &mut seen, &case);
                }
            }
        }
    }
    assert!(seen.layered > 20 && seen.blocks > 20, "{seen:?}");
}

#[test]
fn a_patch_lies_over_every_read() {
    let mut random = Random(3610);
    for round in 0..4000 {
        let bytes: Vec<u8> = (0..random.below(60)).map(|_| random.next() as u8).collect();
        let patches: Vec<(u64, Vec<u8>)> = (0..random.below(4))
            .map(|_| {
                let at = match random.below(9) {
                    0 => u64::MAX - random.below(3) as u64,
                    _ => random.below(66) as u64,
                };
                (
                    at,
                    (0..random.below(9)).map(|_| random.next() as u8).collect(),
                )
            })
            .collect();
        let (from, step) = (random.below(66) as u64, 1 + random.below(20));
        let mut want = Vec::new();
        let mut stream = directory::Overlay::new(&bytes, &patches);
        std::io::Seek::seek(&mut stream, std::io::SeekFrom::Start(from)).unwrap();
        let mut buffer = vec![0; step];
        loop {
            let n = std::io::Read::read(&mut stream, &mut buffer).unwrap();
            if n == 0 {
                break;
            }
            want.extend_from_slice(&buffer[..n]);
        }
        let got = live::overlaid(&bytes, &patches, from, step);
        assert_eq!(got, want, "{round}: {patches:?} from {from} by {step}");
    }
}

#[test]
fn every_spot_sample_is_stored_the_same() {
    let sixteen: Vec<u16> = (0..=u16::MAX).collect();
    let eight: Vec<u8> = (0..=u8::MAX).collect();
    for depth in [8, 16] {
        let want: Vec<u16> = eight
            .iter()
            .map(|&v| spot::stored_sample(v.into(), false, depth))
            .collect();
        assert_eq!(live::spot_stored8(&eight, depth), want);
        let want: Vec<u16> = sixteen
            .iter()
            .map(|&v| spot::stored_sample(v, true, depth))
            .collect();
        assert_eq!(live::spot_stored16(&sixteen, depth), want);
    }
    for v in sixteen
        .iter()
        .step_by(7)
        .copied()
        .chain([254, 255, 256, 65535])
    {
        for max in [255, 65535, 0] {
            assert_eq!(
                live::psd_stored(v, max),
                max.saturating_sub(v),
                "{v} of {max}"
            );
        }
    }
    // A plane out of interleaved samples, long enough and too short.
    let mut random = Random(3611);
    for round in 0..600 {
        let (samples, count) = (1 + random.below(6), random.below(40));
        let sample = random.below(samples);
        let length = (samples * count + 3).saturating_sub(random.below(7));
        let raw16: Vec<u16> = (0..length).map(|_| random.next() as u16).collect();
        let raw8: Vec<u8> = raw16.iter().map(|&v| v as u8).collect();
        let plane = |max: u16, at: &dyn Fn(usize) -> Option<u16>| -> Option<Vec<u16>> {
            (0..count)
                .map(|p| Some(max - at(p * samples + sample)?))
                .collect()
        };
        let case = format!("{round}: {samples} samples, {count} pixels, {length} long");
        let want = plane(255, &|i| raw8.get(i).map(|&v| v.into()));
        assert_eq!(
            live::spot_plane(Ok(&raw8), samples, sample, count),
            want,
            "{case}"
        );
        let want = plane(65535, &|i| raw16.get(i).copied());
        assert_eq!(
            live::spot_plane(Err(&raw16), samples, sample, count),
            want,
            "{case}"
        );
    }
}

#[test]
fn a_reader_that_panics_is_the_callers_panic() {
    let form = Form {
        little: true,
        big: false,
    };
    let whole = form.file(
        &[0; 8],
        &[page(form, 3, 2, vec![form.shorts(339, &[1, 1, 1])])],
    );
    // The header, the count, the entries, then an array's values.
    for stop in 0..4 {
        let mut asked = 0;
        let mut read = |offset: u64, length: usize| {
            asked += 1;
            assert!(asked <= stop, "read {stop} failed");
            let start = offset as usize;
            whole.get(start..start + length).map(<[u8]>::to_vec)
        };
        let run = std::panic::AssertUnwindSafe(|| live::directory(&mut read, &[339], 64));
        let payload = std::panic::catch_unwind(run).expect_err("the reader's panic");
        let why = payload.downcast_ref::<String>().expect("its message");
        assert_eq!(*why, format!("read {stop} failed"));
    }
}
