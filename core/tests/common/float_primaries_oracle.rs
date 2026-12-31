//! The Rust kernel `blood/float_primaries.blood` replaced, kept as its oracle: the core's own code as it stood, a profile's model as its columns.

use crate::adjust_white_balance_oracle::{bradford, mat_mul, mat_vec};
/// `exr_float::Chromaticities`.
pub type Chromaticities = [[f32; 2]; 4];
use crate::icc_transform_oracle::{invert, linear_to_pcs};

/// ITU-R BT.709 / sRGB primaries with D65: red, green, blue, white.
pub const REC709: Chromaticities = [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06], [0.3127, 0.3290]];

/// Display P3 (SMPTE EG 432-1 primaries, D65 white).
pub const DISPLAY_P3: Chromaticities = [
    [0.680, 0.320],
    [0.265, 0.690],
    [0.150, 0.060],
    [0.3127, 0.3290],
];

/// ITU-R BT.2020 / BT.2100 primaries with D65.
pub const BT2020: Chromaticities = [
    [0.708, 0.292],
    [0.170, 0.797],
    [0.131, 0.046],
    [0.3127, 0.3290],
];

/// How far apart two xy coordinates may be and still name the same space
/// (module doc).
pub const MATCH_TOLERANCE: f32 = 0.002;

/// True when every coordinate of `a` is within [`MATCH_TOLERANCE`] of `b`'s.
/// A non-finite coordinate matches nothing.
pub fn matches(a: &Chromaticities, b: &Chromaticities) -> bool {
    a.iter()
        .flatten()
        .zip(b.iter().flatten())
        .all(|(x, y)| (x - y).abs() <= MATCH_TOLERANCE)
}

/// `XYZ` as its xy chromaticity; a black or non-finite triple is (0, 0).
fn xy_of(xyz: [f64; 3]) -> [f32; 2] {
    let sum = xyz[0] + xyz[1] + xyz[2];
    if !sum.is_finite() || sum.abs() < 1e-12 {
        return [0.0, 0.0];
    }
    [(xyz[0] / sum) as f32, (xyz[1] / sum) as f32]
}

/// The NATIVE primaries and white of a matrix profile: its D50-adapted
/// columns through the inverse of `native_to_d50`
/// (`adjust_white_balance::native_adaptation` of the profile's `chad` and
/// media white). An adaptation that cannot be inverted is treated as the
/// identity, which states the D50-adapted primaries.
pub fn of_model(to_pcs: &[[f64; 3]; 3], native_to_d50: [[f64; 3]; 3]) -> Chromaticities {
    let unit = |c: usize| std::array::from_fn::<f64, 3, _>(|k| f64::from(u8::from(k == c)));
    // `invert` takes COLUMNS and returns ROWS of the inverse.
    let columns: [[f64; 3]; 3] =
        std::array::from_fn(|c| std::array::from_fn(|i| native_to_d50[i][c]));
    let back = invert(columns).unwrap_or([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    let native = |rgb: [f64; 3]| xy_of(mat_vec(back, linear_to_pcs(to_pcs, rgb)));
    [
        native(unit(0)),
        native(unit(1)),
        native(unit(2)),
        native([1.0; 3]),
    ]
}

/// An xy pair at Y = 1; `None` for a non-finite pair or `y = 0`.
fn xyz_of(xy: [f32; 2]) -> Option<[f64; 3]> {
    let (x, y) = (f64::from(xy[0]), f64::from(xy[1]));
    if !x.is_finite() || !y.is_finite() || y.abs() < 1e-9 {
        return None;
    }
    Some([x / y, 1.0, (1.0 - x - y) / y])
}

/// The linear RGB → XYZ matrix of a set of primaries, row-major, and its
/// white as XYZ. `None` when the primaries are not a basis. A PNG's `cHRM`
/// reaches its profile through it too (`png_declared`).
pub fn rgb_to_xyz(c: &Chromaticities) -> Option<([[f64; 3]; 3], [f64; 3])> {
    let primaries = [xyz_of(c[0])?, xyz_of(c[1])?, xyz_of(c[2])?];
    let white = xyz_of(c[3])?;
    // `primaries[k]` is COLUMN k, which is what `invert` takes.
    let scale = mat_vec(invert(primaries)?, white);
    if scale.iter().any(|s| !s.is_finite()) {
        return None;
    }
    let m = std::array::from_fn(|i| std::array::from_fn(|k| primaries[k][i] * scale[k]));
    Some((m, white))
}

/// The matrix that takes linear RGB in `from`'s primaries to linear RGB in
/// `to`'s primaries, row-major (module doc, "The conversion", with `to` in
/// place of sRGB). `None` for a singular basis on either side: a zero `y`,
/// collinear primaries or a non-finite coordinate.
pub fn conversion(from: &Chromaticities, to: &Chromaticities) -> Option<[[f64; 3]; 3]> {
    let (source, from_white) = rgb_to_xyz(from)?;
    let (target, to_white) = rgb_to_xyz(to)?;
    let to_columns: [[f64; 3]; 3] = std::array::from_fn(|c| std::array::from_fn(|i| target[i][c]));
    let back = invert(to_columns)?;
    let adapted = mat_mul(bradford(from_white, to_white), source);
    let out = mat_mul(back, adapted);
    out.iter().flatten().all(|v| v.is_finite()).then_some(out)
}

/// The luminance (Y) row of `primaries`' RGB → XYZ matrix: the weights that
/// make linear RGB's luminance, summing to 1 at the white. `None` for a
/// singular basis.
pub fn luminance_row(primaries: &Chromaticities) -> Option<[f64; 3]> {
    rgb_to_xyz(primaries).map(|(m, _)| m[1])
}
