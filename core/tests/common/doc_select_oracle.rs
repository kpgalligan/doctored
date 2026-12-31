//! The distance field `blood/doc_select.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;

pub fn signed_distance_from_membership(
    w: usize,
    h: usize,
    inside: impl Fn(usize) -> bool,
    control: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    control.check()?;
    let len = w * h;
    let mut to_outside = vec![0f32; len];
    let mut to_inside = vec![0f32; len];
    for i in 0..len {
        control.every(i)?;
        if inside(i) {
            to_outside[i] = f32::INFINITY;
        } else {
            to_inside[i] = f32::INFINITY;
        }
    }
    edt_squared(&mut to_outside, w, h, control)?;
    edt_squared(&mut to_inside, w, h, control)?;
    for i in 0..len {
        control.every(i)?;
        to_outside[i] = if inside(i) {
            to_outside[i].sqrt() - 0.5
        } else {
            0.5 - to_inside[i].sqrt()
        };
    }
    Ok(to_outside)
}

fn edt_squared(
    grid: &mut [f32],
    w: usize,
    h: usize,
    control: JobContext<'_>,
) -> Result<(), String> {
    let n = w.max(h);
    let mut f = vec![0f32; n];
    let mut d = vec![0f32; n];
    let mut v = vec![0usize; n];
    let mut z = vec![0f64; n + 1];
    for x in 0..w {
        control.check()?;
        for y in 0..h {
            f[y] = grid[y * w + x];
        }
        edt_1d(&f[..h], &mut d[..h], &mut v, &mut z);
        for y in 0..h {
            grid[y * w + x] = d[y];
        }
    }
    for y in 0..h {
        control.check()?;
        f[..w].copy_from_slice(&grid[y * w..(y + 1) * w]);
        edt_1d(&f[..w], &mut d[..w], &mut v, &mut z);
        grid[y * w..(y + 1) * w].copy_from_slice(&d[..w]);
    }
    Ok(())
}

fn edt_1d(f: &[f32], d: &mut [f32], v: &mut [usize], z: &mut [f64]) {
    let n = f.len();
    let mut k = 0usize;
    let mut seeded = false;
    for q in 0..n {
        if f[q] == f32::INFINITY {
            continue;
        }
        if !seeded {
            seeded = true;
            v[0] = q;
            z[0] = f64::NEG_INFINITY;
            z[1] = f64::INFINITY;
            continue;
        }
        // Intersection of q's parabola with the rightmost one kept; pop
        // envelopes it fully covers. `s` is finite (finite f, q > p), so
        // the loop stops at z[0] = -inf at the latest and k never wraps.
        let mut s;
        loop {
            let p = v[k];
            s = ((f64::from(f[q]) + (q * q) as f64) - (f64::from(f[p]) + (p * p) as f64))
                / ((2 * q) as f64 - (2 * p) as f64);
            if s > z[k] {
                break;
            }
            k -= 1;
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f64::INFINITY;
    }
    if !seeded {
        d[..n].fill(f32::INFINITY);
        return;
    }
    let mut k = 0usize;
    for (q, dq) in d.iter_mut().enumerate().take(n) {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let p = v[k];
        *dq = (q as f32 - p as f32).powi(2) + f[p];
    }
}

pub fn coverage_byte(x: f32) -> u8 {
    ((x + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8
}

pub fn offset_contour(
    mask: &mut [u8],
    w: usize,
    h: usize,
    offset: f32,
    control: JobContext<'_>,
) -> Result<(), String> {
    let sdf = signed_distance_from_membership(w, h, |i| mask[i] >= 128, control)?;
    for (i, (v, s)) in mask.iter_mut().zip(sdf).enumerate() {
        control.every(i)?;
        *v = coverage_byte(s + offset);
    }
    Ok(())
}

pub fn signed_distance_field_with_context(
    mask: &[u8],
    w: usize,
    h: usize,
    control: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    signed_distance_from_membership(w, h, |i| mask[i] >= 128, control)
}
