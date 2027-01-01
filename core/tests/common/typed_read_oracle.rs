//! The typed native file's reader as it was before Phase 4.19 (`core/src/precision_native_read.rs`), over `native_stream_oracle`'s reader:
//! the chain of words, the body's head, the records and the channels. Its tables, and what it checks between them, are
//! `typed_read_tables_oracle`'s.

use doctored_core::job_control::DrJobControl;
use doctored_core::metadata::Resolution;
use doctored_core::style::{BlendIf, LayerStyle};
use std::sync::Arc;

use crate::native_sources_oracle::is_native_magic;
use crate::native_stream_oracle::{Payload, Reader};
use crate::precision_png_oracle::{
    self, native_png_band_scratch, native_png_decode_scratch, pixel_count,
};
use crate::typed_plan_oracle::{
    cmyk_raster_capacity, float_raster_capacity, plane_capacity, scalar_capacity,
};
use crate::warp_field_oracle::valid_mask;

const MAX_PIXELS: u64 = 100_000_000;
pub const MAX_TOTAL_MASK_PIXELS: u64 = 68 * MAX_PIXELS;
const MAX_TOTAL_CHANNEL_PIXELS: u64 = 9 * MAX_PIXELS;
const MAX_RECORDS: usize = 1024;
const MAX_GROUP_DEPTH: usize = 16;
const MAX_DRDC_NAME_LEN: u32 = 64 * 1024;
const MAX_DRDC_PNG_LEN: u32 = 1024 * 1024 * 1024;
const MAX_DRDC_BLOB_LEN: u32 = 16 * 1024 * 1024;

pub enum Pixels<'a> {
    Raster {
        dimensions: (u32, u32),
        png: Payload<'a>,
    },
    Adjustment {
        description: &'a str,
    },
    CmykAdjustment {
        description: &'a str,
    },
    Group {
        children: Vec<Pending<'a>>,
        pass_through: bool,
    },
}
pub struct Pending<'a> {
    pub name: &'a str,
    pub opacity: f32,
    pub visible: bool,
    pub offset: (i32, i32),
    pub pixels: Pixels<'a>,
    pub mask: Option<PendingMask<'a>>,
    pub blend_mode: i32,
    pub clipped: bool,
    pub blend_if: Option<BlendIf>,
    pub style: Option<Arc<LayerStyle>>,
    pub label: u8,
    pub locks: u32,
    pub link: u32,
    pub open: bool,
    pub reference: (i32, i32),
}

pub struct PendingMask<'a> {
    pub data: Payload<'a>,
    pub dimensions: (u32, u32),
    pub properties: MaskNumbers,
    pub enabled: bool,
}

/// `doc_mask::MaskProperties` without its caches.
pub struct MaskNumbers {
    pub offset: (i32, i32),
    pub linked: bool,
    pub density: f32,
    pub feather: f32,
    pub outside_coverage: u8,
}

impl MaskNumbers {
    fn at(offset: (i32, i32)) -> Self {
        Self {
            offset,
            linked: true,
            density: 1.0,
            feather: 0.0,
            outside_coverage: 0,
        }
    }
    fn valid(&self, dimensions: (u32, u32)) -> bool {
        valid_mask(
            self.density,
            self.feather,
            self.outside_coverage,
            dimensions,
        )
    }
}

/// `float_native::take_raster` and `cmyk_native::take_raster`.
fn take_raster<'a>(
    reader: &mut Reader<'a>,
    kind: u32,
    dimensions: (u32, u32),
    decoded: &mut u64,
) -> Result<Payload<'a>, String> {
    let bytes = match kind {
        2 => float_raster_capacity(dimensions, decoded)?,
        _ => cmyk_raster_capacity(dimensions, decoded)?,
    };
    if reader.u64()? != bytes {
        let what = if kind == 2 { "float" } else { "CMYK" };
        return Err(format!(
            "{what} native raster byte length differs from its dimensions"
        ));
    }
    reader.take_payload(bytes)
}

