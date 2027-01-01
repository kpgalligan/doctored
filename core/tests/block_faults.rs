//! Phase 5-1: no block is left whatever goes wrong in a call (`core/src/block.rs`, "The nursery"). Each of the tile store's
//! operations that makes blocks is run with a trap at each thing it asks of its nursery, with each of its blocks refused, with
//! each of its Rust allocations refused, and with a cancel at each checkpoint; after each the live blocks are what they were, the
//! plane it read is whole, and the same call then succeeds. And what each holds, against the store it replaced.
//!
//! Its own process: it counts the live blocks of the whole process and has an allocator of its own.

#[path = "common/blocks_left.rs"]
mod blocks_left;
#[allow(dead_code)]
#[path = "common/job_oracle.rs"]
mod job_oracle;
#[allow(dead_code)]
#[path = "common/tile_store_oracle.rs"]
mod tile_store_oracle;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

use doctored_core::block::live;
use doctored_core::block::probe::{faulty, tile_of, PlaneProbe};
use doctored_core::job_control::DrJobControl;
use doctored_core::tile_store::{Sample, TilePlane};
use job_oracle::{controlled, Job, JobContext};
use tile_store_oracle as oracle;

thread_local! {
    /// The allocation of this thread to refuse, counted down; 0 is none.
    static REFUSE: Cell<u64> = const { Cell::new(0) };
    /// What this thread holds, its most, and the largest single allocation.
    static HELD: Cell<(i64, i64, usize)> = const { Cell::new((0, 0, 0)) };
}

struct Counting;

// SAFETY: the system's allocator, with a count beside it and a NULL where a test asks for one.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let left = REFUSE.get();
        if left > 0 {
            REFUSE.set(left - 1);
            if left == 1 {
                return std::ptr::null_mut();
            }
        }
        let (held, most, largest) = HELD.get();
        let held = held + layout.size() as i64;
        HELD.set((held, most.max(held), largest.max(layout.size())));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        let (held, most, largest) = HELD.get();
        HELD.set((held - layout.size() as i64, most, largest));
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The tests count one process's blocks, so they take turns.
static TURN: Mutex<()> = Mutex::new(());

const W: u32 = 600;
const H: u32 = 530;
const MEMORY: &str = "could not allocate tile storage";

type Operation<'a> = (
    &'a str,
    Box<dyn Fn(Option<&DrJobControl>) -> Result<Option<TilePlane<[u8; 4]>>, String> + Sync + 'a>,
);

/// Everything that makes blocks, over one plane, its samples and others that differ from them in most tiles.
fn operations<'a>(
    plane: &'a TilePlane<[u8; 4]>,
    samples: &'a [[u8; 4]],
    others: &'a [[u8; 4]],
) -> Vec<Operation<'a>> {
    let fill = move |y: u32, row: &mut [[u8; 4]]| {
        let at = (y * W) as usize;
        row.copy_from_slice(&samples[at..at + W as usize]);
        Ok(())
    };
    vec![
        (
            "filled",
            Box::new(|_| TilePlane::filled(W, H, [1, 2, 3, 4]).map(Some)),
        ),
        (
            "uniform_from",
            Box::new(|_| {
                thread_local!(static ALIKE: Vec<[u8; 4]> = vec![[9; 4]; (W * H) as usize]);
                ALIKE.with(|alike| Ok(TilePlane::p_uniform_from(W, H, alike)))
            }),
        ),
        (
            "from_tiles",
            Box::new(|_| {
                // The tiles are the plane's own, so the list of them is all that is made outside the call.
                let places = (0..9).map(|i| plane.tile(i % 3, i / 3).unwrap().clone());
                let armed = REFUSE.replace(0);
                let tiles = places.collect();
                REFUSE.set(armed);
                TilePlane::p_from_tiles(W, H, tiles).map(Some)
            }),
        ),
        (
            "from_contiguous",
            Box::new(move |c| TilePlane::from_contiguous(W, H, samples, c).map(Some)),
        ),
        (
            "from_rows",
            Box::new(move |c| TilePlane::p_from_rows(W, H, false, fill, c).map(Some)),
        ),
        (
            "from_rows, shared",
            Box::new(move |c| TilePlane::p_from_rows(W, H, true, fill, c).map(Some)),
        ),
        (
            "with_rect",
            Box::new(move |c| plane.with_rect(100, 100, 400, 400, &others[..160_000], c)),
        ),
        (
            "rebuilt_from",
            Box::new(move |c| plane.rebuilt_from(others, c)),
        ),
    ]
}

