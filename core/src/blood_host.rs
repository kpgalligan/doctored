//! What a Blood kernel asks of Rust while it runs (`blood/source.blood`): the pixels, values, rows
//! and positions it reads through a caller's closure, and the taps of the spatial walks.
//!
//! The caller wraps its closures in a type with the trait for what the kernel asks ([`Pixels`],
//! [`Values`], …), puts that in a [`Hosted`], hands the kernel [`Hosted::context`] as an integer,
//! and settles the kernel's answer with [`Hosted::settle`]. A closure that refuses or panics stops
//! the kernel, which frees what it holds and answers `CANCELLED`; `settle` then answers the
//! closure's own error, or resumes its panic, so neither unwinds through Blood's frames. A kernel
//! asks for a row or a batch at a time, never for one sample.

use std::any::Any;
use std::cell::RefCell;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use crate::artwork_coverage::Extent;
use crate::blood::CANCELLED;
use crate::job_control;
use crate::merge_hdr::{FrameRows, FrameSample};
use crate::native_stream::NativeReads;

/// Pixels by row-major index.
pub(crate) trait Pixels {
    /// The pixels `start..start + out.len()`.
    fn run(&self, start: usize, out: &mut [[f32; 4]]);
    /// The pixels `at`.
    fn at(&self, at: &[usize], out: &mut [[f32; 4]]);
}

/// [`Pixels`] of a closure over one index.
pub(crate) struct Read<F>(pub(crate) F);

impl<F: Fn(usize) -> [f32; 4]> Pixels for Read<F> {
    fn run(&self, start: usize, out: &mut [[f32; 4]]) {
        for (i, p) in out.iter_mut().enumerate() {
            *p = (self.0)(start + i);
        }
    }
    fn at(&self, at: &[usize], out: &mut [[f32; 4]]) {
        for (p, &i) in out.iter_mut().zip(at) {
            *p = (self.0)(i);
        }
    }
}

/// The stored samples of the pixels `at`, four a pixel, or alphas alone.
pub(crate) type Codes<'a, P> = dyn Fn(&[usize], &mut [P]) + 'a;

/// [`Codes`] of a closure over one index.
pub(crate) fn codes<P>(read: impl Fn(usize) -> P) -> impl Fn(&[usize], &mut [P]) {
    move |at, out| {
        for (p, &i) in out.iter_mut().zip(at) {
            *p = read(i);
        }
    }
}

/// A scalar field's values `start..start + out.len()`.
pub(crate) type Values<'a> = dyn Fn(usize, &mut [f64]) + 'a;

/// Row `y` as bytes, in runs that end at the second slice's first values; answers how many.
pub(crate) type Runs<'a> = dyn Fn(u32, &mut [u8], &mut [u32]) -> usize + 'a;

/// Gives each straight sample its vignette gain of the second slice's stops.
pub(crate) type Gains<'a> = dyn Fn(&mut [[f32; 4]], &[f32]) + 'a;

/// Takes straight samples through the caller's own transfer, each one's alpha kept.
pub(crate) type Recolour<'a> = dyn Fn(&mut [[f32; 4]]) + 'a;

/// The closures of a spatial walk in the precision `W` (`blood/sampling_walk.blood` says when each
/// is asked).
pub(crate) trait Walk<W> {
    /// The source positions of destination pixels `x..x + out.len()` of row `y`.
    fn places(&self, _x: u32, _y: u32, _out: &mut [[f64; 2]]) -> Result<(), String> {
        unreachable!("this walk has a map of its own")
    }
    /// Copies source pixels `from` to destination pixels `to`.
    fn copy(&self, _to: &[usize], _from: &[usize]) {
        unreachable!("this walk weighs every pixel")
    }
    /// Adds each accumulator's taps, `ends[k - 1]..ends[k]` of `taps` and `weights`.
    fn gather(&self, taps: &[usize], ends: &[usize], weights: &[W], acc: &mut [W]);
    /// Finishes the accumulators into the destination pixels `to`.
    fn put(&self, to: &[usize], acc: &[W]);
}

/// A stream's next pixels into the slice, from its first when the flag is set; answers how many,
/// fewer than all where the stream ends.
pub(crate) type Stream<'a> = dyn Fn(bool, &mut [[f32; 4]]) -> usize + 'a;

