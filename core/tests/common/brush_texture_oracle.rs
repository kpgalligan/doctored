//! The Rust kernel `blood/brush_texture.blood` replaced, kept as its oracle: the core's own code as it
//! stood, the level built by the core.

use doctored_core::blood::probe::brush::{tile_level, PatternTile, TileLevel};

use crate::blend_oracle::lum;
use crate::pattern_tile_oracle::sample;

/// The tile's level at its scale, anchored at the canvas origin, and the depth.
pub struct BrushTexture {
    level: TileLevel,
    depth: f64,
}

impl BrushTexture {
    pub fn new(tile: &PatternTile, scale: f64, depth: f64) -> Self {
        Self {
            level: tile_level(tile, scale, 0.0),
            depth,
        }
    }

    pub fn factor(&self, x: i64, y: i64) -> f64 {
        let p = sample(&self.level, (0.0, 0.0), x as f64, y as f64, false);
        // `style_texture::texture_heights_with_job`'s read, its master copy.
        let t = f64::from(lum([p[0], p[1], p[2]]) * p[3]);
        1.0 - self.depth * (1.0 - t)
    }
}
