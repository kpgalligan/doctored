//! A PSD's bytes laid down in `blood/psd_export_{encode,file}.blood` against the Rust they replaced (`common/psd_export_encode_oracle.rs`): every
//! row of PackBits and each plane, records of every kind, the image resources, and whole files of each depth, colour mode and container,
//! with every refusal and each limit from both sides; and each row read back.

use doctored_core::blood::probe_psd::BlendMode;
use doctored_core::blood::probe_psd_export::{
    self as live, File, MaskBody, Record, ResourceBlock, SpotPlanes,
};
use doctored_core::doc_sampler::ColorSampler;
use doctored_core::metadata::Resolution;
use doctored_core::style::GlobalLight;

use crate::psd_export_encode_oracle as old;
use crate::psd_framing_oracle::unpack_packbits;
use crate::random_bits::{Random, EDGES};

// ---------------------------------------------------------------- the rows --

/// Holds one row to the oracle's and reads it back.
fn same_row(row: &[u8]) {
    let got = live::packbits_row(row);
    assert!(
        got == old::packbits_row(row),
        "a row of {}: {:?}",
        row.len(),
        &row[..row.len().min(40)]
    );
    assert!(got.len() <= row.len() + row.len().div_ceil(128));
    assert_eq!(unpack_packbits(&got, row.len()).as_deref(), Ok(row));
}

/// Bytes in runs and literals whose lengths sit at a control byte's boundaries.
fn runs(r: &mut Random, len: usize) -> Vec<u8> {
    const LENGTHS: [usize; 14] = [1, 1, 1, 2, 2, 3, 4, 125, 126, 127, 128, 129, 130, 257];
    let mut out = Vec::with_capacity(len + 300);
    while out.len() < len {
        let n = LENGTHS[r.below(14)];
        if r.below(2) == 0 {
            out.extend(std::iter::repeat_n(r.below(4) as u8, n));
        } else {
            out.extend((0..n).map(|i| (i * 7 + r.below(2)) as u8));
        }
    }
    out.truncate(len);
    out
}

#[test]
fn every_short_row_packs_the_same() {
    // Every row of up to nine bytes of three values.
    for len in 0..10u32 {
        for code in 0..3usize.pow(len) {
            let digit = |i| (code / 3usize.pow(i) % 3) as u8;
            same_row(&(0..len).map(digit).collect::<Vec<_>>());
        }
    }
    // One run, and one run among literals, of every length past two control bytes' reach.
    for n in 0..400usize {
        same_row(&vec![9; n]);
        same_row(&(0..n).map(|i| i as u8).collect::<Vec<_>>());
        for before in [0, 1, 2, 126, 127, 128, 129] {
            let lead = (0..before).map(|i| (i * 3) as u8);
            let run = std::iter::repeat_n(200, n);
            same_row(&lead.chain(run).chain([1, 2]).collect::<Vec<_>>());
        }
    }
}

#[test]
fn rows_of_every_boundary_and_great_length_pack_the_same() {
    let mut r = Random(4141);
    for _ in 0..60_000 {
        let len = match r.below(4) {
            0 => r.below(12),
            1 => 120 + r.below(20),
            2 => 250 + r.below(20),
            _ => r.below(900),
        };
        same_row(&runs(&mut r, len));
    }
    for len in [30_000, 60_000, 65_535, 65_536, 300_000, 1_200_001] {
        same_row(&runs(&mut r, len));
        same_row(&vec![3; len]);
        let noise: Vec<u8> = (0..len).map(|_| r.next() as u8).collect();
        same_row(&noise);
    }
}

#[test]
fn planes_are_the_same_with_short_samples_and_past_a_rows_count() {
    let mut r = Random(4142);
    for round in 0..8_000 {
        let (width, height) = (r.below(300) as u32, r.below(7) as u32);
        let mut len = (width * height) as usize;
        if round % 9 == 0 {
            // Fewer samples than the plane has: a row not wholly there is empty.
            len = r.below(len + 1);
        }
        let samples = runs(&mut r, len);
        for large in [false, true] {
            assert_eq!(
                live::encode_plane(&samples, width, height, large),
                old::encode_plane(&samples, width, height, large),
                "{width} x {height} of {len}"
            );
        }
    }
    // A packed row past a classic file's u16 count, whose upper bits are lost, and one just inside it.
    for width in [65_026u32, 65_027, 65_030, 66_000, 140_000] {
        let samples: Vec<u8> = (0..width * 2).map(|i| (i % 251) as u8).collect();
        for large in [false, true] {
            let got = live::encode_plane(&samples, width, 2, large);
            assert!(got == old::encode_plane(&samples, width, 2, large));
        }
    }
}

