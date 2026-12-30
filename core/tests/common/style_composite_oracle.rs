//! The premultiplied mix `blood/style_composite.blood` replaced, kept as its oracle: the core's own code as it stood.

pub fn mix_premultiplied_planes<const N: usize>(
    backdrop: [f32; N],
    packaged: [f32; N],
    t: f32,
    clamp: bool,
) -> [f32; N] {
    let a = N - 1;
    let (ba, pa) = (backdrop[a], packaged[a]);
    let alpha = ba + (pa - ba) * t;
    if alpha <= 0.0 {
        return [0.0; N];
    }
    let mut out = [0.0f32; N];
    for c in 0..a {
        let b = backdrop[c] * ba;
        let p = packaged[c] * pa;
        let v = (b + (p - b) * t) / alpha;
        out[c] = if clamp { v.clamp(0.0, 1.0) } else { v };
    }
    out[a] = alpha.min(1.0);
    out
}
