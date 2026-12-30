//! One separable Gaussian scalar kernel, extracted from doc_select's feather
//! path without changing its byte arithmetic/order. Typed tone guides use the
//! same kernel with f32 storage, retaining fractional luma and coverage.
//!
//! The kernel is Blood's (`blood/gaussian_plane.blood`).
use crate::blood;
use crate::job_control::JobContext;

/// A scalar plane's sample, with Blood's `feather` of its type.
pub(crate) trait Scalar: Copy {
    fn raw(self) -> f32;
    fn feather(mask: &mut [Self], width: u32, height: u32, radius: f32, job: u64) -> i32;
}
impl Scalar for u8 {
    fn raw(self) -> f32 {
        f32::from(self)
    }
    fn feather(mask: &mut [Self], width: u32, height: u32, radius: f32, job: u64) -> i32 {
        blood::feather_u8(mask, width, height, radius, job)
    }
}
impl Scalar for f32 {
    fn raw(self) -> f32 {
        self
    }
    fn feather(mask: &mut [Self], width: u32, height: u32, radius: f32, job: u64) -> i32 {
        blood::feather_f32(mask, width, height, radius, job)
    }
}
pub(crate) fn feather<T: Scalar>(
    mask: &mut [T],
    width: u32,
    height: u32,
    radius: f32,
    control: JobContext<'_>,
) -> Result<(), String> {
    let job = blood::host(&control);
    blood::finished(T::feather(mask, width, height, radius, job))
}

/// Nearest odd integer to `x` (ties resolve to the lower odd value),
/// mirroring the image crate's kernel-size rounding. `x` must be >= 1.
pub fn nearest_odd(x: f32) -> u32 {
    let mut out = 0;
    blood::nearest_odd(x, &mut out);
    out
}
