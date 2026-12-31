//! The Remove tool's and Generative Fill's kernels in `blood/remove_model.blood`, `blood/gen_fill.blood` and
//! `blood/gen_variations.blood`, against the Rust they replaced (`common/<module>_oracle.rs`), bit for bit: the
//! crops, the native image and mask with the summed alpha in binary64, the read-backs and the composite in
//! binary64, the provider's pictures, refusals, checkpoints and cancels.

use doctored_core::blood::probe_fill as live;

use crate::job_oracle::JobContext;
use crate::kernel_parity::{plane as straight, same_run};
use crate::random_bits::{bit, bit64, bits64, Random, EDGES};
use crate::{gen_fill_oracle, gen_variations_oracle, remove_model_oracle as remove};

type Rect = (u32, u32, u32, u32);

/// A rect inside a canvas.
fn inside(random: &mut Random, (w, h): (u32, u32)) -> Rect {
    let mut span = |total: u32| {
        let from = random.below(total as usize) as u32;
        let len = match random.below(4) {
            0 => total - from,
            _ => 1 + random.below((total - from) as usize) as u32,
        };
        (from, len)
    };
    let ((x, rw), (y, rh)) = (span(w), span(h));
    (x, y, rw, rh)
}

fn canvas(random: &mut Random, most: usize) -> (u32, u32) {
    (1 + random.below(most) as u32, 1 + random.below(most) as u32)
}

/// Coverage over some of a rect of the canvas, or none.
fn coverage(random: &mut Random, (w, h): (u32, u32)) -> Vec<u16> {
    let (x, y, rw, rh) = inside(random, (w, h));
    let share = random.below(9);
    let mut out = vec![0; w as usize * h as usize];
    for (i, c) in out.iter_mut().enumerate() {
        let (cx, cy) = (i as u32 % w, i as u32 / w);
        if cx >= x && cx < x + rw && cy >= y && cy < y + rh && random.below(8) < share {
            *c = [1, 65535, random.below(65536) as u16][random.below(3)];
        }
    }
    out
}

#[test]
fn a_covered_rect_is_the_same() {
    let mut random = Random(1401);
    let mut found = 0;
    for case in 0..600 {
        let canvas = canvas(&mut random, 120);
        let coverage = coverage(&mut random, canvas);
        let answer = same_run(
            &mut random,
            &format!("{case}: {canvas:?}"),
            |control| live::covered_rect(&coverage, canvas.0, control),
            |job| remove::covered_rect(&coverage, canvas.0, job),
        );
        found += usize::from(answer.flatten().is_some());
    }
    assert!(found > 300, "{found}");
    let none = live::covered_rect(&[], 0, &Default::default());
    assert_eq!(none, Ok(None));
}

#[test]
fn a_crop_is_the_same() {
    let mut random = Random(1402);
    for case in 0..200_000 {
        let most = [90, 3_000, 60_000][random.below(3)];
        let canvas = canvas(&mut random, most);
        let covered = inside(&mut random, canvas);
        let side = 64 + random.below(961) as u32;
        assert_eq!(
            live::model_crop(covered, canvas, side),
            remove::crop(covered, canvas, side),
            "{case}: {covered:?} {canvas:?} {side}"
        );
        let native = (
            64 + random.below(1985) as u32,
            64 + random.below(1985) as u32,
        );
        assert_eq!(
            live::gen_crop(covered, canvas, native),
            gen_fill_oracle::crop(covered, canvas, native),
            "{case}: {covered:?} {canvas:?} {native:?}"
        );
        let sizes: Vec<(u32, u32)> = (0..random.below(6))
            .map(|_| {
                let one = 60 + random.below(2000) as u32;
                // Equal aspects tie, and the first wins.
                match random.below(4) {
                    0 => (one, one),
                    1 => (1024, 1024),
                    2 => (one, (one / 2).max(64)),
                    _ => (one, 64 + random.below(2000) as u32),
                }
            })
            .collect();
        assert_eq!(
            live::pick_native(covered, &sizes),
            gen_fill_oracle::pick_native(covered, &sizes),
            "{case}: {covered:?} {sizes:?}"
        );
    }
}

type Native = (bool, u64, Vec<u32>, Vec<u32>);

