//! Shared alpha-weighted tone guide construction. Byte storage retains the
//! existing blur/rounding policy; typed storage keeps normalized f32 coverage
//! and directly applies the same Gaussian on the shared reduced guide grid.
//!
//! `adjust_guide.rs` and `gaussian_plane.rs` share byte/float tone-guide and Gaussian algorithms
//! while preserving legacy rounding. Since 13A-5b-iii-c-1 `adjust_guide::build` reports its two
//! grid blurs inside their OWN sub-ranges of the caller's job —
//! `adjust_precision_plan::GuideWork::blur_ranges`, the one home of the guide's work terms
//! (`pixels + cells·(2 + 4·taps)`), which `guide()` also reads — at every depth and caller, with no pixel
//! change.
//!
//! The guide is Blood's (`blood/adjust_guide.blood`, which says what it is and why its grid is reduced).
//! The plane is allocated here, and the blurs' ranges are the plan's.
use crate::adjust_precision::plan::GuideWork;
use crate::blood;
use crate::blood_host::{Hosted, Pixels, Read};
use crate::job_control::JobContext;

/// The Shadows/Highlights guide, held at the resolution the signal actually
/// carries rather than at the canvas's — a grid of `factor`-sized
/// cells, read back by bilinear interpolation ([`GuidePlane::at`]).
///
/// Holding it small is
/// what keeps the op affordable at the sizes the app supports — the plane is
/// rebuilt on EVERY composite (`composite_layer.blood`'s `adjustment_into` has no
/// cache, deliberately: the plane is a function of the backdrop, which a
/// live stroke changes on every tick, so a cache keyed on anything cheaper
/// than the backdrop's contents would hand back a stale guide). At 10000 x
/// 10000 the reduced grid is 1250 x 1250: each stored plane uses about
/// 1.5 MB with byte coverage or 6 MB with float coverage, and two blurs visit
/// 1.5 M cells instead of 100 M pixels. The typed admission plan also includes
/// the float accumulation and convolution temporaries.
pub(crate) struct GuidePlane {
    plane: Storage,
    grid: Grid,
}

enum Storage {
    Bytes(Vec<u8>),
    Floats(Vec<f32>),
}

/// A guide's grid: its size and the side of its cells, in pixels.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Grid {
    w: u32,
    h: u32,
    factor: u32,
}

impl Grid {
    /// The grid of a guide of `radius` over a `w` × `h` image, and what one cell each holds.
    fn of(w: u32, h: u32, radius: f32) -> (Grid, usize) {
        let mut grid = Grid::default();
        blood::guide_grid(w, h, radius, &mut grid);
        (grid, grid.w as usize * grid.h as usize)
    }
}

impl GuidePlane {
    /// The guide at full-resolution pixel `(x, y)`, as a fraction in
    /// [0, 1], clamped to the grid at the borders. At `factor` 1 this is a plain lookup, so a
    /// small radius keeps exactly the pixel-for-pixel guide it always had.
    ///
    /// `(x, y)` must be inside the `w` x `h` the plane was built for — the
    /// callers walk exactly that buffer — and is read per pixel of a
    /// composite, so it is written for that and not defended twice.
    pub(crate) fn at(&self, x: u32, y: u32) -> f32 {
        let (mut out, grid) = (0.0, std::slice::from_ref(&self.grid));
        match &self.plane {
            Storage::Bytes(plane) => blood::guide_at_u8(plane, grid, x, y, &mut out),
            Storage::Floats(plane) => blood::guide_at_f32(plane, grid, x, y, &mut out),
        };
        out
    }

    /// [`Self::at`] of the pixels `at` of row `y`, in one call.
    pub(crate) fn row(&self, at: &[u32], y: u32, out: &mut [f32]) {
        let grid = std::slice::from_ref(&self.grid);
        match &self.plane {
            Storage::Bytes(plane) => blood::guide_row_u8(plane, grid, at, y, out),
            Storage::Floats(plane) => blood::guide_row_f32(plane, grid, at, y, out),
        };
    }

