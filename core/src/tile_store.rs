//! The shared immutable TILE STORE (Phase 13B-1): one plane of samples split
//! into fixed 256×256 tiles, each tile a shared immutable counted block
//! (`block`), for every retained sample type (u8/u16 gray, RGBA8/16/f32, CMYKA16). 13B-2b's
//! `LayerRaster` (byte `Layer.pixels`) holds `TilePlane<[u8; 4]>` tiles; the
//! store itself changes no pixel output or `.rz` byte stream.
//!
//! **Geometry.** Tile `(tx, ty)` covers `[tx·256, min(tx·256 + 256, w)) ×
//! [ty·256, min(ty·256 + 256, h))`; `columns = ⌈w/256⌉`, `rows = ⌈h/256⌉`,
//! the index is row-major (`ty·columns + tx`). Edge tiles are CLIPPED, never
//! padded: a 1×1 plane is one 1-sample tile, `to_contiguous` is exact and the
//! accounting carries no padding bytes. 256 keeps a tile at 256 KiB RGBA8 /
//! 512 KiB RGBA16 / 1 MiB RGBA32F, so a 24 MP layer is 384 tiles and a
//! 300×300 brush edit touches at most 4 of them.
//!
//! **Purity and the bitwise sharing latch.** A plane is never mutated.
//! `with_rect` / `rebuilt_from` compose each visited tile's new contents and
//! keep the OLD tile when every sample is [`Sample::same_bits`] with the old
//! one; only a changed tile is allocated, every other tile is shared and a
//! fresh index is minted. The latch is bitwise on purpose: an f32 `-0.0`
//! written over `0.0` is stored-state movement and must allocate (the
//! `geometry_noops.rs` rule), and a NaN pattern written over itself is no
//! movement — `PartialEq` would judge both wrongly. These edits return the
//! three outcomes `Result<Option<Self>, String>`: `Ok(None)` is the purity
//! rule's "nothing changed" (an identical copy would register a phantom undo
//! step), `Err` is cancellation, allocation or a rect leaving the plane.
//! `shared_tile_count` and [`accounting`] are pointer facts and never compare
//! samples. `same_bits` (plane to plane) and `equals_contiguous` (plane to a
//! row-major slice) are the ONLY tile equality: a pointer short-circuit per
//! tile, then `Sample::same_bits` per sample. `from_rows_shared_with_job`
//! builds a plane row by row as `from_rows_with_job` does and
//! shares ONE tile among its finished bitwise-uniform tiles of each
//! `((w, h), value)`; `from_rows_with_job` keeps every tile fresh.
//!
//! **Cancellation.** The `_with_job` variants poll `job.check()` once per
//! VISITED tile before its copy/compare (checkpoints only, no reports):
//! `with_rect` and `read_rect` visit the tiles their rect intersects,
//! the other three visit every tile. The public wrappers begin the control (one checkpoint), run
//! the variant and report `(1.0, 5)` (one more), so an uncancelled run ends at
//! `visited + 2` checkpoints. Declared cancel-to-return bound: `T_f + c_tile`
//! (the return floor plus one tile's copy/compare).
//!
//! **Accounting.** `record_resources` records the index as `tile_structure`
//! and each tile under a CALLER-SUPPLIED category, keyed by the tile's sample
//! pointer through `Inventory`, so a tile shared by several planes (undo
//! states, snapshots) counts once and 13B-2 keeps its tiles under
//! `layer_pixels` without changing a report key.
//!
//! **Reads in place (13B-2c-1).** `row_segments` answers one row span as
//! the contiguous runs the tiles already hold (one borrowed slice per tile
//! column, left to right, adjoining) and `sample_at` one sample; neither
//! allocates, so the compositor and the regional per-sample tree read a
//! tiled plane without materializing a contiguous copy. `read_rect` stays the
//! copying window read.
//!
//! **Blocks and Blood.** A plane's index is a block too, its body the tiles'
//! handles. What makes, compares or copies whole runs is
//! `blood/tile_store.blood`, one body for all six sample types over the
//! sample's size, since equality is of bits and the rest are moves. What lends
//! samples in place (`row_segments`, `sample_at`, `tile`) is here. An index is
//! known by its head's address, a tile by its samples'.
//!
//! **The 13C seam.** `Tile<S>` is opaque behind `samples()`, so a spilled or
//! compressed tile variant can land later without changing `TilePlane`.
//!
//! `TilePlane<S>` over the six retained sample types (u8/u16 gray, RGBA8/16/f32, CMYKA16), fixed 256×256
//! tiles, row-major index, edge tiles CLIPPED (no padding; `to_contiguous` exact). `with_rect` /
//! `rebuilt_from` keep an old tile when every sample is `Sample::same_bits` (BITWISE: f32
//! `-0.0` over `0.0` allocates, a NaN pattern over itself does not), allocate only changed tiles,
//! mint a fresh index and answer `Ok(None)` when nothing changed. `weak_index` is the plane's index
//! handle (the `layer_raster` view-cache key). Its first consumer is 13B-2b's `LayerRaster`. Since
//! 13B-2c-1 `row_segments(y, x0, x1)` answers a row span as the tiles' own borrowed runs (one per
//! tile column, left to right, adjoining; empty for `y >= height` or `x0 >= x1`, `x1` clamped to
//! `width`) and `sample_at` one sample (`None` outside) — both allocation-free, `read_rect`'s
//! slicing arithmetic. Since 13B-2c-2b `same_bits(&other)` (plane to plane) and
//! `equals_contiguous(&[S])` (plane to a row-major slice of exactly `w·h`) are the ONLY tile
//! equality — a pointer short-circuit per tile, then `Sample::same_bits` per sample,
//! `rebuilt_from_with_job`'s slicing; no allocation, no job.

