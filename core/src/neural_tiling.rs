//! The tiling kernel of Filters ▸ Neural Filters (M4): Super Zoom and
//! JPEG Artifacts Removal run an image model on fixed-size square tiles, and
//! this module owns the grid, each tile's model input, the classical
//! resample under (or instead of) the model and the stitch.
//!
//! **The grid.** A tile is `tile` source pixels square: a CORE of `core =
//! tile − 2·pad` pixels plus `pad` pixels of context on every side. Cores step
//! by `core` from (0, 0), row-major, so they partition the image (the last
//! column and row are clipped); a tile reads from its core's origin less
//! `pad`, which may lie outside the image, and every read is clamped to the
//! image (edge replicate). Only the core of a tile is ever written, so the
//! output never contains a pixel the model saw within `pad` of a tile edge:
//! that is what makes the stitch seamless for a model whose receptive field
//! fits in the pad, and exact for a local one (a test's stub). Both `pad` and
//! `core` are multiples of 8, so every tile's read origin sits on the image's
//! 8×8 JPEG block grid and a model that strips JPEG blocking (FBCNN) sees the
//! blocks where the file put them.
//!
//! **Scales.** The model answers `model_scale` (1 or 4) output cells per source
//! pixel; the filter writes `scale` (1, 2 or 4), which must divide it. Each
//! output pixel's RGB is the mean of the `k × k` model cells it covers, `k =
//! model_scale / scale` (a box reduction: ×2 from a ×4 model is the mean of a
//! 2×2 block), clamped to 0…1 and rounded once. Alpha is never the model's: it
//! is always the classical Catmull-Rom sample (`classical_at`), so a
//! transparent edge zooms as the image's own resample does and a scale-1 pass
//! keeps every alpha code exactly. Without the model (Super Zoom's Enhance
//! Image Details off) RGB is that classical sample too.
//!
//! **The classical sample** is `sampling`'s separable Catmull-Rom
//! (`Kernel::Bicubic.weights`, alpha-weighted through `accumulate_unorm` and
//! `straight_unorm`, the transform walk's arithmetic) at source position
//! `s = (o + 0.5)/scale` on each axis, with clamped taps where the transform
//! walk takes transparent ones: an upscale has no outside to fade into. At
//! scale 1 the weights are (0, 1, 0, 0), so it returns the pixel itself.
//!
//! The tiles, their input, the classical sample and the stitch are Blood's (`blood/neural_tiling.blood`); what stays
//! here is a grid's checks and its buffers' lengths.
use crate::blood;
use crate::sampling::Unorm;

/// The tile side range a grid accepts, in source pixels.
const TILE_RANGE: std::ops::RangeInclusive<u32> = 16..=1024;
/// `pad` and `core` alignment: the JPEG block (module doc).
const ALIGN: u32 = 8;

/// A tiling of a `width × height` source for a model of `model_scale`
/// written at `scale` (module doc).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileGrid {
    pub width: u32,
    pub height: u32,
    pub tile: u32,
    pub pad: u32,
    pub scale: u32,
    pub model_scale: u32,
}

/// One tile: where its `tile × tile` read starts (source pixels, possibly
/// outside the image) and its core `(x, y, w, h)` inside the image.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tile {
    pub(crate) read: [i64; 2],
    pub(crate) core: [u32; 4],
}

