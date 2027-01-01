//! A layered TIFF's block in the other byte order, in `blood/` against the Rust it replaced (`common/tiff_layers_order_oracle.rs`): the
//! whole big-endian form of a little-endian file and the little-endian form of a big-endian one, or the sentence either refuses with, for
//! blocks of every kind in every mode and depth, cut at every length, every byte of small ones spoilt, and a few hundred thousand spoilt at
//! random.

use std::collections::BTreeMap;

use doctored_core::blood::probe_tiff as live;
use doctored_core::layered_tiff_little_endian;

use crate::psd_spot_records_oracle::encode_resources;
use crate::random_bits::Random;
use crate::tiff_inputs::{spoil, Form};
use crate::tiff_layers_order_oracle as old;

const PREFIX: &[u8] = b"Adobe Photoshop Document Data Block\0";

/// What became of the files a run compared: how many were re-laid, how many were no such file, and how often each sentence refused one.
#[derive(Debug, Default)]
struct Seen {
    made: usize,
    none: usize,
    refused: BTreeMap<String, usize>,
}

impl Seen {
    /// Holds both directions of `file` to the Rust's.
    fn same(&mut self, file: &[u8], case: &str) {
        let got = live::big_endian_form(file);
        assert_eq!(got, old::big_endian_form(file), "{case}");
        match got {
            Ok(Some(_)) => self.made += 1,
            Ok(None) => self.none += 1,
            Err(why) => *self.refused.entry(why).or_default() += 1,
        }
        let little = layered_tiff_little_endian(file);
        assert_eq!(little, old::layered_tiff_little_endian(file), "{case}");
        match little {
            Ok(_) => self.made += 1,
            Err(why) => *self.refused.entry(why).or_default() += 1,
        }
    }

    fn refusals(&self, parts: &[&str]) {
        for part in parts {
            let found = self.refused.keys().any(|why| why.contains(part));
            assert!(found, "no file was refused for {part:?}: {self:#?}");
        }
    }
}

fn pick<T: Copy>(r: &mut Random, from: &[T]) -> T {
    from[r.below(from.len())]
}

fn code(form: Form, code: &[u8; 4]) -> Vec<u8> {
    let mut code = code.to_vec();
    if form.little {
        code.reverse();
    }
    code
}

fn bytes(r: &mut Random, n: usize) -> Vec<u8> {
    (0..n).map(|_| r.next() as u8).collect()
}

/// Every block the reframing knows but the layer information, and some it does not.
const KEYS: [&[u8; 4]; 27] = [
    b"luni",
    b"lyid",
    b"lspf",
    b"lclr",
    b"lsct",
    b"lnsr",
    b"fxrp",
    b"shmd",
    b"iOpa",
    b"clbl",
    b"infx",
    b"knko",
    b"LMsk",
    b"cinf",
    b"CAI ",
    b"GenI",
    b"FMsk",
    b"Patt",
    b"Pat2",
    b"Pat3",
    b"Mt16",
    b"Mt32",
    b"lfx2",
    b"levl",
    b"SoCo",
    b"ab  ",
    b"\xff\x01\xe2\x80",
];

/// A body for `key`, whole but for one in `odd`, which has any length.
fn body(r: &mut Random, form: Form, key: &[u8; 4], odd: usize) -> Vec<u8> {
    if r.below(odd) == 0 {
        let length = r.below(40);
        return bytes(r, length);
    }
    match key {
        b"luni" => {
            let n = r.below(6);
            let count = [n, n, n, n + 3, 0xFFFF_FFFF][r.below(5)] as u32;
            let mut out = form.long(count);
            let more = pick(r, &[0, 0, 2, 1]);
            out.extend(bytes(r, 2 * n + more));
            out
        }
        b"lyid" | b"lspf" | b"lnsr" => bytes(r, 4),
        b"lclr" => bytes(r, 8),
        b"fxrp" => bytes(r, 16),
        b"lsct" => {
            let length = pick(r, &[4, 12, 16, 8, 14]);
            bytes(r, length)
        }
        b"shmd" => {
            let n = r.below(4);
            let mut out = form.long((n + usize::from(r.below(12) == 0)) as u32);
            for _ in 0..n {
                out.extend(code(form, if r.below(20) == 0 { b"8BIN" } else { b"8BIM" }));
                out.extend(code(form, b"cmls"));
                out.extend(bytes(r, 4));
                let data = r.below(9);
                out.extend(form.long(data as u32));
                out.extend(bytes(r, data));
            }
            let more = pick(r, &[0, 0, 3]);
            out.extend(bytes(r, more));
            out
        }
        b"Patt" | b"Pat2" | b"Pat3" | b"Mt16" | b"Mt32" => Vec::new(),
        _ => {
            let length = r.below(12);
            bytes(r, length)
        }
    }
}