/// [`Stream`] over a plane that `pixels` iterates afresh for each pass.
pub(crate) fn streamed<I: Iterator<Item = [f32; 4]>>(
    pixels: impl Fn() -> I,
) -> impl Fn(bool, &mut [[f32; 4]]) -> usize {
    let pass: RefCell<Option<I>> = RefCell::new(None);
    move |again, out| {
        let mut pass = pass.borrow_mut();
        if again {
            *pass = None;
        }
        let pass = pass.get_or_insert_with(&pixels);
        let mut count = 0;
        for (slot, pixel) in out.iter_mut().zip(pass) {
            *slot = pixel;
            count += 1;
        }
        count
    }
}

/// Canvas row `y` of frame `frame` of a stack: straight RGBA, zeros where the frame has no pixel.
pub(crate) type Frames<'a> = dyn Fn(usize, u32, &mut [[f32; 4]]) + 'a;

/// Row `y` of a CMYK image: four inks and alpha a pixel.
pub type Inks<'a> = dyn Fn(u32, &mut [[u16; 5]]) + 'a;

/// Row `r` of a plate's crop, straight and unit.
pub(crate) type PlateRows<'a> = dyn Fn(u32, &mut [[f32; 4]]) -> Result<(), String> + 'a;

/// Row `y` of a tile plane, as its samples' bytes.
pub(crate) type TileRows<'a> = dyn Fn(u32, &mut [u8]) -> Result<(), String> + 'a;

/// Takes a component: its canvas pixels in discovery order and its inclusive bounds.
pub(crate) type Components<'a> = dyn Fn(&[u32], [u32; 4]) + 'a;

/// Takes a path's vertices.
pub(crate) type Points<'a> = dyn Fn(&[[f32; 2]]) + 'a;

/// Takes a generated stroke: its colour, its alpha and its dabs.
pub(crate) type Strokes<'a> = dyn Fn(&[f32], f32, &[[f64; 4]]) -> Result<(), String> + 'a;

/// Lists of a kernel's result whose lengths its caller could not know; the export says what each holds.
#[derive(Default)]
pub(crate) struct Lists {
    pub(crate) bytes: Vec<u8>,
    pub(crate) counts: Vec<usize>,
    pub(crate) numbers: Vec<f64>,
    pub(crate) points: Vec<[f64; 2]>,
}

/// Takes a kernel's [`Lists`].
pub(crate) type TakeLists<'a> = dyn Fn(Lists) + 'a;

impl Lists {
    /// `kernel`'s answer for the context it hands its lists to, and the lists.
    pub(crate) fn taken(kernel: impl FnOnce(u64) -> i32) -> Result<(i32, Lists), String> {
        let (answer, [lists]) = Lists::taken_by(|[context]| kernel(context))?;
        Ok((answer, lists))
    }

    /// The same of a kernel with `N` contexts, each with lists of its own.
    pub(crate) fn taken_by<const N: usize>(
        kernel: impl FnOnce([u64; N]) -> i32,
    ) -> Result<(i32, [Lists; N]), String> {
        let lists: [RefCell<Lists>; N] = std::array::from_fn(|_| RefCell::default());
        let takes: [_; N] = std::array::from_fn(|i| {
            let lists = &lists[i];
            move |given: Lists| *lists.borrow_mut() = given
        });
        let hosts: [_; N] = std::array::from_fn(|i| Hosted::<TakeLists>::new(&takes[i]));
        let answer = kernel(std::array::from_fn(|i| hosts[i].context()));
        for host in hosts {
            host.settle(answer)?;
        }
        Ok((answer, lists.map(RefCell::into_inner)))
    }

    /// The pieces of the bytes, each ending where `counts` says.
    pub(crate) fn pieces(&self) -> impl Iterator<Item = &[u8]> {
        let mut from = 0;
        self.counts.iter().map(move |&end| {
            let piece = &self.bytes[from..end];
            from = end;
            piece
        })
    }

    /// The pieces as texts (`blood/refusal.blood`'s `texts_handed`).
    pub(crate) fn texts(&self) -> Vec<String> {
        let text = |piece: &[u8]| String::from_utf8_lossy(piece).into_owned();
        self.pieces().map(text).collect()
    }

