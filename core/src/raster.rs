//! `Raster` — a byte layer's pixels or a coverage plane as ONE handle of 8 bytes: what `LayerRaster` (`[u8; 4]`) and `GrayRaster`
//! (`u8`) share. Each of those modules has its own contract, constructors and sentences; this one the block, the identity, the
//! operations that are the same a sample wide or four, and the reads in place.
//!
//! **The block** (`block::Kind::Raster`, body [`Held`]) has one child: the block of a `TilePlane`, or a foreign block around the
//! `Arc` of a picture in one piece, which lends Blood its samples. The operations are Blood's (`blood/raster.blood`), one body over
//! both forms. What Rust reads in place it reads through the body, whose first fields are a `TilePlane`'s own, so a tiled raster
//! lends its plane and nothing is looked up twice.
//!
//! **Identity** is the block: clones share it, every writer makes a new one, and a [`RasterKey`] is a weak handle, which no later
//! block's address can be taken for while the key is held.
//!
//! **What a raster knows of its alpha** is in the body, answered once ([`Once`]) and shared by every clone; a new identity starts
//! with nothing known.

use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use crate::block::{Block, Kind, Nursery, WeakBlock};
use crate::blood;
use crate::blood_host::refusable;
use crate::job_control::JobContext;
use crate::pixels::Buffer;
use crate::precision_image::reserved_vec;
use crate::resources::Inventory;
use crate::tile_store::{bytes_of, bytes_of_mut, zeroed, RowSegments, Sample, TilePlane};

/// A shared, immutable raster of samples `S`, whose pictures in one piece are `Buffer<u8, N>`: `N` is the bytes of an `S`.
#[repr(transparent)]
pub struct Raster<S: Sample, const N: usize> {
    block: Block,
    samples: PhantomData<S>,
}

const _: () = assert!(size_of::<Option<Raster<u8, 1>>>() == 8);

impl<S: Sample, const N: usize> Clone for Raster<S, N> {
    fn clone(&self) -> Self {
        Self::of(self.block.clone())
    }
}

/// `raster.COPY`: a write changes a contiguous raster, whose copy is this side's to make.
const COPY: i32 = 5;

/// Said, as a panic, where there is no memory for a block of 64 bytes: a raster's constructors refuse nothing.
const NO_HANDLE: &str = "could not allocate a raster's handle";

/// A raster's body (`block.Held`).
#[repr(C)]
struct Held {
    /// The one child, a plane or a foreign block that lends a picture. Blood gives it, and the block's last release lets it go.
    child: ManuallyDrop<Block>,
    /// Where its handles or its samples are.
    at: *const u8,
    width: u32,
    height: u32,
    form: u32,
    facts: Once,
}

// A tiled raster's body starts as a `TilePlane`, which `tile_plane` lends.
const _: () = {
    assert!(size_of::<Held>() == 32 && std::mem::offset_of!(Held, facts) == 28);
    assert!(std::mem::offset_of!(Held, width) == 16 && size_of::<TilePlane<u8>>() == 24);
};

/// A body's `form` for a plane (`block.TILED`); a picture's is 2.
const TILED: u32 = 1;

/// Three bits that one scan answers and nobody changes: `OnceLock`'s promise in the 4 bytes a block's body has for it. 0 is not yet
/// asked, what a zeroed body says.
#[repr(transparent)]
pub(crate) struct Once(AtomicU32);

/// A `Once` whose scan is running, and one that has answered, the answer in the bits below.
const ASKING: u32 = 16;
const KNOWN: u32 = 8;

/// Where those wait who ask a `Once` while its scan runs: one place for every block, since it is so rare.
static ANSWERED: (Mutex<()>, Condvar) = (Mutex::new(()), Condvar::new());

impl Once {
    /// The answer, when there is one.
    pub(crate) fn get(&self) -> Option<u32> {
        let found = self.0.load(Ordering::Acquire);
        (found & KNOWN != 0).then_some(found & (KNOWN - 1))
    }

