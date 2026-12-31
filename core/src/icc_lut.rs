//! ICC **LUT** profiles: the v2 `mft1`/`mft2` and v4 `mAB `/`mBA ` tag types
//! parsed into one uniform [`LutPipeline`], and the [`ProofProfile`] a soft
//! proof, a gamut check or a LUT-destination conversion reads them through.
//! The matrix/TRC model stays in `icc_transform`; the intents, the black
//! point and the general src→dst pipeline are `icc_intent`.
//!
//! # What this parser models, and what it refuses
//!
//! A profile of class `scnr`, `mntr`, `prtr` or `spac` whose data colour
//! space is `RGB `, `GRAY` or `CMYK`, carrying at least one of `A2B0..2` /
//! `B2A0..2` as `mft1`, `mft2`, `mAB ` or `mBA ` — which is every CMYK press
//! profile Adobe ships, the ColorSync generic CMYK profile, and the v4 RGB
//! profiles under `/Library/Application Support/Adobe/Color/Profiles`. A
//! `GRAY` profile is modelled from its `kTRC` alone (`Y = kTRC(g)`,
//! chromaticity D50), which is what a Gray profile IS; a Gray profile with
//! only A2B tables is refused.
//!
//! Refused, each with a `refusal` sentence naming what the profile really
//! is so a host can say WHY rather than reporting a bare failure — checked in
//! the order class, data colour space, PCS, tables: a named-colour profile
//! (`nmcl`, a list of colours), a device link (`link`) or abstract profile
//! (`abst`, each a transform), any other non-pixel class; an `nCLR`
//! separation space (named by its colourant count, `4CLR` included) or any
//! other space but RGB, Gray and CMYK; an `mpet` (multiProcessElements)
//! typed `A2Bx`/`B2Ax`; a profile whose only tables are the floating-point
//! `D2B0..3` / `B2D0..3` (the first one found is named); and a CLUT whose
//! decoded samples would exceed `MAX_CLUT_BYTES`. These are the Phase 11C
//! boundary: each needs its own fixture set and its own reference-CMS
//! comparison before it can be believed, and half-believing one is how a
//! proof lies.
//!
//! # The PCS encodings
//!
//! A table's numbers are integers; what they MEAN depends on the tag type,
//! and getting this wrong shifts every proofed colour:
//!
//! | tag | PCS Lab | PCS XYZ |
//! |---|---|---|
//! | `mft1` (8-bit) | `L = 100·x`, `a = 255·x − 128` | u1Fixed15 |
//! | `mft2` (16-bit) | the v2 LEGACY encoding: `L = 100·x·65535/65280` | u1Fixed15 |
//! | `mAB `/`mBA ` | the v4 encoding: `L = 100·x`, `a = 255·x − 128` | u1Fixed15 |
//!
//! (`x` is the raw integer divided by its own maximum, so everything below
//! works in [0, 1] and one decode step turns it into real Lab or XYZ.) The
//! v2 legacy 16-bit Lab encoding puts L\* = 100 at 0xFF00 rather than
//! 0xFFFF, a 0.4 % scale — a quarter of an 8-bit code at mid grey, and
//! visible as a systematic lightness drift in a round trip that ignores it.
//!
//! # Interpolation
//!
//! Tetrahedral for a 3-input CLUT (the PCS→device direction of every RGB and
//! CMYK profile), multilinear otherwise. Tetrahedral is what every shipping
//! CMM uses on three inputs: it reads four corners instead of eight, and on
//! the near-diagonal ramps a grey axis is made of it is visibly smoother
//! than trilinear, whose eight-corner average rounds the neutral axis off.
//! A 4-input CLUT (CMYK→PCS) has no equally standard simplex decomposition,
//! so it takes the 16-corner multilinear read.
//!
//! `icc_lut` parses v2 `mft1`/`mft2` and v4 `mAB `/`mBA ` into ONE staged `LutPipeline` (curves /
//! 3x3 matrix / CLUT), holds the `ProofProfile` a proof or a LUT conversion reads, and owns the
//! PCS-encoding table (`mft1` and `mAB `/`mBA ` use the modern Lab encoding, `mft2` the v2 LEGACY
//! 16-bit one where L* = 100 sits at 0xFF00) plus the ONE Lab/XYZ pair and dE76. A 3-input CLUT is
//! TETRAHEDRAL and everything else multilinear; the simplex weights are the fractions THEMSELVES in
//! descending order, never their differences (the difference form is not exact at a cube corner,
//! which a 33-point press table hides and a two-point one exposes — that is how the bug was found).
//! Refused with a sentence naming what the profile really is, checked class → data space → PCS →
//! tables: a named-colour (`nmcl`, a list of colours), device-link or abstract class (a
//! transform) or any other non-pixel class, an `nCLR` space (named by its colourant count) or any
//! other space but RGB/Gray/CMYK, an `mpet`-typed `A2Bx`/`B2Ax`, a floating-point-only profile
//! (`missing_table_refusal` names the first `D2B0..3`/`B2D0..3` it finds through
//! `floating_point_tag` — shared with `icc_lookup`), a CLUT past `MAX_CLUT_BYTES`. A parsed profile
//! holding one direction only cannot be proofed: `ProofProfile::proof_refusal` names the missing
//! A2B/B2A table and its floating-point twin.
//!
//! All of it is Blood's: the parsing and its refusals, sentences included, in `blood/icc_lut_parse.blood`, the rest in
//! `blood/icc_lut.blood`. Here are the types the core reads, a profile's name, and the memory: a parsed profile is its [`Facts`]
//! and the four lists of [`Held`], which Blood sizes in a first pass and fills in a second.

