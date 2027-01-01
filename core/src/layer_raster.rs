//! `LayerRaster` — the ONE accessor for a byte layer's pixels (13B-2a, tiled
//! since 13B-2b).
//!
//! `Layer.pixels`, `RetainedSource8.rendered` and `WarpBinding8`'s
//! `source_pixels` / `rendered_pixels` share allocation identity with each
//! other (a fallback is "still current" exactly when the layer holds the very
//! allocation the source rendered), so all four are this one type: a handle
//! of 8 bytes onto a counted block (`raster`, which has what it shares with
//! `GrayRaster`; the operations are `blood/raster.blood`'s). Its
//! representation is private. Since 13B-2b it is one of two:
//!
//! - **Tiled** — a `tile_store::TilePlane<[u8; 4]>`. [`LayerRaster::new`]
//!   tiles its image ([`LayerRaster::unseeded`] too, without seeding the
//!   view cache — for the planes nothing reads whole: `rendered_group`'s
//!   synthetic, the `.rz` asset reader, the `.rz` layer reader, the WARP
//!   original reader, the converted and resampled renders, the filtered
//!   cache output, Place's 1×1 placeholder, the eight geometry outputs —
//!   `transform_layer`'s exact and resample arms, the geometry set's plain
//!   arm, `perspective_layer`, `geometry` rotate/flip, `resize`,
//!   `doc_warp::render_pixels` and the retouch expansion — and the two
//!   retouch temp documents);
//!   [`LayerRaster::rebuilt`] (every whole-image writer) shares each
//!   bitwise-unchanged tile with the raster it replaces and
//!   [`LayerRaster::with_rect`] allocates only the tiles its rect changes, so
//!   a 300×300 dab on a 24 MP layer retains ≤ 4 new tiles instead of a whole
//!   copy. The rect writers (13B-2c-2a, `layer_rect`) read only their rect
//!   through `read_rect` and write it back through `with_rect`: the two paint
//!   writers, heal, inpaint, `with_layer_plane`, `painting_layer_plane`,
//!   dodge/burn, bucket fill, Clear, the retouch-output deposit and red-eye —
//!   none seeds a view. [`LayerRaster::filled`] (13B-3d-3b, the narrowing's
//!   masked-adjustment plane; also the transparent layer
//!   `adding_layer` / `adding_layer_at` insert) is one repeated sample over
//!   `TilePlane::filled` — one tile per tile shape — and seeds nothing.
//! - **Contiguous** — 13B-2a's exact `Arc<RgbaImage>`. Since 13B-2c-2c only
//!   the `.rz` reader's 0×0 placeholder and the test oracles (the contiguous
//!   twins) are adopted this way through [`LayerRaster::shared`]; every
//!   source asset (`SourcePixels::Rgba8`) and every rendered source tiles, so
//!   a placed layer IS its asset's tile plane under a fresh identity. `new`
//!   falls back to it when the store refuses the image (zero area, above
//!   `MAX_PIXELS`, or an allocation failure) — never a silent loss.
//!
//! The contract:
//!
//! - **Identity** is `ptr_eq` / `key()` / `weak_count` — the raster's own
//!   block, made by `new` / `shared` / `rebuilt` / `with_rect`
//!   (`Some`) / `reidentified` and shared by clones, never the bytes and
//!   never a tile. The two identity caches (the layer-style plane cache and
//!   the group content-box memo) key on [`LayerRasterKey`], a weak handle of
//!   that block. A whole-image writer answers a FRESH identity even when every
//!   tile is shared (a no-change `rebuilt` is still an edit to its callers).
//! - **No `Deref<Target = RgbaImage>`.** A permanent deref pins a contiguous
//!   buffer. There is no `PartialEq` either: bytes equality on tiles is a
//!   whole-plane walk and identity equality would read as bytes. Compare
//!   `same_bytes` (raster to raster) or `equals_image` (raster to an owned
//!   image) when bytes are meant, `ptr_eq` when identity is; neither touches
//!   the view cache.
//! - **Bind once.** [`LayerRaster::contiguous_image`] is the legacy
//!   whole-image view; since 13B-2c-3b its production callers are
//!   `doc_delete_cropped` and `doc_crop_extend::background_padded`, and it
//!   serves the test oracles. It is called at most once
//!   per raster per operation, at the top of the function or block that owns
//!   the read — never inside a loop body or a per-row / per-sample closure —
//!   because every call on a tiled raster is a cache lookup and a miss is a
//!   whole-plane materialization.
//! - **The view cache.** A tiled raster's view lives in ONE process-wide
//!   bounded cache (`contiguous_views`, shared with the typed
//!   `PrecisionImage` since 13B-3b-1; `CONTIGUOUS_CACHE_BYTES` /
//!   `CONTIGUOUS_CACHE_ENTRIES`,
//!   least recently used evicted first), keyed on the tile plane's INDEX
//!   allocation (`TilePlane::weak_index`) — never on the raster's own block, so
//!   holding a view does not move `weak_count` — with at most one live entry
//!   per plane. `new` and `rebuilt` seed it with the image they were handed,
//!   so the first read after a whole-image write is free. The lock never
//!   covers a materialization: a miss builds the view outside it and
//!   re-checks before inserting, so concurrent readers of one plane end with
//!   one shared view. Since 13B-2c-1 the compositor, the regional per-sample
//!   tree and the content-box scan read the tiles in place
//!   ([`LayerRaster::row_segments`] / [`LayerRaster::sample_at`]), so a
//!   projection or a regional window leaves no view behind; since
//!   13B-2c-3a the `.rz` / PSD / asset / WARP writers, the flat-save loss
//!   scan, the thumbnail, `layer_canvas_image`, the sampling-plate copy and
//!   the 16-bit promotion read through [`LayerRaster::runs`] /
//!   `row_segments` / `to_contiguous` too, so a save, an export, a
//!   thumbnail or a reopen leaves none either; since 13B-2c-3b the
//!   resample inputs (transform, perspective, geometry, resize, warp and
//!   the source render) read a transient
//!   `to_contiguous[_with_job]` copy and the profile conversion, the
//!   retouch expansion, the scoped analysis and the retouch temp documents
//!   read `runs` / `row_segments` / `sample_at` / `read_rect`, so no
//!   production read binds a view save `doc_delete_cropped` and
//!   `doc_crop_extend::background_padded`; the bound (256 MiB since 13B-6's
//!   decision, `contiguous_views`' module doc: a miss costs tens of
//!   milliseconds) serves those, the seeds of `new` / `rebuilt` and the test
//!   oracles. The views are DISPOSABLE:
//!   the resource report lists the views of the supplied documents' planes
//!   as `contiguous_views` cache bytes and `dr_mixed_resources_evict_caches` drops
//!   every view.
//! - `to_contiguous` is the owned copy writers mutate; `read_rect` has
//!   `tile_store::TilePlane::read_rect` semantics with a u64 bounds check;
//!   `row_segments` / `sample_at` / `runs` are the allocation-free in-place
//!   reads (`TilePlane`'s rules on both representations).
//!
//! Since 13B-2b it holds a `TilePlane<[u8;4]>` or
//! an `Arc<RgbaImage>` (2a's, taken by `shared` — which adopts, never copies, until the
//! first write tiles it — and by `new` when the tile store refuses: zero area, above `MAX_PIXELS`,
//! allocation failure). Since 13B-2c-2c every PRODUCER tiles: a byte source asset
//! (`SourcePixels::Rgba8`) holds a `LayerRaster` (Place ADOPTS the input layer's raster, identity
//! included; the `.rz` reader builds it `unseeded`), a render answers a fresh identity over the
//! asset's tiles (`Colored8::into_raster` → `reidentified`) or an `unseeded` resample, so a placed
//! layer IS its asset's plane and counts once, before and after its first edit — `shared`'s only
//! production caller left is the `.rz` reader's 0×0 placeholder (the contiguous twins are test
//! oracles). Identity (`ptr_eq` / `key` / `weak_count`, and `storage_identity` — the block's
//! address as a `u64`, what `dr_doc_layer_storage_identity` exports) is the raster's block,
//! made by `new` / `shared` / `rebuilt` / `with_rect` (`Some`) / `reidentified`, never the
//! bytes or a tile; each starts with nothing known of the flat-save list's alpha facts
//! (`alpha_facts_once`), which clones share. Whole-image writers go through `rebuilt(image)`
//! (shares every bitwise-unchanged tile, fresh identity even for equal bytes —
//! `with_layer_pixels` relies on that), the two paint
//! writers through `read_rect` + `with_rect` over the overlay's nonzero rect
//! (`doc_paint::overlay_rect`), so a 300×300 dab retains ≤ 4 new tiles. Since 13B-2c-2a the RECT
//! WRITERS — heal (the union of its component windows), content-aware/spot fill (the union of its
//! plans' windows), `with_layer_plane` (`canvas_clip`), `painting_layer_plane` and dodge/burn
//! (`overlay_rect`), bucket fill (the grown region's bbox; `doc_select::grow_region` takes
//! dimensions + a sample closure, so the region grows over `sample_at`), Clear (`coverage_rect`),
//! the retouch-output deposit (the domain's bbox) and red-eye (its canvas rect on the layer, one
//! read shared by the coverage and write passes) — read only that rect through `layer_rect.rs`
//! (`canvas_clip` / `canvas_rect_on_layer` / `coverage_rect` / `nonzero_rect` / `rect_image` /
//! `rect_offset`, all layer-space `(x, y, w, h)`; since 13B-3d-1 each byte form delegates to its
//! PLANE form — `plane_clip` / `canvas_rect_on_plane` / `coverage_rect16` (one generic row scan
//! with `coverage_rect`) / `plane_rect_offset`, over a plane's dimensions and canvas offset — which
//! the typed paint writers call) and write it back through `with_rect`, so none seeds a view; the
//! rect bounds the READ, `with_rect`'s bitwise diff bounds the copies. Each keeps its answers:
//! `with_rect` `Ok(None)` maps to the site's old no-change answer (NULL, or `reidentified` where
//! the old path answered a document — bucket fill, Clear), and the one stated narrowing is
//! inpaint's union window that misses the layer answering `Ok(None)` before any solve. Heal checks
//! every part's `over_window_limit` BEFORE the rect. Whole-image writers (`gradient`,
//! `apply_layer_pixels` / `apply_layer_plane`, `layer_via`, mask apply, `doc_color_policy`,
//! `dr_doc_layer_image`) stay on `to_contiguous` + `rebuilt` by decision. Since 13B-2c-1 the byte
//! compositor (`composite_layer_into`, `composite_pixels_into`, the knockout unit pass,
//! `Shape::of_layer`, the cutout's opaque precondition) reads rows through `row_segments` (the
//! layer-space span computed ONCE per layer and `(0, 0)` unless the canvas span is non-empty, so no
//! negative is cast; `mi` is always the PLANE index `ly·lw + lx`, `li = i·4` only ever indexes
//! `run.as_flattened()`), and the regional per-sample tree (`ResolvedNode::pixel`) and
//! `scan_content_box` read `sample_at` — nothing is bound, so a projection or a regional window
//! leaves no view behind. Since 13B-2c-3a the persistence/export/preservation reads leave no view
//! either: the `.rz` layer PNG and asset PNG writers encode from a transient `to_contiguous()`
//! copy, the WARP original is written through `runs()` (every row's runs in plane order), the PSD
//! writer splits its planes over `runs()`, the flat-save loss scans walk `runs().flatten()`, the
//! thumbnail reads a transient `to_contiguous()` (only below the box threshold — a
//! larger layer's thumbnail reads its rows, `layer_thumbnail`), `layer_canvas_image` and the
//! sampling-plate `copy_layer` copy rows through `canvas_clip` + `row_segments`, and the 16-bit
//! structure promotion goes through `promote_raster`; the `.rz` layer reader and the WARP original
//! reader build `unseeded`, and a reopened placed layer whose bytes equal its 8-bit asset ADOPTS
//! the asset's plane (`materialize_byte`: `same_bytes` → `reidentified`), so it shares every tile
//! as at place time. Since 13B-2c-3b the residual is **0**: the tap-walk resample inputs
//! (`transform_layer`'s exact and resample arms, `perspective_layer`, the geometry set's plain arm,
//! `geometry` rotate/flip, `resize`, `doc_warp::render_pixels`, `render8`'s Sample arm)
//! bind ONE transient owned copy (`to_contiguous_with_job(job)?`
//! where a job is in hand, else `to_contiguous().ok()?`) dropped with its block — a per-tap tile
//! lookup would slow the interactive transform inner loop — so an allocation failure answers `None`
//! / `ALLOCATION` instead of panicking; the profile conversion walks `runs().flatten()`, the
//! retouch expansion copies rows through `row_segments`, the byte scoped analysis reads
//! `sample_at`, and both retouch temp documents are
//! `DrDocument::from_raster(LayerRaster::unseeded(plate))` read back through `runs()`
//! (content-aware) or `read_rect` of the domain rect (`deposit_into` takes `&LayerRaster`). The
//! accepted cost is the WARM path: a repeated edit on one input plane (a second `warp_edit`
//! re-reads `binding.source_pixels`) pays a full transient copy per edit where it used to hit the
//! view cache — measured by `phase13b_tile_sharing`'s `transforms/warm` rows (6 MP: `warp_edit#2`
//! 699.6 → 686.2 ms, one sample; views held 72064016 bytes → 0); it missed no bound, so no
//! mitigation is planned (dropped 2026-10-30, the 13B status). `contiguous_image()` (read
//! in production only by the cropped delete and the crop's padded background since 13B-2c-3b —
//! the cache's read path, kept for them and the test oracles; an `Arc` BY VALUE) is served from
//! ONE process-wide bounded view cache (since 13B-3b-1
//! in `contiguous_views.rs`, shared with the typed `PrecisionImage`; `layer_raster` re-exports
//! `contiguous_view_bytes` and the two bounds; `CONTIGUOUS_CACHE_BYTES` 256
//! MiB (13B-6's decision), `CONTIGUOUS_CACHE_ENTRIES` 256, LRU, one live entry per
//! plane, keyed on the plane INDEX via `TilePlane::weak_index` so `weak_count` is unaffected,
//! seeded by `new` / `rebuilt` — `LayerRaster::unseeded` is `new` without the seed, for the planes
//! nothing reads whole: `rendered_group`'s synthetic (read only through `row_segments` /
//! `sample_at`), the `.rz` asset reader, the `.rz` layer reader, the WARP original reader, the
//! converted plane (`Colored8::into_raster`), the resampled render, the filtered cache output,
//! `render8`'s quantized 16-bit render (13B-3e-2), Place's 1×1 placeholder, the eight geometry
//! outputs (`transform_layer`'s exact and resample arms, the geometry set's plain arm,
//! `perspective_layer`, `geometry` rotate/flip, `resize`, `doc_warp::render_pixels`, the retouch
//! expansion) and the two retouch temp documents — materialized outside the lock with a re-check);
//! a report records the views of the supplied documents' planes as `contiguous_views` cache bytes
//! (top-level `contiguous_view_bytes`; `contiguous_views_of(walked)` clones them under the lock,
//! `record_contiguous_views` pins and records them, and eviction scopes before/after with ONE walk)
//! and `dr_mixed_resources_evict_caches` drops every view. It is still BOUND ONCE per raster per
//! operation, at the top of the owning function or block — never inside a loop body or a
//! per-row/per-sample closure; a per-sample reader uses `sample_at` instead. NO `Deref<Target =
//! RgbaImage>` and NO `PartialEq` — since 13B-2c-2b compare `same_bytes` (raster to raster: tiles
//! through `TilePlane::same_bits`, a mixed pair through the TILED side's `equals_raw` over the
//! contiguous side's image; symmetric) or `equals_image` (raster to an owned image, its first
//! `w·h·4` bytes) when bytes are meant, `ptr_eq` when identity is; neither touches the view cache
//! (the five former `*contiguous_image()` comparison sites — `doc_rotate::exact_geometry_changed`,
//! `warp_native::attach_byte`, which now compares the raw original BEFORE building a raster,
//! `artwork_document`, `doc_content`, `doc_lock::freezing_alpha`, whose restore reads `before`
//! through `row_segments` — use them). `to_contiguous_with_job(job)` (`pub(crate)`,
//! `doc_color_policy`'s per-layer conversion) is the job-polled whole-layer copy: once per tile
//! (tiled), once before the copy (contiguous); `to_contiguous` is it with `JobContext::NONE`. A
//! cancel returns the control's own sentence and an allocation failure `ALLOCATION` —
//! `materialize_with_job` tells them apart with `JobContext::cancelled` (a flag read, not a
//! checkpoint), never by matching text. `byte_len()` answers `w·h·4` without a view;
//! `shared_tile_count` is the test oracle. `LayerRaster::filled(w, h, value)` (`pub(crate)`,
//! 13B-3d-3b) is one repeated sample over `TilePlane::filled` — one tile per tile shape, NO seed,
//! `new`'s contiguous fallback when the store refuses — the narrowing's masked-adjustment plane
//! (`precision_conversion_narrow`). Both identity caches (`style_cache`, `doc_group_query`'s
//! content-box memo) key on `LayerRasterKey` (`key` / `same` / `is_dead`), never on a materialized
//! `Arc`; `record_resources` records the index as `tile_structure` and the tiles under the caller's
//! category (contiguous: 2a's two records).

