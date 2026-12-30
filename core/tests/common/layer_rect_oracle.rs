//! The Rust kernel `blood/layer_rect.blood` replaced, kept as its oracle: the core's own code as it
//! stood (the plane arithmetic).

pub fn plane_clip(
    canvas: (u32, u32),
    (lw, lh): (u32, u32),
    offset: (i32, i32),
) -> Option<(u32, u32, u32, u32)> {
    let (off_x, off_y) = (i64::from(offset.0), i64::from(offset.1));
    let lx0 = (-off_x).max(0);
    let ly0 = (-off_y).max(0);
    let lx1 = (i64::from(canvas.0) - off_x).min(i64::from(lw));
    let ly1 = (i64::from(canvas.1) - off_y).min(i64::from(lh));
    if lx0 >= lx1 || ly0 >= ly1 {
        return None;
    }
    Some((
        lx0 as u32,
        ly0 as u32,
        (lx1 - lx0) as u32,
        (ly1 - ly0) as u32,
    ))
}

pub fn coverage_bounds<T: Copy + Default + PartialOrd>(
    mask: &[T],
    canvas: (u32, u32),
    dimensions: (u32, u32),
    offset: (i32, i32),
) -> Option<(u32, u32, u32, u32)> {
    let (x, y, w, h) = plane_clip(canvas, dimensions, offset)?;
    let (off_x, off_y) = (i64::from(offset.0), i64::from(offset.1));
    let cx0 = (i64::from(x) + off_x) as usize;
    let cx1 = cx0 + w as usize;
    let zero = T::default();
    let mut bounds: Option<(usize, usize, u32, u32)> = None;
    for ly in y..y + h {
        let at = (i64::from(ly) + off_y) as usize * canvas.0 as usize;
        let row = &mask[at + cx0..at + cx1];
        let Some(first) = row.iter().position(|c| *c > zero) else {
            continue;
        };
        let last = row.iter().rposition(|c| *c > zero).unwrap_or(first);
        bounds = Some(match bounds {
            None => (first, last, ly, ly),
            Some((a, b, top, _)) => (a.min(first), b.max(last), top, ly),
        });
    }
    let (first, last, top, bottom) = bounds?;
    Some((
        x + first as u32,
        top,
        (last - first + 1) as u32,
        bottom - top + 1,
    ))
}
