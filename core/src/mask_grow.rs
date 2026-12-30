//! Rect arithmetic for a layer mask whose stored plane must grow: the
//! smallest rect holding both a stored plane and a canvas rect, a stored
//! plane re-laid into a larger one, and a grown plane cut back to what it
//! has to store.
//!
//! A mask's stored plane covers only part of the canvas; everywhere else its
//! coverage is the constant `outside_coverage`. An edit that writes canvas
//! samples outside the stored rect (a stroke, a fill, a gradient, an Invert
//! through a selection) must make them stored samples first. So the plane
//! grows, filled with the outside constant, which leaves the effective
//! coverage of every canvas sample unchanged, and the edit then runs over
//! stored samples only. Raster, adjustment and group masks grow alike: a
//! group's mask starts at the canvas's size, but the canvas can grow past it.
//! Both depths share this module: `doc_mask_grow`, `doc_mask_invert` and
//! `precision_scalar_edit`.

/// A stored plane's `(width, height)` and its canvas offset.
pub(crate) type PlaneRect = ((u32, u32), (i32, i32));

/// A canvas rect `(x0, y0, x1, y1)`, exclusive ends.
pub(crate) type CanvasSpan = (i64, i64, i64, i64);

/// The whole canvas as a [`CanvasSpan`].
pub(crate) fn canvas_span(canvas: (u32, u32)) -> CanvasSpan {
    (0, 0, i64::from(canvas.0), i64::from(canvas.1))
}

/// The smallest rect that holds both `plane` and `span`. `None` when either
/// is empty or the union's origin or size leaves the `i32` / `u32` range a
/// plane offset and size are stored in.
pub(crate) fn union_with(plane: PlaneRect, span: CanvasSpan) -> Option<PlaneRect> {
    let ((w, h), (x, y)) = plane;
    if w == 0 || h == 0 || span.0 >= span.2 || span.1 >= span.3 {
        return None;
    }
    let left = i64::from(x).min(span.0);
    let top = i64::from(y).min(span.1);
    let right = (i64::from(x) + i64::from(w)).max(span.2);
    let bottom = (i64::from(y) + i64::from(h)).max(span.3);
    Some((
        (
            u32::try_from(right - left).ok()?,
            u32::try_from(bottom - top).ok()?,
        ),
        (i32::try_from(left).ok()?, i32::try_from(top).ok()?),
    ))
}

/// [`union_with`] the canvas rect `(0, 0, canvas)`.
pub(crate) fn union_with_canvas(plane: PlaneRect, canvas: (u32, u32)) -> Option<PlaneRect> {
    union_with(plane, canvas_span(canvas))
}

/// Whether canvas sample `(x, y)` is one of `plane`'s stored samples.
pub(crate) fn holds(plane: PlaneRect, x: i64, y: i64) -> bool {
    let ((w, h), (px, py)) = plane;
    let (dx, dy) = (x - i64::from(px), y - i64::from(py));
    dx >= 0 && dy >= 0 && dx < i64::from(w) && dy < i64::from(h)
}

/// `span` widened to hold canvas sample `(x, y)`.
pub(crate) fn widened(span: Option<CanvasSpan>, x: i64, y: i64) -> Option<CanvasSpan> {
    Some(span.map_or((x, y, x + 1, y + 1), |s| {
        (s.0.min(x), s.1.min(y), s.2.max(x + 1), s.3.max(y + 1))
    }))
}

/// An edited plane cut back to what a mask has to store: the smallest rect
/// that holds `stored`, the rect the mask had, and every sample that differs
/// from `outside`. `samples` is row-major over `from`, which holds `stored`.
/// The effective coverage does not change, so a small mask on a large canvas
/// stays small. `None` when `samples` is not `from`'s size.
pub(crate) fn settled<T: Copy + PartialEq>(
    samples: Vec<T>,
    from: PlaneRect,
    stored: PlaneRect,
    outside: T,
) -> Option<(PlaneRect, Vec<T>)> {
    let ((fw, fh), (fx, fy)) = from;
    if fw == 0 || samples.len() != (fw as usize).checked_mul(fh as usize)? {
        return None;
    }
    let mut span: Option<CanvasSpan> = None;
    for (row, line) in samples.chunks_exact(fw as usize).enumerate() {
        let differs = |v: &T| *v != outside;
        let (Some(first), Some(last)) = (
            line.iter().position(differs),
            line.iter().rposition(differs),
        ) else {
            continue;
        };
        let y = i64::from(fy) + row as i64;
        span = widened(span, i64::from(fx) + first as i64, y);
        span = widened(span, i64::from(fx) + last as i64, y);
    }
    let to = match span {
        Some(span) => union_with(stored, span)?,
        None => stored,
    };
    if to == from {
        return Some((from, samples));
    }
    let ((tw, th), (tx, ty)) = to;
    let dx = usize::try_from(i64::from(tx) - i64::from(fx)).ok()?;
    let dy = usize::try_from(i64::from(ty) - i64::from(fy)).ok()?;
    let mut out = Vec::with_capacity((tw as usize).checked_mul(th as usize)?);
    for line in samples.chunks_exact(fw as usize).skip(dy).take(th as usize) {
        out.extend_from_slice(line.get(dx..dx + tw as usize)?);
    }
    Some((to, out))
}

/// `samples` (row-major over `from`) re-laid into `to`, every sample `from`
/// does not cover set to `outside`. `None` when `samples` is not `from`'s
/// size, `from` is not inside `to`, or `to`'s sample count overflows.
pub(crate) fn grown<T: Copy>(
    samples: &[T],
    from: PlaneRect,
    to: PlaneRect,
    outside: T,
) -> Option<Vec<T>> {
    let ((fw, fh), (fx, fy)) = from;
    let ((tw, th), (tx, ty)) = to;
    let (fw, fh, tw, th) = (fw as usize, fh as usize, tw as usize, th as usize);
    if samples.len() != fw.checked_mul(fh)? {
        return None;
    }
    let dx = usize::try_from(i64::from(fx) - i64::from(tx)).ok()?;
    let dy = usize::try_from(i64::from(fy) - i64::from(ty)).ok()?;
    if dx.checked_add(fw)? > tw || dy.checked_add(fh)? > th {
        return None;
    }
    let mut out = vec![outside; tw.checked_mul(th)?];
    if fw > 0 {
        for (row, line) in samples.chunks_exact(fw).enumerate() {
            let at = (dy + row) * tw + dx;
            out[at..at + fw].copy_from_slice(line);
        }
    }
    Some(out)
}
