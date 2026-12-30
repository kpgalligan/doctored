//! Auto-Align Layers' Vignette Removal (phase 2b-3): one radial falloff
//! fitted to the registered overlaps of a stack, and the per-pixel stops that
//! divide it out. Plain numbers only; the adapters are `doc_align_vignette`
//! and `precision_align_vignette`, which read each layer's linear light
//! through a closure and apply the stops with `sampling_lens::
//! apply_vignette_stops` (Lens Correction's per-pixel gain).
//!
//! THE MODEL (take2's V re-read, `scripts/photoshop-probe/
//! panorama_lens_reread.py`: Photoshop's three frames share one curve). ONE
//! coefficient `a` for the stack and the falloff V(ρ) = `lens_model::
//! pa_falloff([a, 0, 0], ρ²)` = 1 + a·ρ², ρ the distance of a pixel centre
//! from its layer rect's centre over `lens_model::vignette_radius` (so the
//! farthest pixel centre is at ρ = 1). It acts on linear light, the luminance
//! Y being the mean of the three linear channels. Every layer is multiplied
//! by `gain / V(ρ)`, where `gain` is the mean of V over every pixel centre of
//! every listed layer (Photoshop scaled each frame by about its mean falloff,
//! 0.9 on take2). A per-layer log exposure is a nuisance of the fit only and
//! is never applied (that is Seamless Tones' job).
//!
//! The numbers are `blood/align_vignette.blood`'s. Rust keeps the walk over the sample grids, because a
//! sample reads two layers through the document's closure, and the sample list.
//!
//! THE FIT. Every ordered pair i < j of frames samples a grid over the part
//! of frame i's rect that a 64 × 64 probe finds inside frame j (through
//! `H_j⁻¹·H_i`, each `map` taking a layer's canvas point to the reference's),
//! its spacing set so the pairs share [`MAX_SAMPLES`] in proportion to their
//! overlap area. Each grid pixel and the NEAREST pixel of frame j it maps to
//! (no interpolation: the falloff is smooth and the picture is not) are kept
//! when both are present and both luminances are in (DARK, BRIGHT), and give
//! d = ln Y_i − ln Y_j with ρ_i², ρ_j². For a coefficient `a` the exposures
//! e (the first frame's pinned at 0) are the least-squares solution of
//! d − ln V(ρ_i) + ln V(ρ_j) = e_i − e_j, with a 1e-9 ridge so a frame no
//! sample reaches stays at 0; the objective is the residual. Its normal
//! matrix does not depend on `a`, so it is factored once. `a` is the best of
//! 65 evenly spaced values over `COEFFICIENT_RANGE` refined by 50
//! golden-section steps between that value's neighbours
//! (`AutoAlignSphere.focal`'s pattern).
//!
//! WHY THE NUMBERS:
//! - `COEFFICIENT_RANGE` −15/16…1: V(1) never falls below
//!   `lens_model`'s 1/16 floor (four stops, the darkest falloff a profile
//!   corrects), and a lens that brightens its corners by more than double
//!   is not a vignette.
//! - `DARK` 0.01 and `BRIGHT` 0.9 (linear Y): below 1% a code step is a
//!   large share of the value and ln Y is noise; near white the picture
//!   clips, so its ratio no longer follows the falloff.
//! - [`MAX_SAMPLES`] 2^18: each sample is one ratio of two pixels, so a
//!   quarter-million of them measure a smooth two-parameter curve far below
//!   a code, while the fit stays a few MiB and a fraction of a second.
//! - [`MIN_SAMPLES`] 1,000: fewer ratios than that is an overlap of a few
//!   hundred pixels or a picture that is all clipped or black, too little to
//!   tell a falloff from the scene.
//! - The 1e-9 ridge: the normal matrix's entries are sample counts (at least
//!   1), so 1e-9 moves a solved exposure by far less than any sample's
//!   rounding, and it keeps a frame with no samples from making the matrix
//!   singular.
use crate::blood::{self, DONE};
use crate::job_control::{JobContext, CANCELLED};
use crate::puppet_mesh::{Place, Rect};

/// Every pair's samples together; see the module doc.
pub(crate) const MAX_SAMPLES: usize = 1 << 18;
/// The fewest kept samples the fit measures from; see the module doc.
pub(crate) const MIN_SAMPLES: usize = 1_000;

/// The refusal when the kept samples are fewer than [`MIN_SAMPLES`].
pub const TOO_LITTLE_OVERLAP: &str = "Vignette removal found too little overlap between \
     the layers to measure the vignette. Nothing was changed.";
/// `blood/align_vignette.blood`'s status for an exposure system with no factor.
const SINGULAR: i32 = 3;

/// One kept ratio: the two frames, d = ln Y_i − ln Y_j, and ρ_i², ρ_j².
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Sample {
    i: u32,
    j: u32,
    d: f64,
    ri: f64,
    rj: f64,
}

impl Sample {
    /// For the tests: the two frames and d, ρ_i², ρ_j².
    pub(crate) fn new([i, j]: [u32; 2], [d, ri, rj]: [f64; 3]) -> Self {
        Self { i, j, d, ri, rj }
    }
}

/// The fit's sample list at its largest: [`MAX_SAMPLES`] records of 32
/// bytes (two u32 frame indices and three f64), 8 MiB. The normal matrix,
/// which grows with the layer count, is [`system_bytes`].
pub(crate) const FIT_SCRATCH_BYTES: u64 = MAX_SAMPLES as u64 * std::mem::size_of::<Sample>() as u64;

