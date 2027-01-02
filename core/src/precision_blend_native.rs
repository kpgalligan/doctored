//! DRDC26: an outer u32 version before the prior typed version/body, followed
//! after all prior tails by LBLD, u32 schema=1, u32 count, then strictly ascending
//! (u32 postorder index, u32 BlendMode) pairs. Only Multiply=1 and Screen=2 are
//! stored. DRDC27 uses schema2, adding exactly Overlay=3, SoftLight=4,
//! HardLight=5, Darken=6, Lighten=7, Difference=8 and Exclusion=9. Its writer
//! is conditional on an added mode; old-only records still write26/schema1.
//! DRDC30/schema3 adds only ColorDodge=10, ColorBurn=11, Addition=12 and
//! LinearBurn=15. Earlier schemas have frozen whitelists, independent of
//! current edit eligibility. DRDC31/schema4 adds only Subtract=13, VividLight=18,
//! LinearLight=19, PinLight=20 and Divide=22. DRDC33/schema5 adds only the
//! nonseparable Hue=23, Saturation=24, Color=25 and Luminosity=26 through the
//! unchanged f32 `blend.rs` NonSeparable kernel. DRDC34/schema6 adds only the
//! threshold modes Dissolve=14, DarkerColor=16, LighterColor=17 and HardMix=21
//! through the unchanged f32 kernels under the v34 strong/weak band policy
//! (designs/phase-10d-threshold-modes-status.md).
//! DRDC37/schema7 adds NO mode: its whitelist is exactly schema6's twenty-six.
//! What it adds is a TARGET — an adjustment record (kind 3) may carry a mode,
//! evaluated by `precision_render.rs` as the byte
//! `composite_layer.blood`'s `adjustment_into` rule
//! (designs/phase-10d-adjustment-blending-status.md). 37 is required only when
//! some nondefault record is an adjustment; a raster/group-only document keeps
//! the oldest sufficient of 26/27/30/31/33/34. Schemas 1-6 keep refusing a
//! kind-3 target, so every prior file's meaning is unchanged.
//! The writer uses the oldest applicable wrapper.
//! Normal and group-only Pass Through retain the prior record meaning.
//! All schemas use encoded document RGB, existing W3C f32 source-over, native mask
//! coverage and opacity once at each isolated boundary, and final u16 storage.
//! No transfer curve or intermediate group quantization is introduced. Unknown
//! schema/mode, duplicate/unordered/out-of-range references and incompatible
//! hidden records refuse during borrowed preflight, before PNG decoding.
//!
//! Conditional native v26/schema1 retains Multiply/Screen-only meaning; v27/schema2 adds exactly
//! Overlay/SoftLight/HardLight/Darken/Lighten/Difference/Exclusion. Conditional v30/schema3 adds
//! only ColorDodge10/ColorBurn11/Addition12/LinearBurn15; v31/schema4 adds exactly
//! Subtract13/VividLight18/LinearLight19/PinLight20/Divide22; v33/schema5 adds exactly
//! Hue23/Saturation24/Color25/Luminosity26; v34/schema6 adds exactly
//! Dissolve14/DarkerColor16/LighterColor17/HardMix21; all six schema whitelists are explicitly
//! frozen. The threshold modes are admitted under the v34 strong/weak band policy
//! (`designs/phase-10d-threshold-modes-status.md`: the oracle's branch is guaranteed only for
//! direct inputs; composited inputs are bound to one branch, never a mixture) — still never by
//! widening an RGB tolerance. They wrap compatible older typed bodies and v25 channel properties
//! with strict ordered `LBLD` tables. Mask29 is outermost when outside255 is present, with MOUT
//! after LBLD.
use crate::blend::BlendMode;
use crate::blood;
use crate::drdc::Reader;
use crate::job_control::JobContext;
use crate::precision_document::PrecisionDocument;
use crate::precision_layer_blend::BlendTarget;
use crate::precision_native::append_fields;

pub const BASIC_VERSION: u32 = 26;
pub const SEPARABLE_VERSION: u32 = 27;
pub const FOUR_MODE_VERSION: u32 = 30;
pub const FIVE_MODE_VERSION: u32 = 31;
pub const HSL_VERSION: u32 = 33;
pub const THRESHOLD_VERSION: u32 = 34;
/// Schema 7: schema6's twenty-six modes, now also on adjustment records.
pub const ADJUSTMENT_VERSION: u32 = 37;
/// The words, of which a file has at most one.
pub(crate) const VERSIONS: [u32; 7] = [
    BASIC_VERSION,
    SEPARABLE_VERSION,
    FOUR_MODE_VERSION,
    FIVE_MODE_VERSION,
    HSL_VERSION,
    THRESHOLD_VERSION,
    ADJUSTMENT_VERSION,
];

/// A record's mode, and whether it is an adjustment's (`Blended` in `blood/precision_blend_native.blood`).
#[repr(C)]
pub(crate) struct Blended {
    pub(crate) mode: u32,
    pub(crate) adjusts: u32,
}

/// Every record's mode, in postorder.
pub(crate) fn precision_modes(document: &PrecisionDocument) -> Vec<Blended> {
    (0..document.layer_count())
        .filter_map(|i| document.layer(i))
        .map(|layer| Blended {
            mode: layer.blend_mode().to_c() as u32,
            adjusts: u32::from(layer.blend_target() == BlendTarget::Adjustment),
        })
        .collect()
}

/// The oldest word those records need, and how many of them have a mode to write; `None` for none.
pub(crate) fn claimed(records: &[Blended]) -> Option<(u32, usize)> {
    let (mut version, mut count) = (0, 0);
    blood::layer_blend_version(records, &mut version, &mut count);
    (count != 0).then_some((version, count))
}

pub(crate) fn encode(
    records: &[Blended],
    out: &mut Vec<u8>,
    bound: u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    let Some((version, count)) = claimed(records) else {
        return Ok(());
    };
    let head = |fields, refusal| blood::layer_blend_head(version, count, fields, refusal);
    append_fields(out, head, &[], bound, job)?;
    for (index, record) in records.iter().enumerate() {
        job.check()?;
        // Nothing for a record with the default mode.
        let entry = |fields, _| blood::layer_blend_entry(index, record.mode, fields);
        append_fields(out, entry, &[], bound, job)?;
    }
    Ok(())
}
pub(crate) fn parse(
    reader: &mut Reader<'_>,
    records: usize,
    version: u32,
    job: JobContext<'_>,
) -> Result<Vec<(usize, BlendMode)>, String> {
    let (_, [entries]) = reader.lend(|context, cursor, [entries], refusal| {
        let job = blood::host(&job);
        blood::layer_blend_parse(context, cursor, records, version, job, entries, refusal)
    })?;
    let entries = entries.counts.as_chunks::<2>().0.iter();
    // Blood has found each code to be a mode's.
    Ok(entries
        .filter_map(|&[index, mode]| Some((index, BlendMode::from_c(mode as i32)?)))
        .collect())
}
