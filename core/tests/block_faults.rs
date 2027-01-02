//! Phase 5: no block is left whatever goes wrong in a call (`core/src/block.rs`, "The nursery"). Each operation of the tile store
//! and of a raster that makes blocks is run with a trap at each thing it asks of its nursery, with each of its blocks refused, with
//! each of its Rust allocations refused, and with a cancel at each checkpoint; after each the live blocks are what they were, the
//! plane it read is whole, and the same call then succeeds. And what each holds, against the store it replaced.
//!
//! Its own process: it counts the live blocks of the whole process and has an allocator of its own.

#[path = "common/blocks_left.rs"]
mod blocks_left;
#[path = "common/full_stacks.rs"]
mod full_stacks;
#[allow(dead_code)]
#[path = "common/job_oracle.rs"]
mod job_oracle;
#[allow(dead_code)]
#[path = "common/layer_raster_oracle.rs"]
mod layer_raster_oracle;
#[allow(dead_code)]
#[path = "common/random_stacks.rs"]
mod random_stacks;
#[allow(dead_code)]
#[path = "common/tile_store_oracle.rs"]
mod tile_store_oracle;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};

use doctored_core::block::live;
use doctored_core::block::probe::{faulty, forget_keys, tile_of, PlaneProbe};
use doctored_core::blood::probe_setters::settled;
use doctored_core::doc::{BlendMode, DrDocument, LayerKind};
use doctored_core::doc_guide::GuideOrientation;
use doctored_core::doc_structure::Arrange;
use doctored_core::ffi_regional::dr_doc_render_region;
use doctored_core::gray_raster::GrayRaster;
use doctored_core::job_control::DrJobControl;
use doctored_core::layer_raster::LayerRaster;
use doctored_core::pixels::{GrayImage, Luma, Rgba, RgbaImage};
use doctored_core::raster::probe::RasterProbe;
use doctored_core::style::GlobalLight;
use doctored_core::tile_store::{Sample, TilePlane};
use job_oracle::{controlled, Job, JobContext};
use random_stacks::document;
use tile_store_oracle as oracle;

