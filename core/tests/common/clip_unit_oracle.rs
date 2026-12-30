//! The Rust kernel `blood/clip_unit.blood` replaced, kept as its oracle: the core's own code as it
//! stood.

/// One step of the rule (module doc).
#[derive(Clone, Copy)]
pub enum ClipStep {
    Open,
    Settle,
    Close,
}

/// `f` = the unit's footprint (base alpha × mask, no Fill or Blend If weight).
/// Open: a → min(a / f, 1), 0 where f ≤ 0 · Settle: r → r.clamp(0, 1), 0
/// where f ≤ 0 · Close: r → f · r.
pub fn clip_alpha(alpha: f32, footprint: f32, step: ClipStep) -> f32 {
    match step {
        ClipStep::Open if footprint <= 0.0 => 0.0,
        ClipStep::Open => (alpha / footprint).min(1.0),
        ClipStep::Settle if footprint <= 0.0 => 0.0,
        ClipStep::Settle => alpha.clamp(0.0, 1.0),
        ClipStep::Close => footprint.max(0.0) * alpha,
    }
}

/// CL3 (module doc): `(fill_in, fill_out)`, the Fill the base's pixels enter
/// the unit with and the Fill the finished unit lands with. `opened` = the
/// unit has a visible member over a pixel base, never over an adjustment's
/// frame (or, routed, its grouped interiors moved in): `(1, fill)`; else
/// `(fill, 1)`. `fill` is the value the composite already
/// reads (`opacity_byte::composite`), so a direct landing weighs
/// `joint(fill_out, opacity)` and a routed one `q = fill_out · min(1, U.a /
/// s)`.
pub fn unit_fill(fill: f32, opened: bool) -> (f32, f32) {
    if opened {
        (1.0, fill)
    } else {
        (fill, 1.0)
    }
}

/// [`clip_alpha`] on the last channel of each straight pixel (`[f32; 4]`
/// RGB, `[f32; 5]` ink), `footprint` per pixel in the same order.
pub fn clip_pass<const N: usize>(buf: &mut [[f32; N]], footprint: &[f32], step: ClipStep) {
    for (px, &f) in buf.iter_mut().zip(footprint) {
        px[N - 1] = clip_alpha(px[N - 1], f, step);
    }
}
