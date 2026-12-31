//! The Rust kernel `blood/focus_stack.blood` replaced, kept as its oracle: the core's own code as it stood, but for its plans.

use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_box_oracle::BoxRows;
use crate::sampling_oracle::resize_fields;

pub const NO_WINNER: u8 = u8::MAX;

pub const MAX_FRAMES: usize = 255;

pub type ReadRow<'a> = &'a dyn Fn(usize, u32, &mut [[f32; 4]]);

const FINE_SIDE_PER_PIXEL: u32 = 2000;

const MAX_FINE_RADIUS: u32 = 4;

const COARSE_RATIO: usize = 4;

const SMOOTH_RATIO: usize = 2;

const MIN_LEVEL_SIDE: u32 = 32;

const MAX_HALVINGS: usize = 7;

struct Radii {
    fine: usize,
    coarse: usize,
    vote: usize,
}

fn radii(size: (u32, u32)) -> Radii {
    let fine = (size.0.min(size.1) / FINE_SIDE_PER_PIXEL).clamp(1, MAX_FINE_RADIUS) as usize;
    let coarse = fine * COARSE_RATIO;
    Radii {
        fine,
        coarse,
        vote: coarse * SMOOTH_RATIO,
    }
}

fn checked(size: (u32, u32), frames: usize) -> Result<(usize, usize, u64), String> {
    if size.0 == 0 || size.1 == 0 {
        return Err("focus stacking needs a non-empty canvas".into());
    }
    if frames == 0 || frames > MAX_FRAMES {
        return Err(format!(
            "focus stacking takes between 1 and {MAX_FRAMES} frames"
        ));
    }
    let pixels = u64::from(size.0) * u64::from(size.1);
    if usize::try_from(pixels).is_err() {
        return Err("focus stacking canvas exceeds addressable memory".into());
    }
    Ok((size.0 as usize, size.1 as usize, pixels))
}

fn filled<T: Clone>(count: usize, value: T) -> Result<Vec<T>, String> {
    let mut out = reserved_vec(count)?;
    out.resize(count, value);
    Ok(out)
}

pub fn winners(
    size: (u32, u32),
    frames: usize,
    read: ReadRow<'_>,
    luma: [f32; 3],
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    let (w, h, _) = checked(size, frames)?;
    let n = w * h;
    let radii = radii(size);
    let mut labels = filled(n, NO_WINNER)?;
    let mut best = filled(n, 0.0f32)?;
    let mut score = filled(n, 0.0f32)?;
    // Two of the three passes a frame are the score.
    let scoring = job.range(0.0, 2.0 / 3.0);
    for frame in 0..frames {
        let label = frame as u8;
        let part = |i: usize| {
            let total = (2 * frames) as f64;
            scoring.range(
                (2 * frame + i) as f64 / total,
                (2 * frame + i + 1) as f64 / total,
            )
        };
        band(
            (w, h),
            frame,
            radii.fine,
            read,
            luma,
            &mut |y, energy, _| score[y * w..(y + 1) * w].copy_from_slice(energy),
            part(0),
        )?;
        band(
            (w, h),
            frame,
            radii.coarse,
            read,
            luma,
            &mut |y, energy, samples| {
                let at = y * w;
                for x in 0..w {
                    // The fine band is inside the coarse one's pass band, so
                    // the sum counts the finest detail twice: the detail
                    // defocus removes first weighs the most.
                    let total = score[at + x] + energy[x];
                    if samples[x][1] > 0.0 && (labels[at + x] == NO_WINNER || total > best[at + x])
                    {
                        best[at + x] = total;
                        labels[at + x] = label;
                    }
                }
            },
            part(1),
        )?;
    }
    drop(score);
    vote(
        (w, h),
        frames,
        &labels,
        best,
        radii.vote,
        read,
        job.range(2.0 / 3.0, 1.0),
    )
}

pub fn sharpness(
    size: (u32, u32),
    read: ReadRow<'_>,
    luma: [f32; 3],
    job: JobContext<'_>,
) -> Result<(Vec<f32>, usize, usize), String> {
    let (w, h, _) = checked(size, 1)?;
    let radii = radii(size);
    let mut score = filled(w * h, 0.0f32)?;
    band(
        (w, h),
        0,
        radii.fine,
        read,
        luma,
        &mut |y, energy, _| score[y * w..(y + 1) * w].copy_from_slice(energy),
        job.range(0.0, 0.5),
    )?;
    band(
        (w, h),
        0,
        radii.coarse,
        read,
        luma,
        &mut |y, energy, _| {
            for (total, e) in score[y * w..(y + 1) * w].iter_mut().zip(energy) {
                *total += e;
            }
        },
        job.range(0.5, 1.0),
    )?;
    Ok((score, radii.coarse, radii.vote))
}

type RowSink<'a> = &'a mut dyn FnMut(usize, &[f32], &[[f32; 2]]);

