//! What `blood/tiff_float.blood` makes of a float TIFF's header and its samples, against the Rust it replaced
//! (`common/tiff_float_oracle.rs`): plans and refusals, decoded images, and files written at both widths.

use doctored_core::blood::probe_writing::{float_tiff, Side};
use doctored_core::tiff_float::{self as live, FloatSampleType, FloatTiff, FloatTiffPlan};

use crate::blood_metadata_write::{sidecar, theirs};
use crate::blood_tiff_write::states_its_size;
use crate::random_bits::{bit, Random, EDGES};
use crate::tiff_float_oracle as oracle;
use crate::tiff_inputs::{self, Field, Form};
use crate::writing_sink::{Odd, Sink};

const LIMIT: u64 = 1 << 30;
const LABEL: &str = "~/a file é.tiff";

/// An image's fields, its samples as bits: a NaN's as they are when `exact`, else as one.
fn told(image: FloatTiff, exact: bool) -> impl PartialEq + std::fmt::Debug {
    let bits = |v: &f32| if exact { v.to_bits() } else { bit(*v) };
    (
        (image.width, image.height, image.channels, image.alpha),
        image.samples.iter().map(bits).collect::<Vec<u32>>(),
        image.icc,
        image.resolution,
        (image.metadata, image.non_finite),
    )
}

/// Inspects and decodes `bytes` both ways.
fn same(bytes: &[u8]) -> Result<FloatTiffPlan, String> {
    let plan = live::inspect(bytes, LABEL);
    let want = oracle::inspect(bytes, LABEL);
    assert_eq!(plan, want, "{:?}", bytes.escape_ascii().to_string());
    let got = live::decode(bytes, LABEL, LIMIT);
    let want = oracle::decode(bytes, LABEL, LIMIT);
    // A half that is a signaling NaN widens to a quiet one in either language.
    assert_eq!(
        got.map(|image| told(image, false)),
        want.map(|image| told(image, false)),
        "{:?}",
        bytes.escape_ascii().to_string()
    );
    plan
}

/// A float TIFF, or nearly: each of its tags right most of the time.
fn file(random: &mut Random) -> Vec<u8> {
    let form = Form {
        little: random.below(2) == 0,
        big: random.below(5) == 0,
    };
    let often = |random: &mut Random| random.below(14) > 0;
    let samples = if often(random) {
        1 + random.below(4) as u16
    } else {
        [0, 5][random.below(2)]
    };
    let bits: u16 = if often(random) {
        [16, 32][random.below(2)]
    } else {
        [8, 24, 64][random.below(3)]
    };
    let (width, height) = (1 + random.below(5) as u32, 1 + random.below(4) as u32);
    let each = |random: &mut Random, value: u16, wrong: u16| -> Vec<u16> {
        let count = match random.below(16) {
            0 => 1,
            1 => samples + 1,
            _ => samples,
        };
        let mut out = vec![value; count.max(1).into()];
        if random.below(16) == 0 {
            let at = random.below(out.len());
            out[at] = wrong;
        }
        out
    };
    let row = width * u32::from(samples) * u32::from(bits) / 8;
    let data: Vec<u8> = (0..row * height + 8)
        .map(|_| [0, 0x3F, 0x7F, 0x80, 0xFF, random.next() as u8][random.below(6)])
        .collect();
    let mut fields: Vec<Field> = vec![
        form.longs(256, &[width]),
        form.longs(257, &[height]),
        form.shorts(258, &each(random, bits, 8)),
        form.shorts(
            259,
            &[if often(random) {
                1
            } else {
                [8, 5, 7][random.below(3)]
            }],
        ),
        form.shorts(262, &[if samples < 3 { 1 } else { 2 }]),
        form.longs(273, &[16]),
        form.longs(279, &[row * height]),
        form.shorts(339, &each(random, 3, 1)),
    ];
    if often(random) {
        fields.push(form.shorts(277, &[samples]));
    }
    if random.below(5) == 0 {
        fields.push(form.shorts(284, &[[1, 1, 2, 3][random.below(4)]]));
    }
    if matches!(samples, 2 | 4) || random.below(8) == 0 {
        let extra: &[u16] = [&[1u16][..], &[2], &[1], &[2], &[0], &[1, 2]][random.below(6)];
        fields.push(form.shorts(338, extra));
    }
    if random.below(8) == 0 {
        fields.push(form.shorts(317, &[[1, 2, 3][random.below(3)]]));
    }
    if random.below(4) == 0 {
        let kind = [1, 7, 7, 3][random.below(4)];
        fields.push((34_675, kind, 4, vec![6; if kind == 3 { 8 } else { 4 }]));
    }
    if random.below(30) == 0 {
        fields.retain(|field| field.0 != [256, 258, 339, 273][random.below(4)]);
    }
    fields.sort_by_key(|field| field.0);
    let mut images = vec![fields];
    if random.below(14) == 0 {
        images.push(images[0].clone());
    }
    form.file(&data, &images)
}