#[test]
fn a_planes_worst_case_is_the_same_and_never_passed() {
    let edges = [
        0,
        1,
        2,
        127,
        128,
        129,
        30_000,
        300_000,
        u64::from(u32::MAX),
        u64::MAX / 4,
        u64::MAX / 2,
        u64::MAX - 1,
        u64::MAX,
    ];
    let same = |row: u64, height: u64| {
        for large in [false, true] {
            assert_eq!(
                live::plane_worst_case(row, height, large),
                old::plane_worst_case(row, height, large),
                "{row} x {height}"
            );
        }
    };
    for row in edges {
        for height in edges {
            same(row, height);
        }
    }
    let mut r = Random(4143);
    for _ in 0..200_000 {
        let (a, b) = (r.below(64), r.below(64));
        same(r.next() >> a, r.next() >> b);
    }
}

// ------------------------------------------------------------- the records --

fn bytes(r: &mut Random, most: usize) -> Vec<u8> {
    let len = r.below(most + 1);
    (0..len).map(|_| r.next() as u8).collect()
}

/// A name: odd ones, and ones cut inside a character at 255 bytes.
pub fn name(r: &mut Random) -> String {
    const ODD: [&str; 9] = [
        "",
        "Layer 1",
        "é",
        "漢字",
        "🎨",
        "a\0b",
        "</Layer group>",
        "“”",
        "\u{7FF}\u{800}\u{FFFF}\u{10000}",
    ];
    match r.below(4) {
        0 => ODD[r.below(ODD.len())].into(),
        1 => {
            let unit = ["a", "é", "漢", "🎨"][r.below(4)];
            let units = 250 / unit.len() + r.below(8);
            "b".repeat(r.below(5)) + &unit.repeat(units)
        }
        2 => ["a", "é", "漢", "🎨"][r.below(4)].repeat(r.below(600)),
        _ => (0..r.below(12))
            .filter_map(|_| char::from_u32((r.next() >> (43 + r.below(18))) as u32))
            .collect(),
    }
}

fn bounds(r: &mut Random) -> [i32; 4] {
    std::array::from_fn(|_| match r.below(6) {
        0 => i32::MIN,
        1 => i32::MAX,
        2 => -1,
        _ => r.below(4000) as i32 - 2000,
    })
}

pub fn record(r: &mut Random) -> Record {
    let blocks = |r: &mut Random, most: usize| -> Vec<_> {
        (0..r.below(most + 1))
            .map(|_| ([b'a' + r.below(26) as u8; 4], bytes(r, 40)))
            .collect()
    };
    Record {
        bounds: bounds(r),
        channels: (0..r.below(7))
            .map(|k| (k as i16 - 2, bytes(r, 60)))
            .collect(),
        blend: [b'n', b'o', b'r', r.next() as u8],
        opacity: r.next() as u8,
        clipping: r.next() as u8,
        flags: r.next() as u8,
        mask: (r.below(2) == 0).then(|| MaskBody {
            bounds: bounds(r),
            outside: r.next() as u8,
            disabled: r.below(2) == 0,
        }),
        name: name(r),
        divider: [
            None,
            None,
            Some(0),
            Some(1),
            Some(2),
            Some(3),
            Some(u32::MAX),
        ][r.below(7)],
        adjustment: blocks(r, 1).pop(),
        blocks: blocks(r, 4),
        ranges: if r.below(3) == 0 {
            bytes(r, 45)
        } else {
            Vec::new()
        },
    }
}

fn old_info(records: &[Record], large: bool, merged: bool) -> Result<(Vec<u8>, usize), String> {
    let mut out = Vec::new();
    let len = old::layer_info_len(records, large)?;
    old::layer_info_counted_into(records, large, merged, &mut out)?;
    Ok((out, len))
}

#[test]
fn records_are_laid_out_byte_for_byte() {
    let mut r = Random(4144);
    for round in 0..100_000 {
        let records: Vec<Record> = (0..r.below(4)).map(|_| record(&mut r)).collect();
        for form in 0..4 {
            let (large, merged) = (form & 1 != 0, form & 2 != 0);
            assert!(
                live::layer_info(&records, large, merged) == old_info(&records, large, merged),
                "round {round}, form {form}"
            );
        }
    }
}

fn blank() -> Record {
    Record {
        bounds: [0; 4],
        channels: Vec::new(),
        blend: *b"norm",
        opacity: 255,
        clipping: 0,
        flags: 0,
        mask: None,
        name: String::new(),
        divider: None,
        adjustment: None,
        blocks: Vec::new(),
        ranges: Vec::new(),
    }
}

