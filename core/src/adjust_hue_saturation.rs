//! Hue/Saturation at 8 and 16 bits as measured against Photoshop 26.10.0,
//! and its measured 32-bit closed forms. `adjust` keeps only the
//! schema row and the dispatch.
//!
//! # 8 and 16 bits: take4's reference form R0
//!
//! Fitted from take2 and take3 and confirmed by take4
//! (`doctored-fixtures/photoshop/adjust-parity-535-536/take4`, runner
//! `scripts/photoshop-probe/hue_sat_take4.py`, whose docstring states every
//! member below as FORM4 with gain `tid`, hue `s4096t`, domain16 `float`,
//! weights `h359`, combine `mgrid`, order `before`, net `netted`). take4
//! recorded 8-bit maxima of 2 codes on its lightness, gain and hue sets, 3
//! on the master set, 5 on combine and 7 on single bands; the band and
//! combine residuals are band-weight fixed point the form does not model.
//! On the `hue2` fixture (hue 20, saturation 25, lightness −10) it lands
//! within 2 codes at 8 bits and 0.05 of a code at 16.
//!
//! With `M`/`m` the pixel's max/min, `L = (M + m)/2`, `h` its hexcone hue
//! and `s`, `l` the sliders in Photoshop units (`saturation · 100`):
//!
//! ```text
//! 1. Lm: per component, l > 0: c + (1 − c)·l/100;  l < 0: c·(1 + l/100)
//! 2. P = h·1536/360 from Lm's output (undefined for a grey); a band's
//!    handles (degrees) sit at H(d) = floor(d·1536/359 + 1/2) mod 1536 and
//!    its weight w_b(P) ramps linearly between them
//! 3. hue: hexcone rotation by q(hue) + Σ w_b(P)·q(hue_b),
//!    q(d) = trunc(d·24576/360)·360/24576          (a 1/24576-turn grid)
//! 4. band lightness, netted: lb = Σ w_b(P)·l_b/100;
//!    lb > 0: c + (M − c)·lb;  lb < 0: c + (c − m)·lb
//! 5. saturation about L: c' = L + (c − L)·K, K limited so no component
//!    leaves [0, 1]
//! 6. clamp to [0, 1]
//! ```
//!
//! The gain is on Photoshop's 1/256 grid: `Km = 255/(255 − floor(2.54 s))`
//! above 0 and `1 + s/100` at or below it, `G = 256 + trunc(256·Km − 256)`
//! and `K = min(G, 32767)/256`. Band saturation builds a 1536-entry table
//! `T(k) = clamp(G0 + Σ_b rha(w_b(k)·D_b), 0, 32767)` with
//! `D_b = rha(G0·(G_b − 256)/256)`, read at `P = k + f` by linear
//! interpolation (`rha` rounds half away from zero). A grey (`M == m`) has
//! no hue, so steps 3 and 5 leave it alone and no band reaches it: only
//! master lightness moves it. This replaces the HSL kernel and its chroma
//! gate: Photoshop's saturation scales about `L` in RGB, not the HSL `S`.
//!
//! Colorize REPLACES rather than shifts (`H' = colorize_hue`,
//! `S' = colorize_saturation`, `L'` the pixel's own lightness through the
//! two-sided curve) and ignores the master and band controls. This is
//! Photoshop's 16-bit Colorize (`C16` in `hue_sat_parity.py`; take3 max
//! 0.585 tolerance units over 14,172 samples).
//!
//! ## 32 bits
//!
//! [`HueSaturation::apply_float`] is the form on a float document's stored
//! linear values, for the two settings take3 pinned there
//! (`doctored-fixtures/photoshop/adjust-parity-535-536/take3`) and the one
//! take4 added:
//!
//! ```text
//! Colorize (C32):  Y = two_sided_extended(L, a)       # L = (max + min) / 2
//!                  c = S (1 - |2Y - 1|) (1 - |a|)     # no clamp, any sign
//!                  out = hexcone(Y, c, H)
//! Lightness only:  out_k = two_sided_extended(x_k, a) # per component
//! Hue only:        out = hexcone(L, max - min, h + grid_hue(hue))
//! ```
//!
//! Hue alone is take4's `s4096t` (max 0.74 / x32 0.35 tolerance units), so
//! −20 deg turns by −19.99512 deg. Every other setting has no 32-bit form
//! here and takes the display-scaled form over the 8/16-bit kernel
//! (`adjust_float`): take4 left master Saturation's gain grid
//! unmatched at 32 bits (`tid` 1.09 units).
//!
//! The kernel is Blood's (`blood/adjust_hue_saturation.blood`, under the same names); this module is its Rust
//! face.

