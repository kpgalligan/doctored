//! The colour modes' clipboard streams, RZCB v4 to v6 (`blood/{cmyk_clipboard_codec,gray_clipboard,lab_clipboard}.blood`), against the Rust
//! they replaced (`common/{cmyk_clipboard_codec,gray_clipboard,lab_clipboard}_oracle.rs`): payloads of every depth written byte for byte and
//! read back, cut at every length, every byte spoilt and at random, each limit from both sides, and the charges.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use doctored_core::blood::probe_codecs::{self as codecs};
use doctored_core::blood::probe_modes::{self as live, Clip};
use doctored_core::float_document::ToneMap;
use doctored_core::icc::IccProfile;
use doctored_core::precision_clipboard::ClipboardPayload;
use doctored_core::precision_image::PrecisionStorage;

use crate::cmyk_clipboard_codec_oracle::{self as old_cmyk, Cmyk};
use crate::cmyk_fixture::{press_profile, press_profile_without_b2a};
use crate::gray_clipboard_oracle::{self as old_gray, Gray};
use crate::gray_fixture::gray_icc;
use crate::lab_clipboard_oracle::Lab;
use crate::precision_clipboard_codec_oracle::{Payload, Pixels};
use crate::random_bits::Random;
use crate::tiff_inputs;

const LIMIT: u64 = 1 << 31;
const CAP: usize = 16 * 1024 * 1024;

fn pick<T: Copy>(r: &mut Random, from: &[T]) -> T {
    from[r.below(from.len())]
}

/// The white a clipped map answers.
fn clip() -> f32 {
    f32::from_bits(codecs::tone_words(ToneMap::Clip).1)
}

/// A small CMYK profile, a Gray one and the twins, made once.
struct Profiles {
    press: Vec<u8>,
    gray: Vec<u8>,
    twins: [Vec<u8>; 3],
    lab: Vec<u8>,
}

const DEPTHS: [u32; 3] = [8, 16, 32];

fn profiles() -> &'static Profiles {
    static MADE: OnceLock<Profiles> = OnceLock::new();
    MADE.get_or_init(|| {
        let gray = gray_icc("Gray", 2.2);
        Profiles {
            press: press_profile("Press"),
            twins: DEPTHS.map(|depth| live::gray_twin(&gray, depth).unwrap()),
            gray,
            lab: live::lab_twin_bytes(),
        }
    })
}

/// Any payload, as its version's oracle has it.
#[derive(Clone, Debug, PartialEq)]
enum Any {
    Rgb(Payload),
    Cmyk(Cmyk),
    Gray(Gray),
    Lab(Lab),
}

impl Any {
    fn decode(bytes: &[u8], limit: u64, other: u64) -> Result<Self, String> {
        match old_cmyk::version_of(bytes) {
            Some(4) => Cmyk::decode(bytes, limit, other).map(Any::Cmyk),
            Some(5) => Gray::decode(bytes, limit, other, clip()).map(Any::Gray),
            Some(6) => Lab::decode(bytes, limit, other, clip()).map(Any::Lab),
            _ => Payload::decode(bytes, limit, other, clip()).map(Any::Rgb),
        }
    }
    fn encode(&self) -> Vec<u8> {
        match self {
            Any::Rgb(p) => p.encode(clip()),
            Any::Cmyk(p) => p.encode(clip()),
            Any::Gray(p) => p.encode(clip()),
            Any::Lab(p) => p.encode(clip()),
        }
        .unwrap()
    }
}

/// An inner payload's every field.
fn inner(payload: &ClipboardPayload) -> Payload {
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
        tone_map: payload.tone_map().map(codecs::tone_words),
        editable: payload.editable().map(String::from),
    }
}

fn told(of: &Clip) -> Any {
    let (version, depth) = of.kind();
    if let Some((size, ink, offset, ppi, coverage, editable)) = of.ink() {
        return Any::Cmyk(Cmyk {
            size,
            ink,
            profile: of.profile().to_vec(),
            depth,
            offset,
            ppi,
            coverage,
            editable,
        });
    }
    let rgb = inner(of.inner().unwrap());
    match version {
        5 => Any::Gray(Gray {
            rgb,
            profile: of.profile().to_vec(),
            depth,
        }),
        6 => Any::Lab(Lab { rgb, depth }),
        _ => Any::Rgb(rgb),
    }
}

