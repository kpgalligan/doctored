//! `core/src/pattern_tile.rs`'s level builder as it was before Blood took it (`blood/pattern_tile.blood`): the parity
//! tests' oracle. The samplers' is `pattern_tile_oracle`.

use std::sync::Arc;

use doctored_core::blood::probe::brush::{
    InkLevel, InkSampler, Lattice, LevelOf, PatternTile, TileLevel, ANGLE_SIGN,
};

use crate::pattern_tile_oracle::clamped_bilinear;

/// How many halvings Scale `scale` reads: max(0, floor(log2(1 / scale))).
/// A non-finite or non-positive scale reads the tile itself.
pub fn mip_level(scale: f64) -> u32 {
    if !scale.is_finite() || scale <= 0.0 {
        return 0;
    }
    let l = (1.0 / scale).log2().floor();
    if l <= 0.0 {
        0
    } else {
        // Scale is clamped to 0.01 by the parser (L <= 6); the cap keeps a
        // direct construction total.
        l.min(31.0) as u32
    }
}

/// One halving's side (ODD-DOUBLE, module doc): n / 2 on an even side; an
/// odd side is tiled twice first, so it keeps n texels.
fn halved(n: u32) -> u32 {
    if n.is_multiple_of(2) {
        n / 2
    } else {
        n.max(1)
    }
}

/// The level's dimensions for a `width` x `height` tile at `scale` and
/// `angle` degrees, without building it (the scratch accounting's input):
/// the pyramid level's, or at an angle the turned raster's.
pub fn level_dims(width: u32, height: u32, scale: f64, angle: f64) -> (u32, u32) {
    let (mut w, mut h) = (width.max(1), height.max(1));
    for _ in 0..mip_level(scale) {
        w = halved(w);
        h = halved(h);
    }
    match rotation_of(angle) {
        None => (w, h),
        Some((c, s)) => {
            let (_, _, tw, th) = turned_box(c, s, w, h);
            (tw, th)
        }
    }
}

/// One periodic halving of a `w` x `h` premultiplied raster along one axis
/// (`horizontal` = x): target texel j is the mean of source texels 2j and
/// 2j + 1, modulo the side — the 2 × 2 box on an even side, and on an odd
/// side the box over the tile tiled twice (module doc).
fn halve_axis<const N: usize>(
    src: &[[f32; N]],
    w: u32,
    h: u32,
    horizontal: bool,
) -> (Vec<[f32; N]>, u32, u32) {
    let n = if horizontal { w } else { h };
    let m = halved(n);
    let (nw, nh) = if horizontal { (m, h) } else { (w, m) };
    let mut out = vec![[0f32; N]; nw as usize * nh as usize];
    for y in 0..nh {
        for x in 0..nw {
            let (j, line) = if horizontal { (x, y) } else { (y, x) };
            let mut acc = [0f64; N];
            for k in [(2 * j) % n, (2 * j + 1) % n] {
                let (sx, sy) = if horizontal { (k, line) } else { (line, k) };
                let p = src[(sy * w + sx) as usize];
                for c in 0..N {
                    acc[c] += 0.5 * f64::from(p[c]);
                }
            }
            out[(y * nw + x) as usize] = acc.map(|v| v as f32);
        }
    }
    (out, nw, nh)
}

/// The render angle's rotation (module doc's Angle): `None` at 0 or a
/// non-finite angle, else (cos t, sin t) with t = [`ANGLE_SIGN`] · the angle
/// in radians — EXACT (0 or ±1) at a multiple of 90 degrees, so a quarter
/// turn's seams fall on exact integers and the core, the runner and the
/// oracles pick the same instance there.
pub fn rotation_of(angle: f64) -> Option<(f64, f64)> {
    if !angle.is_finite() || angle == 0.0 {
        return None;
    }
    let t = ANGLE_SIGN * angle;
    if t % 90.0 == 0.0 {
        let quarter = ((t / 90.0).round() as i64).rem_euclid(4);
        return Some([(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)][quarter as usize]);
    }
    let t = t.to_radians();
    Some((t.cos(), t.sin()))
}

