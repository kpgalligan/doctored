//! Phase 5-2: what a raster's block holds (`core/src/raster.rs`): the plane or the picture under it, for as long as the raster
//! and no longer; the keys that name it, against its last release on several threads; what is known of its alpha, asked from
//! several threads at once; and what Blood refuses to read.

use crate::blood_raster::Rng;
use crate::job_oracle::{Job, JobContext};
use crate::layer_raster_oracle::LayerRaster as OldLayer;
use doctored_core::gray_raster::GrayRaster;
use doctored_core::layer_raster::LayerRaster;
use doctored_core::pixels::{GrayImage, RgbaImage};
use doctored_core::raster::probe::{raster_of_another_kind, raster_of_object, RasterProbe};
use doctored_core::tile_store::TilePlane;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};

const NOT_OPAQUE: u32 = 1;
const HIDDEN: u32 = 2;
const FRACTIONAL: u32 = 4;

fn noise(w: u32, h: u32, seed: u64) -> RgbaImage {
    let mut rng = Rng(seed);
    let data = (0..w * h * 4).map(|_| rng.next() as u8).collect();
    RgbaImage::from_raw(w, h, data).unwrap()
}

fn traps<T>(call: impl FnOnce() -> T) {
    let payload = catch_unwind(AssertUnwindSafe(call)).err().expect("a trap");
    let text = payload.downcast::<String>().expect("a trap's text");
    assert!(text.starts_with("blood trap"), "{text}");
}

/// A raster keeps its plane, the plane its tiles, and a raster over the same plane keeps it after the first has gone.
#[test]
fn a_raster_keeps_its_plane_and_lets_it_go() {
    let image = noise(600, 300, 7);
    let samples = image.as_raw().as_chunks::<4>().0;
    let plane = TilePlane::from_contiguous(600, 300, samples, None).unwrap();
    let first = LayerRaster::p_from_tile_plane(plane);
    let held = first.p_child();
    let second = first.p_reidentified();
    let clone = second.clone();
    assert_eq!((first.p_held_by(), second.p_held_by()), (1, 2));
    assert_eq!(second.p_child().address(), held.address());
    let next = first.with_rect(0, 0, 1, 1, &[[0; 4]]).unwrap().unwrap();
    assert_ne!(next.p_child().address(), held.address());
    drop((first, second));
    assert!(held.alive());
    assert!(clone.equals_image(&image) && !clone.same_bytes(&next));
    assert_eq!(clone.shared_tile_count(&next), 5);
    drop(clone);
    assert!(!held.alive());
    assert_eq!(
        next.p_read_rect((1, 0, 599, 300), None)
            .unwrap()
            .unwrap()
            .len(),
        179_700
    );
}

/// A contiguous raster holds one count of its picture, whoever shares it, and hands back the same `Arc`.
#[test]
fn a_raster_keeps_its_picture_and_lets_it_go() {
    let image = Arc::new(noise(40, 30, 9));
    let first = LayerRaster::shared(image.clone());
    assert_eq!(Arc::strong_count(&image), 2);
    let second = first.p_reidentified();
    let again = LayerRaster::shared(image.clone());
    assert_eq!(Arc::strong_count(&image), 3);
    assert!(Arc::ptr_eq(&second.contiguous_image(), &image));
    drop(first);
    assert_eq!(Arc::strong_count(&image), 3);
    assert!(second.same_bytes(&again) && second.p_shares_samples(&again));
    drop((second, again));
    assert_eq!(Arc::strong_count(&image), 1);
}

/// Blood copies what a picture lends, its room past the picture included, and not a byte after that; nor does it take one kind
/// for another, or an object that lends nothing for a picture.
#[test]
fn what_is_not_lent_is_not_read() {
    let mut data = vec![5; 10 * 4 * 4];
    data.extend([6; 7]);
    let raster = LayerRaster::shared(Arc::new(RgbaImage::from_raw(10, 4, data).unwrap()));
    raster.p_read_past(160);
    raster.p_read_past(167);
    for n in [168, 200, 1 << 20] {
        traps(|| raster.p_read_past(n));
    }
    let empty = GrayRaster::shared(Arc::new(GrayImage::new(0, 9)));
    empty.p_read_past(0);
    traps(|| empty.p_read_past(1));
    traps(|| raster_of_object(Arc::new(String::from("no picture"))));
    let tiled = LayerRaster::new(noise(20, 20, 3));
    traps(|| raster_of_another_kind(&tiled, true));
    traps(|| raster_of_another_kind(&tiled, false));
    assert!(tiled.same_bytes(&tiled.p_reidentified()));
}

