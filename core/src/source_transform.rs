//! Accumulated canvas mapping of an immutable retained image master. Affine
//! bindings preserve their original six-number native and JSON representation;
//! projective bindings use a normalized row-major homography.
//!
//! accumulated affine or projective maps always sample original retained masters, while masks ride
//! the incremental canvas map once. Whole-document geometry preserves bindings at both depths.
//! `source_info` returns `transform_kind`, with `transform:null` and `projective_transform` for
//! projective bindings. Missing linked files are never read during reopen.
//!
//! A map's canvas box and one map after another are Blood's (`blood/source_transform.blood`).

use crate::blood;
use crate::blood_host::refusable;
use crate::doc_perspective::Homography;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SourceTransform {
    Affine([f64; 6]),
    Projective([f64; 9]),
}

impl SourceTransform {
    pub(crate) fn matrix(self) -> [f64; 9] {
        match self {
            Self::Affine([a, b, c, d, tx, ty]) => [a, c, tx, b, d, ty, 0., 0., 1.],
            Self::Projective(matrix) => matrix,
        }
    }

    /// The kind's own numbers, whose count Blood tells it by (`source_transform.of`).
    pub(crate) fn numbers(&self) -> &[f64] {
        match self {
            Self::Affine(matrix) => matrix,
            Self::Projective(matrix) => matrix,
        }
    }

    pub(crate) fn inverse(self) -> Result<[f64; 9], String> {
        let matrix = self.matrix();
        Homography(matrix)
            .visible_inverse()
            .filter(|_| {
                Homography(matrix).determinant().abs() >= crate::doc_transform::MIN_DETERMINANT
            })
            .ok_or_else(|| "source transform is nonfinite or singular".into())
    }
}

pub(crate) fn bounds(
    dim: (u32, u32),
    transform: SourceTransform,
) -> Result<(i32, i32, u32, u32), String> {
    let (mut place, mut size) = ([0; 2], [0; 2]);
    let ((width, height), matrix) = (dim, transform.numbers());
    refusable(|refusal| {
        blood::source_bounds(width, height, matrix, &mut place, &mut size, refusal)
    })?;
    Ok((place[0], place[1], size[0], size[1]))
}

pub(crate) fn compose(
    after: SourceTransform,
    before: SourceTransform,
) -> Result<SourceTransform, String> {
    let (mut out, mut projective) = ([0.; 9], false);
    let (after, before) = (after.numbers(), before.numbers());
    refusable(|refusal| blood::source_compose(after, before, &mut out, &mut projective, refusal))?;
    Ok(match out {
        matrix if projective => SourceTransform::Projective(matrix),
        [a, b, c, d, tx, ty, ..] => SourceTransform::Affine([a, b, c, d, tx, ty]),
    })
}

pub(crate) fn translated(
    transform: SourceTransform,
    dx: f64,
    dy: f64,
) -> Result<SourceTransform, String> {
    compose(SourceTransform::Affine([1., 0., 0., 1., dx, dy]), transform)
}
