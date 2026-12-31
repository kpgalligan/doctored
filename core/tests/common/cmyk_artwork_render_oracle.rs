//! The Rust kernel `blood/cmyk_artwork_render.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::artwork_window_oracle::Window;
use crate::cmyk_composite_oracle::{codes, over};
use crate::cmyk_style_row_oracle::InkSampler;
use crate::job_oracle::JobContext;
use crate::style_gradient_oracle::GradientSampler;
use crate::style_shape_oracle::checked_alpha;

/// One ordered ink component, its samplers built.
pub enum Component {
    Coverage {
        ink: [f32; 5],
        window: Option<[i64; 4]>,
    },
    IntrinsicRgba8 {
        opacity: f32,
        window: Option<[i64; 4]>,
    },
    Fill {
        ink: [f32; 5],
    },
    Gradient {
        sampler: Box<GradientSampler>,
        inks: Vec<[f32; 4]>,
    },
    Pattern(InkSampler),
}

pub fn assemble_cmyk(
    width: u32,
    height: u32,
    components: &[Component],
    samples: &[u16],
    intrinsic: &[u8],
    intrinsic_ink: &mut dyn FnMut([u8; 3]) -> [f32; 4],
    job: JobContext<'_>,
) -> Result<Vec<[u16; 5]>, String> {
    let n = width as usize * height as usize;
    let windows: Vec<_> = components
        .iter()
        .map(|c| match c {
            Component::Coverage { window, .. } => Window::plane(*window, (width, height), false),
            Component::IntrinsicRgba8 { window, .. } => {
                Window::plane(*window, (width, height), true)
            }
            _ => Ok(None),
        })
        .collect::<Result<_, String>>()?;
    let mut offsets = Vec::with_capacity(components.len());
    let (mut plane, mut asset) = (0, 0);
    for (component, window) in components.iter().zip(&windows) {
        let pixels = window.map_or(0, |(w, _)| w.pixels());
        match component {
            Component::Coverage { .. } => {
                offsets.push(plane);
                plane += pixels;
            }
            Component::IntrinsicRgba8 { .. } => {
                offsets.push(asset);
                asset += pixels * 4;
            }
            _ => offsets.push(0),
        }
    }
    let mut out = Vec::with_capacity(n);
    let w = width as usize;
    let (mut px, mut py) = (0usize, 0usize);
    for i in 0..n {
        job.every(i)?;
        let mut pixel = [0.0f32; 5];
        for (index, component) in components.iter().enumerate() {
            let offset = offsets[index];
            // Outside its window a plane reads 0 (`artwork_window`).
            let at = windows[index].and_then(|(window, _)| window.at(px, py));
            match component {
                Component::Coverage { ink, .. } => {
                    let coverage = at.map_or(0, |k| samples[offset + k]);
                    let alpha = checked_alpha(ink[4], 1.0, f32::from(coverage) / 65535.0)?;
                    over(&mut pixel, [ink[0], ink[1], ink[2], ink[3]], alpha);
                }
                Component::IntrinsicRgba8 { opacity, .. } => {
                    let s = at.map_or([0; 4], |k| {
                        let at = offset + k * 4;
                        [
                            intrinsic[at],
                            intrinsic[at + 1],
                            intrinsic[at + 2],
                            intrinsic[at + 3],
                        ]
                    });
                    let alpha = checked_alpha(*opacity, 1.0, f32::from(s[3]) / 255.0)?;
                    if alpha > 0.0 {
                        over(&mut pixel, intrinsic_ink([s[0], s[1], s[2]]), alpha);
                    }
                }
                Component::Fill { ink } => {
                    let alpha = checked_alpha(ink[4], 1.0, 1.0)?;
                    over(&mut pixel, [ink[0], ink[1], ink[2], ink[3]], alpha);
                }
                Component::Gradient { sampler, inks } => {
                    let t = sampler.t(px as f32 + 0.5, py as f32 + 0.5);
                    let (cmy, opacity) =
                        sampler.color_with(t, |k| [inks[k][0], inks[k][1], inks[k][2]]);
                    let (k, _) = sampler.color_with(t, |k| [inks[k][3]; 3]);
                    let alpha = checked_alpha(opacity, 1.0, 1.0)?;
                    over(&mut pixel, [cmy[0], cmy[1], cmy[2], k[0]], alpha);
                }
                Component::Pattern(sampler) => {
                    let s = sampler.at(px as i64, py as i64);
                    let alpha = checked_alpha(s[4], 1.0, 1.0)?;
                    if alpha > 0.0 {
                        over(&mut pixel, [s[0], s[1], s[2], s[3]], alpha);
                    }
                }
            }
        }
        out.push(codes(pixel));
        px += 1;
        if px == w {
            (px, py) = (0, py + 1);
        }
    }
    Ok(out)
}