use std::cell::RefCell;
use std::marker::PhantomData;
use std::mem::size_of;
use std::ptr::NonNull;

use crate::block::{Block, Kind, Nursery, WeakBlock};
use crate::blood;
use crate::blood_host::{refusable, Hosted, TileRows};
use crate::doc::MAX_PIXELS;
use crate::job_control::{DrJobControl, JobContext};
use crate::precision_image::reserved_vec;
use crate::resources::Inventory;

/// Tile edge in pixels (see the module doc for why 256).
pub const TILE_EDGE: u32 = 256;

const EDGE: usize = TILE_EDGE as usize;

mod sealed {
    pub trait Sealed {}
    impl Sealed for u8 {}
    impl Sealed for u16 {}
    impl Sealed for [u8; 4] {}
    impl Sealed for [u16; 4] {}
    impl Sealed for [f32; 4] {}
    impl Sealed for [u16; 5] {}
}

/// One retained sample type. Sealed: exactly the six storages documents keep
/// (the sixth, straight CMYKA16, is the CMYK document's, `cmyk_image`).
pub trait Sample: Copy + Default + Send + Sync + 'static + sealed::Sealed {
    /// Stored-state equality: integer types `==`; `[f32; 4]` compares
    /// `f32::to_bits` per component (so -0.0 ≠ 0.0 and a NaN pattern equals
    /// itself). The ONLY equality the sharing latch may use: in Blood it is
    /// that of the samples' bytes, which for these six is the same.
    fn same_bits(self, other: Self) -> bool;
}

impl Sample for u8 {
    fn same_bits(self, other: Self) -> bool {
        self == other
    }
}
impl Sample for u16 {
    fn same_bits(self, other: Self) -> bool {
        self == other
    }
}
impl Sample for [u8; 4] {
    fn same_bits(self, other: Self) -> bool {
        self == other
    }
}
impl Sample for [u16; 4] {
    fn same_bits(self, other: Self) -> bool {
        self == other
    }
}
impl Sample for [u16; 5] {
    fn same_bits(self, other: Self) -> bool {
        self == other
    }
}
impl Sample for [f32; 4] {
    fn same_bits(self, other: Self) -> bool {
        self.iter()
            .zip(other.iter())
            .all(|(a, b)| a.to_bits() == b.to_bits())
    }
}