    /// The bytes a kernel that only hands them over hands over; none when it hands over nothing.
    pub(crate) fn bytes(kernel: impl FnOnce(u64) -> i32) -> Vec<u8> {
        // Taking a list refuses nothing.
        Lists::taken(kernel).map_or_else(|_| Vec::new(), |(_, lists)| lists.bytes)
    }

    /// The texts a kernel hands over one at a time, as it finds them (`psd_paths.say`): a list of them in Blood would be held beside
    /// this one.
    pub(crate) fn each_text(out: &mut Vec<String>, kernel: impl FnOnce(u64) -> i32) -> i32 {
        let out = RefCell::new(out);
        let take = |given: Lists| {
            out.borrow_mut().push(worded(given.bytes));
        };
        let host = Hosted::<TakeLists>::new(&take);
        let answer = kernel(host.context());
        // Taking a text refuses nothing.
        host.settle(answer).unwrap_or(CANCELLED)
    }

    /// The text such a kernel hands over (`blood/refusal.blood`'s `handed`).
    pub(crate) fn text(kernel: impl FnOnce(u64) -> i32) -> String {
        worded(Lists::bytes(kernel))
    }
}

/// A text a kernel hands over, whole or in pieces (`blood/psd_paths.blood`'s `pieced`): a sentence's own words and what stands between them by
/// turns. A document keeps some of these and counts the room they have, so one in pieces is laid down as `format!` lays it: twice the
/// words first, or nothing for a few of them after an opening value, and each piece in its turn.
fn worded(bytes: Vec<u8>) -> String {
    const BETWEEN: u8 = 0xFF;
    if !bytes.contains(&BETWEEN) {
        return String::from_utf8(bytes).unwrap_or_default();
    }
    let pieces: Vec<&str> = bytes
        .split(|&b| b == BETWEEN)
        .map(|piece| std::str::from_utf8(piece).unwrap_or_default())
        .collect();
    let words: usize = pieces.iter().step_by(2).map(|piece| piece.len()).sum();
    let few = pieces[0].is_empty() && words < 16;
    let mut out = String::with_capacity(if few { 0 } else { 2 * words });
    for piece in pieces {
        out.push_str(piece);
    }
    out
}

/// The bytes of a stored file at an offset, or why they cannot be read.
pub(crate) type Stored<'a> = dyn Fn(u64, &mut [u8]) -> Result<(), String> + 'a;

/// Exactly so many bytes of a file at an offset, or `None`.
pub(crate) type SpanReader<'a> = dyn FnMut(u64, usize) -> Option<Vec<u8>> + 'a;

/// A [`SpanReader`] with the span it last read, until the kernel takes it.
struct Spans<'a> {
    read: RefCell<&'a mut SpanReader<'a>>,
    kept: RefCell<Vec<u8>>,
}

/// `kernel`'s answer for the context it reads a file through; resumes a panic of `read`.
pub(crate) fn reading<'a>(read: &'a mut SpanReader<'a>, kernel: impl FnOnce(u64) -> i32) -> i32 {
    let spans = Spans {
        read: RefCell::new(read),
        kept: RefCell::default(),
    };
    let host = Hosted::new(&spans);
    let answer = kernel(host.context());
    // A reader answers `None`, never a refusal.
    host.settle(answer).unwrap_or(CANCELLED)
}

/// `kernel`'s answer for the `refusal` it is handed, or the sentence it refused with (`blood/refusal.blood`).
pub(crate) fn refusable(kernel: impl FnOnce(u64) -> i32) -> Result<i32, String> {
    let host = Hosted::new(&());
    let answer = kernel(host.context());
    host.settle(answer)
}

/// A layer's pixels through its document's own profile, a run at a time.
pub(crate) trait Transfer {
    /// The pixels `at` as PCS XYZ.
    fn pcs(&self, _at: &[usize], _out: &mut [[f64; 3]]) {
        unreachable!("this kernel asks for curves alone")
    }
    /// The profile's linear components, encoded.
    fn encoded(&self, _linear: &[[f64; 3]], _out: &mut [[f32; 3]]) {
        unreachable!("this kernel writes no pixels of the document")
    }
    /// Encoded components as the profile's linear ones.
    fn decoded(&self, _code: &[[f32; 3]], _out: &mut [[f64; 3]]) {
        unreachable!("this kernel reads no codes")
    }
}

enum Failure {
    Refused(String),
    Panicked(Box<dyn Any + Send>),
}

