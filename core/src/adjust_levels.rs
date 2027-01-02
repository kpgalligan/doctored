//! `levels`: the payload of a Levels adjustment — a master (composite) stage,
//! an optional stage per colour channel and, on each, an output range — with
//! its `parse`, its kernel and its identity test. `adjust` keeps only the
//! schema row and the dispatch (the `adjust_curves` pattern), and the
//! destructive twin is `dr_image_adjust_op` like every other op.
//!
//! One stage maps a component `v` in [0, 1]:
//!
//! ```text
//!     t   = clamp((v - black) / (white - black), 0, 1) ^ (1 / gamma)
//!     out = output_black + (output_white - output_black) * t
//! ```
//!
//! `0 <= black < white <= 1`, gamma in [0.1, 10] (so gamma > 1 BRIGHTENS),
//! and `output_black` / `output_white` each in [0, 1] in EITHER order — a
//! black above the white inverts. The output line is skipped when it is
//! (0, 1), where it is the identity.
//!
//! **Order: the channel's stage FIRST, then the master's** —
//! `out_c = master(channel_c(v_c))`. That is the order Photoshop applies a
//! `levl` record set in, MEASURED against Photoshop 2025's own renders
//! (`tests/fixtures/psd_photoshop/adjustments_channels/`: within
//! 2.53 codes at 8 bit, the reverse order misses by 43.5), and the order
//! `adjust_curves` already uses for its per-channel tables.
//!
//! **The toe (#2, H-CB).** Photoshop does not run the power law all the
//! way into the shadows: below `x0 = 2·2^(gamma/(p − 1))` (p = 1/gamma) a
//! stage with gamma > 1 follows Color Balance's cubic Hermite, from (0, 0) at
//! slope `2^gamma` to the power at x0 ([`stage_curve`], through
//! `adjust_color_balance::Toe`, the one implementation; no toe at
//! gamma ≤ 1). x0 is at most 1/8 (at gamma = 2). Both free Hermite families
//! of phase 2's offline fit (`scripts/photoshop-probe/
//! levels_toe_578_take.py`, 39 rows) collapsed onto these constants: 0.57 /
//! 0.022 codes at 16 bits where the capped toe it replaces (LcapG,
//! `min(t^p, σ·t)`) gave 8.3 / 0.36, and 5 / 0.39 at 8 bits where LcapG gave
//! 12 / 0.44. One take at eight unused gamma sets confirmed it
//! (`levels_hcb_578_take.py`, `levels-hcb-578/take1`): 0.98 / 0.040 at 16
//! bits (LcapG 11.1 / 2.19), 5 / 0.24 at 8 (LcapG 8 / 0.53).
//!
//! **8 bits round twice (#2 phase 4, R8(h,h,x)).** On a byte document each
//! stage works on CODES ([`LevelsStage::apply8`]): the input position
//! `s = (c − in_lo)·255/(in_hi − in_lo)` is rounded to a code, the curve's
//! value at that code is rounded to a code, and only then is the output line
//! applied; the channel's output goes on to the master unrounded. The member
//! is the best of twelve rounding variants fitted offline on 25 8-bit rows
//! (`scripts/photoshop-probe/eight_bit_578_take.py`): 2 / 0.009 codes where
//! H-CB on its own gave 5 / 0.25, and one take on seven unused sets confirmed
//! it (`eight-bit-578/take1`: 1 / 0.016, H-CB 6 / 0.50). The byte parse is
//! the 8-bit form; `PrecisionAdjustment::parse` clears it
//! ([`Levels::use_precision`]), so 16 bits keep the continuous stage.
//!
//! A 32-bit stage keeps the pure signed power ([`LevelsStage::apply_float`]):
//! on float-adjust-473 take2's T1 the signed power holds within 1.53e-6
//! relative where the toe would apply, and the Hermite misses by 8.28e-3. A
//! CMYK stage (`cmyk_adjust`, not measured) keeps the pure power too.
//!
//! An identity stage is SKIPPED rather than evaluated, so a master-only
//! levels meta — every meta written before the channel stages and output
//! keys existed — computes exactly the arithmetic it always did, bit for
//! bit (`ops_filters::levels_channels`' per-channel statement with the
//! triple repeated).
//!
//! a master stage plus optional `r`/`g`/`b` stages, each with an output range, the channel's stage
//! applied BEFORE the master's (the order A2 measured against Photoshop); identity stages are
//! skipped, so a master-only meta computes exactly what it always did, and `dr_image_adjust_op` is
//! the destructive twin (the legacy single-purpose Levels export is gone;
//! `ops_filters::levels_channels` stays for the Auto commands). `psd_adjustment`'s `levl` codec
//! carries records 0..=3 both ways. Tests: `tests/adjust_levels.rs`, `tests/levels_native.rs`,
//! `tests/psd_levels.rs`, and `tests/psd_photoshop_channels.rs`'s render-parity gate against the
//! committed Photoshop renders (3 codes).
//!
//! The kernel is Blood's (`blood/adjust_levels.blood`, under the same names); this module reads the
//! JSON and holds the parsed stages and memos, in the layouts the two share.

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::adjust::num;
use crate::adjust_color_balance::Toe;
use crate::blood;

