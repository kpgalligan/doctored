//! Counted blocks and the tile store's private half for the tests: handles of each kind, a call that goes wrong where a test
//! says, and how many blocks are left. The app never calls one.

use super::{Asked, Block, Kind, Nursery, Plan, WeakBlock, PLAN};
use crate::blood;
use crate::blood_host::refusable;
use crate::job_control::{DrJobControl, JobContext};
use crate::tile_store::{Sample, Tile, TilePlane};
use std::sync::Arc;

pub use super::live;

/// Has the process-wide caches let go of the keys they know a raster or a plane by, which are weak handles: dead ones go in any
/// case when a cache is next written to.
pub fn forget_keys() {
    crate::doc_group_query::evict_content_box_cache();
    crate::contiguous_views::contiguous_view_bytes();
}

/// Runs `call` so that the `trap`th thing Blood asks of its nursery traps and the `refuse`th block is refused; 0 is never.
pub fn faulty<T>(trap: u64, refuse: u64, call: impl FnOnce() -> T) -> T {
    struct Restore(Plan);
    impl Drop for Restore {
        fn drop(&mut self) {
            PLAN.set(self.0);
        }
    }
    let _restore = Restore(PLAN.replace(Plan { trap, refuse }));
    call()
}

impl Block {
    /// Strong and weak handles, the one all strong ones hold among the weak.
    pub(crate) fn counts(&self) -> (u64, u64) {
        let order = std::sync::atomic::Ordering::SeqCst;
        (self.head().strong.load(order), self.head().weak.load(order))
    }
}

/// A strong handle.
#[derive(Clone)]
pub struct Strong(Block);

/// A weak one.
#[derive(Clone)]
pub struct Weak(WeakBlock);

impl Strong {
    /// A tile of one-byte samples.
    pub fn tile(samples: &[u8]) -> Strong {
        Strong(Block::tile(samples.len() as u32, 1, samples.into()))
    }

    pub fn foreign<T: Send + Sync>(object: Arc<T>) -> Strong {
        Strong(Block::foreign(object).expect("memory"))
    }

    /// # Safety
    /// The block was made of an `Arc<T>`.
    pub unsafe fn object<T: Send + Sync>(&self) -> Arc<T> {
        // SAFETY: the caller's.
        unsafe { self.0.object() }
    }

    /// A plane block with `children` empty places, as a call that trapped half-way leaves one.
    pub fn bare_plane(width: u32, height: u32, children: u32) -> Strong {
        let asked = Asked {
            kind: Kind::Plane as u32,
            children,
            bytes: u64::from(children) * 8,
            width,
            height,
            size: 1,
            unused: 0,
        };
        Strong(Block::make(asked).expect("memory"))
    }

    pub fn weak(&self) -> Weak {
        Weak(self.0.downgrade())
    }

    /// The samples of a tile of one-byte samples.
    pub fn bytes(&self) -> &[u8] {
        self.0.check(Kind::Tile);
        // SAFETY: the tiles made here are of bytes, and written.
        unsafe { self.0.samples() }
    }

    /// Strong and weak handles, the one all strong ones hold among the weak.
    pub fn counts(&self) -> (u64, u64) {
        self.0.counts()
    }

    /// The block as a plane, in Blood: whether it equals itself. Panics, as any trap does, when it is no plane.
    pub fn as_plane(&self) -> bool {
        let mut same = false;
        blood::tile_store_same_bits(self.0.number(), self.0.number(), &mut same);
        same
    }

    /// A plane of one tile, which is the block, in Blood. Panics when the block is no tile.
    pub fn as_tile(&self) -> Result<(), String> {
        let nursery = Nursery::new();
        let (w, h) = self.0.dimensions();
        let (number, tiles) = (nursery.number(), [self.0.number()]);
        let mut out = 0;
        refusable(|refusal| {
            blood::tile_store_from_tiles(number, w, h, 1, &tiles, &mut out, refusal)
        })
        .map(drop)
    }