/// A kernel's callbacks for one call, and what stopped them.
pub(crate) struct Hosted<'a, T: ?Sized> {
    calls: &'a T,
    failure: RefCell<Option<Failure>>,
}

impl<'a, T: ?Sized> Hosted<'a, T> {
    pub(crate) fn new(calls: &'a T) -> Self {
        Hosted {
            calls,
            failure: RefCell::new(None),
        }
    }

    /// The integer the kernel hands back; it is good while `self` is.
    pub(crate) fn context(&self) -> u64 {
        std::ptr::from_ref(self) as usize as u64
    }

    /// The kernel's `answer` as a result: `Ok` of a status that is not `CANCELLED`.
    pub(crate) fn settle(self, answer: i32) -> Result<i32, String> {
        match self.failure.into_inner() {
            Some(Failure::Panicked(payload)) => resume_unwind(payload),
            Some(Failure::Refused(why)) => Err(why),
            None if answer == CANCELLED => Err(job_control::CANCELLED.into()),
            None => Ok(answer),
        }
    }

    /// What a closure refused with, for a kernel that has more than one `Hosted`; resumes a panic.
    pub(crate) fn failed(self) -> Option<String> {
        match self.failure.into_inner()? {
            Failure::Panicked(payload) => resume_unwind(payload),
            Failure::Refused(why) => Some(why),
        }
    }

    pub(crate) fn call(&self, work: impl FnOnce(&T) -> Result<(), String>) -> i32 {
        let failure = match catch_unwind(AssertUnwindSafe(|| work(self.calls))) {
            Ok(Ok(())) => return 1,
            Ok(Err(why)) => Failure::Refused(why),
            Err(payload) => Failure::Panicked(payload),
        };
        *self.failure.borrow_mut() = Some(failure);
        0
    }
}

/// A slice Blood lends for the call; an empty one may have no address.
///
/// # Safety
/// `at` is NULL or `len` readable values that outlive the call.
pub(crate) unsafe fn lent<'a, T>(at: *const T, len: usize) -> &'a [T] {
    if len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(at, len) }
    }
}

/// [`lent`], to write.
///
/// # Safety
/// As [`lent`]'s, and nothing else reaches the values during the call.
pub(crate) unsafe fn lent_mut<'a, T>(at: *mut T, len: usize) -> &'a mut [T] {
    if len == 0 {
        &mut []
    } else {
        unsafe { std::slice::from_raw_parts_mut(at, len) }
    }
}

/// The `Hosted` behind a context.
///
/// # Safety
/// `context` came from [`Hosted::context`] of a `Hosted<T>` that outlives the call.
pub(crate) unsafe fn hosted<'a, 'b: 'a, T: ?Sized + 'b>(context: u64) -> &'a Hosted<'b, T> {
    unsafe { &*(context as usize as *const Hosted<T>) }
}

// Each of these is `blood/source.blood`'s service function of the same name; it answers 1, or 0 when
// the closure refused or panicked. SAFETY, for all: only this crate makes the contexts, each kernel is
// handed the kind its exports name (`blood::exports!`'s callers), and Blood lends each slice for the
// call alone, the mutable ones disjoint from the rest.

