//! Continuous encoding through the shared ICC forward curve evaluator.
//! Legacy ToneEncoder retains its 255 midpoint thresholds. This encoder samples
//! that SAME forward evaluator at 65537 encoded positions, searches the enclosing
//! linear-value interval, and interpolates its encoded coordinate. There is no
//! second curve formula or analytic curve inverter. The encoded interpolation
//! uncertainty is bounded by one grid interval (1/65536), before f32 rounding;
//! it is distinct from the existing 2e-6 compositor arithmetic gate.
//!
//! The interval search starts from a bucket index: `starts[c][b]` is
//! where the binary search over the whole table would cross `b / 4096`, so a
//! value in bucket `b` searches only `starts[b]..starts[b + 1]` and finds the
//! SAME upper index — every output bit is unchanged (`rgb_reference`, the
//! former body, is the test oracle) for 49 KB beside the 1.5 MB tables. It is
//! an index into the forward samples, not a LUT of encoded values and not an
//! inverse curve. It is there for speed: a call measured ~20 ns against ~90 ns
//! for the whole-table search, and the jobs probe's 2400 × 1600 float
//! thumbnail miss 107.6 ms against 1,084.5 / 1,038.6 ms without it.
//!
//! `icc_precision.rs` specializes the shared forward curve evaluator for continuous encoding and
//! exact model identity, preserving the old byte thresholds and approximate equality.
//!
//! The precision check, the tables and every colour through them are Blood's (`blood/icc_precision.blood`); the types, their
//! memory and its accounting are here.

use super::{Curve, MatrixTrc};
use crate::blood;
use crate::blood_host::refusable;
use crate::resources::Inventory;
use std::sync::Arc;

const INTERVALS: usize = 65536;
/// Buckets of the search index over [0, 1]. A power of two, so `v * 4096`
/// and `b / 4096` are exact in f64 and a bucket's bounds are exactly the
/// values `starts` was built from.
const INDEX_BUCKETS: usize = 4096;
/// The three forward tables (f64) and their three bucket indexes (u32).
pub const ENCODER_PAYLOAD_BYTES: u64 =
    ((INTERVALS + 1) * 3 * 8 + (INDEX_BUCKETS + 1) * 3 * 4) as u64;

impl MatrixTrc {
    /// Exact numeric model identity, independent of names/metadata and the
    /// legacy approximate-equivalence tolerances. No epsilon hides a typed edit.
    pub fn exact_eq(&self, other: &Self) -> bool {
        self.to_pcs == other.to_pcs
            && self.trc == other.trc
            && self.precision_compatible == other.precision_compatible
    }
    /// Refuses a model nothing may be encoded into.
    pub fn validate_precision(&self) -> Result<(), String> {
        let (curves, [r, g, b]) = self.curves();
        refusable(|refusal| {
            blood::icc_validate(&curves, r, g, b, self.precision_compatible, refusal)
        })
        .map(|_| ())
    }
    fn payload_bytes(&self) -> u64 {
        self.trc
            .iter()
            .map(|curve| match curve {
                Curve::Sampled(v) => v.capacity() as u64 * 2,
                _ => 0,
            })
            .sum()
    }
}

#[derive(Clone)]
pub struct PrecisionToneEncoder {
    tables: Arc<[Vec<f64>; 3]>,
    /// `starts[c][b] = tables[c].partition_point(|&x| x < b / INDEX_BUCKETS)`
    /// for `b` in `0..=INDEX_BUCKETS`.
    starts: Arc<[Vec<u32>; 3]>,
}
impl PrecisionToneEncoder {
    pub fn new(destination: &MatrixTrc) -> Result<Self, String> {
        destination.validate_precision()?;
        let mut tables: [Vec<f64>; 3] = std::array::from_fn(|_| Vec::new());
        let mut starts: [Vec<u32>; 3] = std::array::from_fn(|_| Vec::new());
        for ((table, start), curve) in tables.iter_mut().zip(&mut starts).zip(&destination.trc) {
            table
                .try_reserve_exact(INTERVALS + 1)
                .map_err(|_| "could not allocate high-depth ICC encoding table")?;
            start
                .try_reserve_exact(INDEX_BUCKETS + 1)
                .map_err(|_| "could not allocate high-depth ICC encoding table")?;
            table.resize(INTERVALS + 1, 0.0);
            start.resize(INDEX_BUCKETS + 1, 0);
            let (record, samples) = curve.lent();
            refusable(|refusal| {
                blood::icc_encoder_fill(&[record], samples, table, start, refusal)
            })?;
        }
        Ok(Self {
            tables: Arc::new(tables),
            starts: Arc::new(starts),
        })
    }
    pub fn scratch_bytes() -> u64 {
        ENCODER_PAYLOAD_BYTES + 4096
    }
    /// The tables and their indexes as they cross.
    pub(crate) fn lent(&self) -> ([&[f64]; 3], [&[u32]; 3]) {
        (
            self.tables.each_ref().map(Vec::as_slice),
            self.starts.each_ref().map(Vec::as_slice),
        )
    }

