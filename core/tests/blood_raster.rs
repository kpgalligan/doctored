//! Phase 5-2: `LayerRaster` and `GrayRaster` over counted blocks (`core/src/raster.rs`, `blood/raster.blood`) against the ones
//! they replaced (`common/{layer,gray}_raster_oracle.rs`): tiled and contiguous, buffers longer than their picture, every size's
//! edges, every writer and comparison over whole histories, each cancel, what is recorded, and what is shared. What a raster's
//! block holds, its keys and its alpha facts are `blood_raster_blocks.rs`'s.

use crate::gray_raster_oracle::GrayRaster as OldGray;
use crate::job_oracle::{controlled, Job, JobContext};
use crate::layer_raster_oracle::{Inventory, LayerRaster as OldLayer};
use crate::tile_store_oracle::TilePlane as OldPlane;
use doctored_core::gray_raster::GrayRaster;
use doctored_core::job_control::DrJobControl;
use doctored_core::layer_raster::LayerRaster;
use doctored_core::pixels::Buffer;
use doctored_core::raster::probe::{Figures, RasterProbe, Rect};
use doctored_core::raster::Raster;
use doctored_core::tile_store::{Sample, TilePlane};
use std::sync::Arc;

pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// Below `n`.
    pub fn to(&mut self, n: u32) -> u32 {
        (self.next() >> 20) as u32 % n
    }
}

/// The old raster's calls, one trait for both kinds; `N` is a sample's bytes.
trait Old<S: Sample, const N: usize>: Clone {
    fn new(image: Buffer<u8, N>) -> Self;
    fn shared(image: Arc<Buffer<u8, N>>) -> Self;
    fn from_plane(plane: OldPlane<S>) -> Self;
    fn rebuilt(&self, image: Buffer<u8, N>) -> Self;
    fn reidentified(&self) -> Self;
    fn with_rect(&self, r: Rect, samples: &[S], job: JobContext) -> Result<Option<Self>, String>;
    fn read_rect(&self, r: Rect, job: JobContext) -> Result<Option<Vec<S>>, String>;
    fn copy(&self, job: JobContext) -> Result<Buffer<u8, N>, String>;
    fn dimensions(&self) -> (u32, u32);
    fn byte_len(&self) -> u64;
    fn same_bytes(&self, other: &Self) -> bool;
    fn equals_image(&self, image: &Buffer<u8, N>) -> bool;
    fn shared_tile_count(&self, other: &Self) -> usize;
    fn ptr_eq(a: &Self, b: &Self) -> bool;
    fn sample_at(&self, x: u32, y: u32) -> Option<S>;
    fn segments(&self, y: u32, x0: u32, x1: u32) -> Vec<(u32, Vec<S>)>;
    fn runs(&self) -> Vec<&[S]>;
    fn plane(&self) -> Option<&OldPlane<S>>;
    fn record(&self, inventory: &mut Inventory);
}