use std::sync::Arc;

use crate::blood;
use crate::blood_host::refusable;
use crate::icc::IccBytes;
use crate::icc_intent::RenderingIntent;
use crate::icc_transform::{Curve, CurveRecord};

/// The most device channels a LUT may take. Four is CMYK, the widest of the
/// three device spaces this build models; every `nCLR` separation space is
/// refused by its data colour space before any table is read.
pub const MAX_DEVICE_CHANNELS: usize = 4;

/// The ICC PCS white, D50, as the `wtpt` of every profile whose PCS is D50
/// already states it. Used for absolute-colorimetric scaling and BPC.
pub const D50: [f64; 3] = [0.9642, 1.0, 0.8249];

/// A profile's device colour space — the three this build models.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceSpace {
    Rgb,
    Gray,
    Cmyk,
}

impl DeviceSpace {
    pub fn channels(self) -> usize {
        match self {
            DeviceSpace::Rgb => 3,
            DeviceSpace::Gray => 1,
            DeviceSpace::Cmyk => 4,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            DeviceSpace::Rgb => "rgb",
            DeviceSpace::Gray => "gray",
            DeviceSpace::Cmyk => "cmyk",
        }
    }

    fn from_code(code: u32) -> DeviceSpace {
        [DeviceSpace::Rgb, DeviceSpace::Gray, DeviceSpace::Cmyk][code as usize]
    }
}

/// Which profile connection space a table's PCS side speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PcsSpace {
    Lab,
    Xyz,
}

impl PcsSpace {
    /// The space at a code's place here, if it has one.
    pub(crate) fn from_code(code: u32) -> Option<PcsSpace> {
        [PcsSpace::Lab, PcsSpace::Xyz].get(code as usize).copied()
    }

    pub fn name(self) -> &'static str {
        match self {
            PcsSpace::Lab => "lab",
            PcsSpace::Xyz => "xyz",
        }
    }
}

/// How one table encodes its PCS side (module doc's table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PcsEncoding {
    /// `L = 100·x`, `a = b = 255·x − 128` — the v4 and the 8-bit v2 form.
    LabModern,
    /// The v2 legacy 16-bit form, where 100 sits at 0xFF00.
    LabLegacy16,
    /// u1Fixed15: `XYZ = 65535·x / 32768`.
    Xyz,
}

impl PcsEncoding {
    fn from_code(code: u32) -> PcsEncoding {
        [
            PcsEncoding::LabModern,
            PcsEncoding::LabLegacy16,
            PcsEncoding::Xyz,
        ][code as usize]
    }

    /// One normalized PCS triple as real units — Lab (L\* in [0, 100], a/b
    /// in [−128, 127]) or XYZ.
    pub fn decode(self, x: [f64; 3]) -> [f64; 3] {
        self.mapped(x, false)
    }

    /// The inverse of [`PcsEncoding::decode`], clamped into [0, 1] because a
    /// table index outside its own range describes nothing.
    pub fn encode(self, v: [f64; 3]) -> [f64; 3] {
        self.mapped(v, true)
    }