#[test]
fn float_files_are_read_the_same() {
    let mut random = Random(4420);
    let mut read = 0;
    let mut said = std::collections::BTreeMap::<String, usize>::new();
    let mut take = |plan: Result<FloatTiffPlan, String>| match plan {
        Ok(_) => read += 1,
        Err(why) => *said.entry(why).or_default() += 1,
    };
    for round in 0..60_000 {
        let whole = file(&mut random);
        take(same(&whole));
        for _ in 0..4 {
            let mut bytes = whole.clone();
            tiff_inputs::spoil(&mut random, &mut bytes);
            take(same(&bytes));
        }
        if round % 300 == 0 {
            for end in 0..whole.len() {
                take(same(&whole[..end]));
            }
        }
    }
    assert!(read > 20_000, "{read}");
    // Each of the module's own sentences.
    for part in [
        "not a TIFF",
        "planar TIFF",
        "SampleFormat must be 3",
        "BitsPerSample must state",
        "8-bit float samples",
        "64-bit float samples",
        "SamplesPerPixel must be",
        "one value per sample",
        "multipage",
        "ExtraSamples must be",
    ] {
        let heard: usize = said
            .iter()
            .filter(|(why, _)| why.contains(part))
            .map(|(_, n)| n)
            .sum();
        assert!(heard > 50, "{part}: {heard}");
    }
}

#[test]
fn a_float_files_limits_are_the_same_from_both_sides() {
    let mut random = Random(4421);
    let image = image(&mut random, (3, 2), 4);
    let bytes = live::encode_to_vec(&image, false).unwrap();
    let need = live::inspect(&bytes, LABEL).unwrap().scratch_bytes;
    for limit in [0, need - 1, need, need + 1] {
        let got = live::decode(&bytes, LABEL, limit).map(|image| told(image, true));
        let want = oracle::decode(&bytes, LABEL, limit).map(|image| told(image, true));
        assert_eq!(got, want);
        assert_eq!(got.is_ok(), limit >= need);
    }
    // The pixel limit, by the header alone.
    for (width, height) in [(10_000, 10_000), (10_000, 10_001), (u32::MAX, u32::MAX)] {
        let form = Form {
            little: true,
            big: false,
        };
        let fields = vec![
            form.longs(256, &[width]),
            form.longs(257, &[height]),
            form.shorts(258, &[32]),
            form.shorts(262, &[1]),
            form.longs(273, &[16]),
            form.longs(279, &[4]),
            form.shorts(339, &[3]),
        ];
        let bytes = form.file(&[0; 8], &[fields]);
        let plan = live::inspect(&bytes, LABEL);
        assert_eq!(plan, oracle::inspect(&bytes, LABEL));
        assert_eq!(plan.is_ok(), height == 10_000);
    }
}

fn image(random: &mut Random, (width, height): (u32, u32), channels: u8) -> FloatTiff {
    let count = (width * height) as usize * usize::from(channels);
    FloatTiff {
        width,
        height,
        channels,
        alpha: [None, Some(true), Some(false)][random.below(3)],
        samples: (0..count)
            .map(|_| match random.below(4) {
                0 => EDGES[random.below(EDGES.len())],
                1 => f32::from_bits(random.next() as u32),
                _ => random.unit() * 8.0 - 1.0,
            })
            .collect(),
        icc: None,
        resolution: None,
        metadata: Default::default(),
        non_finite: 0,
    }
}

/// Writes one image both ways into copies of `sink`.
fn written(
    image: &FloatTiff,
    deflate: bool,
    width: FloatSampleType,
    side: &Side,
    sink: &Sink,
) -> (Result<(), String>, Sink) {
    let (mut got, mut want) = (sink.clone(), sink.clone());
    let answer = float_tiff(image, deflate, width, &mut got, side);
    let wanted = oracle::encode(image, &mut want, deflate, width, &theirs(side));
    assert_eq!(answer, wanted);
    assert!(got == want, "{image:?} {width:?}");
    (answer, got)
}

#[test]
fn float_files_are_written_the_same() {
    let mut random = Random(4422);
    for round in 0..12_000 {
        let size = (1 + random.below(9) as u32, 1 + random.below(9) as u32);
        let channels = 1 + (round % 4) as u8;
        let image = image(&mut random, size, channels);
        let deflate = random.below(2) == 0;
        let width = [FloatSampleType::F16, FloatSampleType::F32][random.below(2)];
        let side = sidecar(&mut random, size);
        let (answer, whole) = written(&image, deflate, width, &side, &Sink::default());
        assert_eq!(answer, Ok(()));
        if !states_its_size(&side, size) {
            continue;
        }
        let plan = same(&whole.bytes).unwrap();
        assert_eq!((plan.channels, plan.sample_type), (channels, width));
        let read = live::decode(&whole.bytes, LABEL, LIMIT).unwrap();
        assert_eq!(read.metadata.xmp.as_deref(), side.xmp.as_deref());
        if width == FloatSampleType::F32 {
            assert_eq!(read.samples.len(), image.samples.len());
            for (a, b) in read.samples.iter().zip(&image.samples) {
                assert_eq!(a.to_bits(), b.to_bits());
            }
        }
        if round % 100 == 0 {
            for good in 0..whole.calls.len() {
                let _ = written(&image, deflate, width, &side, &Sink::failing(good));
                for odd in [Odd::Refuses, Odd::Interrupted, Odd::Full] {
                    let sink = Sink {
                        odd: Some((good + 1, odd)),
                        ..Sink::default()
                    };
                    let _ = written(&image, deflate, width, &side, &sink);
                }
            }
        }
    }
}