macro_rules! old {
    ($raster:ty, $sample:ty, $n:literal, $copy:ident, $read:expr) => {
        impl Old<$sample, $n> for $raster {
            fn new(image: Buffer<u8, $n>) -> Self {
                Self::new(image)
            }
            fn shared(image: Arc<Buffer<u8, $n>>) -> Self {
                Self::shared(image)
            }
            fn from_plane(plane: OldPlane<$sample>) -> Self {
                Self::from_tile_plane(plane)
            }
            fn rebuilt(&self, image: Buffer<u8, $n>) -> Self {
                self.rebuilt(image)
            }
            fn reidentified(&self) -> Self {
                self.reidentified()
            }
            fn with_rect(
                &self,
                (x, y, w, h): Rect,
                samples: &[$sample],
                job: JobContext,
            ) -> Result<Option<Self>, String> {
                self.with_rect_with_job(x, y, w, h, samples, job)
            }
            fn read_rect(&self, r: Rect, job: JobContext) -> Result<Option<Vec<$sample>>, String> {
                #[allow(clippy::redundant_closure_call)]
                $read(self, r, job)
            }
            fn copy(&self, job: JobContext) -> Result<Buffer<u8, $n>, String> {
                self.$copy(job)
            }
            fn dimensions(&self) -> (u32, u32) {
                assert_eq!((self.width(), self.height()), self.dimensions());
                self.dimensions()
            }
            fn byte_len(&self) -> u64 {
                self.byte_len()
            }
            fn same_bytes(&self, other: &Self) -> bool {
                self.same_bytes(other)
            }
            fn equals_image(&self, image: &Buffer<u8, $n>) -> bool {
                self.equals_image(image)
            }
            fn shared_tile_count(&self, other: &Self) -> usize {
                self.shared_tile_count(other)
            }
            fn ptr_eq(a: &Self, b: &Self) -> bool {
                Self::ptr_eq(a, b)
            }
            fn sample_at(&self, x: u32, y: u32) -> Option<$sample> {
                self.sample_at(x, y)
            }
            fn segments(&self, y: u32, x0: u32, x1: u32) -> Vec<(u32, Vec<$sample>)> {
                let runs = self.row_segments(y, x0, x1);
                runs.map(|(x, run)| (x, run.to_vec())).collect()
            }
            fn runs(&self) -> Vec<&[$sample]> {
                self.runs().collect()
            }
            fn plane(&self) -> Option<&OldPlane<$sample>> {
                self.tile_plane()
            }
            fn record(&self, inventory: &mut Inventory) {
                self.record_resources(inventory, "pixels", false);
            }
        }
    };
}
old!(
    OldLayer,
    [u8; 4],
    4,
    to_contiguous_with_job,
    |raster: &OldLayer, (x, y, w, h): Rect, job| raster.read_rect_with_job(x, y, w, h, job)
);
// A coverage plane's rects were never polled.
old!(
    OldGray,
    u8,
    1,
    to_image_with_job,
    |raster: &OldGray, (x, y, w, h): Rect, _| Ok(raster.read_rect(x, y, w, h))
);

struct Pair<S: Sample, const N: usize, O> {
    live: Raster<S, N>,
    old: O,
}

/// Which of a list are the same, whatever they are.
fn pattern(addresses: &[usize]) -> Vec<usize> {
    let first = |a: &usize| addresses.iter().position(|b| a == b).unwrap();
    addresses.iter().map(first).collect()
}

/// One raster in both: what it is, holds and lends.
fn same_raster<S: Sample + PartialEq + std::fmt::Debug, const N: usize, O: Old<S, N>>(
    Pair { live, old }: &Pair<S, N, O>,
    rng: &mut Rng,
    case: &str,
) {
    let (w, h) = old.dimensions();
    assert_eq!(live.dimensions(), (w, h), "{case}");
    assert_eq!((live.width(), live.height()), (w, h), "{case}");
    assert_eq!(live.byte_len(), old.byte_len(), "{case}");
    assert_eq!(
        live.p_tile_plane().is_some(),
        old.plane().is_some(),
        "{case}: form"
    );
    assert!(live.runs().eq(old.runs()), "{case}: runs");
    for _ in 0..12 {
        let (y, x0, x1) = (rng.to(h + 2), rng.to(w + 2), rng.to(w + 300));
        let live_runs = live.row_segments(y, x0, x1);
        let got: Vec<_> = live_runs.map(|(x, run)| (x, run.to_vec())).collect();
        assert_eq!(got, old.segments(y, x0, x1), "{case}: row {y}, {x0}..{x1}");
        assert_eq!(
            live.sample_at(x0, y),
            old.sample_at(x0, y),
            "{case}: {x0}, {y}"
        );
        let rect = (x0, y, rng.to(w + 2), rng.to(h + 2));
        let job = Job::default();
        let want = old.read_rect(rect, JobContext::new(&job));
        assert_eq!(live.p_read_rect(rect, None), want, "{case}: {rect:?}");
        let (x, y, w, h) = rect;
        assert_eq!(
            live.read_rect(x, y, w, h),
            want.unwrap(),
            "{case}: {rect:?}"
        );
    }
}

