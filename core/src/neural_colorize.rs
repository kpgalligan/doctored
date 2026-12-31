//! The colour kernel of Filters ▸ Neural Filters ▸ Colorize (M4 phase
//! 2). DDColor predicts Lab chroma from luminance at a fixed square size;
//! this module builds the model's input from a layer, adjusts the predicted
//! chroma with the classical Colorize sliders, and carries it onto
//! the layer's own full-resolution L*.
//!
//! **Input** (`input`). Each source pixel's L* in the document's own profile
//! (`MatrixTrc::to_pcs_xyz64` → `icc_lut::xyz_to_lab`; alpha ignored, the
//! model sees the whole layer) is resized to `side²` by
//! `sampling_walk::resize_into` (`Kernel::Bilinear`, which widens on
//! reduction), and each cell is written as the sRGB gray of Lab(L, 0, 0)
//! (`lab::lab_to_srgb`): DDColor's own pipeline feeds exactly that gray.
//!
//! **Adjustments** (`adjusted_plane`), on the model's `side²` chroma, in
//! order: Color Artifact Reduction is a Gaussian of σ =
//! `ARTIFACT_SIGMA_MAX`·r/100 model pixels (separable, clamped edges,
//! binary64, the taps `sampling_gaussian::gaussian_taps_in`), which smooths the
//! blotches a colourisation model leaves without touching luminance;
//! Saturation scales a*, b* by `1 + s/50` (−50 is gray, +50 doubles chroma);
//! the three balances add `(v/50)·BALANCE_CHROMA` along the unit a*b*
//! direction of the named sRGB primary (positive is the second-named colour:
//! red, green, blue), as Color Balance pushes towards one end of each axis.
//! Saturation and balance are affine, so applying them before the
//! weights-sum-to-one upscale equals applying them per output pixel.
//!
//! **Reconstruction** (`reconstruct`). Per output pixel, the source pixel's
//! own L* and the bilinear sample of the adjusted plane at `s = (o + 0.5)·
//! side/dim` (`Kernel::weights_f64`, clamped taps). When Lab(L, a, b) lies
//! outside the profile's gamut the chroma is scaled by the largest `t` in
//! [0, 1] (16 bisection steps) whose colour is inside, so hue and L* are
//! kept and only chroma gives way. L* is never altered, so the source's
//! luminance and detail survive up to the encoder's quantization; alpha is
//! copied bit-exact.
//!
//! The arithmetic is Blood's (`blood/neural_colorize.blood`). What stays here is the request, the refusals and the
//! document's profile, which answers for a run of pixels and encodes a row at a time.
use serde::Deserialize;

use crate::adjust_calibrated::Encoder;
use crate::blood;
use crate::blood_host::{Hosted, Transfer};
use crate::icc_transform::MatrixTrc;
use crate::job_control::JobContext;
use crate::precision_image::reserved_vec;
use crate::sampling::Unorm;

/// The smallest model side accepted: below it the model sees too few cells
/// for any image structure (and `neural_tiling`'s smallest tile is the same).
pub(crate) const MIN_SIDE: u32 = 16;
/// The largest model side accepted: DDColor is converted at 512², and twice
/// that bounds the host's input and plane buffers (12 MiB and 8 MiB of f32).
pub(crate) const MAX_SIDE: u32 = 1024;
const NO_SRGB: &str = "colorize needs the sRGB model";

/// Colorize's classical sliders (module doc), as Blood holds them.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Adjust {
    pub saturation: f64,
    pub cyan_red: f64,
    pub magenta_green: f64,
    pub yellow_blue: f64,
    pub color_artifact_reduction: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    #[serde(default)]
    saturation: f64,
    #[serde(default)]
    cyan_red: f64,
    #[serde(default)]
    magenta_green: f64,
    #[serde(default)]
    yellow_blue: f64,
    #[serde(default)]
    color_artifact_reduction: f64,
}