#[no_mangle]
extern "C" fn drb_host_pixels(context: u64, start: u64, out: *mut [f32; 4], len: usize) -> i32 {
    let (host, out) = unsafe { (hosted::<dyn Pixels>(context), lent_mut(out, len)) };
    host.call(|read| {
        read.run(start as usize, out);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_pixels_at(
    context: u64,
    at: *const usize,
    count: usize,
    out: *mut [f32; 4],
    len: usize,
) -> i32 {
    let host = unsafe { hosted::<dyn Pixels>(context) };
    let (at, out) = unsafe { (lent(at, count), lent_mut(out, len)) };
    host.call(|read| {
        read.at(at, out);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_values(context: u64, start: u64, out: *mut f64, len: usize) -> i32 {
    let (host, out) = unsafe { (hosted::<Values>(context), lent_mut(out, len)) };
    host.call(|read| {
        read(start as usize, out);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_runs(
    context: u64,
    y: u32,
    out: *mut u8,
    len: usize,
    ends: *mut u32,
    most: usize,
    count: &mut u64,
) -> i32 {
    let host = unsafe { hosted::<Runs>(context) };
    let (out, ends) = unsafe { (lent_mut(out, len), lent_mut(ends, most)) };
    host.call(|row| {
        *count = row(y, out, ends) as u64;
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_places(context: u64, x: u32, y: u32, out: *mut [f64; 2], len: usize) -> i32 {
    let (host, out) = unsafe { (hosted::<dyn Walk<f64>>(context), lent_mut(out, len)) };
    host.call(|walk| walk.places(x, y, out))
}

#[no_mangle]
extern "C" fn drb_host_copy(
    context: u64,
    to: *const usize,
    count: usize,
    from: *const usize,
    len: usize,
) -> i32 {
    let host = unsafe { hosted::<dyn Walk<f32>>(context) };
    let (to, from) = unsafe { (lent(to, count), lent(from, len)) };
    host.call(|walk| {
        walk.copy(to, from);
        Ok(())
    })
}

/// [`Walk::gather`] and [`Walk::put`] in one precision.
macro_rules! walk_calls {
    ($gather:ident, $put:ident, $weight:ty) => {
        #[no_mangle]
        extern "C" fn $gather(
            context: u64,
            taps: *const usize,
            count: usize,
            ends: *const usize,
            pixels: usize,
            weights: *const $weight,
            weighed: usize,
            acc: *mut $weight,
            len: usize,
        ) -> i32 {
            let host = unsafe { hosted::<dyn Walk<$weight>>(context) };
            let (taps, ends) = unsafe { (lent(taps, count), lent(ends, pixels)) };
            let (weights, acc) = unsafe { (lent(weights, weighed), lent_mut(acc, len)) };
            host.call(|walk| {
                walk.gather(taps, ends, weights, acc);
                Ok(())
            })
        }

        #[no_mangle]
        extern "C" fn $put(
            context: u64,
            to: *const usize,
            count: usize,
            acc: *const $weight,
            len: usize,
        ) -> i32 {
            let host = unsafe { hosted::<dyn Walk<$weight>>(context) };
            let (to, acc) = unsafe { (lent(to, count), lent(acc, len)) };
            host.call(|walk| {
                walk.put(to, acc);
                Ok(())
            })
        }
    };
}

walk_calls!(drb_host_gather32, drb_host_put32, f32);
walk_calls!(drb_host_gather64, drb_host_put64, f64);

#[no_mangle]
extern "C" fn drb_host_gain(
    context: u64,
    rgb: *mut [f32; 4],
    len: usize,
    stops: *const f32,
    count: usize,
) -> i32 {
    let host = unsafe { hosted::<Gains>(context) };
    let (rgb, stops) = unsafe { (lent_mut(rgb, len), lent(stops, count)) };
    host.call(|gain| {
        gain(rgb, stops);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_recolour(context: u64, rgba: *mut [f32; 4], len: usize) -> i32 {
    let (host, rgba) = unsafe { (hosted::<Recolour>(context), lent_mut(rgba, len)) };
    host.call(|recolour| {
        recolour(rgba);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_stream(
    context: u64,
    again: bool,
    out: *mut [f32; 4],
    len: usize,
    count: &mut u64,
) -> i32 {
    let (host, out) = unsafe { (hosted::<Stream>(context), lent_mut(out, len)) };
    host.call(|next| {
        *count = next(again, out) as u64;
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_frame_row(
    context: u64,
    frame: u64,
    y: u32,
    out: *mut [f32; 4],
    len: usize,
) -> i32 {
    let (host, out) = unsafe { (hosted::<Frames>(context), lent_mut(out, len)) };
    host.call(|read| {
        read(frame as usize, y, out);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_tile_row(context: u64, y: u32, row: *mut u8, len: usize) -> i32 {
    let (host, row) = unsafe { (hosted::<TileRows>(context), lent_mut(row, len)) };
    host.call(|fill| fill(y, row))
}

#[no_mangle]
extern "C" fn drb_host_plate_row(context: u64, r: u64, out: *mut [f32; 4], len: usize) -> i32 {
    let (host, out) = unsafe { (hosted::<PlateRows>(context), lent_mut(out, len)) };
    host.call(|row| row(r as u32, out))
}

#[no_mangle]
extern "C" fn drb_host_component(
    context: u64,
    pixels: *const u32,
    count: usize,
    bounds: *const u32,
    four: usize,
) -> i32 {
    let host = unsafe { hosted::<Components>(context) };
    let (pixels, bounds) = unsafe { (lent(pixels, count), lent(bounds, four)) };
    host.call(|found| {
        found(pixels, [bounds[0], bounds[1], bounds[2], bounds[3]]);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_points(context: u64, points: *const [f32; 2], count: usize) -> i32 {
    let (host, points) = unsafe { (hosted::<Points>(context), lent(points, count)) };
    host.call(|take| {
        take(points);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_lists(
    context: u64,
    bytes: *const u8,
    byte_count: usize,
    counts: *const usize,
    count_count: usize,
    numbers: *const f64,
    number_count: usize,
    points: *const [f64; 2],
    point_count: usize,
) -> i32 {
    let host = unsafe { hosted::<TakeLists>(context) };
    let (bytes, counts) = unsafe { (lent(bytes, byte_count), lent(counts, count_count)) };
    let (numbers, points) = unsafe { (lent(numbers, number_count), lent(points, point_count)) };
    host.call(|take| {
        take(Lists {
            bytes: bytes.to_vec(),
            counts: counts.to_vec(),
            numbers: numbers.to_vec(),
            points: points.to_vec(),
        });
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_stroke(
    context: u64,
    color: *const f32,
    planes: usize,
    alpha: f32,
    dabs: *const [f64; 4],
    count: usize,
) -> i32 {
    let host = unsafe { hosted::<Strokes>(context) };
    let (color, dabs) = unsafe { (lent(color, planes), lent(dabs, count)) };
    host.call(|take| take(color, alpha, dabs))
}

#[no_mangle]
extern "C" fn drb_host_pcs(
    context: u64,
    at: *const usize,
    count: usize,
    out: *mut [f64; 3],
    len: usize,
) -> i32 {
    let host = unsafe { hosted::<dyn Transfer>(context) };
    let (at, out) = unsafe { (lent(at, count), lent_mut(out, len)) };
    host.call(|transfer| {
        transfer.pcs(at, out);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_encoded(
    context: u64,
    linear: *const [f64; 3],
    count: usize,
    out: *mut [f32; 3],
    len: usize,
) -> i32 {
    let host = unsafe { hosted::<dyn Transfer>(context) };
    let (linear, out) = unsafe { (lent(linear, count), lent_mut(out, len)) };
    host.call(|transfer| {
        transfer.encoded(linear, out);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_decoded(
    context: u64,
    code: *const [f32; 3],
    count: usize,
    out: *mut [f64; 3],
    len: usize,
) -> i32 {
    let host = unsafe { hosted::<dyn Transfer>(context) };
    let (code, out) = unsafe { (lent(code, count), lent_mut(out, len)) };
    host.call(|transfer| {
        transfer.decoded(code, out);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_inks(context: u64, y: u32, out: *mut [u16; 5], len: usize) -> i32 {
    let (host, out) = unsafe { (hosted::<Inks>(context), lent_mut(out, len)) };
    host.call(|row| {
        row(y, out);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_exposed_row(
    context: u64,
    frame: u64,
    y: u32,
    out: *mut FrameSample,
    len: usize,
) -> i32 {
    let (host, out) = unsafe { (hosted::<dyn FrameRows>(context), lent_mut(out, len)) };
    host.call(|rows| {
        rows.row(frame as usize, y, out);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_span_bytes(context: u64, offset: u64, out: *mut u8, len: usize) -> i32 {
    let (host, out) = unsafe { (hosted::<Stored>(context), lent_mut(out, len)) };
    host.call(|read| read(offset, out))
}

#[no_mangle]
extern "C" fn drb_host_refuse(refusal: u64, why: *const u8, len: usize) -> i32 {
    let (host, why) = unsafe { (hosted::<()>(refusal), lent(why, len)) };
    host.call(|()| Err(String::from_utf8_lossy(why).into_owned()))
}

#[no_mangle]
extern "C" fn drb_host_find_span(context: u64, offset: u64, length: u64, found: &mut bool) -> i32 {
    let host = unsafe { hosted::<Spans>(context) };
    host.call(|spans| {
        let span = (*spans.read.borrow_mut())(offset, length as usize);
        *found = span.is_some();
        *spans.kept.borrow_mut() = span.unwrap_or_default();
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_take_span(context: u64, out: *mut u8, len: usize) -> i32 {
    let (host, out) = unsafe { (hosted::<Spans>(context), lent_mut(out, len)) };
    host.call(|spans| {
        out.copy_from_slice(&spans.kept.take());
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_native_read(
    context: u64,
    at: u64,
    ahead: bool,
    out: *mut u8,
    len: usize,
) -> i32 {
    let (host, out) = unsafe { (hosted::<NativeReads>(context), lent_mut(out, len)) };
    host.call(|reads| reads.read(at, ahead, out))
}

#[no_mangle]
extern "C" fn drb_host_native_take(context: u64, at: u64, length: u64, place: &mut u64) -> i32 {
    let host = unsafe { hosted::<NativeReads>(context) };
    host.call(|reads| {
        *place = reads.take(at, length as usize)? as u64;
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_native_taken(context: u64, place: u64, out: *mut u8, len: usize) -> i32 {
    let (host, out) = unsafe { (hosted::<NativeReads>(context), lent_mut(out, len)) };
    host.call(|reads| {
        out.copy_from_slice(&reads.taken(place as usize)[..out.len()]);
        Ok(())
    })
}

#[no_mangle]
extern "C" fn drb_host_native_is_text(context: u64, place: u64, valid: &mut bool) -> i32 {
    let host = unsafe { hosted::<NativeReads>(context) };
    host.call(|reads| {
        *valid = std::str::from_utf8(reads.taken(place as usize)).is_ok();
        Ok(())
    })
}

/// A [`Codes`] reader of one sample type.
macro_rules! codes_calls {
    ($($name:ident: $sample:ty),*) => {
        $(#[no_mangle]
        extern "C" fn $name(
            context: u64,
            at: *const usize,
            count: usize,
            out: *mut $sample,
            len: usize,
        ) -> i32 {
            let host = unsafe { hosted::<Codes<$sample>>(context) };
            let (at, out) = unsafe { (lent(at, count), lent_mut(out, len)) };
            host.call(|read| {
                read(at, out);
                Ok(())
            })
        })*
    };
}

codes_calls!(drb_host_codes8: [u8; 4], drb_host_codes16: [u16; 4], drb_host_alphas: u16);

// The two sorts `blood/artwork_coverage.blood` leaves to Rust: `sort_unstable_by` puts equal keys in an order of its
// own, and an outline's clusters, their charge and their checkpoints follow it. A comparison of numbers cannot panic.

/// `order`, indices into `edges`, by each edge's top.
#[no_mangle]
extern "C" fn drb_host_sort_tops(
    edges: *const [[f64; 2]; 2],
    count: usize,
    order: *mut u32,
    len: usize,
) -> i32 {
    let (edges, order) = unsafe { (lent(edges, count), lent_mut(order, len)) };
    let top = |i: u32| {
        let [a, b] = edges[i as usize];
        a[1].min(b[1])
    };
    order.sort_unstable_by(|&a, &b| top(a).total_cmp(&top(b)));
    1
}

/// A row's loops' x-extents, by where each starts.
#[no_mangle]
extern "C" fn drb_host_sort_extents(extents: *mut Extent, len: usize) -> i32 {
    let extents = unsafe { lent_mut(extents, len) };
    extents.sort_unstable_by(|a, b| a.lo.total_cmp(&b.lo));
    1
}

/// The `image` crate's Triangle resize of 8-bit samples, for `blood/plane_blur.blood`: `sizes` are
/// the source's width and height, then `out`'s. Answers 0 when a size does not fit its samples.
#[no_mangle]
extern "C" fn drb_host_resize8(
    source: *const u8,
    count: usize,
    sizes: *const u32,
    four: usize,
    out: *mut u8,
    len: usize,
) -> i32 {
    let (source, sizes) = unsafe { (lent(source, count), lent(sizes, four)) };
    let out = unsafe { lent_mut(out, len) };
    let resized = catch_unwind(AssertUnwindSafe(|| {
        let image = image::ImageBuffer::<image::Luma<u8>, _>::from_raw(sizes[0], sizes[1], source)?;
        let triangle = image::imageops::FilterType::Triangle;
        let small = image::imageops::resize(&image, sizes[2], sizes[3], triangle).into_raw();
        (small.len() == out.len()).then(|| out.copy_from_slice(&small))
    }));
    i32::from(matches!(resized, Ok(Some(()))))
}
