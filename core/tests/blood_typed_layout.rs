//! What a typed native file has between its planes and its tables, as it is laid out in Blood (`blood/precision_native_write.blood`),
//! against the writer it replaced (`common/typed_write_oracle.rs`): the same pieces in the same order, so that a cancel or a full disk
//! leaves what it always left.

use doctored_core::blood::probe_typed::{self as live, Body, RecordFacts};

use crate::drdc_inputs::{any, one_in};
use crate::random_bits::{Random, EDGES};
use crate::typed_write_oracle as oracle;

#[test]
fn a_typed_files_words_stand_in_the_same_order() {
    let mut random = Random(4185);
    let words = oracle::all();
    assert_eq!(words.len(), 67);
    let same = |carried: &[u32]| {
        let got = live::words(carried).unwrap();
        assert_eq!(got, oracle::words(carried), "{carried:?}");
        let put: usize = got.iter().map(Vec::len).sum();
        assert_eq!(put, 2 + carried.len(), "{carried:?}");
    };
    same(&[]);
    same(&words);
    for &a in &words {
        same(&[a]);
        for &b in &words {
            if a != b {
                same(&[a, b]);
            }
        }
    }
    for _ in 0..50_000 {
        // Any of them, told in any order.
        let mut carried = words.clone();
        carried.retain(|_| one_in(&mut random, 3));
        for i in (1..carried.len()).rev() {
            carried.swap(i, random.below(i + 1));
        }
        same(&carried);
    }
}

fn float(random: &mut Random) -> f32 {
    match random.below(3) {
        0 => f32::from_bits(random.next() as u32),
        1 => any(random, &EDGES),
        _ => random.below(1000) as f32 / 999.0,
    }
}

fn bytes(random: &mut Random) -> Vec<u8> {
    let n = any(random, &[0, 1, 9, 300]);
    (0..n).map(|_| random.next() as u8).collect()
}

#[test]
fn a_typed_body_starts_the_same() {
    let mut random = Random(4186);
    for _ in 0..200_000 {
        let [profile, exif, xmp, iptc] = std::array::from_fn(|_| bytes(&mut random));
        let packets = [&exif, &xmp, &iptc].map(|p| one_in(&mut random, 2).then_some(&p[..]));
        let body = Body {
            sources: any(&mut random, &[13, 15, 17, 19, 22, 24]),
            described: one_in(&mut random, 2),
            storage: 1 + random.below(3) as u32,
            numbers: std::array::from_fn(|_| random.next() as u32),
            profile: &profile,
            ppi: [float(&mut random), float(&mut random)],
            packets,
        };
        assert_eq!(live::body(&body).unwrap(), oracle::body(&body));
    }
}

#[test]
fn typed_records_and_channels_are_laid_out_the_same() {
    let mut random = Random(4187);
    for _ in 0..300_000 {
        let r = &mut random;
        let place = |r: &mut Random| any(r, &[0, -1, i32::MIN, i32::MAX, 77]);
        let side = |r: &mut Random| any(r, &[1, 7, 10_000, 65_536, 100_000_000]);
        let (name, text) = (bytes(r), bytes(r));
        let kind = r.below(4) as u32;
        let facts = RecordFacts {
            kind,
            flags: std::array::from_fn(|_| one_in(r, 2)),
            opacity: float(r),
            offset: [place(r), place(r)],
            mask_offset: [place(r), place(r)],
            mask_size: [side(r), side(r)],
            density: float(r),
            feather: float(r),
            size: [side(r), side(r)],
            length: if kind == 3 { text.len() } else { r.below(1025) } as u64,
        };
        let description = (kind == 3).then_some(&text[..]);
        let got = live::record(&facts, &name, description).unwrap();
        assert_eq!(got, oracle::record(&facts, &name, description), "{facts:?}");
        let size = facts.mask_size;
        assert_eq!(
            live::channel(&name, size).unwrap(),
            oracle::channel(&name, size)
        );
    }
}