#[test]
fn the_record_count_and_a_channels_length_are_held_from_both_sides() {
    let mut records: Vec<Record> = (0..32_767).map(|_| blank()).collect();
    for merged in [false, true] {
        let got = live::layer_info(&records, false, merged);
        assert!(got.is_ok() && got == old_info(&records, false, merged));
    }
    records.push(blank());
    let got = live::layer_info(&records, true, true);
    assert_eq!(got, old_info(&records, true, true));
    assert!(got.unwrap_err().contains("32768"));

    // Lengths no test can hold: a classic record's field is a u32. The record is as long as one whose channels are empty.
    let most = u64::from(u32::MAX);
    let empty = |channels: i16, large| {
        let mut record = blank();
        record.channels = (0..channels).map(|id| (id, Vec::new())).collect();
        old::layer_info_len(&[record], large).map(|len| len - 2)
    };
    let refused = Err("PSD channel data exceeds the classic format's 4 GiB field".to_string());
    assert_eq!(live::record_len(&[most], false), empty(1, false));
    assert_eq!(live::record_len(&[0, most + 1], false), refused);
    assert_eq!(
        live::record_len(&[most + 1, u64::MAX], true),
        empty(2, true)
    );
}

/// What a record holds, to compare two.
fn held(record: &Record) -> impl PartialEq + std::fmt::Debug {
    (
        record.flags,
        record.divider,
        record.adjustment.clone(),
        record.blocks.clone(),
        record.ranges.clone(),
    )
}

#[test]
fn a_folders_section_and_the_gray_form_are_the_same() {
    use crate::psd_export_modes_oracle::photoshop_form;
    let mut r = Random(4145);
    let identity = [0, 0, 0, 0xff, 0, 0, 0, 0xff, 0, 100];
    for _ in 0..60_000 {
        let seed = r.next();
        let make = || {
            let mut r = Random(seed);
            let mut made = record(&mut r);
            if r.below(2) == 0 {
                made.ranges = (0..40).map(|_| r.next() as u8).collect();
            }
            if r.below(2) == 0 {
                let len = [0, 2, 291, 292, 293, 400][r.below(6)];
                let mut body: Vec<u8> = (0..len).map(|_| r.next() as u8).collect();
                if len >= 292 && r.below(2) == 0 {
                    body[12..22].copy_from_slice(&identity);
                }
                made.adjustment = Some(([*b"levl", *b"curv"][r.below(2)], body));
            }
            [made]
        };
        let (mut got, mut want) = (make(), make());
        live::folder_section(&mut got[0]);
        old::photoshop_folder_lsct(&mut want[0]);
        assert_eq!(held(&got[0]), held(&want[0]));
        let (mut got, mut want) = (make(), make());
        live::gray_form(&mut got);
        photoshop_form(&mut want);
        assert_eq!(held(&got[0]), held(&want[0]));
    }
}

#[test]
fn every_mode_has_the_same_key() {
    use crate::psd_export_preflight_oracle::blend_key;
    for code in 0..28 {
        let mode = BlendMode::from_c(code).unwrap();
        assert_eq!(live::blend_key(mode), blend_key(mode), "{mode:?}");
    }
}

// ----------------------------------------------------------- the resources --

fn number(r: &mut Random) -> f32 {
    match r.below(4) {
        0 => EDGES[r.below(EDGES.len())],
        1 => f32::from_bits(r.next() as u32),
        _ => r.below(7200) as f32 / 10.0 - 360.0,
    }
}

fn light(r: &mut Random) -> Option<GlobalLight> {
    (r.below(2) == 0).then(|| GlobalLight {
        angle: number(r),
        altitude: number(r),
    })
}

fn resolution(r: &mut Random) -> Resolution {
    Resolution {
        x: number(r),
        y: number(r),
    }
}

fn samplers(r: &mut Random) -> Vec<ColorSampler> {
    (0..[0, 0, 1, 10][r.below(4)])
        .map(|_| ColorSampler {
            x: (r.next() >> r.below(64)) as u32,
            y: r.below(3000) as u32,
            sample_size: 3,
        })
        .collect()
}

fn extra(r: &mut Random) -> Vec<ResourceBlock> {
    (0..[0, 0, 1, 3][r.below(4)])
        .map(|_| ResourceBlock {
            id: r.next() as u16,
            name: name(r),
            body: bytes(r, 50),
        })
        .collect()
}

