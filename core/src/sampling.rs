//! Shared encoded-color, premultiplied-f32 sampling for transforms, resize,
//! and Gaussian blur. Byte, typed UNORM and extended f32 storage share the
//! walks. Alpha is coverage, not a fourth independent color channel; hidden
//! RGB must never enter a neighboring visible sample. No transfer-curve
//! conversion occurs.
//!
//! Resize keeps its established edge normalization and widens support for
//! reduction; transforms keep transparent out-of-bounds taps. Both use the
//! same interpolation kernels and unpremultiply before clamping, including
//! negative-lobe overshoot. Intermediate passes never quantize or clamp.
//!
//! The extended f32 domain (32-bit float documents) has no storage
//! boundary to clamp at, so its adapter supplies the two bounds UNORM gets
//! for free: an accumulated alpha below [`EXTENDED_ALPHA_FLOOR`] (2^-24) has
//! no surviving color, and RGB is clamped to the layer's own visible range (`ColorRange`) so a
//! negative lobe's ringing never leaves it. That clamp is a REPAIR, the one
//! exception to 11F's "edit output refuses, never repairs" rule; it is named
//! in `float_document`'s module doc.
//!
//! The arithmetic is Blood's (`blood/sampling.blood`): the accumulators and their finish, the kernels,
//! the resize weights and the fields' resize. What stays here is the traits the callers' sample
//! types go by, and the byte resize and blur around the `image` crate's kernels.

use crate::blood;
use crate::blood_host::Pixels;
use crate::job_control::JobContext;
use crate::pixels::{FilterType, Rgba, RgbaImage};
use crate::pixels_image::{self, Shared};
use image::imageops;
use image::GenericImageView;

#[path = "sampling_walk.rs"]
mod walk;
pub(crate) use walk::{
    map_into, resample_into, resample_rows_into, resize_into, walk_into, warp_into,
};

/// Storage specialization only: all weighted sampling keeps the same f32
/// arithmetic. Byte callers keep their historical 0..255 accumulator units.
pub(crate) trait Unorm: Copy + Default + PartialEq {
    const MAX: f32;
    fn raw(self) -> f32;
    fn quantize(value: f32) -> Self;
    /// Blood's `accumulate_taps` and `straight` of this sample type, over flat planes.
    fn accumulate(samples: &[Self], ends: &[usize], weights: &[f32], acc: &mut [f32]);
    fn straight(acc: &[f32], out: &mut [Self]);
    /// `sampling_linear`'s finish: the colour in linear light, and the alpha as a code.
    fn straight_linear(acc: &[f32; 4], linear: &mut [f32; 3]) -> Self;
    /// `ops_photographic`'s flat samples as normalized pixels, and its combine step back to them; the
    /// filter kind is its code with its two numbers, the answer Blood's status.
    fn unit_samples(samples: &[Self], out: &mut [[f32; 4]]);
    fn combined_straight(
        kind: (i32, f64, f64),
        straight: &[[f32; 4]],
        plane: &[[f32; 4]],
        out: &mut [Self],
    ) -> i32;
}
impl Unorm for u8 {
    const MAX: f32 = 255.0;
    fn raw(self) -> f32 {
        f32::from(self)
    }
    fn quantize(value: f32) -> Self {
        quantize_coverage(value)
    }
    fn accumulate(samples: &[Self], ends: &[usize], weights: &[f32], acc: &mut [f32]) {
        blood::accumulate_u8(samples, ends, weights, acc);
    }
    fn straight(acc: &[f32], out: &mut [Self]) {
        blood::straight_u8(acc, out);
    }
    fn straight_linear(acc: &[f32; 4], linear: &mut [f32; 3]) -> Self {
        let mut alpha = 0;
        blood::straight_linear_u8(acc, linear, &mut alpha);
        alpha
    }
    fn unit_samples(samples: &[Self], out: &mut [[f32; 4]]) {
        blood::unit_samples_u8(samples, out);
    }
    fn combined_straight(
        (code, a, b): (i32, f64, f64),
        straight: &[[f32; 4]],
        plane: &[[f32; 4]],
        out: &mut [Self],
    ) -> i32 {
        blood::photo_combined_straight_u8(code, a, b, straight, plane, out)
    }
}
impl Unorm for u16 {
    const MAX: f32 = 65535.0;
    fn raw(self) -> f32 {
        f32::from(self)
    }
    fn quantize(value: f32) -> Self {
        let mut out = 0;
        blood::quantize_u16(value, &mut out);
        out
    }
    fn accumulate(samples: &[Self], ends: &[usize], weights: &[f32], acc: &mut [f32]) {
        blood::accumulate_u16(samples, ends, weights, acc);
    }
    fn straight(acc: &[f32], out: &mut [Self]) {
        blood::straight_u16(acc, out);
    }
    fn straight_linear(acc: &[f32; 4], linear: &mut [f32; 3]) -> Self {
        let mut alpha = 0;
        blood::straight_linear_u16(acc, linear, &mut alpha);
        alpha
    }
    fn unit_samples(samples: &[Self], out: &mut [[f32; 4]]) {
        blood::unit_samples_u16(samples, out);
    }
    fn combined_straight(
        (code, a, b): (i32, f64, f64),
        straight: &[[f32; 4]],
        plane: &[[f32; 4]],
        out: &mut [Self],
    ) -> i32 {
        blood::photo_combined_straight_u16(code, a, b, straight, plane, out)
    }
}

