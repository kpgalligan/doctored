//! Numeric policy for the single PatchMatch implementation. Byte evaluation
//! retains its shipped rounding and integer SSD; typed evaluation carries native
//! code-value f32 RGB through every pyramid level and vote, with f64 distances.
//! A typed solve never borrows a byte search image or quantizes an intermediate.
//!
//! Byte specialization retains every legacy rounding.
//!
//! The policy is `blood/inpaint_sample.blood`'s; a sample type here names the kernels made for it.

use crate::blood;

/// A sample type the healing kernels are made for. Each answers its export's status.
pub(crate) trait Sample: Copy {
    /// `blood/inpaint_em.blood`.
    #[allow(clippy::too_many_arguments)]
    fn inpaint(
        sizes: &[usize],
        rgb: &mut [Self],
        hole: &[bool],
        data: &[bool],
        permitted: &[bool],
        region: &mut [u8],
        sdf: &mut [f32],
        measured: bool,
        ring: f32,
        seed: u64,
        lift: usize,
        most: u64,
        searched: &mut u64,
        job: u64,
    ) -> i32;
    /// `blood/spot_heal_type.blood`, Proximity Match.
    #[allow(clippy::too_many_arguments)]
    fn proximity(
        sizes: &[usize],
        rgb: &[Self],
        hole: &[bool],
        data: &[bool],
        permitted: &[bool],
        source: &mut [Self],
        region: &mut [u8],
        sdf: &mut [f32],
        measured: bool,
        band: f32,
        ring: f32,
        job: u64,
    ) -> i32;
    /// `blood/spot_heal_type.blood`, Create Texture.
    #[allow(clippy::too_many_arguments)]
    fn texture(
        sizes: &[usize],
        rgb: &[Self],
        hole: &[bool],
        data: &[bool],
        permitted: &[bool],
        solid: &[bool],
        source: &mut [Self],
        region: &mut [u8],
        sdf: &mut [f32],
        measured: bool,
        band: f32,
        tile: usize,
        detrend: u32,
        seed: u64,
        job: u64,
    ) -> i32;
}

macro_rules! kernels {
    ($sample:ty, $inpaint:ident, $proximity:ident, $texture:ident) => {
        impl Sample for $sample {
            fn inpaint(
                sizes: &[usize],
                rgb: &mut [Self],
                hole: &[bool],
                data: &[bool],
                permitted: &[bool],
                region: &mut [u8],
                sdf: &mut [f32],
                measured: bool,
                ring: f32,
                seed: u64,
                lift: usize,
                most: u64,
                searched: &mut u64,
                job: u64,
            ) -> i32 {
                blood::$inpaint(
                    sizes, rgb, hole, data, permitted, region, sdf, measured, ring, seed, lift,
                    most, searched, job,
                )
            }
            fn proximity(
                sizes: &[usize],
                rgb: &[Self],
                hole: &[bool],
                data: &[bool],
                permitted: &[bool],
                source: &mut [Self],
                region: &mut [u8],
                sdf: &mut [f32],
                measured: bool,
                band: f32,
                ring: f32,
                job: u64,
            ) -> i32 {
                blood::$proximity(
                    sizes, rgb, hole, data, permitted, source, region, sdf, measured, band, ring,
                    job,
                )
            }
            fn texture(
                sizes: &[usize],
                rgb: &[Self],
                hole: &[bool],
                data: &[bool],
                permitted: &[bool],
                solid: &[bool],
                source: &mut [Self],
                region: &mut [u8],
                sdf: &mut [f32],
                measured: bool,
                band: f32,
                tile: usize,
                detrend: u32,
                seed: u64,
                job: u64,
            ) -> i32 {
                blood::$texture(
                    sizes, rgb, hole, data, permitted, solid, source, region, sdf, measured, band,
                    tile, detrend, seed, job,
                )
            }
        }
    };
}

kernels!(u8, inpaint_u8, proximity_u8, texture_u8);
kernels!(f32, inpaint_f32, proximity_f32, texture_f32);
