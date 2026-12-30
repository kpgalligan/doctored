//! The Rust kernel `blood/reference_point.blood` replaced, kept as its oracle: the core's own code as it stood, but for its one rule's name.

pub fn rotate_canvas_map(matrix: [f64; 6], before: (u32, u32)) -> [f64; 6] {
    let [a, b, c, d, tx, ty] = matrix;
    let (w, h) = (f64::from(before.0), f64::from(before.1));
    let fx = (a * w / 2.0 + c * h / 2.0 + tx) - (w * a.abs() + h * b.abs()) / 2.0;
    let fy = (b * w / 2.0 + d * h / 2.0 + ty) - (w * b.abs() + h * a.abs()) / 2.0;
    [a, b, c, d, tx + fy, ty + fx]
}

pub fn mapped(point: (i32, i32), matrix: [f64; 6]) -> Option<(i32, i32)> {
    let (x, y) = (f64::from(point.0), f64::from(point.1));
    let mx = matrix[0] * x + matrix[2] * y + matrix[4];
    let my = matrix[1] * x + matrix[3] * y + matrix[5];
    (mx.is_finite() && my.is_finite()).then(|| (saturated(mx.round()), saturated(my.round())))
}

pub fn mapped_anchor(
    anchor: [i32; 2],
    matrix: [f64; 6],
    before_offset: (i32, i32),
    after_offset: (i32, i32),
) -> Option<[i32; 2]> {
    let followed = (
        difference(before_offset.0, anchor[0]),
        difference(before_offset.1, anchor[1]),
    );
    let moved = mapped(followed, matrix)?;
    Some([
        difference(after_offset.0, moved.0),
        difference(after_offset.1, moved.1),
    ])
}

fn saturated(v: f64) -> i32 {
    v.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

fn difference(a: i32, b: i32) -> i32 {
    (i64::from(a) - i64::from(b)).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}
