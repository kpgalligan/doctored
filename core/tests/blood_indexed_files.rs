//! Indexed Color's files (`blood/indexed_{io,tiff,encode,export,clipboard}.blood`) against the Rust they replaced
//! (`common/indexed_{io,tiff,encode,export}_oracle.rs`): which PNG, GIF and palette TIFF files open and what their heads say, whole, cut
//! at every length, every byte spoilt and at random; the rows, the turn and the alpha of what the decoders make; the written tables and
//! rows; and every plan and refusal.

use std::io::Cursor;

use doctored_core::blood::probe_modes::{self as live, Indexed};
use doctored_core::icc::IccProfile;

use crate::gray_fixture::{chunk, gray_icc, iccp};
use crate::indexed_io_oracle::{self as old, Facts, IndexedSource};
use crate::job_oracle::{controlled, same_job, Job, JobContext};
use crate::random_bits::Random;
use crate::tiff_inputs::{self, Form};
use crate::{indexed_encode_oracle as old_encode, indexed_export_oracle as old_export};
use crate::{indexed_tiff_oracle as old_tiff, tiff_directory_oracle as directory};

fn told(source: IndexedSource, facts: Facts) -> Indexed {
    Indexed {
        source: source as u32,
        size: (facts.width, facts.height),
        depth: facts.depth.into(),
        palette: facts.palette,
        transparent: facts.transparent,
        icc: facts.icc,
        alpha: facts.tiff.as_ref().is_some_and(|t| t.alpha),
        patches: facts.tiff.map_or(Vec::new(), |t| t.patches),
    }
}

/// Both answers for a whole file, which are the same.
fn same(bytes: &[u8]) -> Option<Indexed> {
    if huge(bytes) {
        return None;
    }
    let want = old::facts(bytes).map(|(source, facts)| told(source, facts));
    let got = live::indexed_facts(bytes);
    assert_eq!(got, want, "{}", bytes.escape_ascii());
    if bytes.starts_with(b"GIF8") && bytes.get(5) == Some(&b'a') {
        // Read from a stream, and as far.
        let (mut a, mut b) = (Cursor::new(bytes), Cursor::new(bytes));
        let want = old::gif_facts(&mut a).map(|facts| told(IndexedSource::Gif, facts));
        assert_eq!(live::gif_facts_read(&mut b), want);
        assert_eq!(a.position(), b.position(), "{}", bytes.escape_ascii());
    }
    want
}

/// Whether a TIFF states no BitsPerSample and a SamplesPerPixel past any file's: the Rust made a list of that many ones, up to 8 GB of
/// them, before it refused the file, and the port makes none. It is left out for its time alone.
fn huge(bytes: &[u8]) -> bool {
    directory::Directory::first(&mut directory::bytes_reader(bytes)).is_some_and(|found| {
        found.entry(258).is_none() && found.scalar(277).is_some_and(|n| n > 100_000)
    })
}

fn pick<T: Copy>(r: &mut Random, from: &[T]) -> T {
    from[r.below(from.len())]
}

fn colours(r: &mut Random, count: usize) -> Vec<u8> {
    (0..count * 3).map(|_| r.next() as u8).collect()
}

/// A profile an Indexed file keeps, or one it does not.
fn profile(r: &mut Random) -> Vec<u8> {
    match r.below(8) {
        0 => gray_icc("Gray", 2.2),
        1 => b"no profile at all".to_vec(),
        2 => IccProfile::display_p3().bytes().to_vec(),
        _ => IccProfile::srgb().bytes().to_vec(),
    }
}