/// The oracle's native input or mean.
#[allow(clippy::too_many_arguments)]
fn native(
    coverage: &[u16],
    width: u32,
    crop: Rect,
    frame: (u32, u32),
    square: bool,
    row: impl FnMut(u32) -> Result<Vec<[f32; 4]>, String>,
    cells: usize,
    job: JobContext<'_>,
) -> Result<Native, String> {
    let (mut image, mut mask) = (vec![7.0; 3 * cells], vec![7.0; cells]);
    let (out, into) = (&mut image[..], &mut mask[..]);
    let (unmasked, alpha) = if square {
        remove::native_input(coverage, width, crop, frame.0, row, out, into, job)?;
        (true, 1.0)
    } else {
        let c = remove::native_mean(coverage, width, crop, frame, row, out, into, job)?;
        (c.unmasked, c.context_alpha)
    };
    let bits = |plane: Vec<f32>| plane.into_iter().map(bit).collect();
    Ok((unmasked, bit64(alpha), bits(image), bits(mask)))
}

#[test]
fn a_native_picture_is_the_same() {
    let mut random = Random(1403);
    let (mut kept, mut refused) = (0, 0);
    for case in 0..400 {
        let size = canvas(&mut random, 90);
        let crop = inside(&mut random, size);
        let coverage = match random.below(8) {
            0 => vec![9; size.0 as usize * size.1 as usize],
            _ => coverage(&mut random, size),
        };
        let square = random.below(3) == 0;
        let mut side = || 1 + random.below(80) as u32;
        let frame = if square {
            let s = side();
            (s, s)
        } else {
            (side(), side())
        };
        let cells = frame.0 as usize * frame.1 as usize;
        let mut plate = straight(&mut random, size);
        if random.below(8) == 0 {
            plate.iter_mut().for_each(|p| p[3] = 0.0);
        }
        // Now and then a reader that refuses, or answers a row of the wrong length.
        let (trouble, at) = (random.below(20), random.below(crop.3 as usize) as u32);
        let row = |r: u32| -> Result<Vec<[f32; 4]>, String> {
            if trouble == 0 && r == at {
                return Err("the plate is gone".into());
            }
            let from = (crop.1 + r) as usize * size.0 as usize + crop.0 as usize;
            let mut out = plate[from..from + crop.2 as usize].to_vec();
            if trouble == 1 && r == at {
                out.pop();
            }
            Ok(out)
        };
        let answer = same_run(
            &mut random,
            &format!("{case}: {size:?} {crop:?} to {frame:?}, {square}"),
            |control| {
                let (mut image, mut mask) = (vec![7.0; 3 * cells], vec![7.0; cells]);
                let (out, into) = (&mut image[..], &mut mask[..]);
                let (unmasked, alpha) = live::native(
                    &coverage, size.0, crop, frame, square, row, out, into, control,
                )?;
                let bits = |plane: Vec<f32>| plane.into_iter().map(bit).collect();
                Ok((unmasked, bit64(alpha), bits(image), bits(mask)))
            },
            |job| native(&coverage, size.0, crop, frame, square, row, cells, job),
        );
        match answer {
            Some(_) => kept += 1,
            None => refused += 1,
        }
    }
    assert!(kept > 200 && refused > 20, "{kept} {refused}");
}

#[test]
fn a_model_plane_is_read_the_same() {
    let mut random = Random(1404);
    for case in 0..300 {
        let side = 1 + random.below(60) as u32;
        let odd = random.below(4) == 0;
        let plane: Vec<f32> = (0..3 * side * side)
            .map(|_| match random.below(200) {
                0 if odd => EDGES[random.below(EDGES.len())],
                _ => random.unit() * 1.2 - 0.1,
            })
            .collect();
        same_run(
            &mut random,
            &format!("{case}: {side}"),
            |control| live::check_plane(&plane, control),
            |job| remove::check_plane(&plane, job),
        );
        let size = canvas(&mut random, 300);
        let crop = inside(&mut random, size);
        for _ in 0..200 {
            let mut at = |from: u32, len: u32| from + random.below(len as usize) as u32;
            let (px, py) = (at(crop.0, crop.2), at(crop.1, crop.3));
            let got = live::model_fill_at(&plane, side, crop, px, py);
            let want = remove::fill_at(&plane, side, crop, px, py);
            assert_eq!(
                bits64(got),
                bits64(want),
                "{case}: {side} {crop:?} {px} {py}"
            );
        }
    }
}