    fn mapped(self, v: [f64; 3], back: bool) -> [f64; 3] {
        let mut out = [0.0; 3];
        blood::icc_pcs(self as u32, &v, back, &mut out);
        out
    }
}

// ------------------------------------------------------------ Lab and XYZ --

/// CIE Lab (D50) from PCS XYZ. The ONE Lab⇄XYZ pair in this module; `lab.rs`
/// is the 8-bit Lab READOUT and is a different question (its own
/// rounding, its own byte encoding), which is why it is not routed through
/// here.
pub fn xyz_to_lab(xyz: [f64; 3]) -> [f64; 3] {
    let mut out = [0.0; 3];
    blood::icc_lab(&xyz, false, &mut out);
    out
}

/// PCS XYZ (D50) from CIE Lab — the exact inverse of [`xyz_to_lab`].
pub fn lab_to_xyz(lab: [f64; 3]) -> [f64; 3] {
    let mut out = [0.0; 3];
    blood::icc_lab(&lab, true, &mut out);
    out
}

/// CIE76 ΔE\*ab between two Lab triples — the gamut rule's metric
/// (`soft_proof`), stated here because Lab lives here.
pub fn delta_e76(a: [f64; 3], b: [f64; 3]) -> f64 {
    let mut out = 0.0;
    blood::icc_delta_e76(&a, &b, &mut out);
    out
}

// ------------------------------------------------------- the parsed tables --

/// One stage of a table (`blood/icc_lut.blood` has each field).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StageRecord {
    pub kind: u32,
    pub first: u32,
    pub count: u32,
    pub inputs: u32,
    pub outputs: u32,
    pub width: u32,
    pub grid: [u32; 4],
    pub at: u64,
    pub len: u64,
    pub from: u64,
    pub matrix: [f64; 12],
}

/// One table: its stages, and what it takes and gives.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TableRecord {
    pub first: u32,
    pub count: u32,
    pub inputs: u32,
    pub outputs: u32,
    pub pcs: u32,
    pub present: u32,
}

/// What a profile states beside its tables' contents: A2B0..2 then B2A0..2, its media white and its header's facts.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Facts {
    pub tables: [TableRecord; 6],
    pub media_white: [f64; 3],
    pub device: u32,
    pub pcs: u32,
    pub gray: u32,
    pub major_version: u32,
    pub output_class: u32,
    pub unused: u32,
}

/// A table has five stages at most, and ten curves: an A, a B and an M run. An abstract's matrix makes a sixth stage.
const MOST_STAGES: usize = 6 * 6;
const MOST_CURVES: usize = 6 * 10;

/// What the records index into: every stage, every curve, the curves' samples and the CLUTs'.
#[derive(Debug, Default)]
pub(crate) struct Held {
    pub(crate) stages: Vec<StageRecord>,
    pub(crate) curves: Vec<CurveRecord>,
    pub(crate) tones: Vec<u16>,
    pub(crate) samples: Vec<f32>,
}

impl Held {
    /// What a first pass over `bytes` finds, `pass` handed the stages, the curves, the totals and the refusal it fills; its
    /// samples are read by the second.
    fn read(
        bytes: &[u8],
        pass: impl FnOnce(&mut [StageRecord], &mut [CurveRecord], &mut [usize], u64) -> i32,
    ) -> Result<Held, String> {
        let mut stages = [StageRecord::default(); MOST_STAGES];
        let mut curves = [CurveRecord::default(); MOST_CURVES];
        let mut totals = [0; 4];
        refusable(|refusal| pass(&mut stages, &mut curves, &mut totals, refusal))?;
        let [stage_count, curve_count, tones, samples] = totals;
        let mut held = Held {
            stages: stages[..stage_count].to_vec(),
            curves: curves[..curve_count].to_vec(),
            tones: zeroed(tones)?,
            samples: zeroed(samples)?,
        };
        blood::icc_read_tables(
            bytes,
            &held.stages,
            &held.curves,
            &mut held.tones,
            &mut held.samples,
        );
        Ok(held)
    }
}

fn zeroed<T: Clone + Default>(count: usize) -> Result<Vec<T>, String> {
    let mut out = Vec::new();
    out.try_reserve_exact(count)
        .map_err(|_| "could not allocate a colour table")?;
    out.resize(count, T::default());
    Ok(out)
}