use serde_json::{Map, Value};

use crate::adjust_math::HUE_WHEEL;
use crate::adjust_parse::{boolean, num_in, obj};
use crate::blood;

/// Photoshop's hue wheel: 1536 units a turn (256 per 60 deg sector).
const WHEEL_UNITS: usize = 1536;
/// One editable hue band as parsed, plus R0's derived values.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Band {
    hue: f32,
    saturation: f32,
    lightness: f32,
    center: f32,
    inner: f32,
    falloff: f32,
    /// The four handles on the 1536-unit wheel (step 2).
    quad: [f32; 4],
    /// `q(hue)`, the band's shift on the 1/24576-turn grid.
    grid_hue: f32,
}

/// A parsed `hue_saturation` op's numbers, in Blood's layout; `blood::hue_saturation_prepare` fills
/// in the derived ones.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Sliders {
    hue: f32,
    saturation: f32,
    lightness: f32,
    colorize_hue: f32,
    colorize_saturation: f32,
    colorize_lightness: f32,
    /// The master gain K (step 5) with no band saturation.
    gain: f32,
    /// 1 when at least one band actually edits something.
    banded: u32,
    colorize: u32,
    bands: [Band; 6],
}

/// A parsed `hue_saturation` op.
#[derive(Clone)]
pub struct HueSaturation {
    sliders: Sliders,
    /// The band-saturation table `T(k)` with `T(1536) = T(0)` appended so
    /// the interpolation needs no wrap; empty when no band sets saturation.
    table: Vec<f32>,
}

/// A hue in DEGREES: the schema's half-open `[0, 360)`, which no inclusive
/// range can express, so 360 is refused explicitly rather than folded (a
/// host that means 0 must say 0).
fn hue_degrees(params: &Map<String, Value>, key: &str, default: f64) -> Option<f32> {
    let value = num_in(params, key, 0.0..=360.0, default)?;
    (value < 360.0).then_some(value)
}

impl HueSaturation {
    /// Parses the `hue_saturation` params per the schema row in `adjust`.
    /// Each band's centre defaults to `60 * index` and its handles to the
    /// factory 15 deg inner and 30 deg falloff.
    pub(crate) fn parse(params: &Map<String, Value>) -> Option<HueSaturation> {
        let mut bands = std::array::from_fn(|i| Band {
            hue: 0.0,
            saturation: 0.0,
            lightness: 0.0,
            center: 60.0 * i as f32,
            inner: 15.0,
            falloff: 30.0,
            quad: [0.0; 4],
            grid_hue: 0.0,
        });
        if let Some(listed) = obj(params, "bands")? {
            for (band, name) in bands.iter_mut().zip(HUE_WHEEL) {
                let Some(sub) = obj(listed, name)? else {
                    continue;
                };
                band.hue = num_in(sub, "hue", -180.0..=180.0, 0.0)?;
                band.saturation = num_in(sub, "saturation", -1.0..=1.0, 0.0)?;
                band.lightness = num_in(sub, "lightness", -1.0..=1.0, 0.0)?;
                band.center = hue_degrees(sub, "center", f64::from(band.center))?;
                band.inner = num_in(sub, "inner", 0.0..=180.0, 15.0)?;
                band.falloff = num_in(sub, "falloff", 0.0..=180.0, 30.0)?;
            }
        }
        Some(HueSaturation::prepared(Sliders {
            hue: num_in(params, "hue", -180.0..=180.0, 0.0)?,
            saturation: num_in(params, "saturation", -1.0..=1.0, 0.0)?,
            lightness: num_in(params, "lightness", -1.0..=1.0, 0.0)?,
            colorize_hue: hue_degrees(params, "colorize_hue", 0.0)?,
            colorize_saturation: num_in(params, "colorize_saturation", 0.0..=1.0, 0.25)?,
            colorize_lightness: num_in(params, "colorize_lightness", -1.0..=1.0, 0.0)?,
            gain: 1.0,
            banded: 0,
            colorize: boolean(params, "colorize", false)?.into(),
            bands,
        }))
    }

