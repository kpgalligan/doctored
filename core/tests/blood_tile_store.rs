//! Phase 5-1: the tile store over counted blocks against the store it replaced, which kept its tiles and its index in `Arc`s
//! (`common/tile_store_oracle.rs`): all six sample types, every side a tile edge can fall beside, edits in chains so that what is
//! shared with what is compared across a history, NaN payloads and signed zeros by their bits, and a cancel at each checkpoint.

use crate::job_oracle::{controlled, same_job, Job, JobContext};
use crate::tile_store_oracle as oracle;
use doctored_core::block::probe::{tile_of, PlaneProbe};
use doctored_core::job_control::DrJobControl;
use doctored_core::tile_store::{accounting, Sample, TilePlane};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 >> 8
    }
    /// 0..n.
    fn to(&mut self, n: u32) -> u32 {
        (self.next() % u64::from(n)) as u32
    }
}

/// A sample type, its odd values among the plain ones.
trait Random: Sample + std::fmt::Debug {
    const NAME: &'static str;
    fn random(rng: &mut Rng) -> Self;
}

impl Random for u8 {
    const NAME: &'static str = "gray8";
    fn random(rng: &mut Rng) -> Self {
        rng.next() as u8
    }
}
impl Random for u16 {
    const NAME: &'static str = "gray16";
    fn random(rng: &mut Rng) -> Self {
        rng.next() as u16
    }
}
impl Random for [u8; 4] {
    const NAME: &'static str = "rgba8";
    fn random(rng: &mut Rng) -> Self {
        (rng.next() as u32).to_le_bytes()
    }
}
impl Random for [u16; 4] {
    const NAME: &'static str = "rgba16";
    fn random(rng: &mut Rng) -> Self {
        [(); 4].map(|()| rng.next() as u16)
    }
}
impl Random for [u16; 5] {
    const NAME: &'static str = "cmyka16";
    fn random(rng: &mut Rng) -> Self {
        [(); 5].map(|()| rng.next() as u16)
    }
}
impl Random for [f32; 4] {
    const NAME: &'static str = "rgba32f";
    fn random(rng: &mut Rng) -> Self {
        [(); 4].map(|()| match rng.to(6) {
            0 => 0.0,
            1 => -0.0,
            // Quiet and signaling NaNs, every payload and both signs.
            2 => f32::from_bits(0x7F80_0001 + rng.to(0x7F_FFFF)),
            3 => f32::from_bits(0xFF80_0001 + rng.to(0x7F_FFFF)),
            4 => f32::from_bits(rng.next() as u32),
            _ => rng.to(1000) as f32 / 999.0,
        })
    }
}

fn same<S: Sample>(a: &[S], b: &[S]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.same_bits(*y))
}

/// A plane in both stores.
#[derive(Clone)]
struct Pair<S: Sample> {
    live: TilePlane<S>,
    old: oracle::TilePlane<S>,
}

/// Which tiles of a history are one allocation: each tile as the place of the first that is it.
fn pattern(tiles: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut first = std::collections::HashMap::new();
    tiles
        .enumerate()
        .map(|(i, at)| *first.entry(at).or_insert(i))
        .collect()
}

fn tiles_of<S: Sample>(plane: &TilePlane<S>) -> Vec<(u32, u32, &[S])> {
    (0..plane.rows())
        .flat_map(|ty| (0..plane.columns()).map(move |tx| (tx, ty)))
        .map(|(tx, ty)| {
            let tile = plane.tile(tx, ty).unwrap();
            assert_eq!(tile.bytes() as usize, size_of_val(tile.samples()));
            (tile.width(), tile.height(), tile.samples())
        })
        .collect()
}

fn old_tiles_of<S: Sample>(plane: &oracle::TilePlane<S>) -> Vec<(u32, u32, &[S])> {
    (0..plane.rows())
        .flat_map(|ty| (0..plane.columns()).map(move |tx| (tx, ty)))
        .map(|(tx, ty)| {
            let tile = plane.tile(tx, ty).unwrap();
            (tile.width(), tile.height(), tile.samples())
        })
        .collect()
}

