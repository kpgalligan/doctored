//! The Rust kernel `blood/gen_fill.blood` replaced, kept as its oracle: the core's own code as it stood.

use std::ops::RangeInclusive;

use crate::job_oracle::JobContext;
use crate::remove_model_oracle::Rect;
use crate::sampling_radial_oracle::sample_exact;

pub const NATIVE_SIDES: RangeInclusive<u32> = 64..=2048;
pub const RESULT_SIDES: RangeInclusive<u32> = 1..=4096;

pub fn check_native(native: (u32, u32)) -> Result<(), String> {
    if NATIVE_SIDES.contains(&native.0) && NATIVE_SIDES.contains(&native.1) {
        Ok(())
    } else {
        Err(format!(
            "generative fill native size must be {}…{} on each side",
            NATIVE_SIDES.start(),
            NATIVE_SIDES.end()
        ))
    }
}

pub fn pick_native(covered: Rect, sizes: &[(u32, u32)]) -> Result<(u32, u32), String> {
    if sizes.is_empty() {
        return Err("generative fill needs at least one native size".into());
    }
    let aspect = f64::from(covered.2.max(1)) / f64::from(covered.3.max(1));
    let mut best: Option<((u32, u32), f64)> = None;
    for &size in sizes {
        check_native(size)?;
        let score = (f64::from(size.0) / f64::from(size.1) / aspect).ln().abs();
        if best.is_none_or(|(_, b)| score < b) {
            best = Some((size, score));
        }
    }
    Ok(best.map(|(size, _)| size).unwrap_or(sizes[0]))
}

pub fn crop(covered: Rect, canvas: (u32, u32), native: (u32, u32)) -> Rect {
    let (x0, y0, w, h) = covered;
    let (nw, nh) = (f64::from(native.0), f64::from(native.1));
    let (cw_max, ch_max) = (f64::from(canvas.0), f64::from(canvas.1));
    let k = 1f64
        .max(2.0 * f64::from(w) / nw)
        .max(2.0 * f64::from(h) / nh);
    let fits = k.min(cw_max / nw).min(ch_max / nh);
    let k = (f64::from(w) / nw).max(f64::from(h) / nh).max(fits);
    let cw = ((k * nw).ceil() as i64).min(i64::from(canvas.0));
    let ch = ((k * nh).ceil() as i64).min(i64::from(canvas.1));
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

pub fn transparency_coverage(alpha: u16) -> u16 {
    u16::MAX - alpha
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

pub fn encode_native(
    image: &[f32],
    mask: &[f32],
    cells: usize,
    image_out: &mut [u8],
    mask_out: &mut [u8],
    job: JobContext<'_>,
) -> Result<(), String> {
    if image.len() != 3 * cells
        || mask.len() != cells
        || image_out.len() != 4 * cells
        || mask_out.len() != 4 * cells
    {
        return Err("invalid generative fill input buffers".into());
    }
    for i in 0..cells {
        job.every(i)?;
        let at = 4 * i;
        image_out[at] = byte(image[i]);
        image_out[at + 1] = byte(image[cells + i]);
        image_out[at + 2] = byte(image[2 * cells + i]);
        let hole = mask[i] > 0.0;
        image_out[at + 3] = if hole { 0 } else { 255 };
        mask_out[at..at + 4].copy_from_slice(if hole {
            &[255, 255, 255, 0]
        } else {
            &[0, 0, 0, 255]
        });
    }
    Ok(())
}

pub fn fill_at(result: &[u8], size: (u32, u32), crop: Rect, px: u32, py: u32) -> [f64; 3] {
    let read = |i: usize| {
        let at = 4 * i;
        [
            f32::from(result[at]) / 255.0,
            f32::from(result[at + 1]) / 255.0,
            f32::from(result[at + 2]) / 255.0,
            1.0,
        ]
    };
    let (cx, cy, cw, ch) = crop;
    let qx = (f64::from(px) + 0.5 - f64::from(cx)) * f64::from(size.0) / f64::from(cw);
    let qy = (f64::from(py) + 0.5 - f64::from(cy)) * f64::from(size.1) / f64::from(ch);
    let v = sample_exact(&read, (size.0 as usize, size.1 as usize), (qx, qy), true);
    [v[0], v[1], v[2]].map(|c| c.clamp(0.0, 1.0))
}
