//! The Rust kernel `blood/thumbnail_reduce.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::{reserved_vec, JobContext};

pub fn area_split(s: u32, n: u32, m: u32) -> (usize, f64, f64) {
    let (s, n, m) = (u64::from(s), u64::from(n), u64::from(m));
    let b = s * m / n;
    let edge = (b + 1) * n;
    if (s + 1) * m <= edge {
        (b as usize, 1.0, 0.0)
    } else {
        let inside = (edge - s * m) as f64 / m as f64;
        (b as usize, inside, 1.0 - inside)
    }
}

pub fn box_reduced<T: Copy>(
    plane: &[T],
    w: u32,
    h: u32,
    k: u32,
    value: impl Fn(T) -> u8,
    job: JobContext<'_>,
) -> Result<Option<(Vec<u8>, u32, u32)>, String> {
    if k < 2 || w == 0 || h == 0 || w < k || h < k {
        return Ok(None);
    }
    if Some(plane.len()) != (w as usize).checked_mul(h as usize) {
        return Ok(None);
    }
    let width = w as usize;
    box_reduced_rows(
        w,
        h,
        k,
        |y| {
            let start = y as usize * width;
            std::iter::once((0, &plane[start..start + width]))
        },
        value,
        job,
    )
}

pub fn box_reduced_rows<'a, T: Copy + 'a, R: Iterator<Item = (u32, &'a [T])>>(
    w: u32,
    h: u32,
    k: u32,
    row: impl Fn(u32) -> R,
    value: impl Fn(T) -> u8,
    job: JobContext<'_>,
) -> Result<Option<(Vec<u8>, u32, u32)>, String> {
    if k < 2 || w == 0 || h == 0 || w < k || h < k {
        return Ok(None);
    }
    let (sw, sh) = (w / k, h / k);
    let mut out = reserved_vec((sw as usize) * (sh as usize))?;
    // The current band's accumulators and the next band's (which a row
    // straddling the band edge already feeds), area-weighted, f64 because
    // one box may cover most of the plane.
    let mut current: Vec<f64> = reserved_vec(sw as usize)?;
    current.resize(sw as usize, 0.0);
    let mut next: Vec<f64> = reserved_vec(sw as usize)?;
    next.resize(sw as usize, 0.0);
    let area = f64::from(w) * f64::from(h) / (f64::from(sw) * f64::from(sh));
    let emit = |sums: &mut Vec<f64>, out: &mut Vec<u8>| {
        for acc in sums.iter_mut() {
            out.push((*acc / area).round().clamp(0.0, 255.0) as u8);
            *acc = 0.0;
        }
    };
    let mut band = 0usize;
    for y in 0..h {
        job.check()?;
        let (by, row_in, row_out) = area_split(y, h, sh);
        while band < by {
            emit(&mut current, &mut out);
            std::mem::swap(&mut current, &mut next);
            band += 1;
        }
        add_row(
            row(y),
            (w, sw),
            (row_in, row_out),
            &value,
            &mut current,
            &mut next,
        );
    }
    emit(&mut current, &mut out);
    Ok(Some((out, sw, sh)))
}

/// The rows' inner loop, apart so a test can see its sums.
pub fn add_row<'a, T: Copy + 'a>(
    row: impl Iterator<Item = (u32, &'a [T])>,
    (w, sw): (u32, u32),
    (row_in, row_out): (f64, f64),
    value: &impl Fn(T) -> u8,
    current: &mut [f64],
    next: &mut [f64],
) {
    for (x0, run) in row {
        let mut x = x0;
        let mut rest = run;
        while !rest.is_empty() {
            let (bx, col_in, col_out) = area_split(x, w, sw);
            if col_out == 0.0 {
                // Every whole sample of box `bx` from `x` to its edge
                // (or the run's end), as one integer slice sum.
                let end = (u64::from(bx as u32 + 1) * u64::from(w) / u64::from(sw)) as u32;
                let take = ((end - x) as usize).min(rest.len()).max(1);
                let (cell, tail) = rest.split_at(take);
                let sum: u64 = cell.iter().map(|&v| u64::from(value(v))).sum();
                let sum = sum as f64;
                current[bx] += sum * row_in;
                if row_out > 0.0 {
                    next[bx] += sum * row_out;
                }
                x += take as u32;
                rest = tail;
            } else {
                // The one sample straddling the edge, shared by area.
                let v = f64::from(value(rest[0]));
                current[bx] += v * row_in * col_in;
                current[bx + 1] += v * row_in * col_out;
                if row_out > 0.0 {
                    next[bx] += v * row_out * col_in;
                    next[bx + 1] += v * row_out * col_out;
                }
                x += 1;
                rest = &rest[1..];
            }
        }
    }
}
