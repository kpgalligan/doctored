//! The Rust kernel `blood/remove_model.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::sampling_radial_oracle::sample_exact;

pub const SIDES: std::ops::RangeInclusive<u32> = 64..=1024;
pub const NOTHING_TO_SAMPLE: &str =
    "there is nothing to sample from: every pixel around the stroke is transparent.";
pub const NO_CONTEXT: &str =
    "the hole covers the whole crop: there is no picture around it to fill from";
pub const NO_COVERAGE: &str = "the stroke covers no pixel of the picture";
pub const NOT_FINITE: &str = "remove model output is not finite";

pub fn check_side(side: u32) -> Result<(), String> {
    if SIDES.contains(&side) {
        Ok(())
    } else {
        Err(format!(
            "remove model side must be {}…{}",
            SIDES.start(),
            SIDES.end()
        ))
    }
}

pub type Rect = (u32, u32, u32, u32);

pub fn covered_rect(
    coverage: &[u16],
    width: u32,
    job: JobContext<'_>,
) -> Result<Option<Rect>, String> {
    let w = width as usize;
    if w == 0 {
        return Ok(None);
    }
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for (i, c) in coverage.iter().enumerate() {
        job.every(i)?;
        if *c == 0 {
            continue;
        }
        let (x, y) = (i % w, i / w);
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x + 1);
        y1 = y1.max(y + 1);
    }
    Ok((x0 < x1).then(|| (x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32)))
}

pub fn crop(covered: Rect, canvas: (u32, u32), side: u32) -> Rect {
    let (x0, y0, w, h) = covered;
    let longer = u64::from(w.max(h));
    let s = u64::from(side).max(2 * longer);
    let cw = s.min(u64::from(canvas.0)) as i64;
    let ch = s.min(u64::from(canvas.1)) as i64;
    let place = |start: u32, extent: u32, size: i64, total: u32| -> u32 {
        let centred = i64::from(start) + i64::from(extent) / 2 - size / 2;
        centred.clamp(0, i64::from(total) - size) as u32
    };
    (
        place(x0, w, cw, canvas.0),
        place(y0, h, ch, canvas.1),
        cw as u32,
        ch as u32,
    )
}

fn footprint(i: u32, extent: u32, side: u32) -> (u32, u32) {
    let (i, e, s) = (u64::from(i), u64::from(extent), u64::from(side));
    ((i * e / s) as u32, ((i + 1) * e).div_ceil(s) as u32)
}

fn cells_of(extent: u32, side: u32) -> Vec<(u32, u32)> {
    let mut runs = vec![(u32::MAX, 0u32); extent as usize];
    for cell in 0..side {
        let (a, b) = footprint(cell, extent, side);
        for p in a..b.min(extent) {
            let run = &mut runs[p as usize];
            run.0 = run.0.min(cell);
            run.1 = run.1.max(cell + 1);
        }
    }
    runs
}

fn weight(p: u32, cell: u32, extent: u32, side: u32) -> f64 {
    let scale = f64::from(extent) / f64::from(side);
    let a = f64::from(cell) * scale;
    let b = f64::from(cell + 1) * scale;
    (b.min(f64::from(p) + 1.0) - a.max(f64::from(p))).max(0.0)
}

pub struct NativeContext {
    pub unmasked: bool,
    pub context_alpha: f64,
}

#[allow(clippy::too_many_arguments)]
pub fn native_input(
    coverage: &[u16],
    width: u32,
    crop: Rect,
    side: u32,
    row: impl FnMut(u32) -> Result<Vec<[f32; 4]>, String>,
    image_out: &mut [f32],
    mask_out: &mut [f32],
    job: JobContext<'_>,
) -> Result<(), String> {
    let cells = side as usize * side as usize;
    if image_out.len() != 3 * cells || mask_out.len() != cells || crop.2 == 0 || crop.3 == 0 {
        return Err("invalid remove model input buffers".into());
    }
    let context = native_mean(
        coverage,
        width,
        crop,
        (side, side),
        row,
        image_out,
        mask_out,
        job,
    )
    .map_err(|e| {
        if e == ROW_LENGTH {
            "remove model plate row has the wrong length".to_string()
        } else {
            e
        }
    })?;
    if !context.unmasked {
        return Err(NO_CONTEXT.into());
    }
    if context.context_alpha <= 0.0 {
        return Err(NOTHING_TO_SAMPLE.into());
    }
    Ok(())
}

const ROW_LENGTH: &str = "native plate row has the wrong length";