    /// The answer, by `scan` if nobody has asked yet. Whoever asks first scans and the others wait for it; a scan that panics leaves
    /// the next to ask anew.
    pub(crate) fn get_or_init(&self, scan: impl FnOnce() -> u32) -> u32 {
        /// Puts down what the scan came to, which is 0 until it has answered.
        struct Settle<'a>(&'a Once, u32);
        impl Drop for Settle<'_> {
            fn drop(&mut self) {
                let _turn = ANSWERED.0.lock().unwrap_or_else(PoisonError::into_inner);
                self.0 .0.store(self.1, Ordering::Release);
                ANSWERED.1.notify_all();
            }
        }
        loop {
            let order = (Ordering::Acquire, Ordering::Acquire);
            match self.0.compare_exchange(0, ASKING, order.0, order.1) {
                Ok(_) => {
                    let mut settle = Settle(self, 0);
                    let found = scan() & (KNOWN - 1);
                    settle.1 = KNOWN | found;
                    return found;
                }
                Err(ASKING) => {
                    let mut turn = ANSWERED.0.lock().unwrap_or_else(PoisonError::into_inner);
                    while self.0.load(Ordering::Acquire) == ASKING {
                        turn = ANSWERED
                            .1
                            .wait(turn)
                            .unwrap_or_else(PoisonError::into_inner);
                    }
                }
                Err(known) => return known & (KNOWN - 1),
            }
        }
    }
}

/// The exact `w·h` samples of `image` (a buffer may be longer), as bytes.
fn samples_of<const N: usize>(image: &Buffer<u8, N>) -> &[u8] {
    let len = image.width() as usize * image.height() as usize * N;
    &image.as_raw()[..len]
}

impl<S: Sample, const N: usize> Raster<S, N> {
    fn of(block: Block) -> Self {
        Self {
            block,
            samples: PhantomData,
        }
    }

    /// The raster whose block `block` is, with a handle of its own.
    pub(crate) fn of_block(block: &Block) -> Self {
        block.check(Kind::Raster);
        assert_eq!(block.sample_size(), N);
        Self::of(block.clone())
    }

    /// The block alone, with this handle.
    pub(crate) fn into_block(self) -> Block {
        self.block
    }

    /// The raster a call answers, `None` for one the tile store would not make.
    fn made(make: impl FnOnce(u64, &mut u64) -> i32) -> Option<Self> {
        let nursery = Nursery::new();
        let mut out = 0;
        let answer = make(nursery.number(), &mut out);
        (answer == blood::DONE).then(|| Self::taken(&nursery, out))
    }

    fn taken(nursery: &Nursery, number: u64) -> Self {
        let block = nursery.take(number, Kind::Raster);
        assert_eq!(block.sample_size(), N);
        Self::of(block)
    }

    /// Tiles `image` under a fresh identity; `None` when the tile store refuses it. With `uniform`, one whose samples are all the
    /// same is one filled plane.
    pub(crate) fn tiled(image: &Buffer<u8, N>, uniform: bool) -> Option<Self> {
        let ((width, height), samples) = (image.dimensions(), samples_of(image));
        Self::made(|nursery, out| {
            blood::raster_tiled(nursery, width, height, N as u32, uniform, samples, out)
        })
    }

    /// `value` everywhere, one tile a shape; `None` when the tile store refuses the size.
    pub(crate) fn tiled_of(width: u32, height: u32, value: S) -> Option<Self> {
        Self::made(|nursery, out| {
            blood::raster_filled(nursery, width, height, bytes_of(&[value]), out)
        })
    }

    /// Adopts a plane already tiled, under a fresh identity.
    pub(crate) fn from_tile_plane(plane: TilePlane<S>) -> Self {
        Self::made(|nursery, out| blood::raster_of_plane(nursery, plane.number(), out))
            .expect(NO_HANDLE)
    }

