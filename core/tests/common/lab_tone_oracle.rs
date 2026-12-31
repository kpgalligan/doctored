//! The Rust kernel `blood/lab_tone.blood` replaced, kept as its oracle: the core's own code as it stood.

/// How a prepared adjustment acts on L\*a\*b\* codes (module doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabForm {
    /// The kernel on `[L, L, L]`; its first output is L\*, a\* and b\* kept.
    Lightness,
    /// The kernel on `[L, a, b]`.
    Channels,
    /// The kernel's level on `[L, L, L]`; a\* = b\* = 0.
    Threshold,
    /// L\* by the kernel on `[L, L, L]`, a\* and b\* by the channel stages
    /// on `[L, a, b]` ([`split`]).
    Split,
    /// L\* by the kernel on `[L, L, L]`, a\* and b\* scaled about 0
    /// ([`chroma`]).
    Chroma,
    /// L\* kept, a\* = b\* = 0.
    Desaturate,
    /// The kernel on the sample's colour in the op's space: ProPhoto RGB,
    /// or sRGB for Color Lookup and Gradient Map ([`color`]).
    Color,
}

/// a\* = b\* = 0 as a unit sample (0x8080 / 65535; `lab_document`'s
/// encoding).
pub const NEUTRAL: f32 = 32896.0 / 65535.0;

/// `kernel` applied to the unit L\*a\*b\* sample `lab` by `form`'s rule:
/// Lightness `[k([L,L,L])[0], a, b]`; Channels `k([L,a,b])`; Threshold
/// `[k([L,L,L])[0], NEUTRAL, NEUTRAL]`. The phase 2c forms have their own
/// functions; here Split and Chroma act as Lightness, Desaturate as
/// [`chroma`] at scale 0 and Color as Channels (the caller dispatches them).
pub fn apply(form: LabForm, lab: [f32; 3], kernel: &dyn Fn([f32; 3]) -> [f32; 3]) -> [f32; 3] {
    let [l, a, b] = lab;
    match form {
        LabForm::Lightness | LabForm::Split | LabForm::Chroma => [kernel([l, l, l])[0], a, b],
        LabForm::Channels | LabForm::Color => kernel(lab),
        LabForm::Threshold => [kernel([l, l, l])[0], NEUTRAL, NEUTRAL],
        LabForm::Desaturate => [l, NEUTRAL, NEUTRAL],
    }
}

/// Split: `[k([L,L,L])[0], c([L,a,b])[1], c([L,a,b])[2]]`, `c` the kernel of
/// the channel stages only (module doc).
pub fn split(
    lab: [f32; 3],
    kernel: &dyn Fn([f32; 3]) -> [f32; 3],
    channels: &dyn Fn([f32; 3]) -> [f32; 3],
) -> [f32; 3] {
    let l = lab[0];
    let c = channels(lab);
    [kernel([l, l, l])[0], c[1], c[2]]
}

/// Chroma: `[k([L,L,L])[0], clamp01(NEUTRAL + scale·(a − NEUTRAL)), same for
/// b]` — a\* and b\* about 0, the colour's own saturation (module doc).
pub fn chroma(lab: [f32; 3], kernel: &dyn Fn([f32; 3]) -> [f32; 3], scale: f32) -> [f32; 3] {
    let [l, a, b] = lab;
    let about = |v: f32| (NEUTRAL + scale * (v - NEUTRAL)).clamp(0.0, 1.0);
    [kernel([l, l, l])[0], about(a), about(b)]
}

/// Color: `rgb = clamp01(to_rgb(lab))`, `out = kernel(rgb)`; `lab` itself
/// when `out == rgb` bit for bit (a sample the op leaves alone keeps its
/// codes, out of sRGB too), else `clamp01(to_lab(out))`.
pub fn color(
    lab: [f32; 3],
    to_rgb: &dyn Fn([f32; 3]) -> [f32; 3],
    kernel: &dyn Fn([f32; 3]) -> [f32; 3],
    to_lab: &dyn Fn([f32; 3]) -> [f32; 3],
) -> [f32; 3] {
    let rgb = to_rgb(lab).map(|v| v.clamp(0.0, 1.0));
    let out = kernel(rgb);
    if out
        .iter()
        .zip(&rgb)
        .all(|(o, r)| o.to_bits() == r.to_bits())
    {
        return lab;
    }
    to_lab(out).map(|v| v.clamp(0.0, 1.0))
}
