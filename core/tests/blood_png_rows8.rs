//! An 8-bit plane decoded row by row, out of its PNG's decoder or its stored blocks (`blood/png_rows8_read.blood`), against the Rust
//! that did it (`common/png_rows8_decode_oracle.rs`): samples and sentences, for files in the writer's form and for ones that changed
//! after it was told.

use doctored_core::blood::probe_files as live;

use crate::png_forms::{self as forms, chunk, spoil, Form, SIGNATURE};
use crate::png_rows8_decode_oracle as oracle;
use crate::random_bits::Random;

#[test]
fn a_planes_rows_are_decoded_the_same() {
    let mut random = Random(4311);
    let mut sentences = std::collections::BTreeSet::new();
    let mut read = 0;
    for round in 0..3000 {
        let channels = [4, 1][round % 2];
        let size = (1 + random.below(300), 1 + random.below(40));
        let mut form = Form {
            size,
            kind: ([0, 6][usize::from(channels == 4)], 8),
            interlaced: false,
        };
        match random.below(12) {
            0 => form.interlaced = true,
            1 => form.kind = forms::KINDS[random.below(15)],
            _ => {}
        }
        let sound = forms::file(&mut random, &form, &[]);
        let sound = forms::joined(&sound);
        let mut stated = (size.0 as u32, size.1 as u32);
        match random.below(12) {
            0 => stated.0 += 1,
            1 => stated.1 += 1,
            2 => stated.1 = stated.1.max(2) - 1,
            _ => {}
        }
        for spoiling in 0..8 {
            let mut png = sound.clone();
            if spoiling > 0 {
                spoil(&mut random, &mut png);
            }
            let limit = live::band_scratch8(stated.0, channels) as usize;
            let want = oracle::decode(&png, stated, channels, limit);
            let got = live::plane_rows8(&png, false, stated, channels);
            assert!(
                got == want,
                "{round} {spoiling} {:?} {:?}",
                got.err(),
                want.err()
            );
            read += usize::from(want.is_ok());
            sentences.extend(want.err());
        }
    }
    sentences.retain(|why| !why.starts_with("CRC"));
    assert!(sentences.contains("PNG header changed after preflight"));
    assert!(read > 4000 && sentences.len() > 15, "{read} {sentences:?}");
}

#[test]
fn a_plane_that_became_an_animation_is_refused_the_same() {
    let mut random = Random(4313);
    for (width, height) in [(20, 9), (19, 9), (20, 8), (20, 10)] {
        let form = Form {
            size: (20, 9),
            kind: (6, 8),
            interlaced: false,
        };
        let frame = Form {
            size: (width, height),
            ..form
        };
        let rows = frame.rows(&mut random, &[0, 2]);
        let size = [width as u32, height as u32, 0, 0].map(u32::to_be_bytes);
        let control = [&[0; 4][..], &size.concat(), &[0, 1, 0, 30, 0, 0]].concat();
        let png = [
            SIGNATURE.to_vec(),
            chunk(b"IHDR", &form.header()),
            chunk(b"acTL", &[0, 0, 0, 1, 0, 0, 0, 0]),
            chunk(b"fcTL", &control),
            chunk(
                b"IDAT",
                &miniz_oxide::deflate::compress_to_vec_zlib(&rows, 6),
            ),
            chunk(b"IEND", &[]),
        ]
        .concat();
        let want = oracle::decode(&png, (20, 9), 4, 1 << 22);
        let got = live::plane_rows8(&png, false, (20, 9), 4);
        assert!(got == want, "{:?} {:?}", got.err(), want.err());
        // The library refuses a first frame that is not the whole picture, so no row's length can differ.
        assert_eq!(want.is_ok(), (width, height) == (20, 9));
    }
}

/// A PNG of random rows in full stored blocks; its checksums are not this walk's to read.
fn stored(random: &mut Random, (w, h): (u32, u32), channels: u8) -> Vec<u8> {
    let row = usize::from(channels) * w as usize + 1;
    let rows: Vec<u8> = (0..row * h as usize).map(|_| random.next() as u8).collect();
    let mut stream = vec![0x78, 1];
    for block in rows.chunks(65_535) {
        stream.extend([0, 0xFF, 0xFF, 0, 0]);
        stream.extend(block);
    }
    stream.extend([0; 4]);
    let colour = if channels == 4 { 6 } else { 0 };
    let header = [
        &w.to_be_bytes()[..],
        &h.to_be_bytes(),
        &[8, colour, 0, 0, 0],
    ]
    .concat();
    let chunks = [
        chunk(b"IHDR", &header),
        chunk(b"IDAT", &stream),
        chunk(b"IEND", &[]),
    ];
    [&SIGNATURE[..], &chunks.concat()].concat()
}

#[test]
fn a_planes_stored_rows_are_read_the_same() {
    let mut random = Random(4312);
    // Filtered rows of one to four whole blocks.
    for (w, h, channels) in [
        (321, 51, 4),
        (64, 255, 4),
        (1, 13_107, 4),
        (254, 257, 1),
        (4, 13_107, 1),
        (16_383, 1, 4),
        (64, 1020, 4),
    ] {
        let png = stored(&mut random, (w, h), channels);
        for (size, cut) in [((w, h), 0), ((w, h + 1), 0), ((w + 1, h), 0), ((w, h), 1)] {
            let png = &png[..png.len() - cut];
            let want = oracle::decode_stored(png, size, channels);
            let got = live::plane_rows8(png, true, size, channels);
            assert!(
                got == want,
                "{size:?} {cut} {:?} {:?}",
                got.err(),
                want.err()
            );
            assert_eq!(want.is_ok(), size == (w, h) && cut == 0);
        }
    }
}

#[test]
fn a_plane_cut_since_its_form_was_told_says_so() {
    let mut random = Random(4314);
    let png = stored(&mut random, (64, 255), 4);
    let opened = |held: &[u8], size| live::stored_opened(held, png.len() as u64, size, 4);
    for held in 0..60 {
        let mut head = [0; 43];
        let read = std::io::Read::read_exact(&mut &png[..held], &mut head);
        assert_eq!(
            opened(&png[..held], (64, 255)),
            read.map_err(|e| e.to_string())
        );
    }
    // Its length is looked at before it is read.
    let changed = Err("PNG header changed after preflight".into());
    assert_eq!(opened(&[], (64, 254)), changed);
}