    /// Adopts an existing shared image without copying, under a fresh identity.
    pub fn shared(image: Arc<Buffer<u8, N>>) -> Self {
        let (width, height) = image.dimensions();
        let lent = Block::lending(image, (width, height, N as u32), |image| image.as_raw());
        let lent = lent.expect(NO_HANDLE);
        Self::made(|nursery, out| blood::raster_of_picture(nursery, lent.number(), out))
            .expect(NO_HANDLE)
    }

    /// The same samples in the same representation under a fresh identity
    /// (a writer whose edit changed no sample still answers a new raster).
    /// Every tile is shared, so a render that places an asset unchanged
    /// (`retained_source_render::Colored8::into_raster`) IS the asset's plane
    /// and counts once.
    pub(crate) fn reidentified(&self) -> Self {
        Self::made(|nursery, out| blood::raster_reidentified(nursery, self.number(), out))
            .expect(NO_HANDLE)
    }

    /// The raster holding `image`, sharing every tile of `self` that `image` leaves bitwise unchanged, under a fresh identity even
    /// when that is all of them; `None` when `self` is not tiled, the dimensions differ or the tile store refuses.
    pub(crate) fn tiled_after(&self, image: &Buffer<u8, N>) -> Option<Self> {
        let ((width, height), samples) = (image.dimensions(), samples_of(image));
        Self::made(|nursery, out| {
            blood::raster_rebuilt(nursery, self.number(), width, height, samples, out)
        })
    }

    /// The raster with the rect overwritten by `samples` (row-major, stride
    /// `w`): `TilePlane::with_rect` semantics — `Ok(None)` when no sample
    /// changed (or the rect is empty), `Err` on a sample-count mismatch, a
    /// rect leaving the plane or an allocation failure. `Some` is a fresh
    /// identity sharing every untouched tile. `job` is polled once per visited
    /// tile. A contiguous raster, polled once per rect row, is copied with
    /// `copy`, written, polling `written` once per rect row, and tiled by
    /// `tile`.
    pub(crate) fn with_rect_and(
        &self,
        (x, y, w, h): (u32, u32, u32, u32),
        samples: &[S],
        job: JobContext<'_>,
        written: JobContext<'_>,
        copy: impl FnOnce(&Self) -> Result<Buffer<u8, N>, String>,
        tile: impl FnOnce(Buffer<u8, N>) -> Self,
    ) -> Result<Option<Self>, String> {
        let samples = bytes_of(samples);
        let answer = {
            let nursery = Nursery::new();
            let mut out = 0;
            let (number, raster, host) = (nursery.number(), self.number(), blood::host(&job));
            let answer = refusable(|refusal| {
                blood::raster_with_rect(
                    number, raster, x, y, w, h, samples, host, &mut out, refusal,
                )
            })?;
            if answer == blood::DONE {
                return Ok(Some(Self::taken(&nursery, out)));
            }
            answer
        };
        if answer != COPY {
            return Ok(None);
        }
        let mut image = copy(self)?;
        let (width, host) = (image.width(), blood::host(&written));
        blood::finished(blood::raster_put_rect(
            image.samples_mut(),
            width,
            N as u32,
            x,
            y,
            w,
            h,
            samples,
            host,
        ))?;
        Ok(Some(tile(image)))
    }

    pub fn dimensions(&self) -> (u32, u32) {
        self.block.dimensions()
    }

    pub fn width(&self) -> u32 {
        self.dimensions().0
    }

    pub fn height(&self) -> u32 {
        self.dimensions().1
    }

    /// The payload in bytes, `w·h` samples, without touching a view.
    pub fn byte_len(&self) -> u64 {
        let (width, height) = self.dimensions();
        u64::from(width) * u64::from(height) * N as u64
    }

    /// Tiles `self` and `other` share by pointer at the same index; 0 unless
    /// both are tiled with equal dimensions. Test oracle.
    pub fn shared_tile_count(&self, other: &Self) -> usize {
        let mut count = 0;
        blood::raster_shared_tile_count(self.number(), other.number(), &mut count);
        count
    }