/// Widest fixed transform support: Lanczos3 takes six taps per axis.
pub(crate) const MAX_TAPS: usize = 6;

/// Quantizes alpha/coverage identically for RGBA and single-channel masks.
pub(crate) fn quantize_coverage(acc: f32) -> u8 {
    let mut out = 0;
    blood::quantize_u8(acc, &mut out);
    out
}

/// Adds a weighted straight pixel in premultiplied space. The multiplication
/// order preserves the existing transform arithmetic exactly.
pub(crate) fn accumulate(acc: &mut [f32; 4], src: &[u8], weight: f32) {
    accumulate_unorm(acc, src, weight);
}

pub(crate) fn accumulate_unorm<T: Unorm>(acc: &mut [f32; 4], src: &[T], weight: f32) {
    T::accumulate(&src[..4], &[1], &[weight], acc);
}

/// How a walk's taps join their pixel's accumulator. A closure adds one tap at a time; the
/// implementations below hand Blood a whole batch.
pub(crate) trait Accumulate<P, const C: usize> {
    /// Adds the tapped `samples` to `acc`: accumulator `k`'s are `ends[k - 1]..ends[k]`.
    fn taps(&self, samples: &[P], ends: &[usize], weights: &[f32], acc: &mut [f32]);
}

impl<P: Copy, F: Fn(&mut [f32; C], P, f32), const C: usize> Accumulate<P, C> for F {
    fn taps(&self, samples: &[P], ends: &[usize], weights: &[f32], acc: &mut [f32]) {
        let mut from = 0;
        for (acc, &end) in acc.as_chunks_mut::<C>().0.iter_mut().zip(ends) {
            for (&sample, &weight) in samples[from..end].iter().zip(&weights[from..end]) {
                self(acc, sample, weight);
            }
            from = end;
        }
    }
}

/// Straight stored samples, premultiplied by their alpha plane (the last, `C − 1`): C = 4 is RGBA
/// and C = 5 a CMYK document's straight CMYKA16 ink (#1 phase 4b), the same operations in the same
/// order.
pub(crate) struct Stored;

impl<T: Unorm, const C: usize> Accumulate<[T; C], C> for Stored {
    fn taps(&self, samples: &[[T; C]], ends: &[usize], weights: &[f32], acc: &mut [f32]) {
        T::accumulate(samples.as_flattened(), ends, weights, acc);
    }
}

/// The extended f32 twin of [`Stored`]: the same premultiplied
/// accumulation over straight coverage in [0, 1], with no storage scale.
pub(crate) struct Extended;

impl Accumulate<[f32; 4], 4> for Extended {
    fn taps(&self, samples: &[[f32; 4]], ends: &[usize], weights: &[f32], acc: &mut [f32]) {
        blood::accumulate_extended(samples, ends, weights, acc);
    }
}

/// Returns straight RGBA8, dividing by RAW alpha before clamping. Dividing
/// by the alpha byte would shift color wherever a negative-lobe kernel
/// overshoots. Sub-byte alpha that rounds to zero has no surviving color.
pub(crate) fn straight(acc: [f32; 4]) -> [u8; 4] {
    straight_unorm(acc)
}

pub(crate) fn straight_unorm<T: Unorm>(acc: [f32; 4]) -> [T; 4] {
    straight_planes::<T, 4>(acc)
}

