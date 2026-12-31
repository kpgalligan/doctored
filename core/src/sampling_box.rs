//! The ONE clamped-edge sliding box sum, streamed a row at a
//! time. `BoxRows` takes input rows in order (`push`) and hands back output
//! rows in order (`emit`) as soon as the rows they read are in, holding only a
//! ring of `min(2r+2, h)` horizontal sums and one running column — never a
//! whole n×8 plane. That is what lets Reduce Noise's guided filter keep its
//! binary64 window statistics at 24 MP: each of its box sums is a ring, and a
//! later stage consumes a row the moment the earlier one emits it.
//!
//! The arithmetic is the whole-plane box sum's, bit for bit, and must stay so:
//! every Reduce Noise and Box Blur output is pinned against it
//! (`tests/banded_reduce_noise.rs`). Each horizontal row is seeded `0.0`
//! plus the `2r+1` clamped reads in order, then slides by subtracting the
//! sample that leaves and adding the one that enters; the column is seeded
//! `0.0` plus the `2r+1` clamped horizontal rows in order, then slides by
//! adding the DIFFERENCE `H[add] − H[drop]` (difference first — summing the
//! two separately rounds differently). Re-seeding per row and once per plane
//! bounds the drift by one line rather than the whole plane.
//!
//! Why `2r + 2` ring rows: when output row `y` is emitted the column reads
//! input rows `y − 1 − r` (dropped) through `y + r` (added), `2r + 2` rows.
//! The next push writes row `y + r + 1` into the slot of row `y − r − 1`
//! only once `y` has been emitted, so no live row is ever overwritten; `push`
//! refuses rather than corrupting if a caller breaks that order.
//!
//! The window may be offset (`BoxRows::window`, `box_sum_window`): output
//! `(x, y)` sums inputs `x − before ..= x + after` by `y − before ..= y +
//! after`, seeded in the order `−before ..= after`, sliding by dropping `x − 1
//! − before` and adding `x + after`, on a ring of `min(before + after + 2, h)`
//! rows. The inner glow's two-pass box of an EVEN width `2m` is one `(m, m −
//! 1)` pass then one `(m − 1, m)` pass, so the pair is centred (#2). With
//! `before == after == r` every read, sum and order is the symmetric box's, so
//! `box_sum` is the `window` form at `(r, r)`, bit for bit.
//! [`box_pair`] is that two-pass box, shared by the inner glow's law and the
//! Smooth bevels' (`style_bevel_smooth`, #2).
//!
//! The sums are Blood's (`blood/sampling_box.blood`); the rings are allocated here.
use crate::blood;
use crate::blood_host::{Hosted, Values};
use crate::job_control::JobContext;
use crate::precision_image::reserved_vec;

/// Where a stream stands, as Blood keeps it.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Rows {
    w: usize,
    h: usize,
    before: usize,
    after: usize,
    slots: usize,
    pushed: usize,
    emitted: usize,
}

/// A stream's answer as a result: Blood's `Refused` past the statuses every kernel has.
pub(crate) fn checked(answer: i32) -> Result<(), String> {
    match answer {
        3 => Err("box sum received more rows than its plane holds".into()),
        4 => Err("box sum row pushed before the row it replaces was emitted".into()),
        5 => Err("box sum row emitted before its input rows".into()),
        6 => Err("box sum needs a non-empty plane".into()),
        _ => blood::finished(answer),
    }
}

/// `len` zeros, what a box sum's memory starts as.
pub(crate) fn zeros(len: usize) -> Result<Vec<f64>, String> {
    let mut out: Vec<f64> = reserved_vec(len)?;
    out.resize(len, 0.0);
    Ok(out)
}

/// [`checked`] of a kernel that read through `host`.
fn settled(host: Hosted<Values>, answer: i32) -> Result<(), String> {
    checked(host.settle(answer)?)
}

/// A streamed clamped-edge box sum over a `w × h` scalar field, reading
/// `before` samples behind and `after` ahead on each axis (`r`, `r` for the
/// symmetric box of radius `r`).
pub(crate) struct BoxRows {
    rows: Rows,
    ring: Vec<f64>,
    column: Vec<f64>,
    /// The input row being pushed.
    line: Vec<f64>,
}

impl BoxRows {
    /// The offset window: rows and columns `y − before ..= y + after`; `w, h ≥ 1`.
    /// Allocates `min(before + after + 2, h)` ring rows and the column row.
    pub(crate) fn window(w: usize, h: usize, before: usize, after: usize) -> Result<Self, String> {
        if w == 0 || h == 0 {
            return Err("box sum needs a non-empty plane".into());
        }
        let mut rows = Rows::default();
        blood::box_window(w, h, before, after, &mut rows);
        let len = rows
            .slots
            .checked_mul(w)
            .ok_or("could not allocate precision output")?;
        Ok(Self {
            rows,
            ring: zeros(len)?,
            column: zeros(w)?,
            line: zeros(w)?,
        })
    }

    /// The numbers one symmetric box sum's ring holds: `min(2r+2, h)` rows, what a kernel that streams
    /// several is lent for each.
    pub(crate) fn ring_len(w: usize, h: usize, r: usize) -> usize {
        let mut out = 0;
        blood::box_ring_len(w, h, r, &mut out);
        out
    }