/// A channel's word and bytes at `depth` for a plane of that size.
fn channel(r: &mut Random, form: Form, depth: u16, (w, h): (i64, i64), odd: usize) -> Vec<u8> {
    if r.below(odd) == 0 {
        let length = r.below(12);
        return bytes(r, length);
    }
    let (w, h) = (w.clamp(0, 40) as usize, h.clamp(0, 40) as usize);
    let word = match depth {
        _ if depth != 8 && r.below(odd) == 0 => pick(r, &[0, 1, 2, 7]),
        32 if form.little => 3,
        32 | 16 => pick(r, &[0, 3]),
        _ => pick(r, &[0, 1, 1, 1, 2, 3]),
    };
    let mut out = form.short(word);
    if r.below(9) == 0 {
        return if word == 0 { out } else { form.short(0) };
    }
    if depth != 32 && word == 1 {
        for _ in 0..h {
            out.extend(form.short(r.below(9) as u16));
        }
        let length = r.below(20);
        out.extend(bytes(r, length));
    } else {
        let length = w * h * usize::from(depth) / 8;
        out.extend(bytes(r, length));
    }
    out
}

/// A layer information of `n` records in `form`'s order; one thing in `odd` is not as it should be.
fn info(r: &mut Random, form: Form, depth: u16, n: usize, odd: usize) -> Vec<u8> {
    let count = n as i16 * if r.below(2) == 0 { -1 } else { 1 };
    let mut out = form.short(count as u16);
    let mut planes = Vec::new();
    let rect = |r: &mut Random, out: &mut Vec<u8>| {
        let (top, left) = (r.below(40) as i32 - 20, r.below(40) as i32 - 20);
        let (h, w) = (r.below(5) as i32, r.below(5) as i32);
        let mut edges = [top, left, top + h, left + w];
        if r.below(odd) == 0 {
            edges[r.below(4)] = pick(r, &[i32::MIN, i32::MAX, -90, 0]);
        }
        for edge in edges {
            out.extend(form.long(edge as u32));
        }
        let side = |a: i32, b: i32| i64::from(b) - i64::from(a);
        (side(edges[1], edges[3]), side(edges[0], edges[2]))
    };
    for _ in 0..n {
        let bounds = rect(r, &mut out);
        let mut ids: Vec<i16> = (0..r.below(5) as i16).collect();
        let mask = pick(r, &[0, 0, 20, 36]);
        if r.below(2) == 0 {
            ids.push(-1);
        }
        if mask != 0 || r.below(6) == 0 {
            ids.push(-2);
        }
        if mask == 36 || r.below(6) == 0 {
            ids.push(-3);
        }
        let mut extra = form.long(mask);
        let (mut masked, mut real) = (None, None);
        if mask != 0 {
            masked = Some(rect(r, &mut extra));
            let parameters = if r.below(odd) == 0 { 16 } else { 0 };
            extra.extend([r.next() as u8, (r.next() as u8 & !16) | parameters]);
            extra.extend(bytes(r, 2));
            if mask == 36 {
                real = Some(rect(r, &mut extra));
            }
        } else if r.below(odd) == 0 {
            let at = extra.len() - 4;
            let length = form.long(pick(r, &[4, 21, 40]));
            extra[at..].copy_from_slice(&length);
        }
        let mut ranges = [0, 0, 255, 255].repeat(pick(r, &[0, 2, 10]));
        if r.below(odd) == 0 {
            ranges.push(r.next() as u8);
            let at = r.below(ranges.len());
            ranges[at] ^= 1;
        }
        extra.extend(form.long(ranges.len() as u32));
        extra.extend(ranges);
        let name = pick(r, &[0, 1, 2, 3, 4, 7, 30, 255]);
        extra.push(name as u8);
        extra.extend(bytes(r, name));
        extra.resize(extra.len() + (name + 1).wrapping_neg() % 4, 0);
        for _ in 0..r.below(4) {
            // A refused key is rarer than the others.
            let key = KEYS[if r.below(odd) == 0 {
                r.below(27)
            } else {
                r.below(12)
            }];
            let body = body(r, form, key, 2 * odd);
            extra.extend(code(
                form,
                if r.below(2 * odd) == 0 {
                    b"8B64"
                } else {
                    b"8BIM"
                },
            ));
            extra.extend(code(form, key));
            extra.extend(form.long(body.len() as u32));
            extra.extend(body);
        }
        if r.below(odd) == 0 {
            extra.truncate(r.below(extra.len()));
        }
        let declared = if r.below(2 * odd) == 0 { 57 } else { ids.len() };
        out.extend(form.short(declared as u16));
        for id in ids {
            let size = match id {
                -2 => masked.unwrap_or((0, 0)),
                -3 => real.unwrap_or((0, 0)),
                _ => bounds,
            };
            let plane = channel(r, form, depth, size, 3 * odd);
            out.extend(form.short(id as u16));
            out.extend(form.long(plane.len() as u32));
            planes.push(plane);
        }
        out.extend(code(
            form,
            if r.below(2 * odd) == 0 {
                b"8BIX"
            } else {
                b"8BIM"
            },
        ));
        out.extend(code(form, b"norm"));
        out.extend(bytes(r, 4));
        out.extend(form.long(extra.len() as u32));
        out.extend(extra);
    }
    out.extend(planes.concat());
    // The writer's padding, or more than it.
    let most = if r.below(odd) == 0 { 7 } else { 4 };
    out.extend(vec![0xEE; r.below(most)]);
    out
}

