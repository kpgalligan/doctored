//! `LayerRaster` as it was in Rust over `Arc`s (`core/src/layer_raster.rs` before Phase 5-2), for `blood_raster.rs`: the code is
//! unchanged but for the job and the tile store, which are the oracles' own, the view cache, which it does without, and the
//! resource report, whose records `Figures` adds up as `resources::Inventory` does.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock, Weak};

use doctored_core::pixels::{Buffer, Rgba, RgbaImage};
use doctored_core::tile_store::Sample;

use crate::job_oracle::{Job, JobContext};
use crate::tile_store_oracle::{RowSegments, TilePlane};

/// Allocations by address: bytes, references, category, and whether a cache's.
#[derive(Default)]
pub struct Inventory(BTreeMap<usize, (u64, u64, &'static str, bool)>);

impl Inventory {
    fn record(&mut self, at: usize, bytes: usize, category: &'static str, cache: bool) {
        if bytes == 0 {
            return;
        }
        let found = self.0.entry(at);
        let found = found.or_insert((bytes as u64, 0, category, cache));
        if found.3 && !cache {
            (found.2, found.3) = (category, false);
        }
        found.1 += 1;
    }
    /// A pixel buffer, which the `image` crate had in 40 bytes.
    pub fn counted<const N: usize>(
        &mut self,
        image: &Buffer<u8, N>,
        category: &'static str,
        cache: bool,
    ) {
        self.record(std::ptr::from_ref(image) as usize, 40, category, cache);
    }
    pub fn vec(&mut self, samples: &Vec<u8>, category: &'static str, cache: bool) {
        let at = samples.as_ptr() as usize;
        self.record(at, samples.capacity(), category, cache);
    }
    pub fn plane<S: Sample>(&mut self, plane: &TilePlane<S>, category: &'static str, cache: bool) {
        let mut index = true;
        plane.record_resources(&mut |at, bytes| {
            let category = if index { "tile_structure" } else { category };
            index = false;
            self.record(at, bytes, category, cache);
        });
    }
    /// A category's unique bytes, its bytes a reference and its allocations, then the cache's bytes, as the report has them.
    pub fn figures(&self) -> (BTreeMap<String, [u64; 3]>, u64) {
        let (mut categories, mut cached) = (BTreeMap::<String, [u64; 3]>::new(), 0);
        for (bytes, references, category, cache) in self.0.values() {
            let found = categories.entry(category.to_string()).or_default();
            found[0] += bytes;
            found[1] += bytes * references;
            found[2] += 1;
            cached += if *cache { *bytes } else { 0 };
        }
        (categories, cached)
    }
}

/// The allocation-failure sentence of every layer-raster copy: the rect
/// writers raise it too (`doc_heal` / `doc_inpaint`); a cancelled job-polled
/// copy returns the control's sentence instead — `materialize_with_job` tells
/// the two apart with `JobContext::cancelled`, never by matching text.
pub const ALLOCATION: &str = "could not allocate layer raster storage";

/// A byte layer's straight-alpha RGBA8 pixels, immutable and shared.
#[derive(Clone)]
pub struct LayerRaster {
    repr: Repr,
    identity: Arc<()>,
    /// The flat-save list's alpha facts of these bytes (`alpha_facts_once`),
    /// shared by every clone; every minted identity starts with an empty one.
    alpha: Arc<OnceLock<(bool, bool, bool)>>,
}

#[derive(Clone)]
enum Repr {
    Tiled(TilePlane<[u8; 4]>),
    Contiguous(Arc<RgbaImage>),
}

/// The exact `w·h` samples of `image` (an `RgbaImage` buffer may be longer).
fn samples(image: &RgbaImage) -> &[[u8; 4]] {
    let len = (image.width() as usize * image.height() as usize * 4).min(image.as_raw().len());
    image.as_raw()[..len].as_chunks::<4>().0
}

impl LayerRaster {
    /// Takes ownership of `image` as a fresh, uniquely identified raster:
    /// tiled, with `image` itself seeding the view cache; contiguous when the
    /// tile store refuses it.
    pub fn new(image: RgbaImage) -> Self {
        let (width, height) = image.dimensions();
        match TilePlane::from_contiguous_with_job(
            width,
            height,
            samples(&image),
            JobContext::new(&Job::default()),
        ) {
            Ok(plane) => {
                seed(&plane, image);
                Self::tiled(plane)
            }
            Err(_) => Self::contiguous(Arc::new(image)),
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
        let (width, height) = image.dimensions();
        match TilePlane::from_contiguous_with_job(
            width,
            height,
            samples(&image),
            JobContext::new(&Job::default()),
        ) {
            Ok(plane) => Self::tiled(plane),
            Err(_) => Self::contiguous(Arc::new(image)),
        }
    }

    /// Adopts a plane already tiled, under a fresh identity and with no
    /// view-cache seed: the 8-bit native reader's row decode
    /// (`png_rows8_read`, 13C-2b), whose layer and 8-bit source planes are
    /// built tile band by tile band and never held whole.
    pub fn from_tile_plane(plane: TilePlane<[u8; 4]>) -> Self {
        Self::tiled(plane)
    }

    /// A `width`×`height` raster of `value` everywhere over
    /// `TilePlane::filled` (one tile per tile shape, 13B-3d-3b), no seed; the
    /// contiguous fallback of [`Self::new`] when the store refuses it.
    pub fn filled(width: u32, height: u32, value: [u8; 4]) -> Self {
        match TilePlane::filled(width, height, value) {
            Ok(plane) => Self::tiled(plane),
            Err(_) => Self::contiguous(Arc::new(RgbaImage::from_pixel(width, height, Rgba(value)))),
        }
    }

    /// Adopts an existing shared image without copying (13B-2a's
    /// representation); its first write tiles it. Since 13B-2c-2c the only
    /// production caller is the `.rz` reader's 0×0 placeholder — source
    /// assets and renders tile — and the contiguous-twin test oracles.
    pub fn shared(image: Arc<RgbaImage>) -> Self {
        Self::contiguous(image)
    }

    /// The raster holding `image`, sharing every tile of `self` that `image`
    /// leaves bitwise unchanged (same dimensions, tiled `self`), else
    /// [`Self::new`]. Always a fresh identity, even when nothing changed.
    pub fn rebuilt(&self, image: RgbaImage) -> Self {
        let Repr::Tiled(plane) = &self.repr else {
            return Self::new(image);
        };
        if plane.dimensions() != image.dimensions() {
            return Self::new(image);
        }
        let next =
            match plane.rebuilt_from_with_job(samples(&image), JobContext::new(&Job::default())) {
                Ok(Some(next)) => next,
                Ok(None) => plane.clone(),
                Err(_) => return Self::new(image),
            };
        seed(&next, image);
        Self::tiled(next)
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
        self.with_rect_with_job(x, y, w, h, samples, JobContext::new(&Job::default()))
    }

    /// [`Self::with_rect`] polling `job`: once per visited tile (tiled,
    /// `TilePlane::with_rect_with_job`), once per rect row of the compare and
    /// of the copy plus [`Self::to_contiguous_with_job`]'s own check
    /// (contiguous). Err: the control's own sentence for a cancel.
    pub fn with_rect_with_job(
        &self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        samples: &[[u8; 4]],
        job: JobContext<'_>,
    ) -> Result<Option<Self>, String> {
        let image = match &self.repr {
            Repr::Tiled(plane) => {
                return Ok(plane
                    .with_rect_with_job(x, y, w, h, samples, job)?
                    .map(Self::tiled));
            }
            Repr::Contiguous(image) => image,
        };
        if samples.len() as u64 != u64::from(w) * u64::from(h) {
            return Err("tile plane sample count does not match dimensions".into());
        }
        if w == 0 || h == 0 {
            return Ok(None);
        }
        let (width, height) = image.dimensions();
        if u64::from(x) + u64::from(w) > u64::from(width)
            || u64::from(y) + u64::from(h) > u64::from(height)
        {
            return Err("tile rect leaves the plane".into());
        }
        let stride = width as usize * 4;
        let span = w as usize * 4;
        let at = |row: usize| (y as usize + row) * stride + x as usize * 4;
        let raw = image.as_raw();
        let rows = samples.chunks_exact(w as usize);
        let mut same = true;
        for (row, line) in rows.clone().enumerate() {
            job.check()?;
            if raw[at(row)..at(row) + span] != *line.as_flattened() {
                same = false;
                break;
            }
        }
        if same {
            return Ok(None);
        }
        let mut copy = self.to_contiguous_with_job(job)?;
        let target: &mut [u8] = copy.samples_mut();
        for (row, line) in rows.enumerate() {
            job.check()?;
            target[at(row)..at(row) + span].copy_from_slice(line.as_flattened());
        }
        Ok(Some(Self::new(copy)))
    }

    /// The same pixels in the same representation under a fresh identity
    /// (a writer whose edit changed no sample still answers a new raster).
    /// Every tile is shared, so a render that places an asset unchanged
    /// (`retained_source_render::Colored8::into_raster`) IS the asset's plane
    /// and counts once.
    pub fn reidentified(&self) -> Self {
        Self {
            repr: self.repr.clone(),
            identity: Arc::new(()),
            alpha: Arc::new(OnceLock::new()),
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        match &self.repr {
            Repr::Tiled(plane) => plane.dimensions(),
            Repr::Contiguous(image) => image.dimensions(),
        }
    }

    pub fn width(&self) -> u32 {
        self.dimensions().0
    }

    pub fn height(&self) -> u32 {
        self.dimensions().1
    }

    /// `w·h·4`, the pixel payload in bytes, without touching a view.
    pub fn byte_len(&self) -> u64 {
        let (width, height) = self.dimensions();
        u64::from(width) * u64::from(height) * 4
    }

    /// Tiles `self` and `other` share by pointer at the same index; 0 unless
    /// both are tiled with equal dimensions. Test oracle.
    pub fn shared_tile_count(&self, other: &Self) -> usize {
        match (&self.repr, &other.repr) {
            (Repr::Tiled(a), Repr::Tiled(b)) => a.shared_tile_count(b),
            _ => 0,
        }
    }

    /// Whether `self` holds exactly `other`'s sample storage: equal
    /// dimensions and either the same contiguous `Arc` or every tile shared by
    /// pointer. Pointer identity only, never a byte compare
    /// (`drdc_reopen_plan`'s adoption term).
    pub fn shares_samples(&self, other: &Self) -> bool {
        if self.dimensions() != other.dimensions() {
            return false;
        }
        match (&self.repr, &other.repr) {
            (Repr::Contiguous(a), Repr::Contiguous(b)) => Arc::ptr_eq(a, b),
            (Repr::Tiled(a), Repr::Tiled(b)) => {
                a.shared_tile_count(b) == a.columns() as usize * a.rows() as usize
            }
            _ => false,
        }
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
        match &self.repr {
            Repr::Tiled(plane) => view(plane),
            Repr::Contiguous(image) => Arc::clone(image),
        }
    }

    /// An owned copy of the pixels, admitted through
    /// `precision_image::reserved_vec`. Err: "could not allocate layer raster
    /// storage".
    pub fn to_contiguous(&self) -> Result<RgbaImage, String> {
        self.to_contiguous_with_job(JobContext::new(&Job::default()))
    }

    /// [`Self::to_contiguous`] polling `job`: once per tile (tiled), once
    /// before the copy (contiguous). Err: [`ALLOCATION`] for an allocation
    /// failure, the control's own sentence for a cancel.
    pub fn to_contiguous_with_job(&self, job: JobContext<'_>) -> Result<RgbaImage, String> {
        match &self.repr {
            Repr::Tiled(plane) => materialize_with_job(plane, job),
            Repr::Contiguous(image) => {
                job.check()?;
                let raw = image.as_raw();
                let mut samples = crate::job_oracle::reserved_vec::<u8>(raw.len())
                    .map_err(|_| ALLOCATION.to_string())?;
                samples.extend_from_slice(raw);
                RgbaImage::from_raw(image.width(), image.height(), samples)
                    .ok_or_else(|| ALLOCATION.to_string())
            }
        }
    }

    /// Bytes equality with `other`: `false` when dimensions differ; tiles
    /// compare through `TilePlane::same_bits`, a tiled raster against a
    /// contiguous one through the tiled side's [`Self::equals_raw`], two
    /// contiguous rasters by `Arc::ptr_eq` or else their `w·h` samples equal.
    /// Symmetric; never touches the view cache.
    pub fn same_bytes(&self, other: &Self) -> bool {
        if self.dimensions() != other.dimensions() {
            return false;
        }
        match (&self.repr, &other.repr) {
            (Repr::Tiled(a), Repr::Tiled(b)) => a.same_bits(b),
            (Repr::Contiguous(a), Repr::Contiguous(b)) => {
                Arc::ptr_eq(a, b) || samples(a) == samples(b)
            }
            (Repr::Tiled(_), Repr::Contiguous(image)) => {
                self.equals_raw(image.dimensions(), image.as_raw())
            }
            (Repr::Contiguous(image), Repr::Tiled(_)) => {
                other.equals_raw(image.dimensions(), image.as_raw())
            }
        }
    }

    /// Bytes equality with an owned image (its first `w·h·4` bytes). Never
    /// touches the view cache.
    pub fn equals_image(&self, image: &RgbaImage) -> bool {
        self.equals_raw(image.dimensions(), image.as_raw())
    }

    /// Bytes equality with `raw` of `dimensions`: `false` unless the
    /// dimensions match and `raw` holds at least `w·h·4` bytes; compares
    /// exactly the first `w·h·4` (the `samples()` rule). No view.
    pub fn equals_raw(&self, dimensions: (u32, u32), raw: &[u8]) -> bool {
        if dimensions != self.dimensions() {
            return false;
        }
        let len = dimensions.0 as usize * dimensions.1 as usize * 4;
        if raw.len() < len {
            return false;
        }
        let chunks = raw[..len].as_chunks::<4>().0;
        match &self.repr {
            Repr::Tiled(plane) => plane.equals_contiguous(chunks),
            Repr::Contiguous(image) => samples(image) == chunks,
        }
    }

    /// `tile_store::TilePlane::read_rect` semantics: row-major samples;
    /// zero-area → `Some(vec![])`; a rect that leaves the plane → `None`.
    /// Bounds are checked in u64, so no `x + w` can wrap. `None` also when
    /// the copy cannot be allocated.
    pub fn read_rect(&self, x: u32, y: u32, w: u32, h: u32) -> Option<Vec<[u8; 4]>> {
        self.read_rect_with_job(x, y, w, h, JobContext::new(&Job::default()))
            .ok()
            .flatten()
    }

    /// [`Self::read_rect`] polling `job`: once per visited tile
    /// (tiled, `TilePlane::read_rect_with_job`), once per rect row
    /// (contiguous). `Ok(None)` is `read_rect`'s `None`; `Err` is the
    /// control's cancel sentence.
    pub fn read_rect_with_job(
        &self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        job: JobContext<'_>,
    ) -> Result<Option<Vec<[u8; 4]>>, String> {
        let (width, height) = self.dimensions();
        if u64::from(x) + u64::from(w) > u64::from(width)
            || u64::from(y) + u64::from(h) > u64::from(height)
        {
            return Ok(None);
        }
        if w == 0 || h == 0 {
            return Ok(Some(Vec::new()));
        }
        let image = match &self.repr {
            Repr::Tiled(plane) => return plane.read_rect_with_job(x, y, w, h, job),
            Repr::Contiguous(image) => image,
        };
        let mut out = Vec::new();
        if out.try_reserve_exact(w as usize * h as usize).is_err() {
            return Ok(None);
        }
        let raw = image.as_raw();
        let stride = width as usize * 4;
        for row in y as usize..y as usize + h as usize {
            job.check()?;
            let start = row * stride + x as usize * 4;
            let line = &raw[start..start + w as usize * 4];
            out.extend(
                line.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| [p[0], p[1], p[2], p[3]]),
            );
        }
        Ok(Some(out))
    }

    /// Row `y`, columns `x0..x1` (exclusive), as contiguous runs `(x,
    /// samples)`, left to right and adjoining. Both representations obey
    /// `TilePlane::row_segments`'s rules verbatim (empty for `y >= height` or
    /// `x0 >= x1`; `x1` clamped to `width`). Tiled: the store's runs, one per
    /// tile column. Contiguous: ONE run `(x0, &samples[y·w + x0 .. y·w +
    /// min(x1, w)])`. No allocation, no view.
    pub fn row_segments(&self, y: u32, x0: u32, x1: u32) -> LayerRowSegments<'_> {
        let inner = match &self.repr {
            Repr::Tiled(plane) => Segments::Tiled(plane.row_segments(y, x0, x1)),
            Repr::Contiguous(image) => {
                let (width, height) = image.dimensions();
                let x1 = x1.min(width);
                let run = (y < height && x0 < x1).then(|| {
                    let row = y as usize * width as usize;
                    (x0, &samples(image)[row + x0 as usize..row + x1 as usize])
                });
                Segments::Contiguous(run)
            }
        };
        LayerRowSegments { inner }
    }

    /// Every row's runs in plane order (row-major, left to right):
    /// `row_segments(y, 0, width)` for `y` in `0..height`. No allocation, no
    /// view.
    pub fn runs(&self) -> impl Iterator<Item = &[[u8; 4]]> + '_ {
        let (width, height) = self.dimensions();
        (0..height).flat_map(move |y| self.row_segments(y, 0, width).map(|(_, run)| run))
    }

    /// The sample at `(x, y)`; `None` outside the raster. No allocation, no
    /// view.
    pub fn sample_at(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        match &self.repr {
            Repr::Tiled(plane) => plane.sample_at(x, y),
            Repr::Contiguous(image) => {
                let (width, height) = image.dimensions();
                if x >= width || y >= height {
                    return None;
                }
                Some(samples(image)[y as usize * width as usize + x as usize])
            }
        }
    }

    /// Identity (the token, `Arc::ptr_eq`).
    pub fn ptr_eq(a: &Self, b: &Self) -> bool {
        Arc::ptr_eq(&a.identity, &b.identity)
    }

    /// Live weak handles onto this raster's identity (style-cache and
    /// content-box keys). Test oracle only.
    pub fn weak_count(&self) -> usize {
        Arc::weak_count(&self.identity)
    }

    /// The identity key the style cache and the content-box memo hold.
    pub fn key(&self) -> LayerRasterKey {
        LayerRasterKey {
            image: Arc::downgrade(&self.identity),
        }
    }

    /// The address of the identity token, as an opaque storage identity
    /// (`dr_doc_layer_storage_identity`). Two rasters answer equal values
    /// exactly when [`Self::ptr_eq`] holds, for as long as either is alive.
    pub fn storage_identity(&self) -> u64 {
        Arc::as_ptr(&self.identity) as usize as u64
    }

    /// Tiled: the index as `tile_structure` and every tile under `category`
    /// (a tile shared by several rasters counts once). Contiguous: the image
    /// structure (`shared_buffer_structure`) and its sample storage under
    /// `category`, 13B-2a's two records.
    pub fn record_resources(&self, inventory: &mut Inventory, category: &'static str, cache: bool) {
        match &self.repr {
            Repr::Tiled(plane) => inventory.plane(plane, category, cache),
            Repr::Contiguous(image) => {
                inventory.counted(&**image, "shared_buffer_structure", cache);
                inventory.vec(image.as_raw(), category, cache);
            }
        }
    }

    /// The flat-save list's alpha facts of these bytes
    /// (`doc_preservation::alpha_facts`): `scan` runs on the first ask and
    /// its answer is kept for this raster and every clone, which share the
    /// bytes. It cannot go stale: nothing writes a built raster's bytes, and
    /// every writer answers a new identity, whose cell starts empty.
    pub fn alpha_facts_once(
        &self,
        scan: impl FnOnce() -> (bool, bool, bool),
    ) -> (bool, bool, bool) {
        *self.alpha.get_or_init(scan)
    }

    /// Whether [`Self::alpha_facts_once`] has answered for these bytes.
    pub fn alpha_facts_known(&self) -> bool {
        self.alpha.get().is_some()
    }

    /// The tiled plane, `None` for the contiguous form (a 0×0 placeholder or
    /// a tile-store refusal): the tile pool's write (13C-1) keys these tiles
    /// and writes a contiguous raster's PNG as it always did.
    pub fn tile_plane(&self) -> Option<&TilePlane<[u8; 4]>> {
        match &self.repr {
            Repr::Tiled(plane) => Some(plane),
            Repr::Contiguous(_) => None,
        }
    }

    fn tiled(plane: TilePlane<[u8; 4]>) -> Self {
        Self {
            repr: Repr::Tiled(plane),
            identity: Arc::new(()),
            alpha: Arc::new(OnceLock::new()),
        }
    }

    fn contiguous(image: Arc<RgbaImage>) -> Self {
        Self {
            repr: Repr::Contiguous(image),
            identity: Arc::new(()),
            alpha: Arc::new(OnceLock::new()),
        }
    }
}

/// The runs of one row span (see [`LayerRaster::row_segments`]).
pub struct LayerRowSegments<'a> {
    inner: Segments<'a>,
}

