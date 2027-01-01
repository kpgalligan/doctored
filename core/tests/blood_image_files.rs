//! The 1-bit files, Radiance, and the samples OpenEXR and JPEG XL hand over in `blood/` against the Rust they replaced
//! (`common/<module>_oracle.rs`): every answer, every refusal's words, and written files byte for byte.

use doctored_core::blood::probe_files as live;
use doctored_core::metadata::Resolution;
use doctored_core::pixels::RgbaImage;
use doctored_core::{exr_float, radiance_hdr as live_hdr, tiff_float::FloatSampleType};

use crate::bitmap_codec_oracle as bitmap;
use crate::jxl_encode_oracle as jxl;
use crate::radiance_hdr_oracle as hdr;
use crate::random_bits::{bit, Random};
use crate::tiff_inputs::{Field, Form};

fn bytes(random: &mut Random, count: usize) -> Vec<u8> {
    (0..count).map(|_| random.next() as u8).collect()
}

// ------------------------------------------------------------------ Bitmap --

fn stride(width: u32) -> usize {
    (width as usize).div_ceil(8)
}

type Facts = (live::BitmapFacts, Result<Vec<u8>, String>);

fn want_bitmap(file: &[u8]) -> Option<Facts> {
    let f = bitmap::facts(file)?;
    let plane = bitmap::decode(file, &f, "a/file");
    let facts = (
        f.source as i32,
        (f.width, f.height),
        f.icc,
        f.srgb,
        f.white_is_zero,
        f.ppm,
    );
    Some((facts, plane))
}

/// A file's facts and its plane both ways; whether it is a 1-bit file, and whether its plane was read. A plane a header
/// makes huge is not asked for.
fn same_bitmap(file: &[u8], case: &str) -> (bool, bool) {
    let facts = bitmap::facts(file);
    if facts.is_some_and(|f| stride(f.width) as u64 * u64::from(f.height) > 1 << 24) {
        return (true, false);
    }
    let got = live::bitmap(file, "a/file");
    assert_eq!(got, want_bitmap(file), "{case}");
    (got.is_some(), got.is_some_and(|(_, plane)| plane.is_ok()))
}