    /// Whether `self` holds exactly `other`'s sample storage: equal
    /// dimensions and either the same contiguous `Arc` or every tile shared by
    /// pointer. Pointer identity only, never a byte compare
    /// (`drdc_reopen_plan`'s adoption term).
    pub(crate) fn shares_samples(&self, other: &Self) -> bool {
        let mut shares = false;
        blood::raster_shares_samples(self.number(), other.number(), &mut shares);
        shares
    }

    /// Bytes equality with `other`: `false` when dimensions differ; tiles
    /// compare through `TilePlane::same_bits`, a tiled raster against a
    /// contiguous one row by row, two contiguous rasters by `Arc::ptr_eq` or
    /// else their `w·h` samples. Symmetric; no allocation, no view.
    pub fn same_bytes(&self, other: &Self) -> bool {
        let mut same = false;
        blood::raster_same_bytes(self.number(), other.number(), &mut same);
        same
    }

    /// Bytes equality with an owned image of the same dimensions (its first
    /// `w·h` samples). No allocation, no view.
    pub fn equals_image(&self, image: &Buffer<u8, N>) -> bool {
        self.equals_raw(image.dimensions(), image.as_raw())
    }

    /// Bytes equality with `raw` of `dimensions`: `false` unless the
    /// dimensions match and `raw` holds at least `w·h` samples; compares
    /// exactly those. No view.
    pub(crate) fn equals_raw(&self, (width, height): (u32, u32), raw: &[u8]) -> bool {
        let mut same = false;
        blood::raster_equals(self.number(), width, height, raw, &mut same);
        same
    }

    /// An owned copy of the samples, a contiguous raster's whole buffer when `longer`. Polls `job` once per tile (tiled), once
    /// before the copy (contiguous). Err: `allocation` for an allocation failure, the control's own sentence for a cancel.
    pub(crate) fn copied(
        &self,
        longer: bool,
        allocation: &str,
        job: JobContext<'_>,
    ) -> Result<Buffer<u8, N>, String> {
        let (width, height) = self.dimensions();
        let whole = self.picture().filter(|_| longer);
        let length = whole.map_or(self.byte_len() as usize, |image| image.as_raw().len());
        let Ok(mut raw) = reserved_vec::<u8>(length) else {
            // A contiguous raster is polled before its copy is asked for; a tiled one's cancel leaves the store its own sentence.
            if self.tile_plane().is_none() {
                job.check()?;
            } else if job.cancelled() {
                return Err("could not allocate tile storage".into());
            }
            return Err(allocation.to_string());
        };
        raw.resize(length, 0);
        let host = blood::host(&job);
        blood::finished(blood::raster_to_contiguous(self.number(), &mut raw, host))?;
        Buffer::from_raw(width, height, raw).ok_or_else(|| allocation.to_string())
    }

    /// `tile_store::TilePlane::read_rect` semantics: row-major samples;
    /// zero-area → `Some(vec![])`; a rect that leaves the plane → `None`.
    /// Bounds are checked in u64, so no `x + w` can wrap. `None` also when
    /// the copy cannot be allocated.
    pub fn read_rect(&self, x: u32, y: u32, w: u32, h: u32) -> Option<Vec<S>> {
        self.read_rect_with_job(x, y, w, h, JobContext::NONE)
            .ok()
            .flatten()
    }

    /// [`Self::read_rect`] polling `job`: once per visited tile
    /// (tiled, `TilePlane::read_rect_with_job`), once per rect row
    /// (contiguous). `Ok(None)` is `read_rect`'s `None`; `Err` is the
    /// control's cancel sentence.
    pub(crate) fn read_rect_with_job(
        &self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        job: JobContext<'_>,
    ) -> Result<Option<Vec<S>>, String> {
        let (width, height) = self.dimensions();
        if u64::from(x) + u64::from(w) > u64::from(width)
            || u64::from(y) + u64::from(h) > u64::from(height)
        {
            return Ok(None);
        }
        if w == 0 || h == 0 {
            return Ok(Some(Vec::new()));
        }
        let Ok(mut out) = zeroed::<S>(w as usize * h as usize) else {
            return Ok(None);
        };
        let (bytes, host) = (bytes_of_mut(&mut out), blood::host(&job));
        blood::finished(blood::raster_read_rect(
            self.number(),
            x,
            y,
            w,
            h,
            bytes,
            host,
        ))?;
        Ok(Some(out))
    }

