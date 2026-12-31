//! The Rust kernel `blood/style_stroke_fill.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use crate::style_gradient_oracle::{gradient_box, RenderContext, Shape};
use crate::style_stroke_distance_oracle::contour_distance;
use doctored_core::style::{GradientFill, StrokePosition};

pub fn burst_t(
    coverage: &[u8],
    w: u32,
    h: u32,
    position: StrokePosition,
    size: f32,
    _scale: f32,
    job: JobContext<'_>,
) -> Result<Vec<u16>, String> {
    job.check()?;
    let (wu, hu) = (w as usize, h as usize);
    let mut out = vec![0u16; wu * hu];
    if coverage.len() != wu * hu || !size.is_finite() || size <= 0.0 {
        return Ok(out);
    }
    let code = |t: f32| -> u16 { (t.clamp(0.0, 1.0) * 65535.0).round() as u16 };
    // The law (module doc), `D` clamped first so `+inf` reads the end.
    let law = |d: f32, inside: bool| -> f32 {
        let d = d.clamp(0.0, size + 1.0);
        match position {
            StrokePosition::Outside => 1.0 - d / (size + 1.0),
            StrokePosition::Inside => d / (size + 1.0),
            StrokePosition::Center if inside => (d + size / 2.0) / (size + 2.0),
            StrokePosition::Center => (size / 2.0 + 1.0 - d) / (size + 2.0),
        }
    };
    // The outside pixels measure to the inside, then the inside pixels to
    // the outside; a side the position does not measure reads `D = 0`.
    // One distance plane at a time.
    for to_inside in [true, false] {
        let measured = if to_inside {
            position != StrokePosition::Inside
        } else {
            position != StrokePosition::Outside
        };
        let d = if measured {
            Some(contour_distance(coverage, wu, hu, to_inside, job)?)
        } else {
            None
        };
        job.check()?;
        for (i, (slot, &c)) in out.iter_mut().zip(coverage).enumerate() {
            if (c < 128) != to_inside {
                continue;
            }
            let di = d.as_ref().map_or(0.0, |d| d[i]);
            *slot = code(law(di, !to_inside));
        }
    }
    Ok(out)
}

pub fn stroke_box(
    fill: &GradientFill,
    (position, size): (StrokePosition, f32),
    shape: &Shape,
    ctx: &RenderContext,
) -> (f32, f32, f32, f32) {
    let (bx, by, bw, bh) = gradient_box(fill, shape, ctx);
    if !fill.align_with_layer || !size.is_finite() || size <= 0.0 {
        return (bx, by, bw, bh);
    }
    let reach = match position {
        StrokePosition::Outside => size,
        StrokePosition::Center => size / 2.0,
        StrokePosition::Inside => 0.0,
    };
    (bx - reach, by - reach, bw + 2.0 * reach, bh + 2.0 * reach)
}
