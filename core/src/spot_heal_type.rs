//! The Spot Healing Brush's Type option: Content-Aware (the
//! default and the PatchMatch inpaint it always was), Proximity Match and
//! Create Texture.
//!
//! Each type is ONE synthesis step and nothing else. What every type hands
//! back is `inpaint_em::inpaint_plane`'s contract — a window-sized colour
//! plane carrying the hole AND its one-pixel outer ring, and the solve region
//! (the hole grown by one pixel) — so the shipped healing write-backs
//! (`doc_heal::heal_window_into_pixels_with_context` for bytes,
//! `heal_writeback::heal_with_selection_channels` at 16/32 bits and on CMYK
//! ink) blend every type's invention into the destination's lighting exactly
//! as they blend the inpaint's. There is no second blend, and Content-Aware
//! is the same call it always was, so its bytes cannot move.
//!
//! - **Proximity Match** copies ONE patch: the whole region translated by the
//!   offset whose neighbourhood best matches the stroke's own band of
//!   surrounding picture (`proximity_match`). A single rigid copy keeps the
//!   source's structure intact rather than re-assembling it.
//! - **Create Texture** builds a texture from the pixels UNDER the stroke
//!   (`create_texture`): it fits the low-frequency trend of the stroke's band
//!   of surroundings, keeps only the pixels under the stroke whose residual
//!   stays inside that band's own range (the blemish the stroke is there to
//!   remove does not, so it is never tiled back), tiles the kept residual's
//!   blocks over the region in a seeded order, and adds the trend back. Its
//!   texture comes only from pixels under the stroke, so a second stroke over
//!   the same area rebuilds the texture from the first stroke's result.
//!
//! [`SpotHealParams`] holds the candidate knobs the Photoshop take compares
//! (`examples/spot_heal_variants.rs`); [`SHIPPED`] is the set every caller
//! uses. Both new types run in `blood/spot_heal_type.blood`.

use serde::Deserialize;

use crate::blood;
use crate::doc_inpaint::Caller;
use crate::inpaint_em::inpaint_plane;
use crate::inpaint_sample::Sample;
use crate::job_control::JobContext;
use crate::patchmatch::Plane;

/// The Spot Healing Brush's Type. The wire spelling (MCP `type`, the typed
/// retouch request's `"type"`) is the snake-case name; the C code is
/// [`SpotHealType::from_code`]'s.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpotHealType {
    /// PatchMatch inpainting from the band around the stroke.
    #[default]
    ContentAware,
    /// A texture built from the pixels under the stroke.
    CreateTexture,
    /// The best-matching neighbouring patch, copied whole.
    ProximityMatch,
}

impl SpotHealType {
    /// 0 Content-Aware, 1 Create Texture, 2 Proximity Match; `None` for any
    /// other code — a refusal, never a fallback to a type nobody asked for.
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::ContentAware),
            1 => Some(Self::CreateTexture),
            2 => Some(Self::ProximityMatch),
            _ => None,
        }
    }
}

/// The knobs of the two new types. `band` is the band of surroundings in px
/// both read (Proximity Match's comparison band, Create Texture's trend and
/// admission range); `tile` is Create Texture's preferred block side and
/// `detrend` whether it removes the plane trend before tiling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpotHealParams {
    pub band: usize,
    pub tile: usize,
    pub detrend: bool,
}

/// The parameters every caller uses: the take's H0 (a 4 px band, 7 px
/// tiles, detrended). A 4 px band is wide enough to carry an edge's
/// direction and narrow enough that it describes the stroke's own
/// surroundings rather than the picture beyond them; a 7 px block is
/// PatchMatch's own patch side, the scale at which the rest of the inpaint
/// already treats texture as texture.
pub const SHIPPED: SpotHealParams = SpotHealParams {
    band: 4,
    tile: 7,
    detrend: true,
};