/// One immutable tile: row-major samples, stride = width, no padding. A
/// handle of 8 bytes; a clone is the same tile.
#[derive(Clone)]
#[repr(transparent)]
pub struct Tile<S: Sample> {
    block: Block,
    samples: PhantomData<S>,
}

impl<S: Sample> Tile<S> {
    /// A tile over ready samples (the tile pool's rebuild, 13C-1);
    /// [`TilePlane::from_tiles`] checks its shape against the plane's.
    pub(crate) fn new(width: u32, height: u32, samples: Box<[S]>) -> Self {
        Self {
            block: Block::tile(width, height, samples),
            samples: PhantomData,
        }
    }
    pub fn width(&self) -> u32 {
        self.block.dimensions().0
    }
    pub fn height(&self) -> u32 {
        self.block.dimensions().1
    }
    /// Row-major, stride = `width`, no padding.
    pub fn samples(&self) -> &[S] {
        // SAFETY: a `Tile<S>` is made over samples of `S` (`new`) or is a tile of a plane, which `TilePlane::adopt` has checked
        // is of samples of that size, and both are written whole before anyone has the handle.
        unsafe { self.block.samples() }
    }
    /// Sample payload bytes (the retained allocation's size).
    pub fn bytes(&self) -> u64 {
        self.block.bytes()
    }
    /// Whether two handles are of one tile. Equal samples in two tiles are not.
    pub fn ptr_eq(a: &Self, b: &Self) -> bool {
        Block::ptr_eq(&a.block, &b.block)
    }
    /// What no other tile has while a handle of this one, a weak one too, is held.
    pub(crate) fn address(&self) -> usize {
        self.block.address()
    }
    /// A handle that does not keep the samples.
    pub(crate) fn downgrade(&self) -> WeakBlock {
        self.block.downgrade()
    }
}

/// An immutable tiled plane; cloning shares the index and every tile. Laid out as a raster's body starts (`raster::Held`), which
/// is one ([`TilePlane::lent`]).
#[derive(Clone)]
#[repr(C)]
pub struct TilePlane<S: Sample> {
    /// The index.
    block: Block,
    /// Its tiles, `columns · rows` of them, which stay where they are while `block` is held.
    tiles: NonNull<Tile<S>>,
    width: u32,
    height: u32,
}

// SAFETY: `tiles` points into `block`, which is `Send` and `Sync`, and is only read.
unsafe impl<S: Sample> Send for TilePlane<S> {}
unsafe impl<S: Sample> Sync for TilePlane<S> {}

const _: () = assert!(size_of::<TilePlane<u8>>() == 24 && size_of::<Option<TilePlane<u8>>>() == 24);

/// Pointer-deduplicated totals over a set of planes (see [`accounting`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct TileAccounting {
    pub unique_tiles: u64,
    pub referenced_tiles: u64,
    pub unique_bytes: u64,
    pub referenced_bytes: u64,
    pub index_bytes: u64,
}

/// Tiles and indices unique by their blocks. Pointer
/// facts only: equal contents in distinct allocations count twice.
pub fn accounting<S: Sample>(planes: &[&TilePlane<S>]) -> TileAccounting {
    let mut out = TileAccounting::default();
    let planes: Vec<u64> = planes.iter().map(|plane| plane.block.number()).collect();
    blood::tile_store_accounting(&planes, &mut out);
    out
}

fn allocate<T>(count: usize) -> Result<Vec<T>, String> {
    reserved_vec(count).map_err(|_| "could not allocate tile storage".to_string())
}

/// `count` samples to be written over.
pub(crate) fn zeroed<S: Sample>(count: usize) -> Result<Vec<S>, String> {
    let mut samples = allocate(count)?;
    samples.resize(count, S::default());
    Ok(samples)
}

/// The samples as Blood takes them.
pub(crate) fn bytes_of<S: Sample>(samples: &[S]) -> &[u8] {
    // SAFETY: the six sample types are numbers and arrays of them, so every byte is written.
    unsafe { std::slice::from_raw_parts(samples.as_ptr().cast(), size_of_val(samples)) }
}