/// The turned raster's integer grid for a `w` x `h` level at (c, s) =
/// (cos t, sin t): R(−t) of [0, w] x [0, h] in level texels, as (x0, y0,
/// width, height) with texel (i, j) at q = (x0 + i, y0 + j). The runner's
/// `box4`, term for term, so both cut the same raster.
pub fn turned_box(c: f64, s: f64, w: u32, h: u32) -> (f64, f64, u32, u32) {
    let (w, h) = (f64::from(w), f64::from(h));
    let corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)];
    let xs = corners.map(|(u, v)| c * u + s * v);
    let ys = corners.map(|(u, v)| -s * u + c * v);
    let lo = |a: [f64; 4]| a.iter().copied().fold(f64::INFINITY, f64::min).floor();
    let hi = |a: [f64; 4]| a.iter().copied().fold(f64::NEG_INFINITY, f64::max).ceil();
    let (x0, y0) = (lo(xs), lo(ys));
    let side = |lo: f64, hi: f64| (hi - lo).clamp(0.0, f64::from(u32::MAX - 1)) as u32 + 1;
    (x0, y0, side(x0, hi(xs)), side(y0, hi(ys)))
}

/// TWO-PASS's first pass (module doc's Angle): the `w` x `h` level turned by
/// (c, s) into its bounding raster ([`turned_box`]), raster texel q reading
/// the level at R(t) q. Returns the raster, its width and height, and the
/// lattice the sampler cuts the plane with.
fn turned<const N: usize>(
    level: &[[f32; N]],
    w: u32,
    h: u32,
    scale: (f64, f64),
    (c, s): (f64, f64),
) -> (Vec<[f32; N]>, u32, u32, Lattice) {
    let (x0, y0, tw, th) = turned_box(c, s, w, h);
    let mut out = Vec::with_capacity(tw as usize * th as usize);
    for j in 0..th {
        for i in 0..tw {
            let (qx, qy) = (x0 + f64::from(i), y0 + f64::from(j));
            let (u, v) = (c * qx - s * qy, s * qx + c * qy);
            out.push(clamped_bilinear(level, w, h, u, v).map(|x| x as f32));
        }
    }
    let (wf, hf) = (f64::from(w), f64::from(h));
    let v1 = (c * wf * scale.0, -s * wf * scale.0);
    let v2 = (s * hf * scale.1, c * hf * scale.1);
    let lattice = Lattice {
        cos: c,
        sin: s,
        v1,
        v2,
        det: v1.0 * v2.1 - v1.1 * v2.0,
        raster_origin: (x0, y0),
    };
    (out, tw, th, lattice)
}

/// The PYRAMID level Scale `scale` reads of a `width` x `height`
/// premultiplied raster (module doc): `mip_level(scale)` halvings, then s' =
/// scale · w' / level w per axis, w' the side doubled once for every halving
/// of an odd side. At a non-zero `angle` the returned level is that pyramid
/// level turned into its bounding raster (pass 1, [`turned`]), with its
/// [`Lattice`] in `rotation`. The one pyramid both depths' levels go through.
pub fn level_of<const N: usize>(
    mut data: Vec<[f32; N]>,
    width: u32,
    height: u32,
    scale: f64,
    angle: f64,
) -> LevelOf<N> {
    let (w0, h0) = (width.max(1), height.max(1));
    data.resize(w0 as usize * h0 as usize, [0f32; N]);
    let (mut w, mut h) = (w0, h0);
    // The tile period the level spans, per axis, in source texels.
    let (mut pw, mut ph) = (f64::from(w0), f64::from(h0));
    for _ in 0..mip_level(scale) {
        if !w.is_multiple_of(2) {
            pw *= 2.0;
        }
        if !h.is_multiple_of(2) {
            ph *= 2.0;
        }
        let (a, aw, ah) = halve_axis(&data, w, h, true);
        let (b, bw, bh) = halve_axis(&a, aw, ah, false);
        data = b;
        w = bw;
        h = bh;
    }
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let scale = (s * pw / f64::from(w), s * ph / f64::from(h));
    let rotation = match rotation_of(angle) {
        None => None,
        Some(cs) => {
            let (raster, tw, th, lattice) = turned(&data, w, h, scale, cs);
            data = raster;
            w = tw;
            h = th;
            Some(lattice)
        }
    };
    LevelOf {
        width: w,
        height: h,
        premultiplied: data.into(),
        scale,
        rotation,
        extended: false,
    }
}