/// Proximity Match's refusal when no offset inside the window carries the
/// whole region onto clean picture.
pub(crate) const PROXIMITY_NO_PATCH: &str = "Proximity Match found no clean patch beside the stroke as large as the stroke itself; use a smaller brush, or the Content-Aware type.";

/// Create Texture's refusal when the stroke covers no pixel with colour.
pub(crate) const TEXTURE_NOTHING: &str = "Create Texture has nothing to build a texture from: the pixels under the stroke are transparent in the sampled picture.";

/// One component's synthesis by `kind`, with `inpaint_plane`'s return
/// contract: the colour plane (the hole and its one-pixel outer ring
/// written) and the solve region (the hole grown by one pixel, a coverage
/// byte per window pixel).
///
/// `solid` marks the window pixels whose sampled colour is real (alpha at or
/// over the half rule); only Create Texture reads it, and `None` there means
/// every hole pixel is solid. `ring`, `seed`, `fine_sdf`, `caller` and `lift`
/// are `inpaint_plane`'s; Proximity Match reads the ring (its search radius)
/// and the distance field, Create Texture the distance field and the seed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn synthesize<S: Sample, const C: usize>(
    kind: SpotHealType,
    params: SpotHealParams,
    plane: Plane<S, C>,
    solid: Option<&[bool]>,
    ring: f32,
    seed: u64,
    fine_sdf: Option<Vec<f32>>,
    caller: Caller,
    lift: u32,
    control: JobContext<'_>,
) -> Result<(Vec<S>, Vec<u8>), String> {
    match kind {
        SpotHealType::ContentAware => {
            inpaint_plane(plane, ring, seed, fine_sdf, caller, lift, control)
        }
        SpotHealType::ProximityMatch => proximity_match(&plane, params, ring, fine_sdf, control),
        SpotHealType::CreateTexture => {
            create_texture(&plane, params, solid, seed, fine_sdf, control)
        }
    }
}

/// Proximity Match: the region copied whole from the offset within `ring` whose band of
/// `params.band` px matches best.
fn proximity_match<S: Sample, const C: usize>(
    plane: &Plane<S, C>,
    params: SpotHealParams,
    ring: f32,
    fine_sdf: Option<Vec<f32>>,
    control: JobContext<'_>,
) -> Result<(Vec<S>, Vec<u8>), String> {
    let (mut sdf, measured) = plane.distance_memory(fine_sdf);
    let mut region = vec![0; plane.w * plane.h];
    let mut source = plane.rgb.clone();
    let answer = S::proximity(
        &plane.sizes(),
        &plane.rgb,
        &plane.hole,
        &plane.data,
        plane.permitted(),
        &mut source,
        &mut region,
        &mut sdf,
        measured,
        params.band as f32,
        ring,
        blood::host(&control),
    );
    blood::finished(answer)?;
    if answer != blood::DONE {
        return Err(PROXIMITY_NO_PATCH.to_string());
    }
    Ok((source, region))
}

/// Create Texture: the region tiled with blocks of the texture under the stroke, over the trend of
/// the band around it.
fn create_texture<S: Sample, const C: usize>(
    plane: &Plane<S, C>,
    params: SpotHealParams,
    solid: Option<&[bool]>,
    seed: u64,
    fine_sdf: Option<Vec<f32>>,
    control: JobContext<'_>,
) -> Result<(Vec<S>, Vec<u8>), String> {
    let (mut sdf, measured) = plane.distance_memory(fine_sdf);
    let mut region = vec![0; plane.w * plane.h];
    let mut source = plane.rgb.clone();
    let answer = S::texture(
        &plane.sizes(),
        &plane.rgb,
        &plane.hole,
        &plane.data,
        plane.permitted(),
        solid.unwrap_or(&[]),
        &mut source,
        &mut region,
        &mut sdf,
        measured,
        params.band as f32,
        params.tile,
        u32::from(params.detrend),
        seed,
        blood::host(&control),
    );
    blood::finished(answer)?;
    if answer != blood::DONE {
        return Err(TEXTURE_NOTHING.to_string());
    }
    Ok((source, region))
}