/// A key names its raster and its clones, no other, and once it is dead it stays so, whatever is made after.
#[test]
fn a_key_names_one_raster_for_good() {
    let image = GrayImage::from_raw(30, 30, (0..900).map(|i| i as u8).collect()).unwrap();
    for raster in [
        GrayRaster::new(image.clone()),
        GrayRaster::shared(Arc::new(image)),
    ] {
        let (key, twin) = (raster.p_key(), raster.p_reidentified());
        let clone = raster.clone();
        assert!(key.same(&clone.p_key()) && key.names(&clone) && !key.is_dead());
        assert!(!key.same(&twin.p_key()) && !key.names(&twin));
        assert_eq!(raster.weak_count(), 1);
        let held = raster.p_child();
        drop(twin);
        drop(raster);
        assert!(!key.is_dead());
        drop(clone);
        // The key keeps the raster's head and nothing else of it.
        assert!(key.is_dead() && !held.alive());
        for i in 0..3000u32 {
            let other = GrayRaster::new(GrayImage::from_raw(1, 1, vec![i as u8]).unwrap());
            assert!(!key.names(&other) && !key.same(&other.p_key()));
        }
        assert!(key.is_dead() && key.clone().same(&key));
    }
}

#[test]
fn keys_against_the_last_release() {
    const THREADS: usize = 6;
    let (mut seen_alive, mut seen_dead) = (0, 0);
    for round in 0..1200u32 {
        let image = RgbaImage::from_raw(8, 8, vec![round as u8; 256]).unwrap();
        let raster = match round % 2 {
            0 => LayerRaster::unseeded(image),
            _ => LayerRaster::shared(Arc::new(image)),
        };
        let (key, held) = (raster.p_key(), raster.p_child());
        let start = Barrier::new(THREADS);
        let found = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for k in 0..THREADS {
                let (mine, key) = ((k % 2 == 0).then(|| raster.clone()), key.clone());
                let (start, found) = (&start, &found);
                scope.spawn(move || {
                    start.wait();
                    if let Some(mine) = mine {
                        assert!(!key.is_dead() && key.names(&mine));
                        assert_eq!(mine.sample_at(7, 7), Some([round as u8; 4]));
                        drop(mine);
                        return;
                    }
                    let mut dead = false;
                    for _ in 0..30 {
                        let now = key.is_dead();
                        assert!(now || !dead, "a dead raster came back");
                        dead = now;
                        found.fetch_add(usize::from(!now), Ordering::Relaxed);
                    }
                });
            }
            drop(raster);
        });
        assert!(key.is_dead() && !held.alive());
        seen_alive += found.load(Ordering::Relaxed);
        seen_dead += THREADS / 2 * 30 - found.load(Ordering::Relaxed);
    }
    println!("{seen_alive} times alive, {seen_dead} dead");
}

/// `doc_preservation`'s scan as it was: a run at a time, until nothing can change the answer.
fn old_facts(raster: &OldLayer) -> u32 {
    let (not_opaque, fractional, hidden) = raster.alpha_facts_once(|| {
        let (mut a, mut b, mut c) = (false, false, false);
        for run in raster.runs() {
            for p in run {
                a |= p[3] < 255;
                b |= p[3] > 0 && p[3] < 255;
                c |= p[3] == 0 && (p[0] | p[1] | p[2]) != 0;
            }
            if b && c {
                break;
            }
        }
        (a, b, c)
    });
    u32::from(not_opaque) * NOT_OPAQUE
        + u32::from(hidden) * HIDDEN
        + u32::from(fractional) * FRACTIONAL
}

/// Every mixture of the facts, with the pixel that decides one anywhere, tiled and contiguous, in a buffer that says otherwise
/// past its picture. Each raster is asked once; a clone knows, a new identity does not.
#[test]
fn the_alpha_facts_are_the_old_scans() {
    let mut rng = Rng(0x55AA);
    let mut met = [0; 8];
    for round in 0..900 {
        let (w, h) = [(1, 1), (300, 2), (257, 300), (700, 530), (3, 70_000)][round % 5];
        let mut data = vec![255u8; (w * h * 4) as usize];
        for _ in 0..rng.to(4) {
            let at = match rng.to(4) {
                0 => 0,
                1 => (w * h - 1) as usize,
                _ => rng.to(w * h) as usize,
            };
            let pixel = [
                [9, 0, 0, 0],
                [0, 0, 1, 0],
                [0; 4],
                [1, 2, 3, 254],
                [0, 0, 0, 1],
            ];
            data[at * 4..at * 4 + 4].copy_from_slice(&pixel[rng.to(5) as usize]);
        }
        data.extend([1, 1, 1, 0, 1, 1, 1, 128]);
        let image = RgbaImage::from_raw(w, h, data).unwrap();
        for shared in [false, true] {
            let (live, old) = if shared {
                let image = Arc::new(image.clone());
                (LayerRaster::shared(image.clone()), OldLayer::shared(image))
            } else {
                (
                    LayerRaster::unseeded(image.clone()),
                    OldLayer::unseeded(image.clone()),
                )
            };
            let clone = live.clone();
            assert_eq!(
                (clone.p_facts_known(), old.alpha_facts_known()),
                (None, false)
            );
            let want = old_facts(&old);
            assert_eq!(live.p_alpha_facts(), want, "round {round}, shared {shared}");
            assert_eq!(
                (clone.p_facts_known(), old.alpha_facts_known()),
                (Some(want), true)
            );
            assert_eq!(clone.p_facts_once(|| panic!("asked twice")), want);
            assert_eq!(live.p_reidentified().p_facts_known(), None);
            met[want as usize] += 1;
        }
    }
    // All but those of a fractional alpha in an opaque layer.
    assert!(
        [0, 1, 3, 5, 7].iter().all(|&facts| met[facts] > 20),
        "{met:?}"
    );
    assert_eq!(LayerRaster::new(RgbaImage::new(0, 0)).p_alpha_facts(), 0);
}

