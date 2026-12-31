//! Shared spatial walks. Storage adapters supply premultiplication and final
//! quantization; coordinates, tap order, weights and edge policy have one home.
//!
//! That home is Blood's (`blood/sampling_walk.blood`), which asks for its taps a batch of destination
//! pixels at a time, never across a row. The adapters are the callers' closures, called here: for a
//! batch, `map` for every pixel, then `read` and `accumulate` for every tap, then `finish` and `write`
//! for every pixel.
use super::{Accumulate, Kernel};
use crate::blood;
use crate::blood_host::{Hosted, Walk};
use crate::doc_transform::{Sampler, SourceMap};
use crate::job_control::JobContext;
use crate::warp::WarpField;
use std::cell::RefCell;

/// A warp keeps the old source-map walk untouched, but shares its tap order,
/// transparent edge policy, and kernel with a binary64 arithmetic adapter.
#[allow(clippy::too_many_arguments)]
pub(crate) fn warp_into<P: Copy, const C: usize>(
    source: (i32, i32, u32, u32),
    destination: (i32, i32, u32, u32),
    field: &WarpField,
    read: impl Fn(usize) -> P,
    accumulate: impl Fn(&mut [f64; C], P, f64),
    finish: impl Fn([f64; C]) -> P,
    write: impl FnMut(usize, P),
    job: JobContext<'_>,
) -> Result<(), String> {
    let (sx, sy, _, _) = source;
    let (dx, dy, _, _) = destination;
    map_into(
        (source.2, source.3),
        (destination.2, destination.3),
        field.filter.kernel(),
        |x, y, job| {
            let p = field.inverse(source, [f64::from(dx) + x, f64::from(dy) + y], job)?;
            Ok([p[0] - f64::from(sx), p[1] - f64::from(sy)])
        },
        read,
        accumulate,
        finish,
        write,
        job,
    )
}

/// The closures of [`map_into`].
struct Mapped<'a, M, R, A, F, W, const C: usize> {
    map: M,
    read: R,
    accumulate: A,
    finish: F,
    write: RefCell<W>,
    job: JobContext<'a>,
}

