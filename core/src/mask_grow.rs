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
//!
//! The arithmetic and the copies are Blood's (`blood/mask_grow.blood`).

use crate::blood;

/// A stored plane's `(width, height)` and its canvas offset.
pub type PlaneRect = ((u32, u32), (i32, i32));

/// A canvas rect `(x0, y0, x1, y1)`, exclusive ends.
pub type CanvasSpan = (i64, i64, i64, i64);

/// A [`PlaneRect`] as Blood takes it.
#[repr(C)]
#[derive(Default)]
pub(crate) struct RectRecord {
    size: [u32; 2],
    offset: [i32; 2],
}

impl RectRecord {
    fn of(((w, h), (x, y)): PlaneRect) -> [Self; 1] {
        [Self {
            size: [w, h],
            offset: [x, y],
        }]
    }

    fn rect(self) -> PlaneRect {
        (self.size.into(), self.offset.into())
    }
}

/// A [`CanvasSpan`] as Blood takes it.
#[repr(C)]
pub(crate) struct SpanRecord([i64; 4]);

impl SpanRecord {
    fn of(span: CanvasSpan) -> Self {
        Self(span.into())
    }
}

/// The whole canvas as a [`CanvasSpan`].
pub(crate) fn canvas_span(canvas: (u32, u32)) -> CanvasSpan {
    (0, 0, i64::from(canvas.0), i64::from(canvas.1))
}

/// The smallest rect that holds both `plane` and `span`. `None` when either
/// is empty or the union's origin or size leaves the `i32` / `u32` range a
/// plane offset and size are stored in.
pub fn union_with(plane: PlaneRect, span: CanvasSpan) -> Option<PlaneRect> {
    let (mut out, mut found) = (RectRecord::default(), false);
    let span = [SpanRecord::of(span)];
    blood::mask_union(&RectRecord::of(plane), &span, &mut out, &mut found);
    found.then(|| out.rect())
}

/// [`union_with`] the canvas rect `(0, 0, canvas)`.
pub fn union_with_canvas(plane: PlaneRect, canvas: (u32, u32)) -> Option<PlaneRect> {
    union_with(plane, canvas_span(canvas))
}

/// Whether canvas sample `(x, y)` is one of `plane`'s stored samples.
pub fn holds(plane: PlaneRect, x: i64, y: i64) -> bool {
    let mut out = false;
    blood::mask_holds(&RectRecord::of(plane), x, y, &mut out);
    out
}

/// `span` widened to hold canvas sample `(x, y)`.
pub fn widened(span: Option<CanvasSpan>, x: i64, y: i64) -> Option<CanvasSpan> {
    let mut out = SpanRecord::of(span.unwrap_or_default());
    blood::mask_widened(&mut out, span.is_some(), x, y);
    Some(out.0.into())
}

/// A mask's stored sample, with the kernels at its depth; each answers whether there is an answer.
pub(crate) trait MaskSample: Copy {
    fn settled_rect(
        samples: &[Self],
        rects: (PlaneRect, PlaneRect),
        outside: Self,
        out: &mut RectRecord,
    ) -> bool;
    fn cut(
        samples: &[Self],
        rects: (PlaneRect, PlaneRect),
        out: &mut [Self],
        count: &mut usize,
    ) -> bool;
    fn grown(samples: &[Self], widths: (u32, u32), at: [usize; 2], out: &mut [Self]);
}

macro_rules! mask_sample {
    ($sample:ty, $settled_rect:ident, $cut:ident, $grown:ident) => {
        impl MaskSample for $sample {
            fn settled_rect(
                samples: &[Self],
                (from, stored): (PlaneRect, PlaneRect),
                outside: Self,
                out: &mut RectRecord,
            ) -> bool {
                let mut found = false;
                let (from, stored) = (RectRecord::of(from), RectRecord::of(stored));
                blood::$settled_rect(samples, &from, &stored, outside, out, &mut found);
                found
            }
            fn cut(
                samples: &[Self],
                (from, to): (PlaneRect, PlaneRect),
                out: &mut [Self],
                count: &mut usize,
            ) -> bool {
                let mut found = false;
                let (from, to) = (RectRecord::of(from), RectRecord::of(to));
                blood::$cut(samples, &from, &to, out, count, &mut found);
                found
            }
            fn grown(samples: &[Self], widths: (u32, u32), at: [usize; 2], out: &mut [Self]) {
                blood::$grown(samples, widths.0 as usize, widths.1 as usize, &at, out);
            }
        }
    };
}

mask_sample!(u8, mask_settled_rect_u8, mask_cut_u8, mask_grown_u8);
mask_sample!(u16, mask_settled_rect_u16, mask_cut_u16, mask_grown_u16);

/// An edited plane cut back to what a mask has to store: the smallest rect
/// that holds `stored`, the rect the mask had, and every sample that differs
/// from `outside`. `samples` is row-major over `from`, which holds `stored`.
/// The effective coverage does not change, so a small mask on a large canvas
/// stays small. `None` when `samples` is not `from`'s size.
pub(crate) fn settled<T: MaskSample>(
    samples: Vec<T>,
    from: PlaneRect,
    stored: PlaneRect,
    outside: T,
) -> Option<(PlaneRect, Vec<T>)> {
    let mut to = RectRecord::default();
    if !T::settled_rect(&samples, (from, stored), outside, &mut to) {
        return None;
    }
    let to = to.rect();
    if to == from {
        return Some((from, samples));
    }
    let ((tw, th), _) = to;
    let mut out = vec![outside; (tw as usize).checked_mul(th as usize)?];
    let mut count = 0;
    if !T::cut(&samples, (from, to), &mut out, &mut count) {
        return None;
    }
    out.truncate(count);
    Some((to, out))
}

/// `samples` (row-major over `from`) re-laid into `to`, every sample `from`
/// does not cover set to `outside`. `None` when `samples` is not `from`'s
/// size, `from` is not inside `to`, or `to`'s sample count overflows.
pub(crate) fn grown<T: MaskSample>(
    samples: &[T],
    from: PlaneRect,
    to: PlaneRect,
    outside: T,
) -> Option<Vec<T>> {
    let (mut at, mut found) = ([0; 2], false);
    let rects = (RectRecord::of(from), RectRecord::of(to));
    blood::mask_grown_at(samples.len(), &rects.0, &rects.1, &mut at, &mut found);
    if !found {
        return None;
    }
    let ((tw, th), _) = to;
    let mut out = vec![outside; (tw as usize).checked_mul(th as usize)?];
    T::grown(samples, (from.0 .0, tw), at, &mut out);
    Some(out)
}
