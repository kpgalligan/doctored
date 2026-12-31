//! The typed clipboard's stream (`blood/precision_clipboard_codec.blood`) against the Rust it replaced
//! (`common/precision_clipboard_codec_oracle.rs`): payloads written and read whole, malformed streams, and each limit.

use doctored_core::blood::probe_codecs as live;
use doctored_core::float_document::ToneMap;
use doctored_core::icc::IccProfile;
use doctored_core::metadata::Resolution;
use doctored_core::precision_clipboard::ClipboardPayload;
use doctored_core::precision_image::PrecisionStorage;

use crate::gray_fixture::gray_icc;
use crate::icc_inputs;
use crate::precision_clipboard_codec_oracle::{self as oracle, Payload, Pixels};
use crate::random_bits::Random;
use crate::tiff_inputs;

const LIMIT: u64 = 1 << 31;
const CAP: usize = 16 * 1024 * 1024;

/// The white a clipped map answers.
fn clip() -> f32 {
    f32::from_bits(live::tone_words(ToneMap::Clip).1)
}

/// A payload's every field.
fn told(payload: &ClipboardPayload) -> Payload {
    let image = payload.image();
    let floats = |p: [f32; 4]| p.map(f32::to_bits);
    let ppi = payload.resolution();
    Payload {
        size: payload.dimensions(),
        pixels: match payload.storage() {
            PrecisionStorage::Rgba16Unorm => Pixels::Codes(image.to_rgba16().unwrap()),
            PrecisionStorage::Rgba32Float => {
                Pixels::Floats(image.to_rgba32().unwrap().into_iter().map(floats).collect())
            }
        },
        profile: image.profile().bytes().to_vec(),
        offset: payload.offset(),
        ppi: [ppi.x, ppi.y],
        coverage: payload.coverage().map(<[u16]>::to_vec),
        byte_origin: payload.byte_origin(),
        tone_map: payload.tone_map().map(live::tone_words),
        editable: payload.editable().map(String::from),
    }
}

const SECTIONS: [&str; 4] = [
    r#"{"type":"text","record":"é"}"#,
    r#"{"anchor":[1.5,-2e3],"type":"shape","name":"Ω","record":"{\"a\":1}"}"#,
    r#" {"record":"r","type":""} "#,
    r#"{"type":"text","record":"0123456789012345678901234567890123456789"}"#,
];

fn payload(random: &mut Random, size: (u32, u32)) -> Payload {
    let count = (size.0 * size.1) as usize;
    let byte_origin = random.below(3) == 0;
    let float = !byte_origin && random.below(2) == 0;
    let code = |random: &mut Random| match random.below(4) {
        _ if byte_origin => random.below(256) as u16 * 257,
        0 => [0, 1, 255, 256, 257, 0x7FFF, 0x8000, 0xFFFF][random.below(8)],
        _ => random.next() as u16,
    };
    let light = |random: &mut Random| match random.below(4) {
        0 => [0.0, -0.0, 65504.0, -65504.0, 1.0e-40, -1.5, 1.0, 0.5][random.below(8)],
        _ => (random.unit() - 0.3) * 40.0,
    };
    let pixels = if float {
        let alpha = |random: &mut Random| [0.0, 1.0, -0.0, random.unit()][random.below(4)];
        let pixel =
            |random: &mut Random| [light(random), light(random), light(random), alpha(random)];
        Pixels::Floats(
            (0..count)
                .map(|_| pixel(random).map(f32::to_bits))
                .collect(),
        )
    } else {
        Pixels::Codes(
            (0..count)
                .map(|_| std::array::from_fn(|_| code(random)))
                .collect(),
        )
    };
    let tone_map = float.then(|| match random.below(2) {
        0 => (0, clip().to_bits()),
        _ => (1, [1.0f32, 4.0, 65504.0, 2.5][random.below(4)].to_bits()),
    });
    let place =
        |random: &mut Random| [0, -1, 7, i32::MIN, i32::MAX, random.next() as i32][random.below(6)];
    let density = |random: &mut Random| [72.0, 300.0, 1.0e-30, f32::MAX, 0.1][random.below(5)];
    Payload {
        size,
        pixels,
        profile: IccProfile::srgb().bytes().to_vec(),
        offset: (place(random), place(random)),
        ppi: [density(random), density(random)],
        coverage: (random.below(2) == 0)
            .then(|| (0..count).map(|_| random.next() as u16).collect()),
        byte_origin,
        tone_map,
        editable: (random.below(2) == 0).then(|| SECTIONS[random.below(4)].to_string()),
    }
}

