//! The Rust kernel `blood/retouch_coverage.blood` replaced, kept as its oracle: the core's own code as it
//! stood.

use crate::job_oracle::{reserved_vec, JobContext};
use crate::layer_rect_oracle::coverage_bounds;

/// The selection domain over `bbox` (the stroke's bbox), row-major: the
/// stroke where `selection` is above 0, else 0. The retouch's working
/// coverage under a selection, polled once per [`JobContext::every`] index.
pub fn selection_domain(
    stroke: CoveragePlane<'_>,
    selection: CoveragePlane<'_>,
    (x, y, w, h): Rect,
    job: JobContext<'_>,
) -> Result<Vec<u16>, String> {
    let mut domain = reserved_vec(w as usize * h as usize)?;
    for ly in 0..h {
        let cy = i64::from(y) + i64::from(ly);
        for lx in 0..w {
            job.every(domain.len())?;
            let cx = i64::from(x) + i64::from(lx);
            domain.push(if selection.get(cx, cy) == 0 {
                0
            } else {
                stroke.get(cx, cy)
            });
        }
    }
    Ok(domain)
}

/// A canvas rect `(x, y, w, h)`.
pub type Rect = (u32, u32, u32, u32);

/// A coverage brush's input (module doc): the stroke's coverage over the
/// rect, times the selection's over the same rect when the input carries one.
#[derive(Clone, Copy)]
pub struct BrushCoverage<'a> {
    stroke: CoveragePlane<'a>,
    selection: Option<CoveragePlane<'a>>,
}

impl<'a> BrushCoverage<'a> {
    /// `input` laid out over `rect`: the stroke plane, then the selection
    /// plane when `selected`; any other length refuses in the walks' sentence.
    pub fn new(
        input: &'a [u16],
        rect: Rect,
        canvas: (u32, u32),
        selected: bool,
    ) -> Result<Self, String> {
        let area = rect.2 as usize * rect.3 as usize;
        if input.len() != area * if selected { 2 } else { 1 } {
            return Err("native paint input length differs from plan".into());
        }
        let stroke = CoveragePlane::new(&input[..area], rect, canvas)?;
        let selection = selected
            .then(|| CoveragePlane::new(&input[area..], rect, canvas))
            .transpose()?;
        Ok(Self { stroke, selection })
    }

    /// `layer_rect::coverage_rect16`'s answer for the stroke plane on a
    /// `dimensions` layer at canvas `offset`: the plane is its own canvas and
    /// the offset moves by the rect's origin (the `PaintFrame` rule), so the
    /// bbox is layer-local and equals the canvas plane's. `None` when the
    /// stroke misses the layer.
    pub fn layer_rect(&self, dimensions: (u32, u32), offset: (i32, i32)) -> Option<Rect> {
        let (rx, ry, rw, rh) = self.stroke.rect();
        // An offset this shift cannot hold stands too far from the canvas to
        // meet it.
        let moved = (
            i32::try_from(i64::from(offset.0) - i64::from(rx)).ok()?,
            i32::try_from(i64::from(offset.1) - i64::from(ry)).ok()?,
        );
        coverage_bounds(self.stroke.samples(), (rw, rh), dimensions, moved)
    }

    /// The stroke's coverage at canvas `(x, y)` in [0, 1], times the
    /// selection's when there is one; 0 outside the rect.
    pub fn at(&self, x: i64, y: i64) -> f64 {
        let stroke = f64::from(self.stroke.get(x, y)) / 65535.0;
        match self.selection {
            Some(selection) => stroke * f64::from(selection.get(x, y)) / 65535.0,
            None => stroke,
        }
    }
}

/// Coverage samples row-major over `rect`, a rect of a `canvas`-sized
/// canvas (module doc).
#[derive(Clone, Copy)]
pub struct CoveragePlane<'a> {
    samples: &'a [u16],
    rect: Rect,
    canvas: (u32, u32),
}

impl<'a> CoveragePlane<'a> {
    /// `samples` over `rect`; `Err` unless `rect` lies inside `canvas` and
    /// holds exactly `samples.len()` pixels.
    pub fn new(samples: &'a [u16], rect: Rect, canvas: (u32, u32)) -> Result<Self, String> {
        let (x, y, w, h) = rect;
        if u64::from(x) + u64::from(w) > u64::from(canvas.0)
            || u64::from(y) + u64::from(h) > u64::from(canvas.1)
            || samples.len() as u64 != u64::from(w) * u64::from(h)
        {
            return Err("retouch coverage extent mismatch".into());
        }
        Ok(Self {
            samples,
            rect,
            canvas,
        })
    }

    pub fn rect(&self) -> Rect {
        self.rect
    }

    /// The rect as a canvas frame, exclusive ends.
    pub fn frame(&self) -> (i64, i64, i64, i64) {
        let (x, y, w, h) = self.rect;
        let (x, y) = (i64::from(x), i64::from(y));
        (x, y, x + i64::from(w), y + i64::from(h))
    }

    pub fn samples(&self) -> &'a [u16] {
        self.samples
    }

    /// The sample at canvas index `canvas_index` (row-major over the
    /// canvas); 0 outside the rect.
    pub fn at(&self, canvas_index: usize) -> u16 {
        let width = self.canvas.0 as usize;
        if width == 0 {
            return 0;
        }
        self.get((canvas_index % width) as i64, (canvas_index / width) as i64)
    }

    /// The sample at canvas `(x, y)`; 0 outside the rect.
    pub fn get(&self, x: i64, y: i64) -> u16 {
        let (rx, ry, rw, rh) = self.rect;
        let (lx, ly) = (x - i64::from(rx), y - i64::from(ry));
        if lx < 0 || ly < 0 || lx >= i64::from(rw) || ly >= i64::from(rh) {
            return 0;
        }
        self.samples[ly as usize * rw as usize + lx as usize]
    }

    /// The canvas bbox of the samples above 0: `layer_rect::coverage_rect16`'s
    /// row scan over the rect's own plane, moved by the rect's origin, so on
    /// a canvas-sized plane it is that function's answer. `None` when no
    /// sample is above 0.
    pub fn bbox(&self) -> Option<Rect> {
        let (rx, ry, rw, rh) = self.rect;
        let (x, y, w, h) = coverage_bounds(self.samples, (rw, rh), (rw, rh), (0, 0))?;
        Some((x + rx, y + ry, w, h))
    }

    /// The samples over canvas `frame` (exclusive ends), row-major over it,
    /// 0 where the frame leaves the rect. An empty frame answers no samples.
    pub fn crop(&self, frame: (i64, i64, i64, i64)) -> Result<Vec<u16>, String> {
        let (x0, y0, x1, y1) = frame;
        let (Ok(fw), Ok(fh)) = (usize::try_from(x1 - x0), usize::try_from(y1 - y0)) else {
            return Ok(Vec::new());
        };
        let count = fw
            .checked_mul(fh)
            .ok_or("retouch coverage frame is too large")?;
        let mut out = reserved_vec(count)?;
        out.resize(count, 0);
        let (rx0, ry0, rx1, ry1) = self.frame();
        let (ix0, ix1) = (x0.max(rx0), x1.min(rx1));
        if ix0 >= ix1 {
            return Ok(out);
        }
        let (run, stride) = ((ix1 - ix0) as usize, self.rect.2 as usize);
        for y in y0.max(ry0)..y1.min(ry1) {
            let from = (y - ry0) as usize * stride + (ix0 - rx0) as usize;
            let to = (y - y0) as usize * fw + (ix0 - x0) as usize;
            out[to..to + run].copy_from_slice(&self.samples[from..from + run]);
        }
        Ok(out)
    }
}