#[test]
fn an_image_that_does_not_add_up_is_refused_the_same() {
    let mut random = Random(4423);
    let mut refused = 0;
    for _ in 0..2000 {
        let mut image = image(&mut random, (3, 2), 2);
        match random.below(6) {
            0 => image.width = random.below(4) as u32,
            1 => image.height = random.below(4) as u32,
            2 => image.channels = random.below(6) as u8,
            3 => drop(image.samples.pop()),
            4 => (image.width, image.height, image.channels) = (1 << 31, 1 << 31, 4),
            _ => image.samples.clear(),
        }
        for width in [FloatSampleType::F16, FloatSampleType::F32] {
            let side = Side::default();
            let (answer, _) = written(&image, false, width, &side, &Sink::default());
            refused += usize::from(answer.is_err());
        }
    }
    assert!(refused > 2000, "{refused}");
}

/// The halves of `samples` as a file holds them, both ways, bit for bit whatever they are.
fn same_halves(samples: Vec<f32>) {
    let image = FloatTiff {
        width: samples.len() as u32,
        height: 1,
        channels: 1,
        alpha: None,
        samples,
        icc: None,
        resolution: None,
        metadata: Default::default(),
        non_finite: 0,
    };
    let _ = written(
        &image,
        false,
        FloatSampleType::F16,
        &Side::default(),
        &Sink::default(),
    );
}

#[test]
fn halves_are_made_and_read_the_same() {
    // Every half as a float, the floats beside it, and the ones half-way to the next.
    let mut samples = Vec::new();
    for half in 0..=u16::MAX {
        let here = half::f16::from_bits(half).to_f32().to_bits();
        let next = half::f16::from_bits(half.wrapping_add(1))
            .to_f32()
            .to_bits();
        let middle = here.wrapping_add(next.wrapping_sub(here) / 2);
        for bits in [here, middle] {
            samples.extend([bits.wrapping_sub(1), bits, bits.wrapping_add(1)].map(f32::from_bits));
        }
    }
    same_halves(samples);
    let some = |step: usize| (0..=u32::MAX).step_by(step).map(f32::from_bits);
    same_halves(some(251).collect());
    let form = Form {
        little: true,
        big: false,
    };
    let words: Vec<u8> = (0..=u16::MAX).flat_map(u16::to_le_bytes).collect();
    let fields = vec![
        form.longs(256, &[256]),
        form.longs(257, &[256]),
        form.shorts(258, &[16]),
        form.shorts(262, &[1]),
        form.longs(273, &[16]),
        form.longs(279, &[words.len() as u32]),
        form.shorts(339, &[3]),
    ];
    let bytes = form.file(&words, &[fields]);
    same(&bytes).unwrap();
    let read = |image: Result<FloatTiff, String>| image.unwrap().samples;
    let got = read(live::decode(&bytes, LABEL, LIMIT));
    let want = read(oracle::decode(&bytes, LABEL, LIMIT));
    let differ = |(a, b): (&f32, &f32)| a.to_bits() != b.to_bits();
    assert_eq!(
        got.iter().zip(&want).filter(|&pair| differ(pair)).count(),
        0
    );
}

/// A tag that is no 16-bit number is refused in the same words at the same place.
#[test]
fn a_float_file_s_odd_tags_are_told_the_same() {
    let (mut read, mut wide) = (0, 0);
    for form in tiff_inputs::FORMS {
        let fields = vec![
            form.longs(256, &[2]),
            form.longs(257, &[1]),
            form.shorts(258, &[32]),
            form.shorts(259, &[1]),
            form.shorts(262, &[1]),
            form.longs(273, &[16]),
            form.shorts(277, &[1]),
            form.longs(279, &[32]),
            form.shorts(339, &[3]),
        ];
        tiff_inputs::awkward(
            form,
            &fields,
            &[
                258, 259, 262, 277, 278, 284, 317, 322, 323, 324, 325, 338, 339,
            ],
            |fields| match same(&form.file(&[7; 32], &[fields])) {
                Ok(_) => read += 1,
                Err(why) => {
                    wide += usize::from(why.contains("did not have the expected value type"))
                }
            },
        );
    }
    assert!(read > 20 && wide > 20, "{read} {wide}");
}
