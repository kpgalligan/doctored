//! The Rust kernel `blood/icc_transform.blood` replaced, kept as its oracle: the core's own code as it stood: its matrix arithmetic.

const MIN_DET: f64 = 1e-9;

/// Inverts a matrix given by its COLUMNS, returning ROWS of the inverse.
/// `None` for a determinant too small to trust.
pub fn invert(cols: [[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    // m[row][col]; cols[c] is column c.
    let m = |r: usize, c: usize| cols[c][r];
    let det = m(0, 0) * (m(1, 1) * m(2, 2) - m(1, 2) * m(2, 1))
        - m(0, 1) * (m(1, 0) * m(2, 2) - m(1, 2) * m(2, 0))
        + m(0, 2) * (m(1, 0) * m(2, 1) - m(1, 1) * m(2, 0));
    if !det.is_finite() || det.abs() < MIN_DET {
        return None;
    }
    let cof = |r: usize, c: usize| {
        let (r0, r1) = ((r + 1) % 3, (r + 2) % 3);
        let (c0, c1) = ((c + 1) % 3, (c + 2) % 3);
        m(r0, c0) * m(r1, c1) - m(r0, c1) * m(r1, c0)
    };
    let mut inv = [[0.0f64; 3]; 3];
    for (r, row) in inv.iter_mut().enumerate() {
        for (c, entry) in row.iter_mut().enumerate() {
            // inv[r][c] = cofactor(c, r) / det (adjugate = transposed
            // cofactor matrix).
            *entry = cof(c, r) / det;
        }
    }
    Some(inv)
}

/// `MatrixTrc::linear_to_pcs`, the profile's columns given.
pub fn linear_to_pcs(to_pcs: &[[f64; 3]; 3], rgb: [f64; 3]) -> [f64; 3] {
    let mut xyz = [0.0f64; 3];
    for (c, column) in to_pcs.iter().enumerate() {
        for (slot, entry) in xyz.iter_mut().zip(column) {
            *slot += entry * rgb[c];
        }
    }
    xyz
}
