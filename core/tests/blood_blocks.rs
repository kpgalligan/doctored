//! Phase 5-1: counted blocks by themselves (`core/src/block.rs`): the counts, weak handles against the last release on several
//! threads, Rust objects as blocks, and what is refused when a handle is stale, released twice or of another kind. What is left
//! after a call that goes wrong is `block_faults.rs`'s.

use doctored_core::block::probe::{weak_tile, PlaneProbe, Strong, Weak};
use doctored_core::tile_store::TilePlane;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};

/// What `call` panics with.
fn panicked<T>(call: impl FnOnce() -> T) -> String {
    let payload = catch_unwind(AssertUnwindSafe(call)).err().expect("a panic");
    match payload.downcast::<String>() {
        Ok(text) => *text,
        Err(payload) => payload.downcast_ref::<&str>().unwrap().to_string(),
    }
}

#[test]
fn handles_are_counted_as_arcs_are() {
    let first = Strong::tile(b"abc");
    assert_eq!(first.counts(), (1, 1));
    let second = first.clone();
    let weak = first.weak();
    let other = weak.clone();
    assert_eq!(first.counts(), (2, 3));
    drop((first, other));
    assert_eq!(second.counts(), (1, 2));
    let third = weak.upgrade().unwrap();
    assert_eq!((third.bytes(), third.counts()), (&b"abc"[..], (2, 2)));
    drop((second, third));
    assert!(!weak.alive() && weak.upgrade().is_none());
}

/// A weak handle keeps its address from every new block, which is what the pool's memo and the view cache know one by.
#[test]
fn a_dead_blocks_address_is_not_reused_while_a_weak_handle_is_held() {
    let weak: Vec<Weak> = (0..200).map(|i| Strong::tile(&[i as u8]).weak()).collect();
    let held: std::collections::HashSet<usize> = weak.iter().map(Weak::address).collect();
    assert_eq!(held.len(), 200);
    for i in 0..5000 {
        assert!(!held.contains(&Strong::tile(&[i as u8]).weak().address()));
    }
}

/// A plane's weak handle keeps neither the index nor a tile.
#[test]
fn a_planes_last_handle_lets_go_of_its_tiles() {
    let plane = TilePlane::from_contiguous(300, 300, &vec![7u8; 90_000], None).unwrap();
    let tiles: Vec<Weak> = (0..4)
        .map(|i| weak_tile(plane.tile(i % 2, i / 2).unwrap()))
        .collect();
    let index = plane.p_weak();
    let next = plane.with_rect(0, 0, 1, 1, &[8], None).unwrap().unwrap();
    drop(plane);
    assert!(!index.alive());
    assert_eq!(
        tiles.iter().map(Weak::alive).collect::<Vec<_>>(),
        [false, true, true, true]
    );
    let kept = next.tile(1, 1).unwrap().clone();
    drop(next);
    assert_eq!(
        tiles.iter().map(Weak::alive).collect::<Vec<_>>(),
        [false, false, false, true]
    );
    assert!(kept.samples().iter().all(|v| *v == 7));
}

/// Threads let go of a tile's last handles while others ask a weak one for it: each gets a whole tile or none, and once it is
/// gone it stays gone.
#[test]
fn weak_handles_against_the_last_release() {
    const THREADS: usize = 6;
    let (mut met, mut gone) = (0, 0);
    for round in 0..1500u32 {
        let value = [round as u8 | 1; 64];
        let block = Strong::tile(&value);
        let weak = block.weak();
        let start = Barrier::new(THREADS);
        let found = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            let (start, found, value) = (&start, &found, &value);
            for k in 0..THREADS {
                let (strong, weak) = ((k % 2 == 0).then(|| block.clone()), weak.clone());
                scope.spawn(move || {
                    start.wait();
                    if let Some(strong) = strong {
                        assert_eq!(strong.bytes(), value);
                        drop(strong);
                        return;
                    }
                    let mut dead = false;
                    for _ in 0..20 {
                        match weak.upgrade() {
                            Some(tile) => {
                                assert!(!dead, "a dead tile came back");
                                assert_eq!(tile.bytes(), value);
                                found.fetch_add(1, Ordering::Relaxed);
                            }
                            None => dead = true,
                        }
                    }
                });
            }
            drop(block);
        });
        assert!(!weak.alive() && weak.upgrade().is_none());
        met += found.load(Ordering::Relaxed);
        gone += THREADS / 2 * 20 - found.load(Ordering::Relaxed);
    }
    println!("{met} upgraded, {gone} gone");
}

