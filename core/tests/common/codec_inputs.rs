//! Whole PNG, TIFF and JPEG files for the parity tests of what opens one (`blood_precision_codec.rs`, `blood_gray_files.rs`): small
//! images of every colour type and depth, most of them readable, with the profiles, tags and chunks an open looks at.

use doctored_core::blood::probe_records::spot_resources;
use doctored_core::icc::IccProfile;
use image::ImageEncoder;

use crate::gray_fixture::{self as gray, chunk};
use crate::random_bits::Random;
use crate::tiff_inputs::{Field, Form};

fn form(random: &mut Random, big: bool) -> Form {
    Form {
        little: random.below(2) == 0,
        big,
    }
}

/// A Gray profile, an RGB one, one with no curve, or no profile at all.
pub fn profile(random: &mut Random) -> Vec<u8> {
    let gamma = [1.0, 1.8, 2.2, 0.5][random.below(4)];
    match random.below(8) {
        0..=3 => gray::gray_icc("Ink é 2.2", gamma),
        4 | 5 => IccProfile::srgb().bytes().to_vec(),
        6 => {
            let mut icc = gray::gray_icc("No curve", gamma);
            let at = icc.windows(4).position(|w| w == b"kTRC").unwrap();
            icc[at] = b'x';
            icc
        }
        _ => vec![9; random.below(200)],
    }
}

/// An EXIF block that says an orientation and, half the time, a resolution.
pub fn exif(random: &mut Random) -> Vec<u8> {
    let form = form(random, false);
    let mut fields = vec![form.shorts(274, &[random.below(10) as u16])];
    if random.below(2) == 0 {
        let ratio = |a: u32| [form.long(a), form.long(1)].concat();
        fields.push((282, 5, 1, ratio(300)));
        fields.push((283, 5, 1, ratio(150)));
        fields.push(form.shorts(296, &[2]));
    }
    form.file(&[], &[fields])
}

fn sample(random: &mut Random, depth: u16) -> u16 {
    let code = [0, 1, 0xFF, 0x100, 0x7FFF, 0xFFFF, random.next() as u16][random.below(7)];
    if depth == 16 {
        code
    } else {
        code & 0xFF
    }
}

/// A PNG `size` big, of `depth` bits most of the time, gray most of the time when `grays`.
pub fn png(random: &mut Random, size: (u32, u32), depth: u8, grays: bool) -> Vec<u8> {
    let often = |random: &mut Random| random.below(20) > 0;
    let depth = if often(random) { depth } else { 24 - depth };
    let colours: [(u8, usize); 4] = [(0, 1), (4, 2), (2, 3), (6, 4)];
    let (colour, channels) = colours[if grays && often(random) {
        random.below(2)
    } else {
        random.below(4)
    }];
    let count = (size.0 * size.1) as usize * channels;
    let samples: Vec<u16> = (0..count).map(|_| sample(random, depth.into())).collect();
    let mut extra = Vec::new();
    for _ in 0..random.below(4) {
        let short: Vec<u8> = (0..random.below(6)).map(|_| random.next() as u8).collect();
        extra.push(match random.below(24) {
            0..=6 => gray::iccp(&profile(random)),
            7 | 8 => gray::srgb_chunk(),
            9..=11 => chunk(
                b"gAMA",
                &[45_455u32, 100_000, 0][random.below(3)].to_be_bytes(),
            ),
            12 => {
                let rec709 = [31270u32, 32900, 64000, 33000, 30000, 60000, 15000, 6000];
                chunk(b"cHRM", &rec709.map(u32::to_be_bytes).concat())
            }
            13..=16 => chunk(b"eXIf", &exif(random)),
            17 => chunk(b"pHYs", &[0, 0, 46, 35, 0, 0, 23, 18, 1]),
            18 => chunk(b"tRNS", &[0; 6][..[2, 6][random.below(2)]]),
            19 => chunk([b"cICP", b"mDCV", b"cLLI"][random.below(3)], &short),
            20 => chunk(b"acTL", &[0, 0, 0, 2, 0, 0, 0, 0]),
            21 => chunk(b"iCCP", &short),
            _ => chunk(b"tEXt", b"a\0b"),
        });
    }
    gray::png(size.0, size.1, depth, colour, channels, &samples, &extra)
}