thread_local! {
    /// The allocation of this thread to refuse, counted down; 0 is none.
    static REFUSE: Cell<u64> = const { Cell::new(0) };
    /// The block's head to refuse, counted down the same way.
    static REFUSE_HEAD: Cell<u64> = const { Cell::new(0) };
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
        let left = REFUSE_HEAD.get();
        if left > 0 && (layout.size(), layout.align()) == (64, 64) {
            REFUSE_HEAD.set(left - 1);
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

/// Said, as a panic, by a raster's constructors, which refuse nothing.
const NO_HANDLE: &str = "could not allocate a raster's handle";

/// The same of a document's form (`doc_block`).
const NO_BLOCK: &str = "could not allocate a document's block";

/// What a styled layer's composite panics with when the picture of a plane is refused.
const NO_PICTURE: &str = "could not allocate a style's picture";

/// What an operation makes.
enum Made {
    Plane(TilePlane<[u8; 4]>),
    Layer(LayerRaster),
    Gray(GrayRaster),
}

impl Made {
    fn samples(&self) -> Vec<u8> {
        match self {
            Made::Plane(plane) => plane.to_contiguous(None).unwrap().into_flattened(),
            Made::Layer(raster) => raster.to_contiguous().unwrap().into_raw(),
            Made::Gray(raster) => raster.samples(),
        }
    }
    /// Whether it is a picture in one piece.
    fn is_whole(&self) -> bool {
        match self {
            Made::Plane(_) => false,
            Made::Layer(raster) => raster.p_tile_plane().is_none(),
            Made::Gray(raster) => raster.p_tile_plane().is_none(),
        }
    }
}

type Answer = Result<Option<Made>, String>;
type Run<'a> = Box<dyn Fn(Option<&DrJobControl>) -> Answer + Sync + 'a>;
type Operation<'a> = (&'a str, Run<'a>);

/// Live blocks and heads, the process's caches asked to forget theirs.
fn left() -> (i64, i64) {
    forget_keys();
    live()
}

/// `make`, whose own copies of a picture no test refuses: there is no answer but an abort.
fn unarmed<T>(make: impl FnOnce() -> T) -> T {
    let armed = REFUSE.replace(0);
    let made = make();
    REFUSE.set(armed);
    made
}

/// The rasters the raster operations read.
struct Rasters {
    layer: LayerRaster,
    whole: LayerRaster,
    gray: GrayRaster,
    whole_gray: GrayRaster,
    image: RgbaImage,
    other: RgbaImage,
    mask: GrayImage,
    other_mask: GrayImage,
}

impl Rasters {
    fn of(samples: &[[u8; 4]], others: &[[u8; 4]]) -> Self {
        let image = |of: &[[u8; 4]]| RgbaImage::from_raw(W, H, of.as_flattened().to_vec()).unwrap();
        let mask =
            |of: &[[u8; 4]]| GrayImage::from_raw(W, H, of.iter().map(|p| p[0]).collect()).unwrap();
        let (image, other) = (image(samples), image(others));
        let (mask, other_mask) = (mask(samples), mask(others));
        Rasters {
            layer: LayerRaster::unseeded(image.clone()),
            whole: LayerRaster::shared(Arc::new(image.clone())),
            gray: GrayRaster::new(mask.clone()),
            whole_gray: GrayRaster::shared(Arc::new(mask.clone())),
            image,
            other,
            mask,
            other_mask,
        }
    }

    fn are_as_they_were(&self) -> bool {
        self.layer.equals_image(&self.image)
            && self.whole.equals_image(&self.image)
            && self.gray.equals_image(&self.mask)
            && self.whole_gray.equals_image(&self.mask)
    }
}

/// Everything that makes a raster. One that hands its picture to the view cache says so in its name: the cache's own memory is
/// not to be refused.
fn raster_operations<'a>(
    plane: &'a TilePlane<[u8; 4]>,
    r: &'a Rasters,
    others: &'a [[u8; 4]],
) -> Vec<Operation<'a>> {
    const RECT: (u32, u32, u32, u32) = (100, 100, 400, 400);
    let gray: &[u8] = &r.other_mask.as_raw()[..160_000];
    let layer = |made: LayerRaster| Ok(Some(Made::Layer(made)));
    let mask = |made: GrayRaster| Ok(Some(Made::Gray(made)));
    vec![
        (
            "raster of a plane",
            Box::new(move |_| layer(LayerRaster::p_from_tile_plane(plane.clone()))),
        ),
        (
            "raster of a picture",
            Box::new(move |_| {
                let image = unarmed(|| Arc::new(r.mask.clone()));
                mask(GrayRaster::shared(image))
            }),
        ),
        (
            "raster again",
            Box::new(move |_| layer(r.layer.p_reidentified())),
        ),
        (
            "raster again, whole",
            Box::new(move |_| layer(r.whole.p_reidentified())),
        ),
        (
            "raster, unseeded",
            Box::new(move |_| layer(LayerRaster::unseeded(unarmed(|| r.image.clone())))),
        ),
        (
            "raster, seeded",
            Box::new(move |_| layer(LayerRaster::new(r.image.clone()))),
        ),
        (
            "raster filled",
            Box::new(move |_| layer(LayerRaster::p_filled(W, H, [1, 2, 3, 4]))),
        ),
        (
            "raster of a mask",
            Box::new(move |_| mask(GrayRaster::new(unarmed(|| r.mask.clone())))),
        ),
        (
            "raster of a flat mask",
            Box::new(move |_| {
                let image = unarmed(|| GrayImage::from_pixel(W, H, Luma([255])));
                mask(GrayRaster::new(image))
            }),
        ),
        (
            "raster rebuilt",
            Box::new(move |_| mask(r.gray.rebuilt(unarmed(|| r.other_mask.clone())))),
        ),
        (
            "raster rebuilt, seeded",
            Box::new(move |_| layer(r.layer.rebuilt(r.other.clone()))),
        ),
        (
            "raster with_rect",
            Box::new(move |c| {
                let made = r.layer.p_with_rect(RECT, &others[..160_000], c);
                made.map(|made| made.map(Made::Layer))
            }),
        ),
        (
            "raster with_rect, whole",
            Box::new(move |c| {
                let made = r.whole_gray.p_with_rect(RECT, gray, c);
                made.map(|made| made.map(Made::Gray))
            }),
        ),
        (
            "raster with_rect, whole, seeded",
            Box::new(move |c| {
                let made = r.whole.p_with_rect(RECT, &others[..160_000], c);
                made.map(|made| made.map(Made::Layer))
            }),
        ),
    ]
}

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
    let plane_of =
        |made: Result<Option<TilePlane<[u8; 4]>>, String>| made.map(|made| made.map(Made::Plane));
    vec![
        (
            "filled",
            Box::new(move |_| plane_of(TilePlane::filled(W, H, [1, 2, 3, 4]).map(Some))),
        ),
        (
            "uniform_from",
            Box::new(move |_| {
                thread_local!(static ALIKE: Vec<[u8; 4]> = vec![[9; 4]; (W * H) as usize]);
                ALIKE.with(|alike| plane_of(Ok(TilePlane::p_uniform_from(W, H, alike))))
            }),
        ),
        (
            "from_tiles",
            Box::new(move |_| {
                // The tiles are the plane's own, so the list of them is all that is made outside the call.
                let places = (0..9).map(|i| plane.tile(i % 3, i / 3).unwrap().clone());
                let tiles = unarmed(|| places.collect());
                plane_of(TilePlane::p_from_tiles(W, H, tiles).map(Some))
            }),
        ),
        (
            "from_contiguous",
            Box::new(move |c| plane_of(TilePlane::from_contiguous(W, H, samples, c).map(Some))),
        ),
        (
            "from_rows",
            Box::new(move |c| plane_of(TilePlane::p_from_rows(W, H, false, fill, c).map(Some))),
        ),
        (
            "from_rows, shared",
            Box::new(move |c| plane_of(TilePlane::p_from_rows(W, H, true, fill, c).map(Some))),
        ),
        (
            "with_rect",
            Box::new(move |c| plane_of(plane.with_rect(100, 100, 400, 400, &others[..160_000], c))),
        ),
        (
            "rebuilt_from",
            Box::new(move |c| plane_of(plane.rebuilt_from(others, c))),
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
        if !text.starts_with("blood trap")
            && text != "row"
            && ![NO_HANDLE, NO_BLOCK, NO_PICTURE].contains(&text)
        {
            eprintln!("{info}");
        }
    }));
}