/// A whole history in both: each raster, what its rasters share, and what one report of them all says.
fn same_history<S: Sample + PartialEq + std::fmt::Debug, const N: usize, O: Old<S, N>>(
    history: &[Pair<S, N, O>],
    case: &str,
) {
    let (mut live, mut old) = (Vec::new(), Vec::new());
    for pair in history {
        if let (Some(a), Some(b)) = (pair.live.p_tile_plane(), pair.old.plane()) {
            for ty in 0..a.rows() {
                for tx in 0..a.columns() {
                    live.push(a.tile(tx, ty).unwrap().samples().as_ptr() as usize);
                    old.push(b.tile(tx, ty).unwrap().samples().as_ptr() as usize);
                }
            }
        }
        for other in history {
            let (a, b) = (&pair.live, &other.live);
            let (c, d) = (&pair.old, &other.old);
            assert_eq!(Raster::ptr_eq(a, b), O::ptr_eq(c, d), "{case}: identity");
            let named = a.p_storage_identity() == b.p_storage_identity();
            assert_eq!(named, O::ptr_eq(c, d), "{case}: storage identity");
            assert_eq!(a.same_bytes(b), c.same_bytes(d), "{case}: bytes");
            let (count, want) = (a.shared_tile_count(b), c.shared_tile_count(d));
            assert_eq!(count, want, "{case}: shared tiles");
        }
    }
    assert_eq!(pattern(&live), pattern(&old), "{case}: sharing");
    let all: Vec<_> = history.iter().map(|pair| &pair.live).collect();
    let figures: Figures = Raster::p_figures(&all, "pixels", false);
    let mut inventory = Inventory::default();
    for pair in history {
        pair.old.record(&mut inventory);
    }
    assert_eq!(figures, inventory.figures(), "{case}: figures");
}

/// The tile edges and what lies beside them, both ways, and nothing at all.
const SIZES: [(u32, u32); 19] = [
    (0, 0),
    (0, 7),
    (5, 0),
    (1, 1),
    (1, 300),
    (300, 1),
    (255, 255),
    (256, 256),
    (257, 255),
    (255, 257),
    (256, 1),
    (1, 256),
    (257, 257),
    (512, 300),
    (511, 513),
    (513, 512),
    (600, 530),
    (1100, 3),
    (2, 1300),
];

/// Pictures of every sort a constructor tells apart: one value, one value but for the last sample, tiles of one value, noise,
/// and each again in a buffer longer than it.
fn pictures<const N: usize>(w: u32, h: u32, rng: &mut Rng) -> Vec<(String, Buffer<u8, N>)> {
    let samples = (w * h) as usize;
    let one = rng.next().to_le_bytes();
    let flat: Vec<u8> = (0..samples * N).map(|i| one[i % N]).collect();
    let mut nearly = flat.clone();
    if let Some(last) = nearly.last_mut() {
        *last ^= 1;
    }
    let tiles: Vec<u8> = (0..samples * N)
        .map(|i| ((i / N) as u32 % w / 256) as u8)
        .collect();
    let noise: Vec<u8> = (0..samples * N).map(|_| rng.next() as u8).collect();
    let mut out = Vec::new();
    for (name, data) in [
        ("flat", flat),
        ("nearly", nearly),
        ("tiles", tiles),
        ("noise", noise),
    ] {
        for longer in [0, 1, N, 1000] {
            let mut data = data.clone();
            data.extend((0..longer).map(|i| i as u8 ^ 0x5A));
            let image = Buffer::from_raw(w, h, data).unwrap();
            out.push((format!("{w}x{h} {name}, {longer} over"), image));
        }
    }
    out
}

fn plane_of<S: Sample, const N: usize>(image: &Buffer<u8, N>) -> Vec<S> {
    let bytes = &image.as_raw()[..(image.width() * image.height()) as usize * N];
    let mut out = vec![S::default(); bytes.len() / N];
    for (to, from) in out.iter_mut().zip(bytes.as_chunks::<N>().0) {
        // SAFETY: `S` is the `N` bytes, `u8` or `[u8; 4]`.
        *to = unsafe { std::ptr::read(from.as_ptr().cast::<S>()) };
    }
    out
}