/// [`bytes_of`], to write.
pub(crate) fn bytes_of_mut<S: Sample>(samples: &mut [S]) -> &mut [u8] {
    // SAFETY: as `bytes_of`, and any bytes are samples of each of the six.
    unsafe { std::slice::from_raw_parts_mut(samples.as_mut_ptr().cast(), size_of_val(samples)) }
}

/// The bytes of a row that [`bytes_of_mut`] lent, as samples again.
fn samples_of_mut<S: Sample>(bytes: &mut [u8]) -> &mut [S] {
    // SAFETY: any bytes are samples of each of the six; the two ends are empty for a row's bytes, which the assert holds.
    let (before, samples, after) = unsafe { bytes.align_to_mut::<S>() };
    assert!(before.is_empty() && after.is_empty());
    samples
}

/// A new plane's answer: the plane, or none where there is nothing new.
fn made<S: Sample>(nursery: &Nursery, answer: i32, number: u64) -> Option<TilePlane<S>> {
    (answer == blood::DONE).then(|| TilePlane::adopt(nursery.take(number, Kind::Plane)))
}

impl<S: Sample> TilePlane<S> {
    /// A plane holding `value` everywhere. Every full interior tile shares one
    /// allocation, as do the right-edge column, the bottom-edge row and the
    /// corner: at most 4 tile allocations.
    pub fn filled(width: u32, height: u32, value: S) -> Result<Self, String> {
        let nursery = Nursery::new();
        let mut out = 0;
        let value = [value];
        let answer = refusable(|refusal| {
            let value = bytes_of(&value);
            blood::tile_store_filled(nursery.number(), width, height, value, &mut out, refusal)
        })?;
        Ok(made(&nursery, answer, out).expect("a filled plane"))
    }

    /// A bitwise-uniform adopted plane as ONE filled plane (`TilePlane::filled`:
    /// one tile per shape) at every size, or `None` — no samples, a sample not
    /// `Sample::same_bits` to the first (the scan stops there), or `filled`
    /// refusing. Allocates nothing else and polls nothing (13B-3e-4b: a reopened
    /// empty layer is filled again; later, above the cache bound too).
    pub(crate) fn uniform_from(width: u32, height: u32, samples: &[S]) -> Option<Self> {
        let nursery = Nursery::new();
        let mut out = 0;
        let (size, samples) = (size_of::<S>() as u32, bytes_of(samples));
        let number = nursery.number();
        let answer = blood::tile_store_uniform_from(number, width, height, size, samples, &mut out);
        made(&nursery, answer, out)
    }

    /// A plane over ready tiles in index order (the tile pool's rebuild,
    /// 13C-1). Refuses a tile count other than `columns · rows` and a tile
    /// whose shape or sample count is not its clipped rect's.
    pub(crate) fn from_tiles(width: u32, height: u32, tiles: Vec<Tile<S>>) -> Result<Self, String> {
        let nursery = Nursery::new();
        let mut out = 0;
        let mut numbers = allocate(tiles.len())?;
        numbers.extend(tiles.iter().map(|tile| tile.block.number()));
        let (number, size) = (nursery.number(), size_of::<S>() as u32);
        let answer = refusable(|refusal| {
            blood::tile_store_from_tiles(number, width, height, size, &numbers, &mut out, refusal)
        })?;
        Ok(made(&nursery, answer, out).expect("a plane of the tiles"))
    }

    /// The plane whose block, tiles, width and height are at `at`, in that order.
    ///
    /// # Safety
    /// They are those of one plane of `S`, and stay so, its block held, for `'a`.
    pub(crate) unsafe fn lent<'a>(at: *const Self) -> &'a Self {
        // SAFETY: the caller's.
        unsafe { &*at }
    }

    /// The plane as Blood takes it. The number is good while `self` is.
    pub(crate) fn number(&self) -> u64 {
        self.block.number()
    }

    /// The plane of a block that is one of these samples'.
    fn adopt(block: Block) -> Self {
        let (width, height) = block.dimensions();
        let (tiles, count) = block.children(size_of::<S>());
        let plane = Self {
            width,
            height,
            // A `Tile<S>` is the handle a plane's body holds.
            tiles: tiles.cast(),
            block,
        };
        assert!(count == (plane.columns() * plane.rows()) as usize);
        plane
    }