/// A parsed `mft1`, `mft2`, `mAB ` or `mBA ` table as an ordered stage list,
/// evaluated in normalized [0, 1] on both sides. [`LutPipeline::pcs`] says
/// how the PCS side's numbers are encoded.
#[derive(Debug)]
pub struct LutPipeline {
    table: TableRecord,
    held: Arc<Held>,
}

impl LutPipeline {
    pub fn inputs(&self) -> usize {
        self.table.inputs as usize
    }

    pub fn outputs(&self) -> usize {
        self.table.outputs as usize
    }

    /// How this table's PCS side is encoded (module doc).
    pub fn pcs(&self) -> PcsEncoding {
        PcsEncoding::from_code(self.table.pcs)
    }

    /// Its stages, over what [`Self::held`] has.
    pub(crate) fn stages(&self) -> &[StageRecord] {
        let first = self.table.first as usize;
        &self.held.stages[first..first + self.table.count as usize]
    }

    pub(crate) fn held(&self) -> &Held {
        &self.held
    }

    /// Its [`LutPipeline::bytes`], then [`LutPipeline::plain_grid`] and [`LutPipeline::clut_grid`], 0 for none.
    fn facts(&self) -> [u64; 3] {
        let mut out = [0; 3];
        let held = &*self.held;
        blood::icc_table_facts(
            &[self.table],
            &held.stages,
            &held.curves,
            &held.tones,
            &mut out,
        );
        out
    }

    /// Conservative decoded size, for the scratch a pipeline declares.
    pub fn bytes(&self) -> u64 {
        self.facts()[0]
    }

    /// `Some(n)` when the pipeline is curves → ONE 3-input `n³` CLUT →
    /// curves, with no matrix and every curve linear: its
    /// CLUT nodes are then the whole transform at `k / (n − 1)`, so a look
    /// can store them at their own grid (`icc_lookup`).
    pub(crate) fn plain_grid(&self) -> Option<usize> {
        Some(self.facts()[1] as usize).filter(|&n| n > 0)
    }

    /// The largest grid count of the pipeline's 3-input CLUT, if it has one.
    pub(crate) fn clut_grid(&self) -> Option<usize> {
        Some(self.facts()[2] as usize).filter(|&n| n > 0)
    }

    /// The grid a look's table is stored at and the one it reports (`grid`, `blood/icc_lookup.blood`), a device `link`'s or an
    /// abstract's, of at most `most` nodes.
    pub(crate) fn look_grid(&self, link: bool, most: usize) -> [usize; 2] {
        let (held, mut out) = (&*self.held, [0; 2]);
        blood::icc_look_grid(
            &[self.table],
            &held.stages,
            &held.curves,
            &held.tones,
            link,
            most,
            &mut out,
        );
        out
    }

    /// A device link's own nodes, `size`³ of them.
    pub(crate) fn bake_link(&self, size: usize, out: &mut [[f32; 3]]) {
        let held = &*self.held;
        blood::icc_bake_link(
            &[self.table],
            &held.stages,
            &held.curves,
            &held.tones,
            &held.samples,
            size,
            out,
        );
    }

    pub(crate) fn table(&self) -> &TableRecord {
        &self.table
    }

    /// Runs the pipeline. `input` must hold [`LutPipeline::inputs`] values in
    /// [0, 1]; the result holds [`LutPipeline::outputs`] of them.
    pub fn eval(&self, input: &[f64]) -> [f64; MAX_DEVICE_CHANNELS] {
        let mut out = [0.0; MAX_DEVICE_CHANNELS];
        let held = &*self.held;
        blood::icc_table_eval(
            &[self.table],
            &held.stages,
            &held.curves,
            &held.tones,
            &held.samples,
            input,
            &mut out,
        );
        out
    }
}

// ------------------------------------------------------------ the profile --

/// A profile a proof, a gamut check or a LUT conversion can run through:
/// its device space, its media white, and its six possible tables.
///
/// Built by [`ProofProfile::parse`] from ANY profile bytes — unlike
/// `IccProfile`, which stores only what a DOCUMENT's pixels may be
/// interpreted in and therefore refuses Gray and CMYK outright.
#[derive(Debug)]
pub struct ProofProfile {
    name: String,
    facts: Box<Facts>,
    held: Arc<Held>,
    /// A2B0..2 — device to PCS — then B2A0..2, PCS to device.
    tables: Box<[Option<LutPipeline>; 6]>,
    /// A Gray profile's `kTRC`; `None` for every other device space. Its samples are here, not in `held`.
    gray: Option<Curve>,
}