/// `stream` as the versions before it had it: without the section's length, or without the tone map.
fn older(random: &mut Random, payload: &Payload, stream: &[u8]) -> Vec<u8> {
    let after = 40 + payload.profile.len();
    let end = stream.len() - payload.editable.as_ref().map_or(0, String::len);
    let mut out = stream[..end].to_vec();
    out[after] &= 3;
    if random.below(2) == 0 {
        out[4] = 2;
        out.drain(after + 9..after + 13);
    } else {
        out[4] = 1;
        out[after] &= 1;
        out.drain(after + 1..after + 13);
    }
    out
}

/// Reads a stream both ways, and writes what was read both ways.
fn same(bytes: &[u8], limit: u64, other: u64) -> Result<Payload, String> {
    let got = ClipboardPayload::decode(bytes, limit, other);
    let want = Payload::decode(bytes, limit, other, clip());
    let case = || bytes.escape_ascii().to_string();
    assert_eq!(
        got.as_ref().map(told).map_err(String::clone),
        want,
        "{}",
        case()
    );
    if let (Ok(got), Ok(want)) = (&got, &want) {
        assert!(got.encode() == want.encode(clip()), "{}", case());
        let own = oracle::payload_bytes(
            want.size.0,
            want.size.1,
            if matches!(want.pixels, Pixels::Codes(_)) {
                8
            } else {
                16
            },
            want.coverage.is_some(),
        );
        assert_eq!(
            got.payload_bytes(),
            own + want.editable.as_ref().map_or(0, |s| s.len() as u64)
        );
    }
    want
}

#[test]
fn a_stream_is_written_and_read_the_same() {
    let mut random = Random(4560);
    for round in 0..4000 {
        let size = match round % 200 {
            0 => (300, 270),
            1 => (513, 2),
            _ => (1 + random.below(9) as u32, 1 + random.below(9) as u32),
        };
        let made = payload(&mut random, size);
        let stream = made.encode(clip()).unwrap();
        let read = same(&stream, LIMIT, 0).unwrap();
        assert!(read == made);
        // The stream itself, byte for byte, from the payload that was read.
        assert!(
            ClipboardPayload::decode(&stream, LIMIT, 0)
                .unwrap()
                .encode()
                .unwrap()
                == stream
        );
        let old = older(&mut random, &made, &stream);
        let read = same(&old, LIMIT, 0).unwrap();
        assert!(
            read.pixels == made.pixels && read.coverage == made.coverage && read.editable.is_none()
        );
    }
}

