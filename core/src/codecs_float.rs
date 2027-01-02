//! `codecs.rs` for the two float formats, OpenEXR ([`Exr`], [`exr_written`]) and Radiance RGBE ([`Radiance`]), and for a blur of
//! floats ([`blurred`]). What is asked of a file and every word of an answer is Blood's (`blood/exr_float.blood`,
//! `blood/radiance_hdr.blood`), which calls the crate through the handles and the addresses lent here. Here are the pixels' two
//! ends and what a panic leaves to free.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::io::{Seek, Write};
use std::marker::PhantomData;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

use doctored_codecs as c;
use doctored_codecs::DrcRuns;

use crate::codecs::{going_on, status, Lent, Number};

type Panic = Box<dyn Any + Send>;

/// An OpenEXR file that Blood reads through its handle (`exr_*` of `blood/codecs.blood`).
pub(crate) struct Exr<'a> {
    held: *mut c::DrcExr,
    file: PhantomData<&'a [u8]>,
}

impl<'a> Exr<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        // SAFETY: a slice that outlives the handle.
        let held = unsafe { c::drc_exr_new(bytes.as_ptr(), bytes.len()) };
        let file = PhantomData;
        Self { held, file }
    }

    /// A walk of Blood's over the headers.
    pub(crate) fn walked<T>(&mut self, walk: impl FnOnce(u64) -> T) -> T {
        walk(self.held as u64)
    }

    /// A walk that decodes as well, into `store`: a run of a row from the pixel at `x`, `y`, one call after another. `walk` takes
    /// the handle and what Blood hands on for `store`, whose panic goes on after it.
    pub(crate) fn decoded<T, F: FnMut(usize, usize, &[[f32; 4]])>(
        &mut self,
        store: F,
        walk: impl FnOnce(u64, u64) -> T,
    ) -> T {
        let taken = Taken {
            store: RefCell::new(store),
            panic: Cell::new(None),
        };
        let runs = DrcRuns {
            context: std::ptr::from_ref(&taken).cast_mut().cast(),
            run: take::<F>,
        };
        let answer = walk(self.held as u64, std::ptr::from_ref(&runs) as u64);
        going_on(taken.panic.take(), answer)
    }
}

impl Drop for Exr<'_> {
    fn drop(&mut self) {
        // SAFETY: made by `new`, freed once.
        unsafe { c::drc_exr_free(self.held) };
    }
}

/// What takes a decoder's pixels, and its panic.
struct Taken<F> {
    store: RefCell<F>,
    panic: Cell<Option<Panic>>,
}

// SAFETY of the two: the crate calls them while `walk` runs, with the context of this module's own `DrcRuns` and a live buffer of
// `count` pixels: `take` from one thread at a time, `give` from any, of an `F` that is `Sync`.
unsafe extern "C" fn take<F: FnMut(usize, usize, &[[f32; 4]])>(
    context: *mut c_void,
    x: usize,
    y: usize,
    count: usize,
    samples: *mut c_void,
) -> u32 {
    let (taken, run) = unsafe {
        let run = std::slice::from_raw_parts(samples.cast::<[f32; 4]>(), count);
        (&*context.cast::<Taken<F>>(), run)
    };
    match catch_unwind(AssertUnwindSafe(|| (taken.store.borrow_mut())(x, y, run))) {
        Ok(()) => c::DONE,
        Err(panic) => {
            taken.panic.set(Some(panic));
            c::REFUSED
        }
    }
}

/// What gives an encoder its pixels, and its first panic.
struct Given<F> {
    give: F,
    panic: Mutex<Option<Panic>>,
}

unsafe extern "C" fn give<N: Number, F: Fn(usize, usize, &mut [N]) + Sync>(
    context: *mut c_void,
    x: usize,
    y: usize,
    count: usize,
    samples: *mut c_void,
) -> u32 {
    let (given, run) = unsafe {
        let run = std::slice::from_raw_parts_mut(samples.cast::<N>(), count * 4);
        (&*context.cast::<Given<F>>(), run)
    };
    match catch_unwind(AssertUnwindSafe(|| (given.give)(x, y, run))) {
        Ok(()) => c::DONE,
        Err(panic) => {
            let mut first = given.panic.lock().unwrap_or_else(|e| e.into_inner());
            first.get_or_insert(panic);
            c::REFUSED
        }
    }
}