use std::sync::Arc;

use crate::blood;
use crate::contiguous_views::{self, PlaneKey, View};
use crate::job_control::JobContext;
use crate::pixels::{Rgba, RgbaImage};
use crate::raster::{Raster, RasterKey, RasterRows};

pub use crate::contiguous_views::{
    contiguous_view_bytes, CONTIGUOUS_CACHE_BYTES, CONTIGUOUS_CACHE_ENTRIES,
};

/// The allocation-failure sentence of every layer-raster copy: the rect
/// writers raise it too (`doc_heal` / `doc_inpaint`); a cancelled job-polled
/// copy returns the control's sentence instead — `Raster::copied` tells
/// the two apart with `JobContext::cancelled`, never by matching text.
pub(crate) const ALLOCATION: &str = "could not allocate layer raster storage";

/// A byte layer's straight-alpha RGBA8 pixels, immutable and shared.
pub type LayerRaster = Raster<[u8; 4], 4>;

/// The runs of one row span (see [`Raster::row_segments`]).
pub type LayerRowSegments<'a> = RasterRows<'a, [u8; 4]>;

/// A non-owning identity handle onto a [`LayerRaster`].
pub(crate) type LayerRasterKey = RasterKey<[u8; 4]>;

impl LayerRaster {
    /// Takes ownership of `image` as a fresh, uniquely identified raster:
    /// tiled, with `image` itself seeding the view cache; contiguous when the
    /// tile store refuses it.
    pub fn new(image: RgbaImage) -> Self {
        match Self::tiled(&image, false) {
            Some(raster) => raster.seeded(image),
            None => Self::shared(Arc::new(image)),
        }
    }