fn raw_plane<'a>(
    reader: &mut Reader<'a>,
    dimensions: (u32, u32),
    decoded: &mut u64,
) -> Result<Payload<'a>, String> {
    let n = scalar_capacity(dimensions, decoded)?;
    if reader.u64()? != n * 2 {
        return Err("typed native scalar byte length differs from dimensions".into());
    }
    reader.take_payload(n * 2)
}
fn slot<'a>(reader: &mut Reader<'a>, cap: u32, name: &str) -> Result<&'a [u8], String> {
    let length = reader.u32()?;
    if length > cap {
        return Err(format!("high-depth native {name} exceeds its byte limit"));
    }
    reader.take(length as usize)
}
fn flag(reader: &mut Reader<'_>, name: &str) -> Result<bool, String> {
    match reader.u8()? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(format!("invalid high-depth native {name} flag")),
    }
}

pub struct Plan {
    pub records: usize,
    pub scheduled: usize,
    pub decoded: u64,
    pub decode_scratch: u64,
    pub band_scratch: u64,
    pub names: u64,
    pub version: u32,
    pub mask_pixels: u64,
    pub float: bool,
    pub float_raster_pixels: u64,
    pub cmyk: bool,
    pub cmyk_edit: bool,
    pub cmyk_structure: bool,
}