/// The whole of a history in both stores: shapes, samples, sharing and figures.
fn same_history<S: Random>(history: &[Pair<S>], case: &str) {
    let mut live = Vec::new();
    let mut old = Vec::new();
    for pair in history {
        assert_eq!(pair.live.dimensions(), pair.old.dimensions(), "{case}");
        assert_eq!(pair.live.columns(), pair.old.columns(), "{case}");
        assert_eq!(pair.live.rows(), pair.old.rows(), "{case}");
        let (a, b) = (tiles_of(&pair.live), old_tiles_of(&pair.old));
        assert_eq!(a.len(), b.len(), "{case}");
        for (i, (a, b)) in a.iter().zip(&b).enumerate() {
            assert_eq!((a.0, a.1), (b.0, b.1), "{case}: tile {i}");
            assert!(same(a.2, b.2), "{case}: tile {i}'s samples");
        }
        live.extend(a.iter().map(|t| t.2.as_ptr() as usize));
        old.extend(b.iter().map(|t| t.2.as_ptr() as usize));
        assert_eq!(
            pair.live.retained_bytes(),
            pair.old.retained_bytes(),
            "{case}"
        );
    }
    assert_eq!(
        pattern(live.into_iter()),
        pattern(old.into_iter()),
        "{case}: sharing"
    );
    let (a, b): (Vec<_>, Vec<_>) = history.iter().map(|p| (&p.live, &p.old)).unzip();
    assert_eq!(accounting(&a), oracle::accounting(&b), "{case}");
}

/// `Some` in both or none, the same sentence, and the two planes as a pair.
fn paired<S: Random>(
    live: Result<Option<TilePlane<S>>, String>,
    old: Result<Option<oracle::TilePlane<S>>, String>,
    case: &str,
) -> Option<Pair<S>> {
    match (live, old) {
        (Ok(Some(live)), Ok(Some(old))) => Some(Pair { live, old }),
        (Ok(None), Ok(None)) => None,
        (Err(a), Err(b)) => {
            assert_eq!(a, b, "{case}");
            None
        }
        (a, b) => panic!(
            "{case}: live {:?}, old {:?}",
            a.map(|p| p.is_some()),
            b.map(|p| p.is_some())
        ),
    }
}