    /// Row `y`, columns `x0..x1` (exclusive), as contiguous runs `(x,
    /// samples)`, left to right and adjoining. Both representations obey
    /// `TilePlane::row_segments`'s rules verbatim (empty for `y >= height` or
    /// `x0 >= x1`; `x1` clamped to `width`). Tiled: the store's runs, one per
    /// tile column. Contiguous: ONE run `(x0, &samples[y·w + x0 .. y·w +
    /// min(x1, w)])`. No allocation, no view.
    pub fn row_segments(&self, y: u32, x0: u32, x1: u32) -> RasterRows<'_, S> {
        let inner = match self.tile_plane() {
            Some(plane) => Segments::Tiled(plane.row_segments(y, x0, x1)),
            None => {
                let (width, height) = self.dimensions();
                let x1 = x1.min(width);
                let run = (y < height && x0 < x1).then(|| {
                    let row = y as usize * width as usize;
                    (x0, &self.whole()[row + x0 as usize..row + x1 as usize])
                });
                Segments::Contiguous(run)
            }
        };
        RasterRows { inner }
    }

    /// Every row's runs in plane order (row-major, left to right):
    /// `row_segments(y, 0, width)` for `y` in `0..height`. No allocation, no
    /// view.
    pub fn runs(&self) -> impl Iterator<Item = &[S]> + '_ {
        let (width, height) = self.dimensions();
        (0..height).flat_map(move |y| self.row_segments(y, 0, width).map(|(_, run)| run))
    }

    /// The sample at `(x, y)`; `None` outside the raster. No allocation, no
    /// view.
    pub fn sample_at(&self, x: u32, y: u32) -> Option<S> {
        if let Some(plane) = self.tile_plane() {
            return plane.sample_at(x, y);
        }
        let (width, height) = self.dimensions();
        if x >= width || y >= height {
            return None;
        }
        Some(self.whole()[y as usize * width as usize + x as usize])
    }

    /// Identity: one block.
    pub fn ptr_eq(a: &Self, b: &Self) -> bool {
        Block::ptr_eq(&a.block, &b.block)
    }

    /// Live weak handles onto this raster's identity (style-cache and
    /// content-box keys). Test oracle only.
    pub fn weak_count(&self) -> usize {
        self.block.weak_count()
    }

    /// The identity key the caches and memos hold.
    pub(crate) fn key(&self) -> RasterKey<S> {
        RasterKey(self.block.downgrade(), PhantomData)
    }

    /// The block's address, as an opaque storage identity
    /// (`dr_doc_layer_storage_identity`, `dr_doc_layer_mask_storage_identity`).
    /// Two rasters answer equal values exactly when [`Self::ptr_eq`] holds,
    /// for as long as either is alive.
    pub(crate) fn storage_identity(&self) -> u64 {
        self.number()
    }

    /// Tiled: the index as `tile_structure` and every tile under `category`
    /// (a tile shared by several rasters counts once). Contiguous: the image
    /// structure under `structure` and its sample storage under `category`,
    /// the two records its `Arc` had of old.
    pub(crate) fn record_under(
        &self,
        inventory: &mut Inventory,
        structure: &'static str,
        category: &'static str,
        cache: bool,
    ) {
        match self.picture() {
            None => self
                .tile_plane()
                .expect("a plane or a picture")
                .record_resources(inventory, category, cache),
            Some(image) => {
                inventory.counted(image, structure, cache);
                inventory.vec(image.as_raw(), category, cache);
            }
        }
    }

    /// [`Self::record_under`] with a contiguous plane's `shared_buffer_structure`.
    pub(crate) fn record_resources(
        &self,
        inventory: &mut Inventory,
        category: &'static str,
        cache: bool,
    ) {
        self.record_under(inventory, "shared_buffer_structure", category, cache);
    }

    /// The tiled plane, `None` for the contiguous form (a 0×0 placeholder, an
    /// adopted picture or a tile-store refusal): the tile pool's write (13C)
    /// keys these tiles and writes a contiguous raster whole as it always did.
    pub(crate) fn tile_plane(&self) -> Option<&TilePlane<S>> {
        let held = self.held();
        // SAFETY: the body of a tiled raster starts with what `TilePlane::lent` asks for, the plane's handle among it, which is
        // the body's own and lives while `self` does, and its samples are `S`: `taken` asked their size.
        (held.form == TILED).then(|| unsafe { TilePlane::lent(std::ptr::from_ref(held).cast()) })
    }

    /// The picture a contiguous raster adopted, as its one `Arc` has it.
    pub(crate) fn picture(&self) -> Option<&Buffer<u8, N>> {
        let held = self.held();
        // SAFETY: a raster that is not tiled is made over a block of `shared`'s, a foreign one of this very type, which the body
        // holds for as long as `self` lives.
        (held.form != TILED).then(|| unsafe { held.child.object_ref() })
    }

    /// [`Self::picture`] with a count of its own.
    pub(crate) fn shared_picture(&self) -> Option<Arc<Buffer<u8, N>>> {
        let held = self.held();
        // SAFETY: as `picture`'s.
        (held.form != TILED).then(|| unsafe { held.child.object() })
    }

    /// The facts of the alpha: three bits, `scan`ned on the first ask and kept for this raster and every clone.
    pub(crate) fn facts(&self) -> &Once {
        &self.held().facts
    }

    fn held(&self) -> &Held {
        // SAFETY: a raster's body is a `Held`, which Blood wrote whole, and `self` is over a block that `Nursery::take` found to be
        // a raster.
        unsafe { self.block.body(Kind::Raster) }
    }

    /// A contiguous raster's samples, `w·h` of them.
    fn whole(&self) -> &[S] {
        let held = self.held();
        debug_assert!(held.form != TILED);
        // SAFETY: a picture lends at least as many, of samples of this size whose every value is an `S`, and Blood has asked both
        // and how they are aligned (`Nursery.raster`); the body holds the picture.
        unsafe {
            std::slice::from_raw_parts(held.at.cast(), held.width as usize * held.height as usize)
        }
    }

    /// The raster as Blood takes it. The number is good while `self` is.
    pub(crate) fn number(&self) -> u64 {
        self.block.number()
    }
}