impl<M, R, A, F, W, P, Q, const C: usize> Walk<f64> for Mapped<'_, M, R, A, F, W, C>
where
    M: Fn(f64, f64, JobContext<'_>) -> Result<[f64; 2], String>,
    R: Fn(usize) -> P,
    A: Fn(&mut [f64; C], P, f64),
    F: Fn([f64; C]) -> Q,
    W: FnMut(usize, Q),
{
    fn places(&self, x: u32, y: u32, out: &mut [[f64; 2]]) -> Result<(), String> {
        for (x, place) in (x..).zip(out) {
            *place = (self.map)(f64::from(x) + 0.5, f64::from(y) + 0.5, self.job)?;
        }
        Ok(())
    }
    fn gather(&self, taps: &[usize], ends: &[usize], weights: &[f64], acc: &mut [f64]) {
        let mut from = 0;
        for (acc, &end) in acc.as_chunks_mut::<C>().0.iter_mut().zip(ends) {
            for (&tap, &weight) in taps[from..end].iter().zip(&weights[from..end]) {
                (self.accumulate)(acc, (self.read)(tap), weight);
            }
            from = end;
        }
    }
    fn put(&self, to: &[usize], acc: &[f64]) {
        let mut write = self.write.borrow_mut();
        for (&i, acc) in to.iter().zip(acc.as_chunks::<C>().0) {
            write(i, (self.finish)(*acc));
        }
    }
}

/// Shared binary64 tap walk for persisted warps and RAW source maps.
#[allow(clippy::too_many_arguments)]
pub(crate) fn map_into<P: Copy, Q, const C: usize>(
    source: (u32, u32),
    destination: (u32, u32),
    kernel: Kernel,
    map: impl Fn(f64, f64, JobContext<'_>) -> Result<[f64; 2], String>,
    read: impl Fn(usize) -> P,
    accumulate: impl Fn(&mut [f64; C], P, f64),
    finish: impl Fn([f64; C]) -> Q,
    write: impl FnMut(usize, Q),
    job: JobContext<'_>,
) -> Result<(), String> {
    let walk = Mapped {
        map,
        read,
        accumulate,
        finish,
        write: RefCell::new(write),
        job,
    };
    let host = Hosted::<dyn Walk<f64>>::new(&walk);
    let sizes = [source.0, source.1, destination.0, destination.1];
    let answer = blood::walk_map(&sizes, kernel as i32, C, host.context(), blood::host(&job));
    host.settle(answer).map(drop)
}

/// [`map_into`] with a map Blood knows: `walk` is the export's whole call, given the context that
/// answers its taps and its writes, and its job.
pub(crate) fn walk_into<P: Copy, Q, const C: usize>(
    walk: impl FnOnce(u64, u64) -> i32,
    read: impl Fn(usize) -> P,
    accumulate: impl Fn(&mut [f64; C], P, f64),
    finish: impl Fn([f64; C]) -> Q,
    write: impl FnMut(usize, Q),
    job: JobContext<'_>,
) -> Result<(), String> {
    let samples = Mapped {
        map: |_: f64, _: f64, _: JobContext<'_>| Err("this walk has a map of its own".into()),
        read,
        accumulate,
        finish,
        write: RefCell::new(write),
        job,
    };
    let host = Hosted::<dyn Walk<f64>>::new(&samples);
    let answer = walk(host.context(), blood::host(&job));
    host.settle(answer).map(drop)
}

/// The closures of the f32 walks.
struct Tapped<P, R, A, F, W, const C: usize> {
    read: R,
    accumulate: A,
    finish: F,
    write: RefCell<W>,
    /// The batch's tapped pixels.
    samples: RefCell<Vec<P>>,
}

impl<P, R, A, F, W, const C: usize> Walk<f32> for Tapped<P, R, A, F, W, C>
where
    P: Copy,
    R: Fn(usize) -> P,
    A: Accumulate<P, C>,
    F: Fn([f32; C]) -> P,
    W: FnMut(usize, P),
{
    fn copy(&self, to: &[usize], from: &[usize]) {
        let mut write = self.write.borrow_mut();
        for (&i, &from) in to.iter().zip(from) {
            write(i, (self.read)(from));
        }
    }
    fn gather(&self, taps: &[usize], ends: &[usize], weights: &[f32], acc: &mut [f32]) {
        let mut samples = self.samples.borrow_mut();
        samples.clear();
        samples.extend(taps.iter().map(|&i| (self.read)(i)));
        self.accumulate.taps(&samples, ends, weights, acc);
    }
    fn put(&self, to: &[usize], acc: &[f32]) {
        let mut write = self.write.borrow_mut();
        for (&i, acc) in to.iter().zip(acc.as_chunks::<C>().0) {
            write(i, (self.finish)(*acc));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resample_into<P: Copy, const C: usize>(
    source: (u32, u32),
    destination: (u32, u32),
    map: &SourceMap,
    sampler: Sampler,
    read: impl Fn(usize) -> P,
    accumulate: impl Accumulate<P, C>,
    finish: impl Fn([f32; C]) -> P,
    write: impl FnMut(usize, P),
    report_progress: bool,
    precise_weights: bool,
    job: JobContext<'_>,
) -> Result<(), String> {
    resample_rows_into(
        source,
        destination,
        0..destination.1,
        map,
        sampler,
        read,
        accumulate,
        finish,
        write,
        report_progress,
        precise_weights,
        job,
    )
}

/// Rows `rows` of [`resample_into`]'s walk, its ONE body: the same per-row
/// checkpoint, `map.row_start(j)` (absolute, so a row computes identically
/// whatever range it is walked in), per-pixel `job.every(i)`, the absolute
/// destination index `di = j·dw + i` handed to `write`, and the report
/// `(j + 1)/dh` at stage 6 when `report_progress`. The uniform resample
/// (`precision_sampling::transform_image`'s uniform-source branch) walks one
/// row at a time into a tile band.
#[allow(clippy::too_many_arguments)]
pub(crate) fn resample_rows_into<P: Copy, const C: usize>(
    source: (u32, u32),
    destination: (u32, u32),
    rows: std::ops::Range<u32>,
    map: &SourceMap,
    sampler: Sampler,
    read: impl Fn(usize) -> P,
    accumulate: impl Accumulate<P, C>,
    finish: impl Fn([f32; C]) -> P,
    write: impl FnMut(usize, P),
    report_progress: bool,
    precise_weights: bool,
    job: JobContext<'_>,
) -> Result<(), String> {
    let walk = Tapped {
        read,
        accumulate,
        finish,
        write: RefCell::new(write),
        samples: RefCell::default(),
    };
    let host = Hosted::<dyn Walk<f32>>::new(&walk);
    let answer = blood::walk_resample(
        &[source.0, source.1, destination.0, destination.1],
        &[rows.start, rows.end],
        std::slice::from_ref(map),
        match sampler {
            Sampler::Nearest => -1,
            Sampler::Kernel(kernel) => kernel as i32,
        },
        u32::from(precise_weights) | u32::from(report_progress) << 1,
        C,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer).map(drop)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resize_into<P: Copy, const C: usize>(
    source: (u32, u32),
    destination: (u32, u32),
    kernel: Kernel,
    read: impl Fn(usize) -> P,
    accumulate: impl Accumulate<P, C>,
    finish: impl Fn([f32; C]) -> P,
    write: impl FnMut(usize, P),
    report_progress: bool,
    job: JobContext<'_>,
) -> Result<(), String> {
    let mut intermediate = vec![0.0; source.0 as usize * destination.1 as usize * C];
    let walk = Tapped {
        read,
        accumulate,
        finish,
        write: RefCell::new(write),
        samples: RefCell::default(),
    };
    let host = Hosted::<dyn Walk<f32>>::new(&walk);
    let answer = blood::walk_resize(
        &[source.0, source.1, destination.0, destination.1],
        kernel as i32,
        C,
        &mut intermediate,
        report_progress,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer).map(drop)
}