fn copies<S: Sample, const N: usize, O: Old<S, N>>(pair: &Pair<S, N, O>, case: &str)
where
    Raster<S, N>: RasterProbe<S, N>,
{
    let job = Job::default();
    let want = pair.old.copy(JobContext::new(&job)).unwrap();
    let live = &pair.live;
    let (got, control) = controlled(0, |c| live.p_copy(Some(c)).unwrap());
    assert_eq!(
        control.checkpoints(),
        job.seen.get(),
        "{case}: a copy's polls"
    );
    assert_eq!(got.dimensions(), want.dimensions(), "{case}");
    assert_eq!(
        got.as_raw(),
        want.as_raw(),
        "{case}: a copy, its length too"
    );
    assert!(pair.live.equals_image(&want) && pair.old.equals_image(&want));
}

fn makers<S: Sample + PartialEq + std::fmt::Debug, const N: usize, O: Old<S, N>>(seed: u64)
where
    Raster<S, N>: RasterProbe<S, N>,
{
    let mut rng = Rng(seed);
    for (w, h) in SIZES {
        for (case, image) in pictures::<N>(w, h, &mut rng) {
            let adopted = Arc::new(image.clone());
            let mut history = vec![
                Pair {
                    live: Raster::<S, N>::p_new(image.clone()),
                    old: O::new(image.clone()),
                },
                Pair {
                    live: Raster::shared(adopted.clone()),
                    old: O::shared(adopted.clone()),
                },
                Pair {
                    live: Raster::shared(adopted.clone()),
                    old: O::shared(adopted),
                },
            ];
            if w > 0 && h > 0 {
                let (samples, job) = (plane_of::<S, N>(&image), Job::default());
                let job = JobContext::new(&job);
                let old = OldPlane::from_contiguous_with_job(w, h, &samples, job);
                history.push(Pair {
                    live: Raster::p_from_tile_plane(
                        TilePlane::from_contiguous(w, h, &samples, None).unwrap(),
                    ),
                    old: O::from_plane(old.unwrap()),
                });
            }
            for k in 0..history.len() {
                let pair = &history[k];
                let (live, old) = (pair.live.p_reidentified(), pair.old.reidentified());
                history.push(Pair { live, old });
                let (live, old) = (history[k].live.clone(), history[k].old.clone());
                history.push(Pair { live, old });
            }
            for pair in &history {
                same_raster(pair, &mut rng, &case);
                copies(pair, &case);
            }
            same_history(&history, &case);
        }
    }
}

#[test]
fn every_maker_answers_as_the_old_layer_raster() {
    makers::<[u8; 4], 4, OldLayer>(0x1234_5678_9ABC);
}

#[test]
fn every_maker_answers_as_the_old_gray_raster() {
    makers::<u8, 1, OldGray>(0x9876_5432_1DEF);
}

/// The two that only a layer's raster has: no view kept, and one value everywhere.
#[test]
fn unseeded_and_filled_rasters_are_the_old_ones() {
    let mut rng = Rng(77);
    for (w, h) in SIZES {
        for (case, image) in pictures::<4>(w, h, &mut rng) {
            let pair = Pair {
                live: LayerRaster::unseeded(image.clone()),
                old: OldLayer::unseeded(image.clone()),
            };
            same_raster(&pair, &mut rng, &case);
            same_history(&[pair], &case);
        }
        let value = (rng.next() as u32).to_le_bytes();
        let pair = Pair {
            live: LayerRaster::p_filled(w, h, value),
            old: OldLayer::filled(w, h, value),
        };
        same_raster(&pair, &mut rng, "filled");
        copies(&pair, "filled");
        same_history(&[pair], "filled");
    }
}

/// A rect, mostly inside a picture of `w` x `h` and now and then past its edge, or as large as a number holds.
fn rect(rng: &mut Rng, w: u32, h: u32) -> Rect {
    match rng.to(12) {
        0 => (0, 0, w, h),
        1 => (rng.to(w + 2), rng.to(h + 2), rng.to(w + 2), rng.to(h + 2)),
        2 => (u32::MAX, rng.to(h + 1), 1, 1),
        3 => (rng.to(w + 1), rng.to(h + 1), 0, rng.to(3)),
        _ if w == 0 || h == 0 => (0, 0, 1, 1),
        _ => {
            let (x, y) = (rng.to(w), rng.to(h));
            (x, y, 1 + rng.to(w - x), 1 + rng.to(h - y))
        }
    }
}