/// [`straight_unorm`] over any number of planes, alpha LAST: each colour
/// plane divides by the RAW accumulated alpha before clamping, as RGBA does
/// (C = 4 is that arithmetic bit for bit; C = 5 is CMYKA16, #1 phase 4b).
pub(crate) fn straight_planes<T: Unorm, const C: usize>(acc: [f32; C]) -> [T; C] {
    let mut out = [T::default(); C];
    T::straight(&acc, &mut out);
    out
}

/// Per-channel RGB bounds of a float layer's visible pixels (alpha > 0).
/// Filtered float output is clamped into it so ringing never leaves the
/// source's own range; see the module doc.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct ColorRange {
    pub(crate) min: [f32; 3],
    pub(crate) max: [f32; 3],
}

impl ColorRange {
    /// 0 to 1 in every channel.
    pub(crate) const UNIT: ColorRange = ColorRange {
        min: [0.0; 3],
        max: [1.0; 3],
    };
}

/// D2: an extended f32 geometry output alpha below 2^-24 becomes fully
/// transparent (alpha 0, RGB 0). 2^-24 is below one f32 ulp at 1.0 and far
/// below a 16-bit code (2^-16): the light dropped per pixel is at most
/// 2^-24 × the layer's largest RGB, invisible for ordinary values and a few
/// display codes at an extreme HDR edge (≈3.9e-3 linear at 65504); and the
/// surviving alpha × any mask coverage (≥ 2^-16) × any UI opacity stays far
/// above the renderer's 2^-96 `MIN_RENDER_ALPHA` refusal floor, which a
/// lower output floor let Lanczos tails fall under (the renderer refuses an
/// effective alpha below it, so the whole document stopped rendering).
pub(crate) const EXTENDED_ALPHA_FLOOR: f32 = 1.0 / 16_777_216.0;

/// The extended f32 twin of [`straight_unorm`], the master copy: RGB divides
/// by the RAW accumulated alpha before clamping. Where UNORM rounds sub-code
/// alpha to zero, f32 drops alpha below [`EXTENDED_ALPHA_FLOOR`] (and a NaN)
/// to transparent; RGB is clamped to `range` rather than to a code range,
/// and overshooting alpha is clamped to full coverage.
pub(crate) fn straight_extended(acc: [f32; 4], range: &ColorRange) -> [f32; 4] {
    let mut out = [0.0; 4];
    blood::straight_extended(&acc, std::slice::from_ref(range), &mut out);
    out
}

/// The shared separable interpolation kernels. Transforms normalize their
/// full support; resize normalizes the source-clipped, scale-aware support.
/// Blood knows each by its place here.
#[derive(Clone, Copy)]
pub(crate) enum Kernel {
    /// Triangle filter, 2x2 taps.
    Bilinear,
    /// Catmull-Rom bicubic, 4x4 taps.
    Bicubic,
    /// Lanczos, 6x6 taps.
    Lanczos3,
    /// Gaussian resampling (not exposed by the transform FFI).
    Gaussian,
}

impl Kernel {
    /// Half-width of the support, in source pixels.
    pub(crate) fn radius(self) -> i64 {
        match self {
            Kernel::Bilinear => 1,
            Kernel::Bicubic => 2,
            Kernel::Lanczos3 | Kernel::Gaussian => 3,
        }
    }

    pub(crate) fn taps(self) -> usize {
        2 * self.radius() as usize
    }

    /// Fills `out[..taps]` with the normalized tap weights for the continuous
    /// source coordinate `s` (pixel `k` covers `[k, k+1)`), returning the
    /// index of the first tap.
    pub(crate) fn weights(self, s: f64, out: &mut [f32; MAX_TAPS]) -> i64 {
        let mut first = 0;
        blood::kernel_weights(self as i32, false, s, out, &mut first);
        first
    }
    /// Binary64 tap normalization for a retained warp's final resample.
    pub(crate) fn weights_f64(self, s: f64, out: &mut [f64; MAX_TAPS]) -> i64 {
        let mut first = 0;
        blood::kernel_weights_f64(self as i32, s, out, &mut first);
        first
    }
}

