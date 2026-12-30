//! The boundary to the Blood half of the core (`../blood`, linked by `build.rs`): every
//! `extern "C"` declaration of a Blood export, and the one rule for calling them.
//!
//! THE RULE: a Blood export answers a nonzero status ([`DONE`], [`CANCELLED`]) and a trap (an
//! index out of bounds, an overflow, a NULL with a length) answers 0. [`status`] turns that 0
//! into a panic carrying the trap's message, so a trap takes the path a Rust panic takes: the
//! FFI's `catch_unwind` answers "internal error". A Rust function Blood calls back
//! (`drb_host_checkpoint`) catches its own panics, since none may unwind through Blood frames.

use std::ffi::{c_char, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::adjust_color::Vibrance;
use crate::adjust_color_balance::{ColorBalance, Toe};
use crate::adjust_hue_saturation::Sliders;
use crate::adjust_levels::{Codes8, LevelsStage};
use crate::adjust_math::Decomposition;
use crate::adjust_mix::{BlackAndWhite, ChannelMixer, PhotoFilter, SelectiveColor};
use crate::adjust_tone::{Exposure, ShadowsHighlights};
use crate::job_control::JobContext;

/// The export finished.
pub(crate) const DONE: i32 = 1;
/// The host's checkpoint answered no; nothing was written.
pub(crate) const CANCELLED: i32 = 2;

extern "C" {
    fn drb_rt_last_trap_code() -> i32;
    fn drb_rt_last_trap_msg() -> *const c_char;
}

/// Declares Blood exports and a safe wrapper for each, `fn name = drb_symbol(kind arg: Type, …)`.
/// The kinds are how Blood takes an argument: `val` a number or bool, `slice` a `[T]` as pointer
/// and length, `edit` a `mut [T]` the same way, `out` a `mut T` as one pointer. A wrapper answers
/// the export's status after [`status`] has seen it.
macro_rules! exports {
    ($($(#[$doc:meta])* fn $name:ident = $symbol:ident($($kind:ident $arg:ident: $ty:ty),* $(,)?);)*) => {
        $(exports!(@next [$(#[$doc])*] $name $symbol [] [] [] $($kind $arg: $ty,)*);)*
    };
    (@next $doc:tt $name:ident $symbol:ident [$($decl:tt)*] [$($pass:tt)*] [$($sig:tt)*]
        val $arg:ident: $ty:ty, $($rest:tt)*) => {
        exports!(@next $doc $name $symbol [$($decl)* _: $ty,] [$($pass)* $arg,]
            [$($sig)* $arg: $ty,] $($rest)*);
    };
    (@next $doc:tt $name:ident $symbol:ident [$($decl:tt)*] [$($pass:tt)*] [$($sig:tt)*]
        slice $arg:ident: $ty:ty, $($rest:tt)*) => {
        exports!(@next $doc $name $symbol [$($decl)* _: *const $ty, _: usize,]
            [$($pass)* $arg.as_ptr(), $arg.len(),] [$($sig)* $arg: &[$ty],] $($rest)*);
    };
    (@next $doc:tt $name:ident $symbol:ident [$($decl:tt)*] [$($pass:tt)*] [$($sig:tt)*]
        edit $arg:ident: $ty:ty, $($rest:tt)*) => {
        exports!(@next $doc $name $symbol [$($decl)* _: *mut $ty, _: usize,]
            [$($pass)* $arg.as_mut_ptr(), $arg.len(),] [$($sig)* $arg: &mut [$ty],] $($rest)*);
    };
    (@next $doc:tt $name:ident $symbol:ident [$($decl:tt)*] [$($pass:tt)*] [$($sig:tt)*]
        out $arg:ident: $ty:ty, $($rest:tt)*) => {
        exports!(@next $doc $name $symbol [$($decl)* _: *mut $ty,]
            [$($pass)* std::ptr::from_mut($arg),] [$($sig)* $arg: &mut $ty,] $($rest)*);
    };
    (@next [$($doc:tt)*] $name:ident $symbol:ident [$($decl:tt)*] [$($pass:tt)*] [$($sig:tt)*]) => {
        $($doc)*
        #[allow(clippy::too_many_arguments)]
        pub(crate) fn $name($($sig)*) -> i32 {
            extern "C" {
                fn $symbol($($decl)*) -> i32;
            }
            // SAFETY: each pointer and length is one live slice or value borrowed for the call,
            // and the `&mut` ones are disjoint from the rest; the types are Blood's own (module
            // `blood/` declares the export with them).
            status(unsafe { $symbol($($pass)*) })
        }
    };
}

exports! {
    /// `doctored.brush_overlay.write`: `inks` is one ink of 4 bytes (RGB, then one
    /// unread), or one per coverage sample; an empty
    /// `selection` selects everything.
    fn brush_overlay = drb_brush_overlay(
        slice coverage: u16, slice inks: u8, slice selection: u8, edit out: u8);

    // `blood/blend_exports.blood`, for `blend`. A blend function crosses as `code`
    // (`blend::Table`).
    fn blend_class = drb_blend_class(val code: i32, out class: i32);
    fn blend_separable = drb_blend_separable(val code: i32, val cb: f32, val cs: f32, out out: f32);
    fn blend_nonseparable = drb_blend_nonseparable(
        val code: i32, slice cb: f32, slice cs: f32, edit out: f32);
    fn luma_code = drb_luma_code(slice p: u16, out out: u16);
    fn lum_fixed = drb_lum_fixed(slice c: u32, out out: u32);
    fn lum = drb_lum(slice c: f32, out out: f32);
    fn sat = drb_sat(slice c: f32, out out: f32);
    fn set_sat = drb_set_sat(slice c: f32, val s: f32, edit out: f32);
    fn set_lum_within = drb_set_lum_within(
        slice c: f32, val l: f32, val ceiling: f32, edit out: f32, out clipped: u32);
    fn dissolve_threshold = drb_dissolve_threshold(val x: i64, val y: i64, out out: f32);
    fn composite_source_into = drb_composite_source_into(
        edit acc: [f32; 4], val ai: usize, slice cs: f32, val sa: f32,
        val code: i32, val x: i64, val y: i64);
    fn composite_blended = drb_composite_blended(
        edit dst: f32, slice cs: f32, slice blended: f32, val sa: f32);
    fn composite_blended_split = drb_composite_blended_split(
        edit dst: f32, slice cs: f32, slice blended: f32, val sa_bare: f32, val sa_over: f32);
    fn composite_source_frozen = drb_composite_source_frozen(
        edit px: [f32; 4], slice cs: f32, val sa: f32,
        val code: i32, val x: i64, val y: i64);
    fn composite_buffer_into = drb_composite_buffer_into(
        edit acc: [f32; 4], slice buf: [f32; 4], val acc_w: u32, val acc_h: u32,
        val origin_x: i32, val origin_y: i32, val code: i32,
        val opacity: f32, val job: u64);
    fn source_over_rgba8 = drb_source_over_rgba8(edit dp: u8, slice scp: f32, val sa: f32);
    fn paint_pixel = drb_paint_pixel(edit dp: u8, slice sp: u8, val erase: bool, val a: f32);
    fn erase_alpha = drb_erase_alpha(val destination: f32, val coverage: f32, out out: f32);
    fn mix_adjusted_rgb = drb_mix_adjusted_rgb(edit out: f32, slice effective: f32, val k: f32);
    fn gate_planes = drb_gate_planes(edit out: f32, slice evaluated: f32, val t: f32);

    // `blood/blend_fill.blood`, `blood/fade.blood`, `blood/opacity_byte.blood`, `blood/clip_unit.blood`.
    fn fill_is_special = drb_fill_is_special(val code: i32, val fill: f32, out found: bool);
    fn fill_composite = drb_fill_composite(
        val code: i32, val fill: f32, edit dst: f32, slice cs: f32, val sa: f32);
    fn fade_pixel = drb_fade_pixel(
        slice before: f32, slice after: f32, val code: i32, val weight: f32, val opacity: f32,
        val frozen_alpha: bool, val x: i64, val y: i64, edit out: f32);
    fn opacity_code = drb_opacity_code(val unit: f32, out out: u8);
    fn opacity_composite = drb_opacity_composite(val unit: f32, val float: bool, out out: f32);
    fn opacity_joint = drb_opacity_joint(
        val fill: f32, val opacity: f32, val float: bool, out out: f32);
    fn clip_alpha = drb_clip_alpha(val alpha: f32, val footprint: f32, val step: i32, out out: f32);
    fn clip_unit_fill = drb_clip_unit_fill(
        val fill: f32, val opened: bool, out fill_in: f32, out fill_out: f32);
    fn clip_pass = drb_clip_pass(
        edit buf: f32, val channels: usize, slice footprint: f32, val step: i32);

    // `blood/cmyk_composite.blood`. A single sample is a slice of one.
    fn cmyk_unit = drb_cmyk_unit(val value: u16, out out: f32);
    fn cmyk_code = drb_cmyk_code(val value: f32, out out: u16);
    fn cmyk_over_row = drb_cmyk_over_row(
        edit acc: [f32; 5], val at: usize, slice run: [u16; 5], val opacity: f32);
    fn cmyk_over = drb_cmyk_over(edit dst: [f32; 5], slice src: f32, val sa: f32);
    fn cmyk_on_paper = drb_cmyk_on_paper(slice pixel: [f32; 5], edit out: f32);
    fn cmyk_codes = drb_cmyk_codes(slice pixel: [f32; 5], edit out: [u16; 5]);
    fn cmyk_plate_coverage = drb_cmyk_plate_coverage(
        slice sample: [u16; 5], val plate: usize, out out: u16);
    fn cmyk_over_mode = drb_cmyk_over_mode(
        edit dst: [f32; 5], slice src: f32, val sa: f32, val mode: i32, val x: i64, val y: i64,
        val frozen: bool);
    fn cmyk_frozen_sample = drb_cmyk_frozen_sample(
        slice before: [u16; 5], slice after: [u16; 5], edit out: [u16; 5]);
    fn cmyk_gate = drb_cmyk_gate(edit dst: [f32; 5], slice evaluated: [f32; 5], val t: f32);
    fn cmyk_tone_mix_mode = drb_cmyk_tone_mix_mode(
        edit acc: [f32; 5], slice adjusted: f32, val k: f32, val mode: i32, val x: i64, val y: i64);
    fn cmyk_fade_ink = drb_cmyk_fade_ink(
        slice before: [f32; 5], slice after: [f32; 5], val mode: i32, val weight: f32,
        val opacity: f32, val frozen_alpha: bool, val x: i64, val y: i64, edit out: [f32; 5]);

    // `blood/spot_overprint.blood`.
    fn overprint_rgba8 = drb_overprint_rgba8(
        edit composite: [u8; 4], slice coverage: u8, slice ink: f32, val solidity: f32);
    fn overprint_rgba16 = drb_overprint_rgba16(
        edit composite: [u16; 4], slice coverage: u16, slice ink: f32, val solidity: f32);
    fn overprint_rgba32f = drb_overprint_rgba32f(
        edit composite: [f32; 4], slice coverage: u16, slice ink: f32, val solidity: f32);
    fn overprint_cmyka16 = drb_overprint_cmyka16(
        edit pixels: [u16; 5], slice coverage: u16, slice ink: f32, val solidity: f32);

    // `blood/adjust_color_balance.blood` and `blood/adjust_levels.blood`. `found` says whether the
    // first of `toe`, `stage` or `out` was written.
    fn toe_new = drb_toe_new(val gamma: f64, edit toe: Toe, out found: bool);
    fn toe_value = drb_toe_value(slice toe: Toe, val y: f64, out out: f64, out found: bool);
    fn levels_stage_curve = drb_levels_stage_curve(
        val t: f32, val inv_gamma: f32, slice toe: Toe, out out: f32);
    fn levels_stage_parse = drb_levels_stage_parse(
        slice params: f64, edit stage: LevelsStage, out found: bool);
    fn levels_stage_input = drb_levels_stage_input(
        val black: f32, val white: f32, val gamma: f32, edit stage: LevelsStage, out found: bool);
    fn levels_stage_is_identity = drb_levels_stage_is_identity(
        slice stage: LevelsStage, out out: bool);
    fn levels_stage_apply = drb_levels_stage_apply(
        slice stage: LevelsStage, val v: f32, out out: f32);
    fn levels_stage_apply8 = drb_levels_stage_apply8(
        slice stage: LevelsStage, val v: f32, out out: f32);
    fn levels_codes8 = drb_levels_codes8(slice stages: LevelsStage, edit codes: Codes8);
    fn levels_apply = drb_levels_apply(
        slice stages: LevelsStage, slice codes: Codes8, edit rgb: f32);
    fn levels_apply_float = drb_levels_apply_float(slice stages: LevelsStage, edit rgb: f32);

    // `blood/adjust_math.blood`, `blood/oklab.blood`.
    fn luma = drb_luma(slice rgb: f32, out out: f32);
    fn srgb_to_linear = drb_srgb_to_linear(val v: f32, out out: f32);
    fn linear_to_srgb = drb_linear_to_srgb(val u: f32, out out: f32);
    fn posterize = drb_posterize(val v: f32, val levels: u32, val top: u32, out out: f32);
    fn threshold = drb_threshold(slice rgb: f32, val level: f32, val top: u32, out out: f32);
    fn rgb_to_hsl = drb_rgb_to_hsl(slice rgb: f32, edit out: f32);
    fn hsl_to_rgb = drb_hsl_to_rgb(slice hsl: f32, edit out: f32);
    fn decompose = drb_decompose(slice rgb: f32, edit out: Decomposition);
    fn oklab = drb_oklab(slice v: f32, val back: bool, edit out: f32);

    // The adjustments, each in the `blood/` file its Rust module names. An op is a slice of one.
    fn vibrance = drb_vibrance(slice op: Vibrance, val stage: i32, slice rgb: f32, edit out: f32);
    fn color_balance_new = drb_color_balance_new(
        slice amounts: f64, val preserve: bool, edit op: ColorBalance);
    fn color_balance_apply = drb_color_balance_apply(
        slice op: ColorBalance, val float: bool, edit rgb: f32);
    fn round_ratio = drb_round_ratio(val n: i64, val d: i64, out out: i64);
    fn white_balance_matrix = drb_white_balance_matrix(
        val temperature: f32, val tint: f32, edit out: [f32; 3]);
    fn white_balance_apply = drb_white_balance_apply(slice matrix: [f32; 3], edit rgb: f32);
    fn white_balance_apply_linear = drb_white_balance_apply_linear(
        slice matrix: [f32; 3], edit rgb: f64);
    fn bradford = drb_bradford(slice source: f64, slice dest: f64, edit out: [f64; 3]);
    fn mat_mul = drb_mat_mul(slice a: [f64; 3], slice b: [f64; 3], edit out: [f64; 3]);
    fn mat_vec = drb_mat_vec(slice m: [f64; 3], slice v: f64, edit out: f64);
    fn exposure_gain = drb_exposure_gain(val stops: f32, out out: f32);
    fn exposure_apply = drb_exposure_apply(slice op: Exposure, edit rgb: f32);
    fn exposure_apply_linear = drb_exposure_apply_linear(slice op: Exposure, edit rgb: f64);
    fn shadows_highlights_apply = drb_shadows_highlights_apply(
        slice op: ShadowsHighlights, val guide: f32, val float: bool, edit rgb: f32);
    fn black_and_white_apply = drb_black_and_white_apply(
        slice op: BlackAndWhite, val float: bool, edit rgb: f32);
    fn black_and_white_gray = drb_black_and_white_gray(
        slice op: BlackAndWhite, slice rgb: f32, out out: f32);
    fn photo_filter_xyz = drb_photo_filter_xyz(
        slice op: PhotoFilter, val native: bool, edit xyz: f64, slice ratio: f64);
    fn photo_filter_preserve_encoded = drb_photo_filter_preserve_encoded(
        slice op: PhotoFilter, slice original: f32, edit filtered: f32);
    fn photo_filter_preserve_codes = drb_photo_filter_preserve_codes(
        slice op: PhotoFilter, slice original: u8, edit filtered: u8);
    fn truncate_1024 = drb_truncate_1024(val value: f64, out out: f32);
    fn channel_mixer_apply = drb_channel_mixer_apply(
        slice op: ChannelMixer, val float: bool, edit rgb: f32);
    fn selective_color_apply = drb_selective_color_apply(slice op: SelectiveColor, edit rgb: f32);
    fn selective_color_weights = drb_selective_color_weights(
        slice op: SelectiveColor, slice rgb: f32, edit out: f32);
    fn selective_color_nudged = drb_selective_color_nudged(
        slice op: SelectiveColor, edit ink: f32, slice weights: f32);
    fn brightness_contrast = drb_brightness_contrast(
        edit rgb: f32, val modern: bool, val brightness: f32, val contrast: f32,
        val saturation_scale: f32);
    fn hue_saturation_prepare = drb_hue_saturation_prepare(
        edit op: Sliders, edit table: f32, out has_table: bool);
    fn hue_saturation_apply = drb_hue_saturation_apply(
        slice op: Sliders, slice table: f32, edit rgb: f32);
    fn hue_saturation_apply_float = drb_hue_saturation_apply_float(
        slice op: Sliders, edit rgb: f32, out found: bool);
    fn replace_color_weight = drb_replace_color_weight(
        slice colors: [f32; 3], val fuzziness: f32, slice rgb: f32, out out: f32);
    fn replace_color_apply = drb_replace_color_apply(
        slice colors: [f32; 3], val fuzziness: f32, slice edit: Sliders, slice table: f32,
        edit rgb: f32);
    fn replace_color_falloff = drb_replace_color_falloff(
        val distance: f32, val fuzziness: f32, out out: f32);

    // `blood/poisson.blood`.
    fn poisson_solve = drb_poisson_solve(
        val w: usize, val h: usize, slice covered: bool, slice usable: bool, slice b: f32,
        val max_diameter: usize, edit u: f32, val job: u64, val precision: bool,
        out unknowns: usize);
    fn poisson_sweep_budget = drb_poisson_sweep_budget(
        val unknowns: usize, val precision: bool, out out: u64);

    // `blood/boundary.blood`, for `probe`.
    fn probe_allocate = drb_probe_allocate(val bytes: u64, val trap: bool);
    fn probe_sum = drb_probe_sum(
        slice samples: u16, val context: u64, val interval: u64, edit total: u64);
    fn canary_array_slots = drb_canary_array_slots(val w: f32, val h: f32, val d: f32, edit out: f32);
}

/// `answer`, or a panic with the trap's message when it is 0 (module doc). Call it on the thread
/// that made the call, before another: the trap record is per thread.
fn status(answer: i32) -> i32 {
    if answer != 0 {
        return answer;
    }
    // SAFETY: both read this thread's trap record; the message is NUL-terminated or NULL and is
    // copied before any other Blood call.
    let (code, message) = unsafe {
        let message = drb_rt_last_trap_msg();
        let text = if message.is_null() {
            "no message".into()
        } else {
            CStr::from_ptr(message).to_string_lossy().into_owned()
        };
        (drb_rt_last_trap_code(), text)
    };
    panic!("blood trap {code}: {message}");
}

/// A job's context as the integer a kernel hands back to [`drb_host_checkpoint`]; the reference
/// outlives the call it is passed to.
pub(crate) fn host(job: &JobContext) -> u64 {
    std::ptr::from_ref(job) as usize as u64
}

/// The checkpoint a Blood kernel polls: 1 to go on, 0 when the job is cancelled or the check
/// panicked. `context` is the `&JobContext` the caller of the kernel passed as an integer.
#[no_mangle]
extern "C" fn drb_host_checkpoint(context: u64, _done: u64) -> i32 {
    // SAFETY: only this module passes `context`, from a reference that outlives the Blood call.
    let context = unsafe { &*(context as usize as *const JobContext) };
    catch_unwind(AssertUnwindSafe(|| i32::from(context.check().is_ok()))).unwrap_or(0)
}

/// The probes `core/tests/blood_boundary.rs` drives (`blood/boundary.blood`); no kernel or FFI
/// export reaches them.
#[doc(hidden)]
pub mod probe {
    use super::*;
    use crate::job_control::DrJobControl;

    extern "C" {
        fn drb_brush_overlay(
            coverage: *const u16,
            coverage_len: usize,
            inks: *const u8,
            inks_len: usize,
            selection: *const u8,
            selection_len: usize,
            out: *mut u8,
            out_len: usize,
        ) -> i32;
        fn drb_canary_annotated_literal() -> u32;
        fn drb_canary_suffixed_literal() -> u32;
        fn drb_canary_either_not_positive(w: f32, h: f32) -> i32;
        fn drb_canary_max_constant(x: f32) -> f32;
    }

    /// Allocates `bytes` in Blood, and traps while they are held when `trap` is set.
    pub fn allocate(bytes: u64, trap: bool) -> i32 {
        probe_allocate(bytes, trap)
    }

    /// The sum of `samples`, polling `control` every `interval` samples.
    pub fn sum(samples: &[u16], control: &DrJobControl, interval: u64) -> Result<u64, String> {
        let context = JobContext::new(control);
        let mut total = [0u64];
        let answer = probe_sum(samples, host(&context), interval, &mut total);
        if answer == CANCELLED {
            context.check()?;
        }
        debug_assert_eq!(answer, DONE);
        Ok(total[0])
    }

    /// The raw status and trap code of a NULL pointer with a length.
    pub fn null_with_length() -> (i32, i32) {
        let inks = [0u8; 4];
        let mut out = [0u8; 4];
        // SAFETY: Blood refuses a NULL with a length on entry, which is what this measures.
        unsafe {
            let answer = drb_brush_overlay(
                std::ptr::null(),
                1,
                inks.as_ptr(),
                inks.len(),
                std::ptr::null(),
                0,
                out.as_mut_ptr(),
                out.len(),
            );
            (answer, drb_rt_last_trap_code())
        }
    }

    /// `brush_overlay` through its two entries: one ink, or one per sample.
    pub fn overlay(coverage: &[u16], inks: &[[u8; 3]], selection: Option<&[u8]>, out: &mut [u8]) {
        match inks {
            [ink] => crate::brush_overlay::overlay_rgba8(coverage, *ink, selection, out),
            _ => crate::brush_overlay::overlay_rgba8_inked(coverage, |i| inks[i], selection, out),
        }
    }

    /// `blend`'s kernels, for `core/tests/blood_blend.rs`.
    pub mod blend {
        pub use crate::blend::*;

        use crate::job_control::{DrJobControl, JobContext};
        use crate::ops::CompositeMode;

        /// `composite_buffer_into` over `size` pixels at `origin`.
        pub fn buffer_into(
            acc: &mut [[f32; 4]],
            buf: &[[f32; 4]],
            size: (u32, u32),
            origin: (i32, i32),
            kind: BlendKind,
            opacity: f32,
            control: &DrJobControl,
        ) -> Result<(), String> {
            let job = JobContext::new(control);
            crate::blend::composite_buffer_into(
                acc, buf, size.0, size.1, origin, kind, opacity, job,
            )
        }

        pub fn paint(dp: &mut [u8], sp: [u8; 4], erase: bool, a: f32) {
            let mode = if erase {
                CompositeMode::Erase
            } else {
                CompositeMode::Over
            };
            crate::blend::paint_pixel(dp, sp, mode, a);
        }
    }

    /// The compositing kernels beside `blend`, for `core/tests/blood_composite.rs`.
    pub mod composite {
        pub use crate::blend_fill::*;
        pub use crate::fade::*;
        pub use crate::lab_blend::*;
        pub mod clip_unit {
            pub use crate::clip_unit::*;
        }
        pub mod cmyk {
            pub use crate::cmyk_composite::*;
        }
        pub mod opacity {
            pub use crate::opacity_byte::*;
        }
    }

    /// `adjust_levels`' kernels and its toe, for `core/tests/blood_levels.rs`.
    pub mod levels {
        pub use crate::adjust_color_balance::Toe;
        pub use crate::adjust_levels::*;
    }

    /// The adjustment kernels, for `core/tests/blood_adjust.rs`.
    pub mod adjust {
        pub use crate::adjust_color::*;
        pub use crate::adjust_color_balance::*;
        pub use crate::adjust_hue_saturation::*;
        pub use crate::adjust_math::*;
        pub use crate::adjust_mix::*;
        pub use crate::adjust_replace_color::*;
        pub use crate::adjust_tone::*;
        pub use crate::adjust_white_balance::*;
        pub use crate::oklab::*;
    }

    /// `poisson`'s solve under a job, with or without the u16 residual gate.
    pub fn membrane(
        region: &crate::poisson::Region,
        b: &[f32],
        max_diameter: usize,
        u: &mut [f32],
        control: &DrJobControl,
        precision: bool,
    ) -> Result<usize, String> {
        let job = JobContext::new(control);
        if precision {
            crate::poisson::solve_membrane_precision(region, b, max_diameter, u, job)
        } else {
            crate::poisson::solve_membrane_with_context(region, b, max_diameter, u, job)
        }
    }

    /// `poisson`'s bound for the solve with the residual gate.
    pub fn membrane_precision_budget(pixels: usize) -> u64 {
        crate::poisson::precision_sweep_budget(pixels)
    }

    /// The bits of one f32 literal: typed by an annotation, and by its suffix.
    pub fn literals() -> (u32, u32) {
        // SAFETY: no arguments.
        unsafe {
            (
                drb_canary_annotated_literal(),
                drb_canary_suffixed_literal(),
            )
        }
    }

    /// `w <= 0.0 || h <= 0.0`.
    pub fn either_not_positive(w: f32, h: f32) -> bool {
        // SAFETY: scalars only.
        unsafe { drb_canary_either_not_positive(w, h) == 1 }
    }

    /// `max(x, 0.5)` by Blood's `std`.
    pub fn max_constant(x: f32) -> f32 {
        // SAFETY: scalars only.
        unsafe { drb_canary_max_constant(x) }
    }

    /// Nine slots of one array literal, three of them computed.
    pub fn array_slots(w: f32, h: f32, d: f32) -> [f32; 9] {
        let mut out = [0f32; 9];
        canary_array_slots(w, h, d, &mut out);
        out
    }
}