#[test]
fn a_malformed_stream_is_refused_the_same() {
    let mut random = Random(4561);
    let mut said = std::collections::BTreeMap::<String, usize>::new();
    let mut read = 0;
    let mut take = |answer: Result<Payload, String>| match answer {
        Ok(_) => read += 1,
        Err(why) => *said.entry(why).or_default() += 1,
    };
    for round in 0..14_000 {
        let size = (1 + random.below(4) as u32, 1 + random.below(4) as u32);
        let mut made = payload(&mut random, size);
        if random.below(12) == 0 {
            made.profile = [
                icc_inputs::profile(&mut random),
                gray_icc("Gray", 2.2),
                vec![3; 20],
            ][random.below(3)]
            .clone();
        }
        if random.below(12) == 0 {
            let broken = [
                "x",
                "[]",
                "{}",
                r#"{"type":1,"record":"r"}"#,
                r#"{"type":"t"}"#,
                r#"{"record":"r"}"#,
                r#"{"type":"t","record":""}"#,
                r#"{"type":"t","record":"r","anchor":[1]}"#,
                r#"{"type":"t","record":"r","other":1}"#,
                r#"{"type":"t","record":"r","name":2}"#,
            ];
            made.editable = Some(broken[random.below(broken.len())].into());
        }
        let mut whole = made.encode(clip()).unwrap();
        if random.below(3) == 0 {
            whole = older(&mut random, &made, &whole);
        }
        take(same(&whole, LIMIT, 0));
        let after = 40 + made.profile.len();
        for _ in 0..24 {
            let mut bytes = whole.clone();
            match random.below(4) {
                // A word of the header.
                0 | 1 => {
                    let at =
                        [4 * random.below(10), after + 1 + 4 * random.below(3)][random.below(2)];
                    let word = match random.below(5) {
                        0 => f32::to_bits(
                            [0.0, -1.0, f32::NAN, f32::INFINITY, 65505.0, 0.5][random.below(6)],
                        ),
                        1 => [CAP as u32, CAP as u32 + 1, u32::MAX, 1 << 31, 100_000_000]
                            [random.below(5)],
                        _ => random.below(8) as u32,
                    };
                    // A version 1 stream may end before the words after its flags.
                    if let Some(slot) = bytes.get_mut(at..at + 4) {
                        slot.copy_from_slice(&word.to_le_bytes());
                    }
                }
                2 => bytes[after] = random.below(10) as u8,
                _ => tiff_inputs::spoil(&mut random, &mut bytes),
            }
            // A sample or the section, too.
            if random.below(6) == 0 && bytes.len() > after + 20 {
                let at = after + 13 + random.below(bytes.len() - after - 13);
                bytes[at] = [0xFF, 0x7F, random.next() as u8][random.below(3)];
            }
            take(same(&bytes, LIMIT, 0));
        }
        if round % 350 == 0 {
            for end in 0..whole.len() {
                take(same(&whole[..end], LIMIT, 0));
            }
        }
    }
    assert!(read > 50_000, "{read}");
    // Each of the module's own sentences.
    for part in [
        "is not an RZCB stream",
        "truncated",
        "version 4 is not supported",
        "storage code",
        "empty window",
        "pixel limit",
        "finite and positive",
        "profile length is out of range",
        "coverage flag is invalid",
        "flags 8 are invalid",
        "byte-origin flag is invalid",
        "is invalid on 16-bit storage",
        "invalid native tone map white point",
        "unsupported native tone map operator",
        "disagrees with its section length",
        "its header declares",
        "not a supported RGB ICC profile",
        "not a multiple of 257",
        "outside the stored range",
        "not JSON",
        "not a JSON object",
        "has no `type`",
        "has no `record`",
        "is not recognized",
        "`anchor` must be",
        "must be a string",
        "exceeds the size cap",
    ] {
        let heard: usize = said
            .iter()
            .filter(|(why, _)| why.contains(part))
            .map(|(_, n)| n)
            .sum();
        assert!(heard > 10, "{part}: {heard}");
    }
}