/// The exposure system's bytes for `frames` frames: the normal matrix and
/// its Cholesky factor (n² f64 each) and three vectors of n.
pub(crate) fn system_bytes(frames: usize) -> u64 {
    let n = frames as u64;
    n.saturating_mul(n)
        .saturating_mul(16)
        .saturating_add(n.saturating_mul(24))
}

/// One layer of the fit: its canvas rect and its map (row-major, the layer's
/// canvas point to the reference's).
pub struct VignetteFrame {
    pub rect: Rect,
    pub map: [f64; 9],
}

/// A [`VignetteFrame`] as Blood reads it.
#[repr(C)]
pub(crate) struct Frame {
    rect: Place,
    map: [f64; 9],
}

/// `frames` for Blood.
pub(crate) fn placed(frames: &[VignetteFrame]) -> Vec<Frame> {
    let place = |f: &VignetteFrame| Frame {
        rect: f.rect.into(),
        map: f.map,
    };
    frames.iter().map(place).collect()
}

/// The fitted falloff: `coefficient` is `a`, `gain` the mean of V over every
/// pixel centre of every frame, `samples` the ratios kept.
#[derive(Clone, Copy, Debug)]
pub struct VignetteFit {
    pub coefficient: f64,
    pub gain: f64,
    pub samples: u64,
}

/// A frame's radial geometry: its centre in canvas pixels and 1/R².
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Radial {
    centre: [f64; 2],
    inverse_r2: f64,
}

impl Radial {
    pub fn of(rect: Rect) -> Self {
        let mut out = Self::default();
        blood::vignette_radial(&[rect.into()], &mut out);
        out
    }

    /// The correction in stops at the canvas point (x, y) of this frame's
    /// layer: log2(gain) − log2 V(ρ), V held at `lens_model`'s 1/16 floor
    /// (which `COEFFICIENT_RANGE` already keeps it above at every pixel
    /// centre).
    pub fn stops(&self, fit: &VignetteFit, x: f64, y: f64) -> f32 {
        let mut out = 0.0;
        blood::vignette_frame_stops(&[*self], fit.coefficient, fit.gain, x, y, &mut out);
        out
    }
}

/// One pair's sampling grid: the pixel box of frame i it walks and its
/// counts per side.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct PairGrid {
    i: usize,
    j: usize,
    map: [f64; 9],
    origin: [i64; 2],
    size: [f64; 2],
    count: [usize; 2],
}

/// The fit (module doc). `linear(frame, x, y)` is frame `frame`'s pixel at
/// canvas pixel (x, y) in linear light, or `None` outside its rect or below
/// full alpha. Refuses [`TOO_LITTLE_OVERLAP`] below [`MIN_SAMPLES`].
pub(crate) fn fit(
    frames: &[VignetteFrame],
    linear: impl Fn(usize, i64, i64) -> Option<[f64; 3]>,
    job: JobContext<'_>,
) -> Result<VignetteFit, String> {
    let n = frames.len();
    if n < 2 {
        return Err(TOO_LITTLE_OVERLAP.into());
    }
    let radial: Vec<Radial> = frames.iter().map(|f| Radial::of(f.rect)).collect();
    let frames = placed(frames);
    let host = blood::host(&job);
    let refused = |_| "could not allocate the vignette fit".to_string();
    let mut grids: Vec<PairGrid> = Vec::new();
    grids.try_reserve_exact(n * (n - 1) / 2).map_err(refused)?;
    grids.resize(n * (n - 1) / 2, PairGrid::default());
    let (mut count, mut capacity) = (0, 0);
    let answer = blood::vignette_grids(
        &frames,
        MAX_SAMPLES,
        &mut grids,
        host,
        &mut count,
        &mut capacity,
    );
    if answer == blood::CANCELLED {
        return Err(CANCELLED.into());
    }
    grids.truncate(count);
    let mut samples: Vec<Sample> = Vec::new();
    samples
        .try_reserve_exact(capacity.min(MAX_SAMPLES))
        .map_err(refused)?;
    let mut walked = 0usize;
    'pairs: for grid in &grids {
        let [nx, ny] = grid.count;
        let one = std::slice::from_ref(grid);
        for gy in 0..ny {
            for gx in 0..nx {
                job.every(walked)?;
                walked += 1;
                if samples.len() == samples.capacity() {
                    break 'pairs;
                }
                let (mut place, mut found) = ([0; 4], false);
                blood::vignette_place(one, gx, gy, &mut place, &mut found);
                if !found {
                    continue;
                }
                let Some(a) = linear(grid.i, place[0], place[1]) else {
                    continue;
                };
                let Some(b) = linear(grid.j, place[2], place[3]) else {
                    continue;
                };
                let mut sample = Sample::default();
                blood::vignette_sample(one, &radial, &place, &a, &b, &mut sample, &mut found);
                if found {
                    samples.push(sample);
                }
            }
        }
    }
    if samples.len() < MIN_SAMPLES {
        return Err(TOO_LITTLE_OVERLAP.into());
    }
    let (mut coefficient, mut gain) = (0.0, 0.0);
    match blood::vignette_fit(
        &frames,
        &radial,
        &samples,
        host,
        &mut coefficient,
        &mut gain,
    ) {
        blood::CANCELLED => return Err(CANCELLED.into()),
        SINGULAR => return Err("the vignette fit's exposure system is singular".into()),
        answer => debug_assert_eq!(answer, DONE),
    }
    Ok(VignetteFit {
        coefficient,
        gain,
        samples: samples.len() as u64,
    })
}