/// Reads a stream both ways, and writes what was read both ways.
fn same(bytes: &[u8], limit: u64, other: u64) -> Result<Any, String> {
    let got = Clip::decode(bytes, limit, other);
    let want = Any::decode(bytes, limit, other);
    let said = got.as_ref().map(told).map_err(String::clone);
    assert!(said == want, "{said:?}\n{want:?}\n{}", bytes.len());
    if let (Ok(got), Ok(want)) = (&got, &want) {
        assert!(got.encode().unwrap() == want.encode());
    }
    want
}

const SECTIONS: [&str; 4] = [
    r#"{"type":"text","record":"é"}"#,
    r#"{"anchor":[1.5,-2e3],"type":"shape","name":"Ω","record":"{\"a\":1}"}"#,
    r#" {"record":"r","type":""} "#,
    r#"{"type":"text"}"#,
];

fn code(r: &mut Random) -> u16 {
    match r.below(4) {
        0 => pick(r, &[0, 1, 255, 256, 257, 0x7FFF, 0x8000, 0xFFFF]),
        _ => r.next() as u16,
    }
}

fn density(r: &mut Random) -> f32 {
    pick(r, &[72.0, 300.0, 1.0e-30, f32::MAX, 0.1])
}

fn place(r: &mut Random) -> i32 {
    let any = r.next() as i32;
    pick(r, &[0, -1, 7, i32::MIN, i32::MAX, any])
}

/// What every payload has beside its samples.
fn section(r: &mut Random) -> Option<String> {
    (r.below(2) == 0).then(|| SECTIONS[r.below(3)].to_string())
}

fn cmyk(r: &mut Random, size: (u32, u32)) -> Cmyk {
    let count = size.0 * size.1;
    Cmyk {
        size,
        ink: (0..count)
            .map(|_| std::array::from_fn(|_| code(r)))
            .collect(),
        profile: profiles().press.clone(),
        depth: pick(r, &[8, 16]),
        offset: (place(r), place(r)),
        ppi: [density(r), density(r)],
        coverage: (r.below(2) == 0).then(|| (0..count).map(|_| code(r)).collect()),
        editable: section(r),
    }
}

/// An RGB payload in `profile`; its samples are floats when `float`.
fn rgb(r: &mut Random, size: (u32, u32), profile: &[u8], float: bool) -> Payload {
    let count = size.0 * size.1;
    let light =
        |r: &mut Random| pick(r, &[0.0f32, -0.0, 65504.0, -65504.0, 1.0e-40, 0.5]).to_bits();
    let pixels = if float {
        let alpha = |r: &mut Random| pick(r, &[0.0f32, 1.0, 0.25]).to_bits();
        Pixels::Floats(
            (0..count)
                .map(|_| [light(r), light(r), light(r), alpha(r)])
                .collect(),
        )
    } else {
        Pixels::Codes(
            (0..count)
                .map(|_| std::array::from_fn(|_| code(r)))
                .collect(),
        )
    };
    Payload {
        size,
        pixels,
        profile: profile.to_vec(),
        offset: (place(r), place(r)),
        ppi: [density(r), density(r)],
        coverage: (r.below(2) == 0).then(|| (0..count).map(|_| code(r)).collect()),
        byte_origin: false,
        tone_map: float.then(|| pick(r, &[(0, clip().to_bits()), (1, 4.0f32.to_bits())])),
        editable: section(r),
    }
}

/// A payload of version 4, 5 or 6.
fn any(r: &mut Random, version: u32, size: (u32, u32)) -> Any {
    let own = profiles();
    match version {
        4 => Any::Cmyk(cmyk(r, size)),
        5 => {
            let at = r.below(3);
            Any::Gray(Gray {
                rgb: rgb(r, size, &own.twins[at], at == 2),
                profile: own.gray.clone(),
                depth: DEPTHS[at],
            })
        }
        _ => Any::Lab(Lab {
            rgb: rgb(r, size, &own.lab, false),
            depth: pick(r, &[8, 16]),
        }),
    }
}

