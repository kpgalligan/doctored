//! Interpolation of one Lensfun lens's calibration rows (v1-lensfun), split
//! from `lens_db` for size. Lensfun documents only that values are
//! interpolated; these are our rules: distortion and TCA are linear in focal
//! length between the bracketing rows when both use the same model, else the
//! nearer row; outside the calibrated range the nearest end. `pa` vignetting
//! is, at each bracketing focal length, an inverse-distance (power 2)
//! weighting over `(1/N, 1/d)` (an exact hit takes that row), then linear in
//! focal length.
//!
//! The rules are run in Blood (`blood/lens_interp.blood`).
use crate::blood;

/// One distortion or TCA row at its focal length, as the profile JSON's
/// model object.
#[derive(Clone)]
pub(crate) struct Row {
    pub(crate) focal: f64,
    pub(crate) model: &'static str,
    pub(crate) keys: &'static [&'static str],
    pub(crate) terms: Vec<f64>,
}

/// The most terms a row has (`TERMS` in `blood/lens_interp.blood`).
const TERMS: usize = 6;

/// Where an answer comes from: row `lower` as it is, or with `mixed` its terms moved toward `upper`'s.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Between {
    lower: usize,
    upper: usize,
    t: f64,
    mixed: u64,
}

/// Distortion or TCA at `focal` (this module's doc): linear between the bracketing
/// rows of one model, else the nearer row; the nearest end outside the range.
pub(crate) fn interpolate_rows(rows: &[Row], focal: f64) -> Option<Row> {
    let focals: Vec<f64> = rows.iter().map(|r| r.focal).collect();
    // Two rows have one model when the first of that model is the same row.
    let models: Vec<u32> = rows
        .iter()
        .map(|r| {
            rows.iter()
                .position(|first| first.model == r.model)
                .unwrap_or(0) as u32
        })
        .collect();
    let terms: Vec<[f64; TERMS]> = rows
        .iter()
        .map(|r| std::array::from_fn(|k| r.terms.get(k).copied().unwrap_or(0.0)))
        .collect();
    let (mut between, mut mixed, mut found) = (Between::default(), [0.0; TERMS], false);
    blood::lens_rows_at(
        &focals,
        &models,
        &terms,
        focal,
        &mut between,
        &mut mixed,
        &mut found,
    );
    if !found {
        return None;
    }
    let row = rows[between.lower].clone();
    Some(if between.mixed == 0 {
        row
    } else {
        Row {
            focal,
            terms: mixed[..row.terms.len()].to_vec(),
            ..row
        }
    })
}

/// `pa` at `focal`, f-number `n` and distance `d` (this module's doc).
pub(crate) fn pa_at(rows: &[[f64; 6]], focal: f64, n: f64, d: f64) -> Option<[f64; 3]> {
    let (mut out, mut found) = ([0.0; 3], false);
    blood::lens_pa_at(rows, focal, n, d, &mut out, &mut found);
    found.then_some(out)
}