    /// Exactly [`Self::new`] without the view-cache seed (the same
    /// contiguous fallback): for a raster nobody reads whole a seed would
    /// only evict a live view. Its callers: the `rendered_group` synthetic
    /// (read only through `row_segments` / `sample_at`), the `.rz` asset
    /// reader, the `.rz` layer reader and the WARP original reader (an open
    /// seeds no view), the converted plane (`Colored8::into_raster`), the
    /// resampled render, the filtered cache output, Place's 1×1
    /// placeholder, the eight geometry outputs (`transform_layer`'s exact and
    /// resample arms, the geometry set's plain arm, `perspective_layer`,
    /// `geometry` rotate/flip, `resize`, `doc_warp::render_pixels`, the
    /// retouch expansion), the two retouch temp documents
    /// (`DrDocument::from_raster(LayerRaster::unseeded(plate))`) and, since
    /// 13B-3e-4b, the 16→8 / float→8 narrowing's base raster, WARP original
    /// and 1×1 placeholders (`precision_conversion_narrow`).
    pub fn unseeded(image: RgbaImage) -> Self {
        Self::tiled(&image, false).unwrap_or_else(|| Self::shared(Arc::new(image)))
    }

    /// A `width`×`height` raster of `value` everywhere over
    /// `TilePlane::filled` (one tile per tile shape, 13B-3d-3b), no seed; the
    /// contiguous fallback of [`Self::new`] when the store refuses it.
    pub(crate) fn filled(width: u32, height: u32, value: [u8; 4]) -> Self {
        Self::tiled_of(width, height, value).unwrap_or_else(|| {
            Self::shared(Arc::new(RgbaImage::from_pixel(width, height, Rgba(value))))
        })
    }

