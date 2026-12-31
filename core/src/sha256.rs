//! FIPS 180-4 SHA-256, the tile pool's content key (13C-1, `tile_pool`) and
//! the skeleton's integrity digest (`pool_skeleton`). A leaf: it imports
//! nothing from the crate.
//!
//! Why a hand-written digest rather than a dependency: the pool needs one
//! collision-resistant 256-bit hash and nothing else from a cryptography
//! crate, the algorithm is a page of integer arithmetic, and the known-answer
//! vectors of FIPS 180-4 (and NIST's example values) pin it completely
//! (`tests/tile_pool.rs`). A content key is not a secret, so constant time is
//! not a requirement.
//!
//! [`Sha256`] is streaming (`update` any number of times, then `finish`);
//! [`digest`] is the one-shot form. A message is processed in 64-byte blocks;
//! `update` keeps at most one partial block. The hashing is Blood's (`blood/sha256.blood`).

use crate::blood;

/// A streaming SHA-256.
#[repr(C)]
#[derive(Clone)]
pub struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    filled: usize,
    /// Message length in bytes so far.
    length: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    pub fn new() -> Self {
        let mut hasher = Self {
            state: [0; 8],
            block: [0; 64],
            filled: 0,
            length: 0,
        };
        blood::sha256_new(&mut hasher);
        hasher
    }

    /// Appends `data` to the message.
    pub fn update(&mut self, data: &[u8]) {
        blood::sha256_update(self, data);
    }

    /// The digest of everything `update` was given: the message, a 1 bit,
    /// zeros to 56 mod 64 bytes, then the message length in bits, big-endian
    /// (FIPS 180-4, 5.1.1).
    pub fn finish(mut self) -> [u8; 32] {
        let mut out = [0_u8; 32];
        blood::sha256_finish(&mut self, &mut out);
        out
    }
}

/// The one-shot digest of `data`.
pub fn digest(data: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.finish()
}