pub fn any_pending(nodes: &[Pending<'_>], test: &dyn Fn(&Pending<'_>) -> bool) -> bool {
    nodes.iter().any(|node| {
        test(node)
            || match &node.pixels {
                Pixels::Group { children, .. } => any_pending(children, test),
                _ => false,
            }
    })
}
fn records<'a>(
    reader: &mut Reader<'a>,
    count: usize,
    depth: usize,
    declared: usize,
    plan: &mut Plan,
    job: &DrJobControl,
) -> Result<Vec<Pending<'a>>, String> {
    if count > MAX_RECORDS
        || depth > MAX_GROUP_DEPTH
        || count > declared.saturating_sub(plan.records)
    {
        return Err("high-depth native record count or group depth exceeds its limit".into());
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        job.checkpoint()?;
        plan.records += 1;
        if plan.records > declared {
            return Err("high-depth native record count differs from header".into());
        }
        let kind = reader.u8()?;
        let visible = flag(reader, "visibility")?;
        if reader.u16()? != 0 {
            return Err("unsupported high-depth native record flags".into());
        }
        let opacity = reader.f32()?;
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err("invalid high-depth native opacity".into());
        }
        let name = std::str::from_utf8(slot(reader, MAX_DRDC_NAME_LEN, "layer name")?)
            .map_err(|_| "high-depth native layer name is not UTF-8")?;
        plan.names += name.len() as u64;
        let offset = (reader.i32()?, reader.i32()?);
        let mask = if plan.version >= 13 && flag(reader, "mask presence")? {
            if plan.cmyk && !plan.cmyk_edit {
                return Err("a CMYK layer mask requires DRDC 83".into());
            }
            let enabled = flag(reader, "mask enabled")?;
            let linked = flag(reader, "mask link")?;
            if reader.u16()? != 0 {
                return Err("unsupported typed native mask flags".into());
            }
            let offset = (reader.i32()?, reader.i32()?);
            let dimensions = (reader.u32()?, reader.u32()?);
            let mut properties = MaskNumbers::at(offset);
            properties.linked = linked;
            properties.density = reader.f32()?;
            properties.feather = reader.f32()?;
            if !properties.valid(dimensions) {
                return Err("invalid typed native mask properties or padded extent".into());
            }
            plan.mask_pixels += u64::from(dimensions.0) * u64::from(dimensions.1);
            if plan.mask_pixels > MAX_TOTAL_MASK_PIXELS {
                return Err("typed native mask pixel count exceeds its limit".into());
            }
            Some(PendingMask {
                data: raw_plane(reader, dimensions, &mut plan.decoded)?,
                dimensions,
                properties,
                enabled,
            })
        } else {
            None
        };
        let pixels = match kind {
            0 if plan.cmyk => {
                let dimensions = (reader.u32()?, reader.u32()?);
                let png = take_raster(reader, 3, dimensions, &mut plan.decoded)?;
                plan.float_raster_pixels += u64::from(dimensions.0) * u64::from(dimensions.1);
                Pixels::Raster { dimensions, png }
            }
            0 if plan.float => {
                let dimensions = (reader.u32()?, reader.u32()?);
                let png = take_raster(reader, 2, dimensions, &mut plan.decoded)?;
                plan.float_raster_pixels += u64::from(dimensions.0) * u64::from(dimensions.1);
                Pixels::Raster { dimensions, png }
            }
            0 => {
                let dimensions = (reader.u32()?, reader.u32()?);
                plane_capacity(dimensions, &mut plan.decoded)?;
                let length = reader.u64()?;
                if length > u64::from(MAX_DRDC_PNG_LEN) {
                    return Err("high-depth native PNG exceeds its byte limit".into());
                }
                let png = reader.take_payload(length)?;
                if precision_png_oracle::png_header(&png.head(33)?, true)?.0 != dimensions {
                    return Err("high-depth native PNG dimensions differ from the record".into());
                }
                plan.decode_scratch = plan
                    .decode_scratch
                    .max(native_png_decode_scratch(dimensions)?);
                plan.band_scratch = plan.band_scratch.max(native_png_band_scratch(dimensions)?);
                Pixels::Raster { dimensions, png }
            }
            3 if plan.cmyk => {
                if !plan.cmyk_edit {
                    return Err("a CMYK adjustment layer requires DRDC 83".into());
                }
                if offset != (0, 0) {
                    return Err(
                        "high-depth native adjustments cannot carry raster placement".into(),
                    );
                }
                let description =
                    std::str::from_utf8(slot(reader, MAX_DRDC_BLOB_LEN, "adjustment description")?)
                        .map_err(|_| "high-depth adjustment description is not UTF-8")?;
                Pixels::CmykAdjustment { description }
            }
            3 if plan.version >= 12 => {
                if offset != (0, 0) {
                    return Err(
                        "high-depth native adjustments cannot carry raster placement".into(),
                    );
                }
                let description =
                    std::str::from_utf8(slot(reader, MAX_DRDC_BLOB_LEN, "adjustment description")?)
                        .map_err(|_| "high-depth adjustment description is not UTF-8")?;
                Pixels::Adjustment { description }
            }
            1 | 2 => {
                if plan.cmyk && !plan.cmyk_structure {
                    return Err("a CMYK layer group, clipping mask, blend mode or fill opacity requires DRDC 84".into());
                }
                if offset != (0, 0) {
                    return Err("high-depth native groups cannot carry raster placement".into());
                }
                if depth >= MAX_GROUP_DEPTH {
                    return Err("high-depth native group nesting exceeds its limit".into());
                }
                let children = reader.u32()? as usize;
                plan.scheduled = plan
                    .scheduled
                    .checked_add(children)
                    .ok_or("high-depth native record count overflow")?;
                if plan.scheduled > declared {
                    return Err(
                        "high-depth native child counts exceed the declared record total".into(),
                    );
                }
                Pixels::Group {
                    children: records(reader, children, depth + 1, declared, plan, job)?,
                    pass_through: kind == 2,
                }
            }
            _ => return Err("unsupported high-depth native record kind or group mode".into()),
        };
        out.push(Pending {
            name,
            opacity,
            visible,
            offset,
            pixels,
            mask,
            blend_mode: 0,
            clipped: false,
            blend_if: None,
            style: None,
            label: 0,
            locks: 0,
            link: 0,
            open: true,
            reference: (0, 0),
        });
    }
    Ok(out)
}

fn sane_ppi(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        ((f64::from(v.clamp(1.0, 30_000.0)) * 1e4).round() / 1e4) as f32
    } else {
        72.0
    }
}

/// A file up to its first table.
pub struct Body<'a> {
    pub words: Vec<u32>,
    pub plan: Plan,
    pub dimensions: (u32, u32),
    pub declared: usize,
    pub profile: &'a [u8],
    pub resolution: Resolution,
    pub metadata: [Option<&'a [u8]>; 3],
    pub pending: Vec<Pending<'a>>,
    pub channels: Vec<(&'a str, Payload<'a>)>,
    pub source_version: u32,
}