    /// The raster holding `image`, sharing every tile of `self` that `image`
    /// leaves bitwise unchanged (same dimensions, tiled `self`), else
    /// [`Self::new`]. Always a fresh identity, even when nothing changed.
    pub fn rebuilt(&self, image: RgbaImage) -> Self {
        match self.tiled_after(&image) {
            Some(raster) => raster.seeded(image),
            None => Self::new(image),
        }
    }

    /// Caches `image` as the plane's view (the writer already holds it).
    fn seeded(self, image: RgbaImage) -> Self {
        if let Some(plane) = self.tile_plane() {
            contiguous_views::seed(
                PlaneKey::Rgba8(plane.weak_index()),
                View::Rgba8(Arc::new(image)),
            );
        }
        self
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
        samples: &[[u8; 4]],
    ) -> Result<Option<Self>, String> {
        self.with_rect_with_job(x, y, w, h, samples, JobContext::NONE)
    }

    /// [`Self::with_rect`] polling `job`: once per visited tile (tiled,
    /// `TilePlane::with_rect_with_job`), once per rect row of the compare and
    /// of the copy plus [`Self::to_contiguous_with_job`]'s own check
    /// (contiguous). Err: the control's own sentence for a cancel.
    pub(crate) fn with_rect_with_job(
        &self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        samples: &[[u8; 4]],
        job: JobContext<'_>,
    ) -> Result<Option<Self>, String> {
        let copy = |raster: &Self| raster.to_contiguous_with_job(job);
        self.with_rect_and((x, y, w, h), samples, job, job, copy, Self::new)
    }

