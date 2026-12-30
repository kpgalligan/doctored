//! The Rust kernel `blood/plane_swatch.blood` replaced, kept as its oracle: the core's own code as it stood.

const LUM100: [u32; 3] = [30, 59, 11];

pub fn plane_ink_u8(swatch: [u8; 3]) -> u8 {
    let [r, g, b] = swatch.map(u32::from);
    ((LUM100[0] * r + LUM100[1] * g + LUM100[2] * b + 50) / 100) as u8
}

pub fn plane_ink_u16(rgb: [f64; 3]) -> u16 {
    let value = f64::from(plane_fill_value(rgb.map(|c| c as f32)));
    (value.clamp(0.0, 1.0) * 65535.0).round() as u16
}

pub fn color_plane_hole(swatch: [u8; 3]) -> f32 {
    f32::from(plane_ink_u8(swatch)) / 255.0
}

pub fn plane_fill_value(rgb: [f32; 3]) -> f32 {
    crate::blend_oracle::lum(rgb)
}
