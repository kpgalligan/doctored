//! The core's pixel buffers (`src/pixels.rs`) against the `image` crate's they replaced: every method the core and its tests call,
//! its panics and its room included, then the turns, flips, crop and paste, over random sizes, contents and spare lengths.

use std::panic::{catch_unwind, AssertUnwindSafe};

use doctored_core::pixels::{
    self, Buffer, FilterType, GrayImage, Luma, Orientation, Rgba, RgbaImage,
};
use image::imageops;

use crate::random_bits::Random;

/// What `f` answers, or the sentence it panics with.
fn told<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|e| match e.downcast::<String>() {
        Ok(text) => *text,
        Err(e) => e
            .downcast::<&str>()
            .map_or_else(|_| "no text".into(), |t| t.to_string()),
    })
}

fn below(r: &mut Random, n: u32) -> u32 {
    (r.next() % u64::from(n)) as u32
}

/// A size: small, odd, often with an empty side.
fn size(r: &mut Random) -> (u32, u32) {
    let side = |r: &mut Random| match below(r, 8) {
        0 => 0,
        1 => 1,
        _ => below(r, 24),
    };
    (side(r), side(r))
}

/// `n` random samples with some spare length and some spare room.
fn samples(r: &mut Random, n: usize) -> Vec<u8> {
    let long = if below(r, 3) == 0 {
        below(r, 9) as usize
    } else {
        0
    };
    let room = if below(r, 2) == 0 {
        below(r, 40) as usize
    } else {
        0
    };
    let mut out = Vec::with_capacity(n + long + room);
    out.extend((0..n + long).map(|_| r.next() as u8));
    out
}