fn band(
    (w, h): (usize, usize),
    frame: usize,
    radius: usize,
    read: ReadRow<'_>,
    luma: [f32; 3],
    sink: RowSink<'_>,
    job: JobContext<'_>,
) -> Result<(), String> {
    let smooth = radius * SMOOTH_RATIO;
    let rows = (radius + smooth + 2).min(h);
    let mut ring = filled(rows * w, [0.0f32; 2])?;
    let mut row = filled(w, [0.0f32; 4])?;
    let mut energy = filled(w, 0.0f64)?;
    let mut out = filled(w, 0.0f32)?;
    let mut mean_luma = BoxRows::new(w, h, radius)?;
    let mut mean_alpha = BoxRows::new(w, h, radius)?;
    let mut sum_energy = BoxRows::new(w, h, smooth)?;
    let mut sum_alpha = BoxRows::new(w, h, smooth)?;
    let (mut centred, mut written) = (0usize, 0usize);
    for y in 0..h {
        read(frame, y as u32, &mut row);
        let at = (y % rows) * w;
        for (slot, p) in ring[at..at + w].iter_mut().zip(&row) {
            *slot = [luma[0] * p[0] + luma[1] * p[1] + luma[2] * p[2], p[3]];
        }
        let base = y * w;
        let line = &ring[at..at + w];
        mean_luma.push(
            |i| f64::from(line[i - base][0]) * f64::from(line[i - base][1]),
            job,
        )?;
        mean_alpha.push(|i| f64::from(line[i - base][1]), job)?;
        while mean_luma.ready() {
            let at = (centred % rows) * w;
            let line = &ring[at..at + w];
            let (luma, alpha) = (mean_luma.emit(job)?, mean_alpha.emit(job)?);
            for x in 0..w {
                let [value, coverage] = line[x];
                // A covered pixel is inside its own window, so `alpha[x]` is
                // at least `coverage` there and the mean is defined.
                energy[x] = if coverage > 0.0 && alpha[x] > 0.0 {
                    let d = f64::from(value) - luma[x] / alpha[x];
                    f64::from(coverage) * d * d
                } else {
                    0.0
                };
            }
            let base = centred * w;
            sum_energy.push(|i| energy[i - base], job)?;
            sum_alpha.push(|i| f64::from(line[i - base][1]), job)?;
            centred += 1;
            while sum_energy.ready() {
                let at = (written % rows) * w;
                let line = &ring[at..at + w];
                let (total, alpha) = (sum_energy.emit(job)?, sum_alpha.emit(job)?);
                for x in 0..w {
                    out[x] = if line[x][1] > 0.0 && alpha[x] > 0.0 {
                        (total[x] / alpha[x]) as f32 * line[x][1]
                    } else {
                        0.0
                    };
                }
                sink(written, &out, line);
                written += 1;
            }
        }
        job.report((y + 1) as f64 / h as f64, 6)?;
    }
    Ok(())
}

fn vote(
    (w, h): (usize, usize),
    frames: usize,
    labels: &[u8],
    mut best: Vec<f32>,
    radius: usize,
    read: ReadRow<'_>,
    job: JobContext<'_>,
) -> Result<Vec<u8>, String> {
    let mut voted: Vec<u8> = reserved_vec(labels.len())?;
    voted.extend_from_slice(labels);
    best.fill(0.0);
    let mut present = [false; 256];
    for &label in labels {
        present[usize::from(label)] = true;
    }
    let mut row = filled(w, [0.0f32; 4])?;
    for (frame, &won) in present.iter().enumerate().take(frames) {
        job.report(frame as f64 / frames as f64, 6)?;
        if !won {
            continue;
        }
        let label = frame as u8;
        let mut count = BoxRows::new(w, h, radius)?;
        let mut emitted = 0usize;
        for _ in 0..h {
            count.push(|i| if labels[i] == label { 1.0 } else { 0.0 }, job)?;
            while count.ready() {
                // Sums of 0 and 1 are exact in binary64, so equal counts
                // compare equal.
                let votes = count.emit(job)?;
                read(frame, emitted as u32, &mut row);
                let at = emitted * w;
                for x in 0..w {
                    let i = at + x;
                    let votes = votes[x] as f32;
                    if row[x][3] > 0.0
                        && labels[i] != NO_WINNER
                        && (votes > best[i] || (votes == best[i] && labels[i] == label))
                    {
                        best[i] = votes;
                        voted[i] = label;
                    }
                }
                emitted += 1;
            }
        }
    }
    job.report(1.0, 6)?;
    Ok(voted)
}

fn level_sizes(size: (u32, u32)) -> Vec<(u32, u32)> {
    let mut sizes = vec![size];
    let mut at = size;
    while at.0.min(at.1) >= MIN_LEVEL_SIDE && sizes.len() <= MAX_HALVINGS {
        at = (at.0.div_ceil(2), at.1.div_ceil(2));
        sizes.push(at);
    }
    sizes
}

