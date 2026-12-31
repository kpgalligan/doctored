//! The ICC profiles, for `core/tests/blood_icc_{files,colours}.rs`: each through its own adapter under plain types.

use crate::blood;
use crate::icc::{self, IccBytes, IccProfile};
use crate::icc_intent::{ColorPipeline, DocumentPcs};
use crate::icc_lut::{self, LutPipeline, PcsEncoding, PcsSpace, ProofProfile, StageRecord};
use crate::icc_transform::{Curve, CurveRecord, MatrixTrc, ToneEncoder};

/// One stage of a table as it was read.
#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Curves(Vec<Curve>),
    Matrix([f64; 12]),
    Clut {
        grid: Vec<usize>,
        outputs: usize,
        data: Vec<f32>,
    },
}

/// A table's stages, and its `bytes`, `plain_grid` and `clut_grid`.
pub type Table = (Vec<Stage>, u64, Option<usize>, Option<usize>);

pub fn table(pipeline: &LutPipeline) -> Table {
    let held = pipeline.held();
    let curve = |record: &CurveRecord| {
        let at = record.at as usize;
        Curve::of(record, held.tones[at..at + record.len as usize].to_vec())
    };
    let stage = |s: &StageRecord| match s.kind {
        0 => {
            let first = s.first as usize;
            let curves = &held.curves[first..first + s.count as usize];
            Stage::Curves(curves.iter().map(curve).collect())
        }
        1 => Stage::Matrix(s.matrix),
        _ => Stage::Clut {
            grid: s.grid[..s.inputs as usize]
                .iter()
                .map(|&g| g as usize)
                .collect(),
            outputs: s.outputs as usize,
            data: held.samples[s.at as usize..(s.at + s.len) as usize].to_vec(),
        },
    };
    (
        pipeline.stages().iter().map(stage).collect(),
        pipeline.bytes(),
        pipeline.plain_grid(),
        pipeline.clut_grid(),
    )
}

pub fn lone_table(
    data: &[u8],
    input: Option<PcsSpace>,
    output: PcsSpace,
) -> Result<(LutPipeline, Option<PcsEncoding>), String> {
    match input {
        None => icc_lut::transform_table(data, output).map(|table| (table, None)),
        Some(input) => {
            icc_lut::abstract_table(data, input, output).map(|(table, e)| (table, Some(e)))
        }
    }
}

pub fn proof_refusal(profile: &ProofProfile, bytes: &[u8]) -> Option<String> {
    profile.proof_refusal(bytes)
}

/// `None` for bytes that are no profile.
pub fn missing_table(bytes: &[u8]) -> Option<String> {
    IccBytes::new(bytes).map(|view| icc_lut::missing_table_refusal(&view))
}

/// A profile's declared length and the tags `sigs`.
pub fn tags<'a>(bytes: &'a [u8], sigs: &[[u8; 4]]) -> Option<(usize, Vec<Option<&'a [u8]>>)> {
    let view = IccBytes::new(bytes)?;
    let tags = sigs.iter().map(|sig| view.tag(sig)).collect();
    Some((view.declared_len(), tags))
}

pub fn xyz(data: &[u8]) -> Option<[f64; 3]> {
    icc::xyz(data)
}

pub fn curve(data: &[u8]) -> Option<Curve> {
    icc::curve(data)
}

/// A curve at `x`, and its formula alone.
pub fn evaluated(curve: &Curve, x: f64) -> [f64; 2] {
    let (record, table) = curve.lent();
    let mut raw = 0.0;
    blood::icc_curve(&[record], table, x, true, &mut raw);
    [curve.eval(x), raw]
}

/// What a model answers of itself: its Exposure exponents, and those of a profile that may fail the precision check.
pub fn exponents(model: &MatrixTrc) -> ([f64; 3], Option<[f64; 3]>) {
    (model.effective_gammas(), model.exposure_domain())
}

/// The failing profile's exponents whether or not the model fails.
pub fn failing_exponents(model: &MatrixTrc) -> [f64; 3] {
    let mut out = [0.0; 3];
    blood::icc_gammas(&model.curves().0, true, &mut out);
    out
}

pub fn decoded(model: &MatrixTrc, rgb: [f32; 3]) -> ([f64; 3], [f32; 3]) {
    (model.decode_rgb(rgb), model.to_pcs_xyz(rgb))
}

pub fn combined(source: &MatrixTrc, destination: &MatrixTrc) -> [[f64; 3]; 3] {
    source.combined_with(destination)
}

/// The threshold encoder at `linear`, as codes in [0, 1] and as bytes.
pub fn toned(model: &MatrixTrc, linear: &[[f64; 3]]) -> Vec<([f32; 3], [u8; 3])> {
    let encoder = ToneEncoder::new(model);
    let bytes = |v: &[f64; 3]| std::array::from_fn(|c| encoder.channel(c, v[c] as f32));
    linear.iter().map(|v| (encoder.rgb(*v), bytes(v))).collect()
}

pub fn transform_color(transform: &crate::icc_transform::Transform, rgb: [u8; 3]) -> [u8; 3] {
    transform.color(rgb)
}

pub fn linear(pipeline: &ColorPipeline, rgb: [f32; 3]) -> Option<[f64; 3]> {
    pipeline.linear(rgb)
}

/// The document's bridge to the PCS and back, or why there is none.
pub struct Bridge(DocumentPcs);

impl Bridge {
    pub fn new(profile: &IccProfile) -> Result<Self, String> {
        DocumentPcs::new(profile).map(Bridge)
    }

    pub fn to_xyz(&self, rgb: [f64; 3]) -> [f64; 3] {
        self.0.to_xyz(rgb)
    }

    pub fn from_xyz(&self, xyz: [f64; 3]) -> [f32; 3] {
        self.0.from_xyz(xyz)
    }
}