pub fn body<'a>(reader: &mut Reader<'a>, job: &DrJobControl) -> Result<Body<'a>, String> {
    if !is_native_magic(reader.take(4)?) {
        return Err("not a high-depth DRDC document".into());
    }
    let outermost_version = reader.u32()?;
    let has_ids = outermost_version == 46;
    let cmyk_word = if has_ids {
        reader.u32()?
    } else {
        outermost_version
    };
    let has_cmyk_stacked = has_ids && cmyk_word == 88;
    let has_cmyk_descriptions = has_cmyk_stacked || (has_ids && cmyk_word == 87);
    let has_cmyk_effects = has_cmyk_descriptions || (has_ids && cmyk_word == 86);
    let has_cmyk_channels = has_cmyk_effects || (has_ids && cmyk_word == 85);
    let has_cmyk_structure = has_cmyk_channels || (has_ids && cmyk_word == 84);
    let has_cmyk_edit = has_cmyk_structure || (has_ids && cmyk_word == 83);
    let has_cmyk = has_cmyk_edit || (has_ids && cmyk_word == 82);
    let has_gray = has_ids && cmyk_word == 106;
    let has_duotone = has_ids && cmyk_word == 109;
    let has_lab = has_ids && cmyk_word == 107;
    let has_indexed = has_ids && cmyk_word == 108;
    let has_bitmap = has_ids && cmyk_word == 110;
    let ops_word = if has_cmyk || has_gray || has_duotone || has_lab || has_indexed || has_bitmap {
        reader.u32()?
    } else {
        cmyk_word
    };
    let has_ops = has_ids && ops_word == 116;
    let samples_word = if has_ops { reader.u32()? } else { ops_word };
    let has_samples = has_ids && samples_word == 115;
    let clipping_word = if has_samples {
        reader.u32()?
    } else {
        samples_word
    };
    let has_clipping_path = has_ids && clipping_word == 114;
    let background_word = if has_clipping_path {
        reader.u32()?
    } else {
        clipping_word
    };
    let has_background = has_ids && background_word == 113;
    let spot_word = if has_background {
        reader.u32()?
    } else {
        background_word
    };
    let has_spot = has_ids && spot_word == 112;
    if has_spot && has_indexed {
        return Err("Spot channels are not available in Indexed Color mode.".into());
    }
    if has_spot && has_bitmap {
        return Err("Spot channels are not available in Bitmap mode.".into());
    }
    let method_word = if has_spot { reader.u32()? } else { spot_word };
    let has_method = has_ids && method_word == 111;
    let align_word = if has_method {
        reader.u32()?
    } else {
        method_word
    };
    let has_align = has_ids && align_word == 105;
    let midpoint_word = if has_align { reader.u32()? } else { align_word };
    let has_midpoint = has_ids && midpoint_word == 104;
    let smooth_word = if has_midpoint {
        reader.u32()?
    } else {
        midpoint_word
    };
    let has_smooth = has_ids && smooth_word == 103;
    let large_word = if has_smooth {
        reader.u32()?
    } else {
        smooth_word
    };
    let has_large = has_ids && large_word == 102;
    let multichannel_word = if has_large { reader.u32()? } else { large_word };
    let has_multichannel = has_ids && multichannel_word == 101;
    let wide_word = if has_multichannel {
        reader.u32()?
    } else {
        multichannel_word
    };
    let has_wide = has_ids && wide_word == 100;
    let glow_word = if has_wide { reader.u32()? } else { wide_word };
    let has_glow_gradient = has_ids && glow_word == 99;
    let texture_word = if has_glow_gradient {
        reader.u32()?
    } else {
        glow_word
    };
    let has_texture = has_ids && texture_word == 98;
    let noise_word = if has_texture {
        reader.u32()?
    } else {
        texture_word
    };
    let has_noise = has_ids && noise_word == 97;
    let contour_word = if has_noise { reader.u32()? } else { noise_word };
    let has_contour = has_ids && contour_word == 96;
    let stroke_pattern_word = if has_contour {
        reader.u32()?
    } else {
        contour_word
    };
    let has_stroke_pattern = has_ids && stroke_pattern_word == 95;
    let options_word = if has_stroke_pattern {
        reader.u32()?
    } else {
        stroke_pattern_word
    };
    let has_options = has_ids && options_word == 94;
    let angle_word = if has_options {
        reader.u32()?
    } else {
        options_word
    };
    let has_angle = has_ids && angle_word == 93;
    let variations_word = if has_angle { reader.u32()? } else { angle_word };
    let has_variations = has_ids && variations_word == 92;
    let reference_word = if has_variations {
        reader.u32()?
    } else {
        variations_word
    };
    let has_reference = has_ids && reference_word == 91;
    let pattern_word = if has_reference {
        reader.u32()?
    } else {
        reference_word
    };
    let has_pattern = has_ids && pattern_word == 90;
    let stacked_word = if has_pattern {
        reader.u32()?
    } else {
        pattern_word
    };
    let has_stacked = has_ids && !has_cmyk && stacked_word == 89;
    let locals_word = if has_stacked {
        reader.u32()?
    } else {
        stacked_word
    };
    let has_raw_locals = has_ids && locals_word == 79;
    let paths_word = if has_raw_locals {
        reader.u32()?
    } else {
        locals_word
    };
    let has_paths = has_ids && paths_word == 75;
    let first_word = if has_paths { reader.u32()? } else { paths_word };
    let has_looks = has_ids && first_word == 71;
    let after_looks = if has_looks { reader.u32()? } else { first_word };
    let has_stack = has_ids && after_looks == 70;
    let after_stack = if has_stack {
        reader.u32()?
    } else {
        after_looks
    };
    let has_float_contents = has_ids && after_stack == 68;
    let after_float_contents = if has_float_contents {
        reader.u32()?
    } else {
        after_stack
    };
    let has_float_raw_masters = has_ids && after_float_contents == 78;
    let after_float_contents = if has_float_raw_masters {
        reader.u32()?
    } else {
        after_float_contents
    };
    let has_float_masters = has_ids && after_float_contents == 67;
    if has_float_raw_masters && !has_float_masters {
        return Err("invalid native float RAW master word".into());
    }
    let after_masters = if has_float_masters {
        reader.u32()?
    } else {
        after_float_contents
    };
    let has_contents = has_ids && after_masters == 66;
    if (has_stack || has_float_contents) && !has_contents {
        return Err("invalid native smart object contents word".into());
    }
    let after_ids_word = if has_contents {
        reader.u32()?
    } else {
        after_masters
    };
    let has_curve_maps = has_ids && after_ids_word == 64;
    let after_curve_maps = if has_curve_maps {
        reader.u32()?
    } else {
        after_ids_word
    };
    let has_levels = has_ids && after_curve_maps == 62;
    let after_levels = if has_levels {
        reader.u32()?
    } else {
        after_curve_maps
    };
    let has_samplers = has_ids && after_levels == 60;
    let after_samplers = if has_samplers {
        reader.u32()?
    } else {
        after_levels
    };
    let has_light = has_ids && after_samplers == 58;
    let after_ids = if has_light {
        reader.u32()?
    } else {
        after_samplers
    };
    let has_refusals = has_ids && after_ids == 57;
    let after_refusals = if has_refusals {
        reader.u32()?
    } else {
        after_ids
    };
    let has_open = has_ids && after_refusals == 55;
    let after_open = if has_open {
        reader.u32()?
    } else {
        after_refusals
    };
    let has_warp = has_ids && after_open == 54;
    let warp_version = if has_warp { reader.u32()? } else { after_open };
    let has_projective = has_ids && warp_version == 52;
    let lock_version = if has_projective {
        reader.u32()?
    } else {
        warp_version
    };
    let has_locks = lock_version == 47;
    let guide_version = if has_locks {
        reader.u32()?
    } else {
        lock_version
    };
    let has_guides = guide_version == 48;
    let knockout_version = if has_guides {
        reader.u32()?
    } else {
        guide_version
    };
    let has_knockout = knockout_version == 50;
    let comps_version = if has_knockout {
        reader.u32()?
    } else {
        knockout_version
    };
    let has_comps = comps_version == 44;
    let label_version = if has_comps {
        reader.u32()?
    } else {
        comps_version
    };
    let has_label = label_version == 42;
    let first_version = if has_label {
        reader.u32()?
    } else {
        label_version
    };
    let float = first_version == 40;
    let evaluation_version = if float { reader.u32()? } else { first_version };
    if float && evaluation_version != 39 {
        return Err("a 32-bit float native document must declare linear-light evaluation".into());
    }
    let has_evaluation = evaluation_version == 39;
    let style_version = if has_evaluation {
        reader.u32()?
    } else {
        evaluation_version
    };
    if has_evaluation
        && !matches!(
            style_version,
            13 | 15
                | 17
                | 19
                | 20
                | 22
                | 24
                | 25
                | 26
                | 27
                | 29
                | 30
                | 31
                | 32
                | 33
                | 34
                | 35
                | 36
                | 37
        )
    {
        return Err("invalid native evaluation typed body version".into());
    }
    let has_style = style_version == 36;
    let blend_if_version = if has_style {
        reader.u32()?
    } else {
        style_version
    };
    if has_style
        && !matches!(
            blend_if_version,
            13 | 15 | 17 | 19 | 20 | 22 | 24 | 25 | 26 | 27 | 29 | 30 | 31 | 32 | 33 | 34 | 35 | 37
        )
    {
        return Err("invalid native layer style typed body version".into());
    }
    let has_blend_if = blend_if_version == 35;
    let clip_version = if has_blend_if {
        reader.u32()?
    } else {
        blend_if_version
    };
    if has_blend_if
        && !matches!(
            clip_version,
            13 | 15 | 17 | 19 | 20 | 22 | 24 | 25 | 26 | 27 | 29 | 30 | 31 | 32 | 33 | 34 | 37
        )
    {
        return Err("invalid native blend-if typed body version".into());
    }
    let has_clipping = clip_version == 32;
    let mask_version = if has_clipping {
        reader.u32()?
    } else {
        clip_version
    };
    if has_clipping
        && !matches!(
            mask_version,
            13 | 15 | 17 | 19 | 20 | 22 | 24 | 25 | 26 | 27 | 29 | 30 | 31 | 33 | 34 | 37
        )
    {
        return Err("invalid native clipping typed body version".into());
    }
    let has_outside = mask_version == 29;
    let outer_version = if has_outside {
        reader.u32()?
    } else {
        mask_version
    };
    if has_outside
        && !matches!(
            outer_version,
            13 | 15 | 17 | 19 | 20 | 22 | 24 | 25 | 26 | 27 | 30 | 31 | 33 | 34 | 37
        )
    {
        return Err("invalid native mask outside typed body version".into());
    }
    let has_layer_blending = matches!(outer_version, 26 | 27 | 30 | 31 | 33 | 34 | 37);
    let header_version = if has_layer_blending {
        reader.u32()?
    } else {
        outer_version
    };
    if has_layer_blending && !matches!(header_version, 13 | 15 | 17 | 19 | 20 | 22 | 24 | 25) {
        return Err("invalid native blending body version".into());
    }
    let has_channel_metadata = header_version == 25;
    let version = if has_channel_metadata {
        reader.u32()?
    } else {
        header_version
    };
    if has_channel_metadata && !matches!(version, 13 | 15 | 17 | 19 | 20 | 22 | 24) {
        return Err("invalid native channel metadata body version".into());
    }
    if !matches!(version, 11..=13 | 15 | 17 | 19 | 20 | 22 | 24) {
        return Err(
            "not a supported version-11/12/13/15/17/19/20/22/24/25 high-depth DRDC document".into(),
        );
    }
    if float && has_cmyk {
        return Err("a native document cannot be both 32-bit float and CMYK".into());
    }
    let expected_storage = if float {
        2
    } else if has_cmyk {
        3
    } else {
        1
    };
    if reader.u32()? != expected_storage {
        return Err("unsupported high-depth native storage tag".into());
    }
    if reader.u32()? != 1 {
        return Err("unsupported high-depth native evaluation tag".into());
    }
    let dimensions = (reader.u32()?, reader.u32()?);
    pixel_count(dimensions.0, dimensions.1)?;
    let roots = reader.u32()? as usize;
    let declared = reader.u32()? as usize;
    if roots == 0 || declared == 0 || roots > declared || declared > MAX_RECORDS {
        return Err("invalid high-depth native root or total record count".into());
    }
    let profile_bytes = slot(reader, MAX_DRDC_BLOB_LEN, "profile")?;
    let resolution = Resolution {
        x: reader.f32()?,
        y: reader.f32()?,
    };
    let sane = Resolution {
        x: sane_ppi(resolution.x),
        y: sane_ppi(resolution.y),
    };
    if resolution != sane {
        return Err("invalid high-depth native resolution".into());
    }
    let mut metadata: [Option<&[u8]>; 3] = [None; 3];
    for entry in &mut metadata {
        if flag(reader, "metadata presence")? {
            *entry = Some(slot(reader, MAX_DRDC_BLOB_LEN, "metadata")?);
        }
    }
    let mut words: Vec<u32> = [
        (has_ids, 46),
        (has_gray, 106),
        (has_duotone, 109),
        (has_lab, 107),
        (has_indexed, 108),
        (has_bitmap, 110),
        (has_ops, 116),
        (has_samples, 115),
        (has_clipping_path, 114),
        (has_background, 113),
        (has_spot, 112),
        (has_method, 111),
        (has_align, 105),
        (has_midpoint, 104),
        (has_smooth, 103),
        (has_large, 102),
        (has_multichannel, 101),
        (has_wide, 100),
        (has_glow_gradient, 99),
        (has_texture, 98),
        (has_noise, 97),
        (has_contour, 96),
        (has_stroke_pattern, 95),
        (has_options, 94),
        (has_angle, 93),
        (has_variations, 92),
        (has_reference, 91),
        (has_pattern, 90),
        (has_stacked, 89),
        (has_raw_locals, 79),
        (has_paths, 75),
        (has_looks, 71),
        (has_stack, 70),
        (has_float_contents, 68),
        (has_float_raw_masters, 78),
        (has_float_masters, 67),
        (has_contents, 66),
        (has_curve_maps, 64),
        (has_levels, 62),
        (has_samplers, 60),
        (has_light, 58),
        (has_refusals, 57),
        (has_open, 55),
        (has_warp, 54),
        (has_projective, 52),
        (has_locks, 47),
        (has_guides, 48),
        (has_knockout, 50),
        (has_comps, 44),
        (has_label, 42),
        (has_evaluation, 39),
        (has_style, 36),
        (has_blend_if, 35),
        (has_clipping, 32),
        (has_outside, 29),
        (has_channel_metadata, 25),
    ]
    .iter()
    .filter(|(has, _)| *has)
    .map(|&(_, word)| word)
    .collect();
    if has_cmyk {
        words.push(cmyk_word);
    }
    if has_layer_blending {
        words.push(outer_version);
    }
    if float {
        words.push(40);
    }
    let mut plan = Plan {
        records: 0,
        scheduled: roots,
        decoded: 0,
        decode_scratch: 0,
        band_scratch: 0,
        names: 0,
        version,
        mask_pixels: 0,
        float,
        float_raster_pixels: 0,
        cmyk: has_cmyk,
        cmyk_edit: has_cmyk_edit,
        cmyk_structure: has_cmyk_structure,
    };
    let pending = records(reader, roots, 0, declared, &mut plan, job)?;
    let mut channels = Vec::new();
    if version >= 13 {
        let count = reader.u32()? as usize;
        if count > 256
            || u64::from(dimensions.0) * u64::from(dimensions.1) * count as u64
                > MAX_TOTAL_CHANNEL_PIXELS
        {
            return Err("typed native channel count exceeds its limit".into());
        }
        for _ in 0..count {
            job.checkpoint()?;
            let name = std::str::from_utf8(slot(reader, MAX_DRDC_NAME_LEN, "channel name")?)
                .map_err(|_| "typed native channel name is not UTF-8")?;
            plan.names += name.len() as u64;
            channels.push((name, raw_plane(reader, dimensions, &mut plan.decoded)?));
        }
    }
    let source_version = if version == 20 {
        let v = reader.u32()?;
        if !matches!(v, 13 | 15 | 17 | 19) {
            return Err("invalid typed artwork embedded-source schema".into());
        }
        v
    } else {
        version
    };
    Ok(Body {
        words,
        plan,
        dimensions,
        declared,
        profile: profile_bytes,
        resolution,
        metadata,
        pending,
        channels,
        source_version,
    })
}