/// Samples with four tiles of one value, so that `from_rows` shares, and the rest mixed.
fn picture(seed: u32) -> Vec<[u8; 4]> {
    (0..W * H)
        .map(|i| match (i % W) / 256 {
            0 => [seed as u8; 4],
            _ => (i.wrapping_mul(2_654_435_761) ^ seed).to_le_bytes(),
        })
        .collect()
}

/// Says nothing of the traps and the row's panic that are asked for here.
fn quiet() {
    std::panic::set_hook(Box::new(|info| {
        let text = info.payload_as_str().unwrap_or_default();
        if !text.starts_with("blood trap") && text != "row" {
            eprintln!("{info}");
        }
    }));
}

/// Runs `check` over each operation, and that it leaves the live blocks as they were and the plane whole.
fn each(
    check: impl Fn(
        &str,
        &(dyn Fn(Option<&DrJobControl>) -> Result<Option<TilePlane<[u8; 4]>>, String> + Sync),
    ),
) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(live(), (0, 0), "blocks before the test");
    // The traps asked for here are no news, and a kept message would count as memory. The hook is the process's, so it is set
    // and put back inside the turn.
    quiet();
    let (samples, others) = (picture(3), picture(77));
    let plane = TilePlane::from_contiguous(W, H, &samples, None).unwrap();
    for (name, run) in operations(&plane, &samples, &others) {
        // The oracle of what is left: the call once, whole, before and after.
        let before = live();
        let whole = run(None).unwrap().unwrap().to_contiguous(None).unwrap();
        assert_eq!(live(), before, "{name}");
        check(name, &run);
        assert_eq!(live(), before, "{name}");
        assert!(plane.equals_contiguous(&samples), "{name}");
        assert!(
            run(None).unwrap().unwrap().equals_contiguous(&whole),
            "{name}"
        );
    }
    drop(plane);
    assert_eq!(live(), (0, 0));
    let _ = std::panic::take_hook();
}

#[test]
fn a_trap_at_any_step_leaves_no_block() {
    each(|name, run| {
        let before = live();
        let mut traps = 0;
        loop {
            let answer = catch_unwind(AssertUnwindSafe(|| {
                faulty(traps + 1, 0, || run(None).map(drop))
            }));
            assert_eq!(live(), before, "{name}: trap {}", traps + 1);
            let Err(payload) = answer else { break };
            let text = payload.downcast_ref::<String>().expect("a trap's text");
            assert!(text.starts_with("blood trap"), "{name}: {text}");
            traps += 1;
        }
        // Nine tiles and an index are made or given by every one of them.
        assert!(traps >= 10, "{name}: {traps} steps");
        println!("{name}: {traps} traps");
    });
}

/// A trap keeps what Blood itself allocated in the call (anomalyco/blood#950): no block, so a few small lists at most.
#[test]
fn a_trap_keeps_only_small_lists_of_bloods_own() {
    #[repr(C)]
    #[derive(Default)]
    struct Statistics {
        blocks_in_use: u32,
        size_in_use: usize,
        max_size_in_use: usize,
        size_allocated: usize,
    }
    extern "C" {
        fn malloc_zone_statistics(zone: *mut u8, out: *mut Statistics);
    }
    let heap = || {
        let mut found = Statistics::default();
        // SAFETY: NULL is every zone, and the struct is the system's `malloc_statistics_t`.
        unsafe { malloc_zone_statistics(std::ptr::null_mut(), &mut found) };
        found.size_in_use as i64
    };
    const ROUNDS: i64 = 200;
    each(|name, run| {
        // Half-way through a call, where it holds the most.
        let trap = || {
            assert!(
                catch_unwind(AssertUnwindSafe(|| faulty(9, 0, || run(None).map(drop)))).is_err()
            )
        };
        trap();
        let before = heap();
        for _ in 0..ROUNDS {
            trap();
        }
        let kept = (heap() - before) / ROUNDS;
        println!("{name}: {kept} bytes a trap");
        assert!(kept < 2048, "{name}: {kept} bytes a trap");
    });
}