    /// The legacy whole-image view: the adopted Arc of a contiguous raster,
    /// else the cached (or freshly materialized and cached) view of the
    /// tiles. No production caller since 13B-2c-3b; the cache's read path,
    /// kept for the test oracles (48 test files) and 13B-6.
    /// Bind ONCE per raster per operation, outside every loop and per-sample
    /// closure (module doc). An allocation failure while materializing
    /// panics ("could not allocate layer raster storage"), which the FFI's
    /// `catch_unwind` reports as an internal error.
    pub fn contiguous_image(&self) -> Arc<RgbaImage> {
        let Some(plane) = self.tile_plane() else {
            return self.shared_picture().expect("a plane or a picture");
        };
        contiguous_views::view(PlaneKey::Rgba8(plane.weak_index()), || {
            View::Rgba8(Arc::new(self.to_contiguous().expect(ALLOCATION)))
        })
        .into_rgba8()
        .expect("a byte plane's view is an RGBA8 image")
    }

    /// An owned copy of the pixels, admitted through
    /// `precision_image::reserved_vec`. Err: "could not allocate layer raster
    /// storage".
    pub fn to_contiguous(&self) -> Result<RgbaImage, String> {
        self.to_contiguous_with_job(JobContext::NONE)
    }

    /// [`Self::to_contiguous`] polling `job`: once per tile (tiled), once
    /// before the copy (contiguous). Err: [`ALLOCATION`] for an allocation
    /// failure, the control's own sentence for a cancel.
    pub(crate) fn to_contiguous_with_job(&self, job: JobContext<'_>) -> Result<RgbaImage, String> {
        self.copied(true, ALLOCATION, job)
    }

    /// The flat-save list's alpha facts of these bytes
    /// (`doc_preservation::alpha_facts`), as `flat_scan`'s bits: scanned on the first ask, where the
    /// samples lie, and kept for this raster and every clone, which share the
    /// bytes. They cannot go stale: nothing writes a built raster's bytes, and
    /// every writer answers a new identity, of which nothing is known.
    pub(crate) fn alpha_facts_once(&self) -> u32 {
        self.facts().get_or_init(|| {
            let mut found = 0;
            blood::raster_alpha_facts(self.number(), &mut found);
            found
        })
    }

    /// Whether [`Self::alpha_facts_once`] has answered for these bytes.
    pub(crate) fn alpha_facts_known(&self) -> bool {
        self.facts().get().is_some()
    }
}
