//! Auto-Align's feature registration: the homography taking
//! one grey frame's points to another's, from the corners of `blood/feature_points.blood`.
//! Plain numbers only; the FFI is `ffi_feature_register`. The host runs it
//! beside Vision's registration, cross-checks either answer on its inliers
//! and vouches for its own with the same agreement score as Vision's
//! (`AutoAlign.register`).
//!
//! THE LENS TEST (rulings 3 and 4). Two models fitted to the inliers: H, the plain
//! homography (k = 0), and Geometric Distortion's model, one radial
//! coefficient k shared by both frames' lenses and the homography P_k
//! between the corrected points (`blood/align_distortion_pair.blood`, its
//! one implementation). The lens model predicts a floating point p at
//! D_k(P_k(D_k⁻¹(p))), D_k the frame's radial map about its centre. The
//! DEPARTURE is the WORST inlier's distance between the two predictions, in
//! frame pixels (ruling 4: the quantity ruling 2's evidence measured; an RMS
//! averages a lens's growth toward the edge with the flat centre): what the lens term changes where the
//! matches are. It is measured at the matches, not at the corner, because k
//! alone is not pinned when the frames barely move (with no motion every k
//! predicts the same), while the departure then is near zero. The host
//! decides whether it is significant.
//!
//! THE MATCHES. Each floating feature's two nearest reference descriptors by
//! squared L2 distance; a pair is kept when it is MUTUAL (the reference
//! feature's nearest floating descriptor is this one) and passes the ratio
//! test, nearest < `RATIO` × second nearest (as distances).
//!
//! THE FIT. RANSAC over the matches: samples of four drawn from
//! `rng.SplitMix64` at a fixed seed (so a registration is reproducible),
//! a sample with three nearly collinear points on either side skipped, each
//! fitted by `align_distortion_match.homography` (the crate's one DLT); a
//! match is an inlier within `INLIER_DISTANCE`. At most `MAX_ITERATIONS`,
//! stopping early once the best inlier share makes an all-inlier sample
//! `CONFIDENCE` likely. The best sample's inliers are refitted, gathered
//! again under the refit, and refitted once more. Fewer than
//! `MIN_INLIERS`, or a map that is not finite, is no estimate.
//!
//! The registration is `blood/feature_register.blood`'s, with the detector and the lens model's fit, which
//! only it calls, beside it. Rust keeps the sizes it takes and the memory plan.
use crate::align_distortion::Match;
use crate::blood;

/// The smallest frame side registered: a frame this small holds no
/// descriptor window, so anything smaller is a caller's mistake.
pub(crate) const MIN_SIDE: usize = 16;

/// The largest frame side registered. Auto-Align's analysis frames are at
/// most 2048 px; twice that bounds the kernel's planes (6 × 64 MB at 4096²)
/// whatever a caller passes.
pub(crate) const MAX_SIDE: usize = 4096;

/// The most features one frame keeps, so the most pairs (`blood/feature_points.blood`, which says why
/// 2000).
pub const MAX_FEATURES: usize = 2000;
/// ANMS's candidates per feature kept, and the longer side under which a frame is first detected at
/// twice its size, for the memory plan (`blood/feature_points.blood`).
const CANDIDATES_PER_FEATURE: usize = 4;
const UPSAMPLE_BELOW: usize = 512;
/// The plan's record sizes: a descriptor's values, a feature (its place and descriptor), a corner
/// candidate (three f32).
const DESCRIPTOR_LEN: usize = 64;
const FEATURE_BYTES: usize = 2 * size_of::<f64>() + DESCRIPTOR_LEN * size_of::<f32>();
const CANDIDATE_BYTES: usize = 3 * size_of::<f32>();

/// One registration's answer: `map` row-major (m[8] = 1), floating to
/// reference, continuous pixels; `pairs` its RANSAC inliers, (floating point,
/// reference point) in match order. The host scores its candidates on them
/// (`AutoAlign`'s cross-check and coverage gate, AutoAlignFeatures.swift).
/// `departure` is the lens test's departure on those inliers (module doc,
/// both frames at (0, 0, width, height)), `None` when no lens model fits;
/// the host decides whether it is significant.
pub struct FeatureFit {
    pub map: [f64; 9],
    pub pairs: Vec<Pair>,
    pub departure: Option<f64>,
}