/// A TIFF `size` big, of `depth` bits and gray as [`png`]'s, each of its tags right most of the time. One with an alpha is
/// associated half the time, and one in a few has spot channels.
pub fn tiff(random: &mut Random, size: (u32, u32), depth: u16, grays: bool) -> Vec<u8> {
    let big = random.below(5) == 0;
    let form = form(random, big);
    let often = |random: &mut Random| random.below(24) > 0;
    let depth = if often(random) { depth } else { 24 - depth };
    let colour = if grays && often(random) || random.below(3) == 0 {
        1u16
    } else {
        3
    };
    let mut extras: Vec<u16> = Vec::new();
    if random.below(2) == 0 {
        extras.push(1 + random.below(2) as u16);
    }
    let alphas = extras.len();
    let mut resources = Vec::new();
    if random.below(6) == 0 {
        let count = 1 + random.below(2);
        extras.extend(vec![0; count]);
        let inks = [
            ("Spot é", [50.0, 20.0, -30.0], 100),
            ("B", [20.0, 0.0, 0.0], 50),
        ];
        // Records for all of them, or for one too few.
        let kept = if random.below(4) > 0 {
            count
        } else {
            count - 1
        };
        resources = spot_resources(&inks[..kept], alphas > 0);
    }
    let samples = colour + extras.len() as u16;
    let (width, height) = size;
    let count = (width * height) as usize * usize::from(samples);
    let data: Vec<u8> = (0..count)
        .flat_map(|_| {
            let code = sample(random, depth);
            if depth == 16 {
                form.short(code)
            } else {
                vec![code as u8]
            }
        })
        .collect();
    if random.below(16) == 0 {
        extras = vec![random.below(4) as u16; random.below(3)];
    }
    let every = |random: &mut Random, value: u16, wrong: u16| -> Vec<u16> {
        let mut out = vec![value; samples.into()];
        if random.below(24) == 0 {
            out[random.below(samples.into())] = wrong;
        }
        out
    };
    let mut fields: Vec<Field> = vec![
        form.longs(256, &[width]),
        form.longs(257, &[height]),
        form.shorts(258, &every(random, depth, 24 - depth)),
        form.shorts(259, &[1]),
        form.shorts(262, &[if often(random) { colour.min(2) } else { 0 }]),
        form.longs(273, &[16]),
        form.shorts(277, &[samples]),
        form.longs(279, &[data.len() as u32]),
    ];
    if !extras.is_empty() {
        fields.push(form.shorts(338, &extras));
    }
    if random.below(2) == 0 {
        fields.push(form.shorts(339, &every(random, 1, 3)));
    }
    if random.below(4) == 0 {
        fields.push(form.shorts(284, &[1]));
    } else if random.below(24) == 0 {
        // A plane for each sample, each a strip of its own: the decoder refuses any other count itself.
        let plane = data.len() as u32 / u32::from(samples);
        let places: Vec<u32> = (0..samples).map(|c| 16 + plane * u32::from(c)).collect();
        fields.retain(|field| !matches!(field.0, 273 | 279));
        fields.push(form.longs(273, &places));
        fields.push(form.longs(279, &vec![plane; samples.into()]));
        fields.push(form.shorts(284, &[2]));
    }
    if random.below(3) == 0 {
        fields.push(form.shorts(274, &[random.below(10) as u16]));
        let ratio = [form.long(240), form.long(1)].concat();
        fields.push((282, 5, 1, ratio.clone()));
        fields.push((283, 5, 1, ratio));
    }
    if random.below(3) == 0 {
        let icc = profile(random);
        let kind = if often(random) { 7 } else { 3 };
        fields.push((
            34_675,
            kind,
            icc.len() as u64 / if kind == 3 { 2 } else { 1 },
            icc,
        ));
    }
    if !resources.is_empty() {
        fields.push((34_377, 1, resources.len() as u64, resources));
    }
    if random.below(40) == 0 {
        fields.retain(|field| field.0 != [256, 258, 262, 273, 277][random.below(5)]);
    }
    fields.sort_by_key(|field| field.0);
    let mut images = vec![fields];
    if random.below(30) == 0 {
        images.push(images[0].clone());
    }
    form.file(&data, &images)
}

/// A JPEG of one or three components with a profile and an EXIF block.
pub fn jpeg(random: &mut Random, size: (u32, u32)) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90);
    if random.below(2) == 0 {
        encoder.set_icc_profile(profile(random)).unwrap();
    }
    if random.below(2) == 0 {
        encoder.set_exif_metadata(exif(random)).unwrap();
    }
    let gray = random.below(6) > 0;
    let count = (size.0 * size.1) as usize * if gray { 1 } else { 3 };
    let samples: Vec<u8> = (0..count).map(|_| random.next() as u8).collect();
    let colour = if gray {
        image::ExtendedColorType::L8
    } else {
        image::ExtendedColorType::Rgb8
    };
    encoder
        .write_image(&samples, size.0, size.1, colour)
        .unwrap();
    out
}