#[test]
fn every_stream_is_written_and_read_the_same() {
    let mut r = Random(4230);
    for version in [4, 5, 6] {
        for round in 0..900 {
            let size = match round % 300 {
                0 => (300, 270),
                1 => (513, 2),
                _ => (1 + r.below(9) as u32, 1 + r.below(9) as u32),
            };
            let made = any(&mut r, version, size);
            let stream = made.encode();
            assert!(same(&stream, LIMIT, 0).unwrap() == made);
            if let Any::Cmyk(own) = &made {
                // Written from its samples, not from a stream that was read.
                let ink = (
                    own.size,
                    own.ink.clone(),
                    own.offset,
                    own.ppi,
                    own.coverage.clone(),
                    own.editable.clone(),
                );
                let clip = Clip::cmyk(ink, &own.profile, own.depth).unwrap();
                assert!(clip.encode().unwrap() == stream);
            }
        }
    }
}

#[test]
fn a_malformed_stream_is_refused_the_same() {
    let mut r = Random(4231);
    let mut said = BTreeMap::<String, usize>::new();
    let mut read = 0;
    let own = profiles();
    for round in 0..15_000 {
        let version = [4, 5, 6][round % 3];
        let size = (1 + r.below(4) as u32, 1 + r.below(4) as u32);
        let mut made = any(&mut r, version, size);
        // A payload whose parts do not go together.
        if r.below(3) == 0 {
            let wrong = pick(&mut r, &[0, 1, 2, 3]);
            let profile = match wrong {
                0 => own.gray.clone(),
                1 => IccProfile::srgb().bytes().to_vec(),
                2 => press_profile_without_b2a("One way"),
                _ => vec![3; 20],
            };
            match &mut made {
                Any::Cmyk(p) if r.below(2) == 0 => p.profile = profile,
                Any::Cmyk(p) => p.editable = Some(SECTIONS[3].into()),
                Any::Gray(p) if r.below(2) == 0 => p.profile = profile,
                Any::Gray(p) => p.depth = pick(&mut r, &[8, 16, 32]),
                Any::Lab(p) if r.below(2) == 0 => p.rgb.profile = own.twins[1].clone(),
                Any::Lab(p) => {
                    p.rgb.pixels = Pixels::Codes(vec![[257; 4]; (size.0 * size.1) as usize]);
                    p.rgb.byte_origin = true;
                }
                Any::Rgb(_) => {}
            }
        }
        let mut stream = made.encode();
        for _ in 0..r.below(3) {
            // The head, where each word is read, more than the samples.
            let most = if r.below(4) > 0 { 90 } else { stream.len() };
            let at = r.below(most.min(stream.len()));
            match r.below(4) {
                0 => stream[at] = r.next() as u8,
                1 => stream[at] ^= 1 << r.below(8),
                2 => stream[at] = pick(&mut r, &[0, 1, 2, 3, 4, 5, 6, 8, 16, 32, 255]),
                _ => stream.truncate(at),
            }
            if stream.is_empty() {
                break;
            }
        }
        match same(&stream, LIMIT, 0) {
            Ok(_) => read += 1,
            Err(why) => *said.entry(why).or_default() += 1,
        }
        // Each version's own reader refuses another's stream by its version.
        let other = [4, 5, 6][r.below(3)];
        let want = match other {
            4 => Cmyk::decode(&stream, LIMIT, 0).map(Any::Cmyk),
            5 => Gray::decode(&stream, LIMIT, 0, clip()).map(Any::Gray),
            _ => Lab::decode(&stream, LIMIT, 0, clip()).map(Any::Lab),
        };
        let got = Clip::decode_as(other, &stream, LIMIT).map(|clip| told(&clip));
        assert!(got == want, "{got:?} {want:?}");
    }
    assert!(read > 3_000 && said.len() > 100, "{read} {}", said.len());
    for why in [
        "holds only CMYK storage",
        "has an empty window",
        "supported pixel limit",
        "resolution must be finite",
        "payload profile length is out of range",
        "flags",
        "is invalid on CMYK storage",
        "disagrees with its section length",
        "editable section exceeds the size cap",
        "CMYK depth",
        "its header declares",
        "is truncated",
        "has no `record`",
        "Gray depth",
        "Gray profile length",
        "shorter than its Gray profile",
        "must hold one RZCB version 3 stream",
        "must be in its Gray profile's twin",
        "storage does not match its depth",
        "Lab depth",
        "must be in the Lab twin",
        "must hold 16-bit storage",
        "never carries the byte-origin flag",
    ] {
        assert!(said.keys().any(|k| k.contains(why)), "nothing said {why}");
    }
}