#[test]
fn a_composite_is_the_same() {
    let mut random = Random(1405);
    for _ in 0..1_000_000 {
        let c = match random.below(4) {
            0 => random.below(65536) as f64 / 65535.0,
            1 => 1.0,
            _ => f64::from(random.component()),
        };
        let fill = [(); 3].map(|()| f64::from(random.component()));
        let full = [255.0, 65535.0][random.below(2)];
        let under = [(); 4].map(|()| match random.below(3) {
            0 => f64::from(random.component()),
            _ => random.below(full as usize + 1) as f64 / full,
        });
        assert_eq!(
            bits64(live::model_composite(c, fill, under)),
            bits64(remove::composite(c, fill, under)),
            "{c} {fill:?} {under:?}"
        );
    }
}

#[test]
fn a_providers_pictures_are_the_same() {
    let mut random = Random(1406);
    for case in 0..200 {
        let cells = 1 + random.below(9_000);
        let sample = |random: &mut Random| random.component();
        let image: Vec<f32> = (0..3 * cells).map(|_| sample(&mut random)).collect();
        let mask: Vec<f32> = (0..cells)
            .map(|_| match random.below(8) {
                0 => sample(&mut random),
                n => (n % 2) as f32,
            })
            .collect();
        same_run(
            &mut random,
            &format!("{case}: {cells}"),
            |control| live::encode_native(&image, &mask, cells, control),
            |job| {
                let (mut out, mut into) = (vec![0; 4 * cells], vec![0; 4 * cells]);
                gen_fill_oracle::encode_native(&image, &mask, cells, &mut out, &mut into, job)?;
                Ok((out, into))
            },
        );
    }
    // Every half code, its neighbours and the codes themselves.
    let image: Vec<f32> = (0..=510)
        .flat_map(|half| {
            let v = half as f32 / 510.0;
            [v, v.next_up(), v.next_down()]
        })
        .collect();
    let (cells, mask) = (image.len() / 3, vec![0.0; image.len() / 3]);
    let got = live::encode_native(&image, &mask, cells, &Default::default());
    let (mut out, mut into) = (vec![0; 4 * cells], vec![0; 4 * cells]);
    let job = crate::job_oracle::Job::default();
    let job = JobContext::new(&job);
    gen_fill_oracle::encode_native(&image, &mask, cells, &mut out, &mut into, job).unwrap();
    assert_eq!(got, Ok((out, into)));
}

#[test]
fn a_providers_answer_is_read_the_same() {
    let mut random = Random(1407);
    for case in 0..600 {
        let size = canvas(&mut random, 70);
        let result: Vec<u8> = (0..4 * size.0 * size.1)
            .map(|_| random.below(256) as u8)
            .collect();
        let canvas = canvas(&mut random, 400);
        let crop = inside(&mut random, canvas);
        let y = crop.1 + random.below(crop.3 as usize) as u32;
        let got = live::gen_fill_row(&result, size, crop, (crop.0, y), crop.2 as usize);
        for (x, got) in (crop.0..).zip(got) {
            let want = gen_fill_oracle::fill_at(&result, size, crop, x, y);
            assert_eq!(
                bits64(got),
                bits64(want),
                "{case}: {size:?} {crop:?} {x} {y}"
            );
        }
    }
}

#[test]
fn a_stored_pictures_size_is_the_same() {
    let mut random = Random(1408);
    let head = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x10\0\0\x01\xff\xfe\x08";
    let mut read = 0;
    for _ in 0..200_000 {
        let mut png = head.to_vec();
        png.truncate(png.len() - [0, 1, 2, random.below(26)][random.below(4)]);
        for _ in 0..random.below(3) {
            if !png.is_empty() {
                let at = random.below(png.len());
                png[at] = random.below(256) as u8;
            }
        }
        let want = gen_variations_oracle::png_size(&png);
        assert_eq!(live::png_size(&png), want, "{png:?}");
        read += u32::from(want.is_some());
    }
    assert!(read > 50_000, "{read}");
}