/// Resize independent floating-point fields using the same normalized triangle
/// weights as RGBA resize. Unlike `resize`, fields have no premultiplication or
/// byte boundary; matting pyramids contain RGB estimates and scalar coverage.
/// Caller validates dimensions and reserves source/intermediate/output storage.
pub(crate) fn resize_fields<const C: usize>(
    source: &[[f32; C]],
    source_size: (u32, u32),
    target_size: (u32, u32),
    job: crate::job_control::JobContext<'_>,
) -> Result<Vec<[f32; C]>, String> {
    let mut out = vec![[0.0; C]; target_size.0 as usize * target_size.1 as usize];
    let mut intermediate = vec![0.0; source_size.0 as usize * target_size.1 as usize * C];
    let sizes = [source_size.0, source_size.1, target_size.0, target_size.1];
    blood::finished(blood::resize_fields(
        source.as_flattened(),
        C,
        &sizes,
        &mut intermediate,
        out.as_flattened_mut(),
        blood::host(&job),
    ))?;
    Ok(out)
}

/// Resizes straight RGBA8. Caller validates output dimensions/budgets.
/// Nearest and identity resize copy bytes, including latent transparent RGB.
/// Opaque images retain their established image-crate output byte-for-byte.
pub(crate) fn resize(src: &RgbaImage, w: u32, h: u32, filter: FilterType) -> RgbaImage {
    if matches!(filter, FilterType::Nearest)
        || src.dimensions() == (w, h)
        || src.pixels().all(|p| p[3] == 255)
    {
        return pixels_image::resize(src, w, h, filter);
    }
    let kernel = match filter {
        FilterType::Nearest => unreachable!(),
        FilterType::Triangle => Kernel::Bilinear,
        FilterType::CatmullRom => Kernel::Bicubic,
        FilterType::Gaussian => Kernel::Gaussian,
        FilterType::Lanczos3 => Kernel::Lanczos3,
    };
    let mut out = RgbaImage::new(w, h);
    resize_into(
        src.dimensions(),
        (w, h),
        kernel,
        |i| {
            src.get_pixel(i as u32 % src.width(), i as u32 / src.width())
                .0
        },
        Stored,
        straight,
        |i, sample| out.put_pixel(i as u32 % w, i as u32 / w, Rgba(sample)),
        false,
        crate::job_control::JobContext::NONE,
    )
    .expect("uncancellable resize");
    out
}

/// Straight RGBA8 as the unit-scale premultiplied pixels the byte Gaussians read.
struct PremultipliedBytes<'a>(&'a [u8]);

impl Pixels for PremultipliedBytes<'_> {
    fn run(&self, start: usize, out: &mut [[f32; 4]]) {
        blood::premultiply_bytes(&self.0[start * 4..(start + out.len()) * 4], out);
    }
    fn at(&self, at: &[usize], out: &mut [[f32; 4]]) {
        for (p, &i) in out.iter_mut().zip(at) {
            self.run(i, std::slice::from_mut(p));
        }
    }
}

/// Reads premultiplied float pixels of rows `top..top + rows` without
/// allocating a source copy. The Gaussian implementation materializes its own
/// intermediate buffers.
struct PremultipliedView<'a> {
    image: &'a RgbaImage,
    top: u32,
    rows: u32,
}

impl GenericImageView for PremultipliedView<'_> {
    type Pixel = image::Rgba<f32>;

    fn dimensions(&self) -> (u32, u32) {
        (self.image.width(), self.rows)
    }

    fn get_pixel(&self, x: u32, y: u32) -> Self::Pixel {
        let mut acc = [0.0; 4];
        accumulate(&mut acc, &self.image.get_pixel(x, self.top + y).0, 1.0);
        image::Rgba(acc)
    }
}