/// Lends `walk`, which is Blood's, what an OpenEXR file is written from and to: `pixels` fills a run of a row from the pixel at
/// `x`, `y`, 4 samples a pixel of the type the file is to have, halves as their bits, from any thread and several at once.
/// `walk` takes the two and hands them on (`codecs.exr_write`). A panic of either goes on after it.
pub(crate) fn exr_written<N: Number, T, F: Fn(usize, usize, &mut [N]) + Sync>(
    to: &mut (impl Write + Seek),
    pixels: F,
    walk: impl FnOnce(u64, u64) -> T,
) -> T {
    let given = Given {
        give: pixels,
        panic: Mutex::new(None),
    };
    let runs = DrcRuns {
        context: std::ptr::from_ref(&given).cast_mut().cast(),
        run: give::<N, F>,
    };
    let lent = Lent::new(to);
    let sink = lent.seeking();
    let answer = walk(
        std::ptr::from_ref(&runs) as u64,
        std::ptr::from_ref(&sink) as u64,
    );
    let panic = given.panic.into_inner().unwrap_or_else(|e| e.into_inner());
    going_on(panic.or_else(|| lent.panic()), answer)
}

/// A Radiance file that Blood reads through its handle (`radiance_*` of `blood/codecs.blood`).
pub(crate) struct Radiance<'a> {
    held: *mut c::DrcRadiance,
    file: PhantomData<&'a [u8]>,
}

impl<'a> Radiance<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        // SAFETY: a slice that outlives the handle.
        let held = unsafe { c::drc_radiance_new(bytes.as_ptr(), bytes.len()) };
        let file = PhantomData;
        Self { held, file }
    }

    pub(crate) fn walked<T>(&mut self, walk: impl FnOnce(u64) -> T) -> T {
        walk(self.held as u64)
    }
}

impl Drop for Radiance<'_> {
    fn drop(&mut self) {
        // SAFETY: made by `new`, freed once.
        unsafe { c::drc_radiance_free(self.held) };
    }
}

/// A picture of straight or premultiplied floats, 4 a pixel, blurred by the `image` crate's Gaussian of `sigma`, each channel for itself. `from`
/// fills row after row, and `to` is then given each blurred one; a panic of either goes on after it.
pub(crate) fn blurred(
    (width, height): (u32, u32),
    sigma: f32,
    from: impl Fn(usize, &mut [f32]) + Sync,
    mut to: impl FnMut(usize, &[[f32; 4]]),
) {
    fn asked<F: Fn(usize, usize, &mut [f32]) + Sync>(given: &Given<F>) -> DrcRuns {
        DrcRuns {
            context: std::ptr::from_ref(given).cast_mut().cast(),
            run: give::<f32, F>,
        }
    }
    fn handed<F: FnMut(usize, usize, &[[f32; 4]])>(taken: &Taken<F>) -> DrcRuns {
        DrcRuns {
            context: std::ptr::from_ref(taken).cast_mut().cast(),
            run: take::<F>,
        }
    }
    let given = Given {
        give: |_, y, row: &mut [f32]| from(y, row),
        panic: Mutex::new(None),
    };
    let taken = Taken {
        store: RefCell::new(|_, y, row: &[[f32; 4]]| to(y, row)),
        panic: Cell::new(None),
    };
    let (asked, handed) = (asked(&given), handed(&taken));
    // SAFETY: two sets of this module's own calls, whose contexts outlive this one.
    let answer = unsafe { c::drc_blur(width, height, sigma, &asked, &handed) };
    let panic = given.panic.into_inner().unwrap_or_else(|e| e.into_inner());
    let answer = going_on(panic.or_else(|| taken.panic.take()), answer);
    assert!(status(answer) == c::DONE, "a blur was refused its pixels");
}