    /// The plane of f32 coverage and its grid, for a kernel that reads the guide itself.
    pub(crate) fn floats(&self) -> (&[f32], Grid) {
        match &self.plane {
            Storage::Bytes(_) => (&[], self.grid),
            Storage::Floats(plane) => (plane, self.grid),
        }
    }
}

/// The two blurs' parts of the job over a `w` × `h` image.
fn ranges(w: u32, h: u32, radius: f32) -> [[f64; 2]; 2] {
    GuideWork::of(w, h, radius)
        .blur_ranges()
        .map(<[f64; 2]>::from)
}

/// The Shadows/Highlights guide: an ALPHA-WEIGHTED, large-radius blur of the
/// luma, in bytes.
///
/// **Progress.** The two grid blurs report inside their own sub-ranges of
/// the caller's `job` — `GuideWork::blur_ranges`, the plan's own terms
/// (Phase 13A-5b-iii-c-1): the pixel pass and per-cell means poll flat at
/// the range's start, the first blur ramps `(p + c)/t → (p + c + 2·c·taps)/t`,
/// the second ramps on to `(t − c)/t`, and the combine polls flat, leaving
/// the caller's advance to land at the range's end.
pub(crate) fn tone_plane(
    w: u32,
    h: u32,
    radius: f32,
    rgba_at: &dyn Fn(usize) -> [f32; 4],
) -> GuidePlane {
    tone_plane_with_job(w, h, radius, rgba_at, JobContext::NONE).expect("uncancellable guide")
}

/// [`tone_plane`] polling `job` — the same byte build, cancellable between
/// cells (the regional compositor's staged guide, Phase 13A-4a). The blur
/// inside polls the job the caller narrowed (Phase 13A-5a: the regional
/// caller hands `checkpoints_only`, so its rows report nothing).
pub(crate) fn tone_plane_with_job(
    w: u32,
    h: u32,
    radius: f32,
    rgba_at: &dyn Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<GuidePlane, String> {
    let (grid, cells) = Grid::of(w, h, radius);
    let mut plane = vec![0; cells];
    let read = Read(rgba_at);
    let host = Hosted::<dyn Pixels>::new(&read);
    let answer = blood::guide_u8(
        w,
        h,
        radius,
        &ranges(w, h, radius),
        &mut plane,
        host.context(),
        blood::host(&job),
    );
    host.settle(answer)?;
    Ok(GuidePlane {
        plane: Storage::Bytes(plane),
        grid,
    })
}

/// [`tone_plane_with_job`] with f32 coverage.
pub(crate) fn precision_plane(
    w: u32,
    h: u32,
    radius: f32,
    rgba_at: &dyn Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<GuidePlane, String> {
    let read = Read(rgba_at);
    precision_plane_by(w, h, radius, &read, |ranges, plane, context| {
        blood::guide_f32(w, h, radius, ranges, plane, context, blood::host(&job))
    })
}

/// A plane of f32 coverage that `kernel` writes from what `read` gives: `precision_plane`'s, or one
/// that takes the picture through its own stages first. It is handed the blurs' ranges, the plane and
/// the reader's context.
pub(crate) fn precision_plane_by(
    w: u32,
    h: u32,
    radius: f32,
    read: &dyn Pixels,
    kernel: impl FnOnce(&[[f64; 2]], &mut [f32], u64) -> i32,
) -> Result<GuidePlane, String> {
    let (grid, cells) = Grid::of(w, h, radius);
    let mut plane = vec![0.0; cells];
    let host = Hosted::new(read);
    let answer = kernel(&ranges(w, h, radius), &mut plane, host.context());
    host.settle(answer)?;
    Ok(GuidePlane {
        plane: Storage::Floats(plane),
        grid,
    })
}