impl ProofProfile {
    /// Parses any ICC profile into a proofing model. `Err` names the element
    /// that made it impossible — the sentence a host shows beside the file it
    /// chose.
    pub fn parse(bytes: &[u8]) -> Result<ProofProfile, String> {
        let mut facts = [Facts::default()];
        let mut held = Held::read(bytes, |stages, curves, totals, refusal| {
            blood::icc_profile(bytes, &mut facts, stages, curves, totals, refusal)
        })?;
        let [facts] = facts;
        let name = IccBytes::new(bytes)
            .map(|icc| icc.name())
            .unwrap_or_default();
        let gray =
            (facts.gray == 1).then(|| Curve::of(&held.curves[0], std::mem::take(&mut held.tones)));
        let held = Arc::new(held);
        let tables = facts.tables.map(|table| {
            (table.present == 1).then(|| LutPipeline {
                table,
                held: held.clone(),
            })
        });
        Ok(ProofProfile {
            name,
            facts: Box::new(facts),
            held,
            tables: Box::new(tables),
            gray,
        })
    }

    /// The profile as it crosses: its facts, then what [`Held`] has.
    pub(crate) fn lent(&self) -> Lent<'_> {
        let tones = match &self.gray {
            Some(Curve::Sampled(table)) => table,
            _ => &self.held.tones,
        };
        Lent {
            facts: std::slice::from_ref(&*self.facts),
            stages: &self.held.stages,
            curves: &self.held.curves,
            tones,
            samples: &self.held.samples,
        }
    }

    /// True for an ICC v4 profile (major version 4 or above).
    pub fn is_v4(&self) -> bool {
        self.facts.major_version >= 4
    }

    /// True for an output-device (`prtr`) profile — the class the black-point
    /// rule's ink-limit discount applies to (`icc_intent`).
    pub fn is_output_class(&self) -> bool {
        self.facts.output_class == 1
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn device(&self) -> DeviceSpace {
        DeviceSpace::from_code(self.facts.device)
    }

    pub fn pcs(&self) -> PcsSpace {
        PcsSpace::from_code(self.facts.pcs).unwrap_or(PcsSpace::Lab)
    }

    /// The profile's `wtpt`, D50 when it has none. Absolute colorimetric
    /// scales by the ratio of two of these.
    pub fn media_white(&self) -> [f64; 3] {
        self.facts.media_white
    }

    /// The device→PCS table for `intent`, with the documented fallback:
    /// perceptual takes table 0, relative and absolute take table 1 then
    /// table 0, saturation takes table 2 then table 0.
    pub fn to_pcs(&self, intent: RenderingIntent) -> Option<&LutPipeline> {
        self.pick(intent, false)
    }

    /// The PCS→device table for `intent`, same fallback.
    pub fn from_pcs(&self, intent: RenderingIntent) -> Option<&LutPipeline> {
        self.pick(intent, true)
    }

    fn pick(&self, intent: RenderingIntent, encode: bool) -> Option<&LutPipeline> {
        let mut slot = 0;
        blood::icc_pick(&[*self.facts], intent as u32, encode, &mut slot);
        self.tables.get(slot)?.as_ref()
    }

    /// A Gray profile's tone curve, `None` for RGB and CMYK.
    pub fn gray_curve(&self) -> Option<&Curve> {
        self.gray.as_ref()
    }

    /// `can_decode`, `can_encode`, and `has_table` of perceptual, relative and saturation.
    fn can(&self) -> [bool; 5] {
        let mut out = [false; 5];
        blood::icc_can(&[*self.facts], &mut out);
        out
    }

    /// True when this profile can turn device values into PCS — the
    /// direction a document, a proof source or a gamut check needs.
    pub fn can_decode(&self) -> bool {
        self.can()[0]
    }

    /// True when this profile can turn PCS into device values — the
    /// direction a conversion DESTINATION and a proof simulation need.
    pub fn can_encode(&self) -> bool {
        self.can()[1]
    }

    /// Which intents have their OWN table in each direction, for the host's
    /// popup (a missing one still works, through the fallback above).
    pub fn has_table(&self, intent: RenderingIntent) -> bool {
        self.can()[2 + intent.table()]
    }

    /// One device colour as PCS XYZ (D50). `device` holds
    /// `self.device().channels()` normalized components.
    pub fn to_xyz(&self, device: &[f64], intent: RenderingIntent) -> Option<[f64; 3]> {
        let p = self.lent();
        let (mut out, mut found) = ([0.0; 3], false);
        blood::icc_to_xyz(
            p.facts,
            p.stages,
            p.curves,
            p.tones,
            p.samples,
            device,
            intent as u32,
            &mut out,
            &mut found,
        );
        found.then_some(out)
    }

    /// One PCS XYZ (D50) as device values: the components and how many of
    /// them are meaningful.
    pub fn from_xyz(
        &self,
        xyz: [f64; 3],
        intent: RenderingIntent,
    ) -> Option<([f64; MAX_DEVICE_CHANNELS], usize)> {
        let p = self.lent();
        let (mut out, mut count) = ([0.0; MAX_DEVICE_CHANNELS], 0);
        blood::icc_from_xyz(
            p.facts,
            p.stages,
            p.curves,
            p.tones,
            p.samples,
            &xyz,
            intent as u32,
            &mut out,
            &mut count,
        );
        (count > 0).then_some((out, count))
    }

    /// Why this profile cannot be proofed through: `None` exactly when
    /// [`can_decode`](Self::can_decode) && [`can_encode`](Self::can_encode).
    /// The missing direction is named (decode first), plus its floating-point
    /// twin when `bytes` — what this profile was parsed from — carries one.
    pub(crate) fn proof_refusal(&self, bytes: &[u8]) -> Option<String> {
        refusable(|refusal| blood::icc_proof_refusal(&[*self.facts], bytes, refusal)).err()
    }

    /// Conservative decoded byte size of every table held, for scratch.
    pub fn bytes(&self) -> u64 {
        let tables = self.tables.iter().flatten();
        tables.map(LutPipeline::bytes).sum::<u64>() + 1024
    }
}

