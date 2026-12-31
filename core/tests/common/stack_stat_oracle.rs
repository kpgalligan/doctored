//! The Rust kernel `blood/stack_stat.blood` replaced, kept as its oracle: the core's own code as it stood, but for its request,
//! its rows' gathering and its plan.

use crate::stack_moments_oracle::{integer_statistic, real_statistic};
use doctored_core::stack_stat::StackMode;

pub trait StackSample: Copy {
    const TRANSPARENT: Self;
    fn covered(&self) -> bool;
    fn statistic(mode: StackMode, rows: &[&[Self]], x: usize, scratch: &mut StackScratch) -> Self;
}

pub struct StackScratch {
    wide: Vec<[u64; 4]>,
    real: Vec<[f64; 4]>,
    order_wide: Vec<u64>,
    order_real: Vec<f64>,
}

impl StackScratch {
    pub fn new(layers: usize) -> Result<Self, String> {
        fn reserved<T>(count: usize) -> Result<Vec<T>, String> {
            let mut out = Vec::new();
            out.try_reserve_exact(count)
                .map_err(|_| "could not allocate stack mode buffers".to_string())?;
            Ok(out)
        }
        Ok(Self {
            wide: reserved(layers)?,
            real: reserved(layers)?,
            order_wide: reserved(layers)?,
            order_real: reserved(layers)?,
        })
    }
}

impl StackSample for [u8; 4] {
    const TRANSPARENT: Self = [0; 4];
    fn covered(&self) -> bool {
        self[3] != 0
    }
    fn statistic(mode: StackMode, rows: &[&[Self]], x: usize, scratch: &mut StackScratch) -> Self {
        scratch.wide.clear();
        scratch.wide.extend(
            rows.iter()
                .filter_map(|row| row.get(x))
                .filter(|p| p[3] != 0)
                .map(|p| p.map(u64::from)),
        );
        integer_statistic(mode, &mut scratch.wide, &mut scratch.order_wide, 255).map(|v| v as u8)
    }
}

impl StackSample for [u16; 4] {
    const TRANSPARENT: Self = [0; 4];
    fn covered(&self) -> bool {
        self[3] != 0
    }
    fn statistic(mode: StackMode, rows: &[&[Self]], x: usize, scratch: &mut StackScratch) -> Self {
        scratch.wide.clear();
        scratch.wide.extend(
            rows.iter()
                .filter_map(|row| row.get(x))
                .filter(|p| p[3] != 0)
                .map(|p| p.map(u64::from)),
        );
        integer_statistic(mode, &mut scratch.wide, &mut scratch.order_wide, 65535).map(|v| v as u16)
    }
}

impl StackSample for [f32; 4] {
    const TRANSPARENT: Self = [0.0; 4];
    fn covered(&self) -> bool {
        self[3] != 0.0
    }
    fn statistic(mode: StackMode, rows: &[&[Self]], x: usize, scratch: &mut StackScratch) -> Self {
        scratch.real.clear();
        scratch.real.extend(
            rows.iter()
                .filter_map(|row| row.get(x))
                .filter(|p| p[3] > 0.0)
                .map(|p| p.map(f64::from)),
        );
        real_statistic(mode, &mut scratch.real, &mut scratch.order_real).map(|v| v as f32)
    }
}

pub fn stack_row<P: StackSample>(
    mode: StackMode,
    rows: &[&[P]],
    out: &mut [P],
    scratch: &mut StackScratch,
) -> bool {
    let mut any = false;
    for (x, slot) in out.iter_mut().enumerate() {
        let pixel = P::statistic(mode, rows, x, scratch);
        any |= pixel.covered();
        *slot = pixel;
    }
    any
}

pub fn union_extent(
    rects: impl IntoIterator<Item = (i32, i32, u32, u32)>,
) -> Option<(i32, i32, u32, u32)> {
    let mut bounds: Option<(i64, i64, i64, i64)> = None;
    for (x, y, w, h) in rects {
        if w == 0 || h == 0 {
            continue;
        }
        let (x0, y0) = (i64::from(x), i64::from(y));
        let (x1, y1) = (x0 + i64::from(w), y0 + i64::from(h));
        bounds = Some(match bounds {
            None => (x0, y0, x1, y1),
            Some((a, b, c, d)) => (a.min(x0), b.min(y0), c.max(x1), d.max(y1)),
        });
    }
    let (x0, y0, x1, y1) = bounds?;
    Some((
        i32::try_from(x0).ok()?,
        i32::try_from(y0).ok()?,
        u32::try_from(x1 - x0).ok()?,
        u32::try_from(y1 - y0).ok()?,
    ))
}