    /// Tiles a row-major contiguous plane (`samples.len() == w·h`).
    pub fn from_contiguous(
        width: u32,
        height: u32,
        samples: &[S],
        control: Option<&DrJobControl>,
    ) -> Result<Self, String> {
        let _run = control.map(DrJobControl::begin).transpose()?;
        let job = control.map_or(JobContext::NONE, JobContext::new);
        let out = Self::from_contiguous_with_job(width, height, samples, job)?;
        job.report(1.0, 5)?;
        Ok(out)
    }

    /// The exact row-major contiguous plane.
    pub fn to_contiguous(&self, control: Option<&DrJobControl>) -> Result<Vec<S>, String> {
        let _run = control.map(DrJobControl::begin).transpose()?;
        let job = control.map_or(JobContext::NONE, JobContext::new);
        let out = self.to_contiguous_with_job(job)?;
        job.report(1.0, 5)?;
        Ok(out)
    }

    /// The row-major samples of a rect; `None` when it leaves the plane (or
    /// its copy cannot be allocated). A zero-area rect is `Some(vec![])`.
    pub fn read_rect(&self, x: u32, y: u32, w: u32, h: u32) -> Option<Vec<S>> {
        self.read_rect_with_job(x, y, w, h, JobContext::NONE)
            .ok()
            .flatten()
    }

    /// [`Self::read_rect`] polling `job` once per visited tile, on the
    /// rect's first row inside each tile band, before that tile's span is
    /// copied — `with_rect_with_job`'s count. `Ok(None)` is `read_rect`'s
    /// `None`; `Err` is the control's cancel sentence.
    pub(crate) fn read_rect_with_job(
        &self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        job: JobContext<'_>,
    ) -> Result<Option<Vec<S>>, String> {
        if w == 0 || h == 0 {
            return Ok(Some(Vec::new()));
        }
        if !self.contains(x, y, w, h) {
            return Ok(None);
        }
        let Ok(mut out) = zeroed((w as usize) * (h as usize)) else {
            return Ok(None);
        };
        let (plane, host) = (self.block.number(), blood::host(&job));
        let bytes = bytes_of_mut(&mut out);
        blood::finished(blood::tile_store_read_rect(plane, x, y, w, h, bytes, host))?;
        Ok(Some(out))
    }

    /// The plane with the rect overwritten by `samples` (row-major, stride
    /// `w`). `Ok(None)` when no tile changed bitwise (or the rect is empty).
    pub fn with_rect(
        &self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        samples: &[S],
        control: Option<&DrJobControl>,
    ) -> Result<Option<Self>, String> {
        let _run = control.map(DrJobControl::begin).transpose()?;
        let job = control.map_or(JobContext::NONE, JobContext::new);
        let out = self.with_rect_with_job(x, y, w, h, samples, job)?;
        job.report(1.0, 5)?;
        Ok(out)
    }

    /// The plane rebuilt from a whole contiguous plane of the same
    /// dimensions, sharing every bitwise-unchanged tile. `Ok(None)` when no
    /// tile changed.
    pub fn rebuilt_from(
        &self,
        samples: &[S],
        control: Option<&DrJobControl>,
    ) -> Result<Option<Self>, String> {
        let _run = control.map(DrJobControl::begin).transpose()?;
        let job = control.map_or(JobContext::NONE, JobContext::new);
        let out = self.rebuilt_from_with_job(samples, job)?;
        job.report(1.0, 5)?;
        Ok(out)
    }

