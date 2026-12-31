//! The Rust kernel `blood/style_stroke_distance.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;

const WEIGHTS: (f32, f32, f32) = (1.0, std::f32::consts::SQRT_2, 2.236_068);

const FORWARD: [(isize, isize, usize); 8] = [
    (-1, 0, 0),
    (-1, -1, 1),
    (0, -1, 0),
    (1, -1, 1),
    (-1, -2, 2),
    (1, -2, 2),
    (-2, -1, 2),
    (2, -1, 2),
];

fn seed(c: u8) -> f32 {
    if c == 0 {
        f32::INFINITY
    } else {
        1.0 - f32::from(c) / 255.0
    }
}

pub fn chamfer_distance_to_inside(
    coverage: &[u8],
    w: usize,
    h: usize,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    job.check()?;
    let mut d: Vec<f32> = coverage.iter().map(|&v| seed(v)).collect();
    relax_passes(&mut d, w, h, &FORWARD, job)?;
    Ok(d)
}

pub fn contour_distance(
    coverage: &[u8],
    w: usize,
    h: usize,
    to_inside: bool,
    job: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    job.check()?;
    let mut d: Vec<f32> = coverage
        .iter()
        .map(|&v| {
            if (v >= 128) == to_inside {
                0.0
            } else {
                f32::INFINITY
            }
        })
        .collect();
    // The 3 × 3 mask is the 5 × 5 one without its knight's moves: the
    // first four of `FORWARD`.
    relax_passes(&mut d, w, h, &FORWARD[..4], job)?;
    Ok(d)
}

fn relax_passes(
    d: &mut [f32],
    w: usize,
    h: usize,
    mask: &[(isize, isize, usize)],
    job: JobContext<'_>,
) -> Result<(), String> {
    let weights = [WEIGHTS.0, WEIGHTS.1, WEIGHTS.2];
    let relax = |d: &mut [f32], x: usize, y: usize, sign: isize| {
        let i = y * w + x;
        let mut best = d[i];
        for &(dx, dy, k) in mask {
            let (qx, qy) = (x as isize + sign * dx, y as isize + sign * dy);
            if qx < 0 || qy < 0 || qx >= w as isize || qy >= h as isize {
                continue;
            }
            let candidate = d[qy as usize * w + qx as usize] + weights[k];
            if candidate < best {
                best = candidate;
            }
        }
        d[i] = best;
    };
    for y in 0..h {
        job.check()?;
        for x in 0..w {
            relax(d, x, y, 1);
        }
    }
    for y in (0..h).rev() {
        job.check()?;
        for x in (0..w).rev() {
            relax(d, x, y, -1);
        }
    }
    Ok(())
}

pub fn outside_corner_band(
    coverage: &[u8],
    w: u32,
    h: u32,
    size: f32,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    job.check()?;
    let (wu, hu) = (w as usize, h as usize);
    let mut grown = if !size.is_finite() || size <= 0.0 || coverage.len() != wu * hu {
        coverage.to_vec()
    } else {
        chamfer_distance_to_inside(coverage, wu, hu, job)?
            .into_iter()
            .map(|d| coverage_byte(size + 0.5 - d))
            .collect()
    };
    job.check()?;
    let inverted: Vec<u8> = coverage.iter().map(|&v| 255 - v).collect();
    job.check()?;
    multiply_planes(&mut grown, &inverted);
    Ok(grown)
}

pub fn band_under_layer(sa: f32, layer_alpha: f32) -> f32 {
    if !(layer_alpha > 0.0 && layer_alpha < 1.0) {
        return sa;
    }
    (sa / (1.0 - layer_alpha)).min(1.0)
}

pub fn inner_half_alpha(shape_alpha: f32, outer_alpha: f32, landed: f32) -> f32 {
    if landed < 1.0 {
        (((shape_alpha + outer_alpha).min(1.0) - landed) / (1.0 - landed)).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

pub fn inside_corner_band(
    coverage: &[u8],
    w: u32,
    h: u32,
    size: f32,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    job.check()?;
    let (wu, hu) = (w as usize, h as usize);
    if !size.is_finite() || size <= 0.0 || coverage.len() != wu * hu {
        return Ok(vec![0; coverage.len()]);
    }
    let inverted: Vec<u8> = coverage.iter().map(|&v| 255 - v).collect();
    let d = chamfer_distance_to_inside(&inverted, wu, hu, job)?;
    job.check()?;
    Ok(coverage
        .iter()
        .zip(d)
        .map(|(&c, d)| c.saturating_sub(coverage_byte(d - size - 0.5)))
        .collect())
}

/// `doc_select::coverage_byte`.
pub fn coverage_byte(x: f32) -> u8 {
    ((x + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8
}

/// `style_plane_ops::multiply_planes`.
pub fn multiply_planes(a: &mut [u8], b: &[u8]) {
    for (x, &y) in a.iter_mut().zip(b) {
        *x = ((u32::from(*x) * u32::from(y) + 127) / 255) as u8;
    }
}
