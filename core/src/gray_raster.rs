//! `GrayRaster` — the ONE accessor for a shared u8 coverage plane (13B-4): a
//! byte layer mask (`Layer.mask`), a byte channel (`Channel.data`), a live
//! vector mask's raster part and baked plane, a WARP binding's mask planes and
//! the PATH table's byte planes. `LayerRaster`'s contract, one sample wide.
//!
//! **Representation** is private, a handle of 8 bytes onto a counted block
//! (`raster`, with the operations the two share; they are
//! `blood/raster.blood`'s): a `TilePlane<u8>`, or an
//! `Arc<GrayImage>` when the tile store refuses the image (zero
//! area, above `MAX_PIXELS`, an allocation failure) and when a reader ADOPTS a
//! plane it built for one projection ([`GrayRaster::shared`]: a group's
//! effective-mask window, the aligned and derived mask caches). Every
//! constructor is infallible, so a refusal is never a silent loss.
//!
//! **Writers.** [`GrayRaster::rebuilt`] (every whole-plane writer: invert,
//! the scoped adjust and filter, `set_channel_plane`, the selection-to-plane
//! writers) shares each bitwise-unchanged tile with the raster it replaces,
//! and [`GrayRaster::with_rect`] allocates only the tiles its rect changes, so
//! a 300×300 mask or channel dab on a 24 MP plane retains at most 4 new tiles
//! instead of a whole copy (the two dab writers, `paint_mask` and
//! `painting_channel`, read only the overlay's rect through `read_rect`).
//!
//! **Readers read in place.** There is NO view cache for gray planes and no
//! `Deref<Target = GrayImage>`: the compositor reads a mask one row span at a
//! time through [`GrayRaster::row`] (a tile's own run when the span lies in
//! one tile column, else one row copied into the caller's scratch), the
//! per-sample readers through [`GrayRaster::sample_at`], and the persistence
//! writers through [`GrayRaster::runs`] or one transient
//! [`GrayRaster::to_image`] copy. So a projection of a masked layer leaves no
//! whole-plane copy behind, and a dab is never re-paid as a whole-plane copy
//! on the next read.
//!
//! **Identity** is the raster's own block, made by `new` / `shared` /
//! `rebuilt` / `with_rect` (`Some`) / `reidentified` and shared by clones,
//! never the bytes or a tile: `ptr_eq`, `key()` (the mask caches, the style
//! cache and the content-box memo hold a [`GrayRasterKey`]) and
//! `storage_identity()` (`dr_doc_layer_mask_storage_identity`). A whole-plane
//! writer answers a FRESH identity even when every tile is shared.
//!
//! **Equality** by name only: `same_bytes` (raster to raster) and
//! `equals_image` (raster to an owned image). No `PartialEq`.
//!
//! **Accounting.** `record_resources` records the index as `tile_structure`
//! and each tile under the caller's category (`layer_masks`,
//! `saved_channels`, `warp_masks`), so a tile shared by several undo states
//! counts once; a contiguous raster keeps the two records it had as an
//! `Arc<GrayImage>`.

use std::sync::Arc;

use crate::job_control::JobContext;
use crate::pixels::GrayImage;
use crate::raster::{Raster, RasterKey, RasterRows};
use crate::resources::Inventory;

/// The allocation-failure sentence of every gray-raster copy.
pub(crate) const ALLOCATION: &str = "could not allocate coverage plane storage";

/// A shared, immutable u8 coverage plane.
pub type GrayRaster = Raster<u8, 1>;

/// The runs of one row span (see [`Raster::row_segments`]).
pub type GrayRowSegments<'a> = RasterRows<'a, u8>;

/// A non-owning identity handle onto a [`GrayRaster`].
pub(crate) type GrayRasterKey = RasterKey<u8>;

impl From<GrayImage> for GrayRaster {
    fn from(image: GrayImage) -> Self {
        Self::new(image)
    }
}

impl GrayRaster {
    /// Tiles `image` under a fresh identity; contiguous when the tile store
    /// refuses it. A bitwise-uniform image (a Reveal All or Hide All mask, a
    /// uniform channel) is ONE filled plane, at most four tile allocations
    /// (`TilePlane::uniform_from`), so a history state that adds one retains
    /// a few tiles rather than a whole plane of identical ones (13B-5).
    pub fn new(image: GrayImage) -> Self {
        Self::tiled(&image, true).unwrap_or_else(|| Self::shared(Arc::new(image)))
    }