/// A [`ProofProfile`] lent to Blood.
pub(crate) struct Lent<'a> {
    pub(crate) facts: &'a [Facts],
    pub(crate) stages: &'a [StageRecord],
    pub(crate) curves: &'a [CurveRecord],
    pub(crate) tones: &'a [u16],
    pub(crate) samples: &'a [f32],
}

/// The table `data` holds alone, and its input side's encoding when `spaces`, its output's PCS, has its input's too.
fn lone_table(data: &[u8], spaces: &[PcsSpace]) -> Result<(LutPipeline, PcsEncoding), String> {
    let codes = spaces.iter().map(|&s| s as u32).collect::<Vec<_>>();
    let (mut table, mut input) = ([TableRecord::default()], 0);
    let held = Held::read(data, |stages, curves, totals, refusal| {
        blood::icc_lone_table(
            data, &codes, &mut table, &mut input, stages, curves, totals, refusal,
        )
    })?;
    let [table] = table;
    let held = Arc::new(held);
    Ok((LutPipeline { table, held }, PcsEncoding::from_code(input)))
}

/// One 3-in, 3-out `A2B` table read on its own, outside any
/// [`ProofProfile`]: a device link's or an abstract profile's `A2B0`
/// (`icc_lookup`). Parsed in the device→PCS direction under a fresh
/// `MAX_CLUT_BYTES` budget; `pcs` sets only how the output side is
/// encoded ([`LutPipeline::pcs`]), which a device link never reads.
pub(crate) fn transform_table(data: &[u8], pcs: PcsSpace) -> Result<LutPipeline, String> {
    lone_table(data, &[pcs]).map(|(table, _)| table)
}

/// An ABSTRACT profile's `A2B0` (`icc_lookup`), whose two sides are
/// both PCS: `input` is the header's data colour space and `output` its PCS,
/// each Lab or XYZ. Returns the pipeline, whose [`LutPipeline::pcs`] is the
/// OUTPUT side's encoding, and the INPUT side's encoding, which the caller
/// encodes each node with before [`LutPipeline::eval`]. The encodings follow
/// the module doc's table on each side. A `lut8`/`lut16` table's 3×3 matrix
/// applies iff `input` is XYZ — the same rule [`transform_table`]'s
/// PCS→device parse applies, since the matrix sits on the table's input
/// side whichever direction the profile runs.
pub(crate) fn abstract_table(
    data: &[u8],
    input: PcsSpace,
    output: PcsSpace,
) -> Result<(LutPipeline, PcsEncoding), String> {
    lone_table(data, &[output, input])
}