enum Segments<'a> {
    Tiled(RowSegments<'a, [u8; 4]>),
    Contiguous(Option<(u32, &'a [[u8; 4]])>),
}

impl<'a> Iterator for LayerRowSegments<'a> {
    type Item = (u32, &'a [[u8; 4]]);

    fn next(&mut self) -> Option<Self::Item> {
        match &mut self.inner {
            Segments::Tiled(runs) => runs.next(),
            Segments::Contiguous(run) => run.take(),
        }
    }
}

/// A non-owning identity handle onto a [`LayerRaster`].
#[derive(Clone)]
pub struct LayerRasterKey {
    image: Weak<()>,
}

impl LayerRasterKey {
    /// Same identity (`std::ptr::eq` on the weak pointers).
    pub fn same(&self, other: &Self) -> bool {
        std::ptr::eq(self.image.as_ptr(), other.image.as_ptr())
    }

    /// The raster this key named has been dropped.
    pub fn is_dead(&self) -> bool {
        self.image.strong_count() == 0
    }
}

/// The cache is the live core's alone, so a view here is made anew each time.
fn seed(_plane: &TilePlane<[u8; 4]>, _image: RgbaImage) {}

fn view(plane: &TilePlane<[u8; 4]>) -> Arc<RgbaImage> {
    Arc::new(materialize_with_job(plane, JobContext::new(&Job::default())).expect(ALLOCATION))
}

fn materialize_with_job(
    plane: &TilePlane<[u8; 4]>,
    job: JobContext<'_>,
) -> Result<RgbaImage, String> {
    let (width, height) = plane.dimensions();
    let samples = plane.to_contiguous_with_job(job).map_err(|e| {
        if job.cancelled() {
            e
        } else {
            ALLOCATION.to_string()
        }
    })?;
    RgbaImage::from_raw(width, height, samples.into_flattened()).ok_or_else(|| ALLOCATION.into())
}