/// Runs `check` over each operation, and that it leaves the live blocks as they were and what it read whole.
fn each(check: impl Fn(&str, &Run)) {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(left(), (0, 0), "blocks before the test");
    // The traps asked for here are no news, and a kept message would count as memory. The hook is the process's, so it is set
    // and put back inside the turn.
    quiet();
    let (samples, others) = (picture(3), picture(77));
    let plane = TilePlane::from_contiguous(W, H, &samples, None).unwrap();
    let rasters = Rasters::of(&samples, &others);
    let all = operations(&plane, &samples, &others)
        .into_iter()
        .chain(raster_operations(&plane, &rasters, &others));
    for (name, run) in all {
        // The oracle of what is left: the call once, whole, before and after.
        let before = left();
        let whole = run(None).unwrap().unwrap().samples();
        assert_eq!(left(), before, "{name}");
        check(name, &run);
        assert_eq!(left(), before, "{name}");
        assert!(plane.equals_contiguous(&samples), "{name}");
        assert!(rasters.are_as_they_were(), "{name}");
        assert!(run(None).unwrap().unwrap().samples() == whole, "{name}");
    }
    drop((plane, rasters));
    assert_eq!(left(), (0, 0));
    let _ = std::panic::take_hook();
}

/// How many things Blood asks of its nursery in a call, each of which can trap.
fn steps(name: &str, run: &Run) -> u64 {
    let before = left();
    let mut traps = 0;
    loop {
        let answer = catch_unwind(AssertUnwindSafe(|| {
            faulty(traps + 1, 0, || run(None).map(drop))
        }));
        assert_eq!(left(), before, "{name}: trap {}", traps + 1);
        let Err(payload) = answer else { return traps };
        let text = payload.downcast_ref::<String>().expect("a trap's text");
        assert!(text.starts_with("blood trap"), "{name}: {text}");
        traps += 1;
    }
}