    /// A handle that was never counted: what is left of one that was let go of once too often.
    ///
    /// # Safety
    /// The head is kept by another handle, a weak one will do, for as long as this one is used, and this one is forgotten.
    pub unsafe fn uncounted(weak: &Weak) -> Strong {
        Strong(Block(weak.0 .0))
    }
}

impl Weak {
    pub(crate) fn of(block: &Block) -> Weak {
        Weak(block.downgrade())
    }
    pub fn alive(&self) -> bool {
        self.0.alive()
    }
    pub fn upgrade(&self) -> Option<Strong> {
        self.0.upgrade().map(Strong)
    }
    pub fn address(&self) -> usize {
        self.0.address()
    }
}

/// What `TilePlane`'s public calls wrap a body in: the control begun, and the last report.
fn controlled<T>(
    control: Option<&DrJobControl>,
    body: impl FnOnce(JobContext<'_>) -> Result<T, String>,
) -> Result<T, String> {
    let _run = control.map(DrJobControl::begin).transpose()?;
    let job = control.map_or(JobContext::NONE, JobContext::new);
    let out = body(job)?;
    job.report(1.0, 5)?;
    Ok(out)
}

/// `TilePlane`'s crate-private half.
pub trait PlaneProbe<S: Sample>: Sized {
    fn p_uniform_from(width: u32, height: u32, samples: &[S]) -> Option<Self>;
    fn p_from_tiles(width: u32, height: u32, tiles: Vec<Tile<S>>) -> Result<Self, String>;
    fn p_from_rows(
        width: u32,
        height: u32,
        share: bool,
        fill_row: impl FnMut(u32, &mut [S]) -> Result<(), String>,
        control: Option<&DrJobControl>,
    ) -> Result<Self, String>;
    fn p_read_rect(
        &self,
        rect: (u32, u32, u32, u32),
        control: Option<&DrJobControl>,
    ) -> Result<Option<Vec<S>>, String>;
    fn p_unshared_rect(&self, other: &Self) -> Option<(u32, u32, u32, u32)>;
    fn p_uniform_sample(&self) -> Option<S>;
    /// Blood reading `n` bytes of the first tile, which traps past its end.
    fn p_read_past_the_tile(&self, n: usize);
    fn p_weak(&self) -> Weak;
}

impl<S: Sample> PlaneProbe<S> for TilePlane<S> {
    fn p_uniform_from(width: u32, height: u32, samples: &[S]) -> Option<Self> {
        Self::uniform_from(width, height, samples)
    }
    fn p_from_tiles(width: u32, height: u32, tiles: Vec<Tile<S>>) -> Result<Self, String> {
        Self::from_tiles(width, height, tiles)
    }
    fn p_from_rows(
        width: u32,
        height: u32,
        share: bool,
        fill_row: impl FnMut(u32, &mut [S]) -> Result<(), String>,
        control: Option<&DrJobControl>,
    ) -> Result<Self, String> {
        controlled(control, |job| {
            if share {
                Self::from_rows_shared_with_job(width, height, fill_row, job)
            } else {
                Self::from_rows_with_job(width, height, fill_row, job)
            }
        })
    }
    fn p_read_rect(
        &self,
        (x, y, w, h): (u32, u32, u32, u32),
        control: Option<&DrJobControl>,
    ) -> Result<Option<Vec<S>>, String> {
        controlled(control, |job| self.read_rect_with_job(x, y, w, h, job))
    }
    fn p_unshared_rect(&self, other: &Self) -> Option<(u32, u32, u32, u32)> {
        self.unshared_rect(other)
    }
    fn p_uniform_sample(&self) -> Option<S> {
        self.uniform_sample()
    }
    fn p_read_past_the_tile(&self, n: usize) {
        blood::tile_store_uniform_sample(self.weak_index().address() as u64, &mut vec![0; n]);
    }
    fn p_weak(&self) -> Weak {
        Weak(self.weak_index())
    }
}

/// A tile of ready samples, and a weak handle of one.
pub fn tile_of<S: Sample>(width: u32, height: u32, samples: &[S]) -> Tile<S> {
    Tile::new(width, height, samples.into())
}
pub fn weak_tile<S: Sample>(tile: &Tile<S>) -> Weak {
    Weak(tile.downgrade())
}
