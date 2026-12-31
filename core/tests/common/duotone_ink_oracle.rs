//! The Rust kernel `blood/duotone_ink.blood` replaced, kept as its oracle: the core's own code as it stood, but for its JSON.

use crate::adjust_curves_oracle::Spline;
use crate::icc_lut_oracle::{lab_to_xyz, xyz_to_lab};

/// The Duotone Curve dialog's 13 inputs, in percent.
pub const CURVE_INPUTS: [f64; 13] = [
    0.0, 5.0, 10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 95.0, 100.0,
];

/// Quadtone's four inks.
pub const MAX_INKS: usize = 4;

/// The longest ink name, in characters.
pub const MAX_NAME_CHARS: usize = 64;

/// One ink (module doc).
#[derive(Clone, Debug, PartialEq)]
pub struct DuotoneInk {
    pub name: String,
    /// D50 CIE Lab.
    pub lab: [f64; 3],
    /// Output percent per [`CURVE_INPUTS`] slot; `None` is blank.
    pub curve: [Option<f64>; 13],
}

/// The description (module doc): its inks and one overprint slot per
/// [`overprint_subsets`] entry, in that order.
#[derive(Clone, Debug)]
pub struct DuotoneInks {
    inks: Vec<DuotoneInk>,
    overprints: Vec<Option<[f64; 3]>>,
    /// `P_S` per subset mask, derived once from the two above.
    pub primaries: Vec<[f64; 3]>,
}

impl PartialEq for DuotoneInks {
    fn eq(&self, other: &Self) -> bool {
        self.inks == other.inks && self.overprints == other.overprints
    }
}

/// Every combination of two or more of `n` inks (0-based indices), by size
/// and then lexicographic: `1+2`; `1+2, 1+3, 2+3, 1+2+3`; …
pub fn overprint_subsets(n: usize) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    for size in 2..=n {
        let mut pick: Vec<usize> = (0..size).collect();
        loop {
            out.push(pick.clone());
            // The next combination in lexicographic order, if any.
            let Some(at) = (0..size).rev().find(|&i| pick[i] < n - size + i) else {
                break;
            };
            pick[at] += 1;
            for i in at + 1..size {
                pick[i] = pick[i - 1] + 1;
            }
        }
    }
    out
}

/// A combination's key, its 1-based ink numbers joined by `+`.
fn subset_key(subset: &[usize]) -> String {
    subset
        .iter()
        .map(|i| (i + 1).to_string())
        .collect::<Vec<_>>()
        .join("+")
}

pub fn lab_in_range(lab: [f64; 3]) -> bool {
    lab.iter().all(|v| v.is_finite())
        && (0.0..=100.0).contains(&lab[0])
        && (-128.0..=127.0).contains(&lab[1])
        && (-128.0..=127.0).contains(&lab[2])
}

/// The range sentence of a Lab field.
pub fn lab_sentence(what: &str) -> String {
    format!("{what} must be [L, a, b] with L from 0 to 100 and a and b from -128 to 127")
}

impl DuotoneInk {
    /// Checks one ink (`number` 1-based, for the sentences).
    fn check(&self, number: usize) -> Result<(), String> {
        let chars = self.name.chars().count();
        if chars == 0 || chars > MAX_NAME_CHARS {
            return Err(format!(
                "ink {number}'s name must be 1 to {MAX_NAME_CHARS} characters"
            ));
        }
        if !lab_in_range(self.lab) {
            return Err(lab_sentence(&format!("ink {number}'s lab")));
        }
        if self
            .curve
            .iter()
            .flatten()
            .any(|v| !v.is_finite() || !(0.0..=100.0).contains(v))
        {
            return Err(curve_sentence(number));
        }
        if self.curve[0].is_none() || self.curve[12].is_none() {
            return Err(format!(
                "ink {number}'s curve must set its 0 % and 100 % slots"
            ));
        }
        Ok(())
    }

    /// The coverage spline through the set slots (module doc).
    pub fn spline(&self) -> Spline {
        let points: Vec<(f64, f64)> = CURVE_INPUTS
            .iter()
            .zip(&self.curve)
            .filter_map(|(&x, y)| y.map(|y| (2.55 * x, 2.55 * y)))
            .collect();
        Spline::new(&points)
    }
}

fn curve_sentence(number: usize) -> String {
    format!(
        "ink {number}'s curve must be 13 numbers from 0 to 100 or null, for the inputs 0, 5, 10, 20, 30, 40, 50, 60, 70, 80, 90, 95 and 100 %"
    )
}