impl Adjust {
    /// The sliders from a JSON object, every key optional (0); refuses
    /// malformed JSON, an unknown key, a text over 4 KiB, a balance or
    /// saturation outside −50…50 and an artifact reduction outside 0…100.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        if text.len() > 4096 {
            return Err("colorize adjustments exceed 4 KiB".into());
        }
        let invalid = |e: serde_json::Error| format!("invalid colorize adjustments: {e}");
        // An object only: serde would also read a struct from a JSON array.
        let value: serde_json::Value = serde_json::from_str(text).map_err(invalid)?;
        if !value.is_object() {
            return Err("invalid colorize adjustments: expected a JSON object".into());
        }
        let r: Request = serde_json::from_value(value).map_err(invalid)?;
        for (key, value) in [
            ("saturation", r.saturation),
            ("cyan_red", r.cyan_red),
            ("magenta_green", r.magenta_green),
            ("yellow_blue", r.yellow_blue),
        ] {
            if !value.is_finite() || !(-50.0..=50.0).contains(&value) {
                return Err(format!("colorize {key} must be -50 to 50"));
            }
        }
        let artifact = r.color_artifact_reduction;
        if !artifact.is_finite() || !(0.0..=100.0).contains(&artifact) {
            return Err("colorize color_artifact_reduction must be 0 to 100".into());
        }
        Ok(Self {
            saturation: r.saturation,
            cyan_red: r.cyan_red,
            magenta_green: r.magenta_green,
            yellow_blue: r.yellow_blue,
            color_artifact_reduction: artifact,
        })
    }

    /// The Lab of sRGB's red, green and blue, along which the three balances push; zeros for one that
    /// is 0.
    fn primaries(&self) -> Result<[[f32; 3]; 3], String> {
        let mut out = [[0.0; 3]; 3];
        for (k, value) in [self.cyan_red, self.magenta_green, self.yellow_blue]
            .into_iter()
            .enumerate()
        {
            if value != 0.0 {
                let primary = std::array::from_fn(|c| f32::from(u8::from(c == k)));
                out[k] = crate::lab::srgb_to_lab(primary).ok_or(NO_SRGB)?;
            }
        }
        Ok(out)
    }
}

/// Refuses a model side outside `MIN_SIDE…MAX_SIDE`.
pub(crate) fn check_side(side: u32) -> Result<(), String> {
    if !(MIN_SIDE..=MAX_SIDE).contains(&side) {
        return Err(format!("colorize side must be {MIN_SIDE} to {MAX_SIDE}"));
    }
    Ok(())
}

/// A layer's pixels through its document's profile.
struct Profiled<'a, T> {
    src: &'a [[T; 4]],
    model: &'a MatrixTrc,
}

impl<T: Unorm> Transfer for Profiled<'_, T> {
    fn pcs(&self, at: &[usize], out: &mut [[f64; 3]]) {
        for (xyz, &i) in out.iter_mut().zip(at) {
            let pixel = &self.src[i];
            let rgb = [0, 1, 2].map(|c| f64::from(pixel[c].raw()) / f64::from(T::MAX));
            *xyz = self.model.to_pcs_xyz64(rgb);
        }
    }
}

/// [`Profiled`] with the way back.
struct Encoded<'a, T>(Profiled<'a, T>, &'a Encoder);

impl<T: Unorm> Transfer for Encoded<'_, T> {
    fn pcs(&self, at: &[usize], out: &mut [[f64; 3]]) {
        self.0.pcs(at, out);
    }
    fn encoded(&self, linear: &[[f64; 3]], out: &mut [[f32; 3]]) {
        for (rgb, &linear) in out.iter_mut().zip(linear) {
            *rgb = self.1.rgb(linear);
        }
    }
}

/// A sample type of the colorized layer, for Blood's two exports.
pub(crate) trait Colorized: Unorm {
    /// [`reconstruct`] over flat pixels: the source and its size, the profile's PCS→linear rows, and
    /// the adjusted plane and its side. Answers Blood's status.
    fn colorize(
        source: (&[Self], (u32, u32)),
        rows: &[[f64; 3]; 3],
        plane: (&[[f64; 2]], u32),
        out: &mut [Self],
        context: u64,
        job: u64,
    ) -> i32;
}

