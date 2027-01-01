//! `core/src/cmyk_jpeg.rs`' way from samples to ink as it was before `blood/cmyk_jpeg.blood`.

/// How a file stores its samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorSpace {
    Cmyk,
    Ycck,
}

/// The raw planes as ink, as `ink_samples` made them.
pub fn ink(samples: &mut [u8], space: ColorSpace, adobe: bool) {
    for px in samples.as_chunks_mut::<4>().0 {
        match space {
            ColorSpace::Ycck => {
                let [c, m, y] = ycc_to_rgb(px[0], px[1], px[2]);
                let k = 255 - px[3];
                px.copy_from_slice(&[c, m, y, k]);
            }
            _ if adobe => {
                for s in px.iter_mut() {
                    *s = 255 - *s;
                }
            }
            _ => {}
        }
    }
}

/// The JFIF YCbCr → RGB equations, rounded and clamped to 0…255. The master
/// is zune-jpeg's private `color_convert_ycbcr`, unreachable from here for a
/// YCCK file's first three planes, so the published equations are written
/// out once more.
fn ycc_to_rgb(y: u8, cb: u8, cr: u8) -> [u8; 3] {
    let (y, cb, cr) = (f64::from(y), f64::from(cb) - 128.0, f64::from(cr) - 128.0);
    let code = |v: f64| v.round().clamp(0.0, 255.0) as u8;
    [
        code(y + 1.402 * cr),
        code(y - 0.344_136 * cb - 0.714_136 * cr),
        code(y + 1.772 * cb),
    ]
}