/// The tests of one channel count, written once for both.
macro_rules! parity {
    ($name:ident, $ours:ident, $theirs:ident, $pixel:ident, $n:literal) => {
        mod $name {
            use super::*;
            type Theirs = image::$theirs;

            fn same(ours: &$ours, theirs: &Theirs, what: &str) {
                assert_eq!(ours.dimensions(), theirs.dimensions(), "{what}");
                assert_eq!((ours.width(), ours.height()), theirs.dimensions());
                assert_eq!(ours.as_raw(), theirs.as_raw(), "{what}");
                let room = (ours.as_raw().capacity(), theirs.as_raw().capacity());
                assert_eq!(room.0, room.1, "{what}: the room");
            }

            /// The same picture in both, from two `Vec`s of one length and room.
            fn pair(r: &mut Random) -> ($ours, Theirs) {
                let (w, h) = size(r);
                let data = samples(r, w as usize * h as usize * $n);
                let mut twin = Vec::with_capacity(data.capacity());
                twin.extend_from_slice(&data);
                (
                    $ours::from_raw(w, h, data).unwrap(),
                    Theirs::from_raw(w, h, twin).unwrap(),
                )
            }

            fn pixel(r: &mut Random) -> [u8; $n] {
                std::array::from_fn(|_| r.next() as u8)
            }

            #[test]
            fn constructors() {
                let r = &mut Random(11 + $n);
                for _ in 0..3000 {
                    let (w, h) = size(r);
                    same(&$ours::new(w, h), &Theirs::new(w, h), "new");
                    let p = pixel(r);
                    let filled = Theirs::from_pixel(w, h, image::$pixel(p));
                    same(&$ours::from_pixel(w, h, $pixel(p)), &filled, "from_pixel");
                    let (mut ours, mut theirs) = (Vec::new(), Vec::new());
                    let salt = r.next() as u32;
                    let value = |x: u32, y: u32| -> [u8; $n] {
                        std::array::from_fn(|c| {
                            (salt ^ (x * 7 + y * 31 + c as u32 * 3)).to_le_bytes()[0]
                        })
                    };
                    let a = $ours::from_fn(w, h, |x, y| {
                        ours.push((x, y));
                        $pixel(value(x, y))
                    });
                    let b = Theirs::from_fn(w, h, |x, y| {
                        theirs.push((x, y));
                        image::$pixel(value(x, y))
                    });
                    same(&a, &b, "from_fn");
                    assert_eq!(ours, theirs, "from_fn's order");
                }
            }

            #[test]
            fn from_raw_takes_what_image_took() {
                let r = &mut Random(21 + $n);
                let mut refused = 0;
                for i in 0..6000 {
                    let (mut w, mut h) = size(r);
                    match i % 40 {
                        0 => (w, h) = (u32::MAX, u32::MAX),
                        1 => (w, h) = (u32::MAX, 0),
                        2 => (w, h) = (0, u32::MAX),
                        3 => h = u32::MAX,
                        _ => {}
                    }
                    let whole = w as u128 * h as u128 * $n;
                    let n = (whole.min(4096) as usize).saturating_sub(below(r, 3) as usize);
                    let data = samples(r, n);
                    let (at, room) = (data.as_ptr(), data.capacity());
                    let theirs = Theirs::from_raw(w, h, data.clone());
                    let ours = $ours::from_raw(w, h, data);
                    assert_eq!(ours.is_some(), theirs.is_some(), "{w}x{h} of {n}");
                    let Some(ours) = ours else {
                        refused += 1;
                        continue;
                    };
                    assert_eq!(ours.as_raw(), theirs.as_ref().unwrap().as_raw());
                    // Adopted, not copied, in and out.
                    let back = ours.into_raw();
                    assert_eq!((back.as_ptr(), back.capacity()), (at, room));
                    assert_eq!(back, theirs.unwrap().into_raw());
                }
                assert!(refused > 300, "{refused}");
            }

            #[test]
            fn sizes_past_the_address_space_panic_alike() {
                // Gray at 2^31 is left out: that many bytes may be asked for, and the allocator then ends the process, in both.
                let sizes = [
                    (u32::MAX, u32::MAX),
                    (u32::MAX, 1 << 31),
                    (1 << 31, u32::MAX),
                ];
                for (w, h) in sizes.into_iter().take(if $n == 1 { 1 } else { 3 }) {
                    let ours = told(|| $ours::new(w, h)).unwrap_err();
                    let theirs = told(|| Theirs::new(w, h)).unwrap_err();
                    assert_eq!(ours, theirs, "{w}x{h}");
                }
            }

            #[test]
            fn clones_and_equality() {
                let r = &mut Random(31 + $n);
                let mut unequal = 0;
                let (mut kept, mut kept_theirs) = pair(r);
                for i in 0..3000 {
                    let (ours, theirs) = pair(r);
                    same(&ours, &theirs, "from_raw");
                    same(&ours.clone(), &theirs.clone(), "clone");
                    kept.clone_from(&ours);
                    kept_theirs.clone_from(&theirs);
                    same(&kept, &kept_theirs, "clone_from");
                    // One sample changed, those past the picture included, or another shape.
                    let (mut other, mut other_theirs) = (ours.clone(), theirs.clone());
                    if i % 2 == 0 && !ours.as_raw().is_empty() {
                        let at = below(r, ours.as_raw().len() as u32) as usize;
                        other.samples_mut()[at] ^= 1;
                        other_theirs.as_mut()[at] ^= 1;
                    } else if i % 4 == 1 {
                        let (w, h) = ours.dimensions();
                        other = $ours::from_raw(h, w, other.into_raw()).unwrap();
                        other_theirs = Theirs::from_raw(h, w, other_theirs.into_raw()).unwrap();
                    }
                    assert_eq!(ours == other, theirs == other_theirs);
                    unequal += usize::from(ours != other);
                }
                assert!(unequal > 1000, "{unequal}");
            }

            #[test]
            fn walks() {
                let r = &mut Random(41 + $n);
                for _ in 0..3000 {
                    let (mut ours, mut theirs) = pair(r);
                    assert_eq!(ours.pixels().len(), theirs.pixels().len());
                    assert!(ours.pixels().map(|p| p.0).eq(theirs.pixels().map(|p| p.0)));
                    let back = theirs.pixels().rev().map(|p| p.0);
                    assert!(ours.pixels().rev().map(|p| p.0).eq(back));
                    let places = |(x, y, p): (u32, u32, &$pixel<u8>)| (x, y, p.0);
                    let their_places = |(x, y, p): (u32, u32, &image::$pixel<u8>)| (x, y, p.0);
                    assert_eq!(
                        ours.enumerate_pixels().len(),
                        theirs.enumerate_pixels().len()
                    );
                    let want = theirs.enumerate_pixels().map(their_places);
                    assert!(ours.enumerate_pixels().map(places).eq(want));
                    assert_eq!(ours.rows().len(), theirs.rows().len());
                    let rows: Vec<Vec<_>> = ours.rows().map(|r| r.map(|p| p.0).collect()).collect();
                    let want: Vec<Vec<_>> =
                        theirs.rows().map(|r| r.map(|p| p.0).collect()).collect();
                    assert_eq!(rows, want);
                    // The same writes through each walk; what is past the picture stays.
                    for (i, p) in ours.pixels_mut().enumerate() {
                        p.0[i % p.0.len()] ^= i as u8;
                    }
                    for (i, p) in theirs.pixels_mut().enumerate() {
                        p.0[i % p.0.len()] ^= i as u8;
                    }
                    same(&ours, &theirs, "pixels_mut");
                    for (x, y, p) in ours.enumerate_pixels_mut() {
                        p[0] = (x * 5 + y * 3) as u8 ^ p[$n - 1];
                    }
                    for (x, y, p) in theirs.enumerate_pixels_mut() {
                        p[0] = (x * 5 + y * 3) as u8 ^ p[$n - 1];
                    }
                    same(&ours, &theirs, "enumerate_pixels_mut");
                    ours.samples_mut().reverse();
                    theirs.as_mut().reverse();
                    same(&ours, &theirs, "samples_mut");
                }
            }

            #[test]
            fn one_pixel_and_its_panics() {
                let r = &mut Random(51 + $n);
                let (mut inside, mut outside) = (0, 0);
                for _ in 0..8000 {
                    let (mut ours, mut theirs) = pair(r);
                    let (w, h) = ours.dimensions();
                    let (mut x, mut y) = (below(r, w + 2), below(r, h + 2));
                    if below(r, 50) == 0 {
                        x = u32::MAX;
                    }
                    if below(r, 50) == 0 {
                        y = u32::MAX;
                    }
                    let want = told(|| theirs.get_pixel(x, y).0);
                    assert_eq!(told(|| ours.get_pixel(x, y).0), want);
                    assert_eq!(told(|| ours[(x, y)].0), told(|| theirs[(x, y)].0));
                    let p = pixel(r);
                    let put = told(|| theirs.put_pixel(x, y, image::$pixel(p)));
                    assert_eq!(told(|| ours.put_pixel(x, y, $pixel(p))), put);
                    same(&ours, &theirs, "put_pixel");
                    let put = told(|| theirs.get_pixel_mut(x, y)[$n - 1] ^= 9);
                    assert_eq!(told(|| ours.get_pixel_mut(x, y)[$n - 1] ^= 9), put);
                    let put = told(|| theirs[(x, y)][0] ^= 5);
                    assert_eq!(told(|| ours[(x, y)][0] ^= 5), put);
                    same(&ours, &theirs, "an index");
                    *(if want.is_ok() {
                        &mut inside
                    } else {
                        &mut outside
                    }) += 1;
                }
                assert!(inside > 2000 && outside > 2000, "{inside} {outside}");
            }

            #[test]
            fn turns_and_flips() {
                type Turn = (fn(&$ours) -> $ours, fn(&Theirs) -> Theirs);
                let turns: [Turn; 5] = [
                    (pixels::rotate90, imageops::rotate90),
                    (pixels::rotate180, imageops::rotate180),
                    (pixels::rotate270, imageops::rotate270),
                    (pixels::flip_horizontal, imageops::flip_horizontal),
                    (pixels::flip_vertical, imageops::flip_vertical),
                ];
                let r = &mut Random(61 + $n);
                for _ in 0..3000 {
                    let (ours, theirs) = pair(r);
                    for (i, (turn, their_turn)) in turns.iter().enumerate() {
                        same(&turn(&ours), &their_turn(&theirs), &format!("turn {i}"));
                    }
                }
            }

            #[test]
            fn crops() {
                let r = &mut Random(71 + $n);
                let mut empty = 0;
                for _ in 0..12000 {
                    let (ours, theirs) = pair(r);
                    let mut v = |most| match below(r, 30) {
                        0 => u32::MAX - below(r, 3),
                        _ => below(r, most),
                    };
                    let (x, y, w, h) = (v(9), v(9), v(28), v(28));
                    let want = imageops::crop_imm(&theirs, x, y, w, h).to_image();
                    same(&pixels::crop(&ours, x, y, w, h), &want, "crop");
                    empty += usize::from(want.is_empty());
                }
                assert!(empty > 1000 && empty < 9000, "{empty}");
            }

            #[test]
            fn pastes() {
                let r = &mut Random(81 + $n);
                let mut changed = 0;
                for _ in 0..20000 {
                    let (mut ours, mut theirs) = pair(r);
                    let (top, their_top) = pair(r);
                    let mut v = || match below(r, 20) {
                        0 => i64::MAX - i64::from(below(r, 3)),
                        1 => i64::MIN + i64::from(below(r, 3)),
                        2 => i64::from(u32::MAX) + i64::from(below(r, 3)),
                        _ => i64::from(below(r, 28)) - 14,
                    };
                    let (x, y) = (v(), v());
                    let before = theirs.clone();
                    imageops::replace(&mut theirs, &their_top, x, y);
                    pixels::replace(&mut ours, &top, x, y);
                    same(&ours, &theirs, "replace");
                    changed += usize::from(theirs != before);
                }
                assert!(changed > 2000, "{changed}");
            }

            #[test]
            fn handed_to_image_and_back_without_a_copy() {
                let r = &mut Random(91 + $n);
                for _ in 0..500 {
                    let (ours, theirs) = pair(r);
                    let (at, room) = (ours.as_raw().as_ptr(), ours.as_raw().capacity());
                    let handed = Theirs::from(ours);
                    assert_eq!(handed, theirs);
                    assert_eq!(
                        (handed.as_raw().as_ptr(), handed.as_raw().capacity()),
                        (at, room)
                    );
                    let back = $ours::from(handed);
                    same(&back, &theirs, "back");
                    assert_eq!(back.as_raw().as_ptr(), at);
                }
            }
        }
    };
}
parity!(rgba, RgbaImage, RgbaImage, Rgba, 4);
parity!(gray, GrayImage, GrayImage, Luma, 1);