/// Both writers under a job, whole and cancelled at each checkpoint; the two new rasters, if there are any.
fn written<S: Sample, const N: usize, O: Old<S, N>>(
    pair: &Pair<S, N, O>,
    rect: Rect,
    samples: &[S],
    cancels: bool,
    case: &str,
) -> Option<Pair<S, N, O>>
where
    Raster<S, N>: RasterProbe<S, N>,
{
    let job = Job::default();
    let want = pair.old.with_rect(rect, samples, JobContext::new(&job));
    let live = &pair.live;
    let run = |control: &DrJobControl| live.p_with_rect(rect, samples, Some(control));
    let (got, control) = controlled(0, run);
    assert_eq!(control.checkpoints(), job.seen.get(), "{case}: polls");
    if cancels {
        // A copy of a contiguous raster can be polled for each of its rows, so a few of many.
        let polls = job.seen.get();
        for at in (1..=polls).step_by(1 + polls as usize / 9).chain([polls]) {
            let job = Job::refusing(at);
            let want = pair.old.with_rect(rect, samples, JobContext::new(&job));
            let (got, control) = controlled(at, run);
            assert_eq!(
                control.checkpoints(),
                job.seen.get(),
                "{case}: cancelled at {at}"
            );
            assert_eq!(
                got.map(|_| ()),
                want.map(|_| ()),
                "{case}: cancelled at {at}"
            );
        }
    }
    match (got, want) {
        (Ok(Some(live)), Ok(Some(old))) => Some(Pair { live, old }),
        (Ok(None), Ok(None)) => None,
        (Err(a), Err(b)) => {
            assert_eq!(a, b, "{case}");
            None
        }
        (a, b) => panic!(
            "{case}: {:?}, {:?}",
            a.map(|r| r.is_some()),
            b.map(|r| r.is_some())
        ),
    }
}

/// Random histories from every sort of first raster: rects that change all, some or none of what they cover, whole pictures
/// rebuilt with a few samples, none or all new, and of another size, and fresh identities.
fn edits<S: Sample + PartialEq + std::fmt::Debug, const N: usize, O: Old<S, N>>(seed: u64)
where
    Raster<S, N>: RasterProbe<S, N>,
{
    let mut rng = Rng(seed);
    let (mut made, mut none, mut refused) = (0, 0, 0);
    for round in 0..260 {
        let (w, h) = SIZES[round % SIZES.len()];
        let mut pictures = pictures::<N>(w, h, &mut rng);
        let (name, image) = pictures.swap_remove(round / SIZES.len() % pictures.len());
        let (live, old) = if round % 2 == 0 {
            (Raster::p_new(image.clone()), O::new(image.clone()))
        } else {
            let image = Arc::new(image);
            (Raster::shared(image.clone()), O::shared(image))
        };
        let mut history = vec![Pair { live, old }];
        for step in 0..9 {
            let case = format!("{name}, round {round}, step {step}");
            let from = rng.to(history.len() as u32) as usize;
            let pair = &history[from];
            let (pw, ph) = pair.old.dimensions();
            let next = match rng.to(8) {
                0 => {
                    // As it is but for a few samples, or for none.
                    let job = Job::default();
                    let mut image = pair.old.copy(JobContext::new(&job)).unwrap();
                    for _ in 0..rng.to(3) {
                        let n = image.as_raw().len() as u32;
                        if n > 0 {
                            image.samples_mut()[rng.to(n) as usize] ^= 1 << rng.to(8);
                        }
                    }
                    Some(image)
                }
                1 => {
                    let (w, h) = SIZES[rng.to(SIZES.len() as u32) as usize];
                    let data = (0..(w * h) as usize * N).map(|i| (i / 3000) as u8);
                    Some(Buffer::from_raw(w, h, data.collect()).unwrap())
                }
                _ => None,
            };
            if let Some(image) = next {
                let (live, old) = (
                    pair.live.p_rebuilt(image.clone()),
                    pair.old.rebuilt(image.clone()),
                );
                history.push(Pair { live, old });
                made += 1;
                continue;
            }
            let rect = rect(&mut rng, pw, ph);
            let (rw, rh) = (u64::from(rect.2), u64::from(rect.3));
            let job = Job::default();
            let same = pair.old.read_rect(rect, JobContext::new(&job)).unwrap();
            let mut samples = match same {
                Some(same) if rng.to(4) < 2 => same,
                _ => vec![S::default(); (rw * rh).min(400_000) as usize],
            };
            if rng.to(3) == 0 && !samples.is_empty() {
                let at = rng.to(samples.len() as u32) as usize;
                samples[at] = S::default();
            }
            if rng.to(14) == 0 {
                samples.push(S::default());
            }
            match written(pair, rect, &samples, step % 3 == 0, &case) {
                Some(pair) => {
                    history.push(pair);
                    made += 1;
                }
                None if samples.len() as u64 == rw * rh => none += 1,
                None => refused += 1,
            }
        }
        let case = format!("{name}, round {round}");
        for pair in &history {
            same_raster(pair, &mut rng, &case);
        }
        same_history(&history, &case);
    }
    println!("{made} made, {none} nothing or outside, {refused} of another count");
    assert!(made > 500 && none > 300 && refused > 20);
}