/// Six threads edit from one shared plane; each result is what the same write to a flat buffer is, and every plane is whole
/// whichever thread drops it last.
#[test]
fn planes_are_shared_edited_and_dropped_across_threads() {
    const W: usize = 700;
    const H: usize = 530;
    let flat: Vec<[u8; 4]> = (0..W * H)
        .map(|i| (i as u32 * 2_654_435_761).to_le_bytes())
        .collect();
    let plane = TilePlane::from_contiguous(W as u32, H as u32, &flat, None).unwrap();
    let shared = Mutex::new((plane, Arc::new(flat)));
    std::thread::scope(|scope| {
        for k in 0..6u64 {
            let shared = &shared;
            scope.spawn(move || {
                let mut seed = 0x9E37_79B9 + k * 7919;
                let mut to = |n: usize| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    (seed >> 9) as usize % n
                };
                for step in 0..60 {
                    let (plane, flat) = shared.lock().unwrap().clone();
                    let (x, y) = (to(W), to(H));
                    let (w, h) = (1 + to(W - x), 1 + to(H - y));
                    let ink = [step as u8, k as u8, 1, 255];
                    let over = vec![ink; w * h];
                    let next = plane
                        .with_rect(x as u32, y as u32, w as u32, h as u32, &over, None)
                        .unwrap();
                    let mut want = (*flat).clone();
                    for row in y..y + h {
                        want[row * W + x..row * W + x + w].fill(ink);
                    }
                    let Some(next) = next else {
                        assert_eq!(want, *flat);
                        continue;
                    };
                    assert!(next.equals_contiguous(&want));
                    assert!(plane.equals_contiguous(&flat));
                    *shared.lock().unwrap() = (next, Arc::new(want));
                }
            });
        }
    });
}

/// A Rust object as a block comes back as the same `Arc`, and is dropped once, with the last handle, wherever that is.
#[test]
fn a_rust_object_is_dropped_once_with_its_blocks_last_handle() {
    struct Counted(Arc<AtomicUsize>, u32);
    impl Drop for Counted {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let dropped = Arc::new(AtomicUsize::new(0));
    let object = Arc::new(Counted(dropped.clone(), 42));
    let block = Strong::foreign(object.clone());
    let back = block.object::<Counted>();
    // Another type's is refused, and the block holds on.
    assert!(catch_unwind(AssertUnwindSafe(|| block.object::<u32>())).is_err());
    assert!(Arc::ptr_eq(&object, &back) && back.1 == 42);
    drop((object, back));
    assert_eq!(dropped.load(Ordering::SeqCst), 0);
    let weak = block.weak();
    let second = block.clone();
    std::thread::scope(|scope| {
        scope.spawn(move || drop(second));
        scope.spawn(move || drop(block));
    });
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    assert!(weak.upgrade().is_none());
}

#[test]
fn a_handle_of_another_kind_traps_in_blood() {
    let tile = Strong::tile(b"ab");
    let plane = Strong::bare_plane(1, 1, 1);
    let object = Strong::foreign(Arc::new(5u32));
    tile.as_tile().unwrap();
    for other in [&tile, &object] {
        let why = panicked(|| other.as_plane());
        assert!(why.starts_with("blood trap"), "{why}");
    }
    let why = panicked(|| object.bytes().len());
    assert!(why.contains("not Tile"), "{why}");
    let why = panicked(|| plane.bytes().len());
    assert!(why.contains("not Tile"), "{why}");
    // A plane and an object have no width and height a tile of theirs would: give them one, so the kind is what is refused.
    let why = panicked(|| plane.as_tile());
    assert!(why.starts_with("blood trap"), "{why}");
}

/// A plane with a place no tile was given to can't be read: its handle is 0, not an address.
#[test]
fn a_plane_without_its_tiles_traps() {
    let why = panicked(|| Strong::bare_plane(300, 1, 2).as_plane());
    assert!(why.starts_with("blood trap"), "{why}");
}

/// No copy leaves a tile, whatever length it is asked for.
#[test]
fn a_read_past_a_tile_traps() {
    let plane = TilePlane::filled(3, 2, 7u8).unwrap();
    plane.p_read_past_the_tile(6);
    for n in [7, 8, 4096] {
        let why = panicked(|| plane.p_read_past_the_tile(n));
        assert!(why.starts_with("blood trap"), "{why}");
    }
}

/// What is left of a handle let go of once too often: the head says so for as long as anyone keeps it, in Rust and in Blood, and
/// a second release is refused instead of freeing it again.
#[test]
fn a_stale_handle_is_found_out() {
    let weak = Strong::tile(b"gone").weak();
    // SAFETY: `weak` keeps the head for the whole test.
    let stale = unsafe { Strong::uncounted(&weak) };
    let why = panicked(|| stale.bytes().len());
    assert!(why.contains("not Tile"), "{why}");
    let why = panicked(|| stale.as_tile());
    assert!(why.starts_with("blood trap"), "{why}");
    let why = panicked(|| drop(stale));
    assert!(why.contains("released more often"), "{why}");
    assert!(!weak.alive() && weak.upgrade().is_none());
}
