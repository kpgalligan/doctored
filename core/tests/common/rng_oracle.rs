//! The Rust kernel `blood/rng.blood` replaced, kept as its oracle: the core's own code as it
//! stood.

/// SplitMix64: 64 bits of state, one Weyl step and a finalizer per draw.
pub struct SplitMix64(u64);

impl SplitMix64 {
    /// A stream seeded directly with `seed`. Successive draws depend on the
    /// number of draws before them, so this is for a sequential walk (the
    /// noise filter's row-major sweep).
    pub fn new(seed: u64) -> Self {
        SplitMix64(seed)
    }

    /// A stream addressed by `seed` and up to three coordinates.
    ///
    /// The three multipliers are the SplitMix64 increment and its two
    /// finalizer constants — odd, high-entropy, and already known to scatter
    /// well in this generator's own mixing. One multiply each is enough
    /// because the strong finalizer inside [`Self::next_u64`] does the real
    /// work; the multiply only has to make neighbouring coordinates land in
    /// unrelated parts of the state space, which a shift-and-xor of small
    /// integers would not.
    pub fn at(seed: u64, a: u64, b: u64, c: u64) -> Self {
        SplitMix64(
            seed ^ a.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ b.wrapping_mul(0xBF58_476D_1CE4_E5B9)
                ^ c.wrapping_mul(0x94D0_49BB_1331_11EB),
        )
    }

    /// The next 64 bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1), built from the top 24 bits.
    pub fn next_unit_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Uniform in [0, 1), built from the top 53 bits: every value is an exact
    /// binary64 (the Art History Brush's and the brush dynamics' draws).
    pub fn next_unit_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Uniform in `0..n`, or 0 when `n` is 0.
    ///
    /// A plain modulo, so values below `2^64 % n` are very slightly more
    /// likely: at the sizes this is used for (an origin list of at most a
    /// million entries) the bias is under one part in 10^13 and no caller
    /// cares — a rejection loop would buy nothing but a branch that could
    /// spin.
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        (self.next_u64() % n as u64) as usize
    }
}
