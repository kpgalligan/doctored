//! The Rust kernel `blood/fill_align_box.blood` replaced, kept as its oracle: the core's own code as it stood, with
//! `layer_rect`'s scan it calls.

pub struct MaskCoverage<'a> {
    pub covered: &'a dyn Fn(usize) -> bool,
    pub samples: u64,
    pub dimensions: (u32, u32),
    pub offset: (i32, i32),
    pub outside: u8,
    pub enabled: bool,
}

pub fn align_box(canvas: (u32, u32), mask: Option<MaskCoverage<'_>>) -> [i32; 4] {
    let whole = [0, 0, clamp_i32(canvas.0), clamp_i32(canvas.1)];
    let Some(mask) = mask else {
        return whole;
    };
    let (w, h) = mask.dimensions;
    let count = u64::from(w) * u64::from(h);
    if !mask.enabled || mask.outside != 0 || mask.samples != count {
        return whole;
    }
    let Some((x, y, bw, bh)) = nonzero_rect((w, h), mask.covered) else {
        return whole;
    };
    // In i64: a mask offset near the i32 range plus a plane side cannot wrap.
    let left = i64::from(mask.offset.0) + i64::from(x);
    let top = i64::from(mask.offset.1) + i64::from(y);
    let (right, bottom) = (left + i64::from(bw), top + i64::from(bh));
    let (x0, y0) = (left.max(0), top.max(0));
    let (x1, y1) = (
        right.min(i64::from(canvas.0)),
        bottom.min(i64::from(canvas.1)),
    );
    if x1 <= x0 || y1 <= y0 {
        return whole;
    }
    // Every value now lies within the canvas, which is at most `u32`; the
    // core's canvases are far inside `i32`.
    [x0, y0, x1 - x0, y1 - y0].map(|v| i32::try_from(v).unwrap_or(i32::MAX))
}

fn clamp_i32(v: u32) -> i32 {
    i32::try_from(v).unwrap_or(i32::MAX)
}

pub fn nonzero_rect(
    (w, h): (u32, u32),
    set: impl Fn(usize) -> bool,
) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = (w as usize, h as usize);
    let mut bounds: Option<(usize, usize, usize, usize)> = None;
    for y in 0..h {
        let at = y * w;
        let Some(first) = (0..w).find(|x| set(at + x)) else {
            continue;
        };
        let last = (first..w).rev().find(|x| set(at + x)).unwrap_or(first);
        bounds = Some(match bounds {
            None => (first, last, y, y),
            Some((a, b, top, _)) => (a.min(first), b.max(last), top, y),
        });
    }
    let (first, last, top, bottom) = bounds?;
    Some((
        first as u32,
        top as u32,
        (last - first + 1) as u32,
        (bottom - top + 1) as u32,
    ))
}