#[test]
fn a_streams_limits_are_the_same_from_both_sides() {
    let mut random = Random(4562);
    for _ in 0..200 {
        let made = payload(&mut random, (3, 2));
        let stream = made.encode(clip()).unwrap();
        let own = oracle::payload_bytes(
            3,
            2,
            if matches!(made.pixels, Pixels::Codes(_)) {
                8
            } else {
                16
            },
            made.coverage.is_some(),
        ) + made.editable.as_ref().map_or(0, |s| s.len() as u64);
        let need = 2 * own + (1 << 20) + 64 * made.profile.len() as u64 + 5;
        for limit in [0, 1, (1 << 20) + 4, (1 << 20) + 5, need - 1, need, u64::MAX] {
            assert_eq!(
                same(&stream, limit, 5).is_ok(),
                limit >= need,
                "{limit} of {need}"
            );
        }
    }
    // A section and a profile at the cap and one past it.
    let mut made = payload(&mut random, (1, 1));
    for length in [CAP, CAP + 1] {
        let around = r#"{"type":"t","record":""}"#.len();
        let record = "r".repeat(length - around);
        made.editable = Some(format!(r#"{{"type":"t","record":"{record}"}}"#));
        let read = same(&made.encode(clip()).unwrap(), LIMIT, 0);
        assert_eq!(read.is_ok(), length == CAP);
    }
    made.editable = None;
    for length in [CAP, CAP + 1] {
        made.profile.resize(length, 0);
        let read = same(&made.encode(clip()).unwrap(), LIMIT, 0);
        let past = "clipboard payload profile length is out of range".to_string();
        assert_eq!(read.err() == Some(past), length > CAP);
    }
}

#[test]
fn eight_bit_pixels_make_the_same_payload() {
    let mut random = Random(4563);
    let mut made = 0;
    let srgb = IccProfile::srgb().bytes().to_vec();
    for _ in 0..40_000 {
        let size = (random.below(6) as u32, random.below(6) as u32);
        let count = (size.0 * size.1) as usize * 4;
        let count = [
            count,
            count,
            count,
            count,
            count + 1,
            count.saturating_sub(4),
        ][random.below(6)];
        let pixels: Vec<u8> = (0..count).map(|_| random.next() as u8).collect();
        let icc = match random.below(12) {
            0 => Vec::new(),
            1 => icc_inputs::profile(&mut random),
            2 => gray_icc("Gray", 2.2),
            3 => [&srgb[..], &[0]].concat(),
            _ => srgb.clone(),
        };
        let ppi: [f32; 2] = std::array::from_fn(|_| {
            [72.0, 300.0, 72.0, 96.0, 0.0, -1.0, f32::NAN, f32::INFINITY][random.below(8)]
        });
        let need = pixels.len() as u64 + icc.len() as u64 * 65 + (4 << 20) + 16 * count as u64 / 4;
        let limit = [LIMIT, LIMIT, LIMIT, need, need.saturating_sub(1)][random.below(5)];
        let resolution = Resolution {
            x: ppi[0],
            y: ppi[1],
        };
        let got = ClipboardPayload::from_rgba8(
            &pixels,
            size.0,
            size.1,
            &icc,
            (3, -4),
            resolution,
            limit,
            0,
        );
        let want = Payload::from_rgba8(&pixels, size, &icc, (3, -4), ppi, limit, 0);
        // A density that is no number is refused, so it is in no payload.
        assert_eq!(got.as_ref().map(told).map_err(String::clone), want);
        if let (Ok(got), Ok(want)) = (got, want) {
            assert!(got.encode() == want.encode(clip()));
            made += 1;
        }
    }
    assert!(made > 2000, "{made}");
    // The profile's cap, and a window past the pixel limit.
    for (length, size) in [
        (CAP, (1, 1)),
        (CAP + 1, (1, 1)),
        (400, (10_000, 10_001)),
        (400, (u32::MAX, u32::MAX)),
    ] {
        let icc = vec![0; length];
        let resolution = Resolution { x: 72.0, y: 72.0 };
        let got = ClipboardPayload::from_rgba8(
            &[1; 4],
            size.0,
            size.1,
            &icc,
            (0, 0),
            resolution,
            LIMIT,
            0,
        );
        let want = Payload::from_rgba8(&[1; 4], size, &icc, (0, 0), [72.0; 2], LIMIT, 0);
        assert_eq!(got.map(|p| told(&p)).err(), want.err());
    }
}

#[test]
fn a_stored_tone_map_is_judged_the_same() {
    let mut random = Random(4564);
    let edges = [
        1.0,
        0.999_999_94,
        65504.0,
        65504.004,
        0.0,
        -0.0,
        f32::NAN,
        f32::INFINITY,
        f32::from_bits(0x7F80_0001),
    ];
    let whites = edges
        .into_iter()
        .chain((0..200_000).map(|_| f32::from_bits(random.next() as u32)));
    for white in whites {
        for code in [0, 1, 2, u32::MAX] {
            let want = oracle::tone_map(code, white, clip());
            assert_eq!(live::tone_map(code, white), want, "{code} {white}");
        }
    }
}