    /// Row `y`, columns `x0..x1` (exclusive), as the contiguous runs the
    /// tiles hold: `(x, samples)` per tile column, left to right, `x` = the
    /// run's first column, runs adjoining (`x_next == x + len`). Empty when
    /// `y >= height` or `x0 >= x1`; `x1` is clamped to `width`. No
    /// allocation.
    pub fn row_segments(&self, y: u32, x0: u32, x1: u32) -> RowSegments<'_, S> {
        let x1 = x1.min(self.width);
        let (x, x1) = if y >= self.height || x0 >= x1 {
            (0, 0)
        } else {
            (x0 as usize, x1 as usize)
        };
        RowSegments {
            plane: self,
            y: y as usize,
            x,
            x1,
        }
    }

    /// The sample at `(x, y)`; `None` outside the plane. No allocation.
    pub fn sample_at(&self, x: u32, y: u32) -> Option<S> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let (x, y) = (x as usize, y as usize);
        let tile = self.tile_at(x / EDGE, y / EDGE);
        Some(tile.samples()[(y % EDGE) * tile.width() as usize + x % EDGE])
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    pub fn columns(&self) -> u32 {
        self.width.div_ceil(TILE_EDGE)
    }
    pub fn rows(&self) -> u32 {
        self.height.div_ceil(TILE_EDGE)
    }

    pub fn tile(&self, tx: u32, ty: u32) -> Option<&Tile<S>> {
        if tx >= self.columns() || ty >= self.rows() {
            return None;
        }
        Some(self.tile_at(tx as usize, ty as usize))
    }

    /// `(x, y, w, h)` of tile `(tx, ty)`, edge tiles clipped.
    pub fn tile_rect(&self, tx: u32, ty: u32) -> Option<(u32, u32, u32, u32)> {
        if tx >= self.columns() || ty >= self.rows() {
            return None;
        }
        Some(clipped(self.width, self.height, tx, ty))
    }

    /// Tiles shared by pointer at the same index; 0 when dimensions differ.
    pub fn shared_tile_count(&self, other: &Self) -> usize {
        let mut count = 0;
        blood::tile_store_shared_tile_count(self.block.number(), other.block.number(), &mut count);
        count
    }

    /// Bbox `(x, y, w, h)` of the tiles not shared by pointer with `other`;
    /// `None` when all are shared; the whole of `self` when the dimensions
    /// differ. No allocation.
    pub(crate) fn unshared_rect(&self, other: &Self) -> Option<(u32, u32, u32, u32)> {
        let mut rect = [0; 4];
        let (a, b) = (self.block.number(), other.block.number());
        let found = blood::tile_store_unshared_rect(a, b, &mut rect) == blood::DONE;
        found.then_some(rect.into())
    }

    /// Bitwise sample equality with `other`: `false` when dimensions differ;
    /// else every tile index is the same tile or [`Sample::same_bits`]
    /// sample for sample. No allocation, no job.
    pub fn same_bits(&self, other: &Self) -> bool {
        let mut same = false;
        blood::tile_store_same_bits(self.block.number(), other.block.number(), &mut same);
        same
    }

    /// Bitwise sample equality with the row-major plane `samples` (stride
    /// `w`): `false` unless `samples.len() == w·h`; else each tile's rows are
    /// [`Sample::same_bits`] against `samples[(y + r)·w + x ..]` (the
    /// `rebuilt_from_with_job` slicing). No allocation, no job.
    pub fn equals_contiguous(&self, samples: &[S]) -> bool {
        let mut same = false;
        blood::tile_store_equals_contiguous(self.block.number(), bytes_of(samples), &mut same);
        same
    }

    /// Unique retained bytes of this plane alone (tiles plus index).
    pub fn retained_bytes(&self) -> u64 {
        let mut inventory = Inventory::default();
        self.record_resources(&mut inventory, "tile_pixels", false);
        inventory.unique_bytes()
    }

    pub(crate) fn from_contiguous_with_job(
        width: u32,
        height: u32,
        samples: &[S],
        job: JobContext<'_>,
    ) -> Result<Self, String> {
        let nursery = Nursery::new();
        let mut out = 0;
        let (number, size) = (nursery.number(), size_of::<S>() as u32);
        let (samples, host) = (bytes_of(samples), blood::host(&job));
        let answer = refusable(|refusal| {
            blood::tile_store_from_contiguous(
                number, width, height, size, samples, host, &mut out, refusal,
            )
        })?;
        Ok(made(&nursery, answer, out).expect("a plane of the samples"))
    }

    /// Builds the plane one 256-row tile band at a time: `fill_row(y, row)`
    /// writes row `y` (`row.len() == width`). Holds one row buffer plus the
    /// band's own (final) tiles; `job.check()` once per band. The same
    /// refusals as [`Self::from_contiguous`] (the banded native reopen
    /// decodes PNG rows straight into tiles through it).
    pub(crate) fn from_rows_with_job(
        width: u32,
        height: u32,
        fill_row: impl FnMut(u32, &mut [S]) -> Result<(), String>,
        job: JobContext<'_>,
    ) -> Result<Self, String> {
        Self::from_rows_body(width, height, fill_row, false, job)
    }

    /// [`Self::from_rows_with_job`]'s statements and polls, then every
    /// finished tile whose samples are all [`Sample::same_bits`] to its first
    /// sample shares ONE tile per `((w, h), value)`: the first such tile
    /// is kept and a later duplicate is dropped as its band finishes (the
    /// uniform-source resample's output).
    pub(crate) fn from_rows_shared_with_job(
        width: u32,
        height: u32,
        fill_row: impl FnMut(u32, &mut [S]) -> Result<(), String>,
        job: JobContext<'_>,
    ) -> Result<Self, String> {
        Self::from_rows_body(width, height, fill_row, true, job)
    }

    fn from_rows_body(
        width: u32,
        height: u32,
        fill_row: impl FnMut(u32, &mut [S]) -> Result<(), String>,
        share: bool,
        job: JobContext<'_>,
    ) -> Result<Self, String> {
        // Blood refuses a shape before it asks for a row, so a row too long for any plane is not made here.
        let held = (1..=MAX_PIXELS).contains(&(u64::from(width) * u64::from(height)));
        let length = if held { width as usize } else { 0 };
        let mut row = zeroed::<S>(length)?;
        let fill_row = RefCell::new(fill_row);
        let fill = |y: u32, bytes: &mut [u8]| fill_row.borrow_mut()(y, samples_of_mut(bytes));
        let rows = Hosted::new(&fill as &TileRows);
        let nursery = Nursery::new();
        let mut out = 0;
        let (number, size) = (nursery.number(), size_of::<S>() as u32);
        let (bytes, host) = (bytes_of_mut(&mut row), blood::host(&job));
        let answer = refusable(|refusal| {
            let rows = rows.context();
            blood::tile_store_from_rows(
                number, width, height, size, share, bytes, host, rows, &mut out, refusal,
            )
        });
        // What a row refused or panicked with comes before the cancel it is to Blood.
        if let Some(why) = rows.failed() {
            return Err(why);
        }
        let answer = answer?;
        Ok(made(&nursery, answer, out).expect("a plane of the rows"))
    }

    /// The one sample every tile holds when the plane is bitwise uniform
    /// ([`Sample::same_bits`]), else `None`. Allocates nothing.
    pub(crate) fn uniform_sample(&self) -> Option<S> {
        let mut value = [S::default()];
        let bytes = bytes_of_mut(&mut value);
        let found = blood::tile_store_uniform_sample(self.block.number(), bytes) == blood::DONE;
        found.then_some(value[0])
    }

    pub(crate) fn to_contiguous_with_job(&self, job: JobContext<'_>) -> Result<Vec<S>, String> {
        let mut out = zeroed(self.width as usize * self.height as usize)?;
        let (bytes, host) = (bytes_of_mut(&mut out), blood::host(&job));
        blood::finished(blood::tile_store_to_contiguous(
            self.block.number(),
            bytes,
            host,
        ))?;
        Ok(out)
    }

    pub(crate) fn with_rect_with_job(
        &self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        samples: &[S],
        job: JobContext<'_>,
    ) -> Result<Option<Self>, String> {
        let nursery = Nursery::new();
        let mut out = 0;
        let (number, plane) = (nursery.number(), self.block.number());
        let (samples, host) = (bytes_of(samples), blood::host(&job));
        let answer = refusable(|refusal| {
            blood::tile_store_with_rect(number, plane, x, y, w, h, samples, host, &mut out, refusal)
        })?;
        Ok(made(&nursery, answer, out))
    }

    pub(crate) fn rebuilt_from_with_job(
        &self,
        samples: &[S],
        job: JobContext<'_>,
    ) -> Result<Option<Self>, String> {
        let nursery = Nursery::new();
        let mut out = 0;
        let (number, plane) = (nursery.number(), self.block.number());
        let (samples, host) = (bytes_of(samples), blood::host(&job));
        let answer = refusable(|refusal| {
            blood::tile_store_rebuilt_from(number, plane, samples, host, &mut out, refusal)
        })?;
        Ok(made(&nursery, answer, out))
    }

    /// The index as one `tile_structure` allocation, each tile under the
    /// caller's `category` (13B-2 keeps layer tiles under `layer_pixels`).
    pub(crate) fn record_resources(
        &self,
        inventory: &mut Inventory,
        category: &'static str,
        cache: bool,
    ) {
        inventory.record(
            self.address(),
            self.block.bytes() as usize,
            "tile_structure",
            cache,
        );
        for tile in self.all() {
            inventory.record(
                tile.samples().as_ptr() as usize,
                tile.bytes() as usize,
                category,
                cache,
            );
        }
    }

    /// A non-owning handle onto this plane's index allocation (the key the
    /// contiguous-view cache in `layer_raster` holds).
    pub(crate) fn weak_index(&self) -> WeakBlock {
        self.block.downgrade()
    }

    /// The index's address, which [`Self::record_resources`] records it
    /// under and [`Self::weak_index`] keeps from any other.
    pub(crate) fn address(&self) -> usize {
        self.block.address()
    }

    /// The tiles in index order.
    fn all(&self) -> &[Tile<S>] {
        let count = self.columns() as usize * self.rows() as usize;
        // SAFETY: `adopt` has counted them, a plane that left its nursery has every one, and `block` keeps them where they are.
        unsafe { std::slice::from_raw_parts(self.tiles.as_ptr(), count) }
    }

    fn tile_at(&self, tx: usize, ty: usize) -> &Tile<S> {
        &self.all()[ty * self.columns() as usize + tx]
    }

    /// Whether a rect is the plane's own: what a read asks before it makes room
    /// for one. A write's rect is refused in Blood.
    fn contains(&self, x: u32, y: u32, w: u32, h: u32) -> bool {
        u64::from(x) + u64::from(w) <= u64::from(self.width)
            && u64::from(y) + u64::from(h) <= u64::from(self.height)
    }
}