/// The toe of a stage with this gamma (module doc): Color Balance's Hermite,
/// `None` (no toe) at gamma ≤ 1 or NaN.
pub(crate) fn levels_toe(gamma: f32) -> Option<Toe> {
    Toe::new(f64::from(gamma))
}

/// One stage's curve on its input position `t`: `t` clamped to [0, 1], then
/// the toe's Hermite below its x0 (in f64, narrowed to f32) and
/// `t.powf(inv_gamma)` elsewhere. THE one
/// statement of the Levels curve at 8 and 16 bits (the adjustment, the Auto
/// commands' `ops_filters::levels_channels` and the typed `LevelsChannels`).
pub fn stage_curve(t: f32, inv_gamma: f32, toe: Option<&Toe>) -> f32 {
    let mut out = 0.0;
    blood::levels_stage_curve(
        t,
        inv_gamma,
        toe.map_or(&[], std::slice::from_ref),
        &mut out,
    );
    out
}

/// One parsed stage: the input black point and range, the reciprocal gamma,
/// the output black point and (signed) range, and the toe, read only when
/// `has_toe` is 1. Blood's layout (`blood/adjust_levels.blood`).
#[derive(Clone, Copy)]
#[repr(C)]
pub struct LevelsStage {
    black: f32,
    range: f32,
    inv_gamma: f32,
    out_black: f32,
    out_range: f32,
    has_toe: u32,
    toe: Toe,
}

impl LevelsStage {
    pub(crate) const IDENTITY: LevelsStage = LevelsStage {
        black: 0.0,
        range: 1.0,
        inv_gamma: 1.0,
        out_black: 0.0,
        out_range: 1.0,
        has_toe: 0,
        toe: Toe::NONE,
    };

    /// The five keys of one stage, each defaulting to the identity. `None`
    /// on a wrong JSON type or any value outside the module doc's ranges.
    pub(crate) fn parse(params: &Map<String, Value>) -> Option<LevelsStage> {
        LevelsStage::from_params([
            num(params, "black", 0.0)?,
            num(params, "white", 1.0)?,
            num(params, "gamma", 1.0)?,
            num(params, "output_black", 0.0)?,
            num(params, "output_white", 1.0)?,
        ])
    }

    /// [`LevelsStage::parse`] on the five keys' numbers, in its order.
    pub fn from_params(params: [f64; 5]) -> Option<LevelsStage> {
        let (mut stage, mut found) = ([LevelsStage::IDENTITY], false);
        blood::levels_stage_parse(&params, &mut stage, &mut found);
        found.then_some(stage[0])
    }

    /// The input half of a stage, its output line the identity: `None`
    /// unless `0 <= black < white <= 1` and gamma is in [0.1, 10] (NaN fails
    /// every comparison).
    pub fn input(black: f32, white: f32, gamma: f32) -> Option<LevelsStage> {
        let (mut stage, mut found) = ([LevelsStage::IDENTITY], false);
        blood::levels_stage_input(black, white, gamma, &mut stage, &mut found);
        found.then_some(stage[0])
    }

    /// The stage on the pure power at every gamma (`cmyk_adjust`).
    pub fn without_toe(self) -> LevelsStage {
        LevelsStage { has_toe: 0, ..self }
    }

    pub fn is_identity(&self) -> bool {
        let mut out = false;
        blood::levels_stage_is_identity(std::slice::from_ref(self), &mut out);
        out
    }