fn info_key(depth: u16) -> &'static [u8; 4] {
    match depth {
        8 => b"Layr",
        16 => b"Lr16",
        _ => b"Lr32",
    }
}

type Entry = ([u8; 4], Vec<u8>);

/// Tag 37724's entries: the layer information, and the others around it.
fn entries(r: &mut Random, form: Form, depth: u16, records: usize, odd: usize) -> Vec<Entry> {
    let mut out: Vec<Entry> = vec![(*info_key(depth), info(r, form, depth, records, odd))];
    for _ in 0..pick(r, &[0, 0, 1, 2, 4]) {
        let key = match r.below(8) {
            // Another layer information: at this depth, or at another.
            0 => {
                let depth = pick(r, &[8, 16, 32]);
                let n = r.below(2);
                out.insert(
                    r.below(out.len() + 1),
                    (*info_key(depth), info(r, form, depth, n, odd)),
                );
                continue;
            }
            1 if r.below(odd) == 0 => KEYS[r.below(27)],
            _ if form.little => KEYS[12 + r.below(10)],
            _ => KEYS[17 + r.below(5)],
        };
        out.insert(r.below(out.len() + 1), (*key, body(r, form, key, 2 * odd)));
    }
    if r.below(3 * odd) == 0 {
        out.retain(|(key, _)| key != info_key(depth));
    }
    out
}

/// The value of tag 37724: each entry padded to 4, the last perhaps not.
fn block(r: &mut Random, form: Form, entries: &[Entry]) -> Vec<u8> {
    let mut out = PREFIX.to_vec();
    for (i, (key, body)) in entries.iter().enumerate() {
        out.extend(code(form, b"8BIM"));
        out.extend(code(form, key));
        out.extend(form.long(body.len() as u32));
        out.extend_from_slice(body);
        if i + 1 < entries.len() || r.below(3) > 0 {
            out.resize(out.len() + (body.len().wrapping_neg() & 3), 0xDD);
        }
    }
    out
}

