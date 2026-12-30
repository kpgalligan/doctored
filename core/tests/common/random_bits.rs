//! Seeded inputs for the tests that hold a Blood kernel to the Rust it replaced (`blood_*.rs`).

/// SplitMix64.
pub struct Random(pub u64);

/// Floats where a kernel branches, rounds or loses a sign, and the ones no pixel should hold.
pub const EDGES: [f32; 31] = [
    0.0,
    -0.0,
    1.0,
    0.5,
    0.25,
    0.499_999_97,
    0.500_000_06,
    0.999_999_94,
    1.000_000_1,
    1.0 / 255.0,
    127.0 / 255.0,
    128.0 / 255.0,
    254.0 / 255.0,
    1.0 / 65535.0,
    32767.0 / 65535.0,
    32768.0 / 65535.0,
    65534.0 / 65535.0,
    1.0e-7,
    1.0e-20,
    1.0e-40,
    -1.0,
    -0.25,
    2.0,
    65504.0,
    f32::MAX,
    f32::INFINITY,
    f32::NEG_INFINITY,
    f32::NAN,
    // A signaling NaN, one with a payload and a negative one.
    f32::from_bits(0x7F80_0001),
    f32::from_bits(0x7FC1_2345),
    f32::from_bits(0xFFC0_0000),
];

impl Random {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// In [0, 1).
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / 16_777_216.0
    }

    /// A pixel component: an 8-bit code, a 16-bit code, any value in [0, 1), one past the range,
    /// or an edge.
    pub fn component(&mut self) -> f32 {
        match self.below(8) {
            0 | 1 => self.below(256) as f32 / 255.0,
            2 | 3 => self.below(65536) as f32 / 65535.0,
            4 | 5 => self.unit(),
            6 => self.unit() * 8.0 - 2.0,
            _ => EDGES[self.below(EDGES.len())],
        }
    }

    pub fn components<const N: usize>(&mut self) -> [f32; N] {
        std::array::from_fn(|_| self.component())
    }
}

/// The value's bits, every NaN as one: which NaN an operation on two answers is the compiler's
/// choice (Rust's own differs between optimization levels), and no document stores one.
pub fn bit(v: f32) -> u32 {
    if v.is_nan() {
        f32::NAN.to_bits()
    } else {
        v.to_bits()
    }
}

/// [`bit`] of each value: equality here is equality of what would be stored.
pub fn bits<const N: usize>(v: [f32; N]) -> [u32; N] {
    v.map(bit)
}

/// [`bit`] in f64.
pub fn bit64(v: f64) -> u64 {
    if v.is_nan() { f64::NAN } else { v }.to_bits()
}

/// [`bits`] in f64.
pub fn bits64<const N: usize>(v: [f64; N]) -> [u64; N] {
    v.map(bit64)
}