impl TileGrid {
    /// The grid, refusing an empty image, a tile outside 16…1024, a pad or
    /// core that is not a multiple of 8, a core under 8, a model scale other
    /// than 1 or 4, a scale other than 1, 2 or 4, and a scale that does not
    /// divide the model's.
    pub(crate) fn new(
        width: u32,
        height: u32,
        tile: u32,
        pad: u32,
        scale: u32,
        model_scale: u32,
    ) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err("neural filters need a non-empty image".into());
        }
        if !TILE_RANGE.contains(&tile) {
            return Err("neural tile must be 16 to 1024 pixels".into());
        }
        if !pad.is_multiple_of(ALIGN) {
            return Err("neural tile pad must be a multiple of 8".into());
        }
        let core = pad
            .checked_mul(2)
            .and_then(|both| tile.checked_sub(both))
            .unwrap_or(0);
        if core < ALIGN || !core.is_multiple_of(ALIGN) {
            return Err(
                "neural tile core (tile − 2·pad) must be a multiple of 8, at least 8".into(),
            );
        }
        if !matches!(model_scale, 1 | 4) {
            return Err("neural model scale must be 1 or 4".into());
        }
        if !matches!(scale, 1 | 2 | 4) {
            return Err("neural zoom must be 1, 2 or 4".into());
        }
        if !model_scale.is_multiple_of(scale) {
            return Err("neural zoom must divide the model's scale".into());
        }
        Ok(Self {
            width,
            height,
            tile,
            pad,
            scale,
            model_scale,
        })
    }

    /// The written image's size, `scale ×` the source's.
    pub(crate) fn output(&self) -> (u64, u64) {
        (
            u64::from(self.width) * u64::from(self.scale),
            u64::from(self.height) * u64::from(self.scale),
        )
    }

    /// The number of tiles.
    pub(crate) fn count(&self) -> u64 {
        let mut out = 0;
        blood::tile_count(&[*self], &mut out);
        out
    }

    /// Tile `index` in row-major order, or `None` past the last.
    pub(crate) fn tile(&self, index: u64) -> Option<Tile> {
        let mut out = Tile::default();
        (blood::tile_at(&[*self], index, &mut out) == blood::DONE).then_some(out)
    }

    /// The model input's length: three `tile²` planes.
    pub(crate) fn input_len(&self) -> usize {
        3 * self.tile as usize * self.tile as usize
    }

    /// The model output's length: three `(tile·model_scale)²` planes.
    pub(crate) fn plane_len(&self) -> usize {
        let side = self.tile as usize * self.model_scale as usize;
        3 * side * side
    }
}

/// A sample type the tiles hold, for Blood's two exports of each kernel, over flat pixels.
pub(crate) trait TileSample: Unorm {
    fn tile_input(src: &[Self], grid: &TileGrid, tile: &Tile, out: &mut [f32]);
    fn write_tile(src: &[Self], grid: &TileGrid, tile: &Tile, plane: &[f32], out: &mut [Self]);
}

/// [`TileSample`] of one sample type.
macro_rules! tile_sample {
    ($sample:ty, $input:ident, $write:ident) => {
        impl TileSample for $sample {
            fn tile_input(src: &[Self], grid: &TileGrid, tile: &Tile, out: &mut [f32]) {
                blood::$input(src, &[*grid], &[*tile], out);
            }
            fn write_tile(
                src: &[Self],
                grid: &TileGrid,
                tile: &Tile,
                plane: &[f32],
                out: &mut [Self],
            ) {
                blood::$write(src, &[*grid], &[*tile], plane, out);
            }
        }
    };
}

tile_sample!(u8, tile_input_u8, write_tile_u8);
tile_sample!(u16, tile_input_u16, write_tile_u16);

/// Writes `tile`'s model input into `out` (`grid.input_len()` floats):
/// channel-major straight RGB in 0…1, reads clamped to the image.
pub(crate) fn tile_input<T: TileSample>(
    src: &[[T; 4]],
    grid: &TileGrid,
    tile: &Tile,
    out: &mut [f32],
) {
    T::tile_input(src.as_flattened(), grid, tile, out);
}

/// Writes `tile`'s core, `scale ×` over, into the whole output `out`
/// (`grid.output()` pixels, row-major): alpha always the classical sample's; RGB the
/// mean of the `k × k` cells of the model's `plane` (`grid.plane_len()`
/// floats, channel-major) each pixel covers, or with no plane the classical sample's RGB (module doc).
pub(crate) fn write_tile<T: TileSample>(
    src: &[[T; 4]],
    grid: &TileGrid,
    tile: &Tile,
    plane: Option<&[f32]>,
    out: &mut [[T; 4]],
) {
    T::write_tile(
        src.as_flattened(),
        grid,
        tile,
        plane.unwrap_or(&[]),
        out.as_flattened_mut(),
    );
}