    /// The raster holding `image`, sharing every tile of `self` that `image`
    /// leaves bitwise unchanged (same dimensions, tiled `self`), else
    /// [`Self::new`]. Always a fresh identity, even when nothing changed.
    pub fn rebuilt(&self, image: GrayImage) -> Self {
        self.tiled_after(&image).unwrap_or_else(|| Self::new(image))
    }

    /// The raster with the rect overwritten by `samples` (row-major, stride
    /// `w`): `TilePlane::with_rect` semantics — `Ok(None)` when no sample
    /// changed (or the rect is empty), `Err` on a sample-count mismatch, a
    /// rect leaving the plane or an allocation failure. `Some` is a fresh
    /// identity sharing every untouched tile. A contiguous raster answers a
    /// tiled copy.
    pub fn with_rect(
        &self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        samples: &[u8],
    ) -> Result<Option<Self>, String> {
        self.with_rect_with_job(x, y, w, h, samples, JobContext::NONE)
    }

    /// [`Self::with_rect`] polling `job` once per visited tile (a contiguous
    /// raster: once per rect row of the compare, then its copy's checks).
    pub(crate) fn with_rect_with_job(
        &self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        samples: &[u8],
        job: JobContext<'_>,
    ) -> Result<Option<Self>, String> {
        let copy = |raster: &Self| raster.to_image_with_job(job);
        self.with_rect_and(
            (x, y, w, h),
            samples,
            job,
            JobContext::NONE,
            copy,
            Self::new,
        )
    }

    /// Row `y`, columns `x0..x1` (`x1` clamped to `width`) as ONE slice: the
    /// tile's own run when the span lies inside one tile column (or the plane
    /// is contiguous), else the runs copied into `scratch`. Empty for `y >=
    /// height` or `x0 >= x1`. The compositor's per-row mask read: it never
    /// copies more than one row span.
    pub(crate) fn row<'a>(
        &'a self,
        y: u32,
        x0: u32,
        x1: u32,
        scratch: &'a mut Vec<u8>,
    ) -> &'a [u8] {
        let mut runs = self.row_segments(y, x0, x1);
        let Some((_, first)) = runs.next() else {
            return &[];
        };
        let Some((_, second)) = runs.next() else {
            return first;
        };
        scratch.clear();
        scratch.extend_from_slice(first);
        scratch.extend_from_slice(second);
        for (_, run) in runs {
            scratch.extend_from_slice(run);
        }
        scratch
    }

    /// One owned row-major copy of the plane, admitted through
    /// `precision_image::reserved_vec`. Err: [`ALLOCATION`].
    pub fn to_image(&self) -> Result<GrayImage, String> {
        self.to_image_with_job(JobContext::NONE)
    }

    /// [`Self::to_image`] polling `job`: once per tile (tiled), once before
    /// the copy (contiguous). Err: [`ALLOCATION`] for an allocation failure,
    /// the control's own sentence for a cancel.
    pub(crate) fn to_image_with_job(&self, job: JobContext<'_>) -> Result<GrayImage, String> {
        self.copied(false, ALLOCATION, job)
    }

    /// The row-major samples as one owned `Vec` (`w·h` bytes). Test oracle:
    /// a library reader uses `runs`, `row`, `sample_at` or `to_image`. Panics
    /// when the copy cannot be allocated.
    #[doc(hidden)]
    pub fn samples(&self) -> Vec<u8> {
        self.to_image().expect(ALLOCATION).into_raw()
    }

    /// `crate::pixels::GrayImage::get_pixel`'s contract (panics outside the plane).
    /// Test oracle: a library reader uses `sample_at`.
    #[doc(hidden)]
    pub fn get_pixel(&self, x: u32, y: u32) -> crate::pixels::Luma<u8> {
        let (width, height) = self.dimensions();
        crate::pixels::Luma([self
            .sample_at(x, y)
            .unwrap_or_else(|| panic!("pixel ({x}, {y}) outside a {width}x{height} plane"))])
    }

    /// A mask cache's plane (`MaskProperties::cached_planes`): a contiguous
    /// plane as one `mask_cache_structure` object and its samples under
    /// `mask_cache_planes`, the records it had as an `Arc<GrayImage>`; a
    /// tiled one through [`Self::record_resources`] under `mask_cache_planes`.
    /// Both as cache.
    pub(crate) fn record_cache_resources(&self, inventory: &mut Inventory) {
        self.record_under(inventory, "mask_cache_structure", "mask_cache_planes", true);
    }
}