/// [`Colorized`] of one sample type.
macro_rules! colorized {
    ($sample:ty, $export:ident) => {
        impl Colorized for $sample {
            fn colorize(
                (src, (w, h)): (&[Self], (u32, u32)),
                rows: &[[f64; 3]; 3],
                (plane, side): (&[[f64; 2]], u32),
                out: &mut [Self],
                context: u64,
                job: u64,
            ) -> i32 {
                blood::$export(src, &[w, h], rows, plane, side, out, context, job)
            }
        }
    };
}

colorized!(u8, colorize_u8);
colorized!(u16, colorize_u16);

/// The model input (module doc): `out` is channel-major RGB, `3·side²`.
pub(crate) fn input<T: Unorm>(
    src: &[[T; 4]],
    dims: (u32, u32),
    model: &MatrixTrc,
    side: u32,
    out: &mut [f32],
    job: JobContext<'_>,
) -> Result<(), String> {
    check_side(side)?;
    let cells = side as usize * side as usize;
    if out.len() != 3 * cells {
        return Err("the colorize input must hold 3 × side² samples".into());
    }
    if src.len() != dims.0 as usize * dims.1 as usize || src.is_empty() {
        return Err("the colorize source does not match its dimensions".into());
    }
    let mut lightnesses = reserved_vec::<f32>(cells)?;
    lightnesses.resize(cells, 0.0);
    let mut intermediate = vec![0.0; dims.0 as usize * side as usize];
    let rows = crate::lab::srgb_rows().ok_or(NO_SRGB)?;
    let layer = Profiled { src, model };
    let host = Hosted::<dyn Transfer>::new(&layer);
    let answer = blood::colorize_input(
        &[dims.0, dims.1],
        side,
        &rows,
        &mut intermediate,
        &mut lightnesses,
        out,
        host.context(),
        blood::host(&job),
    );
    match host.settle(answer)? {
        3 => Err(NO_SRGB.into()),
        _ => Ok(()),
    }
}

/// The adjusted chroma plane (module doc): `chroma` is channel-major a* then
/// b*, `2·side²`, in Lab units; the answer is `side²` (a*, b*) pairs.
pub(crate) fn adjusted_plane(
    chroma: &[f32],
    side: u32,
    adjust: &Adjust,
) -> Result<Vec<[f64; 2]>, String> {
    check_side(side)?;
    let cells = side as usize * side as usize;
    if chroma.len() != 2 * cells {
        return Err("the colorize chroma must hold 2 × side² samples".into());
    }
    let mut plane = reserved_vec::<[f64; 2]>(cells)?;
    plane.resize(cells, [0.0; 2]);
    let blurred = adjust.color_artifact_reduction > 0.0;
    let mut across = vec![[0.0; 2]; if blurred { cells } else { 0 }];
    let primaries = adjust.primaries()?;
    if blood::colorize_plane(
        chroma,
        side,
        &[*adjust],
        &primaries,
        &mut plane,
        &mut across,
    ) != blood::DONE
    {
        return Err("the colorize model's output is not finite".into());
    }
    Ok(plane)
}

/// The colorized layer (module doc) into `out`, the source's size.
#[allow(clippy::too_many_arguments)]
pub(crate) fn reconstruct<T: Colorized>(
    src: &[[T; 4]],
    dims: (u32, u32),
    model: &MatrixTrc,
    encoder: &Encoder,
    plane: &[[f64; 2]],
    side: u32,
    out: &mut [[T; 4]],
    job: JobContext<'_>,
) -> Result<(), String> {
    check_side(side)?;
    let (w, h) = (dims.0 as usize, dims.1 as usize);
    if src.len() != w * h || out.len() != src.len() || src.is_empty() {
        return Err("the colorize source does not match its dimensions".into());
    }
    if plane.len() != side as usize * side as usize {
        return Err("the colorize chroma must hold 2 × side² samples".into());
    }
    let layer = Encoded(Profiled { src, model }, encoder);
    let host = Hosted::<dyn Transfer>::new(&layer);
    let answer = T::colorize(
        (src.as_flattened(), dims),
        model.pcs_rows(),
        (plane, side),
        out.as_flattened_mut(),
        host.context(),
        blood::host(&job),
    );
    host.settle(answer).map(drop)
}