/// A TIFF of `mode` (a PSD's colour mode) around a block.
fn file(r: &mut Random, form: Form, mode: u16, depth: u16, block: Vec<u8>) -> Vec<u8> {
    let (photometric, colours) = match mode {
        3 => (2, 3),
        4 => (5, 4),
        1 => (1, 1),
        _ => (pick(r, &[8, 9]), 3),
    };
    let (w, h) = (1 + r.below(5) as u32, 1 + r.below(5) as u32);
    let described = matches!(mode, 3 | 4) && depth != 32 && r.below(8) == 0;
    let alpha = r.below(2);
    let samples = colours + alpha as u16 + u16::from(described);
    let strip = w as usize * h as usize * usize::from(samples) * usize::from(depth / 8);
    let data = bytes(r, strip);
    let mut fields = vec![
        form.longs(256, &[w]),
        form.longs(257, &[h]),
        form.shorts(258, &vec![depth; samples.into()]),
        form.shorts(259, &[1]),
        form.shorts(262, &[photometric]),
        form.longs(273, &[16]),
        form.shorts(277, &[samples]),
        form.longs(278, &[h]),
        form.longs(279, &[strip as u32]),
    ];
    if r.below(2) == 0 {
        for tag in [282, 283] {
            let ratio = [form.long(r.below(4_000_000) as u32), form.long(10_000)].concat();
            fields.push((tag, 5, 1, ratio));
        }
    }
    if alpha == 1 {
        fields.push(form.shorts(
            338,
            &[1 + r.below(2) as u16, 0][..1 + usize::from(described)],
        ));
    }
    if depth == 32 {
        fields.push(form.shorts(339, &vec![3; samples.into()]));
    }
    let mut resources = Vec::new();
    if described {
        resources = encode_resources(&[("Spot", [50.0, 1.0, 2.0], 7)], alpha == 1);
        // A run that does not read describes nothing.
        resources.truncate(resources.len() - if r.below(4) == 0 { 5 } else { 0 });
    } else if r.below(2) == 0 {
        let length = 1 + r.below(20);
        resources = bytes(r, length);
    }
    if !resources.is_empty() {
        fields.push((34377, 1, resources.len() as u64, resources));
    }
    if r.below(2) == 0 {
        let length = 1 + r.below(20);
        let icc = bytes(r, length);
        fields.push((34675, 7, icc.len() as u64, icc));
    }
    fields.push((37724, 7, block.len() as u64, block));
    form.file(&data, &[fields])
}

const MODES: [(u16, u16); 9] = [
    (3, 8),
    (3, 16),
    (3, 32),
    (3, 32),
    (4, 8),
    (4, 16),
    (1, 8),
    (1, 16),
    (9, 8),
];

fn any(r: &mut Random, records: usize, odd: usize) -> (Form, u16, u16, Vec<u8>) {
    let little = r.below(3) > 0;
    let form = Form { little, big: false };
    let (mode, depth) = pick(r, &MODES);
    // The other direction is a 32-bit RGB file's alone.
    let (mode, depth) = if little || r.below(6) == 0 {
        (mode, depth)
    } else {
        (3, 32)
    };
    let entries = entries(r, form, depth, records, odd);
    let block = block(r, form, &entries);
    (form, mode, depth, block)
}

#[test]
fn blocks_of_every_kind_are_re_laid_the_same() {
    let mut r = Random(4161);
    let mut seen = Seen::default();
    for round in 0..400_000 {
        let records = pick(&mut r, &[0, 1, 1, 2, 3, 5]);
        let odd = if round % 2 == 0 { 60 } else { 1_000_000 };
        let (form, mode, depth, block) = any(&mut r, records, odd);
        seen.same(
            &file(&mut r, form, mode, depth, block),
            &format!("round {round}"),
        );
    }
    assert!(seen.made > 200_000, "{seen:#?}");
    seen.refusals(&[
        "TIFF's layer block is truncated",
        "“lfx2” record is not read",
        "“ab” record",
        "does not carry a “levl” record",
        "non-default blending range is not read",
        "does not carry a non-default blending range",
        "mask parameter block",
        "TIFF's mask is not read",
        "does not carry a mask",
        "too many channels",
        "a layer record has an invalid signature",
        "a layer record's block has an invalid signature",
        "a layer metadata item has an invalid signature",
        "an RLE channel does not match its rectangle",
        "a Raw 32-bit channel does not match its rectangle",
        "RLE 16-bit channel is not read",
        "ZIP 16-bit channel is not read",
        "compression 7 16-bit channel is not read",
        "Raw 32-bit channel is not read",
        "carry a RLE 32-bit channel",
        "has trailing data",
        "spot or alpha channel data is not read",
        "not a big-endian 32-bit layered TIFF",
    ]);
}

#[test]
fn a_block_cut_at_every_length_is_refused_the_same() {
    let mut r = Random(4162);
    let mut seen = Seen::default();
    let mut cuts = 0;
    for round in 0..1200 {
        let records = 1 + r.below(2);
        let (form, mode, depth, whole) = any(&mut r, records, 1_000_000);
        for cut in 0..whole.len() {
            // The value's own end, which its last entry's length may pass.
            let mut f = Random(900_000 + round);
            seen.same(
                &file(&mut f, form, mode, depth, whole[..cut].to_vec()),
                &format!("round {round} cut {cut}"),
            );
            cuts += 1;
            // And the layer information's, its entry's length with it.
            let end = PREFIX.len() + 12 + cut;
            if end < whole.len() {
                let mut short = whole[..end].to_vec();
                short[PREFIX.len() + 8..PREFIX.len() + 12].copy_from_slice(&form.long(cut as u32));
                let mut f = Random(900_000 + round);
                seen.same(
                    &file(&mut f, form, mode, depth, short),
                    &format!("round {round} entry of {cut}"),
                );
            }
        }
    }
    assert!(cuts > 200_000, "{cuts}");
    seen.refusals(&["TIFF's layer block is truncated", "has trailing data"]);
}