#[test]
fn edits_and_what_they_share_are_the_old_layer_rasters() {
    edits::<[u8; 4], 4, OldLayer>(0xABCD_EF01);
}

#[test]
fn edits_and_what_they_share_are_the_old_gray_rasters() {
    edits::<u8, 1, OldGray>(0x1357_2468);
}

/// A polled read of a layer's rect counts and stops as the old one did, tiled and contiguous.
#[test]
fn a_polled_read_stops_where_the_old_one_did() {
    let image = pictures::<4>(600, 530, &mut Rng(5)).pop().unwrap().1;
    for shared in [false, true] {
        let (live, old) = if shared {
            let image = Arc::new(image.clone());
            (LayerRaster::shared(image.clone()), OldLayer::shared(image))
        } else {
            (
                LayerRaster::new(image.clone()),
                OldLayer::new(image.clone()),
            )
        };
        for rect in [
            (0, 0, 600, 530),
            (250, 250, 20, 20),
            (599, 529, 1, 1),
            (3, 3, 0, 9),
        ] {
            let (x, y, w, h) = rect;
            let job = Job::default();
            let want = old.read_rect_with_job(x, y, w, h, JobContext::new(&job));
            let (got, control) = controlled(0, |c| live.p_read_rect(rect, Some(c)));
            assert_eq!(
                (got, control.checkpoints()),
                (want, job.seen.get()),
                "{rect:?}"
            );
            for at in (1..=job.seen.get()).step_by(7) {
                let job = Job::refusing(at);
                let want = old.read_rect_with_job(x, y, w, h, JobContext::new(&job));
                let (got, control) = controlled(at, |c| live.p_read_rect(rect, Some(c)));
                assert_eq!(
                    (got, control.checkpoints()),
                    (want, job.seen.get()),
                    "{rect:?}"
                );
            }
        }
        for at in 1..=9 {
            let job = Job::refusing(at);
            let want = old.to_contiguous_with_job(JobContext::new(&job));
            let (got, control) = controlled(at, |c| live.p_copy(Some(c)));
            let said = |copy: Result<Buffer<u8, 4>, String>| copy.map(Buffer::into_raw);
            assert_eq!(said(got), said(want), "a copy cancelled at {at}");
            assert_eq!(control.checkpoints(), job.seen.get());
            if shared {
                break;
            }
        }
    }
}