#[test]
fn image_resources_are_the_same_over_every_float() {
    let mut r = Random(4146);
    for round in 0..200_000 {
        let (icc, resolution, light) = (bytes(&mut r, 20), resolution(&mut r), light(&mut r));
        let (samplers, extra) = (samplers(&mut r), extra(&mut r));
        assert!(
            live::image_resources(&icc, resolution, light, &samplers, &extra)
                == old::image_resources(&icc, resolution, light, &samplers, &extra),
            "round {round}: {resolution:?} {light:?}"
        );
        let (id, name, body) = (r.next() as u16, name(&mut r), bytes(&mut r, 9));
        assert_eq!(
            live::resource_named(id, &name, &body),
            old::resource_named(id, &name, &body)
        );
    }
}

// --------------------------------------------------------------- the files --

fn spots(r: &mut Random, height: u32, count: usize) -> SpotPlanes {
    SpotPlanes {
        inks: (0..count)
            .map(|_| {
                let lab = [r.below(101) as f64, r.unit() as f64 * 90.0, -3.25];
                (name(r), lab, r.below(101) as u8)
            })
            .collect(),
        rows: (0..count * height as usize).map(|_| bytes(r, 12)).collect(),
    }
}

#[test]
fn whole_files_are_the_same_in_every_mode_and_depth() {
    let mut r = Random(4147);
    let (mut written, mut refused) = (0, std::collections::BTreeSet::new());
    for round in 0..150_000 {
        let odd = r.below(8) == 0;
        let large = r.below(2) == 0;
        let side = |r: &mut Random| {
            let most = if r.below(6) == 0 { 300 } else { 12 };
            1 + r.below(most) as u32
        };
        let mut size = (side(&mut r), side(&mut r) % 20 + 1);
        let mut depth = [8, 16][r.below(2)];
        let (color, planes) = [(3, 4), (4, 5), (4, 4), (1, 1), (9, 3), (1, 2), (8, 1)][r.below(7)];
        let row = size.0 as usize * depth as usize / 8;
        let mut composite: Vec<Vec<u8>> = (0..planes)
            .map(|_| runs(&mut r, row * size.1 as usize))
            .collect();
        let count = [0, 0, 0, 1, 3, 56 - planes][r.below(6)];
        let mut spots = spots(&mut r, size.1, count);
        if odd {
            match r.below(6) {
                0 => size.0 = [0, 30_001, 300_001][r.below(3)],
                1 => size.1 = [0, 30_001, 300_001][r.below(3)],
                2 => depth = [0, 1, 32, 24][r.below(4)],
                3 => composite[planes - 1].push(0),
                4 => spots.rows.push(vec![1]),
                _ => spots = crate::blood_psd_export_encode::spots(&mut r, size.1, 57 - planes),
            }
        }
        let records: Vec<Record> = (0..r.below(3)).map(|_| record(&mut r)).collect();
        let tail: Vec<_> = (0..[0, 0, 1, 2][r.below(4)])
            .map(|_| ([*b"Patt", *b"Pat2"][r.below(2)], bytes(&mut r, 30)))
            .collect();
        let (icc, samplers, extra) = (bytes(&mut r, 30), samplers(&mut r), extra(&mut r));
        let file = File {
            size,
            depth,
            color,
            icc: &icc,
            resolution: resolution(&mut r),
            light: light(&mut r),
            samplers: &samplers,
            large,
            tail: &tail,
            extra: &extra,
        };
        let got = live::write_psd(&file, &records, &composite, &spots);
        let want = old::write_psd(
            size.0,
            size.1,
            depth,
            color,
            &icc,
            file.resolution,
            file.light,
            &samplers,
            &records,
            &composite,
            large,
            &tail,
            &spots,
            &extra,
        );
        assert!(
            got == want,
            "round {round}: {:?} {:?}",
            got.err(),
            want.err()
        );
        match got {
            Ok(_) => written += 1,
            Err(why) => {
                refused.insert(why);
            }
        }
    }
    assert!(written > 100_000);
    assert_eq!(refused.len(), 5, "{refused:?}");
}