    /// `linear` encoded through the forward tables, bit for bit as [`Self::rgb_reference`] does.
    pub fn rgb(&self, linear: [f64; 3]) -> [f32; 3] {
        let ([r, g, b], [r_starts, g_starts, b_starts]) = self.lent();
        let mut out = [0.0; 3];
        blood::icc_encode_rgb(r, g, b, r_starts, g_starts, b_starts, &linear, &mut out);
        out
    }

    /// A PCS XYZ colour encoded into `model`, whose encoder this is.
    pub(crate) fn encode_pcs(&self, model: &MatrixTrc, xyz: [f64; 3]) -> [f32; 3] {
        let ([r, g, b], [r_starts, g_starts, b_starts]) = self.lent();
        let rows = model.pcs_rows();
        let mut out = [0.0; 3];
        blood::icc_encode_pcs(rows, r, g, b, r_starts, g_starts, b_starts, &xyz, &mut out);
        out
    }
    /// The former [`Self::rgb`] verbatim — the binary search over the whole
    /// table — kept as the bit-exactness oracle for the bucket index
    /// (`tests/precision_icc_math.rs`). Not for production callers.
    #[doc(hidden)]
    pub fn rgb_reference(&self, linear: [f64; 3]) -> [f32; 3] {
        std::array::from_fn(|c| {
            let values = &self.tables[c];
            let v = linear[c].clamp(0.0, 1.0);
            if v <= values[0] {
                return 0.0;
            }
            if v > values[INTERVALS] {
                return 1.0;
            }
            let upper = values.partition_point(|&x| x < v);
            if upper == 0 {
                return 0.0;
            }
            let low = upper - 1;
            let fraction = (v - values[low]) / (values[upper] - values[low]);
            ((low as f64 + fraction) / INTERVALS as f64) as f32
        })
    }
    /// Each channel's slope of encoded value against linear light at diffuse
    /// white (`white_slope`, `blood/icc_precision.blood`).
    pub(crate) fn white_slope(&self) -> [f64; 3] {
        let ([r, g, b], _) = self.lent();
        let mut out = [0.0; 3];
        blood::icc_white_slope(r, g, b, &mut out);
        out
    }
    pub(crate) fn record_resources(&self, inventory: &mut Inventory) {
        inventory.object(&*self.tables, "precision_icc_tables", false);
        for table in &*self.tables {
            inventory.vec(table, "precision_icc_tables", false);
        }
        inventory.object(&*self.starts, "precision_icc_tables", false);
        for start in &*self.starts {
            inventory.vec(start, "precision_icc_tables", false);
        }
    }
}

/// An authored colour's LINEAR components in a destination's primaries: the
/// source's own curves, then the combined source → destination matrix. The
/// ONE statement of that rule — [`PrecisionTransform::linear`] routes through
/// it, a float document's sRGB Fill ink (`float_paint`) reads it there, and a
/// float document's layer-style colours (`style_float`) hold one directly.
#[derive(Clone)]
pub(crate) struct LinearInk {
    source: MatrixTrc,
    matrix: [[f64; 3]; 3],
}

impl LinearInk {
    pub(crate) fn new(source: &MatrixTrc, destination: &MatrixTrc) -> Self {
        Self {
            source: source.clone(),
            matrix: source.combined_with(destination),
        }
    }

