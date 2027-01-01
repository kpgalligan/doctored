//! The Rust `gray_profile` as it was before `blood/gray_profile.blood` replaced it, but for what reads a document or a profile: each
//! sentence and figure over what they answered.

/// `gray_convert::TO_GRAY_BYTES_PER_PIXEL`.
const TO_GRAY_BYTES_PER_PIXEL: u64 = 41;
/// `precision_image::BOOKKEEPING_BYTES`.
const BOOKKEEPING_BYTES: u64 = 1024 * 1024;

/// The depth op's refusal from 32 bits (module doc).
pub const FLOAT_DEPTH_REFUSAL: &str = "A 32-bit Grayscale document converts to 8 or 16 Bits/Channel through HDR Toning (hdr_toning with bit_depth 8 or 16).";

/// `duotone_document`'s four refusals.
const DEPTH32_REFUSAL: &str =
    "32 Bits/Channel is unavailable in a Duotone document: the 32-bit modes are RGB and Grayscale.";
const ASSIGN_REFUSAL: &str = "Assign Profile is not available in Duotone.";
const CONVERT_REFUSAL: &str = "Convert to Profile is not available in Duotone.";
const DEPTH16_REFUSAL: &str = "16 Bits/Channel is not available in Duotone.";

pub fn non_gray_refusal(name: &str, kind: &str) -> String {
    format!(
        "“{name}” is {kind} profile: a Grayscale document is assigned and converted to Gray profiles only."
    )
}

/// The larger of a 16 → 8 edit's stage (`pixels` raster pixels at 8 B and
/// `planes` mask and channel samples at 2 B) and the result's display
/// preparation (module doc, "Memory").
pub fn eight_terms(pixels: u64, planes: u64) -> Option<u64> {
    let stage = pixels.checked_mul(8)?.checked_add(planes.checked_mul(2)?)?;
    Some(stage.max(pixels.checked_mul(TO_GRAY_BYTES_PER_PIXEL)?))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrayDepth {
    Eight,
    Sixteen,
    ThirtyTwo,
}

/// What the edit does (module doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrayOp {
    Assign,
    Convert,
    Depth(GrayDepth),
}

impl GrayOp {
    /// The menu item the op mirrors, for refusals that name it.
    pub fn menu_name(self) -> &'static str {
        match self {
            GrayOp::Assign => "Assign Profile",
            GrayOp::Convert => "Convert to Profile",
            GrayOp::Depth(GrayDepth::Eight) => "8 Bits/Channel",
            GrayOp::Depth(GrayDepth::Sixteen) => "16 Bits/Channel",
            GrayOp::Depth(GrayDepth::ThirtyTwo) => "32 Bits/Channel",
        }
    }
}

/// `gray_profile_scratch`'s refusals on a Duotone document of depth `current`.
pub fn duotone_refusal(op: GrayOp, current: GrayDepth) -> Option<&'static str> {
    match op {
        GrayOp::Assign => Some(ASSIGN_REFUSAL),
        GrayOp::Convert => Some(CONVERT_REFUSAL),
        GrayOp::Depth(GrayDepth::ThirtyTwo) => Some(DEPTH32_REFUSAL),
        GrayOp::Depth(GrayDepth::Sixteen) if current == GrayDepth::Eight => Some(DEPTH16_REFUSAL),
        GrayOp::Depth(_) => None,
    }
}

/// Which arm of `gray_depth_changed` a change took: 0 none, 1 the declared depth, 2 the grid, 3 the promotion.
pub fn depth_step(from: GrayDepth, depth: GrayDepth) -> Result<u32, String> {
    if from == depth {
        return Ok(0);
    }
    Ok(match (from, depth) {
        (GrayDepth::ThirtyTwo, _) => return Err(FLOAT_DEPTH_REFUSAL.into()),
        (_, GrayDepth::ThirtyTwo) => 3,
        (GrayDepth::Sixteen, GrayDepth::Eight) => 2,
        _ => 1,
    })
}

/// `gray_profile_scratch`'s last sum.
pub fn plan_bytes(stage: u64, pixels: u64, float_result: bool, profile: u64) -> u64 {
    let per_pixel = if float_result {
        TO_GRAY_BYTES_PER_PIXEL * 2
    } else {
        TO_GRAY_BYTES_PER_PIXEL
    };
    let display = pixels.saturating_mul(per_pixel);
    stage
        .max(display)
        .saturating_add(profile)
        .saturating_add(BOOKKEEPING_BYTES)
}

/// `cmyk_profile::eight`.
pub fn eight(v: u16) -> u16 {
    ((u32::from(v) + 128) / 257 * 257) as u16
}

/// `neutral_grid`'s pixel.
pub fn neutral(pixel: [u16; 4], eight_bits: bool) -> [u16; 4] {
    let grid = |v: u16| if eight_bits { eight(v) } else { v };
    let gray = grid(pixel[0]);
    [gray, gray, gray, grid(pixel[3])]
}
