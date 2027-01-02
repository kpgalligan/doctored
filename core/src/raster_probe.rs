//! A raster's crate-private half for the tests, one trait for both kinds, and a block that Blood is to refuse. The app never
//! calls one.

use super::Raster;
use crate::block::probe::Weak;
use crate::block::{Block, Kind, Nursery};
use crate::blood;
use crate::gray_raster::GrayRaster;
use crate::job_control::{DrJobControl, JobContext};
use crate::layer_raster::LayerRaster;
use crate::pixels::Buffer;
use crate::resources::Inventory;
use crate::tile_store::{Sample, TilePlane};
use std::collections::BTreeMap;
use std::sync::Arc;

/// A category's unique bytes, its bytes a reference and its allocations, then the cache's bytes.
pub type Figures = (BTreeMap<String, [u64; 3]>, u64);

fn figures(inventory: &Inventory) -> Figures {
    let report = inventory.report(0, 0);
    let categories = report["categories"].as_object().expect("an object");
    let of = |item: &serde_json::Value, key: &str| item[key].as_u64().expect("a number");
    let categories = categories.iter().map(|(name, item)| {
        let keys = ["unique_bytes", "referenced_bytes", "allocation_count"];
        (name.clone(), keys.map(|key| of(item, key)))
    });
    (categories.collect(), inventory.cache_bytes())
}

fn job(control: Option<&DrJobControl>) -> JobContext<'_> {
    control.map_or(JobContext::NONE, JobContext::new)
}

/// A rect's place and size.
pub type Rect = (u32, u32, u32, u32);

/// The constructors, writers and copies that the two kinds have under names or sentences of their own.
pub trait RasterProbe<S: Sample, const N: usize>: Sized + Clone {
    fn p_new(image: Buffer<u8, N>) -> Self;
    fn p_rebuilt(&self, image: Buffer<u8, N>) -> Self;
    fn p_with_rect(
        &self,
        rect: Rect,
        samples: &[S],
        control: Option<&DrJobControl>,
    ) -> Result<Option<Self>, String>;
    fn p_copy(&self, control: Option<&DrJobControl>) -> Result<Buffer<u8, N>, String>;
}

macro_rules! probed {
    ($raster:ty, $sample:ty, $n:literal, $copy:ident) => {
        impl RasterProbe<$sample, $n> for $raster {
            fn p_new(image: Buffer<u8, $n>) -> Self {
                Self::new(image)
            }
            fn p_rebuilt(&self, image: Buffer<u8, $n>) -> Self {
                self.rebuilt(image)
            }
            fn p_with_rect(
                &self,
                (x, y, w, h): Rect,
                samples: &[$sample],
                control: Option<&DrJobControl>,
            ) -> Result<Option<Self>, String> {
                self.with_rect_with_job(x, y, w, h, samples, job(control))
            }
            fn p_copy(&self, control: Option<&DrJobControl>) -> Result<Buffer<u8, $n>, String> {
                self.$copy(job(control))
            }
        }
    };
}
probed!(LayerRaster, [u8; 4], 4, to_contiguous_with_job);
probed!(GrayRaster, u8, 1, to_image_with_job);

/// A key, as the caches hold one.
#[derive(Clone)]
pub struct Key<S>(super::RasterKey<S>);

impl<S: Sample> Key<S> {
    pub fn same(&self, other: &Self) -> bool {
        self.0.same(&other.0)
    }
    pub fn names<const N: usize>(&self, raster: &Raster<S, N>) -> bool {
        self.0.names(raster)
    }
    pub fn is_dead(&self) -> bool {
        self.0.is_dead()
    }
}

impl<S: Sample, const N: usize> Raster<S, N> {
    pub fn p_from_tile_plane(plane: TilePlane<S>) -> Self {
        Self::from_tile_plane(plane)
    }
    pub fn p_reidentified(&self) -> Self {
        self.reidentified()
    }
    pub fn p_tile_plane(&self) -> Option<&TilePlane<S>> {
        self.tile_plane()
    }
    pub fn p_shares_samples(&self, other: &Self) -> bool {
        self.shares_samples(other)
    }
    pub fn p_equals_raw(&self, dimensions: (u32, u32), raw: &[u8]) -> bool {
        self.equals_raw(dimensions, raw)
    }
    pub fn p_read_rect(
        &self,
        (x, y, w, h): Rect,
        control: Option<&DrJobControl>,
    ) -> Result<Option<Vec<S>>, String> {
        self.read_rect_with_job(x, y, w, h, job(control))
    }
    pub fn p_key(&self) -> Key<S> {
        Key(self.key())
    }
    pub fn p_storage_identity(&self) -> u64 {
        self.storage_identity()
    }
    /// The facts by a scan of the test's own.
    pub fn p_facts_once(&self, scan: impl FnOnce() -> u32) -> u32 {
        self.facts().get_or_init(scan)
    }
    pub fn p_facts_known(&self) -> Option<u32> {
        self.facts().get()
    }
    /// What the rasters are recorded as, each under `category`, in one report.
    pub fn p_figures(rasters: &[&Self], category: &'static str, cache: bool) -> Figures {
        let mut inventory = Inventory::default();
        for raster in rasters {
            raster.record_resources(&mut inventory, category, cache);
        }
        figures(&inventory)
    }
    /// What holds the raster's samples: the plane's block or the picture's.
    pub fn p_child(&self) -> Weak {
        Weak::of(&self.held().child)
    }
    /// The raster's strong handles.
    pub fn p_held_by(&self) -> u64 {
        self.block.counts().0
    }
    /// Blood copying `n` bytes of the raster's picture, or the plane's first tiles, which traps past their end.
    pub fn p_read_past(&self, n: usize) {
        blood::raster_to_contiguous(self.number(), &mut vec![0; n], 0);
    }
}

impl LayerRaster {
    pub fn p_filled(width: u32, height: u32, value: [u8; 4]) -> Self {
        Self::filled(width, height, value)
    }
    /// The facts as the flat-save list asks for them.
    pub fn p_alpha_facts(&self) -> u32 {
        self.alpha_facts_once()
    }
}

impl GrayRaster {
    pub fn p_row<'a>(&'a self, y: u32, x0: u32, x1: u32, scratch: &'a mut Vec<u8>) -> &'a [u8] {
        self.row(y, x0, x1, scratch)
    }
    pub fn p_cache_figures(&self) -> Figures {
        let mut inventory = Inventory::default();
        self.record_cache_resources(&mut inventory);
        figures(&inventory)
    }
}

/// Blood making a raster over `object` as if it lent a picture, which traps when it lends none.
pub fn raster_of_object<T: Send + Sync + 'static>(object: Arc<T>) {
    let block = Block::foreign(object).expect("memory");
    let (nursery, mut out) = (Nursery::new(), 0);
    blood::raster_of_picture(nursery.number(), block.number(), &mut out);
}

/// Blood making a raster of a plane as if it were a picture, and of a raster as if it were a plane: each traps.
pub fn raster_of_another_kind(raster: &LayerRaster, as_plane: bool) {
    let (nursery, mut out) = (Nursery::new(), 0);
    if as_plane {
        blood::raster_of_plane(nursery.number(), raster.number(), &mut out);
    } else {
        let plane = raster.tile_plane().expect("a plane").number();
        blood::raster_of_picture(nursery.number(), plane, &mut out);
    }
    drop(nursery.take(out, Kind::Raster));
}