    /// `profile`'s own decode and nothing else: an EXACT identity matrix, so
    /// each component is its curve's value bit for bit — the ink of a colour
    /// already in `profile`'s numbers (`float_paint`'s document space, and a
    /// style colour on a document `MatrixTrc::approx_eq` calls sRGB).
    pub(crate) fn decoding(profile: &MatrixTrc) -> Self {
        Self {
            source: profile.clone(),
            matrix: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        }
    }

    /// `rgb` decoded through the source's curves, then carried into the
    /// destination's LINEAR components by the combined matrix.
    pub(crate) fn linear(&self, rgb: [f32; 3]) -> [f64; 3] {
        let (curves, [r, g, b]) = self.source.curves();
        let mut out = [0.0; 3];
        blood::icc_ink(&curves, r, g, b, &self.matrix, &rgb, &mut out);
        out
    }

    /// `rgb` taken as LINEAR components already (no source decode), carried
    /// into the destination's linear components by the same combined matrix
    /// — a 32-bit float document's type and shape colour, whose stored
    /// numbers Photoshop 26.10.0 renders as linear light (H-raw;
    /// `artwork_render`).
    pub(crate) fn undecoded(&self, rgb: [f32; 3]) -> [f64; 3] {
        let mut out = [0.0; 3];
        blood::pcs_to_linear(&self.matrix, &rgb.map(f64::from), &mut out);
        out
    }
}

/// Prepared conversion reusing MatrixTrc's continuous decoder/combined matrix
/// and the forward encoding table above. Normalized source alpha is external.
pub struct PrecisionTransform {
    ink: LinearInk,
    encoder: Option<PrecisionToneEncoder>,
}
impl PrecisionTransform {
    pub fn prepare_scratch_bytes(source: &MatrixTrc, destination: &MatrixTrc) -> u64 {
        source.payload_bytes()
            + if source.exact_eq(destination) {
                0
            } else {
                PrecisionToneEncoder::scratch_bytes()
            }
            + 4096
    }
    /// Only the DESTINATION is validated, and only when it is encoded into:
    /// the source is decoded through `Curve::eval`, which is finite
    /// and in [0, 1] for every model the parser builds, so a source keeps the
    /// parser's repairs (gamma 0 reads linear, a falling table its running
    /// maximum) exactly as the byte `Transform` decodes it. An exact identity
    /// encodes nothing and so validates nothing.
    pub fn new(source: &MatrixTrc, destination: &MatrixTrc) -> Result<Self, String> {
        Ok(Self {
            ink: LinearInk::new(source, destination),
            encoder: if source.exact_eq(destination) {
                None
            } else {
                Some(PrecisionToneEncoder::new(destination)?)
            },
        })
    }
    pub fn color(&self, rgb: [f32; 3]) -> [f32; 3] {
        let Some(encoder) = &self.encoder else {
            return rgb;
        };
        let (curves, [r, g, b]) = self.ink.source.curves();
        let ([r_table, g_table, b_table], [r_starts, g_starts, b_starts]) = encoder.lent();
        let mut out = [0.0; 3];
        blood::icc_convert_typed(
            &curves,
            r,
            g,
            b,
            &self.ink.matrix,
            r_table,
            g_table,
            b_table,
            r_starts,
            g_starts,
            b_starts,
            &rgb,
            &mut out,
        );
        out
    }
    /// `rgb` decoded through the source's own curves, then carried into the
    /// destination's LINEAR components by the combined matrix — the half of
    /// [`Self::color`] before its encode. A float document's sRGB ink
    /// (`float_paint`) stops here: its samples are linear light.
    pub fn linear(&self, rgb: [f32; 3]) -> [f64; 3] {
        self.ink.linear(rgb)
    }
    /// `rgb` as linear source components carried into the destination's
    /// linear components by the combined matrix, with no decode — the H-raw
    /// colour of a float document's type and shape (`LinearInk::undecoded`).
    pub fn undecoded(&self, rgb: [f32; 3]) -> [f64; 3] {
        self.ink.undecoded(rgb)
    }
    pub(crate) fn record_resources(&self, inventory: &mut Inventory) {
        self.ink.source.record_resources(inventory);
        if let Some(encoder) = &self.encoder {
            encoder.record_resources(inventory);
        }
    }
    pub fn retained_bytes(&self) -> u64 {
        let mut inventory = Inventory::default();
        self.record_resources(&mut inventory);
        inventory.unique_bytes()
    }
}