pub fn blend(
    size: (u32, u32),
    frames: usize,
    winners: &[u8],
    read: ReadRow<'_>,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    let (w, h, _) = checked(size, frames)?;
    let n = w * h;
    if winners.len() != n {
        return Err("focus stack labels differ from the canvas".into());
    }
    let mut present = [false; 256];
    for (i, &label) in winners.iter().enumerate() {
        job.every(i)?;
        if usize::from(label) >= frames && label != NO_WINNER {
            return Err("focus stack label is outside the frames".into());
        }
        present[usize::from(label)] = true;
    }
    let mut row = filled(w, [0.0f32; 4])?;
    // The hard composite: each pixel from its winner, zero where none.
    let mut out = filled(n, [0.0f32; 4])?;
    for y in 0..h {
        job.check()?;
        let labels = &winners[y * w..(y + 1) * w];
        let mut in_row = [false; 256];
        for &label in labels {
            in_row[usize::from(label)] = true;
        }
        for frame in (0..frames).filter(|&frame| in_row[frame]) {
            read(frame, y as u32, &mut row);
            for x in 0..w {
                if usize::from(labels[x]) == frame {
                    out[y * w + x] = row[x];
                }
            }
        }
    }
    // The members: every frame that won a pixel and, when any pixel has no
    // winner, the uncovered set as one more member. Its image is the hard
    // composite itself and its mask is the NO_WINNER set.
    //
    // Why a member and not a divide. The masks of the winning frames sum to 1
    // only where a pixel is covered. `resize_fields`' weights are normalised,
    // so the reduced masks of a PARTITION still sum to 1 at every level;
    // without this member they would sum to less than 1 beside an uncovered
    // region and the output there would fall off toward black. Dividing each
    // level by its mask sum leaves a level whose sum is 0 undefined, and the
    // expand step carries those samples back onto covered pixels. With the
    // member no level is divided by anything, and where one frame wins a
    // whole neighbourhood beside uncovered pixels that frame's image and the
    // member's image are the same picture there, so the output is that frame.
    let mut members: Vec<u8> = (0..frames)
        .filter(|&frame| present[frame])
        .map(|frame| frame as u8)
        .collect();
    if present[usize::from(NO_WINNER)] {
        members.push(NO_WINNER);
    }
    // One member's weights are 1 at every level, so the pyramid would only
    // rebuild the hard composite.
    if members.len() <= 1 {
        job.report(1.0, 6)?;
        return Ok(out);
    }
    let sizes = level_sizes(size);
    let steps = (3 * members.len() * sizes.len()) as f64;
    let mut done = 0.0f64;
    for channel in 0..3 {
        let mut pyramid: Vec<Vec<[f32; 1]>> = Vec::with_capacity(sizes.len());
        for &(lw, lh) in &sizes {
            pyramid.push(filled(lw as usize * lh as usize, [0.0f32])?);
        }
        for &member in &members {
            let mut image: Vec<[f32; 1]> = reserved_vec(n)?;
            for y in 0..h {
                job.check()?;
                let hard = &out[y * w..(y + 1) * w];
                if member == NO_WINNER {
                    image.extend(hard.iter().map(|p| [p[channel]]));
                } else {
                    read(usize::from(member), y as u32, &mut row);
                    // A transparent sample is the hard composite, so no
                    // hidden RGB of a transparent pixel enters the pyramid.
                    image.extend(
                        row.iter()
                            .zip(hard)
                            .map(|(p, hard)| [p[3] * p[channel] + (1.0 - p[3]) * hard[channel]]),
                    );
                }
            }
            let mut mask: Vec<[f32; 1]> = reserved_vec(n)?;
            mask.extend(
                winners
                    .iter()
                    .map(|&label| [if label == member { 1.0 } else { 0.0 }]),
            );
            for level in 0..sizes.len() {
                job.check()?;
                let target = &mut pyramid[level];
                if level + 1 == sizes.len() {
                    for (acc, (value, weight)) in target.iter_mut().zip(image.iter().zip(&mask)) {
                        acc[0] += weight[0] * value[0];
                    }
                } else {
                    let (here, next) = (sizes[level], sizes[level + 1]);
                    let reduced = resize_fields(&image, here, next, job)?;
                    let expanded = resize_fields(&reduced, next, here, job)?;
                    for (i, acc) in target.iter_mut().enumerate() {
                        acc[0] += mask[i][0] * (image[i][0] - expanded[i][0]);
                    }
                    drop(expanded);
                    mask = resize_fields(&mask, here, next, job)?;
                    image = reduced;
                }
                done += 1.0;
                job.report(done / steps, 6)?;
            }
        }
        let mut collapsed = pyramid.pop().unwrap_or_default();
        for level in (0..pyramid.len()).rev() {
            let mut expanded = resize_fields(&collapsed, sizes[level + 1], sizes[level], job)?;
            let band = pyramid.pop().unwrap_or_default();
            for (value, add) in expanded.iter_mut().zip(&band) {
                value[0] += add[0];
            }
            collapsed = expanded;
        }
        for (i, pixel) in out.iter_mut().enumerate() {
            job.every(i)?;
            pixel[channel] = if winners[i] == NO_WINNER {
                0.0
            } else {
                collapsed[i][0]
            };
        }
    }
    job.report(1.0, 6)?;
    Ok(out)
}