#[test]
fn a_block_refused_anywhere_is_the_old_sentence() {
    each(|name, run| {
        let before = live();
        let mut refused = 0;
        for step in 1.. {
            // A step that is no `make` can't be refused, so the plan's place is counted in steps and some do nothing.
            let answer = faulty(0, step, || run(None).map(|made| made.is_some()));
            assert_eq!(live(), before, "{name}: refusal {step}");
            match answer {
                Err(why) => assert_eq!(why, MEMORY, "{name}"),
                Ok(false) => assert_eq!(name, "uniform_from"),
                Ok(true) if step > 60 => break,
                Ok(true) => continue,
            }
            refused += 1;
        }
        println!("{name}: {refused} blocks refused");
        assert!(
            refused >= 2 || name == "from_tiles" && refused == 1,
            "{name}: {refused}"
        );
    });
}

#[test]
fn an_allocation_refused_anywhere_is_the_old_sentence() {
    each(|name, run| {
        let before = live();
        let mut refused = 0;
        loop {
            REFUSE.set(refused + 1);
            let answer = run(None).map(|made| made.is_some());
            let left = REFUSE.replace(0);
            assert_eq!(live(), before, "{name}: allocation {}", refused + 1);
            if left > 0 {
                assert_eq!(answer, Ok(true), "{name}");
                break;
            }
            match answer {
                Err(why) => assert_eq!(why, MEMORY, "{name}"),
                Ok(made) => assert!(
                    name == "uniform_from" && !made,
                    "{name}: allocation {}",
                    refused + 1
                ),
            }
            refused += 1;
        }
        println!("{name}: {refused} allocations refused");
        assert!(refused >= 3, "{name}: {refused}");
    });
}

/// The reads that make room in Rust say so when there is none: a rect is none, a whole plane the sentence.
#[test]
fn a_refused_read_is_as_it_was() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let plane = TilePlane::filled(W, H, 5u16).unwrap();
    REFUSE.set(1);
    assert_eq!(plane.read_rect(1, 1, 300, 300), None);
    assert_eq!(REFUSE.get(), 0);
    REFUSE.set(1);
    assert_eq!(plane.to_contiguous(None).err().unwrap(), MEMORY);
    assert_eq!(REFUSE.get(), 0);
}

#[test]
fn a_cancel_at_any_checkpoint_leaves_no_block() {
    each(|name, run| {
        let before = live();
        let (_, control) = controlled(0, |c| run(Some(c)).map(drop));
        let polls = control.checkpoints();
        for at in 1..=polls {
            let (answer, _) = controlled(at, |c| run(Some(c)).map(drop));
            assert_eq!(live(), before, "{name}: cancelled at {at}");
            assert_eq!(answer.err().unwrap(), "operation cancelled", "{name}");
        }
        println!("{name}: {polls} checkpoints");
    });
}

/// A row that refuses or panics stops its plane where it is.
#[test]
fn a_row_that_stops_leaves_no_block() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(live(), (0, 0));
    quiet();
    for at in [0, 255, 256, 529] {
        for share in [false, true] {
            let rows = |panics: bool| {
                move |y: u32, row: &mut [u8]| {
                    row.fill(1);
                    assert!(y != at || !panics, "row");
                    if y == at {
                        Err("no such row".into())
                    } else {
                        Ok(())
                    }
                }
            };
            let refused = TilePlane::p_from_rows(W, H, share, rows(false), None);
            assert_eq!(refused.err().unwrap(), "no such row");
            assert_eq!(live(), (0, 0));
            assert!(
                catch_unwind(|| TilePlane::p_from_rows(W, H, share, rows(true), None)).is_err()
            );
            assert_eq!(live(), (0, 0));
        }
    }
    let _ = std::panic::take_hook();
}