#[test]
fn every_byte_of_small_files_spoilt_answers_the_same() {
    let mut r = Random(4163);
    let mut seen = Seen::default();
    for round in 0..240 {
        let (form, mode, depth, block) = any(&mut r, 1, 1_000_000);
        let whole = file(&mut r, form, mode, depth, block);
        for at in 0..whole.len() {
            for v in [
                0,
                1,
                0x7F,
                0x80,
                0xFF,
                whole[at] ^ 0x10,
                whole[at].wrapping_add(1),
            ] {
                let mut spoilt = whole.clone();
                spoilt[at] = v;
                seen.same(&spoilt, &format!("round {round} byte {at} as {v}"));
            }
        }
    }
    assert!(seen.made > 200_000 && seen.none > 40_000, "{seen:#?}");
}

#[test]
fn files_spoilt_at_random_answer_the_same() {
    std::thread::scope(|scope| {
        for shard in 0..4 {
            scope.spawn(move || {
                let mut r = Random(4164 + shard);
                let mut seen = Seen::default();
                for round in 0..14_000 {
                    let records = 1 + r.below(3);
                    let (form, mode, depth, block) = any(&mut r, records, 1_000_000);
                    for spoiling in 0..24 {
                        let mut f = Random(900_000 + round);
                        let case = format!("shard {shard} round {round} spoiling {spoiling}");
                        // The block alone, or the whole file.
                        if spoiling % 4 != 0 {
                            // Past the first entry's head, which the scan reads.
                            let mut rest = block[PREFIX.len() + 12..].to_vec();
                            spoil(&mut r, &mut rest);
                            let mut block = block[..PREFIX.len() + 12].to_vec();
                            block.extend(rest);
                            seen.same(&file(&mut f, form, mode, depth, block), &case);
                        } else {
                            let mut whole = file(&mut f, form, mode, depth, block.clone());
                            spoil(&mut r, &mut whole);
                            seen.same(&whole, &case);
                        }
                    }
                }
                assert!(seen.made > 20_000 && seen.refused.len() > 20, "{seen:#?}");
            });
        }
    });
}

#[test]
fn the_entry_and_channel_bounds_hold_at_their_edges() {
    let mut r = Random(4165);
    let mut seen = Seen::default();
    let form = Form {
        little: true,
        big: false,
    };
    for count in [4095, 4096, 4097] {
        let mut entries: Vec<Entry> = vec![(*b"Layr", info(&mut r, form, 8, 0, 1_000_000))];
        entries.extend(vec![(*b"cinf", vec![1]); count - 1]);
        let block = block(&mut r, form, &entries);
        seen.same(
            &file(&mut r, form, 3, 8, block),
            &format!("{count} entries"),
        );
    }
    seen.refusals(&["block list has too many entries"]);
    for channels in [56u16, 57] {
        let mut info = form.short(1);
        info.extend([0; 16]);
        info.extend(form.short(channels));
        for id in 0..channels {
            info.extend(form.short(id));
            info.extend(form.long(2));
        }
        info.extend(b"MIB8mron\xff\0\0\0");
        info.extend(form.long(12));
        info.extend([0; 12]);
        info.extend([0; 2].repeat(channels.into()));
        let block = block(&mut r, form, &[(*b"Layr", info)]);
        seen.same(
            &file(&mut r, form, 1, 8, block),
            &format!("{channels} channels"),
        );
    }
    seen.refusals(&["too many channels"]);
    // The most records a count can say, each with no channel: -32768 is as many again as it says.
    for count in [0x7FFF_u16, 0x8000, 0x8001] {
        let records = if count > 0x7FFF {
            0x1_0000 - usize::from(count)
        } else {
            0x7FFF
        };
        let mut info = form.short(count);
        for _ in 0..records {
            info.extend([0; 18]);
            info.extend(b"MIB8mron\xff\0\0\0");
            info.extend(form.long(12));
            info.extend([0; 12]);
        }
        let block = block(&mut r, form, &[(*b"Layr", info)]);
        seen.same(
            &file(&mut r, form, 1, 8, block),
            &format!("count {count:#x}"),
        );
    }
    assert_eq!(seen.made, 3 + 3, "{seen:#?}");
}