/// What the public calls wrap a body in: the control's first report and the last.
fn wrapped<T>(
    job: &Job,
    body: impl FnOnce(JobContext<'_>) -> Result<T, String>,
) -> Result<T, String> {
    let context = JobContext::new(job);
    context.report(0.0, 1)?;
    let out = body(context)?;
    context.report(1.0, 5)?;
    Ok(out)
}

/// Live and old under a job, uncancelled and, when `cancels`, cancelled at each checkpoint.
fn jobs<S: Random>(
    cancels: bool,
    case: &str,
    live: impl Fn(&DrJobControl) -> Result<Option<TilePlane<S>>, String> + Sync,
    old: impl Fn(JobContext<'_>) -> Result<Option<oracle::TilePlane<S>>, String>,
) -> Option<Pair<S>>
where
    TilePlane<S>: Send,
{
    let job = Job::default();
    let want = wrapped(&job, &old);
    let (got, control) = controlled(0, &live);
    same_job(&control, &job, case);
    let out = paired(got, want, case);
    if cancels {
        for at in 1..=job.seen.get() {
            let job = Job::refusing(at);
            let want = wrapped(&job, &old);
            let (got, control) = controlled(at, &live);
            same_job(&control, &job, &format!("{case}, cancelled at {at}"));
            assert!(want.is_err());
            paired(got, want, case);
        }
    }
    out
}

const LARGE: [(u32, u32); 3] = [(1900, 1300), (66_000, 3), (2, 70_000)];

fn sizes() -> Vec<(u32, u32)> {
    let edges = [1, 255, 256, 257, 511, 512, 513];
    let mut all: Vec<_> = edges
        .iter()
        .flat_map(|w| edges.iter().map(move |h| (*w, *h)))
        .collect();
    all.extend(LARGE);
    all
}

/// A picture with whole tiles of one value, tiles of noise, and tiles alike.
fn picture<S: Random>(w: u32, h: u32, rng: &mut Rng) -> Vec<S> {
    let values: Vec<S> = (0..3).map(|_| S::random(rng)).collect();
    let noise: Vec<S> = (0..997).map(|_| S::random(rng)).collect();
    let kinds: Vec<u32> = (0..w.div_ceil(256) * h.div_ceil(256))
        .map(|_| rng.to(5))
        .collect();
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(
            |(x, y)| match kinds[(y / 256 * w.div_ceil(256) + x / 256) as usize] {
                k @ 0..3 => values[k as usize],
                3 => noise[((x % 256) * 7 + (y % 256) * 31) as usize % 997],
                _ => noise[(x as usize * 13 + y as usize * 101) % 997],
            },
        )
        .collect()
}

fn makers<S: Random>() {
    let mut rng = Rng(0x51 + size_of::<S>() as u64 * 977);
    for (w, h) in sizes() {
        let case = format!("{} {w}x{h}", S::NAME);
        let small = w * h <= 513 * 513;
        let value = S::random(&mut rng);
        let filled = paired(
            TilePlane::filled(w, h, value).map(Some),
            oracle::TilePlane::filled(w, h, value).map(Some),
            &case,
        );
        let filled = filled.unwrap();
        let samples: Vec<S> = picture(w, h, &mut rng);
        let whole = jobs(
            small,
            &case,
            |c| TilePlane::from_contiguous(w, h, &samples, Some(c)).map(Some),
            |j| oracle::TilePlane::from_contiguous_with_job(w, h, &samples, j).map(Some),
        )
        .unwrap();
        same_history(&[filled.clone(), whole.clone()], &case);

        // Uniform or not, and what it says of itself.
        for pair in [&filled, &whole] {
            let (a, b) = (pair.live.p_uniform_sample(), pair.old.uniform_sample());
            assert_eq!(a.is_some(), b.is_some(), "{case}");
            assert!(a.zip(b).is_none_or(|(a, b)| a.same_bits(b)), "{case}");
        }
        let mut alike = vec![value; (w * h) as usize];
        for spoilt in [false, true] {
            if spoilt {
                // The one sample that differs is the last, or any.
                let at = if rng.to(2) == 0 {
                    w * h - 1
                } else {
                    rng.to(w * h)
                };
                alike[at as usize] = S::random(&mut rng);
            }
            let (a, b) = (
                TilePlane::p_uniform_from(w, h, &alike),
                oracle::TilePlane::uniform_from(w, h, &alike),
            );
            let made = paired(Ok(a), Ok(b), &case);
            same_history(made.as_slice(), &case);
        }

        // Row by row, shared and not, and a row that refuses.
        let refuse_at = rng.to(h);
        for (share, refuse) in [(false, false), (true, false), (true, true)] {
            let fill = |y: u32, row: &mut [S]| {
                if refuse && y == refuse_at {
                    return Err(format!("row {y} is refused"));
                }
                let at = (y * w) as usize;
                row.copy_from_slice(&samples[at..at + w as usize]);
                Ok(())
            };
            let made = jobs(
                small && !refuse,
                &case,
                |c| TilePlane::p_from_rows(w, h, share, fill, Some(c)).map(Some),
                |j| {
                    if share {
                        oracle::TilePlane::from_rows_shared_with_job(w, h, fill, j).map(Some)
                    } else {
                        oracle::TilePlane::from_rows_with_job(w, h, fill, j).map(Some)
                    }
                },
            );
            assert_eq!(made.is_none(), refuse, "{case}");
            same_history(made.as_slice(), &case);
        }

        // Ready tiles: the whole list, one short, and one of another shape.
        let ready = |keep: usize, turned: bool| {
            let tile = |t: &(u32, u32, &[S])| if turned { (t.1, t.0) } else { (t.0, t.1) };
            let list = tiles_of(&whole.live);
            let live = list[..keep]
                .iter()
                .map(|t| tile_of(tile(t).0, tile(t).1, t.2))
                .collect();
            let old = list[..keep]
                .iter()
                .map(|t| std::sync::Arc::new(oracle::Tile::new(tile(t).0, tile(t).1, t.2.into())))
                .collect();
            paired(
                TilePlane::p_from_tiles(w, h, live).map(Some),
                oracle::TilePlane::from_tiles(w, h, old).map(Some),
                &case,
            )
        };
        let count = tiles_of(&whole.live).len();
        same_history(ready(count, false).as_slice(), &case);
        assert!(ready(count - 1, false).is_none(), "{case}");
        same_history(ready(count, true).as_slice(), &case);
    }
}

#[test]
fn every_maker_answers_as_the_old_store_gray() {
    makers::<u8>();
    makers::<u16>();
}
#[test]
fn every_maker_answers_as_the_old_store_bytes() {
    makers::<[u8; 4]>();
}
#[test]
fn every_maker_answers_as_the_old_store_codes() {
    makers::<[u16; 4]>();
    makers::<[u16; 5]>();
}
#[test]
fn every_maker_answers_as_the_old_store_floats() {
    makers::<[f32; 4]>();
}

/// A rect of a `w`×`h` plane: inside, on the tiles' own edges, one sample, the whole, empty, or leaving it.
fn rect(rng: &mut Rng, w: u32, h: u32) -> (u32, u32, u32, u32) {
    let (x, y) = (rng.to(w), rng.to(h));
    let inside = |rng: &mut Rng| (x, y, 1 + rng.to(w - x), 1 + rng.to(h - y));
    match rng.to(12) {
        0 => (x, y, 1, 1),
        1 => (0, 0, w, h),
        2 => {
            let (x, y) = (x / 256 * 256, y / 256 * 256);
            (x, y, (w - x).min(256), (h - y).min(256))
        }
        // Across the first tile edge, where there is one.
        3 if w > 257 && h > 257 => (255, 255, 2, 2),
        4 => (x, y, 0, 1 + rng.to(9)),
        5 => (x, y, rng.to(9), 0),
        6 => (x, y, w - x + 1, 1),
        7 => (x, y, 1, h - y + 1),
        8 => (w, 0, 1, 1),
        _ => inside(rng),
    }
}

fn edits<S: Random>() {
    let mut rng = Rng(0xED17 + size_of::<S>() as u64 * 7919);
    for (w, h) in sizes() {
        let small = w * h <= 513 * 300;
        let first: Vec<S> = picture(w, h, &mut rng);
        let mut flat = first.clone();
        let mut history = vec![Pair {
            live: TilePlane::from_contiguous(w, h, &first, None).unwrap(),
            old: oracle::TilePlane::from_contiguous_with_job(
                w,
                h,
                &first,
                JobContext::new(&Job::default()),
            )
            .unwrap(),
        }];
        for step in 0..9 {
            let (x, y, rw, rh) = rect(&mut rng, w, h);
            let case = format!("{} {w}x{h} step {step}: {rw}x{rh} at {x},{y}", S::NAME);
            let base = history.last().unwrap().clone();
            let held = x + rw <= w && y + rh <= h;
            // What is there already, the same but for some samples, or new: signed zeros and NaN payloads over their like too.
            let keep = [0, 1, 400, 4000][rng.to(4) as usize];
            let mut over: Vec<S> = (0..rw * rh)
                .map(|i| {
                    let (c, r) = (i % rw, i / rw);
                    let there = held.then(|| flat[((y + r) * w + x + c) as usize]);
                    match there {
                        Some(there) if keep == 0 || keep > 1 && rng.to(keep) != 0 => there,
                        _ => S::random(&mut rng),
                    }
                })
                .collect();
            if step == 7 {
                over.push(S::random(&mut rng));
            }
            let read =
                |control: Option<&DrJobControl>| base.live.p_read_rect((x, y, rw, rh), control);
            let job = Job::default();
            let want = wrapped(&job, |j| base.old.read_rect_with_job(x, y, rw, rh, j)).unwrap();
            let (got, control) = controlled(0, |c| read(Some(c)));
            let got = got.unwrap();
            same_job(&control, &job, &case);
            assert_eq!(got.is_some(), want.is_some(), "{case}");
            if let (Some(a), Some(b)) = (&got, &want) {
                assert!(same(a, b), "{case}");
                assert_eq!(a.capacity(), b.capacity(), "{case}");
            }
            if small {
                for at in 1..=job.seen.get() {
                    let refused = Job::refusing(at);
                    let want = wrapped(&refused, |j| base.old.read_rect_with_job(x, y, rw, rh, j));
                    let (got, control) = controlled(at, |c| read(Some(c)));
                    same_job(&control, &refused, &case);
                    assert_eq!(got.err(), want.err(), "{case}");
                }
            }

            let next = if step % 3 == 2 {
                // The whole plane again, with the rect in it.
                let mut whole = flat.clone();
                if held {
                    for r in 0..rh as usize {
                        let (to, from) =
                            ((y as usize + r) * w as usize + x as usize, r * rw as usize);
                        whole[to..to + rw as usize]
                            .copy_from_slice(&over[from..from + rw as usize]);
                    }
                }
                let next = jobs(
                    small,
                    &case,
                    |c| base.live.rebuilt_from(&whole, Some(c)),
                    |j| base.old.rebuilt_from_with_job(&whole, j),
                );
                for plane in [Some(&base), next.as_ref()].into_iter().flatten() {
                    let want = plane.old.equals_contiguous(&whole);
                    assert_eq!(plane.live.equals_contiguous(&whole), want, "{case}");
                }
                assert!(!base.live.equals_contiguous(&whole[1..]), "{case}");
                paired(
                    base.live.rebuilt_from(&whole[1..], None),
                    base.old
                        .rebuilt_from_with_job(&whole[1..], JobContext::new(&Job::default())),
                    &case,
                );
                next
            } else {
                jobs(
                    small,
                    &case,
                    |c| base.live.with_rect(x, y, rw, rh, &over, Some(c)),
                    |j| base.old.with_rect_with_job(x, y, rw, rh, &over, j),
                )
            };
            if let Some(next) = next {
                history.push(next);
            }
            let last = history.last().unwrap();
            let job = Job::default();
            let want = wrapped(&job, |j| last.old.to_contiguous_with_job(j)).unwrap();
            let (got, control) = controlled(0, |c| last.live.to_contiguous(Some(c)));
            same_job(&control, &job, &case);
            let got = got.unwrap();
            assert!(same(&got, &want), "{case}");
            assert_eq!(got.capacity(), want.capacity(), "{case}");
            flat = got;
        }
        let case = format!("{} {w}x{h}", S::NAME);
        same_history(&history, &case);
        // Planes against each other, and against one of another size and one remade with other tiles.
        let remade = Pair {
            live: TilePlane::from_contiguous(w, h, &flat, None).unwrap(),
            old: oracle::TilePlane::from_contiguous_with_job(
                w,
                h,
                &flat,
                JobContext::new(&Job::default()),
            )
            .unwrap(),
        };
        let value = S::random(&mut rng);
        let other = Pair {
            live: TilePlane::filled(h + 1, w, value).unwrap(),
            old: oracle::TilePlane::filled(h + 1, w, value).unwrap(),
        };
        history.push(remade);
        history.push(other);
        for a in &history {
            for b in &history {
                assert_eq!(a.live.same_bits(&b.live), a.old.same_bits(&b.old), "{case}");
                let (x, y) = (
                    a.live.shared_tile_count(&b.live),
                    a.old.shared_tile_count(&b.old),
                );
                assert_eq!(x, y, "{case}");
                let (x, y) = (a.live.p_unshared_rect(&b.live), a.old.unshared_rect(&b.old));
                assert_eq!(x, y, "{case}");
            }
            // The reads in place.
            for _ in 0..40 {
                let (y, x0, x1) = (rng.to(h + 2), rng.to(w + 2), rng.to(w + 300));
                let (got, want): (Vec<_>, Vec<_>) = (
                    a.live.row_segments(y, x0, x1).collect(),
                    a.old.row_segments(y, x0, x1).collect(),
                );
                assert_eq!(got.len(), want.len(), "{case}");
                for (a, b) in got.iter().zip(&want) {
                    assert!(a.0 == b.0 && same(a.1, b.1), "{case}: row {y}");
                }
                let (got, want) = (a.live.sample_at(x0, y), a.old.sample_at(x0, y));
                assert_eq!(got.is_some(), want.is_some(), "{case}");
                assert!(got.zip(want).is_none_or(|(a, b)| a.same_bits(b)), "{case}");
            }
        }
    }
}

#[test]
fn edits_and_what_they_share_are_the_old_stores_gray() {
    edits::<u8>();
    edits::<u16>();
}
#[test]
fn edits_and_what_they_share_are_the_old_stores_bytes() {
    edits::<[u8; 4]>();
}
#[test]
fn edits_and_what_they_share_are_the_old_stores_codes() {
    edits::<[u16; 4]>();
    edits::<[u16; 5]>();
}
#[test]
fn edits_and_what_they_share_are_the_old_stores_floats() {
    edits::<[f32; 4]>();
}

/// The shapes and rects no plane has, as the sentence each is refused with.
#[test]
fn shapes_no_plane_has_are_refused_with_the_old_sentence() {
    const BIG: u32 = u32::MAX;
    let shapes = [
        (0, 1),
        (1, 0),
        (0, 0),
        (BIG, 0),
        (0, BIG),
        (BIG, BIG),
        (10_001, 10_000),
        (100_000_001, 1),
        (1, 100_000_001),
        (BIG, 1),
    ];
    for (w, h) in shapes {
        let case = format!("{w}x{h}");
        let job = Job::default();
        let none = JobContext::new(&job);
        let pairs = [
            paired(
                TilePlane::filled(w, h, 7u16).map(Some),
                oracle::TilePlane::filled(w, h, 7u16).map(Some),
                &case,
            ),
            paired(
                TilePlane::from_contiguous(w, h, &[7u16], None).map(Some),
                oracle::TilePlane::from_contiguous_with_job(w, h, &[7u16], none).map(Some),
                &case,
            ),
            paired(
                TilePlane::p_from_tiles(w, h, vec![tile_of(1, 1, &[7u16])]).map(Some),
                oracle::TilePlane::from_tiles(
                    w,
                    h,
                    vec![std::sync::Arc::new(oracle::Tile::new(1, 1, [7u16].into()))],
                )
                .map(Some),
                &case,
            ),
            paired(
                TilePlane::p_from_rows(w, h, true, |_, _| panic!("no row is asked for"), None)
                    .map(Some),
                oracle::TilePlane::<u16>::from_rows_shared_with_job(
                    w,
                    h,
                    |_, _| panic!("no row"),
                    none,
                )
                .map(Some),
                &case,
            ),
            paired(
                Ok(TilePlane::p_uniform_from(w, h, &[7u16, 7])),
                Ok(oracle::TilePlane::uniform_from(w, h, &[7u16, 7])),
                &case,
            ),
        ];
        assert!(pairs.iter().all(Option::is_none), "{case}");
    }
    assert!(TilePlane::<u16>::p_uniform_from(3, 3, &[]).is_none());
    let live = TilePlane::filled(300, 300, 7u16).unwrap();
    let old = oracle::TilePlane::filled(300, 300, 7u16).unwrap();
    for (x, y, w, h) in [
        (BIG, 0, 1, 1),
        (0, BIG, 1, 1),
        (BIG, BIG, 0, 1),
        (299, 299, BIG, 0),
        (1, 1, 300, 1),
        (BIG, 1, 2, 1),
        (0, 0, BIG, BIG),
    ] {
        let samples = vec![1u16; (w as usize).wrapping_mul(h as usize).min(600)];
        let case = format!("{w}x{h} at {x},{y}");
        let job = Job::default();
        let none = JobContext::new(&job);
        paired(
            live.with_rect(x, y, w, h, &samples, None),
            old.with_rect_with_job(x, y, w, h, &samples, none),
            &case,
        );
        let (a, b) = (
            live.read_rect(x, y, w, h),
            old.read_rect_with_job(x, y, w, h, none).unwrap(),
        );
        assert_eq!(a, b, "{case}");
    }
}

/// A callback's panic is the caller's own, and comes out of the call as it went in.
#[test]
fn a_row_that_panics_panics_with_its_own_words() {
    let call = || {
        TilePlane::<u8>::p_from_rows(
            600,
            600,
            true,
            |y, row| {
                row.fill(y as u8);
                assert!(y != 300, "row 300 is odd");
                Ok(())
            },
            None,
        )
    };
    let caught = std::panic::catch_unwind(call).err().unwrap();
    assert_eq!(*caught.downcast::<&str>().unwrap(), "row 300 is odd");
}

/// A document's figures count what holds a plane by its size, so a plane takes what it took, alone and where its spare values
/// tell two cases apart.
#[test]
fn a_plane_is_as_large_as_it_was() {
    use std::sync::Arc;
    #[allow(dead_code)]
    enum Either<P> {
        Plane(P),
        Shared(Arc<u8>),
    }
    type New = TilePlane<[u8; 4]>;
    type Old = oracle::TilePlane<[u8; 4]>;
    assert_eq!((size_of::<New>(), align_of::<New>()), (24, 8));
    assert_eq!(size_of::<New>(), size_of::<Old>());
    assert_eq!(size_of::<Option<New>>(), size_of::<Option<Old>>());
    assert_eq!(size_of::<Either<New>>(), size_of::<Either<Old>>());
    assert_eq!(
        size_of::<Option<Either<New>>>(),
        size_of::<Option<Either<Old>>>()
    );
    assert_eq!(size_of::<doctored_core::tile_store::Tile<u8>>(), 8);
}