/// The RGBA8 raster's PYRAMID level ([`tile_level`]'s) with each texel's
/// colour passed through `texel` first, alpha kept, BEFORE the pyramid
/// (module doc's Depths and CMYK: a Lab layer's texels become Lab codes), so
/// the halvings and the turn box the mapped values. It never reads the
/// tile's samples: the identity `texel` is [`tile_level`] byte for byte on a
/// tile without them.
pub fn tile_level_mapped(
    tile: &PatternTile,
    scale: f64,
    angle: f64,
    texel: &mut dyn FnMut([u8; 3]) -> [u8; 3],
) -> TileLevel {
    let (w0, h0) = (tile.width.max(1), tile.height.max(1));
    let count = w0 as usize * h0 as usize;
    let data: Vec<[f32; 4]> = (0..count)
        .map(|i| {
            let px = tile.rgba.get(i * 4..i * 4 + 4).unwrap_or(&[0, 0, 0, 0]);
            let rgb = texel([px[0], px[1], px[2]]);
            let a = f32::from(px[3]) / 255.0;
            [
                f32::from(rgb[0]) / 255.0 * a,
                f32::from(rgb[1]) / 255.0 * a,
                f32::from(rgb[2]) / 255.0 * a,
                a,
            ]
        })
        .collect();
    level_of(data, w0, h0, scale, angle)
}

/// The ink PYRAMID level of a `width` x `height` tile already converted to
/// premultiplied unit C, M, Y, K, A (row 0 at the top; module doc's CMYK):
/// the same halvings, s' and rotation as [`tile_level`].
pub fn ink_level(
    premultiplied: Vec<[f32; 5]>,
    width: u32,
    height: u32,
    scale: f64,
    angle: f64,
) -> InkLevel {
    level_of(premultiplied, width, height, scale, angle)
}

/// `tile`'s ink sampler at `origin` (module doc's CMYK): each texel's ink
/// from `texel_ink` (unit C, M, Y, K), premultiplied by its alpha into the
/// ink PYRAMID level [`ink_level`] at `scale` and `angle`. `texel_ink` is
/// handed the texel's own ink (`Some`, unit C, M, Y, K) for a tile whose
/// samples are `cmyk16` — the caller reads it verbatim — and
/// `None` for any other, beside the texel's sRGB colour, which it converts;
/// a `cmyk16` texel's alpha is its own sample. The one implementation a CMYK
/// Pattern Overlay or Pattern stroke (`cmyk_style::effect_inks`) and a CMYK
/// pattern fill layer (`cmyk_artwork_render`) share; its bytes are
/// [`ink_scratch_bytes`].
pub fn ink_sampler(
    tile: &PatternTile,
    scale: f64,
    angle: f64,
    origin: (f64, f64),
    texel_ink: &mut dyn FnMut(Option<[f32; 4]>, [u8; 3]) -> [f32; 4],
) -> InkSampler {
    let native = tile
        .samples
        .as_deref()
        .filter(|s| s.len() == tile.rgba.len() / 4 * 5);
    let texels = tile
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .map(|(i, px)| {
            let rgb = [px[0], px[1], px[2]];
            let (ink, a) = match native.and_then(|s| s.ink(i)) {
                Some((own, a)) => (texel_ink(Some(own), rgb), a),
                None => (texel_ink(None, rgb), f32::from(px[3]) / 255.0),
            };
            [ink[0] * a, ink[1] * a, ink[2] * a, ink[3] * a, a]
        })
        .collect();
    InkSampler {
        level: Arc::new(ink_level(texels, tile.width, tile.height, scale, angle)),
        origin,
    }
}
