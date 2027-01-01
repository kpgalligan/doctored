//! The Magnetic Lasso's per-capture edge map ([`DrEdgeMap`],
//! `dr_edge_map_create`): the edge samples (`blood/edge_trace_cost.blood`'s `gradients`) of
//! one image, computed in 16×16 tiles on first touch and kept, so that a
//! host session tracing the same capture on every pointer move computes each
//! sample once rather than once per move.
//!
//! A map answers for one image only: it records the dimensions and the
//! address of the pixel buffer it was made from and refuses any other
//! ("edge map was made for another image"). A `DrImage`'s pixels never
//! change after it is made, so an address with matching dimensions is that
//! image while the host keeps it alive. It holds at most [`MAP_CAP`] samples;
//! a tile that would pass that drops every tile first. A trace copies every
//! sample it uses out of the map before it costs anything, so what the map
//! holds or drops can never change a result: a trace is the same with any map
//! of its image or with a fresh one.
//!
//! The lookup and the filling of a tile are Blood's (`blood/edge_map.blood`); the memory and its lock are here.
//! All of it is allocated with the map, as zeroed pages no tile has touched, since Blood cannot grow it.

use crate::edge_trace::REFUSAL_CAP;
use crate::pixels::RgbaImage;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// A tile's side in pixels.
const TILE: u32 = 16;
/// Samples per tile.
const TILE_SAMPLES: usize = (TILE * TILE) as usize;
/// The most samples a map holds: eight refusal caps (8,388,608 samples,
/// 64 MB), room for the tiles of several largest corridors at once while a
/// session can never grow without bound.
pub(crate) const MAP_CAP: usize = 8 * REFUSAL_CAP as usize;
/// A tile not computed yet.
const EMPTY: u32 = u32::MAX;

/// The edge samples of one image, behind a lock so any thread may trace.
pub struct DrEdgeMap {
    tiles: Mutex<Tiles>,
}

struct Tiles {
    width: u32,
    height: u32,
    /// The address of the image's pixel buffer.
    pixels: usize,
    /// Per tile (raster order), its slot in `samples`, or [`EMPTY`].
    slots: Vec<u32>,
    /// [`TILE_SAMPLES`] per slot, row-major within the tile, for as many tiles as the map may hold; a
    /// tile cut by the image's right or bottom edge leaves the rest of its slot unused.
    samples: Vec<[f32; 2]>,
    /// The slots filled, or `None` while a trace has them: one that did not come back leaves it, and
    /// the next trace drops every tile.
    used: Option<u64>,
}

impl DrEdgeMap {
    /// An empty map of `image` holding at most [`MAP_CAP`] samples.
    pub(crate) fn new(image: &RgbaImage) -> Self {
        Self::with_cap(image, MAP_CAP)
    }

    /// An empty map of `image` holding at most `cap` samples (at least one
    /// tile's worth whatever `cap` says).
    pub(crate) fn with_cap(image: &RgbaImage, cap: usize) -> Self {
        let (width, height) = image.dimensions();
        let tiles = width.div_ceil(TILE) as usize * height.div_ceil(TILE) as usize;
        let room = (cap / TILE_SAMPLES).max(1).min(tiles);
        DrEdgeMap {
            tiles: Mutex::new(Tiles {
                width,
                height,
                pixels: image.as_raw().as_ptr() as usize,
                slots: vec![EMPTY; tiles],
                samples: vec![[0.0; 2]; room * TILE_SAMPLES],
                used: Some(0),
            }),
        }
    }

    /// Locks the map for one trace of `image`; another image refuses.
    pub(crate) fn samples<'a>(&'a self, image: &'a RgbaImage) -> Result<EdgeSamples<'a>, String> {
        // A panic inside a trace (caught at the FFI boundary) leaves the lock
        // poisoned and `used` unset, so its tiles are dropped here and the map is used on.
        let mut tiles = self.tiles.lock().unwrap_or_else(PoisonError::into_inner);
        if image.dimensions() != (tiles.width, tiles.height)
            || image.as_raw().as_ptr() as usize != tiles.pixels
        {
            return Err("edge map was made for another image".into());
        }
        if tiles.used.is_none() {
            tiles.slots.fill(EMPTY);
            tiles.used = Some(0);
        }
        Ok(EdgeSamples {
            tiles,
            raw: image.as_raw(),
        })
    }

    /// The samples the map holds now, tiles' unused tails included.
    pub(crate) fn cached(&self) -> usize {
        let tiles = self.tiles.lock().unwrap_or_else(PoisonError::into_inner);
        tiles.used.unwrap_or(0) as usize * TILE_SAMPLES
    }
}

/// A locked map and the pixels it samples.
pub(crate) struct EdgeSamples<'a> {
    tiles: MutexGuard<'a, Tiles>,
    raw: &'a [u8],
}

/// What a kernel borrows of a map: the image's bytes and size, the tiles' slots, their samples and
/// how many are filled.
pub(crate) struct Lent<'a> {
    pub(crate) raw: &'a [u8],
    pub(crate) size: [u32; 2],
    pub(crate) slots: &'a mut [u32],
    pub(crate) samples: &'a mut [[f32; 2]],
    pub(crate) used: &'a mut u64,
}

impl EdgeSamples<'_> {
    /// `kernel`'s answer over the map.
    pub(crate) fn lend<T>(&mut self, kernel: impl FnOnce(Lent<'_>) -> T) -> T {
        let tiles = &mut *self.tiles;
        let mut used = tiles.used.take().unwrap_or(0);
        let answer = kernel(Lent {
            raw: self.raw,
            size: [tiles.width, tiles.height],
            slots: &mut tiles.slots,
            samples: &mut tiles.samples,
            used: &mut used,
        });
        tiles.used = Some(used);
        answer
    }
}