    pub fn apply(&self, v: f32) -> f32 {
        let mut out = 0.0;
        blood::levels_stage_apply(std::slice::from_ref(self), v, &mut out);
        out
    }

    /// The 8-bit form of [`LevelsStage::apply`] (module doc, R8(h,h,x)): the
    /// input position and the curve's value there are each rounded to a code.
    pub fn apply8(&self, v: f32) -> f32 {
        let mut out = 0.0;
        blood::levels_stage_apply8(std::slice::from_ref(self), v, &mut out);
        out
    }
}

/// [`LevelsStage::apply8`] memoized for one stage (13A-latency): its input
/// span snapped once and its output half at each of the 256 codes the input
/// half rounds to. Blood fills and reads it, and it has Blood's layout.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Codes8 {
    lo: f64,
    hi: f64,
    out: [f32; 256],
}

/// A parsed `levels` op: the red, green and blue stages (identity when
/// absent) then the master, and — in the 8-bit form, set at parse;
/// derived, never persisted — each stage's [`Codes8`] memo. An identity stage
/// is skipped, its memo unread. `eight_bit` is `None` in the 16-bit form.
#[derive(Clone)]
pub struct Levels {
    stages: [LevelsStage; 4],
    eight_bit: Option<Arc<[Codes8; 4]>>,
}

impl Levels {
    /// Parses the `levels` params per the schema row in `adjust`: the five
    /// master keys at the top level, and `r` / `g` / `b` each an OPTIONAL
    /// object of the same five keys. Unknown keys are ignored; a present
    /// `r` / `g` / `b` that is not an object, or any out-of-range value,
    /// makes the meta malformed (`None`).
    pub(crate) fn parse(params: &Map<String, Value>) -> Option<Levels> {
        let master = LevelsStage::parse(params)?;
        let mut stages = [LevelsStage::IDENTITY; 4];
        stages[3] = master;
        for (key, stage) in ["r", "g", "b"].into_iter().zip(&mut stages) {
            if let Some(value) = params.get(key) {
                *stage = LevelsStage::parse(value.as_object()?)?;
            }
        }
        Some(Levels::from_stages(stages))
    }

    /// The 8-bit form of the red, green, blue and master stages.
    pub fn from_stages(stages: [LevelsStage; 4]) -> Levels {
        let mut codes = [Codes8 {
            lo: 0.0,
            hi: 0.0,
            out: [0.0; 256],
        }; 4];
        blood::levels_codes8(&stages, &mut codes);
        Levels {
            stages,
            eight_bit: Some(Arc::new(codes)),
        }
    }

    /// The 16-bit form: every stage continuous ([`LevelsStage::apply`]).
    /// `PrecisionAdjustment::parse` calls it; the byte parse keeps the 8-bit
    /// form.
    pub fn use_precision(&mut self) {
        self.eight_bit = None;
    }

    /// [`Self::apply`] of every colour of a run, in one call.
    pub(crate) fn apply_run(&self, rgb: &mut [[f32; 3]]) {
        let codes = self.eight_bit.as_deref().map_or(&[][..], |codes| codes);
        blood::levels_apply(&self.stages, codes, rgb.as_flattened_mut());
    }

    /// One straight RGB triple in [0, 1]: each channel's stage, then the
    /// master's (the module doc's measured order), through
    /// [`LevelsStage::apply8`] in the 8-bit form (its [`Codes8`] memo), the
    /// channel's output passed on unrounded. Identity stages are skipped.
    pub fn apply(&self, mut rgb: [f32; 3]) -> [f32; 3] {
        let codes = self.eight_bit.as_deref().map_or(&[][..], |codes| codes);
        blood::levels_apply(&self.stages, codes, &mut rgb);
        rgb
    }

    /// The 32-bit float form of [`Levels::apply`], its master: the same
    /// order and the same skipped identity stages, each stage the signed power
    /// (module doc), on stored linear values with no clamp.
    pub fn apply_float(&self, mut rgb: [f32; 3]) -> [f32; 3] {
        blood::levels_apply_float(&self.stages, &mut rgb);
        rgb
    }

    /// Every stage is the identity.
    pub(crate) fn is_identity(&self) -> bool {
        self.stages.iter().all(LevelsStage::is_identity)
    }
}