/// Wider samples keep the same layout: a pixel is its channels, in order.
#[test]
fn other_samples() {
    let wide = Buffer::<u16, 4>::from_raw(2, 1, vec![1, 2, 3, 4, 5, 6, 7, 65535]).unwrap();
    assert_eq!(*wide.get_pixel(1, 0), Rgba([5, 6, 7, 65535]));
    let turned = pixels::rotate90(&wide);
    assert_eq!(
        (turned.dimensions(), turned.as_raw()),
        ((1, 2), wide.as_raw())
    );
    let float = Buffer::<f32, 1>::from_fn(3, 1, |x, _| Luma([x as f32 - 1.0]));
    assert_eq!(
        float.pixels().map(|p| p[0]).collect::<Vec<_>>(),
        [-1.0, 0.0, 1.0]
    );
    assert_eq!(Rgba::from([1, 2, 3, 4]), Rgba([1, 2, 3, 4]));
}

/// Every value of the tag, both ways, and each orientation as a turn of our own against `image`'s.
#[test]
fn orientations() {
    for value in 0..=u8::MAX {
        let ours = Orientation::from_exif(value);
        let theirs = image::metadata::Orientation::from_exif(value);
        assert_eq!(
            ours.map(|o| format!("{o:?}")),
            theirs.map(|o| format!("{o:?}"))
        );
        let (Some(ours), Some(theirs)) = (ours, theirs) else {
            assert!(value == 0 || value > 8);
            continue;
        };
        assert_eq!((ours.to_exif(), theirs.to_exif()), (value, value));
        assert_eq!(Orientation::from(theirs), ours);
        assert_eq!(image::metadata::Orientation::from(ours), theirs);
        let r = &mut Random(u64::from(value));
        for _ in 0..400 {
            let (w, h) = size(r);
            let data: Vec<u8> = (0..w * h * 4).map(|_| r.next() as u8).collect();
            let source = RgbaImage::from_raw(w, h, data.clone()).unwrap();
            let turned = match ours {
                Orientation::NoTransforms => source,
                Orientation::Rotate90 => pixels::rotate90(&source),
                Orientation::Rotate180 => pixels::rotate180(&source),
                Orientation::Rotate270 => pixels::rotate270(&source),
                Orientation::FlipHorizontal => pixels::flip_horizontal(&source),
                Orientation::FlipVertical => pixels::flip_vertical(&source),
                Orientation::Rotate90FlipH => pixels::flip_horizontal(&pixels::rotate90(&source)),
                Orientation::Rotate270FlipH => pixels::flip_horizontal(&pixels::rotate270(&source)),
            };
            let want = image::RgbaImage::from_raw(w, h, data).unwrap();
            let mut want = image::DynamicImage::ImageRgba8(want);
            want.apply_orientation(theirs);
            assert_eq!(
                RgbaImage::from(want.into_rgba8()),
                turned,
                "{ours:?} {w}x{h}"
            );
        }
    }
}

#[test]
fn filters() {
    for (ours, theirs) in [
        (FilterType::Nearest, imageops::FilterType::Nearest),
        (FilterType::Triangle, imageops::FilterType::Triangle),
        (FilterType::CatmullRom, imageops::FilterType::CatmullRom),
        (FilterType::Gaussian, imageops::FilterType::Gaussian),
        (FilterType::Lanczos3, imageops::FilterType::Lanczos3),
    ] {
        assert_eq!(imageops::FilterType::from(ours), theirs);
        assert_eq!(format!("{ours:?}"), format!("{theirs:?}"));
    }
}
