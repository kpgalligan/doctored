//! The Rust kernel `blood/pattern_tile.blood` replaced, kept as its oracle: the core's own code as it
//! stood (the samplers).

use doctored_core::blood::probe::brush::{Lattice, LevelOf};

const LATTICE_SHIFT: (f64, f64) = (-1.0, 0.0);

pub fn clamped_bilinear<const N: usize>(
    px: &[[f32; N]],
    w: u32,
    h: u32,
    u: f64,
    v: f64,
) -> [f64; N] {
    let (w, h) = (i64::from(w.max(1)), i64::from(h.max(1)));
    let (fu, fv) = (u.floor(), v.floor());
    let (tu, tv) = (u - fu, v - fv);
    let (i0, j0) = (fu as i64, fv as i64);
    let mut acc = [0f64; N];
    for (di, dj, k) in [
        (0, 0, (1.0 - tu) * (1.0 - tv)),
        (1, 0, tu * (1.0 - tv)),
        (0, 1, (1.0 - tu) * tv),
        (1, 1, tu * tv),
    ] {
        let i = (i0 + di).clamp(0, w - 1);
        let j = (j0 + dj).clamp(0, h - 1);
        let p = px.get((j * w + i) as usize).copied().unwrap_or([0.0; N]);
        for c in 0..N {
            acc[c] += k * f64::from(p[c]);
        }
    }
    acc
}

pub fn sample<const N: usize>(
    level: &LevelOf<N>,
    origin: (f64, f64),
    x: f64,
    y: f64,
    unclamped: bool,
) -> [f32; N] {
    let (w, h) = (
        i64::from(level.width.max(1)),
        i64::from(level.height.max(1)),
    );
    let (u, v) = match &level.rotation {
        None => {
            let u = (x - origin.0) / level.scale.0;
            let v = (y - origin.1) / level.scale.1;
            (u, v)
        }
        // The turned tile's own sampler (module doc's Angle).
        Some(lattice) => return sample_rotated(level, lattice, origin, x, y, unclamped),
    };
    if !u.is_finite() || !v.is_finite() || N == 0 {
        return [0.0; N];
    }
    let (fu, fv) = (u.floor(), v.floor());
    let (tu, tv) = (u - fu, v - fv);
    let (i0, j0) = (fu as i64, fv as i64);
    let mut acc = [0f64; N];
    for (di, dj, k) in [
        (0, 0, (1.0 - tu) * (1.0 - tv)),
        (1, 0, tu * (1.0 - tv)),
        (0, 1, (1.0 - tu) * tv),
        (1, 1, tu * tv),
    ] {
        let i = (i0 + di).rem_euclid(w);
        let j = (j0 + dj).rem_euclid(h);
        let p = level
            .premultiplied
            .get((j * w + i) as usize)
            .copied()
            .unwrap_or([0.0; N]);
        for c in 0..N {
            acc[c] += k * f64::from(p[c]);
        }
    }
    straight(acc, unclamped)
}

fn straight<const N: usize>(acc: [f64; N], unclamped: bool) -> [f32; N] {
    let alpha = acc[N - 1];
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.0 {
        return [0.0; N];
    }
    let (lo, hi) = if unclamped {
        let max = 65504.0;
        (-max, max)
    } else {
        (0.0, 1.0)
    };
    let mut out = [0f32; N];
    for c in 0..N - 1 {
        out[c] = (acc[c] / alpha).clamp(lo, hi) as f32;
    }
    out[N - 1] = a as f32;
    out
}

fn sample_rotated<const N: usize>(
    level: &LevelOf<N>,
    lattice: &Lattice,
    origin: (f64, f64),
    x: f64,
    y: f64,
    unclamped: bool,
) -> [f32; N] {
    let (dx, dy) = (x - origin.0, y - origin.1);
    let (v1, v2) = (lattice.v1, lattice.v2);
    let a = ((dx * v2.1 - dy * v2.0) / lattice.det).floor();
    let b = ((v1.0 * dy - v1.1 * dx) / lattice.det).floor();
    let lx = dx - a * v1.0 - b * v2.0;
    let ly = dy - a * v1.1 - b * v2.1;
    let (c, s) = (lattice.cos, lattice.sin);
    let (sx, sy) = LATTICE_SHIFT;
    let qx = lx / level.scale.0 + c * sx + s * sy - lattice.raster_origin.0;
    let qy = ly / level.scale.1 - s * sx + c * sy - lattice.raster_origin.1;
    if !qx.is_finite() || !qy.is_finite() || N == 0 {
        return [0.0; N];
    }
    straight(
        clamped_bilinear(&level.premultiplied, level.width, level.height, qx, qy),
        unclamped,
    )
}