/// An indexed PNG's signature and chunks, or nearly one's.
fn png(r: &mut Random) -> Vec<u8> {
    let depth = pick(r, &[1, 2, 4, 8, 8, 8, 16, 3]);
    let most = 1usize << depth.min(8);
    let entries = match r.below(6) {
        0 => pick(r, &[0, 1, 2, 3, 255, 256, 257]),
        _ => 2 + r.below(most - 1),
    };
    let mut header = Vec::new();
    for side in [1 + r.below(70_000) as u32, r.next() as u32 >> r.below(32)] {
        header.extend(side.to_be_bytes());
    }
    header.extend([depth, pick(r, &[3, 3, 3, 3, 3, 3, 0, 2]), 0, 0, 0]);
    let mut body = Vec::new();
    for _ in 0..r.below(5) {
        body.push(match r.below(11) {
            0 | 1 | 9 | 10 => {
                // All opaque but at most one, or not.
                let mut alphas = vec![255u8; 1 + r.below(entries + 1)];
                for _ in 0..pick(r, &[0, 1, 1, 1, 2]) {
                    let at = r.below(alphas.len());
                    alphas[at] = pick(r, &[0, 0, 0, 0, 0, 255, 254, 1]);
                }
                chunk(b"tRNS", &alphas)
            }
            2 => iccp(&profile(r)),
            3 => chunk(b"sRGB", &[0]),
            4 => chunk(b"gAMA", &pick(r, &[45455u32, 0, 1, 220_000]).to_be_bytes()),
            5 => chunk(b"cHRM", &vec![9; pick(r, &[32, 31])]),
            6 => chunk(b"tEXt", b"Title\0an indexed picture"),
            7 if r.below(3) == 0 => chunk(b"acTL", &[0; 8]),
            _ => chunk(b"pHYs", &[0, 0, 0, 1, 0, 0, 0, 1, 0]),
        });
    }
    for _ in 0..pick(r, &[1, 1, 1, 1, 0, 2]) {
        let mut table = colours(r, entries);
        if r.below(20) == 0 {
            table.push(0);
        }
        let at = r.below(body.len() + 1);
        body.insert(at, chunk(b"PLTE", &table));
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend(chunk(b"IHDR", &header));
    out.extend(body.concat());
    out.extend(chunk(b"IDAT", &[1, 2, 3]));
    out
}

fn blocks(r: &mut Random, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for piece in bytes.chunks(1 + r.below(255)) {
        out.push(piece.len() as u8);
        out.extend_from_slice(piece);
    }
    out.push(0);
    out
}

/// A GIF of one image, or nearly one.
fn gif(r: &mut Random) -> Vec<u8> {
    let mut out = pick(r, &[*b"GIF87a", *b"GIF89a"]).to_vec();
    let (w, h) = (r.below(600) as u16, r.below(600) as u16);
    out.extend(w.to_le_bytes());
    out.extend(h.to_le_bytes());
    let global = (r.below(5) > 0).then(|| r.below(8) as u8);
    out.extend([0x70 | global.map_or(0, |n| 0x80 | n), 0, 0]);
    if let Some(n) = global {
        out.extend(colours(r, 2 << n));
    }
    for _ in 0..pick(r, &[1, 1, 1, 1, 1, 1, 0, 2]) {
        for _ in 0..r.below(4) {
            let (label, body) = match r.below(8) {
                0..=3 => (
                    0xF9,
                    vec![
                        r.next() as u8,
                        0,
                        0,
                        pick(r, &[0, 1, 2, 3, 4, 8, 16, 32, 128, 255]),
                    ],
                ),
                4 => (0xF9, vec![1, 2, 3]),
                5 => (0xFF, b"NETSCAPE2.0\x01\0\0".to_vec()),
                6 if r.below(4) == 0 => (0xFF, b"ICCRGBG1012 and a profile".to_vec()),
                _ => (0xFE, (0..r.below(700)).map(|_| r.next() as u8).collect()),
            };
            out.extend([0x21, label]);
            out.extend(match r.below(3) {
                0 => blocks(r, &body),
                // An extension's first block is whole.
                _ => {
                    let first = body.len().min(255);
                    let mut made = vec![first as u8];
                    made.extend_from_slice(&body[..first]);
                    made.push(0);
                    if first == 0 {
                        made.pop();
                    }
                    made
                }
            });
        }
        let local = (r.below(3) == 0).then(|| r.below(8) as u8);
        out.push(0x2C);
        let place = if r.below(12) == 0 { 1u16 } else { 0 };
        for v in [place, 0, w, if r.below(12) == 0 { h / 2 } else { h }] {
            out.extend(v.to_le_bytes());
        }
        out.push(local.map_or(0, |n| 0x80 | n));
        if let Some(n) = local {
            out.extend(colours(r, 2 << n));
        }
        out.push(8);
        let data: Vec<u8> = (0..r.below(900)).map(|_| r.next() as u8).collect();
        out.extend(blocks(r, &data));
    }
    match r.below(5) {
        0 => {}
        1 => out.push(7),
        _ => out.push(0x3B),
    }
    out
}

/// A palette TIFF, or nearly one.
fn tiff(r: &mut Random) -> Vec<u8> {
    let form = Form {
        little: r.below(2) == 0,
        big: r.below(40) == 0,
    };
    let odd = |r: &mut Random| r.below(14) == 0;
    let alpha = r.below(3) == 0;
    let depth: u16 = if alpha { 8 } else { pick(r, &[1, 2, 4, 8]) };
    let samples = 1 + u16::from(alpha);
    let mut fields = vec![form.longs(273, &[16]), form.longs(279, &[9])];
    let side = |r: &mut Random| 1 + r.below(70_000) as u32;
    for tag in [256, 257] {
        fields.push(match r.below(2) {
            0 => form.longs(tag, &[side(r)]),
            _ => form.shorts(tag, &[side(r) as u16]),
        });
    }
    let photometric = if odd(r) { pick(r, &[0, 1, 2]) } else { 3 };
    fields.push(if odd(r) {
        form.longs(262, &[3])
    } else {
        form.shorts(262, &[photometric])
    });
    if samples == 2 || r.below(2) == 0 {
        fields.push(form.shorts(277, &[if odd(r) { 3 } else { samples }]));
    }
    if depth > 1 || r.below(2) == 0 {
        let mut bits = vec![depth; samples.into()];
        if odd(r) {
            bits[0] = pick(r, &[1, 3, 16]);
        }
        if odd(r) {
            bits.push(depth);
        }
        fields.push(form.shorts(258, &bits));
    }
    if alpha != odd(r) {
        let kind = if odd(r) { pick(r, &[0, 1]) } else { 2 };
        fields.push(form.shorts(338, &[kind]));
    }
    if r.below(3) == 0 {
        fields.push(form.shorts(339, &[1, if odd(r) { 2 } else { 1 }][..samples.into()]));
    }
    fields.push(form.shorts(259, &[pick(r, &[1, 1, 5, 8, 32773, 7, 32946u32]) as u16]));
    if r.below(3) == 0 {
        fields.push(form.shorts(284, &[if odd(r) { 2 } else { 1 }]));
    }
    let map: Vec<u16> = (0..3usize << depth).map(|_| r.next() as u16).collect();
    if !odd(r) {
        let kept = if odd(r) { map.len() - 1 } else { map.len() };
        fields.push(form.shorts(320, &map[..kept]));
    }
    if r.below(3) == 0 {
        let icc = profile(r);
        let kind = if odd(r) { 2 } else { pick(r, &[1, 7]) };
        fields.push((34675, kind, icc.len() as u64, icc));
    }
    fields.sort_by_key(|field| field.0);
    form.file(&[5; 9], &[fields])
}

const MAKERS: [fn(&mut Random) -> Vec<u8>; 3] = [png, gif, tiff];

#[test]
fn whole_files_open_or_not_the_same() {
    for (kind, make) in MAKERS.iter().enumerate() {
        let (mut r, mut opened, mut clear, mut tagged) = (Random(4170 + kind as u64), 0, 0, 0);
        for _ in 0..20_000 {
            if let Some(facts) = same(&make(&mut r)) {
                opened += 1;
                clear += usize::from(facts.transparent.is_some() || facts.alpha);
                tagged += usize::from(facts.icc.is_some());
            }
        }
        assert!(opened > 5_000 && clear > 1_000, "{kind}: {opened} {clear}");
        assert!(kind == 1 || tagged > 800, "{kind}: {tagged}");
    }
}

#[test]
fn a_file_cut_anywhere_or_with_any_byte_spoilt_answers_the_same() {
    for (kind, make) in MAKERS.iter().enumerate() {
        let (mut r, mut files) = (Random(4180 + kind as u64), 0);
        while files < 30 {
            let bytes = make(&mut r);
            if bytes.len() > 4000 || (files % 3 > 0 && same(&bytes).is_none()) {
                continue;
            }
            files += 1;
            for length in 0..bytes.len() {
                same(&bytes[..length]);
            }
            let mut spoilt = bytes.clone();
            for at in 0..bytes.len() {
                for value in [0, 1, 255, bytes[at] ^ 1, bytes[at] ^ 0x80, r.next() as u8] {
                    spoilt[at] = value;
                    same(&spoilt);
                }
                spoilt[at] = bytes[at];
            }
        }
    }
}

#[test]
fn spoilt_files_answer_the_same() {
    for (kind, make) in MAKERS.iter().enumerate() {
        let (mut r, mut opened) = (Random(4190 + kind as u64), 0);
        for _ in 0..12_000 {
            let bytes = make(&mut r);
            for _ in 0..10 {
                let mut spoilt = bytes.clone();
                tiff_inputs::spoil(&mut r, &mut spoilt);
                opened += usize::from(same(&spoilt).is_some());
            }
        }
        assert!(opened > 3_000, "{kind}: {opened}");
    }
}

/// The reads of a palette TIFF are the same, one after another: a file's bytes are asked for only once the file may have them.
#[test]
fn a_palette_tiff_is_read_the_same() {
    let mut r = Random(4195);
    for _ in 0..30_000 {
        let mut bytes = tiff(&mut r);
        if r.below(2) == 0 {
            tiff_inputs::spoil(&mut r, &mut bytes);
        }
        if huge(&bytes) {
            continue;
        }
        let logged = |log: &mut Vec<(u64, usize)>, offset: u64, length: usize| {
            log.push((offset, length));
            directory::bytes_reader(&bytes)(offset, length)
        };
        let (mut a, mut b) = (Vec::new(), Vec::new());
        let want = old_tiff::palette_tiff(&mut |at, n| logged(&mut a, at, n)).is_some();
        let got = live::palette_tiff(&mut |at, n| logged(&mut b, at, n)).is_some();
        assert_eq!((got, b), (want, a), "{}", bytes.escape_ascii());
    }
}

#[test]
fn a_tiffs_profile_is_read_up_to_its_cap() {
    let form = Form {
        little: true,
        big: false,
    };
    const CAP: usize = 16 * 1024 * 1024;
    let mut asked = Vec::new();
    for length in [4, 5, CAP - 1, CAP, CAP + 1] {
        let mut icc = IccProfile::srgb().bytes().to_vec();
        icc.resize(length, 0);
        let fields = vec![
            form.longs(256, &[2]),
            form.longs(257, &[2]),
            form.shorts(258, &[1]),
            form.shorts(262, &[3]),
            form.shorts(320, &[0, 65535, 0, 65535, 0, 65535]),
            (34675, 7, length as u64, icc),
        ];
        let bytes = form.file(&[], &[fields]);
        let want = old::facts(&bytes).map(|(source, facts)| told(source, facts));
        assert!(live::indexed_facts(&bytes) == want, "{length}");
        let mut most = 0;
        let mut read = directory::bytes_reader(&bytes);
        live::palette_tiff(&mut |at, n| {
            most = most.max(n);
            read(at, n)
        });
        asked.push(most >= length);
    }
    // Under those lengths the map itself is a longer read.
    assert_eq!(asked[2..], [true, true, false]);
}

#[test]
fn rows_are_unpacked_the_same() {
    let mut r = Random(4200);
    let (mut short, mut whole) = (0, 0);
    for _ in 0..60_000 {
        let depth = pick(&mut r, &[1u8, 2, 4, 8]);
        let (w, h) = (r.below(40), r.below(6));
        let least = (w * usize::from(depth)).div_ceil(8);
        let line = match r.below(8) {
            0 => r.below(least + 4),
            1 => usize::MAX / 2,
            _ => least + pick(&mut r, &[0, 0, 0, 1, 3]),
        };
        let held = match line.checked_mul(h) {
            Some(n) if n < 10_000 => (n + 2).saturating_sub(r.below(5)),
            _ => r.below(50),
        };
        // A line whose bits pass 64 is no decoder's, and the sum wrapped in the Rust.
        let line = line.min(usize::MAX / 8);
        let packed: Vec<u8> = (0..held).map(|_| r.next() as u8).collect();
        let want = old::unpack_rows(packed.clone(), w, h, depth, line);
        let got = live::unpack_rows(packed, w, h, depth, line);
        assert_eq!(got, want, "{w} {h} {depth} {line} {held}");
        short += usize::from(want.is_none());
        whole += usize::from(want.is_some());
    }
    assert!(short > 5_000 && whole > 20_000, "{short} {whole}");
}

#[test]
fn a_plane_is_turned_the_same_with_the_same_checks() {
    let mut r = Random(4201);
    for (w, h) in [
        (1, 1),
        (3, 2),
        (2, 9),
        (64, 130),
        (1, 9000),
        (4096, 3),
        (5000, 2),
    ] {
        let stored: Vec<u8> = (0..w * h).map(|_| r.next() as u8).collect();
        for orientation in 1..=8 {
            for refuse_at in [0, 1, 2, 3] {
                let job = Job::refusing(refuse_at);
                let want = old::turned(&stored, (w, h), orientation, JobContext::new(&job));
                let (got, control) = controlled(refuse_at, |control| {
                    live::turned(&stored, (w, h), orientation, control)
                });
                assert!(got == want, "{w} {h} {orientation} {refuse_at}");
                same_job(&control, &job, "turned");
            }
        }
    }
}

#[test]
fn an_alpha_is_one_transparent_index_or_refused_the_same() {
    let mut r = Random(4202);
    let (mut clear, mut refused) = (0, 0);
    for _ in 0..40_000 {
        let (w, h) = (1 + r.below(9), 1 + r.below(5));
        let t = r.below(6) as u8;
        let mut raw = Vec::new();
        for _ in 0..w * h + r.below(3) {
            let index = r.below(6) as u8;
            raw.extend([index, if index == t { 0 } else { 255 }]);
        }
        for _ in 0..r.below(3) {
            let at = r.below(raw.len());
            raw[at] = pick(&mut r, &[0, 255, t, 1, 254]);
        }
        let want = old_tiff::split_alpha(&raw, w, h, "a \"b\".tif");
        assert_eq!(live::split_alpha(&raw, w * h, "a \"b\".tif"), want);
        match want {
            Ok((_, Some(_))) => clear += 1,
            Ok(_) => {}
            Err(_) => refused += 1,
        }
        // Every index of the palette but the last.
        let palette: Vec<[u8; 3]> = (0..5).map(|_| [0; 3].map(|_: u8| r.next() as u8)).collect();
        let indices: Vec<u8> = raw.chunks(2).map(|p| p[0] % 7).collect();
        let t = (r.below(2) == 0).then_some(t);
        assert_eq!(
            live::preview(&indices, &palette, t),
            old_tiff::preview(&indices, &palette, t)
        );
        let inside = indices.iter().all(|&i| usize::from(i) < palette.len());
        let said = (!inside)
            .then(|| "failed to decode p/\u{e9}: an index is outside the palette".to_string());
        assert_eq!(
            live::inside(&indices, palette.len(), "p/\u{e9}").err(),
            said
        );
    }
    assert!(clear > 5_000 && refused > 2_000, "{clear} {refused}");
}

#[test]
fn a_written_files_rows_and_tables_are_the_same() {
    let mut r = Random(4203);
    for entries in 0..=258usize {
        let palette: Vec<[u8; 3]> = (0..entries)
            .map(|_| std::array::from_fn(|_| r.next() as u8))
            .collect();
        for (w, h) in [(1u32, 1u32), (7, 3), (8, 2), (9, 2), (33, 5)] {
            // An index past the palette keeps the bits that fit, as it did.
            let indices: Vec<u8> = (0..w * h).map(|_| r.next() as u8).collect();
            let depth = old_encode::png_depth(entries);
            let want = old_encode::packed_rows(&indices, (w, h), depth).unwrap();
            assert_eq!(
                live::png_rows(entries, &indices, (w, h)),
                Ok((depth, want)),
                "{entries} {w}"
            );
            for dims in [(w, h), (w + 1, h), (u32::MAX, u32::MAX)] {
                assert_eq!(
                    live::check_plane(&palette, &indices, dims),
                    old_encode::check_plane(&palette, &indices, dims)
                );
            }
            let t = r.next() as u8;
            assert_eq!(
                Ok(live::with_alpha(&indices, t)),
                old_encode::with_alpha(&indices, t)
            );
        }
        if entries <= 256 {
            assert_eq!(live::color_map(&palette), old_encode::color_map(&palette));
        }
        for dims in [(1, 1), (65535, 65535), (65536, 1), (1, 65536)] {
            assert_eq!(
                live::gif_table(&palette, dims),
                old_encode::gif_table(&palette, dims)
            );
        }
    }
}

#[test]
fn every_plan_and_refusal_is_the_same() {
    let mut r = Random(4204);
    let sides = [
        0,
        1,
        2,
        9_999,
        10_000,
        10_001,
        65_535,
        65_536,
        100_000_000,
        u32::MAX,
    ];
    for w in sides {
        for h in sides {
            let encoded = r.next() >> (8 + r.below(50));
            assert_eq!(
                live::indexed_scratch(w, h, encoded),
                old::open_scratch(w, h, encoded)
            );
            assert_eq!(live::export_scratch(w, h), old_export::scratch(w, h));
            for alpha in [false, true] {
                let tiff = old_tiff::PaletteTiff {
                    width: w,
                    height: h,
                    bits: 8,
                    alpha,
                    palette: Vec::new(),
                    icc: None,
                    patches: Vec::new(),
                };
                assert_eq!(
                    live::indexed_tiff_plan((w, h), alpha, encoded),
                    old_tiff::open_plan(&tiff, encoded)
                );
            }
        }
    }
    for hidden in [false, true] {
        for depth in [0, 8, 16, 32] {
            for (resized, sharpened) in [(false, false), (true, false), (false, true), (true, true)]
            {
                assert_eq!(
                    live::export_refusal(hidden, depth, resized || sharpened),
                    old_export::refusal(hidden, depth, resized, sharpened)
                );
            }
        }
    }
    for _ in 0..200_000 {
        let any = |r: &mut Random| r.next() >> r.below(64);
        let (term, n, canvas, reindex) = (any(&mut r), any(&mut r), any(&mut r), any(&mut r));
        for rgb in [None, Some(term)] {
            assert_eq!(
                live::paste_scratch(rgb, n, canvas, reindex),
                old_export::paste_scratch(rgb, n, canvas, reindex)
            );
        }
    }
    for length in [0, 768, 772, 773, u64::MAX] {
        let said = (length > 772).then(|| {
            format!("failed to read a.act: a colour table file is 768 or 772 bytes, not {length}")
        });
        assert_eq!(live::act_refusal("a.act", length), said);
    }
}