/// The runs of one row span (see [`TilePlane::row_segments`]).
pub struct RowSegments<'a, S: Sample> {
    plane: &'a TilePlane<S>,
    y: usize,
    x: usize,
    x1: usize,
}

impl<'a, S: Sample> Iterator for RowSegments<'a, S> {
    type Item = (u32, &'a [S]);

    /// The next tile column's run, sliced exactly as `read_rect` slices a
    /// row: `[max(x, tx0), min(x1, tx0 + tw))` of the tile's row `y % EDGE`.
    fn next(&mut self) -> Option<Self::Item> {
        if self.x >= self.x1 {
            return None;
        }
        let plane: &'a TilePlane<S> = self.plane;
        let tx = self.x / EDGE;
        let tile = plane.tile_at(tx, self.y / EDGE);
        let (tx0, tw) = (tx * EDGE, tile.width() as usize);
        let (a, b) = (self.x, self.x1.min(tx0 + tw));
        let at = (self.y % EDGE) * tw;
        self.x = b;
        Some((a as u32, &tile.samples()[at + a - tx0..at + b - tx0]))
    }
}

/// `blood/tile_store.blood`'s `clipped`, for the reads in place.
fn clipped(width: u32, height: u32, tx: u32, ty: u32) -> (u32, u32, u32, u32) {
    let (x, y) = (tx * TILE_EDGE, ty * TILE_EDGE);
    (
        x,
        y,
        (width - x).min(TILE_EDGE),
        (height - y).min(TILE_EDGE),
    )
}