/// A 1-bit BMP of any header kind, order, polarity and offset.
fn bmp(random: &mut Random) -> Vec<u8> {
    let (w, h) = (1 + random.below(70) as u32, 1 + random.below(9) as u32);
    let dib = [40u32, 108, 124][random.below(3)];
    let height = if random.below(2) == 0 {
        h as i32
    } else {
        -(h as i32)
    };
    let offset = 14 + dib + 8 + [0, 0, 5][random.below(3)];
    let mut out = b"BM".to_vec();
    let line = w.div_ceil(32) * 4;
    out.extend((offset + line * h).to_le_bytes());
    out.extend([0; 4]);
    out.extend(offset.to_le_bytes());
    out.extend(dib.to_le_bytes());
    out.extend(w.to_le_bytes());
    out.extend(height.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend((line * h).to_le_bytes());
    for _ in 0..2 {
        out.extend([0i32, 2835, 11_811, -1, i32::MAX, i32::MIN][random.below(6)].to_le_bytes());
    }
    out.extend([0u32, 2][random.below(2)].to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.resize(14 + dib as usize, 0);
    let (black, white) = ([0, 0, 0, 0], [255, 255, 255, 0]);
    let palette = [[black, white], [white, black]][random.below(2)];
    out.extend(palette.concat());
    out.resize(offset as usize, 0);
    out.extend(bytes(random, (line * h) as usize));
    out
}

/// A 1-bit gray PNG, by the crate that writes them, with chunks a Bitmap document reads or refuses.
fn png(random: &mut Random) -> Vec<u8> {
    let (w, h) = (1 + random.below(70) as u32, 1 + random.below(9) as u32);
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::One);
    let mut writer = encoder.write_header().expect("a header");
    let odd = bytes(random, 9);
    match random.below(9) {
        0 => writer.write_chunk(png::chunk::sRGB, &[0]),
        1 => writer.write_chunk(png::chunk::iCCP, &odd),
        2 => writer.write_chunk(png::chunk::tRNS, &[0, 1]),
        3 => writer.write_chunk(png::chunk::gAMA, &45_455u32.to_be_bytes()),
        _ => Ok(()),
    }
    .expect("a chunk");
    writer
        .write_image_data(&bytes(random, stride(w) * h as usize))
        .expect("an image");
    writer.finish().expect("an end");
    out
}

/// A 1-bit TIFF of one uncompressed strip.
fn tiff(random: &mut Random) -> Vec<u8> {
    let form = Form {
        little: random.below(2) == 0,
        big: false,
    };
    let (w, h) = (1 + random.below(70) as u32, 1 + random.below(9) as u32);
    let data = bytes(random, stride(w) * h as usize);
    let mut fields: Vec<Field> = vec![
        form.longs(256, &[w]),
        form.longs(257, &[h]),
        form.shorts(258, &[1]),
        form.shorts(259, &[1]),
        form.shorts(262, &[random.below(2) as u16]),
        form.longs(273, &[16]),
        form.shorts(277, &[1]),
        form.longs(278, &[h]),
        form.longs(279, &[data.len() as u32]),
    ];
    match random.below(9) {
        0 => fields.push(form.shorts(266, &[1 + random.below(2) as u16])),
        1 => fields.push(form.shorts(339, &[1 + random.below(2) as u16])),
        2 => fields.push(form.shorts(284, &[1 + random.below(2) as u16])),
        3 => fields.push((34675, 7, 6, vec![1; 6])),
        _ => {}
    }
    fields.sort_by_key(|field| field.0);
    form.file(&data, &[fields])
}

/// Damage to a small file's head: a byte, a bit, a number at an edge, or a cut.
fn spoil(random: &mut Random, file: &mut Vec<u8>, head: usize) {
    for _ in 0..1 + random.below(2) {
        let most = file.len().min(head);
        if most < 5 {
            return;
        }
        let at = random.below(most - 4);
        match random.below(7) {
            0 | 1 => file[at] = random.next() as u8,
            2 => file[at] ^= 1 << random.below(8),
            3 => file.truncate(random.below(file.len())),
            _ => {
                let edges = [
                    0u32,
                    1,
                    2,
                    7,
                    40,
                    108,
                    0x7FFF_FFFF,
                    0x8000_0000,
                    0xFFFF_FFFF,
                    146,
                ];
                let v = match random.below(3) {
                    0 => file.len() as u32 + random.below(9) as u32 - 4,
                    _ => edges[random.below(edges.len())],
                };
                let laid = if random.below(2) == 0 {
                    v.to_le_bytes()
                } else {
                    v.to_be_bytes()
                };
                file[at..at + 4].copy_from_slice(&laid);
            }
        }
    }
}

#[test]
fn every_one_bit_file_reads_the_same() {
    let mut random = Random(3630);
    let makers: [fn(&mut Random) -> Vec<u8>; 3] = [bmp, png, tiff];
    for (kind, make) in makers.iter().enumerate() {
        let mut read = 0;
        for round in 0..60 {
            let file = make(&mut random);
            for end in 0..=file.len() {
                let case = format!("maker {kind}, {round}: cut at {end}");
                read += usize::from(same_bitmap(&file[..end], &case).1);
            }
        }
        assert!(read >= 40, "maker {kind}: {read}");
        let (mut facts, mut planes) = (0, 0);
        for round in 0..100_000 {
            let mut file = make(&mut random);
            let head = [150, 40, file.len()][random.below(3)];
            spoil(&mut random, &mut file, head);
            let (is, read) = same_bitmap(&file, &format!("maker {kind}, {round}: spoilt"));
            facts += usize::from(is);
            planes += usize::from(read);
        }
        assert!(
            facts > 10_000 && planes > 2000,
            "maker {kind}: {facts}, {planes}"
        );
    }
}

#[test]
fn every_byte_of_a_bmp_head_reads_the_same() {
    let mut random = Random(3631);
    for round in 0..6 {
        let file = bmp(&mut random);
        for at in 0..file.len().min(146) {
            for v in 0..=255 {
                let mut file = file.clone();
                file[at] = v;
                same_bitmap(&file, &format!("{round}: byte {at} is {v}"));
            }
        }
    }
}

#[test]
fn pad_bits_and_polarity_match() {
    let mut random = Random(3632);
    for width in 0..=70 {
        for extra in 0..3 {
            let length = stride(width) * random.below(7) + extra;
            let packed = bytes(&mut random, length);
            let (mut got, mut want) = (packed.clone(), packed.clone());
            live::clear_pad_bits(&mut got, width);
            bitmap::clear_pad_bits(&mut want, width);
            assert_eq!(got, want, "{width}: {length} bytes");
            let got = live::flip_polarity(&packed, width);
            assert_eq!(
                got,
                bitmap::flip_polarity(&packed, width),
                "{width}: {length} bytes"
            );
        }
    }
}

#[test]
fn written_bmps_and_their_resolutions_match() {
    let mut random = Random(3633);
    let mut written = 0;
    for round in 0..3000 {
        let dims = (random.below(80) as u32, random.below(9) as u32);
        let length = (stride(dims.0) * dims.1 as usize + [0, 0, 0, 1][random.below(4)]) as u64;
        let packed = bytes(&mut random, length as usize);
        let [x, y] = random
            .components::<2>()
            .map(|v| v * [1.0, 300.0][random.below(2)]);
        let got = live::encode_bmp(&packed, dims, Resolution { x, y });
        let want = bitmap::encode_bmp(&packed, dims, Resolution { x, y });
        assert_eq!(got, want, "{round}: {dims:?} at {x} by {y}");
        if let Ok(file) = got {
            written += 1;
            if dims.0 > 0 && dims.1 > 0 {
                // Each side reads what the other wrote: they are the same bytes.
                assert!(same_bitmap(&file, "a written BMP").1, "{round}: {dims:?}");
            }
        }
    }
    assert!(written > 1500, "{written}");
    // A header's numbers for sizes no plane is made for.
    let sides = [
        1,
        31,
        32,
        33,
        65_535,
        1 << 20,
        i32::MAX as u32,
        1 << 31,
        u32::MAX,
    ];
    for width in sides {
        for height in sides {
            let line = (width as usize).div_ceil(32) * 4;
            let want = if width > i32::MAX as u32 || height > i32::MAX as u32 {
                Err(3)
            } else {
                let total = u32::try_from(62 + line as u64 * u64::from(height));
                total.map(|total| (line, total)).map_err(|_| 4)
            };
            assert_eq!(live::bmp_layout(width, height), want, "{width} × {height}");
        }
    }
    let every = (0..200_000)
        .chain((0..=u32::MAX).step_by(65_521))
        .chain([u32::MAX]);
    for ppm in every {
        let want = (f64::from(ppm) * 0.0254) as f32;
        assert_eq!(live::ppi(ppm).to_bits(), want.to_bits(), "{ppm}");
    }
    for ppm in [(1, 1), (2835, 11_811), (u32::MAX, 7)] {
        assert_eq!(
            live::ppm_resolution(ppm),
            bitmap::ppm_resolution(ppm),
            "{ppm:?}"
        );
    }
}

// ---------------------------------------------------------------- Radiance --

type Plan = (
    u32,
    u32,
    Option<[u32; 8]>,
    Option<u32>,
    Option<[u32; 3]>,
    u64,
);

fn flat(c: [[f32; 2]; 4]) -> [u32; 8] {
    std::array::from_fn(|i| c[i / 2][i % 2].to_bits())
}

fn live_plan(p: live_hdr::RadiancePlan) -> Plan {
    let correction = p.color_correction.map(|c| c.map(bit));
    let exposure = p.exposure.map(bit);
    (
        p.width,
        p.height,
        p.primaries.map(flat),
        exposure,
        correction,
        p.scratch_bytes,
    )
}

fn want_plan(p: hdr::RadiancePlan) -> Plan {
    let correction = p.color_correction.map(|c| c.map(bit));
    let exposure = p.exposure.map(bit);
    (
        p.width,
        p.height,
        p.primaries.map(flat),
        exposure,
        correction,
        p.scratch_bytes,
    )
}

/// What a Radiance file's header says both ways, and its samples when it is small.
fn same_radiance(file: &[u8], case: &str) -> Result<Plan, String> {
    assert_eq!(
        live_hdr::is_radiance(file),
        hdr::is_radiance(file),
        "{case}"
    );
    let got = live_hdr::inspect(file, "a file").map(live_plan);
    let want = hdr::inspect(file, "a file").map(want_plan);
    assert_eq!(got, want, "{case}");
    if got.as_ref().is_ok_and(|plan| plan.5 < 1 << 21) {
        for limit in [1 << 21, 1] {
            let bits = |samples: Vec<f32>| samples.into_iter().map(bit).collect::<Vec<_>>();
            let got = live_hdr::decode(file, "a file", limit);
            let got = got.map(|(plan, samples)| (live_plan(plan), bits(samples)));
            let want = hdr::decode(file, "a file", limit);
            let want = want.map(|(plan, samples)| (want_plan(plan), bits(samples)));
            assert_eq!(got, want, "{case}, within {limit}");
        }
    }
    got
}

/// Text a header line can hold, every kind of whitespace and malformed text among it.
fn text(random: &mut Random) -> Vec<u8> {
    const PIECES: [&[u8]; 44] = [
        b" ",
        b"\t",
        b"\r",
        b"\x0b",
        b"\x0c",
        b"\x1c",
        b"\x1f",
        b"\0",
        b"\xc2\x85",
        b"\xc2\xa0",
        b"\xc2\xa1",
        b"\x85",
        b"\xa0",
        b"\xe1\x9a\x80",
        b"\xe2\x80\x80",
        b"\xe2\x80\x8a",
        b"\xe2\x80\x8b",
        b"\xe2\x80\xa8",
        b"\xe2\x80\xa9",
        b"\xe2\x80\xaf",
        b"\xe2\x81\x9f",
        b"\xe3\x80\x80",
        b"\xe2\x80",
        b"\xe2",
        b"\xc2",
        b"\xf0\x9f\x98\x80",
        b"\xff",
        b"=",
        b"FORMAT",
        b"PRIMARIES",
        b"EXPOSURE",
        b"COLORCORR",
        b"32-bit_rle_rgbe",
        b"32-bit_rle_xyze",
        b"0.64",
        b"0.33",
        b".3",
        b"6e-1",
        b"inf",
        b"nan",
        b"1e99",
        b"-Y",
        b"+X",
        b"2",
    ];
    let count = random.below(6);
    (0..count)
        .flat_map(|_| PIECES[random.below(PIECES.len())].to_vec())
        .collect()
}

/// A header and four flat pixels, its lines right, nearly right, or any text.
fn radiance(random: &mut Random) -> Vec<u8> {
    let mut out = [&b"#?RADIANCE\n"[..], b"#?RGBE\n", b"#?RADIANCE \n"][random.below(3)].to_vec();
    for _ in 0..random.below(4) {
        let (before, middle, after) = (text(random), text(random), text(random));
        let line: Vec<u8> = match random.below(8) {
            0 => b"FORMAT=32-bit_rle_rgbe".to_vec(),
            1 => [&b" FORMAT\xc2\xa0= 32-bit_rle_rgbe\xe2\x80\x83"[..], &after].concat(),
            2 => [b"FORMAT=", &after[..]].concat(),
            3 => b"PRIMARIES=0.64 0.33 0.3 0.6 0.15 0.06 0.3127 0.329".to_vec(),
            4 => {
                let numbers = b"PRIMARIES = 0.64 0.33\t0.3 0.6 0.15\xc2\xa0 0.06 0.3127";
                [&numbers[..], &after].concat()
            }
            5 => format!("EXPOSURE={}", random.unit()).into_bytes(),
            6 => [&middle[..], b"=", &after].concat(),
            _ => [before, middle, after].concat(),
        };
        out.extend(line.into_iter().filter(|&b| b != b'\n'));
        out.push(b'\n');
    }
    out.push(b'\n');
    let resolution = [
        &b"-Y 2 +X 2"[..],
        b"-Y 2 +X 2",
        b"-Y 2 +X 2",
        b"  -Y\t2 \xc2\x85+X 2 ",
        b"+Y 2 +X 2",
        b"-Y 2 -X 2",
        b"-Y 2",
        b"+X 2 -Y 2",
        b"",
    ];
    out.extend_from_slice(resolution[random.below(9)]);
    if random.below(12) == 0 {
        out.extend(text(random));
    }
    out.push(b'\n');
    let pixels = bytes(random, 16);
    out.extend(pixels);
    out
}

#[test]
fn every_radiance_header_reads_the_same() {
    let mut random = Random(3634);
    let (mut read, mut declared, mut refused) = (0, 0, [0; 5]);
    let words = [
        "the pixel format",
        "the orientation",
        "PRIMARIES must state",
        "the header never ends",
        "input is not",
    ];
    let mut count = |answer: Result<Plan, String>| match answer {
        Ok(plan) => {
            read += 1;
            declared += usize::from(plan.2.is_some());
        }
        Err(why) => {
            for (n, word) in refused.iter_mut().zip(words) {
                *n += usize::from(why.contains(word));
            }
        }
    };
    for round in 0..400 {
        let file = radiance(&mut random);
        for end in 0..=file.len() {
            count(same_radiance(
                &file[..end],
                &format!("{round}: cut at {end}"),
            ));
        }
    }
    for round in 0..250_000 {
        let mut file = radiance(&mut random);
        if round % 3 == 0 {
            let head = file.len();
            spoil(&mut random, &mut file, head);
        }
        count(same_radiance(
            &file,
            &format!("{round}: {}", file.escape_ascii()),
        ));
    }
    assert!(read > 10_000 && declared > 2000, "{read}, {declared}");
    assert!(refused.iter().all(|&n| n > 1000), "{refused:?}");
}

#[test]
fn written_radiance_files_match() {
    let mut random = Random(3635);
    let mut written = 0;
    for round in 0..2000 {
        let (w, h) = (random.below(24) as u32, random.below(6) as u32);
        let length = (w * h * 3) as usize + [0, 0, 0, 1][random.below(4)];
        let rgb: Vec<f32> = (0..length)
            .map(|_| random.component().abs().min(1e9))
            .collect();
        let primaries: [[f32; 2]; 4] = std::array::from_fn(|_| random.components());
        let got = live_hdr::encode(w, h, &rgb, primaries);
        let want = hdr::encode(w, h, &rgb, primaries);
        assert_eq!(got, want, "{round}: {w} × {h}, {primaries:?}");
        if let Ok(file) = got {
            written += 1;
            let _ = same_radiance(&file, &format!("{round}: read back"));
        }
    }
    assert!(written > 1000, "{written}");
}

// ----------------------------------------------------- OpenEXR and JPEG XL --

#[test]
fn non_finite_samples_are_counted_the_same() {
    let mut random = Random(3636);
    for round in 0..3000 {
        let count = random.below(90);
        let samples: Vec<f32> = (0..count)
            .map(|_| match random.below(3) {
                0 => f32::from_bits(random.next() as u32),
                _ => random.component(),
            })
            .collect();
        let want = samples.iter().filter(|v| !v.is_finite()).count() as u64;
        assert_eq!(live::non_finite(&samples), want, "{round}: {samples:?}");
        // The same count through a file, whose float samples are kept as they are.
        if count >= 4 && round % 10 == 0 {
            let samples = &samples[..count / 4 * 4];
            let primaries = [[0.64, 0.33], [0.3, 0.6], [0.15, 0.06], [0.3127, 0.329]];
            let width = samples.len() as u32 / 4;
            let kind = FloatSampleType::F32;
            let file = exr_float::encode(width, 1, samples, kind, primaries).expect("a file");
            let read = exr_float::decode(&file, "a file", u64::MAX).expect("a plane");
            let want = samples.iter().filter(|v| !v.is_finite()).count() as u64;
            assert_eq!(read.non_finite, want, "{round}: {samples:?}");
        }
    }
}

#[test]
fn a_jpeg_xl_files_bytes_match() {
    let mut random = Random(3637);
    for round in 0..600 {
        let (w, h) = (1 + random.below(20) as u32, 1 + random.below(20) as u32);
        let mut pixels = RgbaImage::from_raw(w, h, bytes(&mut random, (w * h * 4) as usize))
            .expect("the samples");
        let kind = random.below(4);
        for p in pixels.pixels_mut() {
            if kind > 0 {
                p.0[3] = 255;
            }
        }
        if kind == 1 {
            // One pixel that is not opaque keeps the plane.
            let at = (
                random.below(w as usize) as u32,
                random.below(h as usize) as u32,
            );
            pixels.get_pixel_mut(at.0, at.1).0[3] = 254;
        }
        let got = live::encode_jxl(&pixels);
        assert_eq!(
            got,
            jxl::encode_rgba8(&pixels),
            "{round}: {w} × {h}, {kind}"
        );
    }
}
