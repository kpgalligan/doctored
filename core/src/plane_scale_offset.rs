//! Apply Image's Scale and Offset: Add and Subtract on the UNCLAMPED sum,
//! `v = clamp((b ± s) / scale + offset, 0, 1)`, then the fade by opacity.
//!
//! Why the blend table cannot carry them: its Addition is `min(b + s, 1)` and
//! its Subtract `max(b − s, 0)` (`blend.rs`), so the excess is gone before
//! anything could divide it. Scale 2 with offset ½ is the one pair that keeps
//! a whole difference `b − s` in 0…1 (`(b − s)/2 + ½`), which is what a
//! split into a smooth layer and a detail layer is rebuilt from by hand.
//!
//! Units are the planes' own unit interval: `scale` in [1, 2], `offset` in
//! [−1, 1] (the app's −255…255 levels divided by 255 at every depth). The
//! identity pair (1, 0) never runs it: at that pair the
//! formula IS the table's Addition and Subtract (both operands are in 0…1, so
//! `clamp` and `min`/`max` agree), and [`PlaneBlend::new`] keeps the table
//! for it, so every result the plane blenders gave before is bit-identical.
//! Any other pair is refused with every mode but Addition and Subtract.
//!
//! The fade is the compositor's own W3C step (`blend::composite_blended`)
//! over an opaque backdrop, exactly as `doc_plane::blend_triple` runs it for
//! the table, so there is one copy of "blend, then fade by opacity".
//!
//! The formula and the ranges are Blood's (`blood/plane_scale_offset.blood`).
use crate::blend::BlendMode;
use crate::blood;

/// The blend one plane pixel runs: the table, or Add/Subtract scaled.
#[derive(Clone, Copy)]
pub(crate) struct PlaneBlend {
    mode: BlendMode,
    /// 0 the table, 1 a scaled Addition, 2 a scaled Subtract.
    scaled: i32,
    scale: f32,
    offset: f32,
}

impl PlaneBlend {
    /// `mode` with `scale` and `offset`, or the refusal's sentence: a
    /// non-finite or out-of-range value, or a non-identity pair with any mode
    /// but Addition and Subtract. The identity pair keeps the table.
    pub(crate) fn new(mode: BlendMode, scale: f32, offset: f32) -> Result<Self, &'static str> {
        let mut scaled = 0;
        match blood::plane_blend_new(mode.to_c(), scale, offset, &mut scaled) {
            3 => Err("plane blend scale must be finite in [1,2]"),
            4 => Err("plane blend offset must be finite in [-1,1]"),
            5 => Err("plane blend scale and offset apply to Add and Subtract only"),
            _ => Ok(Self {
                mode,
                scaled,
                scale,
                offset,
            }),
        }
    }

    /// One pixel: the (already inverted) operands as unit triples, blended
    /// and faded by `opacity` over an opaque backdrop. Dissolve dithers at `xy`.
    pub(crate) fn triple(self, b: [f32; 3], s: [f32; 3], opacity: f32, xy: (i64, i64)) -> [f32; 3] {
        let mut out = [0.0; 3];
        blood::plane_blend_triple(
            self.scaled,
            self.mode.to_c(),
            self.scale,
            self.offset,
            &b,
            &s,
            opacity,
            xy.0,
            xy.1,
            &mut out,
        );
        out
    }
}