#[test]
fn a_trap_at_any_step_leaves_no_block() {
    each(|name, run| {
        let traps = steps(name, run);
        // Nine tiles and an index are made or given by every one of them, or, by what only makes a raster, a raster and its child.
        let least = if name.contains("raster") { 2 } else { 10 };
        assert!(traps >= least, "{name}: {traps} steps");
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
        let at = steps(name, run).min(9);
        let trap = || {
            let call = || faulty(at, 0, || run(None).map(drop));
            assert!(catch_unwind(AssertUnwindSafe(call)).is_err(), "{name}")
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

/// What a call that was refused something came to: the store's sentence, or, for a raster's constructor, the picture kept whole
/// or, without even a handle, the panic. Whether it was refused at all.
fn refusal(name: &str, whole: &(Vec<u8>, bool), call: impl FnOnce() -> Answer) -> bool {
    match catch_unwind(AssertUnwindSafe(call)) {
        Err(payload) => {
            let text = payload.downcast_ref::<String>().cloned();
            let text = text.or(payload.downcast_ref::<&str>().map(|text| text.to_string()));
            assert_eq!(text.as_deref(), Some(NO_HANDLE), "{name}");
            assert!(name.contains("raster"), "{name}");
            true
        }
        Ok(Err(why)) => {
            // A contiguous mask is copied before it is written, and its copy has a sentence of its own.
            let copied =
                name.contains(", whole") && why == "could not allocate coverage plane storage";
            assert!(copied || why == MEMORY, "{name}: {why}");
            true
        }
        Ok(Ok(None)) => {
            assert_eq!(name, "uniform_from");
            true
        }
        Ok(Ok(Some(made))) => {
            assert!(made.samples() == whole.0, "{name}");
            made.is_whole() && !whole.1
        }
    }
}

fn whole(run: &Run) -> (Vec<u8>, bool) {
    let made = run(None).unwrap().unwrap();
    (made.samples(), made.is_whole())
}

#[test]
fn a_block_refused_anywhere_is_the_old_sentence() {
    each(|name, run| {
        let (before, whole) = (left(), whole(run));
        let mut refused = 0;
        for step in 1..=70 {
            // A step that is no `make` can't be refused, so the plan's place is counted in steps and some do nothing.
            let answer = refusal(name, &whole, || faulty(0, step, || run(None)));
            assert_eq!(left(), before, "{name}: refusal {step}");
            refused += i32::from(answer);
        }
        println!("{name}: {refused} blocks refused");
        let one = name == "from_tiles" || name.contains("raster");
        assert!(refused >= 2 || one && refused == 1, "{name}: {refused}");
    });
}

#[test]
fn an_allocation_refused_anywhere_is_the_old_sentence() {
    each(|name, run| {
        if name.contains(", seeded") {
            return;
        }
        let (before, whole) = (left(), whole(run));
        let (mut asked, mut refused) = (0, 0);
        loop {
            REFUSE.set(asked + 1);
            let mut unmet = 0;
            let answer = refusal(name, &whole, || {
                let answer = run(None);
                unmet = REFUSE.replace(0);
                answer
            });
            REFUSE.set(0);
            assert_eq!(left(), before, "{name}: allocation {}", asked + 1);
            if unmet > 0 {
                assert!(!answer, "{name}");
                break;
            }
            // A flat mask whose one plane is refused is tiled as any other, and what can't be rebuilt is tiled anew.
            let anew = ["raster of a flat mask", "raster rebuilt"].contains(&name);
            assert!(answer || anew, "{name}: {asked}");
            refused += i32::from(answer);
            asked += 1;
        }
        println!("{name}: {refused} of {asked} allocations refused");
        assert!(asked >= 3, "{name}: {asked}");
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
    let image = GrayImage::from_pixel(W, H, Luma([9]));
    for raster in [
        GrayRaster::new(image.clone()),
        GrayRaster::shared(Arc::new(image)),
    ] {
        REFUSE.set(1);
        assert_eq!(raster.read_rect(1, 1, 300, 300), None);
        assert_eq!(REFUSE.replace(1), 0);
        let why = raster.to_image().err().unwrap();
        assert_eq!(why, "could not allocate coverage plane storage");
        assert_eq!(REFUSE.get(), 0);
    }
    let raster = LayerRaster::p_filled(W, H, [1; 4]);
    REFUSE.set(1);
    let why = raster.to_contiguous().err().unwrap();
    assert_eq!(why, "could not allocate layer raster storage");
}

#[test]
fn a_cancel_at_any_checkpoint_leaves_no_block() {
    each(|name, run| {
        let before = left();
        let (_, control) = controlled(0, |c| run(Some(c)).map(drop));
        let polls = control.checkpoints();
        // A contiguous raster's write is polled for each row twice, so every few of those.
        for at in (1..=polls).step_by(1 + polls as usize / 60).chain([polls]) {
            if at == 0 {
                continue;
            }
            let (answer, _) = controlled(at, |c| run(Some(c)).map(drop));
            assert_eq!(left(), before, "{name}: cancelled at {at}");
            assert_eq!(answer.err().unwrap(), "operation cancelled", "{name}");
        }
        println!("{name}: {polls} checkpoints");
    });
}

/// A row that refuses or panics stops its plane where it is.
#[test]
fn a_row_that_stops_leaves_no_block() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(left(), (0, 0));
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
            assert_eq!(left(), (0, 0));
            assert!(
                catch_unwind(|| TilePlane::p_from_rows(W, H, share, rows(true), None)).is_err()
            );
            assert_eq!(left(), (0, 0));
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

/// A raster's block against an `Arc` of its identity and one of its alpha facts.
fn same_raster_memory() {
    use layer_raster_oracle::LayerRaster as Old;
    let (w, h) = (2000u32, 1300u32);
    let tiles = 48;
    let image = RgbaImage::from_raw(w, h, (0..w * h * 4).map(|i| (i >> 7) as u8).collect());
    let image = image.unwrap();
    let close = |what: &str, new: (i64, i64, usize), old: (i64, i64, usize)| {
        println!("raster {what}: {new:?} {old:?}");
        assert!((new.0 - old.0).abs() <= 24 * tiles + 256, "raster {what}");
        assert!(new.1 - old.1 <= 48 * tiles + 1024, "raster {what}");
        assert!(new.2 <= old.2.max(1024), "raster {what}");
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
        "unseeded",
        LayerRaster::unseeded(image.clone()),
        Old::unseeded(image.clone())
    );
    let (whole, old_whole) = both!(
        "shared",
        LayerRaster::shared(Arc::new(image.clone())),
        Old::shared(Arc::new(image.clone()))
    );
    both!("again", live.p_reidentified(), old.reidentified());
    both!(
        "copy",
        live.to_contiguous().unwrap(),
        old.to_contiguous().unwrap()
    );
    both!(
        "copy, whole",
        whole.to_contiguous().unwrap(),
        old_whole.to_contiguous().unwrap()
    );
    let over = vec![[9; 4]; 300 * 300];
    both!(
        "with_rect",
        live.with_rect(100, 100, 300, 300, &over).unwrap(),
        old.with_rect(100, 100, 300, 300, &over).unwrap()
    );
    both!(
        "read_rect, whole",
        whole.read_rect(100, 100, 300, 300),
        old_whole.read_rect(100, 100, 300, 300)
    );
}

#[test]
fn each_operation_holds_what_the_old_one_held() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    same_memory("gray8", 3u8);
    same_memory("rgba8", [1u8, 2, 3, 4]);
    same_memory("cmyka16", [1u16, 2, 3, 4, 5]);
    same_memory("rgba32f", [0.5f32; 4]);
    same_raster_memory();
}

/// The stacks a walk is stopped in: groups in groups, masks it derives, clip runs, adjustments and styles.
const STACKS: std::ops::Range<u64> = 70..94;

/// The walk of a stack makes its blocks in Rust, a rendered group's raster and a derived mask's, and keeps them for the unit they are of: with a trap at
/// each of them, with each refused and with a cancel at each checkpoint they go with it, and the same document then composites whole.
#[test]
fn a_stack_stopped_anywhere_leaves_no_block() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    quiet();
    let none = left();
    let (mut traps, mut cancels) = (0, 0);
    let all = random_stacks::GROUPS
        | random_stacks::MASKS
        | random_stacks::ADJUSTMENTS
        | random_stacks::STYLES;
    // And styles that go through a unit: knockouts, interior effects as a group, effects that repeat.
    let units = all | random_stacks::KNOCKOUTS | random_stacks::HEAVY;
    let stacks = STACKS.map(|seed| (seed, all));
    for (seed, what) in stacks.chain((94..110).map(|seed| (seed, units))) {
        let whole = document(seed, what).flattened().unwrap().into_raw();
        assert_eq!(left(), none, "document {seed}");
        for at in 1.. {
            // A document of its own each time, since it keeps the masks a walk derives.
            let doc = document(seed, what);
            let answer = catch_unwind(AssertUnwindSafe(|| faulty(at, 0, || doc.flattened())));
            let trapped = answer.is_err();
            assert!(
                doc.flattened().unwrap().into_raw() == whole,
                "document {seed}"
            );
            drop((answer, doc));
            assert_eq!(left(), none, "document {seed}: trap {at}");
            if !trapped {
                break;
            }
            traps += 1;
            // A block refused there instead: a picture is kept whole, a tile store's sentence said, or a raster's constructor panics.
            let doc = document(seed, what);
            let answer = catch_unwind(AssertUnwindSafe(|| faulty(0, at, || doc.flattened())));
            if let Ok(Ok(made)) = answer {
                assert!(made.into_raw() == whole, "document {seed}: refusal {at}");
            }
            drop(doc);
            assert_eq!(left(), none, "document {seed}: refusal {at}");
        }
        let run = |at: u64| {
            let doc = document(seed, what);
            let at_doc = doc.0 as usize;
            let (made, control) = controlled(at, |control| unsafe {
                let mut err = std::ptr::null_mut();
                let doc = at_doc as *const DrDocument;
                let made = doctored_core::ffi_doc::dr_doc_flattened(doc, 0, control, &mut err);
                doctored_core::ffi::dr_string_free(err);
                doctored_core::ffi::dr_image_free(made);
                !made.is_null()
            });
            (made, control.checkpoints())
        };
        let (made, all) = run(0);
        assert!(made, "document {seed}");
        for at in (1..=all).step_by(1 + all as usize / 150) {
            assert_eq!(run(at), (false, at), "document {seed}: cancel {at}");
            assert_eq!(left(), none, "document {seed}: cancel {at}");
            cancels += 1;
        }
    }
    let _ = std::panic::take_hook();
    println!("{traps} traps, {cancels} cancels");
    assert!(
        traps > 40 && cancels > 1000,
        "{traps} traps, {cancels} cancels"
    );
}

/// A region of `doc` by a divisor of 2, through the C function.
fn region(doc: &DrDocument, control: *const DrJobControl) -> Result<Vec<u8>, String> {
    let (most, mut err) = (u64::MAX, std::ptr::null_mut());
    let (w, h) = (doc.width, doc.height);
    unsafe {
        let made = dr_doc_render_region(doc, 0, 0, w, h, 2, most, control, &mut err);
        if made.is_null() {
            let why = std::ffi::CStr::from_ptr(err).to_string_lossy().into_owned();
            doctored_core::ffi::dr_string_free(err);
            return Err(why);
        }
        let count = doctored_core::ffi::dr_image_width(made) as usize
            * doctored_core::ffi::dr_image_height(made) as usize
            * 4;
        let px = doctored_core::ffi::dr_image_pixels_rgba(made);
        let px = std::slice::from_raw_parts(px, count).to_vec();
        doctored_core::ffi::dr_image_free(made);
        Ok(px)
    }
}

/// The same of a region: what it resolves before its walk makes blocks, and the walk is handed them by number.
#[test]
fn a_region_stopped_anywhere_leaves_no_block() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    quiet();
    let none = left();
    let (mut traps, mut cancels) = (0, 0);
    for seed in STACKS.start..STACKS.end + 40 {
        let what = random_stacks::GROUPS
            | random_stacks::MASKS
            | random_stacks::ADJUSTMENTS
            | random_stacks::STYLES
            | random_stacks::KNOCKOUTS;
        // A stack a region does not admit has nothing to stop.
        let Ok(whole) = region(&document(seed, what), std::ptr::null()) else {
            continue;
        };
        assert_eq!(left(), none, "document {seed}");
        for at in 1.. {
            let doc = document(seed, what);
            // Read before anything is to go wrong: under `--cfg two_forms` a first read makes blocks of its own.
            assert!(doc.width > 0);
            let answer = faulty(at, 0, || region(&doc, std::ptr::null()));
            assert!(
                region(&doc, std::ptr::null()).as_ref() == Ok(&whole),
                "document {seed}"
            );
            drop(doc);
            assert_eq!(left(), none, "document {seed}: trap {at}");
            if answer.is_ok() {
                break;
            }
            traps += 1;
            let doc = document(seed, what);
            assert!(doc.width > 0);
            if let Ok(made) = faulty(0, at, || region(&doc, std::ptr::null())) {
                assert!(made == whole, "document {seed}: refusal {at}");
            }
            drop(doc);
            assert_eq!(left(), none, "document {seed}: refusal {at}");
        }
        let run = |at: u64| {
            let doc = document(seed, what);
            let at_doc = doc.0 as usize;
            let (made, control) = controlled(at, |control| {
                region(unsafe { &*(at_doc as *const DrDocument) }, control)
            });
            (made, control.checkpoints())
        };
        let (made, all) = run(0);
        assert!(made.as_ref() == Ok(&whole), "document {seed}");
        for at in (1..=all).step_by(1 + all as usize / 60) {
            let stopped = (Err("operation cancelled".to_string()), at);
            assert_eq!(run(at), stopped, "document {seed}: cancel {at}");
            assert_eq!(left(), none, "document {seed}: cancel {at}");
            cancels += 1;
        }
    }
    let _ = std::panic::take_hook();
    println!("{traps} traps, {cancels} cancels");
    assert!(
        traps > 40 && cancels > 500,
        "{traps} traps, {cancels} cancels"
    );
}

type Form = fn(&DrDocument) -> DrDocument;

/// What makes blocks of a document: a seal, and the operations that are whole in Blood, on one that is sealed and one that is not.
const FORMS: [(&str, Form); 25] = [
    ("sealed", |d| d.p_through()),
    ("made again", |d| d.p_copied()),
    ("renamed", |d| d.with_layer_name(0, "another").unwrap()),
    ("opacity", |d| d.with_layer_opacity(0, 0.123).unwrap()),
    ("arranged", |d| {
        told(d, d.arrange_layer(top(d), Arrange::Back))
    }),
    ("moved", |d| told(d, d.move_layer_to(0, top(d), 0))),
    (GROUPED, |d| {
        told(d, d.group_layers(&[top(d)], "New").map(|made| made.0))
    }),
    ("ungrouped", |d| {
        let group = d.layers.iter().position(|l| l.kind == LayerKind::Group);
        told(d, group.and_then(|i| Some(d.ungroup_layer(i)?.0)))
    }),
    ("removed", |d| told(d, d.removing_layer(top(d)))),
    ("two removed", |d| told(d, d.remove_layers(&[0, top(d)]))),
    ("duplicated", |d| told(d, d.duplicating_layer(top(d)))),
    ("blended", |d| {
        told(d, d.with_layer_blend_mode(top(d), BlendMode::Exclusion))
    }),
    ("hidden", |d| {
        told(d, d.with_layer_visible(0, !d.layers[0].visible))
    }),
    ("clipped", |d| told(d, d.with_layer_clipped(0, true))),
    ("locked", |d| told(d, d.with_layer_locks(0, 5))),
    ("labelled", |d| told(d, d.with_layer_label(top(d), 7))),
    ("offset", |d| told(d, d.with_layer_offset(top(d), 31, -7))),
    ("moved together", |d| {
        told(d, d.move_layers(&[0, top(d)], 3, 4))
    }),
    ("linked", |d| told(d, d.link_layers(&[0, top(d)]))),
    ("a guide", |d| {
        let mut made = told(d, d.add_guide(GuideOrientation::Vertical, 0.1234));
        // Its id is the process's next.
        made.guides.iter_mut().for_each(|guide| guide.id %= 1);
        made
    }),
    ("the origin", |d| told(d, d.set_ruler_origin(0.5, 0.25))),
    ("samplers", |d| told(d, d.with_color_samplers(&[]))),
    ("the light", |d| {
        let (angle, altitude) = (12.5, 61.0);
        told(d, d.set_global_light(GlobalLight { angle, altitude }))
    }),
    ("the resolution", |d| {
        told(d, d.set_resolution(11.0, 12.0).unwrap())
    }),
    // Every source follows its layer, every warp and every table goes.
    ("settled", |d| {
        let mut moved = d.p_through();
        for layer in &mut moved.layers {
            (layer.offset.0, layer.offset.1) = (layer.offset.0 ^ 5, layer.offset.1 ^ 9);
        }
        settled(moved)
    }),
];

/// Its new group is made by a raster's constructor, which a nursery's plan stops too: what it says is then the refusal's.
const GROUPED: &str = "grouped";

fn top(d: &DrDocument) -> usize {
    d.layers.len() - 1
}

/// What an operation made of `d`, or `d` copied where it refuses, with what is new each time it is made, ids and a group's pixels and memos, the same.
fn told(d: &DrDocument, made: Option<DrDocument>) -> DrDocument {
    let mut made = made.unwrap_or_else(|| d.p_copied());
    for (i, layer) in (1..).zip(&mut made.layers) {
        if d.layer_index_by_id(layer.id).is_none() {
            layer.id = u64::MAX - i;
            if layer.kind == LayerKind::Group && layer.name == "New" {
                layer.pixels = d.layers[0].pixels.clone();
                layer.mask_properties = d.layers[0].mask_properties.clone();
            }
        }
    }
    made
}

/// With a trap at each thing a form asks of its nursery, with each of its blocks refused, Blood's and Rust's, no block is left, the document is
/// as it was, and the same call then makes what it does when nothing goes wrong.
#[test]
fn a_document_stopped_anywhere_leaves_no_block() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    quiet();
    let none = left();
    let (mut traps, mut refusals) = (0, 0);
    let what = random_stacks::GROUPS
        | random_stacks::MASKS
        | random_stacks::ADJUSTMENTS
        | random_stacks::STYLES
        | random_stacks::LINEAR;
    for seed in 0..40 {
        let full = full_stacks::full_document(seed, what);
        for (name, make) in FORMS {
            for sealed in [false, true] {
                let fresh = || {
                    let d = DrDocument::clone(&full);
                    drop(sealed.then(|| d.p_through()));
                    d
                };
                let whole = make(&fresh());
                // Read now, so that all its blocks are there to count (`--cfg two_forms`).
                assert!(!whole.layers.is_empty());
                let before = left();
                let stopped = |plan: &dyn Fn(&DrDocument) -> DrDocument, said: &str| {
                    let d = fresh();
                    let answer = catch_unwind(AssertUnwindSafe(|| plan(&d)));
                    REFUSE_HEAD.set(0);
                    assert_eq!(full.p_differs(&d), None, "{name} of {seed}");
                    let again = make(&d);
                    assert_eq!(whole.p_differs(&again), None, "{name} of {seed}");
                    drop(again);
                    drop(d);
                    let Err(payload) = answer else {
                        return false;
                    };
                    let text = payload.downcast_ref::<String>().map(String::as_str);
                    let text = text.or(payload.downcast_ref::<&str>().copied()).unwrap();
                    let inside = name == GROUPED && text.starts_with(NO_BLOCK);
                    assert!(inside || text.starts_with(said), "{name} of {seed}: {text}");
                    drop(payload);
                    assert_eq!(left(), before, "{name} of {seed}");
                    true
                };
                for at in 1.. {
                    if !stopped(&|d| faulty(at, 0, || make(d)), "blood trap") {
                        break;
                    }
                    traps += 1;
                    refusals += i32::from(stopped(&|d| faulty(0, at, || make(d)), NO_BLOCK));
                }
                for at in 1.. {
                    let refuse = |d: &DrDocument| {
                        REFUSE_HEAD.set(at);
                        make(d)
                    };
                    if !stopped(&refuse, NO_BLOCK) {
                        break;
                    }
                    refusals += 1;
                }
            }
        }
        drop(full);
        assert_eq!(left(), none, "document {seed}");
    }
    let _ = std::panic::take_hook();
    println!("{traps} traps, {refusals} refusals");
    assert!(traps > 30_000 && refusals > 20_000, "{traps}, {refusals}");
}

/// An operation draws an id for each new entry and none where it refuses before it has one, as the Rust did: the counter is the process's, and only
/// here does nobody else draw.
#[test]
fn a_refusal_draws_no_id() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let one = DrDocument::from_pixels(RgbaImage::from_pixel(4, 4, Rgba([1, 2, 3, 255])));
    let next = || one.duplicating_layer(0).unwrap().layers[1].id;
    let mut nest = one.duplicating_layer(0).unwrap();
    for _ in 0..10 {
        nest = nest.group_layers(&[0], "nest").unwrap().0;
        assert_eq!(nest.layers[1].id + 1, next());
    }
    let drawn = |d: &DrDocument, op: &dyn Fn(&DrDocument) -> bool| {
        let before = next();
        (op(d), next() - before - 1)
    };
    // Ten deep already; of two levels; past the end; and every move, whose entries are not new.
    for set in [&[0][..], &[1, 11], &[0, 1], &[12], &[]] {
        assert_eq!(
            drawn(&nest, &|d| d.group_layers(set, "x").is_some()),
            (false, 0)
        );
    }
    assert_eq!(
        drawn(&nest, &|d| d.group_layers(&[10, 11], "x").is_some()),
        (false, 0)
    );
    assert_eq!(
        drawn(&nest, &|d| d.group_layers(&[11], "x").is_some()),
        (true, 1)
    );
    assert_eq!(
        drawn(&nest, &|d| d.duplicating_layer(10).is_some()),
        (true, 11)
    );
    assert_eq!(
        drawn(&nest, &|d| d.duplicating_layer(12).is_some()),
        (false, 0)
    );
    assert_eq!(drawn(&nest, &|d| d.ungroup_layer(10).is_some()), (true, 0));
    assert_eq!(
        drawn(&nest, &|d| d.move_layer_to(11, 0, 0).is_some()),
        (true, 0)
    );
    let mut full = one.clone();
    for i in 1..1020 {
        let mut layer = one.layers[0].clone();
        layer.id = u64::MAX - i;
        full.layers.push(layer);
    }
    let group = full.group_layers(&[0, 1, 2], "three").unwrap().0;
    let fits = |d: &DrDocument| d.duplicating_layer(3).is_some();
    assert_eq!(drawn(&group, &fits), (false, 0));
    assert_eq!(
        drawn(&group.removing_layer(1000).unwrap(), &fits),
        (true, 4)
    );
    // A malformed stack is refused last, when the copy has its id.
    full.layers[0].depth = 1;
    assert_eq!(
        drawn(&full, &|d| d.duplicating_layer(5).is_some()),
        (false, 1)
    );
    assert_eq!(
        drawn(&full, &|d| d.group_layers(&[5], "x").is_some()),
        (false, 1)
    );
}

/// What the second form takes: for each layer its block, its name's and its memos', once for all the states of a document that share it, and a
/// place in each state's block.
#[test]
fn a_block_takes_little_for_a_layer() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let one = DrDocument::from_pixels(RgbaImage::from_pixel(8, 8, Rgba([1, 2, 3, 255])));
    let many = |n: usize| {
        let mut d = one.clone();
        for i in 1..n {
            let mut layer = one.layers[0].clone();
            (layer.id, layer.name) = (i as u64 + 1_000_000, format!("Layer {i}"));
            layer.mask_properties = doctored_core::doc_mask::MaskProperties::default();
            d.layers.push(layer);
        }
        d.clone()
    };
    for n in [1usize, 20, 500, 5000] {
        let d = many(n);
        let (clone, view, _, _) = held(|| d.clone());
        let (_, seal, most, _) = held(|| d.p_through());
        // Ten states of an undo history, each read as soon as it was made.
        let history = |rename: &dyn Fn(&DrDocument, String) -> DrDocument| {
            let mut states = vec![clone.clone()];
            let (_, kept, _, _) = held(|| {
                for k in 0..10 {
                    let next = rename(states.last().unwrap(), format!("state {k}"));
                    assert_eq!(next.layers.len(), n);
                    states.push(next);
                }
            });
            kept / 10
        };
        let blood = history(&|d, name| d.with_layer_name(0, &name).unwrap());
        let rust = history(&|d, name| {
            let mut next = d.clone();
            next.layers[0].name = name;
            next
        });
        let a = |bytes: i64| bytes / n as i64;
        println!(
            "{n} layers: a view {} a layer, its block {} (at most {} while it is made); a state {} with both forms, {} as it was",
            a(view), a(seal), a(most), a(blood), a(rust)
        );
        if n >= 500 {
            assert!(a(seal) <= 480, "{}", a(seal));
            assert!(blood * 100 <= rust * 112, "{blood} {rust}");
        }
    }
}
