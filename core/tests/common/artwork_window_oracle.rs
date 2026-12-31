//! `artwork_window` as the core ran it before Blood, for `blood_coverage.rs`.

/// `artwork_render`'s bound.
pub const MAX_COMPONENT_SAMPLES: usize = 64_000_000;

/// A validated window: its origin and size in raster pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl Window {
    /// The window `declared` names over a `raster` (width, height), or the
    /// whole raster when it names none; each pixel holds `per_pixel` samples
    /// (1 for coverage, 4 for intrinsic RGBA8). Refuses a window that is
    /// empty, not inside the raster, or over the per-component bound.
    pub fn place(
        declared: Option<[i64; 4]>,
        raster: (u32, u32),
        per_pixel: usize,
    ) -> Result<Self, String> {
        let (x, y, w, h) = match declared {
            None => (0, 0, i64::from(raster.0), i64::from(raster.1)),
            Some([x, y, w, h]) => (x, y, w, h),
        };
        let inside = |origin: i64, size: i64, extent: u32| {
            origin >= 0 && size >= 1 && origin.saturating_add(size) <= i64::from(extent)
        };
        if !inside(x, w, raster.0) || !inside(y, h, raster.1) {
            return Err(
                "artwork component window must have a positive size inside the raster".into(),
            );
        }
        let window = Self {
            x: x as usize,
            y: y as usize,
            width: w as usize,
            height: h as usize,
        };
        if window
            .pixels()
            .checked_mul(per_pixel)
            .is_none_or(|samples| samples > MAX_COMPONENT_SAMPLES)
        {
            return Err("artwork component exceeds 64,000,000 samples".into());
        }
        Ok(window)
    }

    /// A plane-owning component's window and whether its plane is RGBA8
    /// (`rgba`, 4 bytes a pixel) rather than u16 coverage: [`Self::place`]
    /// for the RGB and CMYK lists alike.
    pub fn plane(
        declared: Option<[i64; 4]>,
        raster: (u32, u32),
        rgba: bool,
    ) -> Result<Option<(Self, bool)>, String> {
        Self::place(declared, raster, if rgba { 4 } else { 1 }).map(|w| Some((w, rgba)))
    }

    /// The window's pixel count.
    pub fn pixels(&self) -> usize {
        self.width * self.height
    }

    /// Raster pixel `(x, y)`'s index inside the window, row-major, or `None`
    /// outside it. The whole-raster window answers `y·width + x`.
    pub fn at(&self, x: usize, y: usize) -> Option<usize> {
        let (dx, dy) = (x.checked_sub(self.x)?, y.checked_sub(self.y)?);
        (dx < self.width && dy < self.height).then(|| dy * self.width + dx)
    }
}

/// The sample and intrinsic-byte totals of a component list's windows, in
/// order: `windows` yields each plane-owning component's window and whether it
/// is intrinsic. What the caller's buffers must hold exactly.
pub fn totals(windows: impl IntoIterator<Item = (Window, bool)>) -> (usize, usize) {
    windows
        .into_iter()
        .fold((0, 0), |(samples, intrinsic), (window, rgba)| {
            if rgba {
                (samples, intrinsic + window.pixels() * 4)
            } else {
                (samples + window.pixels(), intrinsic)
            }
        })
}