#[test]
fn a_stream_cut_anywhere_or_with_any_byte_spoilt_answers_the_same() {
    let mut r = Random(4232);
    for version in [4, 5, 6] {
        for _ in 0..2 {
            let stream = any(&mut r, version, (2, 2)).encode();
            for length in 0..=stream.len() {
                let _ = same(&stream[..length], LIMIT, 0);
            }
            let mut longer = stream.clone();
            longer.push(0);
            let _ = same(&longer, LIMIT, 0);
            let mut spoilt = stream.clone();
            for at in 0..stream.len() {
                // The profiles are their readers' to judge, and slow to. Every byte around them takes every value under a limit that
                // the head's own charge is past, and some with room for the payload.
                let head = at < 60 || at + 90 > stream.len();
                if !head && at % 97 != 0 {
                    continue;
                }
                for value in 0..=255 {
                    spoilt[at] = value;
                    if head {
                        let _ = same(&spoilt, (1 << 20) + 9, 0);
                    }
                    let near = value ^ stream[at];
                    if matches!(value, 0..=8 | 16 | 32 | 255) && head || matches!(near, 1 | 128) {
                        let _ = same(&spoilt, LIMIT, 0);
                    }
                }
                spoilt[at] = stream[at];
            }
        }
    }
    for _ in 0..8_000 {
        let version = pick(&mut r, &[4, 5, 6]);
        let mut stream = any(&mut r, version, (3, 1)).encode();
        tiff_inputs::spoil(&mut r, &mut stream);
        let _ = same(&stream, LIMIT, 0);
    }
}

