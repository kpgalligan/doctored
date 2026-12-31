//! The Rust kernel `blood/indexed_edge.blood` replaced, kept as its oracle: the core's own code as it stood, but for its tests' seams.

use crate::blend_oracle::{blend_kind, BlendKind};
use doctored_core::blood::probe::blend::BlendMode;

use crate::indexed_palette_oracle::{nearest_entry, NearestMap, Rgb};

/// The default background colour (D), white: the colour a clear
/// pixel becomes on a document with no transparent index when the request
/// names none (module doc).
pub const BACKGROUND: Rgb = [255, 255, 255];

/// The index a pixel left clear (alpha below 128) takes (module doc): the
/// transparent index t, else E of `background`, the nearest entry, ties
/// to the lowest index. The one home of the background rule.
pub fn clear_index(palette: &[Rgb], transparent: Option<u8>, background: Rgb) -> u8 {
    match transparent {
        Some(t) => t,
        None => nearest_entry(palette, None, background),
    }
}

/// The ink a changed pixel is projected against (module doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeInk {
    /// One paint colour, document 8-bit codes: THRESH against the backdrop.
    Fixed([u8; 3]),
    /// One paint colour in a blend mode other than Normal (phase 3b, module
    /// doc): THRESH against the mode's full-strength colour over the
    /// backdrop.
    Blend([u8; 3], BlendMode),
    /// Each pixel's own colour: the nearest entry (a resample).
    Own,
    /// An erase: alpha only, the old index kept.
    Clear,
}

/// The full-strength colour of `ink` in `mode` over backdrop `s`, 8-bit
/// codes (module doc): `blend::blend_kind`'s function at unit scale, each
/// channel rounded back to a code; Dissolve's is the ink.
pub fn blend_target(s: Rgb, ink: Rgb, mode: BlendMode) -> Rgb {
    let unit = |v: [u8; 3]| v.map(|c| f32::from(c) / 255.0);
    let code = |v: f32| (f64::from(v).clamp(0.0, 1.0) * 255.0).round() as u8;
    match blend_kind(mode) {
        BlendKind::Separable(b) => {
            [0, 1, 2].map(|c| code(b(f32::from(s[c]) / 255.0, f32::from(ink[c]) / 255.0)))
        }
        BlendKind::NonSeparable(b) => b(unit(s), unit(ink)).map(code),
        BlendKind::Dissolve => ink,
    }
}

/// THRESH's k (module doc): a changed edge pixel takes E when its coverage
/// α ≥ 131/255, take1's fitted best.
pub const THRESH_K: i64 = 131;

/// Below this alpha a changed pixel is transparent (the transparent index's
/// side), as Mode ▸ Indexed Color's Transparency reads alpha
/// (`indexed_palette::prepare`).
const ALPHA_OPAQUE_FROM: u8 = 128;

/// What one re-index reads (module doc).
pub struct EdgeInput<'a> {
    pub palette: &'a [Rgb],
    pub transparent: Option<u8>,
    pub width: u32,
    pub height: u32,
    /// The plane before the op, `width·height` indices; `None` when the
    /// result has no backdrop (a resample: every pixel is changed).
    pub before: Option<&'a [u8]>,
    /// The op's ink.
    pub ink: EdgeInk,
    /// The colour a clear pixel's entry is nearest with no transparent
    /// index ([`clear_index`]).
    pub background: Rgb,
}

/// Whether a changed pixel `c` over backdrop `s` takes E (THRESH, module doc).
pub fn takes_ink(c: Rgb, s: Rgb, ink: Rgb) -> bool {
    let (mut num, mut den) = (0i64, 0i64);
    for k in 0..3 {
        let d = i64::from(ink[k]) - i64::from(s[k]);
        num += (i64::from(c[k]) - i64::from(s[k])) * d;
        den += d * d;
    }
    den == 0 || 255 * num >= THRESH_K * den
}

/// The plane after an op (module doc). `row(y, buf)` fills row `y` of the
/// op's result as straight RGBA8 (`indexed_palette::code8` of its samples).
pub fn reindex(
    input: &EdgeInput<'_>,
    mut row: impl FnMut(u32, &mut [[u8; 4]]) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    let width = input.width as usize;
    let count = width
        .checked_mul(input.height as usize)
        .ok_or("the Indexed Color plane is too large")?;
    let entries = input.palette.len();
    if let Some(before) = input.before {
        if before.len() != count {
            return Err("the Indexed Color index plane does not match the canvas".into());
        }
        if before.iter().any(|&i| usize::from(i) >= entries) {
            return Err("an Indexed Color index is outside the palette".into());
        }
    } else if input.ink == EdgeInk::Clear {
        return Err("an Indexed Color erase needs the plane from before it".into());
    }
    if input.transparent.is_some_and(|t| usize::from(t) >= entries) {
        return Err("an Indexed Color index is outside the palette".into());
    }
    // Looked up on the first pixel that ends clear (module doc).
    let mut clear = None;
    let mut map = NearestMap::new(input.palette.to_vec(), input.transparent.map(usize::from))?;
    // E of a `Fixed` or `Blend` ink, looked up once.
    let fixed = match input.ink {
        EdgeInk::Fixed(ink) | EdgeInk::Blend(ink, _) => Some(map.index(ink)),
        EdgeInk::Own | EdgeInk::Clear => None,
    };
    let mut out = Vec::new();
    out.try_reserve_exact(count)
        .map_err(|_| "the Indexed Color plane could not be allocated")?;
    let mut line = vec![[0u8; 4]; width];
    for y in 0..input.height {
        row(y, &mut line)?;
        let start = y as usize * width;
        for (x, px) in line.iter().enumerate() {
            let old = input.before.map(|before| before[start + x]);
            let backdrop = old.map(|old| {
                let s = input.palette[usize::from(old)];
                let clear = Some(old) == input.transparent;
                (old, s, clear)
            });
            if let Some((old, s, clear)) = backdrop {
                if *px == [s[0], s[1], s[2], if clear { 0 } else { 255 }] {
                    out.push(old);
                    continue;
                }
            }
            let own = [px[0], px[1], px[2]];
            let index = if px[3] < ALPHA_OPAQUE_FROM {
                *clear.get_or_insert_with(|| {
                    clear_index(input.palette, input.transparent, input.background)
                })
            } else {
                match (backdrop, input.ink) {
                    // An erase moves alpha only (`Clear` always has a
                    // backdrop: checked above).
                    (Some((old, ..)), EdgeInk::Clear) => old,
                    (Some((old, s, false)), EdgeInk::Fixed(ink)) => {
                        if takes_ink(own, s, ink) {
                            fixed.unwrap_or(old)
                        } else {
                            old
                        }
                    }
                    (Some((old, s, false)), EdgeInk::Blend(ink, mode)) => {
                        let target = blend_target(s, ink, mode);
                        if takes_ink(own, s, target) {
                            map.index(target)
                        } else {
                            old
                        }
                    }
                    (Some((_, _, false)), _) => map.index(own),
                    // A t backdrop, or none: E, before the rule.
                    _ => fixed.unwrap_or_else(|| map.index(own)),
                }
            };
            out.push(index);
        }
    }
    Ok(out)
}