/// Six threads ask at once, each ready to answer something else: one of them scans, and all of them hear its answer.
#[test]
fn one_scan_answers_all_who_ask_at_once() {
    const THREADS: u32 = 6;
    let image = RgbaImage::from_raw(2, 2, vec![3; 16]).unwrap();
    for round in 0..1500u32 {
        let raster = LayerRaster::unseeded(image.clone());
        let (start, scans) = (Barrier::new(THREADS as usize), AtomicU32::new(0));
        let heard = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for k in 0..THREADS {
                let (raster, start, scans, heard) = (raster.clone(), &start, &scans, &heard);
                scope.spawn(move || {
                    start.wait();
                    let answer = raster.p_facts_once(|| {
                        scans.fetch_add(1, Ordering::Relaxed);
                        if round % 3 == 0 {
                            std::thread::yield_now();
                        }
                        k
                    });
                    heard.lock().unwrap().push(answer);
                });
            }
        });
        let heard = heard.into_inner().unwrap();
        assert_eq!(scans.load(Ordering::Relaxed), 1, "round {round}");
        assert!(heard.iter().all(|answer| *answer == heard[0]), "{heard:?}");
        assert_eq!(raster.p_facts_known(), Some(heard[0]));
    }
}

/// A scan that panics answers nobody: those who waited ask again, and one of them is heard.
#[test]
fn a_scan_that_panics_is_asked_again() {
    let raster = LayerRaster::unseeded(RgbaImage::new(2, 2));
    for _ in 0..2 {
        assert!(catch_unwind(AssertUnwindSafe(|| raster.p_facts_once(|| panic!("scan")))).is_err());
        assert_eq!(raster.p_facts_known(), None);
    }
    let tries = AtomicU32::new(0);
    std::thread::scope(|scope| {
        for _ in 0..5 {
            let (raster, tries) = (raster.clone(), &tries);
            scope.spawn(move || {
                let ask = || {
                    raster.p_facts_once(|| match tries.fetch_add(1, Ordering::Relaxed) {
                        0 | 1 => panic!("scan"),
                        _ => 5,
                    })
                };
                let answer = catch_unwind(AssertUnwindSafe(ask));
                assert!(answer.is_err() || answer.unwrap() == 5);
            });
        }
    });
    assert_eq!(
        (tries.load(Ordering::Relaxed), raster.p_facts_known()),
        (3, Some(5))
    );
}

/// Threads edit, compare, scan and drop rasters that share their tiles; each is what the same edits of a flat picture are.
#[test]
fn rasters_are_shared_edited_and_dropped_across_threads() {
    let image = noise(530, 400, 11);
    let first = (LayerRaster::unseeded(image.clone()), Arc::new(image));
    let latest = Mutex::new(first);
    std::thread::scope(|scope| {
        for k in 0..6u64 {
            let latest = &latest;
            scope.spawn(move || {
                let mut rng = Rng(0xB10D + k * 977);
                for step in 0..40u8 {
                    let (raster, flat) = latest.lock().unwrap().clone();
                    let (x, y) = (rng.to(530), rng.to(400));
                    let (w, h) = (1 + rng.to(530 - x), 1 + rng.to(400 - y));
                    let ink = [step, k as u8, 1, 255 - step];
                    let over = vec![ink; (w * h) as usize];
                    let mut want = (*flat).clone();
                    for row in y..y + h {
                        for column in x..x + w {
                            want.put_pixel(column, row, doctored_core::pixels::Rgba(ink));
                        }
                    }
                    let next = match step % 3 {
                        0 => raster.rebuilt(want.clone()),
                        _ => raster
                            .p_with_rect((x, y, w, h), &over, None)
                            .unwrap()
                            .unwrap_or_else(|| raster.p_reidentified()),
                    };
                    assert!(next.equals_image(&want) && raster.equals_image(&flat));
                    let old = OldLayer::unseeded(want.clone());
                    assert_eq!(next.p_alpha_facts(), old_facts(&old));
                    let job = Job::default();
                    let copy = old.to_contiguous_with_job(JobContext::new(&job)).unwrap();
                    assert!(next.equals_image(&copy));
                    *latest.lock().unwrap() = (next, Arc::new(want));
                }
            });
        }
    });
}