/// The runs of one row span (see [`Raster::row_segments`]).
pub struct RasterRows<'a, S: Sample> {
    inner: Segments<'a, S>,
}

enum Segments<'a, S: Sample> {
    Tiled(RowSegments<'a, S>),
    Contiguous(Option<(u32, &'a [S])>),
}

impl<'a, S: Sample> Iterator for RasterRows<'a, S> {
    type Item = (u32, &'a [S]);

    fn next(&mut self) -> Option<Self::Item> {
        match &mut self.inner {
            Segments::Tiled(runs) => runs.next(),
            Segments::Contiguous(run) => run.take(),
        }
    }
}

/// A non-owning identity handle onto a [`Raster`]: 64 bytes of it outlive it, and nothing it held.
pub(crate) struct RasterKey<S>(WeakBlock, PhantomData<S>);

impl<S> Clone for RasterKey<S> {
    fn clone(&self) -> Self {
        Self(self.0.clone(), PhantomData)
    }
}

impl<S: Sample> RasterKey<S> {
    /// Same identity.
    pub(crate) fn same(&self, other: &Self) -> bool {
        self.0.address() == other.0.address()
    }

    /// Whether this key names `raster`.
    pub(crate) fn names<const N: usize>(&self, raster: &Raster<S, N>) -> bool {
        self.0.address() == raster.block.address()
    }

    /// The raster this key named has been dropped.
    pub(crate) fn is_dead(&self) -> bool {
        !self.0.alive()
    }
}

#[doc(hidden)]
#[path = "raster_probe.rs"]
pub mod probe;