#[test]
fn each_limit_is_met_the_same() {
    let mut r = Random(4233);
    const MIB: u64 = 1 << 20;
    for version in [4, 5, 6] {
        let stream = any(&mut r, version, (40, 30)).encode();
        let mut refused = std::collections::BTreeSet::new();
        for other in [0, 5] {
            // Each charge is refused one byte under it, so a walk down meets them all.
            let mut limit = LIMIT;
            loop {
                let (mut low, mut high) = (0, limit);
                let answer = same(&stream, limit, other).map(|_| ());
                // The least limit with this answer.
                while low < high {
                    let middle = low + (high - low) / 2;
                    if same(&stream, middle, other).map(|_| ()) == answer {
                        high = middle;
                    } else {
                        low = middle + 1;
                    }
                }
                let _ = same(&stream, low, other);
                if low == 0 {
                    break;
                }
                refused.insert(low);
                limit = low - 1;
                if refused.len() > 40 {
                    break;
                }
            }
        }
        assert!(refused.iter().any(|v| *v >= MIB), "{version} {refused:?}");
    }
    // A section and a profile at the cap and past it.
    for length in [CAP, CAP + 1] {
        let mut made = cmyk(&mut r, (1, 1));
        let filler = "x".repeat(length - 24);
        made.editable = Some(format!(r#"{{"type":"t","record":"{filler}"}}"#));
        assert_eq!(made.editable.as_ref().unwrap().len(), length);
        assert_eq!(
            same(&made.encode(clip()).unwrap(), LIMIT, 0).is_ok(),
            length == CAP
        );
        let mut made = cmyk(&mut r, (1, 1));
        made.profile.resize(length, 0);
        let _ = same(&made.encode(clip()).unwrap(), LIMIT, 0);
        let Any::Gray(mut made) = any(&mut r, 5, (1, 1)) else {
            continue;
        };
        made.profile.resize(length, 0);
        let _ = same(&made.encode(clip()).unwrap(), LIMIT, 0);
    }
}

#[test]
fn a_trimmed_window_is_placed_and_charged_the_same() {
    let mut r = Random(4234);
    let mut refused = 0;
    for _ in 0..200_000 {
        let own = (place(&mut r), place(&mut r));
        let any = r.next() as u32;
        let side = |r: &mut Random| pick(r, &[0, 1, 9, 30_000, i32::MAX as u32, 1 << 31, any]);
        let window = (
            side(&mut r),
            side(&mut r),
            side(&mut r) % 30_001,
            side(&mut r) % 30_001,
        );
        let (coverage, profile) = (r.below(2) == 0, r.below(CAP));
        let want = old_cmyk::trimmed(own, window, coverage, profile);
        refused += usize::from(want.is_err());
        assert_eq!(live::cmyk_trimmed(own, window, coverage, profile), want);
    }
    assert!(refused > 20_000, "{refused}");
    // A whole payload, its clear edges cut.
    for _ in 0..300 {
        let mut made = cmyk(&mut r, (7, 6));
        made.offset = (r.below(50) as i32 - 25, r.below(50) as i32 - 25);
        for (i, ink) in made.ink.iter_mut().enumerate() {
            let inside = (2..5).contains(&(i % 7)) && (1..4).contains(&(i / 7));
            ink[4] = if inside && r.below(3) > 0 {
                ink[4] | 1
            } else {
                0
            };
        }
        let clip = Clip::decode(&made.encode(clip()).unwrap(), LIMIT, 0).unwrap();
        let lit: Vec<usize> = (0..42).filter(|&i| made.ink[i][4] > 0).collect();
        let got = clip.trimmed(LIMIT).unwrap().unwrap();
        let (Some(first), Some(last)) = (lit.first(), lit.last()) else {
            assert!(got.is_none());
            continue;
        };
        let (top, bottom) = (first / 7, last / 7);
        let left = lit.iter().map(|i| i % 7).min().unwrap();
        let right = lit.iter().map(|i| i % 7).max().unwrap();
        let kept =
            |i: &usize| (left..=right).contains(&(i % 7)) && (top..=bottom).contains(&(i / 7));
        let size = ((right - left + 1) as u32, (bottom - top + 1) as u32);
        let want = Cmyk {
            size,
            ink: (0..42).filter(kept).map(|i| made.ink[i]).collect(),
            coverage: made
                .coverage
                .as_ref()
                .map(|plane| (0..42).filter(kept).map(|i| plane[i]).collect()),
            offset: (made.offset.0 + left as i32, made.offset.1 + top as i32),
            ..made.clone()
        };
        assert!(told(&got.unwrap()) == Any::Cmyk(want));
    }
}

#[test]
fn the_charges_and_the_gray_samples_are_the_same() {
    let mut r = Random(4235);
    let mut over = 0;
    for _ in 0..400_000 {
        let any = |r: &mut Random| match r.below(4) {
            0 => pick(
                r,
                &[0, 1, 2, u64::MAX, u64::MAX / 2, u64::MAX / 65, 4 << 20],
            ),
            _ => r.next() >> r.below(64),
        };
        let (a, b, c) = (any(&mut r), any(&mut r), any(&mut r));
        let per = pick(&mut r, &[1, 2, 8, 42, 65, b]);
        let want = old_gray::conversion(a, per, c);
        over += usize::from(want.is_err());
        assert_eq!(live::clip_conversion(a, per, c), want);
        assert_eq!(live::clip_insertion(a, per), old_gray::insertion(a, per));
        assert_eq!(live::clip_holding(a, b, per), old_gray::holding(a, b, per));
    }
    assert!(over > 50_000, "{over}");
    for alpha in [65535, 65534, 0] {
        let run: Vec<[u16; 4]> = (0..=65535).map(|v| [v, !v, v ^ 9, alpha.max(v)]).collect();
        assert_eq!(live::gray_samples8(&run), old_gray::samples8(&run));
        let flat = run.as_flattened();
        for channels in [1, 2] {
            assert_eq!(
                live::gray_pixels(flat, channels),
                old_gray::pixels(flat, channels)
            );
        }
    }
    let opaque = [[5, 5, 5, 65535]; 3];
    assert_eq!(live::gray_samples8(&opaque), (false, vec![0; 3]));
}