    fn prepared(sliders: Sliders) -> HueSaturation {
        let (mut sliders, mut has_table) = ([sliders], false);
        // The wheel, and its first entry pushed after it: a CMYK layer and the parse memo count the room that push leaves.
        let mut table = Vec::with_capacity(2 * WHEEL_UNITS);
        table.resize(WHEEL_UNITS + 1, 0.0);
        blood::hue_saturation_prepare(&mut sliders, &mut table, &mut has_table);
        if !has_table {
            table = Vec::new();
        }
        let [sliders] = sliders;
        HueSaturation { sliders, table }
    }

    /// The op of its master numbers (hue, saturation, lightness), its Colorize ones (the same three;
    /// `None` when off) and each band's hue, saturation, lightness, centre, inner and falloff.
    pub fn new(
        master: [f32; 3],
        colorize: Option<[f32; 3]>,
        bands: [[f32; 6]; 6],
    ) -> HueSaturation {
        let [colorize_hue, colorize_saturation, colorize_lightness] = colorize.unwrap_or_default();
        HueSaturation::prepared(Sliders {
            hue: master[0],
            saturation: master[1],
            lightness: master[2],
            colorize_hue,
            colorize_saturation,
            colorize_lightness,
            gain: 1.0,
            banded: 0,
            colorize: colorize.is_some().into(),
            bands: bands.map(
                |[hue, saturation, lightness, center, inner, falloff]| Band {
                    hue,
                    saturation,
                    lightness,
                    center,
                    inner,
                    falloff,
                    quad: [0.0; 4],
                    grid_hue: 0.0,
                },
            ),
        })
    }

    /// The sliders, for a Blood kernel that runs this op.
    pub(crate) fn sliders(&self) -> &[Sliders] {
        std::slice::from_ref(&self.sliders)
    }

    /// The band-saturation table (`lut_cache` inventory).
    pub fn table(&self) -> &Vec<f32> {
        &self.table
    }

    /// [`Self::apply`] of every colour of a run, in one call.
    pub(crate) fn apply_run(&self, rgb: &mut [[f32; 3]]) {
        blood::hue_saturation_apply(self.sliders(), &self.table, rgb.as_flattened_mut());
    }

    /// One straight RGB triple in [0, 1] through R0 (module doc), or
    /// Colorize's `C16`. An identity setting returns its input exactly.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let mut rgb = rgb;
        blood::hue_saturation_apply(self.sliders(), &self.table, &mut rgb);
        rgb
    }

    /// The 32-bit form on stored linear values (any sign or magnitude), or
    /// `None` when take3 / take4 pinned none for these settings: a
    /// Saturation edit, Hue with another master slider, or any band edit,
    /// has no measured 32-bit form.
    pub fn apply_float(&self, rgb: [f32; 3]) -> Option<[f32; 3]> {
        let (mut rgb, mut found) = (rgb, false);
        blood::hue_saturation_apply_float(self.sliders(), &mut rgb, &mut found);
        found.then_some(rgb)
    }

    pub fn is_identity(&self) -> bool {
        let s = &self.sliders;
        s.colorize == 0
            && s.banded == 0
            && s.hue == 0.0
            && s.saturation == 0.0
            && s.lightness == 0.0
    }
}