#[allow(clippy::too_many_arguments)]
pub fn native_mean(
    coverage: &[u16],
    width: u32,
    crop: Rect,
    native: (u32, u32),
    mut row: impl FnMut(u32) -> Result<Vec<[f32; 4]>, String>,
    image_out: &mut [f32],
    mask_out: &mut [f32],
    job: JobContext<'_>,
) -> Result<NativeContext, String> {
    let (cx, cy, cw, ch) = crop;
    let (nw, nh) = native;
    let s = nw as usize;
    let cells = s * nh as usize;
    if image_out.len() != 3 * cells || mask_out.len() != cells || cw == 0 || ch == 0 {
        return Err("invalid native input buffers".into());
    }
    let rows = cells_of(ch, nh);
    // Per cell column: the crop columns it reads, with their area weights.
    let mut across: Vec<Vec<(u32, f64)>> = Vec::with_capacity(s);
    for cell in 0..nw {
        let (a, b) = footprint(cell, cw, nw);
        across.push(
            (a..b.min(cw))
                .map(|p| (p, weight(p, cell, cw, nw)))
                .collect(),
        );
    }
    let mut acc = vec![[0f64; 4]; cells];
    let mut covered = vec![false; cells];
    let mut line = vec![[0f64; 4]; s];
    let mut line_covered = vec![false; s];
    for r in 0..ch {
        job.check()?;
        let samples = row(r)?;
        if samples.len() != cw as usize {
            return Err(ROW_LENGTH.into());
        }
        let canvas_row = (cy + r) as usize * width as usize + cx as usize;
        let hits = &coverage[canvas_row..canvas_row + cw as usize];
        for (cell, taps) in across.iter().enumerate() {
            let mut sum = [0f64; 4];
            let mut any = false;
            for &(p, w) in taps {
                let [red, green, blue, alpha] = samples[p as usize].map(f64::from);
                let wa = w * alpha;
                sum[0] += wa * red;
                sum[1] += wa * green;
                sum[2] += wa * blue;
                sum[3] += wa;
                any |= hits[p as usize] > 0;
            }
            line[cell] = sum;
            line_covered[cell] = any;
        }
        let (first, last) = rows[r as usize];
        for cell_row in first..last {
            let wy = weight(r, cell_row, ch, nh);
            let base = cell_row as usize * s;
            let targets = acc[base..base + s]
                .iter_mut()
                .zip(&mut covered[base..base + s]);
            for ((target, flag), (sum, any)) in targets.zip(line.iter().zip(&line_covered)) {
                for (t, v) in target.iter_mut().zip(sum) {
                    *t += wy * v;
                }
                *flag |= *any;
            }
        }
    }
    let mut context_alpha = 0f64;
    let mut unmasked = false;
    for i in 0..cells {
        job.every(i)?;
        let [r, g, b, a] = acc[i];
        mask_out[i] = if covered[i] { 1.0 } else { 0.0 };
        if !covered[i] {
            unmasked = true;
            context_alpha += a;
        }
        let rgb = if a > 0.0 {
            [r / a, g / a, b / a]
        } else {
            [0.0; 3]
        };
        for c in 0..3 {
            image_out[c * cells + i] = rgb[c].clamp(0.0, 1.0) as f32;
        }
    }
    Ok(NativeContext {
        unmasked,
        context_alpha,
    })
}

pub fn check_plane(plane: &[f32], job: JobContext<'_>) -> Result<(), String> {
    for (i, v) in plane.iter().enumerate() {
        job.every(i)?;
        if !v.is_finite() {
            return Err(NOT_FINITE.into());
        }
    }
    Ok(())
}

pub fn fill_at(plane: &[f32], side: u32, crop: Rect, px: u32, py: u32) -> [f64; 3] {
    let s = side as usize;
    let cells = s * s;
    let read = |i: usize| [plane[i], plane[cells + i], plane[2 * cells + i], 1.0];
    let (cx, cy, cw, ch) = crop;
    let qx = (f64::from(px) + 0.5 - f64::from(cx)) * f64::from(side) / f64::from(cw);
    let qy = (f64::from(py) + 0.5 - f64::from(cy)) * f64::from(side) / f64::from(ch);
    let v = sample_exact(&read, (s, s), (qx, qy), true);
    [v[0], v[1], v[2]].map(|c| c.clamp(0.0, 1.0))
}

pub fn composite(c: f64, fill: [f64; 3], under: [f64; 4]) -> [f64; 4] {
    let a0 = under[3];
    let alpha = c + (1.0 - c) * a0;
    if alpha <= 0.0 {
        return [0.0; 4];
    }
    let mix = |k: usize| ((c * fill[k] + (1.0 - c) * a0 * under[k]) / alpha).clamp(0.0, 1.0);
    [mix(0), mix(1), mix(2), alpha.clamp(0.0, 1.0)]
}
