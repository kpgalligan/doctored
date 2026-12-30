//! `SplitMix64` — the crate's ONE pseudo-random generator.
//!
//! It began as a private helper inside `ops_filters` (the noise filter's
//! per-pixel stream) and moved here when the content-aware inpainter needed
//! the same generator: a second PRNG would have been a second implementation
//! of the same algorithm, and "shared constants have exactly one home" wants
//! the same of shared code. The noise filter's bytes are unchanged —
//! [`SplitMix64::new`] is the old tuple constructor and the two `next_*`
//! methods are copied verbatim.
//!
//! The algorithm is Steele/Lea/Flood's SplitMix64: a 64-bit Weyl sequence
//! (the golden-ratio increment) run through a strong avalanche finalizer. It
//! is a few lines, needs no dependency, and passes the statistical tests that
//! matter here — nothing in this crate is doing cryptography, and everything
//! it drives has to be reproducible from a seed.
//!
//! [`SplitMix64::at`] is the *positional* form: a stream addressed by a seed
//! plus up to three coordinates, so a value depends on WHERE it is asked for
//! and not on how many values were drawn before it. That is what lets the
//! inpainter's search be identical whatever order its targets are visited in
//! (`blend::dissolve_threshold` is the crate's other positional hash, and the
//! precedent for the idea).
//!
//! The generator is Blood's (`blood/rng.blood`, under the same names); this module is its Rust face.

use crate::blood;

/// SplitMix64: 64 bits of state, one Weyl step and a finalizer per draw.
pub struct SplitMix64(u64);

impl SplitMix64 {
    /// A stream seeded directly with `seed`. Successive draws depend on the
    /// number of draws before them, so this is for a sequential walk (the
    /// noise filter's row-major sweep).
    pub fn new(seed: u64) -> Self {
        SplitMix64(seed)
    }

    /// Where the stream stands, for a Blood kernel that goes on drawing from it.
    pub(crate) fn state(&mut self) -> &mut u64 {
        &mut self.0
    }

    /// A stream addressed by `seed` and up to three coordinates.
    pub fn at(seed: u64, a: u64, b: u64, c: u64) -> Self {
        let mut state = 0;
        blood::rng_at(seed, a, b, c, &mut state);
        SplitMix64(state)
    }

    /// The next 64 bits.
    pub fn next_u64(&mut self) -> u64 {
        let mut out = 0;
        blood::rng_next_u64(&mut self.0, &mut out);
        out
    }

    /// Uniform in [0, 1), built from the top 24 bits.
    pub fn next_unit_f32(&mut self) -> f32 {
        let mut out = 0.0;
        blood::rng_next_unit_f32(&mut self.0, &mut out);
        out
    }

    /// Uniform in [0, 1), built from the top 53 bits: every value is an exact
    /// binary64 (the Art History Brush's and the brush dynamics' draws).
    pub fn next_unit_f64(&mut self) -> f64 {
        let mut out = 0.0;
        blood::rng_next_unit_f64(&mut self.0, &mut out);
        out
    }

    /// Uniform in `0..n`, or 0 when `n` is 0.
    pub fn below(&mut self, n: usize) -> usize {
        let mut out = 0;
        blood::rng_below(&mut self.0, n, &mut out);
        out
    }
}