    /// What a symmetric `window` allocates: `(min(2r+2, h) + 1)·w·8`, saturating. The row being pushed, `w·8` more,
    /// is the plans' bookkeeping.
    pub(crate) fn bytes(w: u64, h: u64, r: u64) -> u64 {
        r.saturating_mul(2)
            .saturating_add(2)
            .min(h)
            .saturating_add(1)
            .saturating_mul(w)
            .saturating_mul(8)
    }

    /// Whether the next output row can be emitted: every input row it reads
    /// (through `min(y + after, h − 1)`) is in.
    pub(crate) fn ready(&self) -> bool {
        let mut out = false;
        blood::box_ready(std::slice::from_ref(&self.rows), &mut out);
        out
    }

    /// Horizontal sum of input row `pushed`; `read` takes the ABSOLUTE index
    /// `row·w + x`.
    pub(crate) fn push(
        &mut self,
        read: impl Fn(usize) -> f64,
        job: JobContext<'_>,
    ) -> Result<(), String> {
        let row = self.rows.pushed * self.rows.w;
        if self.rows.pushed < self.rows.h {
            for (x, value) in self.line.iter_mut().enumerate() {
                *value = read(row + x);
            }
        }
        let host = blood::host(&job);
        checked(blood::box_push(
            &mut self.rows,
            &self.line,
            &mut self.ring,
            host,
        ))
    }

    /// Output row `emitted`: the running column, valid until the next call.
    pub(crate) fn emit(&mut self, job: JobContext<'_>) -> Result<&[f64], String> {
        let host = blood::host(&job);
        checked(blood::box_emit(
            &mut self.rows,
            &self.ring,
            &mut self.column,
            host,
        ))?;
        Ok(&self.column)
    }
}

/// The whole plane over the offset window `−before ..= after` on each axis: every row pushed and emitted in order,
/// collecting the `w·h` sums (Blood's `box_sum`, for the tests).
pub(crate) fn box_sum_window(
    read: impl Fn(usize) -> f64,
    w: usize,
    h: usize,
    before: usize,
    after: usize,
    job: JobContext<'_>,
) -> Result<Vec<f64>, String> {
    let mut rows = BoxRows::window(w, h, before, after)?;
    let mut out = zeros(w * h)?;
    let field = field(read);
    let host = Hosted::<Values>::new(&field);
    let answer = blood::box_sum(
        std::slice::from_ref(&rows.rows),
        &mut rows.ring,
        &mut rows.column,
        &mut out,
        host.context(),
        blood::host(&job),
    );
    settled(host, answer)?;
    Ok(out)
}

/// What Blood's `box_pair` borrows at `width` over a `w × h` plane: zeros, and `out` its answer.
pub(crate) struct PairMemory {
    pub(crate) ring: Vec<f64>,
    pub(crate) column: Vec<f64>,
    pub(crate) pass: Vec<f64>,
    pub(crate) out: Vec<f64>,
}

impl PairMemory {
    /// Nothing at a width of 0, where no pair runs.
    pub(crate) fn new(w: usize, h: usize, width: u32) -> Result<Self, String> {
        let some = |len: usize| zeros(if width == 0 { 0 } else { len });
        Ok(Self {
            ring: some((width as usize + 1).min(h) * w)?,
            column: some(w)?,
            pass: some(w * h)?,
            out: some(w * h)?,
        })
    }
}

/// `read` a row at a time.
fn field(read: impl Fn(usize) -> f64) -> impl Fn(usize, &mut [f64]) {
    move |start, out| {
        for (i, value) in out.iter_mut().enumerate() {
            *value = read(start + i);
        }
    }
}

/// Two passes of a `width`-wide box over `read(i)` (`i` the absolute index
/// `row·w + x`), each divided by `width²`: per axis the triangle `(width −
/// |j|) / width²`, unit sum, edge-clamped. An odd width `2k + 1` is the `(k,
/// k)` window twice; an even width `2m` is `(m, m − 1)` then `(m − 1, m)`, so
/// the pair is centred. The sums are [`box_sum_window`]'s, the crate's one
/// sliding box sum (the master); the law runners' `box_pair`
/// (`scripts/photoshop-probe/inner_glow_578_law_fit.py`) is the model it
/// mirrors. `width ≥ 1`. Reports per output row at stage 6 as the Gaussian
/// it replaced did (`gaussian_plane::feather`): the first pass over `0 ..
/// 1/2` of `job`'s range, the second over `1/2 .. 1`.
pub(crate) fn box_pair(
    read: impl Fn(usize) -> f64,
    w: usize,
    h: usize,
    width: u32,
    job: JobContext<'_>,
) -> Result<Vec<f64>, String> {
    if w == 0 || h == 0 {
        return Err("box sum needs a non-empty plane".into());
    }
    let mut memory = PairMemory::new(w, h, width)?;
    let field = field(read);
    let host = Hosted::<Values>::new(&field);
    let answer = blood::box_pair(
        w,
        h,
        width,
        &mut memory.ring,
        &mut memory.column,
        &mut memory.pass,
        &mut memory.out,
        host.context(),
        blood::host(&job),
    );
    settled(host, answer)?;
    Ok(memory.out)
}