/// Gaussian blur under the caller's `job`, one `BAND_ROWS` band at a time at
/// every σ, so a cancel is answered within a band and the scratch is one
/// band's ([`blur_scratch_bytes`]). `Err` is a cancel or a refused allocation.
/// Its callers ([`fitted_blur`], which delegates below
/// `gaussian_blur_filter::FITTED_MIN_RADIUS`, and `ops::blur`) refuse σ above
/// `sampling_gaussian_fast::MAX_SIGMA` (1000), so no σ is run as a smaller one.
///
/// From `LEGACY_FAST_SIGMA` up, opaque or not, it is the radius-independent
/// `sampling_gaussian_fast` over unit-scale premultiplied
/// samples, each band converted back through [`straight`]. `band` reports
/// 0..1 over its own rows, so each tile is given its own share of the job's
/// range and this loop reports nothing itself.
///
/// Below the switch it reuses the image crate's kernel, edge extension and
/// float convolution; only the input/output alpha boundary changes. That float
/// blur does not clamp accumulated channels. Opaque input keeps the prior
/// byte output and needs no alpha conversion; which of the two runs is
/// decided once, for the whole image. Each band is the kernel run over a row
/// view of the band plus `selected_filter::legacy_halo` rows either side
/// (clamped to the image), which exceeds the kernel's half-width, so the kept
/// rows are the whole-image kernel's rows byte for byte
/// (`tests/byte_gaussian_blur_op.rs`).
pub(crate) fn blur(src: &RgbaImage, sigma: f32, job: JobContext<'_>) -> Result<RgbaImage, String> {
    use crate::selected_filter::{legacy_halo, BAND_ROWS};
    let (w, h) = src.dimensions();
    let width = w as usize;
    let mut out: Vec<u8> = crate::precision_image::reserved_vec(src.as_raw().len())?;
    out.resize(src.as_raw().len(), 0);
    let total = f64::from(h.max(1));
    if w == 0 || h == 0 {
        // Nothing to filter; the image crate answers the same empty image.
    } else if sigma >= crate::sampling_gaussian_fast::LEGACY_FAST_SIGMA {
        let read = PremultipliedBytes(src.as_raw());
        for start in (0..h).step_by(BAND_ROWS as usize) {
            let end = (start + BAND_ROWS).min(h);
            let low = crate::sampling_gaussian_fast::band_of(
                (w, h),
                f64::from(sigma),
                start..end,
                &read,
                job.range(f64::from(start) / total, f64::from(end) / total),
            )?;
            let base = start as usize * width * 4;
            blood::straight_bytes(&low, &mut out[base..base + low.len() * 4]);
        }
    } else {
        let opaque = src.pixels().all(|p| p[3] == 255);
        let halo = legacy_halo(sigma);
        for start in (0..h).step_by(BAND_ROWS as usize) {
            job.check()?;
            let end = (start + BAND_ROWS).min(h);
            let top = start.saturating_sub(halo);
            let bottom = end.saturating_add(halo).min(h);
            let skip = (start - top) as usize * width * 4;
            let kept = &mut out[start as usize * width * 4..end as usize * width * 4];
            if opaque {
                let low = imageops::blur(
                    &*imageops::crop_imm(&src.lent(), 0, top, w, bottom - top),
                    sigma,
                );
                kept.copy_from_slice(&low.as_raw()[skip..skip + kept.len()]);
            } else {
                let view = PremultipliedView {
                    image: src,
                    top,
                    rows: bottom - top,
                };
                let low = imageops::blur(&view, sigma);
                let rows = &low.as_raw()[skip..skip + kept.len()];
                for (o, p) in kept
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(rows.as_chunks::<4>().0)
                {
                    o.copy_from_slice(&straight([p[0], p[1], p[2], p[3]]));
                }
            }
            job.report(f64::from(end) / total, 6)?;
        }
    }
    RgbaImage::from_raw(w, h, out).ok_or_else(|| "invalid blurred image dimensions".into())
}

/// [`blur`]'s planned peak scratch over an image of `dimensions`: the n×4
/// output plus one band. From `LEGACY_FAST_SIGMA` up the band is
/// `sampling_gaussian_fast::plan` for min(`BAND_ROWS`, h) rows (its own
/// formula's one home). Below it the image crate's kernel holds two f32
/// planes of the band's window (n×16 each) beside its own output (n×4 opaque,
/// n×16 premultiplied), 48 B per window pixel at most, over
/// min(h, `BAND_ROWS` + 2·`legacy_halo`) rows, plus two bookkeeping
/// allowances. Err for a σ outside (0, `MAX_SIGMA`] or an overflow.
///
/// Record (Release core, one case per process, `MallocLargeCache=0`, E =
/// `ri_interval_max_phys_footprint` − pre, 3 runs + a baseline twin at E 0):
/// uncontrolled `dr_image_filter_op` `blur` on 6000×4000 splitmix noise. The
/// plan is `ops_spatial::filter_op_scratch_bytes`: this figure + 4 BK, plus a
/// quarter.
/// - σ25 opaque (the former recursive filter; σ25 is now the fitted
///   kernel, whose record is on `gaussian_blur_filter::plan`): E 140,738,656
///   ×3; plan 188,916,480 (1.342×).
/// - σ2 opaque: E 128,974,920 / 128,974,920 / 128,991,304; plan 182,584,320
///   (1.415×).
/// - σ2 with partial alpha (a quarter of the pixels alpha 0, a quarter
///   partial; the image crate's float path): E 139,935,840 / 139,952,224 /
///   139,935,840; plan 182,584,320 (1.305×).
pub(crate) fn blur_scratch_bytes(dimensions: (u32, u32), sigma: f32) -> Result<u64, String> {
    use crate::precision_image::BOOKKEEPING_BYTES;
    use crate::selected_filter::{legacy_halo, BAND_ROWS};
    let overflow = || "Gaussian blur plan overflow".to_string();
    let (w, h) = dimensions;
    let output = u64::from(w)
        .checked_mul(u64::from(h))
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(overflow)?;
    let band = if sigma >= crate::sampling_gaussian_fast::LEGACY_FAST_SIGMA {
        crate::sampling_gaussian_fast::plan(dimensions, f64::from(sigma), BAND_ROWS.min(h))?.0
    } else {
        if !sigma.is_finite() || sigma <= 0.0 {
            return Err("Gaussian sigma must be finite, positive and at most 1000".into());
        }
        let window = h.min(BAND_ROWS.saturating_add(legacy_halo(sigma).saturating_mul(2)));
        u64::from(w)
            .checked_mul(u64::from(window))
            .and_then(|pixels| pixels.checked_mul(48))
            .and_then(|bytes| bytes.checked_add(2 * BOOKKEEPING_BYTES))
            .ok_or_else(overflow)?
    };
    output.checked_add(band).ok_or_else(overflow)
}

