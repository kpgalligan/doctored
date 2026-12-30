//! The Rust kernel `blood/sampling_rank.blood` replaced, kept as its oracle: the core's own code as it stood.

use std::ops::Range;

use crate::job_oracle::{reserved_vec, JobContext};

pub fn disc_offsets(radius: f64) -> Vec<(i32, i32)> {
    let limit = radius * radius;
    let half = radius.floor() as i32;
    let mut out = Vec::new();
    for dy in -half..=half {
        for dx in -half..=half {
            if f64::from(dx * dx + dy * dy) <= limit {
                out.push((dx, dy));
            }
        }
    }
    out
}

pub fn median_band(
    width: u32,
    height: u32,
    radius: f64,
    rows: Range<u32>,
    read: impl Fn(usize) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    if rows.start >= rows.end || rows.end > height {
        return Err("rank band rows lie outside the plane".into());
    }
    let (w, h) = (width as usize, height as usize);
    let (r0, r1) = (rows.start as usize, rows.end as usize);
    let len = r1 - r0;
    let mut out = reserved_vec(len * w)?;
    if radius < 1.0 {
        for i in r0 * w..r1 * w {
            job.every(i)?;
            out.push(read(i));
        }
        return Ok(out);
    }
    let offsets = disc_offsets(radius);
    let mut channels: [Vec<f32>; 3] = [
        reserved_vec(offsets.len())?,
        reserved_vec(offsets.len())?,
        reserved_vec(offsets.len())?,
    ];
    for y in r0..r1 {
        job.check()?;
        for x in 0..w {
            job.every(x)?;
            for values in channels.iter_mut() {
                values.clear();
            }
            for &(dx, dy) in &offsets {
                // Clamped edges, exactly as the Gaussian extends them. A
                // clamped duplicate votes once per offset and is deliberately
                // NOT deduplicated: a position-dependent support count would
                // break both the rank and the O(1)-per-neighbour work model.
                let sx = (x as i64 + i64::from(dx)).clamp(0, w as i64 - 1) as usize;
                let sy = (y as i64 + i64::from(dy)).clamp(0, h as i64 - 1) as usize;
                let sample = read(sy * w + sx);
                if sample[3] > 0.0 {
                    for (c, values) in channels.iter_mut().enumerate() {
                        values.push(sample[c]);
                    }
                }
            }
            let centre = read(y * w + x);
            let members = channels[0].len();
            if members == 0 {
                // Only reachable at a transparent centre, whose combine step
                // returns the source before it ever reads this plane.
                out.push(centre);
                continue;
            }
            // The LOWER order statistic. `|D(r)|` is always odd, so an even
            // count means the alpha exclusion removed an odd number of
            // neighbours; averaging the two middle elements there would invent
            // a value no neighbour had and destroy the membership property the
            // numerical gate rests on. `total_cmp` rather than a partial
            // comparison: an upstream stage could in principle produce a NaN,
            // and a rank filter must order it rather than panic.
            let mut value = centre;
            for (c, values) in channels.iter_mut().enumerate() {
                let (_, median, _) =
                    values.select_nth_unstable_by((members - 1) / 2, f32::total_cmp);
                value[c] = *median;
            }
            out.push(value);
        }
        job.report((y - r0 + 1) as f64 / len as f64, 6)?;
    }
    Ok(out)
}