/// The comparisons with a picture that is no raster: another size, too few bytes, more than it takes.
#[test]
fn a_picture_is_compared_as_it_was() {
    let mut rng = Rng(31);
    for (w, h) in SIZES {
        for (case, image) in pictures::<4>(w, h, &mut rng) {
            let adopted = Arc::new(image.clone());
            let pairs = [
                (
                    LayerRaster::new(image.clone()),
                    OldLayer::new(image.clone()),
                ),
                (
                    LayerRaster::shared(adopted.clone()),
                    OldLayer::shared(adopted),
                ),
            ];
            let (raw, exact) = (image.as_raw(), (w * h * 4) as usize);
            for (live, old) in &pairs {
                let both = |dimensions: (u32, u32), raw: &[u8]| {
                    let want = old.equals_raw(dimensions, raw);
                    assert_eq!(
                        live.p_equals_raw(dimensions, raw),
                        want,
                        "{case} {dimensions:?}"
                    );
                    want
                };
                assert!(both((w, h), raw) && both((w, h), &raw[..exact]));
                assert!(!both((w + 1, h), raw) && !both((h, w + 1), raw));
                if exact > 0 {
                    assert!(!both((w, h), &raw[..exact - 1]) && !both((w, h), &[]));
                    let mut other = raw.clone();
                    let at = rng.to(exact as u32) as usize;
                    other[at] ^= 0x80;
                    assert!(!both((w, h), &other), "{case}: byte {at}");
                    let last = exact - 1;
                    other[at] ^= 0x80;
                    other[last] ^= 1;
                    assert!(!both((w, h), &other), "{case}: the last byte");
                }
                for (other, old_other) in &pairs {
                    let want = old.shares_samples(old_other);
                    assert_eq!(live.p_shares_samples(other), want, "{case}");
                    let again = (other.p_reidentified(), old_other.reidentified());
                    let want = old.shares_samples(&again.1);
                    assert_eq!(live.p_shares_samples(&again.0), want, "{case}");
                }
            }
        }
    }
    // Two pictures of no samples are two, though neither has an address of its own.
    let empty = || Arc::new(Buffer::<u8, 4>::new(0, 0));
    let (a, b) = (empty(), empty());
    let (live, old) = (LayerRaster::shared(a.clone()), OldLayer::shared(a.clone()));
    assert!(!live.p_shares_samples(&LayerRaster::shared(b.clone())));
    assert!(!old.shares_samples(&OldLayer::shared(b)));
    assert!(live.p_shares_samples(&LayerRaster::shared(a)));
}

/// A mask's row as one slice, its cache's records, and its copies for the tests.
#[test]
fn a_masks_rows_and_cache_records_are_the_old_ones() {
    let mut rng = Rng(41);
    for (w, h) in SIZES {
        for (case, image) in pictures::<1>(w, h, &mut rng) {
            let adopted = Arc::new(image.clone());
            for (live, old) in [
                (GrayRaster::new(image.clone()), OldGray::new(image.clone())),
                (
                    GrayRaster::shared(adopted.clone()),
                    OldGray::shared(adopted),
                ),
            ] {
                for _ in 0..20 {
                    let (y, x0, x1) = (rng.to(h + 1), rng.to(w + 1), rng.to(w + 300));
                    let (mut a, mut b) = (vec![7; 3], vec![7; 3]);
                    let got = live.p_row(y, x0, x1, &mut a).to_vec();
                    assert_eq!(got, old.row(y, x0, x1, &mut b), "{case}: {y}, {x0}..{x1}");
                    assert_eq!(a, b, "{case}: what a row leaves in the scratch");
                }
                assert_eq!(live.samples(), old.samples(), "{case}");
                let mut inventory = Inventory::default();
                old.record_cache_resources(&mut inventory);
                assert_eq!(live.p_cache_figures(), inventory.figures(), "{case}");
            }
        }
    }
}

/// A picture of more samples than a plane may have stays whole, and a write of it copies it whole again.
#[test]
fn a_picture_past_the_limit_stays_whole() {
    let (w, h) = (10_001u32, 10_000u32);
    let mut image = Buffer::<u8, 1>::new(w, h);
    image.samples_mut()[100_000_123] = 9;
    let (live, old) = (GrayRaster::new(image.clone()), OldGray::new(image));
    assert!(live.p_tile_plane().is_none() && old.tile_plane().is_none());
    let job = Job::default();
    let next = live
        .p_with_rect((5, 9_999, 3, 1), &[1, 2, 3], None)
        .unwrap()
        .unwrap();
    let want = old.with_rect_with_job(5, 9_999, 3, 1, &[1, 2, 3], JobContext::new(&job));
    let want = want.unwrap().unwrap();
    assert!(next.p_tile_plane().is_none() && want.tile_plane().is_none());
    for x in 0..12 {
        assert_eq!(next.sample_at(x, 9_999), want.sample_at(x, 9_999));
    }
    assert!(!next.same_bytes(&live) && next.same_bytes(&next.p_reidentified()));
}