pub type Pair = ([f64; 2], [f64; 2]);

/// The homography taking `floating`'s points to `reference`'s (both grey,
/// `width × height`, row-major), or `None` when the sizes are outside
/// [`MIN_SIDE`]…[`MAX_SIDE`], a buffer is the wrong length, or no estimate
/// has `MIN_INLIERS` inliers. Deterministic.
pub fn register(
    floating: &[u8],
    reference: &[u8],
    width: usize,
    height: usize,
) -> Option<FeatureFit> {
    if !(MIN_SIDE..=MAX_SIDE).contains(&width) || !(MIN_SIDE..=MAX_SIDE).contains(&height) {
        return None;
    }
    let len = width * height;
    if floating.len() != len || reference.len() != len {
        return None;
    }
    let mut map = [0.0; 9];
    let mut pairs = vec![[0.0; 4]; MAX_FEATURES];
    let (mut count, mut departure, mut found) = (0, f64::NAN, false);
    blood::feature_register(
        floating,
        reference,
        width as u32,
        height as u32,
        &mut map,
        &mut pairs,
        &mut count,
        &mut departure,
        &mut found,
    );
    let pairs = pairs[..count].iter();
    found.then(|| FeatureFit {
        map,
        pairs: pairs.map(|p| ([p[0], p[1]], [p[2], p[3]])).collect(),
        departure: (!departure.is_nan()).then_some(departure),
    })
}

/// The detection's peak working bytes for a `width × height` frame: the finest
/// level's plane and, at most, five more planes of its size alive at once
/// (the response's gradients, products and blur pass; the orientation and
/// patch planes with their blur pass come after the response is dropped),
/// level 0's plane beside them when the finest is the upsampled level
/// ([`UPSAMPLE_BELOW`], four times the pixels), the finest level's local
/// maxima (at most a quarter of its pixels, 12 bytes each, twice over for
/// the vector's growth), ANMS's radii and the features.
fn detect_scratch_bytes(width: usize, height: usize) -> u64 {
    let pixels = (width as u64).saturating_mul(height as u64);
    let float = size_of::<f32>() as u64;
    let (finest, beside) = if width.max(height) < UPSAMPLE_BELOW {
        (pixels.saturating_mul(4), pixels)
    } else {
        (pixels, 0)
    };
    let planes = finest
        .saturating_mul(6)
        .saturating_add(beside)
        .saturating_mul(float);
    let maxima = (finest / 4).saturating_mul(2 * CANDIDATE_BYTES as u64);
    let anms = (MAX_FEATURES * CANDIDATES_PER_FEATURE * size_of::<(f32, usize)>()) as u64;
    let features = (MAX_FEATURES * FEATURE_BYTES) as u64;
    planes
        .saturating_add(maxima)
        .saturating_add(anms)
        .saturating_add(features)
}

/// The lens model's working bytes for `count` pairs: a match record
/// each, and one evaluation's corrected points.
fn pair_coefficient_bytes(count: usize) -> u64 {
    let each = size_of::<Match>() + size_of::<Pair>();
    (count as u64).saturating_mul(each as u64)
}

/// [`register`]'s peak working bytes at `width × height`: one detection
/// with the other frame's features kept, then the matches (a row and a
/// column entry per feature, a pair each) and RANSAC's inlier indices, or
/// the lens test after them ([`pair_coefficient_bytes`] for at most
/// [`MAX_FEATURES`] inliers), whichever is larger. 0 outside the size range.
pub fn scratch_bytes(width: usize, height: usize) -> u64 {
    if !(MIN_SIDE..=MAX_SIDE).contains(&width) || !(MIN_SIDE..=MAX_SIDE).contains(&height) {
        return 0;
    }
    let features = (MAX_FEATURES * FEATURE_BYTES) as u64;
    let matching = (MAX_FEATURES
        * (size_of::<(usize, f32, f32)>()
            + size_of::<(f32, usize)>()
            + 2 * size_of::<Pair>()
            + size_of::<usize>())) as u64;
    let lens = (MAX_FEATURES * size_of::<Pair>()) as u64 + pair_coefficient_bytes(MAX_FEATURES);
    detect_scratch_bytes(width, height)
        .saturating_add(features)
        .saturating_add(matching.max(lens))
}