#[test]
fn whole_32_bit_files_are_the_same() {
    let mut r = Random(4148);
    let mut refused = std::collections::BTreeSet::new();
    for round in 0..100_000 {
        let mut size = (1 + r.below(9) as u32, 1 + r.below(9) as u32);
        let (large, gray) = (r.below(2) == 0, r.below(2) == 0);
        let mut floats = (if gray { 4 } else { 16 }) * (size.0 * size.1) as usize;
        match r.below(40) {
            0 => size.0 = 0,
            1 => size.1 = if large { 300_001 } else { 30_001 },
            // Past a classic file's 2 GiB, which is refused before anything is made.
            2 if !large => size = (30_000, if gray { 30_000 } else { 4_500 }),
            3 => floats += 4,
            _ => {}
        }
        let samples: Vec<u8> = (0..floats).map(|_| r.next() as u8).collect();
        let fails = r.below(50) == 0;
        let composite = |out: &mut Vec<u8>| {
            if fails {
                return Err("no projection".to_string());
            }
            out.extend_from_slice(&samples);
            Ok(())
        };
        let records: Vec<Record> = (0..r.below(3)).map(|_| record(&mut r)).collect();
        let tail: Vec<_> = (0..r.below(2))
            .map(|_| (*b"Pat3", bytes(&mut r, 30)))
            .collect();
        let (icc, samplers, extra) = (bytes(&mut r, 30), samplers(&mut r), extra(&mut r));
        let file = File {
            size,
            depth: 32,
            color: if gray { 1 } else { 3 },
            icc: &icc,
            resolution: resolution(&mut r),
            light: light(&mut r),
            samplers: &samplers,
            large,
            tail: &tail,
            extra: &extra,
        };
        let got = live::write_psd32(&file, &records, &composite);
        let want = old::write_psd32(
            size.0,
            size.1,
            &icc,
            file.resolution,
            file.light,
            &samplers,
            &records,
            large,
            &tail,
            gray,
            &composite,
            &extra,
        );
        assert!(
            got == want,
            "round {round}: {:?} {:?}",
            got.err(),
            want.err()
        );
        if let Err(why) = got {
            refused.insert(why);
        }
    }
    assert_eq!(refused.len(), 5, "{refused:?}");
}

/// A PSD's opening as its specification has it, for lengths no test can hold.
fn specified(
    (width, height): (u32, u32),
    [depth, color, planes]: [u32; 3],
    [_, info, resources, tail, _]: [u64; 5],
    large: bool,
) -> Result<Vec<u8>, String> {
    let most = u64::from(u32::MAX);
    let past = |what: &str| {
        Err(format!(
            "PSD {what} exceeds the classic format's 4 GiB field"
        ))
    };
    let info = info + info % 2;
    let section = if large { 8 } else { 4 } + info + 4 + tail;
    if resources > most {
        return past("image resources");
    }
    if !large && section > most {
        return past("layer and mask information");
    }
    let mut out = b"8BPS".to_vec();
    out.extend([0, if large { 2 } else { 1 }, 0, 0, 0, 0, 0, 0]);
    out.extend((planes as u16).to_be_bytes());
    out.extend(height.to_be_bytes());
    out.extend(width.to_be_bytes());
    out.extend([0, depth as u8, 0, color as u8, 0, 0, 0, 0]);
    out.extend((resources as u32).to_be_bytes());
    out.extend(b"<resources>");
    for len in [section, info] {
        if large {
            out.extend(len.to_be_bytes());
        } else {
            out.extend((len as u32).to_be_bytes());
        }
    }
    Ok(out)
}

#[test]
fn a_files_fields_are_held_from_both_sides() {
    let most = u64::from(u32::MAX);
    let lens = [
        0,
        1,
        2,
        1 << 20,
        most - 9,
        most - 8,
        most - 7,
        most - 1,
        most,
        most + 1,
    ];
    let form = [16, 3, 4];
    for info in lens {
        for resources in lens {
            for tail in [0, 1, most - 20, most + 1] {
                for large in [false, true] {
                    let said = [2, info, resources, tail, 77];
                    let (capacity, got) = live::opening((70, 9), form, said, large);
                    assert_eq!(
                        got,
                        specified((70, 9), form, said, large),
                        "{said:?} {large}"
                    );
                    let field = if large { 8 } else { 4 };
                    let fixed = 26 + 4 + 4 + resources + field + field + info + info % 2 + 4 + tail;
                    let rows = 4 * old::plane_worst_case(140, 9, large);
                    assert_eq!(capacity as u64, fixed + rows + 77);
                }
            }
        }
    }
    // The composite's worst case saturates where the plane's sizes would wrap.
    let (capacity, _) = live::opening((u32::MAX, u32::MAX), [16, 3, 56], [0; 5], true);
    assert_eq!(capacity, usize::MAX);

    let limit = 2_147_483_647;
    let refused = Err("PSD export exceeds the classic format's 2 GiB file limit".to_string());
    assert_eq!(live::file_fits(limit, false), Ok(()));
    assert_eq!(live::file_fits(limit + 1, false), refused);
    assert_eq!(live::file_fits(usize::MAX, true), Ok(()));
}