impl DuotoneInks {
    /// A checked description: 1 to [`MAX_INKS`] inks, each checked, and one
    /// overprint slot per combination, each blank or a Lab in range.
    pub fn new(inks: Vec<DuotoneInk>, overprints: Vec<Option<[f64; 3]>>) -> Result<Self, String> {
        if inks.is_empty() || inks.len() > MAX_INKS {
            return Err(format!(
                "A Duotone holds 1 to {MAX_INKS} inks (Monotone, Duotone, Tritone or Quadtone), not {}.",
                inks.len()
            ));
        }
        for (i, ink) in inks.iter().enumerate() {
            ink.check(i + 1)?;
        }
        let subsets = overprint_subsets(inks.len());
        if overprints.len() != subsets.len() {
            return Err(format!(
                "{} inks take {} overprint colours, not {}",
                inks.len(),
                subsets.len(),
                overprints.len()
            ));
        }
        for (subset, lab) in subsets.iter().zip(&overprints) {
            if lab.is_some_and(|lab| !lab_in_range(lab)) {
                return Err(lab_sentence(&format!("overprint {}", subset_key(subset))));
            }
        }
        let mut out = Self {
            inks,
            overprints,
            primaries: Vec::new(),
        };
        out.primaries = out.primaries();
        Ok(out)
    }

    /// Each combination's effective colour as Lab, in [`overprint_subsets`]
    /// order: the authored overprint, else the default product's.
    pub fn overprint_colours(&self) -> Vec<[f64; 3]> {
        overprint_subsets(self.inks.len())
            .iter()
            .zip(&self.overprints)
            .map(|(subset, lab)| {
                lab.unwrap_or_else(|| {
                    let mask: usize = subset.iter().map(|i| 1 << i).sum();
                    xyz_to_lab(self.primaries[mask])
                })
            })
            .collect()
    }

    pub fn inks(&self) -> &[DuotoneInk] {
        &self.inks
    }

    /// One slot per [`overprint_subsets`] entry; `None` is the default.
    pub fn overprints(&self) -> &[Option<[f64; 3]>] {
        &self.overprints
    }

    /// Each ink's coverage spline, in ink order.
    pub fn coverages(&self) -> Vec<Spline> {
        self.inks.iter().map(DuotoneInk::spline).collect()
    }

    /// `P_S` in PCS XYZ for every subset mask (bit `i` = ink `i`): the
    /// paper, the inks, the authored overprints or their default product
    /// (module doc).
    fn primaries(&self) -> Vec<[f64; 3]> {
        let n = self.inks.len();
        let paper = lab_to_xyz([100.0, 0.0, 0.0]);
        let inks: Vec<[f64; 3]> = self.inks.iter().map(|ink| lab_to_xyz(ink.lab)).collect();
        let mut out = vec![paper; 1 << n];
        for (mask, slot) in out.iter_mut().enumerate().skip(1) {
            // The default: W ⊙ Πᵢ (Pᵢ ⊘ W), a single ink's colour itself.
            *slot = std::array::from_fn(|c| {
                (0..n)
                    .filter(|i| mask & (1 << i) != 0)
                    .fold(paper[c], |acc, i| acc * inks[i][c] / paper[c])
            });
        }
        for (subset, lab) in overprint_subsets(n).iter().zip(&self.overprints) {
            if let Some(lab) = lab {
                let mask: usize = subset.iter().map(|i| 1 << i).sum();
                out[mask] = lab_to_xyz(*lab);
            }
        }
        out
    }

    /// The colour of ink `k` (0…1) in PCS XYZ (D50): the module doc's
    /// Neugebauer sum, `splines` [`Self::coverages`], `decode` the Gray tone
    /// curve (a unit code to its relative luminance).
    pub fn mix_xyz(&self, splines: &[Spline], k: f64, decode: &dyn Fn(f64) -> f64) -> [f64; 3] {
        let coverage: Vec<f64> = splines
            .iter()
            .map(|spline| {
                let c = (spline.value(255.0 * k.clamp(0.0, 1.0)) / 255.0).clamp(0.0, 1.0);
                (1.0 - decode(1.0 - c)).clamp(0.0, 1.0)
            })
            .collect();
        let mut xyz = [0.0; 3];
        for (mask, primary) in self.primaries.iter().enumerate() {
            let weight: f64 = coverage
                .iter()
                .enumerate()
                .map(|(i, &c)| if mask & (1 << i) != 0 { c } else { 1.0 - c })
                .product();
            for (slot, p) in xyz.iter_mut().zip(primary) {
                *slot += weight * p;
            }
        }
        xyz
    }
}
