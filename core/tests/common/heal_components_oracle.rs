//! The Rust kernel `blood/heal_components.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;
use std::collections::VecDeque;

pub struct Component {
    pub pixels: Vec<u32>,
    pub bounds: (u32, u32, u32, u32),
}

pub type WindowPlanes = (Vec<u8>, Vec<u8>, Vec<u8>);

impl Component {
    pub fn box_padded(&self, w: u32, h: u32) -> (u32, u32, u32, u32) {
        let (x0, y0, x1, y1) = self.bounds;
        (
            x0.saturating_sub(1),
            y0.saturating_sub(1),
            (x1 + 1).min(w - 1),
            (y1 + 1).min(h - 1),
        )
    }

    pub fn window_buffers(
        &self,
        overlay: &[u8],
        canvas_w: usize,
        origin: (u32, u32),
        size: (usize, usize),
        control: JobContext<'_>,
    ) -> Result<WindowPlanes, String> {
        let (ww, wh) = size;
        let mut region = vec![0u8; ww * wh];
        let mut write = vec![0u8; ww * wh];
        for (k, &p) in self.pixels.iter().enumerate() {
            control.every(k)?;
            let (cx, cy) = (p as usize % canvas_w, p as usize / canvas_w);
            let i = (cy - origin.1 as usize) * ww + (cx - origin.0 as usize);
            region[i] = overlay[p as usize * 4 + 3];
            // The hard cut of `doc_heal`'s module doc: full weight inside the α = 128
            // contour, nothing outside it.
            write[i] = 255;
        }
        let mut source = vec![0u8; ww * wh * 3];
        for wyi in 0..wh {
            for wxi in 0..ww {
                let i = wyi * ww + wxi;
                control.every(i)?;
                let p = (origin.1 as usize + wyi) * canvas_w + (origin.0 as usize + wxi);
                let alpha = overlay[p * 4 + 3];
                if alpha == 0 {
                    continue;
                }
                // Straight source colour: divide the premultiplied bytes by
                // their own alpha, as `doc_paint::painting_layer_blend`
                // (the master copy of this un-premultiply) does; the min
                // guards a malformed colour byte above its alpha.
                for c in 0..3 {
                    let v = f32::from(overlay[p * 4 + c]) * 255.0 / f32::from(alpha);
                    source[i * 3 + c] = v.min(255.0).round() as u8;
                }
            }
        }
        Ok((region, write, source))
    }
}

pub fn components_with_context(
    covered: &[bool],
    w: usize,
    h: usize,
    control: JobContext<'_>,
) -> Result<Vec<Component>, String> {
    control.check()?;
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let mut queue: VecDeque<u32> = VecDeque::new();
    for start in 0..w * h {
        control.every(start)?;
        if seen[start] || !covered[start] {
            continue;
        }
        seen[start] = true;
        queue.push_back(start as u32);
        let mut pixels = Vec::new();
        let (mut x0, mut y0) = (u32::MAX, u32::MAX);
        let (mut x1, mut y1) = (0u32, 0u32);
        while let Some(p) = queue.pop_front() {
            control.every(pixels.len())?;
            pixels.push(p);
            let (x, y) = (p as usize % w, p as usize / w);
            x0 = x0.min(x as u32);
            y0 = y0.min(y as u32);
            x1 = x1.max(x as u32);
            y1 = y1.max(y as u32);
            let neighbors = [
                (x > 0, p.wrapping_sub(1)),
                (x + 1 < w, p + 1),
                (y > 0, p.wrapping_sub(w as u32)),
                (y + 1 < h, p + w as u32),
            ];
            for (inside, q) in neighbors {
                let q = q as usize;
                if !inside || seen[q] || !covered[q] {
                    continue;
                }
                seen[q] = true;
                queue.push_back(q as u32);
            }
        }
        out.push(Component {
            pixels,
            bounds: (x0, y0, x1, y1),
        });
    }
    Ok(out)
}

pub fn component_count_bound(
    covered: &[bool],
    w: usize,
    h: usize,
    control: JobContext<'_>,
) -> Result<u64, String> {
    component_count_bound_where(w, h, |i| covered[i], control)
}

pub fn component_count_bound_where(
    w: usize,
    h: usize,
    covered: impl Fn(usize) -> bool,
    control: JobContext<'_>,
) -> Result<u64, String> {
    let mut starts = 0u64;
    for i in 0..w * h {
        control.every(i)?;
        if !covered(i) {
            continue;
        }
        let (x, y) = (i % w, i / w);
        let left = x > 0 && covered(i - 1);
        let up = y > 0 && covered(i - w);
        if !left && !up {
            starts += 1;
        }
    }
    Ok(starts)
}
