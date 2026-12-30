//! The Rust kernel `blood/paint_mode.blood` replaced, kept as its oracle: the core's own code as it
//! stood (what a code names).

use doctored_core::blood::probe::blend::BlendMode;

/// `DR_BLEND_BEHIND`.
pub const BEHIND_CODE: i32 = 28;
/// `DR_BLEND_CLEAR`.
pub const CLEAR_CODE: i32 = 29;

/// How a Brush stroke, a Fill or a Stroke meets the layer's pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintBlend {
    /// A layer blend mode, through the W3C step (Normal is source-over).
    Mode(BlendMode),
    /// Paint under the layer's pixels (module doc).
    Behind,
    /// Take the paint's alpha off the layer's (module doc).
    Clear,
}

impl PaintBlend {
    /// A raw `DrBlendMode` value from a paint, Fill or Stroke entry point: 28
    /// is Behind, 29 Clear, anything else [`BlendMode::from_c`]'s answer.
    pub fn from_c(code: i32) -> Option<Self> {
        match code {
            BEHIND_CODE => Some(PaintBlend::Behind),
            CLEAR_CODE => Some(PaintBlend::Clear),
            _ => BlendMode::from_c(code).map(PaintBlend::Mode),
        }
    }
}