/// Filters ▸ Blur ▸ Gaussian Blur at 8 bits: the fitted kernel
/// (`gaussian_blur_filter`, the master) at Radius `radius` over unit-scale
/// premultiplied samples, one `BAND_ROWS` band at a time under `job`, each
/// band converted back through [`straight`]. A radius the law does not cover
/// (`!gaussian_blur_filter::runs`) is [`blur`]. `Err` is a cancel or a
/// refused allocation; the caller refuses a radius above
/// `sampling_gaussian_fast::MAX_SIGMA`.
pub(crate) fn fitted_blur(
    src: &RgbaImage,
    radius: f32,
    job: JobContext<'_>,
) -> Result<RgbaImage, String> {
    use crate::gaussian_blur_filter as filter;
    use crate::selected_filter::BAND_ROWS;
    if !filter::runs(f64::from(radius)) {
        return blur(src, radius, job);
    }
    let (w, h) = src.dimensions();
    let width = w as usize;
    let mut out: Vec<u8> = crate::precision_image::reserved_vec(src.as_raw().len())?;
    out.resize(src.as_raw().len(), 0);
    let total = f64::from(h.max(1));
    let read = PremultipliedBytes(src.as_raw());
    if w > 0 && h > 0 {
        for start in (0..h).step_by(BAND_ROWS as usize) {
            let end = (start + BAND_ROWS).min(h);
            let low = filter::band_of(
                (w, h),
                f64::from(radius),
                start..end,
                &crate::filter_kernels::SampleRange::Unit,
                &read,
                job.range(f64::from(start) / total, f64::from(end) / total),
            )?;
            let base = start as usize * width * 4;
            blood::straight_bytes(&low, &mut out[base..base + low.len() * 4]);
        }
    }
    RgbaImage::from_raw(w, h, out).ok_or_else(|| "invalid blurred image dimensions".into())
}

/// [`fitted_blur`]'s planned peak scratch: the n×4 output plus
/// `gaussian_blur_filter::plan` for one band of min(`BAND_ROWS`, h) rows, or
/// [`blur_scratch_bytes`] where [`fitted_blur`] runs [`blur`]. Err for a
/// radius outside (0, `MAX_SIGMA`] or an overflow.
pub(crate) fn fitted_blur_scratch_bytes(
    dimensions: (u32, u32),
    radius: f32,
) -> Result<u64, String> {
    use crate::gaussian_blur_filter as filter;
    use crate::selected_filter::BAND_ROWS;
    if !filter::runs(f64::from(radius)) {
        return blur_scratch_bytes(dimensions, radius);
    }
    let (w, h) = dimensions;
    let output = u64::from(w)
        .checked_mul(u64::from(h))
        .and_then(|n| n.checked_mul(4))
        .ok_or("Gaussian blur plan overflow")?;
    let band = filter::plan(dimensions, f64::from(radius), BAND_ROWS.min(h))?.0;
    output
        .checked_add(band)
        .ok_or_else(|| "Gaussian blur plan overflow".into())
}