/// What a call leaves held, its most while it ran and its largest allocation, in this thread's Rust memory.
fn held<T>(call: impl FnOnce() -> T) -> (T, i64, i64, usize) {
    let start = HELD.get().0;
    HELD.set((start, start, 0));
    let out = call();
    let (now, most, largest) = HELD.get();
    (out, now - start, most - start, largest)
}

fn same_memory<S: Sample>(name: &str, value: S) {
    let (w, h) = (2000u32, 1300u32);
    let tiles = i64::from(w.div_ceil(256) * h.div_ceil(256));
    let samples = vec![value; (w * h) as usize];
    let job = Job::default();
    let none = JobContext::new(&job);
    let fill = |_: u32, row: &mut [S]| {
        row.fill(value);
        Ok(())
    };
    // A head is 64 bytes where an `Arc`'s and a tile's facts were 40, and the nursery's list is 8 a block, doubled as it grows.
    let close = |what: &str, new: (i64, i64, usize), old: (i64, i64, usize)| {
        println!(
            "{name} {what}: left {} {}, most {} {}, largest {} {}",
            new.0, old.0, new.1, old.1, new.2, old.2
        );
        assert!((new.0 - old.0).abs() <= 24 * tiles + 128, "{name} {what}");
        assert!(new.1 - old.1 <= 48 * tiles + 1024, "{name} {what}");
        assert!(new.2 <= old.2.max(2 * 8 * tiles as usize), "{name} {what}");
    };
    macro_rules! both {
        ($what:literal, $live:expr, $old:expr) => {{
            let (live, a, b, c) = held(|| $live);
            let (old, d, e, f) = held(|| $old);
            close($what, (a, b, c), (d, e, f));
            (live, old)
        }};
    }
    let (live, old) = both!(
        "from_contiguous",
        TilePlane::from_contiguous(w, h, &samples, None).unwrap(),
        oracle::TilePlane::from_contiguous_with_job(w, h, &samples, none).unwrap()
    );
    assert_eq!(
        held(|| tile_of(256, 256, live.tile(0, 0).unwrap().samples())).3,
        65_536 * size_of::<S>()
    );
    both!(
        "from_rows, shared",
        TilePlane::p_from_rows(w, h, true, fill, None).unwrap(),
        oracle::TilePlane::from_rows_shared_with_job(w, h, fill, none).unwrap()
    );
    both!(
        "from_rows",
        TilePlane::p_from_rows(w, h, false, fill, None).unwrap(),
        oracle::TilePlane::from_rows_with_job(w, h, fill, none).unwrap()
    );
    both!(
        "filled",
        TilePlane::filled(w, h, value).unwrap(),
        oracle::TilePlane::filled(w, h, value).unwrap()
    );
    both!(
        "to_contiguous",
        live.to_contiguous(None).unwrap(),
        old.to_contiguous_with_job(none).unwrap()
    );
    let other = vec![S::default(); 300 * 300];
    both!(
        "with_rect",
        live.with_rect(100, 100, 300, 300, &other, None)
            .unwrap()
            .unwrap(),
        old.with_rect_with_job(100, 100, 300, 300, &other, none)
            .unwrap()
            .unwrap()
    );
    both!(
        "read_rect",
        live.read_rect(100, 100, 300, 300).unwrap(),
        old.read_rect_with_job(100, 100, 300, 300, none)
            .unwrap()
            .unwrap()
    );
}

#[test]
fn each_operation_holds_what_the_old_one_held() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    same_memory("gray8", 3u8);
    same_memory("rgba8", [1u8, 2, 3, 4]);
    same_memory("cmyka16", [1u16, 2, 3, 4, 5]);
    same_memory("rgba32f", [0.5f32; 4]);
}
