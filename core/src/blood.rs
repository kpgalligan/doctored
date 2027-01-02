//! The boundary to the Blood half of the core (`../blood`, linked by `build.rs`): every
//! `extern "C"` declaration of a Blood export, and the one rule for calling them.
//!
//! THE RULE: a Blood export answers a nonzero status ([`DONE`], [`CANCELLED`]) and a trap (an
//! index out of bounds, an overflow, a NULL with a length) answers 0. [`status`] turns that 0
//! into a panic carrying the trap's message, so a trap takes the path a Rust panic takes: the
//! FFI's `catch_unwind` answers "internal error". A Rust function Blood calls back (the job's here,
//! the readers in `blood_host`) catches its own panics, since none may unwind through Blood frames.

use std::ffi::{c_char, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};

use doctored_codecs::{DrcBytes, DrcPictureLimits as PictureLimits};

use crate::adjust_color::Vibrance;
use crate::adjust_color_balance::{ColorBalance, Toe};
use crate::adjust_guide::Grid;
use crate::adjust_hue_saturation::Sliders;
use crate::adjust_levels::{Codes8, LevelsStage};
use crate::adjust_lut::{CubeFacts, LutRecord};
use crate::adjust_map::Settings as MapRecord;
use crate::adjust_math::Decomposition;
use crate::adjust_mix::{BlackAndWhite, ChannelMixer, PhotoFilter, SelectiveColor};
use crate::adjust_tone::{Exposure, ShadowsHighlights};
use crate::align_distortion::{self, Match};
use crate::align_distortion_match::{Candidate, Tap};
use crate::align_projection::LayerProjection;
use crate::align_vignette::{Frame, PairGrid, Radial, Sample};
use crate::art_history_stroke::ArtRecord;
use crate::artwork_window::Window;
use crate::bayesian_color;
use crate::bayesian_matting;
use crate::bitmap_codec::{BmpHead, PngFacts, TiffFacts};
use crate::bitmap_method::{DiffusionRecord, ErrorTap, ScreenRecord};
use crate::brush_colour::ColourDynamics;
use crate::brush_coverage::BrushRequest;
use crate::brush_dynamics::Settings;
use crate::brush_texture::Texture;
use crate::closed_form_matting;
use crate::cmyk_adjust_ink::{InkStop, MapSettings};
use crate::cmyk_style_row::{LayerPixel, RowAt};
use crate::composite_region as region;
use crate::composite_style::{Drawn, Dressed, Kept, Laid, Rooms};
use crate::composite_walk::{Entry as StackEntry, Facts as StackFacts, Window as StackWindow};
use crate::comps_native::Entry as CompEntry;
use crate::depth_blur;
use crate::display_encoding::DodgeBurnRecord;
use crate::doc_bindings::{
    Bindable, Moved, ProfileFacts as BoundProfile, SourceFacts, VariationFacts, WarpFacts,
};
use crate::doc_block::{
    ChannelTold, DocumentParts, DocumentRecord, GuideRecord, LayerRecord as DocumentLayer,
    LayerTold, Room, SamplerRecord,
};
use crate::doc_group::Unit as StackUnit;
use crate::doc_group_ops::Regrouped;
use crate::doc_guide::Edit as GuideEdit;
use crate::doc_transform::SourceMap;
use crate::drdc::LayerRecord;
use crate::drdc_save_plan::{Counts as PlanCounts, LayerSize};
use crate::exr_float::ExrRecord;
use crate::filter_kernels::{NeighborhoodRecord, RangeRecord};
use crate::float_io::Stored as FloatStored;
use crate::focus_stack::Radii;
use crate::generated_native::{EntryRecord as VariationEntry, Offered, Picture};
use crate::gradient_field::FieldStop;
use crate::graph_cut::Node;
use crate::hdr_local_adaptation::{LogRange, Numbers};
use crate::hdr_toning::Statistics;
use crate::hdr_toning_preset_file::Stored as ToningFile;
use crate::host_pixels::{HostLayout, HostPixelPlan};
use crate::icc_lut::{Facts as ProfileFacts, StageRecord, TableRecord};
use crate::icc_transform::{CurveRecord, ModelRecord};
use crate::indexed_io::FileFacts as IndexedFacts;
use crate::job_control::JobContext;
use crate::json_value::Held;
use crate::lab_tiff_read::FileFacts as LabFacts;
use crate::landmark_region::{LoopRecord, RegionRecord};
use crate::lens_db::Met;
use crate::lens_interp::Between;
use crate::lens_model::ProfileRecord;
use crate::liquify;
use crate::local_detail;
use crate::mask_grow::{RectRecord, SpanRecord};
use crate::merge_hdr::{Counts, FrameSample, Ghost};
use crate::metadata::Record as PacketRecord;
use crate::native_sources::Master;
use crate::neural_colorize::Adjust;
use crate::neural_tiling::{Tile as TileRecord, TileGrid};
use crate::open_profile::LayoutRecord as CmykLayout;
use crate::ops_spatial;
use crate::outline_envelope::Envelope;
use crate::panorama_seam::{Bounds, Grid as SeamGrid};
use crate::path_along::Frame as PathFrame;
use crate::path_edit::HitRecord;
use crate::path_geometry::{AnchorRecord, SubpathRecord};
use crate::path_native::Outline;
use crate::pattern_tile::{LatticeRecord, Placed};
use crate::perspective_mesh::PlaneTriangle;
use crate::perspective_plane::{LayoutSize, PlaneQuad, Straighten};
use crate::png_rows8_read::StoredAt;
use crate::precision_blend_native::Blended;
use crate::precision_clipboard_codec::Head as ClipboardHead;
use crate::precision_native::{Pending as TypedPending, Plan as TypedPlan, Record as TypedRecord};
use crate::precision_native_plan::{Counts as TypedCounts, Node as TypedNode};
use crate::psd::{Folder, Step};
use crate::psd_comp_limits::Weight;
use crate::psd_comp_records::StateRecord;
use crate::psd_comps::Tally;
use crate::psd_container::{ContainerRecord, Head as ContainerHead};
use crate::psd_export_encode::{FileRecord as ExportFileRecord, RecordHead as ExportRecordHead};
use crate::psd_export_preflight::{
    EntryRecord as ExportEntryRecord, InventoryRecord as ExportInventoryRecord,
    PlanRecord as ExportPlan, ReportRecord as ExportReportRecord, Request as ExportRequest,
};
use crate::psd_feature_markers::FeatureMarkers;
use crate::psd_group_records::{ChannelSpan, RawRecord};
use crate::psd_import_report::RecordFacts;
use crate::psd_import_rules::Asked as ImportPlan;
use crate::psd_layer_pixels::{Extent as RasterExtent, PeakInputs};
use crate::psd_path_records::DecodedRecord;
use crate::psd_raster_masks::{ChannelHead, Classified as ClassifiedMask, MaskBudget};
use crate::psd_record_notes::Shared;
use crate::psd_spot_records::{DisplayInfo, InkRecord};
use crate::puppet_arap::{Element, Entry, Pin, PosePin, Row, SystemSize};
use crate::puppet_mesh::{MaskBox, MeshFrame, Place};
use crate::puppet_render::{Buckets, MapTriangle, Preview};
use crate::radiance_hdr::RadianceRecord;
use crate::raw_local_coverage::Dab;
use crate::raw_local_range::{ColorRecord, LuminanceRecord};
use crate::raw_local_tone::{self, LocalTone};
use crate::sampled_matting::MattingParams;
use crate::sampling::ColorRange;
use crate::sampling_box::Rows;
use crate::sampling_develop_filter::{self, Stages};
use crate::sampling_lens::{Facts, LensRecord};
use crate::sampling_presence::Presence;
use crate::sampling_smart_sharpen::SharpenRecord;
use crate::sha256::Sha256;
use crate::sky_decontaminate::Grids;
use crate::sky_harmonize::{Harmony, Placed as SkyPlaced, SkySliders};
use crate::source_transform_native::Bound as SourceBound;
use crate::style_blend_if::RangeRecord as BlendIfRange;
use crate::style_composite::{Landing, ShapePlane};
use crate::style_contour::ContourRecord;
use crate::style_fx_bevel_emboss::BevelRecord;
use crate::style_fx_gradient_overlay::Visited;
use crate::style_gradient::{Numbers as SamplerNumbers, Placement, Stop};
use crate::style_matte::Soft;
use crate::tiff_directory::Entry as DirectoryEntry;
use crate::tiff_float::PlanRecord as FloatPlanRecord;
use crate::tiff_layers::Located;
use crate::tiff_layers_write::FileRecord as LayeredTiffRecord;
use crate::tiff_spot_samples::LayoutRecord as SpotLayoutRecord;
use crate::tiff_view::Entry as IfdEntry;
use crate::tile_pool::EntryRecord;
use crate::tile_store::TileAccounting;
use crate::tiled_soft_matting;
use crate::trimap_strokes::Segment;
use crate::warp_native::{EntrySize, FallbackRecord};
use crate::zip_store::{Entry as ArchiveEntry, Written as WrittenEntry};

/// The export finished.
pub(crate) const DONE: i32 = 1;
/// The host's checkpoint answered no; nothing was written.
pub(crate) const CANCELLED: i32 = 2;

extern "C" {
    fn drb_rt_last_trap_code() -> i32;
    fn drb_rt_last_trap_msg() -> *const c_char;
}

/// Declares Blood exports and a safe wrapper for each, `fn name = drb_symbol(kind arg: Type, …)`.
/// The kinds are how Blood takes an argument: `val` a number or bool, `slice` a `[T]` as pointer
/// and length, `edit` a `mut [T]` the same way, `out` a `mut T` as one pointer. A wrapper answers
/// the export's status after [`status`] has seen it.
macro_rules! exports {
    ($($(#[$doc:meta])* fn $name:ident = $symbol:ident($($kind:ident $arg:ident: $ty:ty),* $(,)?);)*) => {
        $(exports!(@next [$(#[$doc])*] $name $symbol [] [] [] $($kind $arg: $ty,)*);)*
    };
    (@next $doc:tt $name:ident $symbol:ident [$($decl:tt)*] [$($pass:tt)*] [$($sig:tt)*]
        val $arg:ident: $ty:ty, $($rest:tt)*) => {
        exports!(@next $doc $name $symbol [$($decl)* _: $ty,] [$($pass)* $arg,]
            [$($sig)* $arg: $ty,] $($rest)*);
    };
    (@next $doc:tt $name:ident $symbol:ident [$($decl:tt)*] [$($pass:tt)*] [$($sig:tt)*]
        slice $arg:ident: $ty:ty, $($rest:tt)*) => {
        exports!(@next $doc $name $symbol [$($decl)* _: *const $ty, _: usize,]
            [$($pass)* $arg.as_ptr(), $arg.len(),] [$($sig)* $arg: &[$ty],] $($rest)*);
    };
    (@next $doc:tt $name:ident $symbol:ident [$($decl:tt)*] [$($pass:tt)*] [$($sig:tt)*]
        edit $arg:ident: $ty:ty, $($rest:tt)*) => {
        exports!(@next $doc $name $symbol [$($decl)* _: *mut $ty, _: usize,]
            [$($pass)* $arg.as_mut_ptr(), $arg.len(),] [$($sig)* $arg: &mut [$ty],] $($rest)*);
    };
    (@next $doc:tt $name:ident $symbol:ident [$($decl:tt)*] [$($pass:tt)*] [$($sig:tt)*]
        out $arg:ident: $ty:ty, $($rest:tt)*) => {
        exports!(@next $doc $name $symbol [$($decl)* _: *mut $ty,]
            [$($pass)* std::ptr::from_mut($arg),] [$($sig)* $arg: &mut $ty,] $($rest)*);
    };
    (@next [$($doc:tt)*] $name:ident $symbol:ident [$($decl:tt)*] [$($pass:tt)*] [$($sig:tt)*]) => {
        $($doc)*
        #[allow(clippy::too_many_arguments)]
        pub(crate) fn $name($($sig)*) -> i32 {
            extern "C" {
                fn $symbol($($decl)*) -> i32;
            }
            // SAFETY: each pointer and length is one live slice or value borrowed for the call,
            // and the `&mut` ones are disjoint from the rest; the types are Blood's own (module
            // `blood/` declares the export with them).
            status(unsafe { $symbol($($pass)*) })
        }
    };
}

exports! {
    /// `doctored.brush_overlay.write`: `inks` is one ink of 4 bytes (RGB, then one
    /// unread), or one per coverage sample; an empty
    /// `selection` selects everything.
    fn brush_overlay = drb_brush_overlay(
        slice coverage: u16, slice inks: u8, slice selection: u8, edit out: u8);

    // `blood/blend_exports.blood`, for `blend`. A blend function crosses as `code`
    // (`blend::Table`).
    fn blend_class = drb_blend_class(val code: i32, out class: i32);
    fn blend_separable = drb_blend_separable(val code: i32, val cb: f32, val cs: f32, out out: f32);
    fn blend_nonseparable = drb_blend_nonseparable(
        val code: i32, slice cb: f32, slice cs: f32, edit out: f32);
    fn luma_code = drb_luma_code(slice p: u16, out out: u16);
    fn lum_fixed = drb_lum_fixed(slice c: u32, out out: u32);
    fn lum = drb_lum(slice c: f32, out out: f32);
    fn sat = drb_sat(slice c: f32, out out: f32);
    fn set_sat = drb_set_sat(slice c: f32, val s: f32, edit out: f32);
    fn set_lum_within = drb_set_lum_within(
        slice c: f32, val l: f32, val ceiling: f32, edit out: f32, out clipped: u32);
    fn dissolve_threshold = drb_dissolve_threshold(val x: i64, val y: i64, out out: f32);
    fn composite_source_into = drb_composite_source_into(
        edit acc: [f32; 4], val ai: usize, slice cs: f32, val sa: f32,
        val code: i32, val x: i64, val y: i64);
    fn composite_blended = drb_composite_blended(
        edit dst: f32, slice cs: f32, slice blended: f32, val sa: f32);
    fn composite_blended_split = drb_composite_blended_split(
        edit dst: f32, slice cs: f32, slice blended: f32, val sa_bare: f32, val sa_over: f32);
    fn composite_source_frozen = drb_composite_source_frozen(
        edit px: [f32; 4], slice cs: f32, val sa: f32,
        val code: i32, val x: i64, val y: i64);
    fn composite_buffer_into = drb_composite_buffer_into(
        edit acc: [f32; 4], slice buf: [f32; 4], val acc_w: u32, val acc_h: u32,
        val origin_x: i32, val origin_y: i32, val code: i32,
        val opacity: f32, val job: u64);
    fn source_over_rgba8 = drb_source_over_rgba8(edit dp: u8, slice scp: f32, val sa: f32);
    fn paint_pixel = drb_paint_pixel(edit dp: u8, slice sp: u8, val erase: bool, val a: f32);
    fn erase_alpha = drb_erase_alpha(val destination: f32, val coverage: f32, out out: f32);
    fn mix_adjusted_rgb = drb_mix_adjusted_rgb(edit out: f32, slice effective: f32, val k: f32);
    fn gate_planes = drb_gate_planes(edit out: f32, slice evaluated: f32, val t: f32);

    // `blood/composite_walk.blood` and `blood/composite_layer.blood`, for `composite_walk`. `decode` and `thresh` are a `ByteTransfer`'s,
    // empty for an encoded document; `context` is a `Hosted<Walk>`; `acc` is the window `on` has one of.
    fn composite_level = drb_composite_level(
        edit acc: [f32; 4], slice entries: StackEntry, slice on: StackWindow, slice decode: f32,
        slice thresh: f32, val context: u64, val job: u64, val capture: u64,
        slice shallow: [f32; 4], slice deep: [f32; 4], val from: usize, val to: usize,
        val depth: u32, val nest: u32);
    fn composite_projection = drb_composite_projection(
        edit acc: [f32; 4], edit ground: [f32; 4], slice entries: StackEntry,
        slice on: StackWindow, slice decode: f32, slice thresh: f32, val context: u64,
        val job: u64, val capture: u64, slice shallow: [f32; 4], slice deep: [f32; 4]);
    fn composite_entry = drb_composite_entry(
        edit acc: [f32; 4], slice entries: StackEntry, slice on: StackWindow, slice decode: f32,
        slice thresh: f32, val context: u64, val job: u64, slice shallow: [f32; 4],
        slice deep: [f32; 4]);
    fn composite_clip_unit = drb_composite_clip_unit(
        edit acc: [f32; 4], edit buf: [f32; 4], edit alone: [f32; 4], edit footprint: f32,
        slice entries: StackEntry, slice on: StackWindow, slice decode: f32, slice thresh: f32,
        val context: u64, val job: u64, val base: usize, val end: usize, val opacity: f32);
    fn composite_unit = drb_composite_unit(
        edit acc: [f32; 4], slice entries: StackEntry, slice on: StackWindow, slice decode: f32,
        slice thresh: f32, val context: u64, val job: u64, slice shallow: [f32; 4],
        slice deep: [f32; 4]);
    fn composite_targets = drb_composite_targets(
        edit acc: [f32; 4], edit targets: [f32; 3], slice entries: StackEntry,
        slice on: StackWindow, slice decode: f32, slice thresh: f32, val context: u64,
        val job: u64);
    fn composite_by_targets = drb_composite_by_targets(
        edit acc: [f32; 4], slice targets: [f32; 3], slice entries: StackEntry,
        slice on: StackWindow, slice decode: f32, slice thresh: f32, val context: u64,
        val job: u64, val opacity: f32);
    // `blood/style_walk.blood`, for `style_composite` and `style_render`; a picture or a raster is its block, 0 for none.
    fn style_rooms = drb_style_rooms(
        slice on: StackWindow, slice of: Dressed, slice effects: Drawn, val shape: u64,
        slice ranges: BlendIfRange, val run: u32, val opacity: f32, val shown: usize,
        out rooms: Rooms);
    fn style_composite = drb_style_composite(
        edit acc: [f32; 4], slice entries: StackEntry, slice on: StackWindow, slice decode: f32,
        slice thresh: f32, val context: u64, val job: u64, val base: usize, val end: usize,
        val run: u32, slice of: Dressed, slice effects: Drawn, val shape: u64, val mask: u64,
        slice ranges: BlendIfRange, val opacity: f32, slice shown: [f32; 4], val inks: u64,
        edit strip: [f32; 4], edit ground: [f32; 4], edit seen: [f32; 4], edit bands: Kept,
        edit rings: Kept, edit made: [f32; 4], edit alone: [f32; 4], edit alphas: f32,
        edit cover: u8);
    fn style_kept = drb_style_kept(
        slice target: [f32; 4], slice on: StackWindow, slice of: Dressed, slice effects: Drawn,
        val shape: u64, val ring: bool, slice shown: [f32; 4], edit out: Kept,
        out count: usize, val job: u64);
    fn style_shape = drb_style_shape(
        val raster: u64, val mask: u64, val pad: u32, edit coverage: u8, edit bounds: i64,
        val job: u64);
    fn copy_rows = drb_copy_rows(
        slice from: [f32; 4], val across: u32, slice rect: i64, edit out: [f32; 4], val job: u64);
    // `blood/style_composite.blood`'s rectangles and `blood/style_knockout.blood`, for `style_composite`, `style_knockout` and `style_knockout_merge`.
    fn occluding_fill = drb_occluding_fill(val fill: f32, val of: u32, out out: f32);
    fn style_affected_window = drb_style_affected_window(
        val x: i32, val y: i32, slice shape: ShapePlane, slice shifts: [i32; 2], edit out: i64);
    fn style_below_landing = drb_style_below_landing(
        val x: i32, val y: i32, slice shape: ShapePlane, slice shifts: [i32; 2], edit out: i64);
    fn style_seen_rect = drb_style_seen_rect(
        slice on: StackWindow, val x: i32, val y: i32, val width: u32, val height: u32,
        slice rect: i64, edit out: i64);
    fn style_grown = drb_style_grown(
        edit rect: i64, val pad: u32, slice shifts: [i32; 2], val width: u32, val height: u32);
    fn knockout_is_grouped = drb_knockout_is_grouped(val kind: u32, out out: bool);
    fn knockout_wants_background = drb_knockout_wants_background(
        slice entries: StackEntry, out out: bool);
    fn knockout_level_wants_shallow = drb_knockout_level_wants_shallow(
        slice entries: StackEntry, val from: usize, val to: usize, val depth: u32,
        out out: bool);
    fn knockout_reaching = drb_knockout_reaching(
        slice entries: StackEntry, val from: usize, out out: usize);
    fn knockout_is_background = drb_knockout_is_background(
        slice entries: StackEntry, val width: u32, val height: u32, val of: u32, out out: bool);
    fn knockout_snapshot_pixels = drb_knockout_snapshot_pixels(
        slice entries: StackEntry, val width: u32, val height: u32, val of: u32, out out: u64);
    fn knockout_merge_wants = drb_knockout_merge_wants(
        slice entries: StackEntry, slice members: usize, out out: bool);
    fn window_plane = drb_window_plane(
        slice plane: [f32; 4], val at_x: i32, val at_y: i32, val w: u32, val h: u32, val x: i32,
        val y: i32, val width: u32, edit out: [f32; 4]);
    fn style_laid = drb_style_laid(
        edit acc: [f32; 4], slice on: StackWindow, slice laid: Laid, slice shape: u8,
        slice plane: u8, slice half: u8, slice kept: Kept, val context: u64, val job: u64);
    fn region_laid = drb_region_laid(
        edit acc: [f32; 4], slice laid: Laid, slice shape: u8, slice plane: u8, slice half: u8,
        slice was: [f32; 4], slice place: i64, val x: i64, val y: i64, val step: i64,
        val context: u64);
    // `blood/composite_region.blood`, for `composite_region`, whose `Region` is the tree; `context` is a `Hosted` of its `Walk`.
    fn region_run = drb_region_run(
        edit acc: [f32; 4], slice units: region::Unit, slice steps: u32, slice nodes: region::Node,
        slice masks: region::Mask, slice styles: region::Style, slice ranges: BlendIfRange,
        slice effects: region::Effect, slice decode: f32, slice thresh: f32, val context: u64,
        val first: u32, val end: u32, slice from: u32, slice to: u32, slice snapshot: [f32; 4],
        val x: i64, val y: i64, val step: i64);
    fn style_interior_codes = drb_style_interior_codes(
        slice acc: [f32; 4], slice on: StackWindow, slice rect: i64, slice decode: f32,
        slice thresh: f32, edit out: u8, val context: u64, val job: u64);
    fn style_clip = drb_style_clip(
        edit acc: [f32; 4], val width: usize, slice on: ShapePlane, slice shape: u8, val x: i64,
        val y: i64, val step: i32, val job: u64);
    fn composite_gate = drb_composite_gate(
        edit acc: [f32; 4], slice evaluated: [f32; 4], val width: usize, val mask: u64,
        val opacity: f32, val job: u64);
    fn composite_encode = drb_composite_encode(
        slice acc: f32, val width: usize, slice decode: f32, slice thresh: f32,
        edit out: u8, val job: u64);

    // `blood/blend_fill.blood`, `blood/fade.blood`, `blood/opacity_byte.blood`, `blood/clip_unit.blood`.
    fn fill_is_special = drb_fill_is_special(val code: i32, val fill: f32, out found: bool);
    fn fill_composite = drb_fill_composite(
        val code: i32, val fill: f32, edit dst: f32, slice cs: f32, val sa: f32);
    fn fade_pixel = drb_fade_pixel(
        slice before: f32, slice after: f32, val code: i32, val weight: f32, val opacity: f32,
        val frozen_alpha: bool, val x: i64, val y: i64, edit out: f32);
    fn opacity_code = drb_opacity_code(val unit: f32, out out: u8);
    fn opacity_composite = drb_opacity_composite(val unit: f32, val float: bool, out out: f32);
    fn opacity_joint = drb_opacity_joint(
        val fill: f32, val opacity: f32, val float: bool, out out: f32);
    fn clip_alpha = drb_clip_alpha(val alpha: f32, val footprint: f32, val step: i32, out out: f32);
    fn clip_unit_fill = drb_clip_unit_fill(
        val fill: f32, val opened: bool, out fill_in: f32, out fill_out: f32);
    fn clip_pass = drb_clip_pass(
        edit buf: f32, val channels: usize, slice footprint: f32, val step: i32);

    // `blood/cmyk_composite.blood`. A single sample is a slice of one.
    fn cmyk_unit = drb_cmyk_unit(val value: u16, out out: f32);
    fn cmyk_code = drb_cmyk_code(val value: f32, out out: u16);
    fn cmyk_over_row = drb_cmyk_over_row(
        edit acc: [f32; 5], val at: usize, slice run: [u16; 5], val opacity: f32);
    fn cmyk_over = drb_cmyk_over(edit dst: [f32; 5], slice src: f32, val sa: f32);
    fn cmyk_on_paper = drb_cmyk_on_paper(slice pixel: [f32; 5], edit out: f32);
    fn cmyk_codes = drb_cmyk_codes(slice pixel: [f32; 5], edit out: [u16; 5]);
    fn cmyk_plate_coverage = drb_cmyk_plate_coverage(
        slice sample: [u16; 5], val plate: usize, out out: u16);
    fn cmyk_over_mode = drb_cmyk_over_mode(
        edit dst: [f32; 5], slice src: f32, val sa: f32, val mode: i32, val x: i64, val y: i64,
        val frozen: bool);
    fn cmyk_frozen_sample = drb_cmyk_frozen_sample(
        slice before: [u16; 5], slice after: [u16; 5], edit out: [u16; 5]);
    fn cmyk_gate = drb_cmyk_gate(edit dst: [f32; 5], slice evaluated: [f32; 5], val t: f32);
    fn cmyk_tone_mix_mode = drb_cmyk_tone_mix_mode(
        edit acc: [f32; 5], slice adjusted: f32, val k: f32, val mode: i32, val x: i64, val y: i64);
    fn cmyk_fade_ink = drb_cmyk_fade_ink(
        slice before: [f32; 5], slice after: [f32; 5], val mode: i32, val weight: f32,
        val opacity: f32, val frozen_alpha: bool, val x: i64, val y: i64, edit out: [f32; 5]);

    // `blood/spot_overprint.blood`.
    fn overprint_rgba8 = drb_overprint_rgba8(
        edit composite: [u8; 4], slice coverage: u8, slice ink: f32, val solidity: f32);
    fn overprint_rgba16 = drb_overprint_rgba16(
        edit composite: [u16; 4], slice coverage: u16, slice ink: f32, val solidity: f32);
    fn overprint_rgba32f = drb_overprint_rgba32f(
        edit composite: [f32; 4], slice coverage: u16, slice ink: f32, val solidity: f32);
    fn overprint_cmyka16 = drb_overprint_cmyka16(
        edit pixels: [u16; 5], slice coverage: u16, slice ink: f32, val solidity: f32);

    // `blood/adjust_color_balance.blood` and `blood/adjust_levels.blood`. `found` says whether the
    // first of `toe`, `stage` or `out` was written.
    fn toe_new = drb_toe_new(val gamma: f64, edit toe: Toe, out found: bool);
    fn toe_value = drb_toe_value(slice toe: Toe, val y: f64, out out: f64, out found: bool);
    fn levels_stage_curve = drb_levels_stage_curve(
        val t: f32, val inv_gamma: f32, slice toe: Toe, out out: f32);
    fn levels_stage_parse = drb_levels_stage_parse(
        slice params: f64, edit stage: LevelsStage, out found: bool);
    fn levels_stage_input = drb_levels_stage_input(
        val black: f32, val white: f32, val gamma: f32, edit stage: LevelsStage, out found: bool);
    fn levels_stage_is_identity = drb_levels_stage_is_identity(
        slice stage: LevelsStage, out out: bool);
    fn levels_stage_apply = drb_levels_stage_apply(
        slice stage: LevelsStage, val v: f32, out out: f32);
    fn levels_stage_apply8 = drb_levels_stage_apply8(
        slice stage: LevelsStage, val v: f32, out out: f32);
    fn levels_codes8 = drb_levels_codes8(slice stages: LevelsStage, edit codes: Codes8);
    fn levels_apply = drb_levels_apply(
        slice stages: LevelsStage, slice codes: Codes8, edit rgb: f32);
    fn levels_apply_float = drb_levels_apply_float(slice stages: LevelsStage, edit rgb: f32);

    // `blood/adjust_math.blood`, `blood/oklab.blood`.
    fn luma = drb_luma(slice rgb: f32, out out: f32);
    fn srgb_to_linear = drb_srgb_to_linear(val v: f32, out out: f32);
    fn linear_to_srgb = drb_linear_to_srgb(val u: f32, out out: f32);
    fn posterize = drb_posterize(val v: f32, val levels: u32, val top: u32, out out: f32);
    fn posterize_run = drb_posterize_run(edit rgb: f32, val levels: u32, val top: u32);
    fn threshold_run = drb_threshold_run(edit rgb: f32, val level: f32, val top: u32);
    fn threshold = drb_threshold(slice rgb: f32, val level: f32, val top: u32, out out: f32);
    fn rgb_to_hsl = drb_rgb_to_hsl(slice rgb: f32, edit out: f32);
    fn hsl_to_rgb = drb_hsl_to_rgb(slice hsl: f32, edit out: f32);
    fn decompose = drb_decompose(slice rgb: f32, edit out: Decomposition);
    fn oklab = drb_oklab(slice v: f32, val back: bool, edit out: f32);

    // The adjustments, each in the `blood/` file its Rust module names. An op is a slice of one.
    fn vibrance_run = drb_vibrance_run(
        slice op: Vibrance, slice curves: CurveRecord, slice r: u16, slice g: u16, slice b: u16,
        slice thresh: f32, edit rgb: f32);
    fn photo_filter_run = drb_photo_filter_run(
        slice op: PhotoFilter, slice ratio: f64, slice to_pcs: [f64; 3], slice from_pcs: [f64; 3],
        slice curves: CurveRecord, slice r: u16, slice g: u16, slice b: u16, slice thresh: f32,
        edit rgb: f32);
    fn gradient_map = drb_gradient_map(
        slice map: MapRecord, slice stops: Stop, slice oklab: Stop, slice at: u32, val x: i64,
        val y: i64, edit rgb: f32);
    fn vibrance = drb_vibrance(slice op: Vibrance, val stage: i32, slice rgb: f32, edit out: f32);
    fn color_balance_new = drb_color_balance_new(
        slice amounts: f64, val preserve: bool, edit op: ColorBalance);
    fn color_balance_apply = drb_color_balance_apply(
        slice op: ColorBalance, val float: bool, edit rgb: f32);
    fn round_ratio = drb_round_ratio(val n: i64, val d: i64, out out: i64);
    fn white_balance_matrix = drb_white_balance_matrix(
        val temperature: f32, val tint: f32, edit out: [f32; 3]);
    fn white_balance_apply = drb_white_balance_apply(slice matrix: [f32; 3], edit rgb: f32);
    fn white_balance_apply_linear = drb_white_balance_apply_linear(
        slice matrix: [f32; 3], edit rgb: f64);
    fn bradford = drb_bradford(slice source: f64, slice dest: f64, edit out: [f64; 3]);
    fn mat_mul = drb_mat_mul(slice a: [f64; 3], slice b: [f64; 3], edit out: [f64; 3]);
    fn mat_vec = drb_mat_vec(slice m: [f64; 3], slice v: f64, edit out: f64);
    fn exposure_gain = drb_exposure_gain(val stops: f32, out out: f32);
    fn exposure_apply = drb_exposure_apply(slice op: Exposure, edit rgb: f32);
    fn exposure_apply_linear = drb_exposure_apply_linear(slice op: Exposure, edit rgb: f64);
    fn shadows_highlights_apply = drb_shadows_highlights_apply(
        slice op: ShadowsHighlights, slice guide: f32, val float: bool, edit rgb: f32);
    fn black_and_white_apply = drb_black_and_white_apply(
        slice op: BlackAndWhite, val float: bool, edit rgb: f32);
    fn black_and_white_gray = drb_black_and_white_gray(
        slice op: BlackAndWhite, slice rgb: f32, out out: f32);
    fn photo_filter_xyz = drb_photo_filter_xyz(
        slice op: PhotoFilter, val native: bool, edit xyz: f64, slice ratio: f64);
    fn photo_filter_preserve_encoded = drb_photo_filter_preserve_encoded(
        slice op: PhotoFilter, slice original: f32, edit filtered: f32);
    fn photo_filter_preserve_codes = drb_photo_filter_preserve_codes(
        slice op: PhotoFilter, slice original: u8, edit filtered: u8);
    fn truncate_1024 = drb_truncate_1024(val value: f64, out out: f32);
    fn channel_mixer_apply = drb_channel_mixer_apply(
        slice op: ChannelMixer, val float: bool, edit rgb: f32);
    fn selective_color_apply = drb_selective_color_apply(slice op: SelectiveColor, edit rgb: f32);
    fn selective_color_weights = drb_selective_color_weights(
        slice op: SelectiveColor, slice rgb: f32, edit out: f32);
    fn selective_color_nudged = drb_selective_color_nudged(
        slice op: SelectiveColor, edit ink: f32, slice weights: f32);
    fn brightness_contrast = drb_brightness_contrast(
        edit rgb: f32, val modern: bool, val brightness: f32, val contrast: f32,
        val saturation_scale: f32);
    fn hue_saturation_prepare = drb_hue_saturation_prepare(
        edit op: Sliders, edit table: f32, out has_table: bool);
    fn hue_saturation_apply = drb_hue_saturation_apply(
        slice op: Sliders, slice table: f32, edit rgb: f32);
    fn hue_saturation_apply_float = drb_hue_saturation_apply_float(
        slice op: Sliders, edit rgb: f32, out found: bool);
    fn replace_color_weight = drb_replace_color_weight(
        slice colors: [f32; 3], val fuzziness: f32, slice rgb: f32, out out: f32);
    fn replace_color_apply = drb_replace_color_apply(
        slice colors: [f32; 3], val fuzziness: f32, slice edit: Sliders, slice table: f32,
        edit rgb: f32);
    fn replace_color_falloff = drb_replace_color_falloff(
        val distance: f32, val fuzziness: f32, out out: f32);

    // `blood/equalize.blood`, `blood/float_document.blood`, `blood/hdr_toning.blood`,
    // `blood/hdr_local_adaptation.blood` and `blood/hdr_transfer.blood`. A method crosses as its code, and a
    // context answers a stream or a row's transfer (`blood_host`).
    fn equalize_add = drb_equalize_add(edit bins: f64, val level: usize, val weight: f64);
    fn equalize_quantile = drb_equalize_quantile(
        slice bins: f64, val fraction: f64, out out: usize, out found: bool);
    fn equalize_lut = drb_equalize_lut(slice bins: f64, edit table: u16, out found: bool);
    fn reinhard = drb_reinhard(edit rgb: f32, val white: f32);
    fn tone_analyse = drb_tone_analyse(
        val method: i32, edit table: u16, out out: Statistics, val context: u64);
    fn tone_map_run = drb_tone_map_run(
        val method: i32, slice exposure: Exposure, slice stats: Statistics, slice table: u16,
        edit row: [f32; 4], val context: u64);
    fn local_epsilon_level = drb_local_epsilon_level(slice la: Numbers, val span: f32, out out: f64);
    fn local_log_range = drb_local_log_range(out out: LogRange, val context: u64);
    fn local_plane = drb_local_plane(
        slice red: [f64; 2], slice red_m: f64, slice all: [f64; 2], slice all_m: f64,
        slice range: LogRange, edit out: [f32; 2], out count: usize, out floor: f32,
        val context: u64, val job: u64);
    fn local_map_run = drb_local_map_run(
        slice la: Numbers, slice red: [f64; 2], slice red_m: f64, slice all: [f64; 2],
        slice all_m: f64, slice tone: ShadowsHighlights, slice range: LogRange, val floor: f32,
        slice delta: f32, edit row: [f32; 4], val context: u64);
    fn local_histogram = drb_local_histogram(edit bins: f64, out out: LogRange, val context: u64);
    fn pq_eotf_nits = drb_pq_eotf_nits(val signal: f64, out out: f64);
    fn pq_signal = drb_pq_signal(val nits: f64, out out: f64);
    fn signal_to_linear = drb_signal_to_linear(val hlg: bool, edit rgb: f64, slice luma: f64);
    fn linear_to_pq = drb_linear_to_pq(edit rgb: f64);

    // `blood/merge_hdr.blood`. A context answers a frame's rows.
    fn merge_weight = drb_merge_weight(val level: f32, out out: f32);
    fn merge_lattice_count = drb_merge_lattice_count(val width: u32, val height: u32, out out: u64);
    fn merge_estimate = drb_merge_estimate(
        val width: u32, val height: u32, edit luma: f64, edit level: f32, edit line: FrameSample,
        edit scratch: f64, edit evs: f64, edit pair: usize, val context: u64, val job: u64);
    fn merge_ghost_tests = drb_merge_ghost_tests(
        val width: u32, val height: u32, slice exposure: f64, val reference: usize, edit luma: f64,
        edit level: f32, edit line: FrameSample, edit residuals: f64, edit deviations: f64,
        edit tests: Ghost, val context: u64, val job: u64);
    fn merge_rows = drb_merge_rows(
        val width: u32, val height: u32, slice exposure: f64, val reference: usize,
        val deghost: bool, slice tests: Ghost, edit buffer: FrameSample, edit pixels: [f32; 4],
        out counts: Counts, val context: u64, val job: u64);

    // `blood/focus_stack.blood`, `blood/focus_area.blood` and `blood/selection_quick.blood`.
    fn focus_radii = drb_focus_radii(
        val w: u32, val h: u32, out out: Radii, out delay: usize, out rings: usize);
    fn focus_rank = drb_focus_rank(
        val w: u32, val h: u32, val frames: usize, slice luma: f32, edit labels: u8,
        edit best: f32, edit score: f32, edit ring: [f32; 2], edit rings: f64, val context: u64,
        val job: u64);
    fn focus_sharpness = drb_focus_sharpness(
        val w: u32, val h: u32, slice luma: f32, edit score: f32, edit ring: [f32; 2],
        edit rings: f64, val context: u64, val job: u64);
    fn focus_vote = drb_focus_vote(
        val w: usize, val h: usize, val frames: usize, val radius: usize, slice labels: u8,
        edit best: f32, edit ring: f64, edit voted: u8, val context: u64, val job: u64);
    fn focus_composite = drb_focus_composite(
        val w: usize, val h: usize, val frames: usize, slice winners: u8, edit out: [f32; 4],
        edit members: u8, out count: usize, val context: u64, val job: u64);
    fn focus_pyramid_len = drb_focus_pyramid_len(val w: u32, val h: u32, out out: usize);
    fn focus_blend = drb_focus_blend(
        val w: u32, val h: u32, slice winners: u8, slice members: u8, edit out: [f32; 4],
        edit pyramid: f32, edit image: f32, edit mask: f32, val context: u64, val job: u64);
    fn focus_area_measure = drb_focus_area_measure(
        slice rgba: u8, val w: u32, val h: u32, edit score: f32, edit ring: [f32; 2],
        edit rings: f64, val job: u64);
    fn focus_area_choose = drb_focus_area_choose(
        slice rgba: u8, slice score: f32, slice given: f64, out range: f64, edit chosen: u8,
        out found: bool, val job: u64);
    fn focus_area_numbers = drb_focus_area_numbers(
        slice rgba: u8, slice score: f32, slice given: f64, val low: f64, val high: f64,
        edit out: f64);
    fn focus_area_vote = drb_focus_area_vote(
        slice rgba: u8, slice chosen: u8, val w: usize, val h: usize, val radius: usize,
        edit ring: f64, edit selected: f64, edit opaque: f64, edit coverage: u8, val job: u64);
    fn focus_area_finish = drb_focus_area_finish(
        slice rgba: u8, val w: u32, val h: u32, val softens: bool, val radius: f32,
        edit coverage: u8, val job: u64);
    fn fill_holes_u8 = drb_fill_holes_u8(
        edit out: u8, val w: usize, val h: usize, slice alpha: u8, val cap: usize, val job: u64);
    fn fill_holes_u16 = drb_fill_holes_u16(
        edit out: u16, val w: usize, val h: usize, slice alpha: u16, val cap: usize, val job: u64);

    // `blood/stack_stat.blood`, which reads `blood/stack_moments.blood`. A mode crosses as its place.
    fn stack_row_u8 = drb_stack_row_u8(
        val mode: i32, slice rows: [u8; 4], edit out: [u8; 4], edit members: [u64; 4],
        edit order: u64, out any: bool);
    fn stack_row_u16 = drb_stack_row_u16(
        val mode: i32, slice rows: [u16; 4], edit out: [u16; 4], edit members: [u64; 4],
        edit order: u64, out any: bool);
    fn stack_row_f32 = drb_stack_row_f32(
        val mode: i32, slice rows: [f32; 4], edit out: [f32; 4], edit members: [f64; 4],
        edit order: f64, out any: bool);
    fn stack_union_extent = drb_stack_union_extent(
        slice rects: [i64; 4], edit out: i64, out found: bool);
    fn stack_real_statistic = drb_stack_real_statistic(
        val mode: i32, edit members: [f64; 4], edit order: f64, edit out: f64);

    // `blood/graph_cut.blood`, `blood/panorama_gain.blood` and `blood/panorama_seam.blood`. A frame's
    // context answers its rows.
    fn graph_cut = drb_graph_cut(
        val w: usize, val h: usize, slice unary: [u32; 2], slice right: u32, slice down: u32,
        edit nodes: Node, edit sides: u8, val job: u64);
    fn panorama_gains = drb_panorama_gains(
        val w: u32, val h: u32, val frames: usize, edit out: [f64; 3], val context: u64,
        val job: u64);
    fn panorama_gained = drb_panorama_gained(slice gain: f32, edit row: [f32; 4]);
    fn seam_analysis_step = drb_seam_analysis_step(val w: u32, val h: u32, out out: u32);
    fn seam_grid = drb_seam_grid(val w: u32, val h: u32, out out: SeamGrid);
    fn seam_frame_blocks = drb_seam_frame_blocks(
        slice grid: SeamGrid, val frame: usize, edit covered: u8, edit colour: [f32; 3],
        val context: u64, val job: u64);
    fn seam_overlap = drb_seam_overlap(
        slice grid: SeamGrid, slice label: u8, slice covered: u8, out out: Bounds, val job: u64);
    fn seam_costs = drb_seam_costs(
        slice grid: SeamGrid, slice b: Bounds, slice label: u8, slice composite: [f32; 3],
        slice covered: u8, slice colour: [f32; 3], slice luma: f32, val preference: i32,
        edit energy: f32, edit outside: u8, edit d_p: f32, edit d_k: f32, edit sides: u8,
        edit unary: [u32; 2], edit right: u32, edit down: u32, val job: u64);
    fn seam_join = drb_seam_join(
        slice grid: SeamGrid, slice b: Bounds, slice sides: u8, val frame: u8, slice covered: u8,
        slice colour: [f32; 3], edit label: u8, edit composite: [f32; 3]);
    fn seam_full_resolution = drb_seam_full_resolution(
        slice grid: SeamGrid, val frames: usize, slice label: u8, edit out: u8, val context: u64,
        val job: u64);

    // `blood/gradient_field.blood`. A `drag` is its two ends, a style its place.
    fn gradient_midpoint_fraction = drb_gradient_midpoint_fraction(val f: f32, val m: f32, out out: f32);
    fn gradient_round_midpoint = drb_gradient_round_midpoint(val m: f32, out out: f32);
    fn gradient_parameter = drb_gradient_parameter(
        slice point: f64, slice drag: [f64; 2], val style: i32, out out: f64);
    fn gradient_segment = drb_gradient_segment(
        slice positions: f32, val t: f32, edit pair: usize, out f: f32, out found: bool);
    fn gradient_smooth_color = drb_gradient_smooth_color(
        slice stops: FieldStop, val t: f32, val k: f32, val bound: i32, edit out: f32);
    fn gradient_stop_color = drb_gradient_stop_color(
        slice stops: FieldStop, val t: f32, val classic: bool, val k: f32, edit out: f32);
    fn gradient_scalar_over = drb_gradient_scalar_over(
        val original: u16, slice stops: FieldStop, val t: f32, val opacity: f64, val classic: bool,
        val k: f32, out out: u16);

    // `blood/style_stroke_distance.blood`, with the coverage byte of `blood/doc_select.blood` and the product
    // of `blood/style_plane_ops.blood`.
    fn chamfer_distance = drb_chamfer_distance(
        slice coverage: u8, val w: usize, val h: usize, edit d: f32, val job: u64);
    fn contour_distance = drb_contour_distance(
        slice coverage: u8, val w: usize, val h: usize, val to_inside: bool, edit d: f32,
        val job: u64);
    fn corner_band = drb_corner_band(
        slice coverage: u8, val w: usize, val h: usize, val size: f32, val outside: bool,
        edit out: u8, val job: u64);
    fn band_under_layer = drb_band_under_layer(val sa: f32, val layer_alpha: f32, out out: f32);
    fn inner_half_alpha = drb_inner_half_alpha(
        val shape_alpha: f32, val outer_alpha: f32, val landed: f32, out out: f32);
    fn coverage_byte = drb_coverage_byte(val x: f32, out out: u8);
    fn multiply_planes = drb_multiply_planes(edit a: u8, slice b: u8);

    // The layer styles' planes, each in the `blood/` file its Rust module names; a style, a position, a technique or a
    // channel crosses as its place in `style_model`.
    fn blur_reach = drb_blur_reach(val sigma: f32, out out: u32);
    fn spread_split = drb_spread_split(
        val size: f32, val spread: f32, out dilate: f32, out sigma: f32);
    fn light_offset = drb_light_offset(val angle_deg: f32, val distance: f32, edit out: i32);
    fn grow_plane = drb_grow_plane(
        edit plane: u8, val w: u32, val h: u32, val px: f32, val outward: bool, val job: u64);
    fn shift_plane = drb_shift_plane(
        slice plane: u8, val w: u32, val h: u32, val dx: i32, val dy: i32, val fill: u8,
        edit out: u8);
    fn subtract_planes = drb_subtract_planes(edit a: u8, slice b: u8);
    fn invert_plane = drb_invert_plane(edit a: u8);
    fn stroke_band = drb_stroke_band(
        slice coverage: u8, val w: u32, val h: u32, val px: f32, val outside: bool, edit out: u8,
        val job: u64);
    fn has_partial = drb_has_partial(slice u: u8, out out: bool);
    fn aa_band = drb_aa_band(
        slice u: u8, val w: u32, val h: u32, val n: f32, edit full: u8, edit partial: u8,
        val job: u64);
    fn law_split = drb_law_split(val size: f32, val choke: f32, out n: u32, out width: u32);
    fn law_applies = drb_law_applies(val size: f32, val choke: f32, out out: bool);
    fn law_reach = drb_law_reach(val size: f32, val choke: f32, out out: u32);
    fn law_band = drb_law_band(
        slice u: u8, val w: u32, val h: u32, val n: u32, val binarized: bool, edit grown: u8,
        val job: u64);
    fn law_matte = drb_law_matte(
        slice grown: u8, val w: u32, val h: u32, val width: u32, edit ring: f64, edit column: f64,
        edit pass: f64, edit out: f64, val job: u64);
    fn law_bytes = drb_law_bytes(slice m: f64, edit out: u8);
    fn matte_split = drb_matte_split(
        val ratio: f32, val scaled: bool, val gamma: f32, val size: f32, val spread: f32,
        out dilate: f32, out sigma: f32);
    fn matte_field_len = drb_matte_field_len(
        val ratio: f32, val scaled: bool, val gamma: f32, val sigma: f32, val n: usize,
        out out: usize);
    fn matte_blur = drb_matte_blur(
        val ratio: f32, val scaled: bool, val gamma: f32, edit plane: u8, val w: u32, val h: u32,
        val sigma: f32, edit field: f32, val job: u64);
    fn apply_noise = drb_apply_noise(
        edit plane: u8, val w: u32, val x: i64, val y: i64, val amount: f32, val stream: u64,
        slice map: u8, slice cap: u8, val job: u64);
    fn noise_value = drb_noise_value(
        val v: u8, val amount: f32, val stream: u64, val lx: i64, val ly: i64, out unit: f32,
        out out: u8);
    fn texture_heights = drb_texture_heights(
        slice level: Placed, slice px: f32, val w: u32, val h: u32, val x: i64, val y: i64,
        edit out: f32, val job: u64);
    fn mask_heights = drb_mask_heights(edit t: f32, slice mask: u8);
    fn texture_gain = drb_texture_gain(
        val depth: f32, val invert: bool, val bevel_depth: f32, val size: f32, out out: f32);
    fn texture_slope = drb_texture_slope(
        slice t: f32, val w: u32, val h: u32, val x: i64, val y: i64, val k: i64, val gain: f32,
        edit out: f32);
    fn texture_shade = drb_texture_shade(val hx: f32, val hy: f32, slice light: f32, out out: f32);
    fn contour_effect_lut = drb_contour_effect_lut(
        slice contour: ContourRecord, val range: f32, val cap: f64, edit out: u8, out found: bool);
    fn contour_below_cap = drb_contour_below_cap(val range: f32, val cap: f64, edit out: u8);
    fn contour_bevel_lut = drb_contour_bevel_lut(
        slice contour: ContourRecord, val range: f32, edit out: u8, out found: bool);
    fn contour_values = drb_contour_values(slice contour: ContourRecord, edit out: f64);
    fn contour_map_plane = drb_contour_map_plane(
        edit plane: u8, val w: u32, slice lut: u8, val supported: bool, slice support: u8,
        val job: u64);
    fn contour_map_unit_plane = drb_contour_map_unit_plane(
        edit plane: f32, val w: u32, slice lut: u8, val job: u64);
    fn contour_read_lut = drb_contour_read_lut(slice lut: u8, val code: f64, out out: f64);
    fn contour_map_gloss = drb_contour_map_gloss(val d: f32, slice lut: u8, out out: f32);
    fn gradient_sampler = drb_gradient_sampler(
        val style: u32, val angle: f32, val scale: f32, slice area: f32, out out: SamplerNumbers);
    fn gradient_t = drb_gradient_t(
        slice sampler: SamplerNumbers, slice field: u16, val x: f32, val y: f32, out out: f32);
    fn gradient_sampler_row = drb_gradient_sampler_row(
        slice sampler: SamplerNumbers, slice stops: Stop, slice field: u16, val x: i64,
        val y: i64, val step: i64, edit out: [f32; 3]);
    fn gradient_sampler_color = drb_gradient_sampler_color(
        slice sampler: SamplerNumbers, slice stops: Stop, val t: f32, edit color: f32, out opacity: f32);
    fn gradient_color = drb_gradient_color(
        slice stops: Stop, val t: f32, edit color: f32, out opacity: f32);
    fn gradient_fill_bound = drb_gradient_fill_bound(val style: u32, out bracket: bool);
    fn gradient_box = drb_gradient_box(val aligned: bool, slice on: Placement, edit out: f32);
    fn glow_ramp_field = drb_glow_ramp_field(
        edit plane: u8, slice source: u8, val w: u32, val x: i64, val y: i64, slice stops: Stop,
        val jitter: f32, val stream: u64, val capped: bool, val k: f64, slice cap_plane: u8,
        edit field: u16, val job: u64);
    fn glow_t = drb_glow_t(
        val v: u8, val jitter: f32, val stream: u64, val lx: i64, val ly: i64, slice stops: Stop,
        out t: f32, out smoothed: f32);
    fn burst_t = drb_burst_t(
        slice coverage: u8, val w: u32, val h: u32, val position: u32, val size: f32,
        edit out: u16, val job: u64);
    fn stroke_box = drb_stroke_box(
        edit area: f32, val aligned: bool, val position: u32, val size: f32);
    fn burst_law = drb_burst_law(
        val position: u32, val size: f32, val distance: f32, val inside: bool, out out: f32);
    fn blend_if_weight = drb_blend_if_weight(
        slice ranges: BlendIfRange, slice source: f32, slice backdrop: f32, val bits: u32,
        out out: f32);
    fn blend_if_weight_ink = drb_blend_if_weight_ink(
        slice ranges: BlendIfRange, slice source: f32, slice backdrop: f32, val code_max: f32,
        out out: f32);
    fn blend_if_ramp = drb_blend_if_ramp(val v: f32, slice knees: f32, out out: f32);
    fn bevel_outside_cut = drb_bevel_outside_cut(
        val style: u32, val technique: u32, val size: f32, val altitude: f32, out n_out: u32,
        out cut: bool);
    fn bevel_cut_outside = drb_bevel_cut_outside(
        edit d: f32, slice coverage: u8, val w: u32, val h: u32, val n_out: u32, edit ring: f64,
        edit column: f64, edit members: f64, val job: u64);
    fn bevel_smooth_applies = drb_bevel_smooth_applies(
        val style: u32, val technique: u32, out out: bool);
    fn bevel_law_width = drb_bevel_law_width(val style: u32, val size: f32, out out: u32);
    fn bevel_pair_width = drb_bevel_pair_width(val v: f32, out out: u32);
    fn bevel_smooth_reach = drb_bevel_smooth_reach(
        val style: u32, val size: f32, val soften: f32, out out: u32);
    fn bevel_smooth_height = drb_bevel_smooth_height(
        slice coverage: u8, val w: u32, val h: u32, val width: u32, edit ring: f64,
        edit column: f64, edit pass: f64, edit pair: f64, edit out: f32, val job: u64);
    fn bevel_pillow_height = drb_bevel_pillow_height(
        slice height: f32, slice coverage: u8, edit out: f32);
    fn bevel_smooth_shade = drb_bevel_smooth_shade(
        slice height: f32, slice t: f32, val tgain: f32, val w: u32, val h: u32, val gain: f32,
        slice light: f32, val down: bool, edit out: f32, val job: u64);
    fn bevel_soften_shading = drb_bevel_soften_shading(
        edit d: f32, val w: u32, val h: u32, val width: u32, edit ring: f64, edit column: f64,
        edit pass: f64, edit pair: f64, val job: u64);
    fn bevel_chisel_applies = drb_bevel_chisel_applies(
        val style: u32, val technique: u32, out out: bool);
    fn bevel_facet_gain = drb_bevel_facet_gain(
        val style: u32, val technique: u32, val size: f32, val depth: f32, out out: f32);
    fn bevel_facet_height = drb_bevel_facet_height(
        slice signed: f32, val w: u32, val style: u32, val size: f32, edit out: f32, val job: u64);
    fn bevel_chisel_reach = drb_bevel_chisel_reach(
        val style: u32, val technique: u32, val size: f32, val soften: f32, out out: u32);

    // The effects themselves, each in the `blood/` file its Rust module names; `m` is a law's matte, empty where the law
    // does not run, and a glow's `field` is empty without a gradient.
    fn is_clear = drb_is_clear(slice plane: u8, out out: bool);
    fn fx_drop_shadow = drb_fx_drop_shadow(
        slice fx: Soft, slice contour: ContourRecord, slice coverage: u8, slice m: f64,
        edit plane: u8, val job: u64);
    fn fx_inner_shadow = drb_fx_inner_shadow(
        slice fx: Soft, slice contour: ContourRecord, slice coverage: u8, slice m: f64,
        edit plane: u8, out found: bool, val job: u64);
    fn fx_outer_glow = drb_fx_outer_glow(
        slice fx: Soft, slice contour: ContourRecord, val gradient: bool, slice stops: Stop,
        slice coverage: u8, slice m: f64, edit plane: u8, edit field: u16, val job: u64);
    fn fx_inner_glow = drb_fx_inner_glow(
        slice fx: Soft, val source: u32, slice contour: ContourRecord, val gradient: u32,
        slice stops: Stop, slice coverage: u8, slice m: f64, edit plane: u8, edit field: u16,
        out found: bool, val job: u64);
    fn full_choke_applies = drb_full_choke_applies(
        val size: f32, val choke: f32, val source: u32, out out: bool);
    fn full_choke_reach = drb_full_choke_reach(val size: f32, out out: u32);
    fn fx_satin = drb_fx_satin(
        slice fx: Soft, slice contour: ContourRecord, val invert: bool, slice coverage: u8,
        slice m: f64, edit plane: u8, val job: u64);
    fn satin_numbers = drb_satin_numbers(
        val size: f32, val distance: f32, out law: bool, out reach: u32, out sigma: f32);
    fn fx_color_overlay = drb_fx_color_overlay(
        slice coverage: u8, edit plane: u8, out found: bool, val job: u64);
    fn fx_gradient_overlay = drb_fx_gradient_overlay(
        slice coverage: u8, slice on: Visited, slice sampler: SamplerNumbers, slice field: u16,
        slice stops: Stop, edit out: u8, val job: u64);
    fn fx_tile_alpha = drb_fx_tile_alpha(
        slice level: Placed, slice px: f32, edit coverage: u8, slice on: Visited, val job: u64);
    fn fx_stroke_inner_band = drb_fx_stroke_inner_band(
        val position: u32, slice coverage: u8, val w: u32, val h: u32, val n: f32, edit band: u8,
        val job: u64);
    fn fx_stroke_gradient = drb_fx_stroke_gradient(
        edit band: u8, slice on: Visited, slice sampler: SamplerNumbers, slice field: u16,
        slice stops: Stop, val job: u64);
    fn fx_bevel_reach = drb_fx_bevel_reach(
        val style: u32, val technique: u32, val size: f32, val soften: f32, out out: u32);
    fn fx_bevel_light = drb_fx_bevel_light(slice fx: BevelRecord, edit out: f32);
    fn fx_bevel_map_height = drb_fx_bevel_map_height(
        slice fx: BevelRecord, slice contour: ContourRecord, edit plane: f32, val job: u64);
    fn fx_bevel_mask = drb_fx_bevel_mask(
        slice fx: BevelRecord, slice source: f32, edit mask: u8, val job: u64);
    fn fx_bevel_law_shade = drb_fx_bevel_law_shade(
        slice fx: BevelRecord, slice height: f32, slice mask: u8, slice level: Placed,
        slice texels: f32, edit out: f32, val job: u64);
    fn fx_bevel_chisel_height = drb_fx_bevel_chisel_height(
        slice fx: BevelRecord, slice coverage: u8, edit m: f32, val job: u64);
    fn fx_bevel_height_shade = drb_fx_bevel_height_shade(
        slice fx: BevelRecord, slice contour: ContourRecord, slice coverage: u8,
        slice level: Placed, slice texels: f32, edit out: f32, val job: u64);
    fn fx_bevel_light_planes = drb_fx_bevel_light_planes(
        slice shading: f32, val w: u32, slice gloss: ContourRecord, edit highlight: u8,
        edit shadow: u8, val job: u64);
    fn fx_bevel_banded = drb_fx_bevel_banded(
        slice plane: u8, slice band: u8, edit out: u8, out found: bool, val job: u64);

    // `blood/style_composite.blood` (its mix is below), `blood/precision_render.blood` and
    // `blood/precision_style_render.blood`.
    fn contribution_alpha = drb_contribution_alpha(
        slice on: ShapePlane, slice shape: u8, slice c: Landing, slice plane: u8, val band: bool,
        val px: i64, val py: i64, val scale: f32, val occluding_fill: f32, out out: f32);
    fn checked_alpha = drb_checked_alpha(
        val alpha: f32, val opacity: f32, val coverage: f32, out out: f32);
    fn typed_coverage_byte = drb_typed_coverage_byte(val a16: f32, val coverage: f32, out out: u8);
    fn style_plane_pixels = drb_style_plane_pixels(slice size: u32, val pad: u32, out out: u64, val refusal: u64);

    // `blood/cmyk_adjust.blood`, `blood/cmyk_adjust_ink.blood` and `blood/adjust_curves.blood`'s drawn maps. An op edits a
    // run of inks.
    fn ink_hue_saturation = drb_ink_hue_saturation(
        slice op: Sliders, slice table: f32, edit inks: [f32; 4]);
    fn ink_levels = drb_ink_levels(slice stages: LevelsStage, edit inks: [f32; 4]);
    fn ink_curve = drb_ink_curve(
        val p: usize, slice points: [f64; 2], slice m: f64, slice master_points: [f64; 2],
        slice master_m: f64, edit inks: [f32; 4]);
    fn ink_curve_maps = drb_ink_curve_maps(
        slice maps: u8, slice stages: u16, val depth_bits: u32, edit inks: [f32; 4]);
    fn ink_curve_is_straight = drb_ink_curve_is_straight(slice points: [f64; 2], out out: bool);
    fn ink_maps_are_identity = drb_ink_maps_are_identity(slice maps: u8, out out: bool);
    fn composed_map_table = drb_composed_map_table(
        slice master: u8, slice channel: u8, edit out: u16);
    fn spline_run = drb_spline_run(slice points: [f64; 2], slice m: f64, edit x: f64);
    fn read_map_run = drb_read_map_run(slice table: u16, val c: usize, edit rgb: f32);
    fn read_map_table = drb_read_map_table(slice table: u16, val v: f32, out out: f32);
    fn ink_tone = drb_ink_tone(slice inks: [f32; 4], edit out: f32);
    fn ink_mixer = drb_ink_mixer(slice rows: [f32; 5], edit inks: [f32; 4]);
    fn ink_mixer_is_identity = drb_ink_mixer_is_identity(slice rows: [f32; 5], out out: bool);
    fn ink_selective = drb_ink_selective(slice op: SelectiveColor, edit inks: [f32; 4]);
    fn ink_threshold = drb_ink_threshold(val level: f32, edit inks: [f32; 4]);
    fn ink_gradient_map = drb_ink_gradient_map(
        slice stops: InkStop, slice map: MapSettings, edit inks: [f32; 4]);
    fn ink_gradient_map_is_identity = drb_ink_gradient_map_is_identity(
        slice stops: InkStop, out out: bool);
    fn ink_replace_color = drb_ink_replace_color(
        slice listed: [f32; 4], val fuzziness: f32, slice edit: Sliders, slice table: f32,
        edit inks: [f32; 4]);
    fn ink_replace_weight = drb_ink_replace_weight(
        slice listed: [f32; 4], val fuzziness: f32, slice ink: f32, out out: f32);

    // `blood/cmyk_style_row.blood`: a styled record's passes over one row.
    fn ink_land_package = drb_ink_land_package(
        edit acc: [f32; 5], slice package: [f32; 5], slice row: RowAt, slice on: ShapePlane,
        slice shifts: [i32; 2], val opacity: f32);
    fn ink_backdrop_row = drb_ink_backdrop_row(
        slice t: [f32; 5], val punched: bool, slice b0: [f32; 5], edit out: [f32; 5]);
    fn ink_tone_inks = drb_ink_tone_inks(
        slice t: [f32; 5], slice pixels: LayerPixel, val fill: f32, val opacity: f32,
        val members: bool, edit out: [f32; 4], out count: usize);
    fn ink_routed_pixels = drb_ink_routed_pixels(
        slice t: [f32; 5], slice adjusted: [f32; 4], edit pixels: LayerPixel);
    fn ink_tone_interior = drb_ink_tone_interior(
        edit t: [f32; 5], slice row: RowAt, slice pixels: LayerPixel, slice adjusted: [f32; 4],
        slice ranges: BlendIfRange, slice under: [f32; 5], val code_max: f32, val fill: f32,
        val opacity: f32, val mode: i32, slice unit: [f32; 5]);
    fn ink_land_unit = drb_ink_land_unit(
        edit t: [f32; 5], slice row: RowAt, slice unit: [f32; 5], val fill: f32, val opacity: f32,
        val mode: i32);
    fn ink_land_routed = drb_ink_land_routed(
        edit t: [f32; 5], slice row: RowAt, slice pixels: LayerPixel, slice unit: [f32; 5],
        val punched: bool, slice b0: [f32; 5], val fill: f32, val opacity: f32, val mode: i32);
    fn ink_pixels_row = drb_ink_pixels_row(
        edit t: [f32; 5], slice row: RowAt, slice pixels: LayerPixel, slice ranges: BlendIfRange,
        slice under: [f32; 5], val code_max: f32, val fill: f32, val opacity: f32, val mode: i32);
    fn ink_clip_footprint = drb_ink_clip_footprint(
        edit buf: [f32; 5], slice row: RowAt, slice on: ShapePlane, slice shape: u8,
        slice pixels: LayerPixel, val step: i32);
    fn ink_restore_alphas = drb_ink_restore_alphas(edit t: [f32; 5], slice kept: [f32; 5]);
    fn ink_contribution_row = drb_ink_contribution_row(
        val pass: u32, edit t: [f32; 5], slice row: RowAt, slice on: ShapePlane, slice shape: u8,
        slice landings: Landing, slice plane: u8, slice half: u8, val blend: i32,
        slice numbers: f32, slice sampler: SamplerNumbers, slice field: u16, slice stops: Stop,
        slice level: Placed, slice texels: f32, slice beneath: [f32; 5]);

    // `blood/cmyk_artwork_render.blood`: a component's pass over a batch of the raster's pixels.
    fn ink_artwork_coverage = drb_ink_artwork_coverage(
        edit acc: [f32; 5], val start: usize, val width: usize, slice window: Window,
        slice samples: u16, slice ink: f32);
    fn ink_artwork_glyphs = drb_ink_artwork_glyphs(
        val start: usize, val width: usize, slice window: Window, slice bytes: u8,
        val opacity: f32, edit alphas: f32, edit glyphs: [u8; 3], out count: usize);
    fn ink_artwork_glyph_inks = drb_ink_artwork_glyph_inks(
        edit acc: [f32; 5], slice alphas: f32, slice converted: [f32; 4]);
    fn ink_artwork_fill = drb_ink_artwork_fill(edit acc: [f32; 5], slice ink: f32);
    fn ink_artwork_gradient = drb_ink_artwork_gradient(
        edit acc: [f32; 5], val start: usize, val width: usize, slice sampler: SamplerNumbers,
        slice cmy: Stop, slice black: Stop);
    fn ink_artwork_pattern = drb_ink_artwork_pattern(
        edit acc: [f32; 5], val start: usize, val width: usize, slice level: Placed,
        slice px: f32);
    fn ink_artwork_codes = drb_ink_artwork_codes(slice acc: [f32; 5], edit out: [u16; 5]);
    fn inside_layer_applies = drb_inside_layer_applies(
        val mode: i32, val adjusted: bool, out out: u32);
    fn inside_layer_weights = drb_inside_layer_weights(
        slice shape: u8, slice coverage: u8, val scale: f32, edit out: [f32; 2]);
    fn open_inside = drb_open_inside(
        slice t0: f32, slice now: f32, val a: f32, val clamp: bool, edit out: f32);
    fn land_inside = drb_land_inside(
        edit now: f32, slice open: f32, slice shadowed: f32, val a: f32, val clamp: bool);
    fn shadow_inside = drb_shadow_inside(
        edit now: [f32; 4], slice t0: [f32; 4], slice on: f32, slice cs: f32, val code: i32,
        val clamp: bool, val x: i64, val y: i64);

    // `blood/poisson.blood`.
    fn poisson_solve = drb_poisson_solve(
        val w: usize, val h: usize, slice covered: bool, slice usable: bool, slice b: f32,
        val max_diameter: usize, edit u: f32, val job: u64, val precision: bool,
        out unknowns: usize);
    fn poisson_sweep_budget = drb_poisson_sweep_budget(
        val unknowns: usize, val precision: bool, out out: u64);

    // `blood/rng.blood`, `blood/adjust_curves.blood` and `blood/sampling_gaussian.blood`.
    fn rng_at = drb_rng_at(val seed: u64, val a: u64, val b: u64, val c: u64, out state: u64);
    fn rng_next_u64 = drb_rng_next_u64(out state: u64, out out: u64);
    fn rng_next_unit_f32 = drb_rng_next_unit_f32(out state: u64, out out: f32);
    fn rng_next_unit_f64 = drb_rng_next_unit_f64(out state: u64, out out: f64);
    fn rng_below = drb_rng_below(out state: u64, val n: usize, out out: usize);
    fn spline_solve = drb_spline_solve(slice points: [f64; 2], edit m: f64);
    fn spline_value = drb_spline_value(
        slice points: [f64; 2], slice m: f64, val float: bool, val x: f64, out out: f64);
    fn gaussian_half_width = drb_gaussian_half_width(
        val sigma: f64, val extended: bool, out out: i64);
    fn gaussian_taps = drb_gaussian_taps(val sigma: f64, val half: i64, edit weights: f64);
    fn gaussian_runs_fast = drb_gaussian_runs_fast(
        val sigma: f64, slice range: RangeRecord, out out: bool);
    fn gaussian_working_rows = drb_gaussian_working_rows(
        val h: usize, val sigma: f64, slice range: RangeRecord, out out: usize);

    // `blood/artwork_coverage.blood` and the paths (`blood/path_*.blood`, `outline_*.blood`, `artwork_*.blood`,
    // `landmark_region.blood`, `vector_mask_combine.blood`), `blood/raw_local_coverage.blood`, `blood/layer_rect.blood` and
    // `blood/pattern_tile.blood`. `sizes` are the canvas's and the plane's width and height.
    fn segment_distance = drb_segment_distance(slice points: [f64; 2], out out: f64);
    // A shape crosses as `path_geometry::Records`, an operation as its FFI code, a list whose length only the
    // kernel knows through a context (`blood_host::Lists`).
    fn artwork_rasterize = drb_artwork_rasterize(
        slice commands: u8, slice points: [f64; 2], slice ops: u8, val rule: u32, slice size: u32,
        edit output: u16, val job: u64);
    fn artwork_scan = drb_artwork_scan(
        slice commands: u8, slice points: [f64; 2], slice ops: u8, val rule: u32, slice size: u32,
        edit output: u16, val context: u64);
    fn artwork_outline = drb_artwork_outline(
        slice commands: u8, slice points: [f64; 2], val by_subpath: bool, val context: u64,
        val job: u64);
    fn ops_hold_outside = drb_ops_hold_outside(slice ops: u8, out out: bool);
    fn op_from_word = drb_op_from_word(val word: i16, out out: u8, out found: bool);
    fn word_of_op = drb_word_of_op(val op: u8, out out: i16);
    fn window_place = drb_window_place(
        slice declared: i64, slice raster: u32, val per_pixel: usize, val most: usize,
        edit out: Window);
    fn window_at = drb_window_at(
        slice window: Window, val x: usize, val y: usize, out out: usize, out found: bool);
    fn window_totals = drb_window_totals(slice windows: Window, slice rgba: bool, edit out: usize);
    fn q4 = drb_q4(val v: f64, out out: f64);
    fn path_stored = drb_path_stored(val v: f64, out out: f64);
    fn path_store = drb_path_store(edit anchors: AnchorRecord);
    fn path_store_mapped = drb_path_store_mapped(edit points: [f64; 2]);
    fn path_transform = drb_path_transform(slice m: f64, edit anchors: AnchorRecord);
    fn path_refusal = drb_path_refusal(
        slice anchors: AnchorRecord, slice subpaths: SubpathRecord, val held: i64);
    fn path_segment_counts = drb_path_segment_counts(
        slice anchors: AnchorRecord, slice subpaths: SubpathRecord, edit counts: u64);
    fn path_commands = drb_path_commands(
        slice anchors: AnchorRecord, slice subpaths: SubpathRecord, slice origin: f64,
        val context: u64);
    fn path_bounds = drb_path_bounds(slice anchors: AnchorRecord, edit out: f64, out found: bool);
    fn path_coverage = drb_path_coverage(
        slice anchors: AnchorRecord, slice subpaths: SubpathRecord, slice ops: u8, val rule: u32,
        slice origin: i32, slice size: u32, edit output: u16, val job: u64);
    fn path_flattened = drb_path_flattened(
        slice anchors: AnchorRecord, slice subpaths: SubpathRecord, val tolerance: f64,
        val context: u64);
    fn path_hit = drb_path_hit(
        slice anchors: AnchorRecord, slice subpaths: SubpathRecord, slice press: f64,
        val handles: bool, edit out: HitRecord, out distance: f64);
    fn path_subpath_at = drb_path_subpath_at(
        slice anchors: AnchorRecord, slice subpaths: SubpathRecord, slice at: f64, out out: usize,
        out found: bool);
    fn path_insert = drb_path_insert(
        edit anchors: AnchorRecord, val closed: u64, val held: usize, val segment: usize, val t: f64,
        edit added: AnchorRecord, out found: bool);
    fn path_convert = drb_path_convert(
        slice anchors: AnchorRecord, val flags: u32, val anchor: usize,
        edit converted: AnchorRecord, out found: bool);
    fn path_trace = drb_path_trace(
        slice coverage: u16, slice size: u32, val tolerance: f64, edit seen: u8, val loops: bool,
        val context: u64, val job: u64);
    fn along_measured = drb_along_measured(
        slice anchors: AnchorRecord, val closed: u64, val reversed: bool, val context: u64);
    fn along_frames = drb_along_frames(
        slice points: [f64; 2], slice lengths: f64, val flags: u32, slice distances: f64,
        edit frames: PathFrame);
    fn envelope_points = drb_envelope_points(slice envelope: Envelope, edit points: [f64; 2]);
    fn envelope_bounds = drb_envelope_bounds(
        slice envelope: Envelope, slice area: f64, edit out: f64);
    fn outline_map_along = drb_outline_map_along(
        slice commands: u8, slice points: [f64; 2], slice along: [f64; 2], slice lengths: f64,
        val closed: bool, slice offsets: f64, val tolerance: f64, val context: u64);
    fn outline_map_envelope = drb_outline_map_envelope(
        slice commands: u8, slice points: [f64; 2], slice envelope: Envelope, val tolerance: f64,
        val context: u64);
    fn coverage_product = drb_coverage_product(edit out: u16, slice by: u16);
    fn landmark_band = drb_landmark_band(
        slice points: [f64; 2], val half_width: f64, val context: u64);
    fn landmark_spline = drb_landmark_spline(
        slice points: [f64; 2], edit out: AnchorRecord, out count: usize);
    fn landmark_coverage = drb_landmark_coverage(
        slice points: [f64; 2], slice loops: LoopRecord, slice regions: RegionRecord,
        slice size: u32, edit plane: u16, edit other: u16, edit output: u16, val job: u64);
    fn radial = drb_radial(slice places: [f64; 2], val hardness: f64, out out: f64);
    fn plane_clip = drb_plane_clip(
        slice sizes: u32, slice offset: i32, edit out: u32, out found: bool);
    fn coverage_bounds8 = drb_coverage_bounds8(
        slice mask: u8, slice sizes: u32, slice offset: i32, edit out: u32, out found: bool);
    fn coverage_bounds16 = drb_coverage_bounds16(
        slice mask: u16, slice sizes: u32, slice offset: i32, edit out: u32, out found: bool);
    fn pattern_row = drb_pattern_row(
        slice level: Placed, slice px: f32, val x: i64, val y: i64, val step: i64,
        edit out: [f32; 3]);
    fn pattern_sample = drb_pattern_sample(
        slice level: Placed, slice px: f32, val x: f64, val y: f64, edit out: f32);
    fn pattern_level_dims = drb_pattern_level_dims(
        val width: u32, val height: u32, val scale: f64, val angle: f64, edit out: u32);
    fn pattern_mip_level = drb_pattern_mip_level(val scale: f64, out out: u32);
    fn pattern_residual_scale = drb_pattern_residual_scale(
        val width: u32, val height: u32, val scale: f64, edit out: f64);
    fn pattern_halve_axis = drb_pattern_halve_axis(
        slice src: f32, val channels: usize, slice size: u32, val horizontal: bool, edit out: f32);
    fn pattern_turned = drb_pattern_turned(
        slice level: f32, val channels: usize, slice size: u32, slice scale: f64, val angle: f64,
        edit out: f32, out lattice: LatticeRecord, out found: bool);
    fn pattern_premultiplied = drb_pattern_premultiplied(slice rgba: [u8; 4], edit out: [f32; 4]);
    fn pattern_premultiply_ink = drb_pattern_premultiply_ink(edit texels: [f32; 5]);
    fn pattern_clamped_bilinear = drb_pattern_clamped_bilinear(
        slice px: f32, val width: u32, val height: u32, val u: f64, val v: f64, edit out: f64);

    // `blood/brush_coverage.blood`, which reads `blood/brush_texture.blood`. A footprint is `bounds`, four values;
    // `texture`, `shapes`, and `inks` with `ink`, are empty for none.
    fn brush_work = drb_brush_work(
        slice request: BrushRequest, val w: u32, val h: u32, slice dabs: f64, val start: u64,
        val cap: u64, out out: u64);
    fn brush_dab_work = drb_brush_dab_work(
        slice request: BrushRequest, val w: u32, val h: u32, slice dab: f64, out out: u64);
    fn brush_band_bound = drb_brush_band_bound(val diameter: f64, out out: u64);
    fn brush_band_count = drb_brush_band_count(
        slice request: BrushRequest, val w: u32, val h: u32, slice dab: f64, out out: u64);
    fn brush_footprint = drb_brush_footprint(
        val w: u32, val h: u32, slice dabs: f64, edit out: usize, out found: bool);
    fn brush_rotation = drb_brush_rotation(
        slice request: BrushRequest, out sin: f64, out cos: f64);
    fn brush_dab_coverage = drb_brush_dab_coverage(
        slice request: BrushRequest, slice dab: f64, val sin: f64, val cos: f64, val x: usize,
        val y: usize, out out: f64);
    fn brush_quantize = drb_brush_quantize(
        slice request: BrushRequest, val value: f64, out out: u16);
    fn brush_field = drb_brush_field(
        slice request: BrushRequest, val w: u32, val h: u32, slice dabs: f64, slice shapes: f64,
        slice texture: Texture, slice texels: f32, val ox: i64, val oy: i64, slice progress: f64,
        val job: u64, slice bounds: usize, edit field: f64, slice inks: f64, edit ink: f64);
    fn brush_quantized = drb_brush_quantized(
        slice request: BrushRequest, val w: u32, val h: u32, slice field: f64, slice bounds: usize,
        val job: u64, edit output: u16);
    fn brush_reference = drb_brush_reference(
        slice request: BrushRequest, val w: u32, val h: u32, slice dabs: f64, edit output: u16);

    // `blood/brush_colour.blood`, `blood/brush_dual.blood`, `blood/brush_dynamics.blood` and
    // `blood/paint_mode.blood`. A curve is its points and their second derivatives, both empty for none.
    fn colour_ink = drb_colour_ink(
        slice op: ColourDynamics, val index: u64, val dab: u32, edit out: f64);
    fn colour_inks_fit = drb_colour_inks_fit(slice dabs: f64, slice inks: f64, out out: bool);
    fn colour_ink_at = drb_colour_ink_at(
        slice field: f64, slice ink: f64, slice bounds: usize, val x: usize, val y: usize,
        edit out: f64);
    fn dual_walk = drb_dual_walk(
        val size: f64, val spacing: f64, slice scatter: Settings, val index: u64,
        slice anchor: f64, slice to: f64, val max_stamps: usize, edit out: f64, edit end: f64,
        out stamps: u64, out written: usize, out found: bool);
    fn dual_product = drb_dual_product(
        slice first: BrushRequest, val w: u32, val h: u32, slice f1: f64, slice a: usize,
        slice f2: f64, slice b: usize, val job: u64, edit output: u16);
    fn dynamics_nominal = drb_dynamics_nominal(
        slice op: Settings, slice size_points: [f64; 2], slice size_m: f64,
        slice opacity_points: [f64; 2], slice opacity_m: f64, val size: f64, val pressure: f64,
        val tilt_x: f64, val tilt_y: f64, edit out: f64, out found: bool);
    fn dynamics_dabs = drb_dynamics_dabs(
        slice op: Settings, slice size_points: [f64; 2], slice size_m: f64,
        slice opacity_points: [f64; 2], slice opacity_m: f64, val index: u64, slice sample: f64,
        edit out: f64, out laid: usize, out found: bool);
    fn paint_blend_class = drb_paint_blend_class(val code: i32, out class: i32);

    // `blood/retouch_brush.blood`, `blood/retouch_coverage.blood`, `blood/retouch_encoding.blood` and
    // `blood/retouch_smudge.blood`. A `line` is one row's pixels.
    fn retouch_blur_row = drb_retouch_blur_row(
        slice line: [f32; 4], slice taps: f64, edit strip: [f64; 4]);
    fn retouch_blur_columns = drb_retouch_blur_columns(
        slice strip: [f64; 4], slice taps: f64, val y: usize, slice line: [f32; 4],
        edit out: [f32; 3]);
    fn retouch_sharpen = drb_retouch_sharpen(
        slice line: [f32; 4], val extended: bool, edit target: [f32; 3]);
    fn retouch_sponge = drb_retouch_sponge(
        slice line: [f32; 4], val kind: i32, val vibrancy: i32, slice slider: Vibrance,
        val pivot: f32, val extended: bool, edit out: [f32; 3]);
    fn retouch_mix = drb_retouch_mix(
        slice source: f32, slice target: f32, val amount: f32, edit out: f32);
    fn retouch_mix_over = drb_retouch_mix_over(
        slice layer: f32, slice target: f32, val amount: f32, val frozen: bool, edit out: f32);
    fn coverage_get = drb_coverage_get(
        slice samples: u16, slice rect: u32, val x: i64, val y: i64, out out: u16);
    fn coverage_at = drb_coverage_at(
        slice samples: u16, slice rect: u32, val index: usize, val width: usize, out out: u16);
    fn coverage_bbox = drb_coverage_bbox(
        slice samples: u16, slice rect: u32, edit out: u32, out found: bool);
    fn coverage_crop = drb_coverage_crop(
        slice samples: u16, slice rect: u32, slice frame: i64, edit out: u16);
    fn coverage_selection_domain = drb_coverage_selection_domain(
        slice stroke: u16, slice stroke_rect: u32, slice selection: u16,
        slice selection_rect: u32, slice bounds: u32, val job: u64, edit domain: u16);
    fn brush_coverage_layer_rect = drb_brush_coverage_layer_rect(
        slice stroke: u16, slice rect: u32, slice size: u32, slice offset: i32, edit out: u32,
        out found: bool);
    fn brush_coverage_at = drb_brush_coverage_at(
        slice stroke: u16, slice selection: u16, val selected: bool, slice rect: u32, val x: i64,
        val y: i64, out out: f64);
    fn retouch_code = drb_retouch_code(val v: f32, val back: bool, out out: f32);
    fn retouch_encode_plane = drb_retouch_encode_plane(
        slice linear: [f32; 4], edit work: [f32; 4]);
    fn retouch_decode_changed = drb_retouch_decode_changed(
        slice work: [f32; 4], edit linear: [f32; 4]);
    fn smudge_work = drb_smudge_work(
        slice request: BrushRequest, val w: u32, val h: u32, slice dabs: f64, val cap: u64,
        out out: u64);
    fn smudge_stage_pixels = drb_smudge_stage_pixels(
        val field_pixels: u64, slice dabs: f64, out out: u64);
    fn smudge = drb_smudge(
        edit field: [f32; 4], edit stage: [f32; 4], slice rect: usize,
        slice request: BrushRequest, slice dabs: f64, val strength: f64, slice bytes: u8,
        slice wide: u16, slice place: i64, slice canvas: u32, val job: u64);

    // `blood/lens_model.blood`. `found` says whether the output before it was written, here and below.
    fn radial_map = drb_radial_map(
        slice center: f64, val radius: f64, slice point: f64, slice radial: f64, val scale: f64,
        edit out: f64);
    fn radial_unmap = drb_radial_unmap(
        slice center: f64, val radius: f64, slice point: f64, slice radial: f64, edit out: f64,
        out found: bool);
    fn radial_folds = drb_radial_folds(slice radial: f64, val rmax2: f64, out out: bool);
    fn radial_monotone = drb_radial_monotone(val r2: f64, slice radial: f64, out out: bool);
    fn vignette_radius = drb_vignette_radius(
        slice center: f64, val width: u32, val height: u32, out out: f64);
    fn vignette_stops = drb_vignette_stops(
        val stops: f64, val fraction: f64, val falloff: f64, out out: f64);
    fn profile_source = drb_profile_source(
        slice profile: ProfileRecord, val w: u32, val h: u32, slice q: f64, val channel: usize,
        edit out: f64, out found: bool);
    fn profile_stops = drb_profile_stops(
        slice profile: ProfileRecord, val w: u32, val h: u32, slice s: f64, out out: f64);

    // `blood/puppet_mesh.blood`.
    fn mesh_extent = drb_mesh_extent(
        slice mask: u8, val pw: usize, val ph: usize, val target: u64, val job: u64,
        out out: MaskBox, out count: u64, out spacing: u32);
    fn mesh_build = drb_mesh_build(
        slice mask: u8, val pw: usize, slice extent: MaskBox, slice base: i64, val spacing: u32,
        edit cells: [u32; 2], edit vertices: [f64; 2], edit triangles: [u32; 3], val job: u64,
        out frame: MeshFrame);
    fn mesh_grid = drb_mesh_grid(
        slice rect: Place, val target: u64, edit cells: [u32; 2], edit vertices: [f64; 2],
        edit triangles: [u32; 3], out frame: MeshFrame);
    fn outward_bounds = drb_outward_bounds(slice points: [f64; 2], out out: Place);
    fn mesh_locate = drb_mesh_locate(
        slice origin: f64, val spacing: f64, slice cells: [u32; 2], slice p: f64, out out: usize,
        out found: bool);
    fn mesh_snap = drb_mesh_snap(
        slice vertices: [f64; 2], slice triangle: u32, slice p: f64, out out: usize);

    // `blood/align_vignette.blood`. A frame, a grid or a radial is a slice of one.
    fn vignette_radial = drb_vignette_radial(slice rect: Place, out out: Radial);
    fn vignette_frame_stops = drb_vignette_frame_stops(
        slice radial: Radial, val coefficient: f64, val gain: f64, val x: f64, val y: f64,
        out out: f32);
    fn vignette_grids = drb_vignette_grids(
        slice frames: Frame, val most: usize, edit grids: PairGrid, val job: u64,
        out count: usize, out capacity: usize);
    fn vignette_place = drb_vignette_place(
        slice grid: PairGrid, val gx: usize, val gy: usize, edit out: i64, out found: bool);
    fn vignette_sample = drb_vignette_sample(
        slice grid: PairGrid, slice radial: Radial, slice place: i64, slice a: f64, slice b: f64,
        out out: Sample, out found: bool);
    fn vignette_fit = drb_vignette_fit(
        slice frames: Frame, slice radial: Radial, slice samples: Sample, val job: u64,
        out fitted: f64, out gain: f64);
    fn vignette_objective = drb_vignette_objective(
        slice samples: Sample, val frames: usize, val a: f64, out out: f64);

    // `blood/align_distortion.blood`, `blood/align_distortion_match.blood`,
    // `blood/align_distortion_pair.blood`. Matched points are four numbers, a point and its place.
    fn distortion_step = drb_distortion_step(slice rect: Place, out out: i64);
    fn distortion_folds = drb_distortion_folds(slice rect: Place, val k: f64, out out: bool);
    fn distortion_grids = drb_distortion_grids(
        slice frames: Frame, slice anchors: usize, val most: usize,
        edit grids: align_distortion::PairGrid, val job: u64, out capacity: usize);
    fn distortion_solve = drb_distortion_solve(
        slice frames: Frame, slice grids: align_distortion::PairGrid, val start: f64,
        edit matches: Match, val from: f64, val to: f64, val job: u64, out coefficient: f64,
        edit pairs: [f64; 9], out total: f64, out kept: u64);
    fn distortion_chain = drb_distortion_chain(
        slice grids: align_distortion::PairGrid, slice pairs: [f64; 9], edit maps: [f64; 9]);
    fn match_place = drb_match_place(
        slice frames: Frame, slice grid: align_distortion::PairGrid, slice map: f64,
        slice lens: f64, val px: i64, val py: i64, edit taps: Tap, out out: Candidate,
        out found: bool);
    fn match_weigh = drb_match_weigh(
        slice taps: Tap, slice read: [f64; 4], edit patch: f64, out norm: f64, out found: bool);
    fn match_coarse = drb_match_coarse(
        slice patch: f64, val norm: f64, slice window: f64, edit out: i64, out found: bool);
    fn match_fine = drb_match_fine(
        slice patch: f64, val norm: f64, slice window: f64, val s: i64, slice c: i64,
        edit scores: f64, edit out: f64, out found: bool);
    fn homography = drb_homography(slice pairs: [f64; 4], edit out: f64, out found: bool);
    fn pair_coefficient = drb_pair_coefficient(
        slice from: Place, slice to: Place, slice pairs: [f64; 4], out k: f64, edit map: f64,
        out found: bool);

    // `blood/align_projection.blood`. A status past 2 is a refusal (`align_projection::checked`).
    fn projection_new = drb_projection_new(
        val kind: u64, val focal: f64, slice rotation: f64, slice centre: f64, slice origin: f64,
        slice source: Place, val distortion: f64, out out: LayerProjection);
    fn projection_plane = drb_projection_plane(
        slice map: f64, slice source: Place, val distortion: f64, out out: LayerProjection);
    fn projection_dest_rect = drb_projection_dest_rect(
        slice projection: LayerProjection, val most: u64, out out: Place);
    fn projection_inverse = drb_projection_inverse(
        slice projection: LayerProjection, slice p: f64, edit out: f64, out found: bool);
    fn projection_forward = drb_projection_forward(
        slice projection: LayerProjection, slice q: f64, edit out: f64, out found: bool);

    // `blood/doc_transform.blood` and `blood/doc_perspective.blood`. A matrix is its elements in order.
    fn affine_determinant = drb_affine_determinant(slice m: f64, out out: f64);
    fn affine_apply = drb_affine_apply(slice m: f64, val x: f64, val y: f64, edit out: f64);
    fn affine_inverse = drb_affine_inverse(slice m: f64, edit out: f64, out found: bool);
    fn homography_solve = drb_homography_solve(
        slice rect: f64, slice quad: f64, edit out: f64, out found: bool);
    fn homography_determinant = drb_homography_determinant(slice m: f64, out out: f64);
    fn homography_inverse = drb_homography_inverse(slice m: f64, edit out: f64, out found: bool);
    fn quad_mean_scale = drb_quad_mean_scale(slice quad: f64, val lw: u32, val lh: u32, out out: f64);

    // `blood/puppet_cholesky.blood`, for the tests, and `blood/puppet_arap.blood`. A status past 2 is a
    // refusal (`puppet_arap::solve_counted`).
    fn cholesky_order = drb_cholesky_order(slice lower: Entry, edit rows: Row, out total: usize);
    fn cholesky_factor = drb_cholesky_factor(
        slice rows: Row, slice lower: Entry, edit values: f64, val job: u64);
    fn cholesky_solve = drb_cholesky_solve(slice rows: Row, slice values: f64, edit b: f64);
    fn puppet_prepare = drb_puppet_prepare(
        slice origin: f64, val spacing: f64, slice cells: [u32; 2], slice rest: [f64; 2],
        slice triangles: [u32; 3], slice pins: Pin, edit positions: [f64; 2],
        edit snapped: PosePin, edit free: u64, edit elements: Element, edit lower: Entry,
        edit constant: [f64; 2], edit rows: Row, val job: u64, out size: SystemSize,
        edit blame: u64);
    fn puppet_solve = drb_puppet_solve(
        slice triangles: [u32; 3], val mode: u32, slice free: u64, slice elements: Element,
        slice lower: Entry, slice constant: [f64; 2], slice rows: Row, edit values: f64,
        edit positions: [f64; 2], val job: u64, out steps: u64);

    // `blood/puppet_render.blood`. A map is its triangles, a slice of one grid, its offsets and its entries;
    // `rects` are the source's and the destination's; a `context` is a `blood_host::Walk<f64>`.
    fn pose_triangles = drb_pose_triangles(
        slice rest: [f64; 2], slice triangles: [u32; 3], slice positions: [f64; 2],
        slice pins: PosePin, edit out: MapTriangle);
    fn map_buckets = drb_map_buckets(
        slice triangles: MapTriangle, val cell: f64, edit boxes: [f64; 4], out grid: Buckets);
    fn map_offsets = drb_map_offsets(
        slice grid: Buckets, slice boxes: [f64; 4], edit offsets: usize);
    fn map_entries = drb_map_entries(
        slice grid: Buckets, slice boxes: [f64; 4], slice offsets: usize, edit entries: u32);
    fn map_locate = drb_map_locate(
        slice triangles: MapTriangle, slice grid: Buckets, slice offsets: usize,
        slice entries: u32, slice p: f64, out tag: u32, edit out: f64, out found: bool);
    fn render_pose = drb_render_pose(
        slice triangles: MapTriangle, slice grid: Buckets, slice offsets: usize,
        slice entries: u32, slice rects: Place, val planes: usize, val context: u64, val job: u64);
    fn render_projection = drb_render_projection(
        slice projection: LayerProjection, slice rects: Place, val planes: usize,
        val context: u64, val job: u64);
    fn preview_over = drb_preview_over(slice proxy: u32, slice rects: Place, out out: Preview);
    fn render_preview = drb_render_preview(
        slice triangles: MapTriangle, slice grid: Buckets, slice offsets: usize,
        slice entries: u32, slice preview: Preview, slice proxy: u32, slice source: Place,
        val context: u64);

    // `blood/perspective_plane.blood`, `blood/perspective_mesh.blood` and `blood/perspective_warp.blood`. A layout is its
    // vertices, quads, shared edges and maps; a status past 2 is a refusal, with the quads to blame.
    fn plane_resolve = drb_plane_resolve(
        slice request: PlaneQuad, slice wanted: Straighten, slice anchor: f64,
        edit vertices: [[f64; 2]; 2], edit quads: [u32; 4], edit shared_edges: [u32; 2],
        edit straighten: Straighten, edit forward: [f64; 9], edit inverse: [f64; 9],
        out size: LayoutSize, edit blame: usize);
    fn plane_subdivisions = drb_plane_subdivisions(
        slice vertices: [[f64; 2]; 2], slice quads: [u32; 4], slice shared_edges: [u32; 2],
        slice forward: [f64; 9], edit out: u32);
    fn plane_build = drb_plane_build(
        slice vertices: [[f64; 2]; 2], slice quads: [u32; 4], slice shared_edges: [u32; 2],
        slice forward: [f64; 9], slice subdivisions: u32, edit rest: [f64; 2],
        edit warped: [f64; 2], edit triangles: PlaneTriangle, edit ranges: [usize; 2],
        out count: usize, out blame: usize);
    fn extension_pins = drb_extension_pins(
        slice vertices: [[f64; 2]; 2], slice quads: [u32; 4], slice shared_edges: [u32; 2],
        slice forward: [f64; 9], slice inverse: [f64; 9], slice plane_rest: [f64; 2],
        slice plane_warped: [f64; 2], slice plane_triangles: PlaneTriangle,
        slice subdivisions: u32, slice ranges: [usize; 2], slice rest: [f64; 2],
        slice triangles: [u32; 3], edit pins: Pin, edit by_plane: u64, val job: u64,
        out count: usize);
    fn extension_map = drb_extension_map(
        slice vertices: [[f64; 2]; 2], slice quads: [u32; 4], slice shared_edges: [u32; 2],
        slice forward: [f64; 9], slice inverse: [f64; 9], slice plane_rest: [f64; 2],
        slice plane_warped: [f64; 2], slice plane_triangles: PlaneTriangle,
        slice subdivisions: u32, slice ranges: [usize; 2], slice rest: [f64; 2],
        slice triangles: [u32; 3], slice positions: [f64; 2], slice by_plane: u64,
        edit out: MapTriangle);

    // `blood/perspective_crop.blood`, `blood/crop_background.blood` and `blood/trim_bounds.blood`. A `context` is a
    // `blood_host::Inks`.
    fn crop_source_map = drb_crop_source_map(
        slice quad: f64, val width: u32, val height: u32, val most: u64, edit out: f64);
    fn crop_destination_point = drb_crop_destination_point(
        slice g: f64, val x: f64, val y: f64, edit out: f64);
    fn crop_style_factor = drb_crop_style_factor(
        slice quad: f64, val width: u32, val height: u32, out out: f64);
    fn pad_rect = drb_pad_rect(
        slice extent: Place, slice matrix: f64, slice window: Place, val most: u64,
        out out: Place, out found: bool);
    fn pad_fits = drb_pad_fits(val len: usize, slice rects: Place, out out: bool);
    fn pad_u8 = drb_pad_u8(slice src: [u8; 4], slice rects: Place, edit out: [u8; 4]);
    fn pad_u16 = drb_pad_u16(slice src: [u16; 4], slice rects: Place, edit out: [u16; 4]);
    fn pad_f32 = drb_pad_f32(slice src: [f32; 4], slice rects: Place, edit out: [f32; 4]);
    fn pad_cmyk = drb_pad_cmyk(slice src: [u16; 5], slice rects: Place, edit out: [u16; 5]);
    fn trim_u8 = drb_trim_u8(
        slice pixels: [u8; 4], slice size: u32, val basis: u32, val edges: u32, edit out: u32,
        out found: bool);
    fn trim_u16 = drb_trim_u16(
        slice pixels: [u16; 4], slice size: u32, val basis: u32, val edges: u32, edit out: u32,
        out found: bool);
    fn trim_f32 = drb_trim_f32(
        slice pixels: [f32; 4], slice size: u32, val basis: u32, val edges: u32, edit out: u32,
        out found: bool);
    fn trim_cmyk = drb_trim_cmyk(
        val context: u64, slice size: u32, val basis: u32, val edges: u32, edit out: u32,
        out found: bool);

    // `blood/feature_points.blood` and `blood/feature_register.blood`.
    fn feature_detect = drb_feature_detect(
        slice samples: u8, val width: usize, val height: usize, edit places: [f64; 2],
        edit descriptors: [f32; 64], out count: usize);
    fn feature_register = drb_feature_register(
        slice floating: u8, slice reference: u8, val width: u32, val height: u32, edit map: f64,
        edit pairs: [f64; 4], out count: usize, out departure: f64, out found: bool);
    fn feature_distance = drb_feature_distance(
        slice a: [f32; 64], slice b: [f32; 64], out out: f32);
    fn feature_draws = drb_feature_draws(val count: usize, val n: usize, out out: u64);

    // `blood/sampling.blood` and `blood/doc_transform.blood`. A `context` is a `blood_host::Hosted`. `sizes` are
    // the source's width and height, then the destination's; `ends` says where each accumulator's
    // taps end.
    fn quantize_u8 = drb_quantize_u8(val value: f32, out out: u8);
    fn quantize_u16 = drb_quantize_u16(val value: f32, out out: u16);
    fn accumulate_u8 = drb_accumulate_u8(
        slice samples: u8, slice ends: usize, slice weights: f32, edit acc: f32);
    fn accumulate_u16 = drb_accumulate_u16(
        slice samples: u16, slice ends: usize, slice weights: f32, edit acc: f32);
    fn accumulate_extended = drb_accumulate_extended(
        slice samples: [f32; 4], slice ends: usize, slice weights: f32, edit acc: f32);
    fn straight_u8 = drb_straight_u8(slice acc: f32, edit out: u8);
    fn straight_u16 = drb_straight_u16(slice acc: f32, edit out: u16);
    fn straight_extended = drb_straight_extended(
        slice acc: f32, slice range: ColorRange, edit out: f32);
    fn premultiply_bytes = drb_premultiply_bytes(slice src: u8, edit out: [f32; 4]);
    fn straight_bytes = drb_straight_bytes(slice low: [f32; 4], edit out: u8);
    fn kernel_weights = drb_kernel_weights(
        val kernel: i32, val precise: bool, val s: f64, edit out: f32, out first: i64);
    fn kernel_weights_f64 = drb_kernel_weights_f64(
        val kernel: i32, val s: f64, edit out: f64, out first: i64);
    fn resize_fields = drb_resize_fields(
        slice source: f32, val planes: usize, slice sizes: u32, edit intermediate: f32,
        edit out: f32, val job: u64);
    fn source_map_row_start = drb_source_map_row_start(
        slice map: SourceMap, val j: u32, edit out: f64);

    // `blood/sampling_walk.blood` and `blood/sampling_linear.blood`. A `kernel` below 0 is point sampling;
    // `flags` bit 0 is binary64 weights, bit 1 a report each row.
    fn walk_map = drb_walk_map(
        slice sizes: u32, val kernel: i32, val planes: usize, val context: u64, val job: u64);
    fn walk_resample = drb_walk_resample(
        slice sizes: u32, slice rows: u32, slice map: SourceMap, val kernel: i32, val flags: u32,
        val planes: usize, val context: u64, val job: u64);
    fn walk_resize = drb_walk_resize(
        slice sizes: u32, val kernel: i32, val planes: usize, edit intermediate: f32,
        val reports: bool, val context: u64, val job: u64);
    fn straight_linear_u8 = drb_straight_linear_u8(slice acc: f32, edit linear: f32, out alpha: u8);
    fn straight_linear_u16 = drb_straight_linear_u16(
        slice acc: f32, edit linear: f32, out alpha: u16);

    // `blood/filter_kernels.blood` and `blood/sampling_denoise.blood`. A `kind` and its numbers are
    // `FilterKind`'s, a `rule` a `SampleRange` clamp, by their codes there.
    fn filter_straight = drb_filter_straight(
        slice range: RangeRecord, slice value: f32, edit out: f32);
    fn filter_alpha_floor = drb_filter_alpha_floor(slice range: RangeRecord, out out: f64);
    fn filter_finish = drb_filter_finish(
        slice range: RangeRecord, val rule: i32, val channel: usize, val v: f64, out out: f64);
    fn filter_evaluated = drb_filter_evaluated(
        val kind: i32, val a: f64, val b: f64, slice source: f32, slice neighborhood: f32,
        slice range: RangeRecord, edit out: f32);
    fn filter_combined = drb_filter_combined(
        val kind: i32, val a: f64, val b: f64, val w: usize, slice range: RangeRecord,
        edit plane: [f32; 4], val context: u64, val job: u64);
    fn neighborhood_working = drb_neighborhood_working(
        slice n: NeighborhoodRecord, val w: usize, val h: usize, slice range: RangeRecord,
        out rows: usize, out numbers: usize);
    fn neighborhood_plane = drb_neighborhood_plane(
        slice n: NeighborhoodRecord, val w: usize, val h: usize, slice range: RangeRecord,
        edit rows: [f32; 4], edit numbers: f64, edit out: [f32; 4], val context: u64, val job: u64);
    fn denoise_radii = drb_denoise_radii(val sigma: f64, out luma: usize, out chroma: usize);

    // `blood/sampling_box.blood`. A status past 2 is a refusal (`sampling_box::checked`).
    fn box_window = drb_box_window(
        val w: usize, val h: usize, val before: usize, val after: usize, out out: Rows);
    fn box_ring_len = drb_box_ring_len(val w: usize, val h: usize, val r: usize, out out: usize);
    fn box_ready = drb_box_ready(slice rows: Rows, out out: bool);
    fn box_push = drb_box_push(out rows: Rows, slice line: f64, edit ring: f64, val job: u64);
    fn box_emit = drb_box_emit(out rows: Rows, slice ring: f64, edit column: f64, val job: u64);
    fn box_sum = drb_box_sum(
        slice plane: Rows, edit ring: f64, edit column: f64, edit out: f64, val context: u64,
        val job: u64);
    fn box_pair = drb_box_pair(
        val w: usize, val h: usize, val width: u32, edit ring: f64, edit column: f64,
        edit pass: f64, edit out: f64, val context: u64, val job: u64);

    // The neighbourhoods and the Gaussians, each in the `blood/` file its Rust module names. A `frame`
    // is the plane's width and height, then the band's two rows.
    fn disc_offsets = drb_disc_offsets(val radius: f64, edit out: [i32; 2], out count: usize);
    fn median_band = drb_median_band(
        slice frame: usize, val radius: f64, edit out: [f32; 4], val context: u64, val job: u64);
    fn gaussian_band = drb_gaussian_band(
        slice frame: usize, val sigma: f64, slice range: RangeRecord, edit working: [f32; 4],
        edit out: [f32; 4], val context: u64, val job: u64);
    fn fast_gaussian_band = drb_fast_gaussian_band(
        slice frame: usize, val sigma: f64, edit win: [f32; 4], edit out: [f32; 4],
        val context: u64, val job: u64);
    fn deriche = drb_deriche(val sigma: f64, edit out: f64);
    fn fitted_line = drb_fitted_line(
        val radius: f64, out l: usize, out alpha: f64, out pad: usize);
    fn fitted_blur_band = drb_fitted_blur_band(
        slice frame: usize, val radius: f64, val unit: bool, edit win: [f32; 4],
        edit col: [f64; 4], edit col_scratch: [f64; 4], edit out: [f32; 4], val context: u64,
        val job: u64);
    fn nearest_odd = drb_nearest_odd(val x: f32, out out: u32);
    fn feather_u8 = drb_feather_u8(
        edit mask: u8, val width: u32, val height: u32, val radius: f32, val job: u64);
    fn feather_f32 = drb_feather_f32(
        edit mask: f32, val width: u32, val height: u32, val radius: f32, val job: u64);
    fn sigma_for_size = drb_sigma_for_size(val size_px: f32, out out: f32);
    fn feather_radius = drb_feather_radius(val sigma: f32, out out: f32);
    fn downsample_factor = drb_downsample_factor(val sigma: f32, out out: u32);
    fn reduced_sigma = drb_reduced_sigma(val sigma: f32, val f: u32, out out: f32);
    fn plane_blur_u8 = drb_plane_blur_u8(
        edit plane: u8, val w: u32, val h: u32, val sigma: f32, val job: u64);
    fn plane_blur_f32 = drb_plane_blur_f32(
        edit plane: f32, val w: u32, val h: u32, val sigma: f32, val job: u64);

    // The spatial blurs and Offset, likewise.
    fn disc_plane = drb_disc_plane(
        val w: usize, val h: usize, val reach: usize, val weight: i32, val brightness: f64,
        val threshold: f64, val alpha_floor: f64, edit spans: u32, edit ring: [f64; 5],
        edit out: [f32; 4], slice contexts: u64, val job: u64);
    fn radial_work = drb_radial_work(
        slice ask: u32, slice frame: ops_spatial::Frame, val per_sample: u64, val most: u64,
        out out: u64);
    fn radial_plane = drb_radial_plane(
        val w: usize, val h: usize, slice ask: u32, slice center: f64,
        slice frame: ops_spatial::Frame, slice range: RangeRecord, edit out: [f32; 4], val context: u64, val job: u64);
    fn sample_corners = drb_sample_corners(
        val w: usize, val h: usize, val qx: f64, val qy: f64, val interpolate: bool,
        edit at: usize, edit weight: f64);
    fn sample_mixed = drb_sample_mixed(slice p: [f32; 4], slice weight: f64, edit out: f64);
    fn motion_plane = drb_motion_plane(
        val w: usize, val h: usize, val angle: f64, val distance: u32, slice range: RangeRecord,
        edit out: [f32; 4], val context: u64, val job: u64);
    fn offset_plane = drb_offset_plane(
        val w: usize, val h: usize, slice offsets: i64, val edge: i32, val fill: f32,
        slice frame: ops_spatial::Frame, edit out: [f32; 4], val context: u64, val job: u64);

    // `blood/plane_scale_offset.blood` (a status past 2 is a refusal), `blood/plane_swatch.blood`,
    // `blood/layer_detail.blood` and `blood/thumbnail_reduce.blood`.
    fn plane_blend_new = drb_plane_blend_new(
        val mode: i32, val scale: f32, val offset: f32, out scaled: i32);
    fn plane_blend_triple = drb_plane_blend_triple(
        val scaled: i32, val code: i32, val scale: f32, val offset: f32, slice b: f32,
        slice s: f32, val opacity: f32, val x: i64, val y: i64, edit out: f32);
    fn plane_ink_u8 = drb_plane_ink_u8(slice swatch: u8, out out: u8);
    fn plane_ink_u16 = drb_plane_ink_u16(slice rgb: f64, out out: u16);
    fn color_plane_hole = drb_color_plane_hole(slice swatch: u8, out out: f32);
    fn plane_fill_value = drb_plane_fill_value(slice rgb: f32, out out: f32);
    fn layer_difference = drb_layer_difference(val code: i32, slice t: f32, slice s: f32, edit out: f32);
    fn area_split = drb_area_split(
        val s: u32, val n: u32, val m: u32, out index: usize, out inside: f64, out spill: f64);
    fn box_row = drb_box_row(
        slice values: u8, slice ends: u32, val y: u32, val h: u32, val sh: u32, edit current: f64,
        edit next: f64);
    fn box_reduced = drb_box_reduced(
        val w: u32, val h: u32, val k: u32, edit out: u8, val context: u64, val job: u64);

    // `blood/adjust_guide.blood`. `ranges` are the two blurs' parts of the job.
    fn guide_grid = drb_guide_grid(val w: u32, val h: u32, val radius: f32, out out: Grid);
    fn guide_at_u8 = drb_guide_at_u8(
        slice plane: u8, slice grid: Grid, val x: u32, val y: u32, out out: f32);
    fn guide_row_u8 = drb_guide_row_u8(
        slice plane: u8, slice grid: Grid, slice at: u32, val y: u32, edit out: f32);
    fn guide_row_f32 = drb_guide_row_f32(
        slice plane: f32, slice grid: Grid, slice at: u32, val y: u32, edit out: f32);
    fn guide_at_f32 = drb_guide_at_f32(
        slice plane: f32, slice grid: Grid, val x: u32, val y: u32, out out: f32);
    fn guide_u8 = drb_guide_u8(
        val w: u32, val h: u32, val radius: f32, slice ranges: [f64; 2], edit plane: u8,
        val context: u64, val job: u64);
    fn guide_f32 = drb_guide_f32(
        val w: u32, val h: u32, val radius: f32, slice ranges: [f64; 2], edit plane: f32,
        val context: u64, val job: u64);

    // `blood/sampling_surface.blood`, `blood/sampling_presence.blood`, `blood/sampling_dehaze.blood` and
    // `blood/sampling_smart_sharpen.blood`. A plane that is not there is empty: `light` and `veiled` (the
    // airlight and the veil), a base's delta, a classifier.
    fn surface_rows = drb_surface_rows(
        slice frame: usize, val radius: u32, val threshold: f64, slice range: RangeRecord,
        edit column_alpha: u32, edit column_value: u32, edit out: [f32; 4], val context: u64,
        val job: u64);
    fn presence_passes = drb_presence_passes(
        slice p: Presence, val w: u32, val h: u32, edit out: u32);
    fn presence_rings_len = drb_presence_rings_len(
        val w: usize, val h: usize, val radius: u32, out out: usize);
    fn presence_sigma = drb_presence_sigma(val radius: u32, out out: f64);
    fn presence_base = drb_presence_base(
        val w: usize, val h: usize, val radius: u32, val epsilon_level: f64,
        slice range: RangeRecord, slice light: f64, slice veiled: f32, val amount: f64,
        edit rings: f64, edit correction: [f32; 4], val context: u64, val job: u64);
    fn presence_base_delta = drb_presence_base_delta(
        slice correction: [f32; 4], edit out: f32, val job: u64);
    fn presence_finish = drb_presence_finish(
        slice p: Presence, val w: usize, val h: usize, slice range: RangeRecord, slice light: f64,
        slice veiled: f32, slice fine: f32, slice mid: f32, slice coarse: f32, edit out: [f32; 4],
        val context: u64, val job: u64);
    fn dehaze_airlight = drb_dehaze_airlight(
        val n: usize, edit light: f64, out found: bool, val context: u64, val job: u64);
    fn dehaze_veil_base = drb_dehaze_veil_base(
        val w: usize, val h: usize, slice light: f64, val radius: u32, edit rings: f64,
        edit correction: [f32; 4], val context: u64, val job: u64);
    fn dehaze_veil = drb_dehaze_veil(
        val w: usize, val h: usize, slice light: f64, edit plane: f32, val context: u64,
        val job: u64);
    fn dehaze_pixel = drb_dehaze_pixel(
        slice p: f32, slice light: f64, val veiled: f32, val amount: f64, val extended: bool,
        edit out: f32);
    fn presence_deltas = drb_presence_deltas(
        slice p: Presence, slice bases: f32, val luma: f64, edit out: f64);
    fn sharpen_numbers = drb_sharpen_numbers(
        val noise: f64, val radius: f64, out level: f64, out lens: u32, out motion: u32);
    fn sharpen_fade_weight = drb_sharpen_fade_weight(
        slice s: SharpenRecord, val shadow: f64, val highlight: f64, out out: f64);
    fn sharpen_tone = drb_sharpen_tone(
        val w: usize, val h: usize, val radius: usize, slice range: RangeRecord, slice delta: f32,
        edit rings: f64, edit out: f32, val context: u64, val job: u64);
    fn sharpen_low_pass = drb_sharpen_low_pass(
        slice s: SharpenRecord, val w: usize, val h: usize, slice range: RangeRecord,
        slice delta: f32, edit working: [f32; 4], edit spans: u32, edit ring: [f64; 5],
        edit out: [f32; 4], val context: u64, val job: u64);
    fn sharpen_combine = drb_sharpen_combine(
        slice s: SharpenRecord, val w: usize, val h: usize, slice range: RangeRecord,
        slice delta: f32, slice shadow: f32, slice highlight: f32, edit low: [f32; 4],
        val context: u64, val job: u64);

    // `blood/sampling_lens.blood`. `gains` is the host of the caller's own vignette gain, or 0.
    fn lens_facts = drb_lens_facts(slice lens: LensRecord, out out: Facts);
    fn lens_fill_scale = drb_lens_fill_scale(
        slice lens: LensRecord, val w: u32, val h: u32, val least: u32, val most: u32,
        out out: u32);
    fn lens_source_point = drb_lens_source_point(
        slice lens: LensRecord, val w: u32, val h: u32, slice at: f64, val channel: usize,
        edit out: f64, out found: bool);
    fn lens_plane = drb_lens_plane(
        slice lens: LensRecord, val w: u32, val h: u32, slice range: RangeRecord,
        edit out: [f32; 4], val gains: u64, val context: u64, val job: u64);
    fn lens_vignetted = drb_lens_vignetted(edit p: f32, val stops: f32, val extended: bool);

    // `blood/sampling_develop_filter.blood`, `blood/local_detail.blood`, `blood/raw_local_tone.blood`,
    // `blood/raw_local_range.blood` and `blood/lab.blood`.
    fn develop_mapped = drb_develop_mapped(
        slice controls: f64, val w: u32, val h: u32, out out: sampling_develop_filter::Mapped);
    fn develop_linear_front = drb_develop_linear_front(slice s: Stages, edit rgb: f32);
    fn develop_guide = drb_develop_guide(
        slice s: Stages, val w: u32, val h: u32, val radius: f32, slice ranges: [f64; 2],
        edit plane: f32, val context: u64, val job: u64);
    fn develop_toned = drb_develop_toned(
        slice s: Stages, val w: usize, val h: usize, val flags: u32, slice guide: f32,
        slice grid: Grid, edit out: [f32; 4], val context: u64, val job: u64);
    fn develop_finish = drb_develop_finish(
        slice s: Stages, val w: usize, edit out: [f32; 4], val job: u64);
    fn local_detail_valid = drb_local_detail_valid(
        val sharpness: f64, val noise_reduction: f64, out out: bool);
    fn local_detail_mapped = drb_local_detail_mapped(
        val sharpness: f64, val noise_reduction: f64, out out: local_detail::Mapped);
    fn local_tone_valid = drb_local_tone_valid(slice t: LocalTone, out out: bool);
    fn local_tone_mapped = drb_local_tone_mapped(
        slice t: LocalTone, val w: u32, val h: u32, out out: raw_local_tone::Mapped);
    fn local_range_valid = drb_local_range_valid(
        slice luminance: LuminanceRecord, slice color: ColorRecord, out out: bool);
    fn local_range_coverage = drb_local_range_coverage(
        slice luminance: LuminanceRecord, slice color: ColorRecord, slice lab: f32, out out: f32);
    fn local_range_lab = drb_local_range_lab(slice xyz: f32, edit out: f32);
    fn local_range_mean = drb_local_range_mean(slice samples: [f32; 3], edit out: f64);
    fn lab = drb_lab(slice v: f32, val back: bool, edit out: f32);
    fn visible_range = drb_visible_range(
        slice pixels: [f32; 4], out range: ColorRange, out found: bool);

    // `blood/lens_interp.blood` and `blood/lens_db.blood`.
    fn lens_rows_at = drb_lens_rows_at(
        slice focals: f64, slice models: u32, slice terms: [f64; 6], val focal: f64,
        out row: Between, edit out: f64, out found: bool);
    fn lens_pa_at = drb_lens_pa_at(
        slice rows: [f64; 6], val focal: f64, val n: f64, val d: f64, edit out: f64,
        out found: bool);
    fn lens_rank = drb_lens_rank(
        slice lenses: Met, slice focal: f64, slice crop: f64, edit order: usize, out count: usize);
    fn lens_off_frame = drb_lens_off_frame(slice plane: f64, slice frame: f64, out out: bool);

    // `blood/ops.blood`, `blood/ops_filters.blood` and `blood/ops_photographic.blood`. `px` is the output,
    // a copy of the input. A status of 3 is an invalid component.
    fn ops_adjust = drb_ops_adjust(
        edit px: u8, val brightness: f32, val contrast: f32, val saturation: f32);
    fn ops_grayscale = drb_ops_grayscale(edit px: u8);
    fn ops_invert = drb_ops_invert(edit px: u8);
    fn ops_sepia = drb_ops_sepia(edit px: u8);
    fn ops_apply_mask = drb_ops_apply_mask(edit px: u8, slice mask: u8);
    fn ops_sharpen = drb_ops_sharpen(edit px: u8, slice blurred: u8);
    fn hue_rotate_matrix = drb_hue_rotate_matrix(val degrees: f32, edit out: [f32; 3]);
    fn hue_rotate = drb_hue_rotate(edit px: u8, val degrees: f32);
    fn levels_channels = drb_levels_channels(edit px: u8, slice stages: LevelsStage);
    fn threshold_bytes = drb_threshold_bytes(edit px: u8, val level: f32);
    fn posterize_bytes = drb_posterize_bytes(edit px: u8, val levels: u32);
    fn pixelate_bytes = drb_pixelate_bytes(
        slice px: u8, val w: usize, val h: usize, val block: usize, edit out: u8);
    fn noise_bytes = drb_noise_bytes(edit px: u8, val amount: f32, val seed: u64);
    fn noise_deltas = drb_noise_deltas(out state: u64, val amount: f32, edit out: f32);
    fn noise_relative = drb_noise_relative(out state: u64, val amount: f32, edit rgb: f32);
    fn relief_bytes = drb_relief_bytes(
        slice px: u8, val w: usize, val h: usize, val emboss: bool, edit out: u8);
    fn sobel_gradient = drb_sobel_gradient(slice at: f32, edit out: f32);
    fn relief_plane = drb_relief_plane(
        val w: usize, val h: usize, val emboss: bool, slice range: RangeRecord,
        edit out: [f32; 4], val context: u64, val job: u64);
    fn pixelate_mean = drb_pixelate_mean(slice sums: u64, val count: u64, edit out: f64);
    fn pixelate_plane = drb_pixelate_plane(
        val w: usize, val h: usize, val block: usize, edit out: [f32; 4], val context: u64,
        val job: u64);
    fn photo_combined = drb_photo_combined(
        val kind: i32, val a: f64, val b: f64, slice source: u8, slice plane: [f32; 4],
        edit out: u8);
    fn unit_samples_u8 = drb_unit_samples_u8(slice samples: u8, edit out: [f32; 4]);
    fn unit_samples_u16 = drb_unit_samples_u16(slice samples: u16, edit out: [f32; 4]);
    fn photo_combined_straight_u8 = drb_photo_combined_straight_u8(
        val kind: i32, val a: f64, val b: f64, slice straight: [f32; 4], slice plane: [f32; 4],
        edit out: u8);
    fn photo_combined_straight_u16 = drb_photo_combined_straight_u16(
        val kind: i32, val a: f64, val b: f64, slice straight: [f32; 4], slice plane: [f32; 4],
        edit out: u16);
    fn stored_bytes = drb_stored_bytes(slice plane: [f32; 4], edit out: u8);

    // `blood/ops_spatial.blood` and `blood/render_clouds.blood`. A status of 3 is an invalid component.
    fn coverage_frame = drb_coverage_frame(
        val w: u32, val h: u32, val context: u64, out out: ops_spatial::Frame, out found: bool);
    fn frame_or_plane = drb_frame_or_plane(
        slice frame: ops_spatial::Frame, val w: u32, val h: u32, out out: ops_spatial::Frame,
        out found: bool);
    fn spatial_combined = drb_spatial_combined(
        slice how: ops_spatial::CombineRecord, slice range: RangeRecord, slice plane: [f32; 4],
        edit pixels: [f32; 4]);
    fn spatial_bytes = drb_spatial_bytes(
        slice how: ops_spatial::CombineRecord, slice source: u8, slice plane: [f32; 4],
        edit out: u8);
    fn tilt_shift_plane = drb_tilt_shift_plane(
        val w: usize, val h: usize, val reach: usize, slice tilt: ops_spatial::TiltShift,
        val alpha_floor: f64, edit spans: u32, edit ring: [f64; 5], edit out: [f32; 4],
        val context: u64, val job: u64);
    fn box_plane = drb_box_plane(
        val w: usize, val h: usize, val radius: usize, val floor: f64, edit ring: f64,
        edit column: f64, edit sum: f64, edit out: [f32; 4], val context: u64, val job: u64);
    fn grain_plane = drb_grain_plane(
        val w: usize, val h: usize, val size: f64, val roughness: f64, val seed: u64,
        edit noise: f32, edit horizontal: f32, edit out: [f32; 4], val job: u64);
    fn spatial_numbers = drb_spatial_numbers(
        val seed: u64, slice at: usize, slice tilt: ops_spatial::TiltShift, slice size: usize,
        val grain: f32, slice lumas: f64, slice mix: f64, edit out: f64);
    fn clouds_plane = drb_clouds_plane(
        val w: u32, val h: u32, val seed: u64, val high_contrast: bool, edit out: [f32; 4],
        val job: u64);
    fn cloud_value = drb_cloud_value(
        val seed: u64, val x: u32, val y: u32, val high_contrast: bool, out out: f64);

    // `blood/reference_point.blood`, `blood/style_composite.blood`, `blood/doc_select.blood` and
    // `blood/edge_refine.blood` (3 is an area value that is none of the three; no area is empty).
    fn rotate_canvas_map = drb_rotate_canvas_map(
        slice matrix: f64, val w: u32, val h: u32, edit out: f64);
    fn reference_mapped = drb_reference_mapped(
        slice point: i32, slice matrix: f64, edit out: i32, out found: bool);
    fn reference_mapped_anchor = drb_reference_mapped_anchor(
        slice anchor: i32, slice matrix: f64, slice offsets: i32, edit out: i32, out found: bool);
    fn reference_turn = drb_reference_turn(slice matrix: f64, out out: u32, out found: bool);
    fn mix_premultiplied = drb_mix_premultiplied(
        slice backdrop: f32, slice packaged: f32, val t: f32, val clamped: bool, edit out: f32);
    fn signed_distance = drb_signed_distance(
        val w: usize, val h: usize, edit out: f32, val context: u64, val job: u64);
    fn area_includes = drb_area_includes(slice area: u8, out out: bool);
    fn edge_refine = drb_edge_refine(
        slice coverage: f32, slice area: u8, val w: usize, val h: usize, val radius: f32,
        val smart: bool, edit out: f32, val context: u64, val job: u64);

    // `blood/liquify.blood`. `plane` is the field's plane, `sizes` a picture's and then a rectangle of it.
    fn liquify_grid = drb_liquify_grid(val w: u32, val h: u32, out out: liquify::Grid);
    fn liquify_work = drb_liquify_work(
        slice grid: liquify::Grid, slice stroke: liquify::StrokeRecord, slice points: [f64; 2],
        out work: u64, out area: usize);
    fn liquify_apply = drb_liquify_apply(
        slice grid: liquify::Grid, slice stroke: liquify::StrokeRecord, slice points: [f64; 2],
        edit displacement: [f32; 2], edit freeze: f32, edit scratch: [f32; 2], out polled: u64,
        slice progress: u64, val job: u64);
    fn liquify_is_identity = drb_liquify_is_identity(slice displacement: [f32; 2], out out: bool);
    fn liquify_render = drb_liquify_render(
        slice grid: liquify::Grid, slice plane: u32, slice displacement: [f32; 2],
        slice sizes: u32, slice range: RangeRecord, edit out: [f32; 4], slice contexts: u64,
        val job: u64);
    fn liquify_band_len = drb_liquify_band_len(val width: u32, val rows: u32, out out: usize);
    fn liquify_render_bytes = drb_liquify_render_bytes(
        slice grid: liquify::Grid, slice plane: u32, slice displacement: [f32; 2],
        slice image: u8, slice sizes: u32, edit band: [f32; 4], edit out: u8);
    fn liquify_freeze = drb_liquify_freeze(
        slice grid: liquify::Grid, slice plane: u32, slice freeze: f32, val w: u32, val h: u32,
        edit out: u8);
    fn liquify_numbers = drb_liquify_numbers(
        slice grid: liquify::Grid, slice stroke: liquify::StrokeRecord,
        slice displacement: [f32; 2], slice freeze: f32, slice dab: f64, slice node: usize,
        slice point: f64, edit out: f64);

    // `blood/depth_blur.blood`. A subject that is not there is empty; `contexts` are the hosts of the
    // plane's pixels and of its display encoding, 0 for none.
    fn depth_normalize = drb_depth_normalize(edit raw: f32);
    fn depth_max_radius = drb_depth_max_radius(val w: u32, val h: u32, out out: u32);
    fn depth_field_size = drb_depth_field_size(
        val fw: usize, val fh: usize, out k: usize, out w: usize, out h: usize);
    fn depth_subject_median = drb_depth_subject_median(
        slice nearness: f32, slice subject: u8, edit weighted: [f64; 2], out out: f64,
        out found: bool);
    fn depth_focal = drb_depth_focal(
        slice nearness: f32, val w: usize, val h: usize, slice frame: f64, slice point: f64,
        out out: f64);
    fn depth_reduced_guide = drb_depth_reduced_guide(
        val plane_width: usize, slice frame: usize, val c: usize, val k: u32, edit channel: u8,
        edit small: u8, slice contexts: u64, val job: u64);
    fn depth_resampled = drb_depth_resampled(
        slice nearness: f32, slice subject: u8, slice sizes: usize, val of_subject: bool,
        edit out: f32, val job: u64);
    fn depth_refined = drb_depth_refined(
        val plane_width: usize, slice frame: usize, slice sizes: usize, slice reduced: u8,
        slice area: u8, slice coarse: f32, edit out: f32, slice contexts: u64, val job: u64);
    fn depth_map = drb_depth_map(
        slice scene: depth_blur::Scene, slice nearness: f32, edit out: [f32; 4],
        slice contexts: u64, val job: u64);
    fn depth_disc = drb_depth_disc(
        slice scene: depth_blur::Scene, slice nearness: f32, slice subject: f32,
        val alpha_floor: f64, edit spans: u32, edit ring: [f64; 5], edit out: [f32; 4],
        val context: u64, val job: u64);
    fn depth_blurred = drb_depth_blurred(
        slice scene: depth_blur::Scene, slice nearness: f32, slice subject: f32,
        slice range: RangeRecord, edit plane: [f32; 4], val context: u64, val job: u64);
    fn depth_own = drb_depth_own(
        val w: usize, edit out: [f32; 4], val context: u64, val job: u64);
    fn depth_toned = drb_depth_toned(
        slice scene: depth_blur::Scene, slice nearness: f32, val haze: f64, slice front: Stages,
        edit out: [f32; 4], val back: u64, val job: u64);
    fn depth_numbers = drb_depth_numbers(
        slice scene: depth_blur::Scene, slice nearness: f32, slice subject: f32, val x: usize,
        val y: usize, edit out: f64, out found: bool);

    // `blood/closed_form_matting.blood` (3 and 4 of the labels are a color and a label; 3 of the windows is
    // more than `most`; the solve's past 2 are `closed_form_matting::estimate_input_job`'s) and
    // `blood/tiled_soft_matting.blood`.
    fn matting_labels = drb_matting_labels(
        slice colors: [f32; 3], slice trimap: u8, edit out: usize, val job: u64);
    fn matting_windows = drb_matting_windows(
        val w: usize, val h: usize, slice trimap: u8, val most: usize, out out: usize, val job: u64);
    fn matting_coverage = drb_matting_coverage(slice source: u8, edit out: u8, val job: u64);
    fn closed_form_solve = drb_closed_form_solve(
        slice colors: [f32; 3], val w: usize, val h: usize, slice trimap: u8, slice prior: u8,
        slice terms: closed_form_matting::Terms, edit output: u8,
        out outcome: closed_form_matting::Outcome, val job: u64);
    fn closed_form_values = drb_closed_form_values(
        slice colors: [f32; 3], val w: usize, val h: usize, slice trimap: u8, slice prior: u8,
        slice terms: closed_form_matting::Terms, edit rows: [f64; 25], edit rhs: f64,
        edit values: f64);
    fn matting_tiles = drb_matting_tiles(
        val width: u32, val height: u32, out out: tiled_soft_matting::Survey, val job: u64);
    fn matting_tile = drb_matting_tile(
        val width: u32, val height: u32, val number: usize, out out: tiled_soft_matting::Tile);
    fn matting_tile_gather = drb_matting_tile_gather(
        slice colors: [f32; 3], slice prior: u8, slice labels: u8, val width: usize,
        slice tile: tiled_soft_matting::Tile, edit tile_colors: [f32; 3], edit tile_prior: u8,
        edit tile_labels: u8, val job: u64);
    fn matting_tile_put = drb_matting_tile_put(
        slice alpha: u8, val width: usize, slice tile: tiled_soft_matting::Tile, edit output: u8,
        val job: u64);

    // `blood/sampled_matting.blood` (3 and 4 of the survey as the labels'; 3 of a search is past its visits),
    // `blood/bayesian_color.blood` (past 2 `bayesian_color::refused`'s) and `blood/bayesian_matting.blood`
    // (the same, and 9 to 11 `bayesian_matting::estimate`'s).
    fn sampled_survey = drb_sampled_survey(
        slice colors: [f32; 3], val w: usize, val h: usize, slice trimap: u8, edit out: usize,
        val job: u64);
    fn sampled_solve = drb_sampled_solve(
        slice colors: [f32; 3], val w: usize, val h: usize, slice trimap: u8, slice prior: u8,
        slice params: MattingParams, slice samples: usize, edit alpha: u8, edit confidence: u8,
        edit foreground: [f32; 3], edit background: [f32; 3], out unresolved: usize, val job: u64);
    fn sampled_nearby = drb_sampled_nearby(
        slice points: probe_matting::Sample, slice at: [u32; 2], out allowance: u64,
        edit out: probe_matting::Nearby, edit counts: usize, val job: u64);
    fn sampled_pair = drb_sampled_pair(
        slice color: f32, slice f: probe_matting::Nearby, slice b: probe_matting::Nearby,
        slice params: MattingParams, out fit: probe_matting::Fit, out found: bool);
    fn bayesian_color = drb_bayesian_color(
        slice color: f64, val prior: f64, slice gaussians: bayesian_color::Gaussian,
        slice fixed_alpha: f64, out out: bayesian_color::Estimate);
    fn bayesian_unknown = drb_bayesian_unknown(
        slice colors: [f32; 3], slice user: u8, out out: u64, val job: u64);
    fn bayesian_hard = drb_bayesian_hard(
        slice colors: [f32; 3], slice prior: u8, slice user: u8, edit alpha: u8,
        edit foreground: [f32; 3], out counts: bayesian_matting::Counts, val job: u64);
    fn bayesian_estimate = drb_bayesian_estimate(
        slice colors: [f32; 3], val w: usize, val h: usize, slice prior: u8, slice user: u8,
        val most_samples: usize, edit alpha: u8, edit foreground: [f32; 3],
        out counts: bayesian_matting::Counts, val job: u64);
    fn bayesian_distribution = drb_bayesian_distribution(
        slice samples: probe_matting::Nearby, out out: bayesian_color::Gaussian);

    // `blood/trimap_strokes.blood` (3 is a label that is none of the three, or more than `most` visits),
    // `blood/foreground_protection.blood` (3 is a pixel or label it refuses) and
    // `blood/foreground_solve.blood`.
    fn trimap_check = drb_trimap_check(slice input: u8, val job: u64);
    fn trimap_segment = drb_trimap_segment(
        slice a: f64, slice b: f64, val radius: f64, val width: u32, val height: u32,
        edit out: Segment);
    fn trimap_plan = drb_trimap_plan(
        slice points: [f64; 2], val radius: f64, val width: u32, val height: u32, val most: u64,
        out visits: u64, edit out: Segment, out count: usize, val job: u64);
    fn trimap_paint = drb_trimap_paint(
        slice input: u8, val width: usize, slice segments: Segment, slice labels: u8,
        val visits: u64, edit output: u8, val job: u64);
    fn segment_stamp = drb_segment_stamp(
        slice segment: Segment, val width: usize, val value: bool, edit mask: bool, val job: u64);
    fn segment_distances = drb_segment_distances(
        slice segment: Segment, slice at: [f64; 2], edit out: f64);
    fn protection_eligible = drb_protection_eligible(
        slice source: u8, slice estimated: u8, slice alpha: u8, slice prior: u8,
        slice user_constraints: u8, out out: usize, val job: u64);
    fn protection_protect = drb_protection_protect(
        slice source: u8, slice estimated: u8, val w: usize, val h: usize, slice alpha: u8,
        slice prior: u8, slice user_constraints: u8, edit output: u8, edit counts: usize,
        val job: u64);
    fn foreground_solve = drb_foreground_solve(
        slice input: f32, val width: u32, val height: u32, edit out: f32, val job: u64);
    fn foreground_relaxed = drb_foreground_relaxed(
        slice input: f32, val w: usize, val h: usize, slice colors: f32, edit out: [f64; 6]);

    // `blood/unpremultiply.blood`, `blood/mask_grow.blood` (`found` says whether there is an answer),
    // `blood/model_mask.blood` (3 is a sample that is not finite) and `blood/color_range_band.blood`.
    fn straight = drb_straight(val value: u32, val alpha: u32, val maximum: u32, out out: u32);
    fn straighten_u16 = drb_straighten_u16(edit pixel: u16);
    fn straighten_u8 = drb_straighten_u8(edit pixel: u8);
    fn straighten_pixels_u16 = drb_straighten_pixels_u16(edit samples: u16, val channels: usize, val job: u64);
    fn straighten_pixels_u8 = drb_straighten_pixels_u8(edit samples: u8, val channels: usize, val job: u64);
    fn mask_union = drb_mask_union(
        slice plane: RectRecord, slice span: SpanRecord, out out: RectRecord, out found: bool);
    fn mask_holds = drb_mask_holds(slice plane: RectRecord, val x: i64, val y: i64, out out: bool);
    fn mask_widened = drb_mask_widened(out span: SpanRecord, val given: bool, val x: i64, val y: i64);
    fn mask_settled_rect_u8 = drb_mask_settled_rect_u8(
        slice samples: u8, slice from: RectRecord, slice stored: RectRecord, val outside: u8,
        out out: RectRecord, out found: bool);
    fn mask_settled_rect_u16 = drb_mask_settled_rect_u16(
        slice samples: u16, slice from: RectRecord, slice stored: RectRecord, val outside: u16,
        out out: RectRecord, out found: bool);
    fn mask_cut_u8 = drb_mask_cut_u8(
        slice samples: u8, slice from: RectRecord, slice to: RectRecord, edit out: u8,
        out count: usize, out found: bool);
    fn mask_cut_u16 = drb_mask_cut_u16(
        slice samples: u16, slice from: RectRecord, slice to: RectRecord, edit out: u16,
        out count: usize, out found: bool);
    fn mask_grown_at = drb_mask_grown_at(
        val count: usize, slice from: RectRecord, slice to: RectRecord, edit at: usize,
        out found: bool);
    fn mask_grown_u8 = drb_mask_grown_u8(
        slice samples: u8, val fw: usize, val tw: usize, slice at: usize, edit out: u8);
    fn mask_grown_u16 = drb_mask_grown_u16(
        slice samples: u16, val fw: usize, val tw: usize, slice at: usize, edit out: u16);
    fn model_sum = drb_model_sum(slice plane: f32, slice channels: usize, edit summed: f32, val job: u64);
    fn model_coverage = drb_model_coverage(
        slice summed: f32, slice cells: u32, slice frame: u32, val logit: bool, slice clip: u8,
        val width: usize, edit output: u16, out covered: u64, val job: u64);
    fn model_sample = drb_model_sample(
        slice summed: f32, val w: usize, val h: usize, val u: f64, val v: f64, out out: f64);
    fn band_coverage = drb_band_coverage(val band: usize, slice rgb: f32, out out: f32);
    fn skin_coverage = drb_skin_coverage(slice lab: f32, val fuzziness: f32, out out: f32);
    fn range_ramp = drb_range_ramp(
        val distance: f32, val tolerance: f32, val softness: f32, out out: f32);
    fn cluster_radius = drb_cluster_radius(
        val range_percent: f32, val width: u32, val height: u32, out out: f32);
    fn cluster_weight = drb_cluster_weight(val distance: f32, val radius: f32, out out: f32);

    // `blood/bitmap_method.blood`. A rule and a screen are slices of one; `line` is a row's values or bytes.
    fn bitmap_white_over = drb_bitmap_white_over(
        slice pixels: [u16; 4], val background_white: bool, edit bits: u8);
    fn bitmap_white_code = drb_bitmap_white_code(
        val gray: u8, val alpha: u8, val background_white: bool, out out: u8);
    fn bitmap_threshold_row = drb_bitmap_threshold_row(slice gray: u8, edit out: u8);
    fn bitmap_pattern_row = drb_bitmap_pattern_row(val y: u32, slice gray: u8, edit out: u8);
    fn bitmap_halftone_row = drb_bitmap_halftone_row(
        slice screen: ScreenRecord, slice spots: f64, val y: u32, slice gray: u8, edit out: u8);
    fn bitmap_halftone_numbers = drb_bitmap_halftone_numbers(
        slice screen: ScreenRecord, slice spots: f64, val x: usize, val y: u32, edit out: f64);
    fn bitmap_custom_row = drb_bitmap_custom_row(
        slice tile: u8, slice size: u32, val y: u32, slice gray: u8, edit out: u8);
    fn bitmap_diffuse_row = drb_bitmap_diffuse_row(
        slice rule: DiffusionRecord, slice taps: ErrorTap, edit errors: f64, val line: usize, val y: u32,
        slice gray: u8, edit out: u8);
    fn bitmap_spot_order = drb_bitmap_spot_order(val shape: u32, val n: usize, edit spots: f64);
    fn bitmap_pack_row = drb_bitmap_pack_row(slice bits: u8, edit out: u8);
    fn bitmap_unpack_row = drb_bitmap_unpack_row(slice packed_row: u8, edit bits: u8);
    fn bitmap_is_white = drb_bitmap_is_white(slice packed_row: u8, val x: usize, out out: bool);
    fn bitmap_block_average_row = drb_bitmap_block_average_row(
        slice packed: u8, val line: usize, slice size: u32, val ratio: u32, val out_y: u32,
        edit out: u8);
    fn bitmap_threshold_tile = drb_bitmap_threshold_tile(slice rgba: u8, edit gray: u8);

    // `blood/gray_working.blood` and `blood/gray_encode.blood`. A space crosses as its place.
    fn gray_working = drb_gray_working(val space: u32, val back: bool, val v: f64, out out: f64);
    fn gray_exponent = drb_gray_exponent(val space: u32, out out: f64);
    fn native_bytes16 = drb_native_bytes16(slice samples: u16, edit out: u8);

    // `blood/indexed_palette.blood` and `blood/indexed_dither.blood`. A prepared pixel is four bytes, its last 0 where it is
    // transparent; a transparent index is itself, −1 for none, and `fill` what a transparent pixel takes.
    fn indexed_forced = drb_indexed_forced(
        val set: u32, slice table: [u8; 3], edit out: [u8; 3], out count: usize);
    fn indexed_cube = drb_indexed_cube(val k: usize, edit out: [u8; 3], out count: usize);
    fn indexed_uniform = drb_indexed_uniform(
        val colors: usize, slice forced: [u8; 3], val transparent: bool, edit out: [u8; 3],
        out count: usize);
    fn indexed_system = drb_indexed_system(val mac: bool, edit out: [u8; 3]);
    fn indexed_exact_row = drb_indexed_exact_row(
        slice row: [u8; 4], edit seen: u64, edit colors: [u8; 3], out count: usize,
        out within: bool);
    fn indexed_pad_to_min = drb_indexed_pad_to_min(
        edit colors: [u8; 3], val n: usize, val budget: usize, out count: usize);
    fn indexed_count_row = drb_indexed_count_row(slice row: [u8; 4], edit counts: u32);
    fn indexed_distinct = drb_indexed_distinct(slice counts: u32, out distinct: usize);
    fn indexed_median_cut = drb_indexed_median_cut(
        slice counts: u32, edit colors: [u32; 2], val entries: usize, edit out: [u8; 3],
        out count: usize);
    fn indexed_adaptive = drb_indexed_adaptive(
        slice forced: [u8; 3], slice cut: [u8; 3], val budget: usize, edit out: [u8; 3],
        out count: usize);
    fn indexed_codes8 = drb_indexed_codes8(slice run: [u16; 4], edit out: [u8; 4]);
    fn indexed_prepare = drb_indexed_prepare(
        slice run: [u16; 4], val transparency: bool, slice matte: u8, edit out: [u8; 4]);
    fn indexed_nearest_entry = drb_indexed_nearest_entry(
        slice palette: [u8; 3], val transparent: i64, slice rgb: u8, out out: u8);
    fn indexed_index = drb_indexed_index(
        slice palette: [u8; 3], val transparent: i64, edit memo: u16, slice rgb: u8, out out: u8);
    fn indexed_plain_row = drb_indexed_plain_row(
        slice palette: [u8; 3], val transparent: i64, edit memo: u16, slice source: [u8; 4],
        val fill: u8, edit out: u8);
    fn indexed_diffuse_row = drb_indexed_diffuse_row(
        slice palette: [u8; 3], val transparent: i64, edit memo: u16, val amount: f64,
        val preserve_exact: bool, slice source: [u8; 4], val fill: u8, edit current: [f64; 3],
        edit next: [f64; 3], edit out: u8);
    fn indexed_ordered_row = drb_indexed_ordered_row(
        slice palette: [u8; 3], val transparent: i64, edit memo: u16, val noise: bool, val y: u32,
        slice source: [u8; 4], val fill: u8, edit out: u8);
    fn indexed_threshold = drb_indexed_threshold(val noise: bool, val x: u32, val y: u32, out out: f64);

    // `blood/indexed_edge.blood`. An ink is its kind, its colour and its mode's code; `before` is empty for none.
    fn indexed_clear_index = drb_indexed_clear_index(
        slice palette: [u8; 3], val transparent: i64, slice background: u8, out out: u8);
    fn indexed_within = drb_indexed_within(slice plane: u8, val entries: usize, out within: bool);
    fn indexed_reindex_row = drb_indexed_reindex_row(
        slice palette: [u8; 3], val transparent: i64, edit memo: u16, val kind: u32,
        slice color: u8, val mode: i32, val fixed: i32, slice background: u8, out clear: i32,
        slice before: u8, slice line: [u8; 4], edit out: u8);
    fn indexed_blend_target = drb_indexed_blend_target(
        slice s: u8, slice ink: u8, val mode: i32, edit out: u8);
    fn indexed_takes_ink = drb_indexed_takes_ink(slice c: u8, slice s: u8, slice ink: u8, out out: bool);

    // `blood/indexed_act.blood` and `blood/indexed_psd_records.blood`. A resource's body is empty for none.
    fn act_parse = drb_act_parse(
        slice bytes: u8, edit colors: [u8; 3], out count: u16, out transparent: i32, val refusal: u64);
    fn act_file_checked = drb_act_file_checked(slice path: u8, val length: u64, val refusal: u64);
    fn act_encode = drb_act_encode(slice colors: [u8; 3], val transparent: i32, edit out: u8);
    fn indexed_read_table = drb_indexed_read_table(
        slice mode_data: u8, slice count: u8, slice transparent: u8, edit palette: [u8; 3],
        out used: usize, out index: i32);

    // `blood/duotone_ink.blood` and `blood/duotone_ado.blood`. A blank slot or colour is NaN.
    fn duotone_subsets = drb_duotone_subsets(val n: usize, edit out: u32);
    fn duotone_points = drb_duotone_points(
        slice inputs: f64, slice curve: f64, edit out: [f64; 2], out count: usize);
    fn duotone_primaries = drb_duotone_primaries(
        slice labs: [f64; 3], slice overprints: [f64; 3], edit out: [f64; 3]);
    fn duotone_uncovered = drb_duotone_uncovered(
        slice points: [f64; 2], slice m: f64, val k: f64, out out: f64);
    fn duotone_mix = drb_duotone_mix(slice primaries: [f64; 3], slice decoded: f64, edit out: f64);
    fn ado_head = drb_ado_head(slice bytes: u8, out count: u16, val refusal: u64);
    fn ado_ink_colour = drb_ado_ink_colour(
        slice bytes: u8, val i: usize, slice what: u8, edit lab: f64, edit srgb: f32, val refusal: u64);
    fn ado_ink_name = drb_ado_ink_name(
        slice bytes: u8, val i: usize, out start: usize, out length: usize, val refusal: u64);
    fn ado_ink_curve = drb_ado_ink_curve(
        slice bytes: u8, val i: usize, edit curve: f64, val refusal: u64);
    fn ado_overprint = drb_ado_overprint(
        slice bytes: u8, val j: usize, slice default: f64, slice what: u8, edit lab: f64, edit srgb: f32,
        val refusal: u64);
    fn ado_as_written = drb_ado_as_written(slice lab: f64, edit out: f64);
    fn ado_write = drb_ado_write(
        slice labs: [f64; 3], slice curves: [f64; 13], slice names: u8, slice ends: usize,
        slice overprints: [f64; 3], edit out: u8);

    // `blood/duotone_files.blood`. A resource's body is known by its length.
    fn duotone_container = drb_duotone_container(val tiff: bool, val color: u32, val refusal: u64);
    fn duotone_file_size = drb_duotone_file_size(
        slice file: u8, val mode_data: usize, slice bodies: usize, out total: usize, out appended: usize,
        val refusal: u64);
    fn duotone_file = drb_duotone_file(
        slice file: u8, slice mode_data: u8, val appended: usize, edit out: u8, out carried: usize,
        val refusal: u64);
    fn duotone_resource = drb_duotone_resource(val id: u16, slice body: u8, edit out: u8, out at: usize);
    fn ado_file_checked = drb_ado_file_checked(slice path: u8, val length: u64, val refusal: u64);

    // `blood/display_encoding.blood`, with `blood/doc_retouch.blood`'s two curves. A context answers a document's curves
    // on 0…1 (`blood_host::Transfer`); a rule is a slice of one.
    fn display_encode = drb_display_encode(slice slope: f64, edit row: [f32; 4], val context: u64);
    fn display_decode = drb_display_decode(slice slope: f64, edit row: [f32; 4], val context: u64);
    fn display_decode_changed = drb_display_decode_changed(
        slice slope: f64, slice linear: [f32; 4], slice code: [f32; 4], edit result: [f32; 4],
        val context: u64);
    fn display_codes = drb_display_codes(
        slice pixels: [f32; 4], edit out: [u16; 4], val context: u64);
    fn display_extended = drb_display_extended(
        slice pixels: [f32; 4], val gain: f32, edit out: [u16; 4], out peak: f32);
    fn display_before = drb_display_before(
        val scaled: bool, slice rgb: f32, edit codes: [f32; 3], val context: u64);
    fn display_after = drb_display_after(
        val scaled: bool, slice rgb: f32, slice codes: [f32; 3], edit out: f32, val context: u64);
    fn display_numbers = drb_display_numbers(
        val magnitude: f64, val curve: f64, val slope: f64, slice rgb: f32, slice decoded: f64,
        edit out: f64);
    fn dodge_burn_ends = drb_dodge_burn_ends(edit rule: DodgeBurnRecord, val context: u64);
    fn dodge_burn_target = drb_dodge_burn_target(
        slice rule: DodgeBurnRecord, slice rgb: f32, edit out: f64, val context: u64);
    fn dodge_burn_mixed = drb_dodge_burn_mixed(
        slice rule: DodgeBurnRecord, edit pixel: [f32; 4], val coverage: f64, val context: u64);
    fn dodge_burn_shaped = drb_dodge_burn_shaped(
        val v: f32, val e: f32, val range: u32, val burn: bool, out out: f32);
    fn dodge_burn_protected = drb_dodge_burn_protected(
        edit values: f32, val e: f32, val range: u32, val burn: bool);

    // `blood/icc_transform.blood` and `blood/float_primaries.blood`. A profile's matrix crosses as its columns.
    fn icc_invert = drb_icc_invert(slice m: [f64; 3], edit out: [f64; 3], out found: bool);
    fn icc_combined = drb_icc_combined(
        slice to_pcs: [f64; 3], slice from_pcs: [f64; 3], edit out: [f64; 3]);
    fn icc_near_identity = drb_icc_near_identity(slice m: [f64; 3], out out: bool);
    // A curve crosses as its record and its samples (`icc_transform::CurveRecord`).
    fn icc_curves_agree = drb_icc_curves_agree(
        slice pair: CurveRecord, slice mine: u16, slice theirs: u16, out out: bool);
    fn icc_curve = drb_icc_curve(
        slice curve: CurveRecord, slice table: u16, val x: f64, val raw: bool, out out: f64);
    fn icc_gammas = drb_icc_gammas(slice curves: CurveRecord, val failing: bool, edit out: f64);
    fn icc_decode_rgb = drb_icc_decode_rgb(
        slice curves: CurveRecord, slice r: u16, slice g: u16, slice b: u16, slice rgb: f64,
        edit out: f64);
    fn icc_to_pcs_xyz = drb_icc_to_pcs_xyz(
        slice to_pcs: [f64; 3], slice curves: CurveRecord, slice r: u16, slice g: u16, slice b: u16,
        slice rgb: f64, edit out: f64);
    fn icc_transform_columns = drb_icc_transform_columns(
        slice m: [f64; 3], slice curves: CurveRecord, slice r: u16, slice g: u16, slice b: u16,
        edit col: [f32; 3]);
    fn icc_thresholds = drb_icc_thresholds(slice curve: CurveRecord, slice table: u16, edit out: f32);
    fn icc_tone_code = drb_icc_tone_code(slice thresh: f32, val linear: f32, out out: u8);
    fn icc_tone_rgb = drb_icc_tone_rgb(slice thresh: f32, slice linear: f64, edit out: f32);
    fn icc_transform = drb_icc_transform(
        slice col: [f32; 3], slice thresh: f32, edit pixels: [u8; 4]);

    // `blood/icc.blood`.
    fn icc_header_end = drb_icc_header_end(slice bytes: u8, out out: u64, out found: bool);
    fn icc_inspect = drb_icc_inspect(slice bytes: u8, out out: u32);
    fn icc_document = drb_icc_document(
        slice bytes: u8, val most: usize, out end: usize, edit model: ModelRecord, out found: bool);
    fn icc_model = drb_icc_model(slice bytes: u8, val end: usize, edit model: ModelRecord, out found: bool);
    fn icc_chad = drb_icc_chad(slice bytes: u8, edit out: [f64; 3], out found: bool);
    // Texts and whole profiles go out through `context` (`blood_host::Lists`).
    fn icc_name = drb_icc_name(slice bytes: u8, val end: usize, val context: u64);
    fn icc_words = drb_icc_words(slice bytes: u8, val context: u64);
    fn icc_signature = drb_icc_signature(slice bytes: u8, val context: u64);
    fn icc_tag = drb_icc_tag(
        slice bytes: u8, val end: usize, slice sig: u8, edit out: usize, out found: bool);
    fn icc_xyz = drb_icc_xyz(slice data: u8, edit out: f64, out found: bool);
    fn icc_read_curve = drb_icc_read_curve(
        slice data: u8, edit out: CurveRecord, out found: bool);

    // `blood/icc_builtin.blood`.
    fn icc_builtin = drb_icc_builtin(val which: u32, val context: u64);
    fn icc_builtin_model = drb_icc_builtin_model(val which: u32, edit model: ModelRecord, out found: bool);
    fn icc_trc_table = drb_icc_trc_table(edit out: u16);
    fn icc_gray_builtin = drb_icc_gray_builtin(val space: u32, val context: u64);
    fn icc_gray_twin = drb_icc_gray_twin(slice gray_icc: u8, val context: u64, val refusal: u64);
    fn icc_lab_twin = drb_icc_lab_twin(val context: u64);
    fn icc_linear_twin = drb_icc_linear_twin(slice bytes: u8, val modelled: bool, val context: u64);
    fn icc_gray_linear_twin = drb_icc_gray_linear_twin(slice gray_icc: u8, val context: u64);
    fn icc_linear_twin_source = drb_icc_linear_twin_source(
        slice name: u8, slice to_pcs: [f64; 3], slice curves: CurveRecord, slice r: u16, slice g: u16,
        slice b: u16, out which: u32);
    fn icc_gray_linear_twin_source = drb_icc_gray_linear_twin_source(slice gray_icc: u8, out space: u32);

    // `blood/icc_encode_refusal.blood` and `blood/icc_precision.blood`. An encoder crosses as its three tables and their
    // three indexes.
    fn icc_encode_refusal = drb_icc_encode_refusal(
        val which: u32, slice profile: u8, slice layer: u8, val refusal: u64);
    fn icc_validate = drb_icc_validate(
        slice curves: CurveRecord, slice r: u16, slice g: u16, slice b: u16, val compatible: bool,
        val refusal: u64);
    fn icc_exposure_domain = drb_icc_exposure_domain(
        slice curves: CurveRecord, slice r: u16, slice g: u16, slice b: u16, val compatible: bool,
        edit out: f64, out has: u32);
    fn icc_encoder_fill = drb_icc_encoder_fill(
        slice curve: CurveRecord, slice samples: u16, edit table: f64, edit starts: u32, val refusal: u64);
    fn icc_encode_rgb = drb_icc_encode_rgb(
        slice r: f64, slice g: f64, slice b: f64, slice r_starts: u32, slice g_starts: u32,
        slice b_starts: u32, slice linear: f64, edit out: f32);
    fn icc_encode_pcs = drb_icc_encode_pcs(
        slice rows: [f64; 3], slice r: f64, slice g: f64, slice b: f64, slice r_starts: u32,
        slice g_starts: u32, slice b_starts: u32, slice xyz: f64, edit out: f32);
    fn icc_white_slope = drb_icc_white_slope(slice r: f64, slice g: f64, slice b: f64, edit out: f64);
    fn icc_ink = drb_icc_ink(
        slice curves: CurveRecord, slice r: u16, slice g: u16, slice b: u16, slice matrix: [f64; 3],
        slice rgb: f32, edit out: f64);
    fn icc_convert_typed = drb_icc_convert_typed(
        slice curves: CurveRecord, slice r: u16, slice g: u16, slice b: u16, slice matrix: [f64; 3],
        slice r_table: f64, slice g_table: f64, slice b_table: f64, slice r_starts: u32,
        slice g_starts: u32, slice b_starts: u32, slice rgb: f32, edit out: f32);

    // `blood/icc_lookup.blood`. A look's table crosses as `icc_table_eval`'s; an abstract's document as its model and its
    // encoder, or as its `Facts` and what they index into.
    fn icc_look = drb_icc_look(
        slice bytes: u8, val most: usize, edit sides: u32, edit at: usize, val refusal: u64);
    fn icc_look_grid = drb_icc_look_grid(
        slice table: TableRecord, slice stages: StageRecord, slice curves: CurveRecord,
        slice tones: u16, val link: bool, val most: usize, edit out: usize);
    fn icc_bake_link = drb_icc_bake_link(
        slice table: TableRecord, slice stages: StageRecord, slice curves: CurveRecord,
        slice tones: u16, slice samples: f32, val size: usize, edit out: [f32; 3]);
    fn icc_bake_matrix = drb_icc_bake_matrix(
        slice table: TableRecord, slice stages: StageRecord, slice curves: CurveRecord,
        slice tones: u16, slice samples: f32, val input: u32, slice to_pcs: [f64; 3],
        slice from_pcs: [f64; 3], slice trc: CurveRecord, slice r: u16, slice g: u16, slice b: u16,
        slice r_table: f64, slice g_table: f64, slice b_table: f64, slice r_starts: u32,
        slice g_starts: u32, slice b_starts: u32, val size: usize, edit out: [f32; 3]);
    fn icc_bake_tables = drb_icc_bake_tables(
        slice table: TableRecord, slice stages: StageRecord, slice curves: CurveRecord,
        slice tones: u16, slice samples: f32, val input: u32, slice document_facts: ProfileFacts,
        slice document_stages: StageRecord, slice document_curves: CurveRecord,
        slice document_tones: u16, slice document_samples: f32, val size: usize, edit out: [f32; 3]);

    // `blood/icc_lut_parse.blood` and `blood/icc_lut.blood`. A parsed profile crosses as its `Facts` and the slices of
    // `icc_lut::Held`; what may be refused takes `refusal` (`blood_host::refusable`).
    fn icc_profile = drb_icc_profile(
        slice bytes: u8, edit facts: ProfileFacts, edit stages: StageRecord, edit curves: CurveRecord,
        edit totals: usize, val refusal: u64);
    fn icc_lone_table = drb_icc_lone_table(
        slice data: u8, slice spaces: u32, edit table: TableRecord, out input_encoding: u32,
        edit stages: StageRecord, edit curves: CurveRecord, edit totals: usize, val refusal: u64);
    fn icc_read_tables = drb_icc_read_tables(
        slice bytes: u8, slice stages: StageRecord, slice curves: CurveRecord, edit tones: u16,
        edit samples: f32);
    fn icc_missing_table = drb_icc_missing_table(slice bytes: u8, val end: usize, val refusal: u64);
    fn icc_proof_refusal = drb_icc_proof_refusal(
        slice facts: ProfileFacts, slice bytes: u8, val refusal: u64);
    fn icc_pcs = drb_icc_pcs(val encoding: u32, slice v: f64, val back: bool, edit out: f64);
    fn icc_delta_e76 = drb_icc_delta_e76(slice a: f64, slice b: f64, out out: f64);
    fn icc_table_eval = drb_icc_table_eval(
        slice table: TableRecord, slice stages: StageRecord, slice curves: CurveRecord,
        slice tones: u16, slice samples: f32, slice input: f64, edit out: f64);
    fn icc_table_facts = drb_icc_table_facts(
        slice table: TableRecord, slice stages: StageRecord, slice curves: CurveRecord,
        slice tones: u16, edit out: u64);
    fn icc_pick = drb_icc_pick(slice facts: ProfileFacts, val intent: u32, val encode: bool, out slot: usize);
    fn icc_can = drb_icc_can(slice facts: ProfileFacts, edit out: bool);
    fn icc_to_xyz = drb_icc_to_xyz(
        slice facts: ProfileFacts, slice stages: StageRecord, slice curves: CurveRecord, slice tones: u16,
        slice samples: f32, slice device: f64, val intent: u32, edit out: f64, out found: bool);
    fn icc_from_xyz = drb_icc_from_xyz(
        slice facts: ProfileFacts, slice stages: StageRecord, slice curves: CurveRecord, slice tones: u16,
        slice samples: f32, slice xyz: f64, val intent: u32, edit out: f64, out count: usize);

    // `blood/icc_intent.blood` and `blood/icc_black_point.blood`.
    fn icc_intent_table = drb_icc_intent_table(val intent: u32, out out: usize);
    fn icc_conversion = drb_icc_conversion(
        val matrices: u32, slice source: ProfileFacts, slice destination: ProfileFacts,
        slice source_name: u8, slice destination_name: u8, val intent: u32, val bpc: bool,
        out fast: u32, val refusal: u64);
    fn icc_bridge = drb_icc_bridge(
        val matrix: bool, slice facts: ProfileFacts, slice name: u8, val refusal: u64);
    fn icc_bpc_terms = drb_icc_bpc_terms(slice source: f64, slice destination: f64, edit out: [f64; 2]);
    fn icc_white_scale = drb_icc_white_scale(slice source: f64, slice destination: f64, edit out: f64);
    fn icc_matrix_moved = drb_icc_matrix_moved(
        slice to_pcs: [f64; 3], slice curves: CurveRecord, slice r: u16, slice g: u16, slice b: u16,
        slice white: f64, slice terms: [f64; 2], slice rgb: f32, edit out: f64);
    fn icc_table_moved = drb_icc_table_moved(
        slice facts: ProfileFacts, slice stages: StageRecord, slice curves: CurveRecord, slice tones: u16,
        slice samples: f32, val intent: u32, slice white: f64, slice terms: [f64; 2],
        slice rgb: f32, edit out: f64, out found: bool);
    fn icc_codes8 = drb_icc_codes8(slice rgb: f32, edit out: u8);
    fn icc_darker_colorant = drb_icc_darker_colorant(slice xyz: f64, edit out: f64);
    fn icc_lut_black = drb_icc_lut_black(
        slice facts: ProfileFacts, slice stages: StageRecord, slice curves: CurveRecord, slice tones: u16,
        slice samples: f32, val intent: u32, val destination: bool, edit out: f64);

    fn linear_to_pcs = drb_linear_to_pcs(slice to_pcs: [f64; 3], slice rgb: f64, edit out: f64);
    fn primaries_match = drb_primaries_match(
        slice a: [f32; 2], slice b: [f32; 2], val tolerance: f32, out out: bool);
    fn primaries_of_model = drb_primaries_of_model(
        slice to_pcs: [f64; 3], slice native_to_d50: [f64; 3], edit out: [f32; 2]);
    fn primaries_to_xyz = drb_primaries_to_xyz(
        slice c: [f32; 2], edit out: [f64; 3], edit white: f64, out found: bool);
    fn primaries_conversion = drb_primaries_conversion(
        slice from: [f32; 2], slice to: [f32; 2], edit out: [f64; 3], out found: bool);

    // `blood/pattern_presets.blood`, `blood/pattern_define.blood` and `blood/pattern_samples.blood`.
    fn pattern_preset = drb_pattern_preset(val id: u32, val width: usize, edit out: u8);
    fn pattern_from_linear = drb_pattern_from_linear(slice linear: [f32; 4], edit out: u8);
    fn pattern_needs_rgb16 = drb_pattern_needs_rgb16(slice pixels: [u16; 4], out out: bool);
    fn pattern_hold_linear = drb_pattern_hold_linear(
        slice linear: [f32; 4], edit out: f32, out needed: bool);
    fn pattern_to_bytes16 = drb_pattern_to_bytes16(slice v: u16, edit out: u8);
    fn pattern_to_bytes32 = drb_pattern_to_bytes32(slice v: f32, edit out: u8);
    fn pattern_from_bytes16 = drb_pattern_from_bytes16(slice bytes: u8, edit out: u16);
    fn pattern_from_bytes32 = drb_pattern_from_bytes32(slice bytes: u8, edit out: f32);
    fn pattern_texels16 = drb_pattern_texels16(slice v: u16, edit out: [f32; 4]);
    fn pattern_texels32 = drb_pattern_texels32(slice v: f32, edit out: [f32; 4]);
    fn pattern_ink = drb_pattern_ink(slice texel: u16, edit out: f32);
    fn pattern_coloured16 = drb_pattern_coloured16(slice v: u16, out out: bool);
    fn pattern_coloured32 = drb_pattern_coloured32(slice v: f32, out out: bool);
    fn pattern_permuted16 = drb_pattern_permuted16(
        slice v: u16, slice order: usize, val n: usize, edit out: u16, out found: bool);
    fn pattern_permuted32 = drb_pattern_permuted32(
        slice v: f32, slice order: usize, val n: usize, edit out: f32, out found: bool);
    fn pattern_ink_codes = drb_pattern_ink_codes(
        slice inks: [f32; 4], slice texels: [u16; 5], edit out: u16);

    // `blood/boundary.blood`, for `probe`.
    fn probe_allocate = drb_probe_allocate(val bytes: u64, val trap: bool);
    fn probe_sum = drb_probe_sum(
        slice samples: u16, val context: u64, val interval: u64, edit total: u64);
    fn canary_array_slots = drb_canary_array_slots(val w: f32, val h: f32, val d: f32, edit out: f32);

    // `blood/precision_quantize.blood`, `blood/icc_lut.blood`, `blood/ops_stats.blood`.
    fn nearest = drb_nearest(val value: u16, out out: u8);
    fn icc_lab = drb_icc_lab(slice v: f64, val back: bool, edit out: f64);
    fn block_mean_u8 = drb_block_mean_u8(
        slice pixels: [u8; 4], slice size: u32, val x: i64, val y: i64, val reach: u32, edit out: u8);

    // `blood/selection_similar.blood`, `blood/selection_region.blood`.
    fn similar_u8 = drb_similar_u8(
        slice size: u32, slice coverage: u8, val tolerance: u8, val contiguous: bool,
        edit counts: u64, edit out: u8, val context: u64, val job: u64);
    fn similar_u16 = drb_similar_u16(
        slice size: u32, slice coverage: u16, val tolerance: u16, val contiguous: bool,
        edit counts: u64, edit out: u16, val context: u64, val job: u64);
    fn similar_range = drb_similar_range(
        slice coverage: u16, edit counts: u64, edit ends: i32, val context: u64);
    fn similar_keys_u8 = drb_similar_keys_u8(slice p: [u8; 4], edit out: [i32; 7]);
    fn similar_keys_u16 = drb_similar_keys_u16(slice p: [u16; 4], edit out: [i32; 7]);
    fn wand_u8 = drb_wand_u8(
        slice size: u32, slice seed: u32, val tolerance: u8, val contiguous: bool,
        val sample_size: u32, edit out: u8, val context: u64, val job: u64);
    fn wand_u16 = drb_wand_u16(
        slice size: u32, slice seed: u32, val tolerance: u16, val contiguous: bool,
        val sample_size: u32, edit out: u16, val context: u64, val job: u64);
    fn ink_as_rgb = drb_ink_as_rgb(slice p: u16, val depth_bits: u32, edit out: u16);

    // `blood/lab_select.blood`, `blood/lab_stack.blood`. `grid` is a `LabGrid`'s place.
    fn lab_units = drb_lab_units(slice p: u16, edit out: f32);
    fn lab_codes = drb_lab_codes(slice lab: f32, edit out: u16);
    fn lab_distance = drb_lab_distance(val rule: i32, slice a: f32, slice b: f32, out out: f32);
    fn lab_wand = drb_lab_wand(
        slice size: u32, slice seed: u32, val tolerance: u16, val contiguous: bool,
        val sample_size: u32, val grid: i32, edit out: u16, val context: u64, val job: u64);
    fn lab_similar = drb_lab_similar(
        slice size: u32, slice coverage: u16, val tolerance: u16, val contiguous: bool,
        val grid: i32, edit out: u16, val context: u64, val job: u64);
    fn lab_range = drb_lab_range(
        slice coverage: u16, val grid: i32, edit ends: i32, val context: u64);
    fn lab_wand_keys = drb_lab_wand_keys(slice p: [u16; 4], val grid: i32, edit out: [i32; 7]);
    fn lab_linear_y = drb_lab_linear_y(slice codes: u16, edit out: f64);
    fn lab_vignette_codes = drb_lab_vignette_codes(slice pixel: u16, val stops: f32, edit out: u16);
    fn lab_vignetted = drb_lab_vignetted(slice pixel: u16, val stops: f32, edit out: f32);
    fn lab_lightness_gains = drb_lab_lightness_gains(edit gains: [f32; 3]);

    // `blood/lab_tone.blood`, `blood/lab_encode.blood`. A form and an encoding cross as their places.
    fn lab_tone_asked = drb_lab_tone_asked(
        val form: i32, slice lab: f32, edit out: f32, out runs: bool);
    fn lab_tone_apply = drb_lab_tone_apply(val form: i32, slice lab: f32, slice k: f32, edit out: f32);
    fn lab_tone_split = drb_lab_tone_split(slice k: f32, slice c: f32, edit out: f32);
    fn lab_tone_chroma = drb_lab_tone_chroma(
        slice lab: f32, slice k: f32, val scale: f32, edit out: f32);
    fn lab_tone_held = drb_lab_tone_held(slice v: f32, edit out: f32);
    fn lab_tone_kept = drb_lab_tone_kept(slice out: f32, slice rgb: f32, out same: bool);
    fn lab_psd_sample = drb_lab_psd_sample(val bits: u16, val channel: usize, val code: u16, out out: u16);
    fn lab_matte_white = drb_lab_matte_white(
        val channel: usize, val code: u16, val alpha: u16, out out: u16);
    fn lab_storage_code = drb_lab_storage_code(
        val encoding: i32, val bits: u16, val channel: usize, val sample: u16, out out: u16);
    fn lab_tiff_samples8 = drb_lab_tiff_samples8(slice pixels: [u16; 4], val alpha: bool, edit out: u8);
    fn lab_tiff_samples16 = drb_lab_tiff_samples16(slice pixels: [u16; 4], val alpha: bool, edit out: u16);

    // `blood/selection_quick.blood`, beside its hole fill above. `bounds` is the squared tolerance, the
    // squared edge and the radius.
    fn quick_disc_visits = drb_quick_disc_visits(
        slice size: u32, slice seeds: usize, val radius: f32, out visits: u64);
    fn quick_hole_cap = drb_quick_hole_cap(val radius: f32, out cap: usize);
    fn quick_smooth = drb_quick_smooth(
        edit colors: [f32; 3], slice size: u32, val reach: usize, val edge: f32, val context: u64,
        val job: u64);
    fn quick_grow_u8 = drb_quick_grow_u8(
        slice colors: [f32; 3], slice size: u32, slice seeds: usize, slice bounds: f32, edit out: u8,
        edit queue: [u32; 2], out count: usize, val context: u64, val job: u64);
    fn quick_grow_u16 = drb_quick_grow_u16(
        slice colors: [f32; 3], slice size: u32, slice seeds: usize, slice bounds: f32, edit out: u16,
        edit queue: [u32; 2], out count: usize, val context: u64, val job: u64);

    // `blood/background_eraser.blood`. `modes` is the places of the limits, the sampling and the rule.
    fn eraser_cost = drb_eraser_cost(
        slice brush: BrushRequest, slice size: u32, slice dabs: f64, val start: u64, val most: u64,
        out work: u64, out largest: u64);
    fn eraser_field = drb_eraser_field(
        val tolerance: u16, slice modes: i32, slice swatch: [u16; 4], slice protect: [u16; 4],
        slice brush: BrushRequest, slice size: u32, slice dabs: f64, slice area: usize,
        slice samples: [u16; 4], edit out: f64, edit tip: f64, val job: u64);
    fn eraser_like = drb_eraser_like(
        val rule: i32, slice reference: u16, val tolerance: u16, slice p: [u16; 4], edit out: bool);

    // `blood/sky_decontaminate.blood`, `blood/sky_harmonize.blood`, `blood/sky_group.blood`.
    fn sky_grids = drb_sky_grids(val width: u32, val height: u32, out out: Grids);
    fn sky_grid_sums = drb_sky_grid_sums(
        out grids: Grids, slice m0: u16, edit sky: [f64; 4], edit fore: [f64; 4], val context: u64,
        val job: u64);
    fn sky_solved = drb_sky_solved(
        slice grids: Grids, slice sky: [f64; 4], slice fore: [f64; 4], slice at: u32, slice fg: f32,
        slice coverage: u16, edit out: f64);
    fn sky_edge_radii = drb_sky_edge_radii(
        slice dimensions: u32, slice coverage: u32, slice p: SkySliders, edit out: f32);
    fn sky_coverage_at = drb_sky_coverage_at(
        slice coverage: u16, slice grid: u32, slice dimensions: u32, edit out: u16, val job: u64);
    fn sky_plain = drb_sky_plain(slice rgba8: u8, edit out: [f32; 4], val job: u64);
    fn sky_clamp_offset = drb_sky_clamp_offset(
        slice canvas: u32, slice sky: u32, val scale: f64, slice offset: f64, edit out: f64);
    fn sky_placement = drb_sky_placement(
        slice sky: u32, slice canvas: u32, val scale: f64, slice offset: f64, val flip: bool,
        out out: SkyPlaced);
    fn sky_harmony = drb_sky_harmony(
        slice coverage: u16, slice placement: SkyPlaced, slice sky: [f32; 4], val width: usize,
        out out: Harmony, val context: u64, val job: u64);
    fn sky_replace_row = drb_sky_replace_row(
        slice m: u16, slice edge: u16, slice sky: [f32; 4], slice placement: SkyPlaced,
        slice grids: Grids, slice sky_cells: [f64; 4], slice fore_cells: [f64; 4],
        slice harmony: Harmony, slice p: SkySliders, slice m0: u16, val y: usize, val rows: usize,
        edit row: [f32; 4], val job: u64);
    fn sky_layer_row = drb_sky_layer_row(
        slice m: u16, slice edge: u16, slice sky: [f32; 4], slice placement: SkyPlaced,
        slice grids: Grids, slice sky_cells: [f64; 4], slice fore_cells: [f64; 4],
        val edge_lighting: f32, val y: usize, val rows: usize, edit row: [f32; 4], val job: u64);
    fn sky_edge_row = drb_sky_edge_row(
        slice m: u16, slice edge: u16, slice sky: [f32; 4], slice placement: SkyPlaced,
        slice grids: Grids, slice sky_cells: [f64; 4], slice fore_cells: [f64; 4], slice m0: u16,
        val y: usize, val rows: usize, edit row: [f32; 4], edit inside: bool, val job: u64);
    fn sky_curves = drb_sky_curves(
        slice harmony: Harmony, edit color: [[f64; 2]; 2], edit lighting: [[f64; 2]; 2]);
    fn sky_weighed = drb_sky_weighed(
        slice coverage: u16, slice placement: SkyPlaced, slice sky: [f32; 4], val width: usize,
        edit out: f64, val context: u64);
    fn sky_sample = drb_sky_sample(
        slice placement: SkyPlaced, slice sky: [f32; 4], val x: usize, val y: usize, edit out: f64);
    fn sky_coverage_sample = drb_sky_coverage_sample(
        slice coverage: u16, slice grid: u32, val qx: f64, val qy: f64, out out: f64);
    fn sky_pixel = drb_sky_pixel(
        slice fg: f32, slice sky: f32, slice masks: f32, slice harmony: Harmony, slice p: SkySliders,
        edit out: f32);

    // `blood/doc_select.blood`, a byte mask's; `field` is working memory of the mask's size.
    fn offset_contour = drb_offset_contour(
        edit mask: u8, val w: usize, val h: usize, val offset: f32, edit field: f32, val job: u64);
    fn mask_distance = drb_mask_distance(
        slice mask: u8, val w: usize, val h: usize, edit out: f32, val job: u64);

    // `blood/layer_rect.blood` and `blood/fill_align_box.blood`: a `context` is a `Values`, not 0 where a sample is set.
    fn nonzero_rect = drb_nonzero_rect(
        slice size: u32, val context: u64, edit out: u32, out found: bool);
    fn align_box = drb_align_box(
        slice canvas: u32, slice dimensions: u32, slice offset: i32, val context: u64, edit out: i32);

    // `blood/heal_components.blood`: `context` is a `Components`.
    fn components = drb_components(
        slice covered: bool, val w: usize, val h: usize, val context: u64, val job: u64);
    fn component_bound = drb_component_bound(
        slice covered: bool, val w: usize, val h: usize, out out: u64, val job: u64);
    fn component_bound_u8 = drb_component_bound_u8(
        slice coverage: u8, val threshold: u8, val w: usize, val h: usize, out out: u64,
        val job: u64);
    fn window_buffers = drb_window_buffers(
        slice pixels: u32, slice overlay: u8, val canvas_w: usize, slice origin: usize,
        val ww: usize, edit region: u8, edit write: u8, edit source: u8, val job: u64);

    // `blood/inpaint_em.blood` and `blood/spot_heal_type.blood`. `sizes` are a window's width, height and channels, and
    // an empty `eligibility` is no source mask. A fill answers 3 to 6, a type 3, when it refuses.
    fn inpaint_u8 = drb_inpaint_u8(
        slice sizes: usize, edit rgb: u8, slice hole: bool, slice data: bool,
        slice eligibility: bool, edit region: u8, edit sdf: f32, val measured: bool, val ring: f32,
        val seed: u64, val lift: usize, val most: u64, out searched: u64, val job: u64);
    fn inpaint_f32 = drb_inpaint_f32(
        slice sizes: usize, edit rgb: f32, slice hole: bool, slice data: bool,
        slice eligibility: bool, edit region: u8, edit sdf: f32, val measured: bool, val ring: f32,
        val seed: u64, val lift: usize, val most: u64, out searched: u64, val job: u64);
    fn hole_distance = drb_hole_distance(
        slice hole: bool, val w: usize, val h: usize, edit out: f32, val job: u64);
    fn proximity_u8 = drb_proximity_u8(
        slice sizes: usize, slice rgb: u8, slice hole: bool, slice data: bool,
        slice eligibility: bool, edit source: u8, edit region: u8, edit sdf: f32,
        val measured: bool, val band: f32, val ring: f32, val job: u64);
    fn proximity_f32 = drb_proximity_f32(
        slice sizes: usize, slice rgb: f32, slice hole: bool, slice data: bool,
        slice eligibility: bool, edit source: f32, edit region: u8, edit sdf: f32,
        val measured: bool, val band: f32, val ring: f32, val job: u64);
    fn texture_u8 = drb_texture_u8(
        slice sizes: usize, slice rgb: u8, slice hole: bool, slice data: bool,
        slice eligibility: bool, slice solid: bool, edit source: u8, edit region: u8,
        edit sdf: f32, val measured: bool, val band: f32, val tile: usize, val detrend: u32,
        val seed: u64, val job: u64);
    fn texture_f32 = drb_texture_f32(
        slice sizes: usize, slice rgb: f32, slice hole: bool, slice data: bool,
        slice eligibility: bool, slice solid: bool, edit source: f32, edit region: u8,
        edit sdf: f32, val measured: bool, val band: f32, val tile: usize, val detrend: u32,
        val seed: u64, val job: u64);

    // For the tests of a fill: what its pixels hide.
    fn fill_start_u8 = drb_fill_start_u8(
        slice sizes: usize, edit rgb: u8, slice hole: bool, slice data: bool,
        slice eligibility: bool, slice sdf: f32, val ring: f32, val targets: u64, val job: u64);
    fn fill_start_f32 = drb_fill_start_f32(
        slice sizes: usize, edit rgb: f32, slice hole: bool, slice data: bool,
        slice eligibility: bool, slice sdf: f32, val ring: f32, val targets: u64, val job: u64);
    fn pyramid_step_u8 = drb_pyramid_step_u8(
        slice sizes: usize, edit rgb: u8, slice hole: bool, slice data: bool,
        slice eligibility: bool, edit coarse: f32, edit masks: bool, edit band: f32, val job: u64);
    fn pyramid_step_f32 = drb_pyramid_step_f32(
        slice sizes: usize, edit rgb: f32, slice hole: bool, slice data: bool,
        slice eligibility: bool, edit coarse: f32, edit masks: bool, edit band: f32, val job: u64);
    fn pyramid_schedule = drb_pyramid_schedule(
        val w: usize, val h: usize, slice hole: bool, val searched: usize, edit out: u32);
    fn nnf_trace_u8 = drb_nnf_trace_u8(
        slice sizes: usize, edit rgb: u8, slice hole: bool, slice data: bool, val seed: u64,
        val searches: u32, val alone: bool, edit off: [i32; 2], edit dist: f64, edit left: u64,
        edit votes: [f32; 4], edit counts: usize, val job: u64);
    fn nnf_trace_f32 = drb_nnf_trace_f32(
        slice sizes: usize, edit rgb: f32, slice hole: bool, slice data: bool, val seed: u64,
        val searches: u32, val alone: bool, edit off: [i32; 2], edit dist: f64, edit left: u64,
        edit votes: [f32; 4], edit counts: usize, val job: u64);
    fn exemplar_front_u8 = drb_exemplar_front_u8(
        slice sizes: usize, slice rgb: u8, slice hole: bool, slice filled: bool, slice conf: f32,
        edit out: [f32; 2]);
    fn exemplar_front_f32 = drb_exemplar_front_f32(
        slice sizes: usize, slice rgb: f32, slice hole: bool, slice filled: bool, slice conf: f32,
        edit out: [f32; 2]);
    fn exemplar_numbers = drb_exemplar_numbers(
        slice sizes: usize, slice rgb: f32, slice hole: bool, slice data: bool,
        slice eligibility: bool, slice places: [i64; 2], edit out: f64, out judged: bool);
    fn texture_trend = drb_texture_trend(
        slice sizes: usize, slice rgb: f32, slice pool: [i64; 2], edit out: f64);
    fn proximity_score = drb_proximity_score(
        slice sizes: usize, slice rgb: f32, slice data: bool, slice targets: [i64; 2],
        slice boundary: [i64; 2], val dx: i64, val dy: i64, out out: f64);

    // `blood/remove_model.blood`, `blood/gen_fill.blood` and `blood/gen_variations.blood`. A rect is its corner and its size, a
    // slice of one; `rows` is a `PlateRows`.
    fn covered_rect = drb_covered_rect(
        slice coverage: u16, val width: u32, edit out: [u32; 4], out found: bool, val job: u64);
    fn model_crop = drb_model_crop(
        slice covered: [u32; 4], slice canvas: u32, val side: u32, edit out: [u32; 4]);
    fn native_mean = drb_native_mean(
        slice coverage: u16, val width: u32, slice crop: [u32; 4], slice native: u32,
        val rows: u64, edit image: f32, edit mask: f32, out unmasked: bool,
        out context_alpha: f64, val job: u64);
    fn plane_finite = drb_plane_finite(slice plane: f32, out out: bool, val job: u64);
    fn model_fill_at = drb_model_fill_at(
        slice plane: f32, val side: u32, slice crop: [u32; 4], val px: u32, val py: u32,
        edit out: f64);
    fn model_composite = drb_model_composite(
        val c: f64, slice fill: f64, slice under: f64, edit out: f64);
    fn pick_native = drb_pick_native(
        slice covered: [u32; 4], slice sizes: [u32; 2], out out: usize);
    fn gen_crop = drb_gen_crop(
        slice covered: [u32; 4], slice canvas: u32, slice native: u32, edit out: [u32; 4]);
    fn encode_native = drb_encode_native(
        slice image: f32, slice mask: f32, edit image_out: u8, edit mask_out: u8, val job: u64);
    fn gen_fill_row = drb_gen_fill_row(
        slice result: u8, slice size: u32, slice crop: [u32; 4], val x: u32, val y: u32,
        edit out: [f64; 3]);
    fn png_size = drb_png_size(slice png: u8, edit out: u32, out found: bool);

    // `blood/edge_trace.blood`: `slots`, `samples` and `used` are an edge map's (`edge_map::Lent`), `options` the
    // Width, the Contrast and the Frequency, and `context` a `Points`. A trace answers 3 to 6 when it refuses.
    fn edge_trace = drb_edge_trace(
        slice raw: u8, slice size: u32, edit slots: u32, edit samples: [f32; 2], out used: u64,
        slice from: f64, slice trail: [f64; 2], slice end: [f64; 2], slice options: f64,
        val most: u64, val context: u64, out fasten: i64, out corridor_px: u64);
    // For the tests of a trace: what its vertices hide.
    fn edge_leg = drb_edge_leg(
        slice raw: u8, slice size: u32, edit slots: u32, edit samples: [f32; 2], out used: u64,
        slice from: f64, slice trail: [f64; 2], slice end: [f64; 2], slice options: f64,
        val most: u64, edit pixels: [i64; 2], edit neighbours: [u32; 8], edit distance: f32,
        edit unit: [f64; 4], edit dist: f64, edit prev: u64, edit visits: [u64; 2], edit path: u64,
        edit counts: u64);
    fn edge_capsule_row = drb_edge_capsule_row(
        slice ends: [f64; 2], val r: f64, val cy: f64, edit out: f64, out found: bool);
    fn edge_fasten_distance = drb_edge_fasten_distance(
        val frequency: f64, out out: f64, out found: bool);
    fn edge_segment_distance = drb_edge_segment_distance(slice points: [f32; 2], out out: f64);

    // `blood/art_history_stroke.blood`: a rect is its left, top, width and height, a sample `planes` values, and
    // `context` a `Strokes`. A stroke is painted over its box of the rect.
    fn art_max_length = drb_art_max_length(out out: f64);
    fn art_reach = drb_art_reach(slice request: ArtRecord, slice dabs: f64, out out: f64);
    fn art_dab_bound = drb_art_dab_bound(slice request: ArtRecord, slice dabs: f64, out out: u64);
    fn art_generate = drb_art_generate(
        slice request: ArtRecord, slice dabs: f64, val planes: usize, slice source_rect: i64,
        slice source: f32, slice current_rect: i64, slice current: f32, val luma: i32,
        val context: u64);
    fn art_direction = drb_art_direction(
        val planes: usize, slice rect: i64, slice source: f32, val luma: i32, slice at: f64,
        val d: f64, out out: f64, out found: bool);
    fn art_stroke_work = drb_art_stroke_work(
        slice brush: BrushRequest, slice rect: i64, slice dabs: [f64; 4], val cap: u64,
        out work: u64);
    fn art_stroke_box = drb_art_stroke_box(
        slice rect: i64, slice dabs: [f64; 4], edit out: usize, out found: bool);
    fn art_paint_rgb = drb_art_paint_rgb(
        slice brush: BrushRequest, slice rect: i64, slice dabs: [f64; 4], slice color: f32,
        val alpha: f32, slice bounds: usize, edit field: f32, edit pixels: [f32; 4],
        slice bytes: u8, slice words: u16, val canvas_width: usize, val code: i32,
        val frozen: u32, out touched: bool);
    fn art_paint_ink = drb_art_paint_ink(
        slice brush: BrushRequest, slice rect: i64, slice dabs: [f64; 4], slice color: f32,
        val alpha: f32, slice bounds: usize, edit field: f32, edit pixels: [f32; 5],
        slice bytes: u8, slice words: u16, val canvas_width: usize, val mode: i32,
        val frozen: u32, out touched: bool);

    // `blood/neural_tiling.blood`: a grid and a tile are slices of one, `plane` is empty without the model.
    fn tile_count = drb_tile_count(slice grid: TileGrid, out out: u64);
    fn tile_at = drb_tile_at(slice grid: TileGrid, val index: u64, out out: TileRecord);
    fn tile_input_u8 = drb_tile_input_u8(
        slice src: u8, slice grid: TileGrid, slice tile: TileRecord, edit out: f32);
    fn tile_input_u16 = drb_tile_input_u16(
        slice src: u16, slice grid: TileGrid, slice tile: TileRecord, edit out: f32);
    fn write_tile_u8 = drb_write_tile_u8(
        slice src: u8, slice grid: TileGrid, slice tile: TileRecord, slice plane: f32,
        edit out: u8);
    fn write_tile_u16 = drb_write_tile_u16(
        slice src: u16, slice grid: TileGrid, slice tile: TileRecord, slice plane: f32,
        edit out: u16);
    fn tile_sums_u16 = drb_tile_sums_u16(
        slice src: u16, slice grid: TileGrid, slice tile: TileRecord, slice plane: f32, val x: u32,
        val y: u32, edit out: f32);

    // `blood/neural_colorize.blood`, with `icc_lut.blood` and `lab.blood`: `rows` is a profile's PCS→linear matrix and
    // `context` a `Transfer`.
    fn pcs_to_linear = drb_pcs_to_linear(slice rows: [f64; 3], slice xyz: f64, edit out: f64);
    fn lab_to_srgb = drb_lab_to_srgb(
        slice lab: f32, slice rows: [f64; 3], edit out: f32, out in_gamut: bool);
    fn colorize_input = drb_colorize_input(
        slice size: u32, val side: u32, slice rows: [f64; 3], edit intermediate: f32,
        edit lightnesses: f32, edit out: f32, val context: u64, val job: u64);
    fn colorize_plane = drb_colorize_plane(
        slice chroma: f32, val side: u32, slice adjust: Adjust, slice primaries: [f32; 3],
        edit plane: [f64; 2], edit across: [f64; 2]);
    fn colorize_u8 = drb_colorize_u8(
        slice src: u8, slice size: u32, slice rows: [f64; 3], slice plane: [f64; 2], val side: u32,
        edit out: u8, val context: u64, val job: u64);
    fn colorize_u16 = drb_colorize_u16(
        slice src: u16, slice size: u32, slice rows: [f64; 3], slice plane: [f64; 2],
        val side: u32, edit out: u16, val context: u64, val job: u64);

    // `blood/tiff_directory.blood` and `blood/tiff_view.blood`. A context reads the file's spans (`blood_host::reading`).
    fn tiff_directory = drb_tiff_directory(
        out big: u32, edit entries: DirectoryEntry, out count: usize, out found: bool,
        val context: u64);
    fn tiff_scalar = drb_tiff_scalar(
        val big: u32, slice entries: DirectoryEntry, val tag: u16, out out: u32, out found: bool);
    fn tiff_shorts = drb_tiff_shorts(
        val big: u32, slice entries: DirectoryEntry, val tag: u16, val max: u32, edit out: u16,
        out count: usize, out start: u64, val context: u64);
    fn tiff_overlay = drb_tiff_overlay(edit buf: u8, val start: u64, val at: u64, slice bytes: u8);
    fn tiff_header = drb_tiff_header(
        slice bytes: u8, val whole: u32, out form: u32, out ifd0: usize, out found: bool);
    fn tiff_ifd = drb_tiff_ifd(
        slice bytes: u8, val form: u32, val at: usize, edit entries: IfdEntry, out count: usize,
        out link: usize, out found: bool);
    fn tiff_data_range = drb_tiff_data_range(
        slice bytes: u8, val form: u32, slice entry: IfdEntry, out start: usize, out end: usize,
        out found: bool);

    // `blood/tiff_layers.blood`, `blood/tiff_layer_block.blood`, `blood/tiff_pages.blood`,
    // and `blood/tiff_spot_samples.blood`.
    fn tiff_layers = drb_tiff_layers(slice bytes: u8, edit out: Located, out found: bool);
    fn tiff_has_layers = drb_tiff_has_layers(val size: u64, out out: bool, val context: u64);
    fn tiff_has_layer_block = drb_tiff_has_layer_block(out out: bool, val context: u64);
    fn tiff_pages = drb_tiff_pages(
        slice bytes: u8, val max_pixels: u64, out stopped: u32, out big: bool, val context: u64);
    fn tiff_page_lay = drb_tiff_page_lay(
        edit bytes: u8, val big: bool, val offset: usize, val link: usize, edit saved: u8);
    fn tiff_page_restore = drb_tiff_page_restore(
        edit bytes: u8, val big: bool, val link: usize, slice saved: u8);
    fn spot_layout = drb_spot_layout(slice bytes: u8, edit out: SpotLayoutRecord, out found: bool);
    fn spot_chunks_held = drb_spot_chunks_held(
        slice bytes: u8, slice layout: SpotLayoutRecord, out out: bool);
    fn spot_stored8 = drb_spot_stored8(slice run: u8, val depth: u32, edit out: u16);
    fn spot_stored16 = drb_spot_stored16(slice run: u16, val depth: u32, edit out: u16);
    fn spot_plane8 = drb_spot_plane8(
        slice raw: u8, val samples: usize, val sample: usize, edit out: u16);
    fn spot_plane16 = drb_spot_plane16(
        slice raw: u16, val samples: usize, val sample: usize, edit out: u16);

    // `blood/psd_spot_records.blood`, `blood/psd_framing.blood` and `blood/psd_comp_records.blood`.
    fn spot_read_saved = drb_spot_read_saved(
        slice pascal: u8, slice unicode: u8, slice display: u8, val held: u32, val count: usize,
        val merged_alpha: bool, val context: u64, val refusal: u64);
    fn spot_lab = drb_spot_lab(
        slice display: DisplayInfo, edit lab: f64, out solidity: u8, out found: bool);
    fn spot_resources = drb_spot_resources(
        slice inks: InkRecord, val led: bool, slice names: u8, slice name_ends: usize, val context: u64);
    fn psd_stored_samples = drb_psd_stored_samples(edit run: u8, val wide: bool);
    fn psd_stored_run = drb_psd_stored_run(slice run: u16, val eight: bool, edit out: u8);
    // `psd_framing` and `psd_comp_records`: `kind` is a `LayeredContainer`'s code, and words are `psd_descriptor::Told`'s.
    fn container_large = drb_container_large(val kind: u32, out out: bool);
    fn container_max_side = drb_container_max_side(val kind: u32, out out: u32);
    fn container_max_file_bytes = drb_container_max_file_bytes(val kind: u32, out out: u64);
    fn long_length = drb_long_length(slice key: u8, out out: bool);
    fn rle_table = drb_rle_table(
        val len: usize, val rows: usize, val large: bool, out end: usize, val refusal: u64);
    fn rle_ends = drb_rle_ends(
        slice counts: u8, val large: bool, val len: usize, out offset: usize, edit ends: usize,
        val refusal: u64);
    fn packbits_validate = drb_packbits_validate(
        slice bytes: u8, val width: usize, val refusal: u64);
    fn packbits_unpack = drb_packbits_unpack(slice bytes: u8, edit out: u8, val refusal: u64);
    fn comps_read = drb_comps_read(slice body: u8, val context: u64, val refusal: u64);
    fn comps_write = drb_comps_write(slice bytes: u8, slice words: u64, val context: u64);
    fn comp_cmls = drb_comp_cmls(
        slice shmd: u8, edit span: usize, out found: bool, val refusal: u64);
    fn comp_chain = drb_comp_chain(
        slice shmd: u8, val mode: u32, slice table: u8, slice places: u64, val context: u64,
        val refusal: u64);
    fn comp_settings_read = drb_comp_settings_read(slice shmd: u8, val refusal: u64);
    fn comp_chain_styles = drb_comp_chain_styles(slice shmd: u8, val context: u64, val refusal: u64);

    // The PSD records: `blood/psd_{group_records,comps,comp_limits,paths,vector_mask_bake,spot,record_notes,background}.blood`. `losses` and
    // `observations` take a text at a time (`Lists::each_text`), a `head` is one record and `canvas` a width and a height.
    fn group_records_count = drb_group_records_count(slice info: u8, out count: usize, val refusal: u64);
    fn group_records_read = drb_group_records_read(
        slice info: u8, val sample_bytes: u64, val large: bool, val color: u32, slice canvas: u32,
        val path_anchors: usize, edit records: RawRecord, val refusal: u64);
    fn group_record_channels = drb_group_record_channels(
        slice info: u8, slice record: RawRecord, val large: bool, edit out: ChannelSpan);
    fn group_view_length = drb_group_view_length(
        val records: usize, val metadata_bytes: usize, out out: usize);
    fn group_view = drb_group_view(slice info: u8, slice metadata: [usize; 2], edit out: u8);
    fn comps_file = drb_comps_file(
        slice body: u8, val asked: u64, val weighed: u64, val context: u64, val losses: u64,
        val refusal: u64);
    fn comps_unread = drb_comps_unread(slice reason: u8, val losses: u64);
    fn comps_unreadable = drb_comps_unreadable(val count: usize, val losses: u64);
    fn comps_tally = drb_comps_tally(
        slice states: StateRecord, slice ids: i32, val group: bool, edit comps: Tally);
    fn comps_tally_losses = drb_comps_tally_losses(slice name: u8, slice of: Tally, val losses: u64);
    fn comps_state = drb_comps_state(
        slice states: StateRecord, slice ids: i32, val id: i32, out place: usize, out found: bool);
    fn comps_resource = drb_comps_resource(slice bytes: u8, slice words: u64, val context: u64);
    fn comps_stamp = drb_comps_stamp(slice bytes: u8, slice words: u64, val context: u64);
    fn comp_style_bytes = drb_comp_style_bytes(slice json: u8, out out: u64);
    fn comp_weigh = drb_comp_weigh(
        slice states: StateRecord, slice ids: i32, val own: u64, val keys: u64, edit weights: Weight);
    fn run_paths = drb_run_paths(slice run: u8, slice canvas: u32, val context: u64, val losses: u64);
    fn path_export_losses = drb_path_export_losses(
        slice name: u8, slice ops: u8, val form: u32, val losses: u64);
    fn vmsk_shape = drb_vmsk_shape(
        slice body: u8, slice canvas: u32, edit anchors: AnchorRecord, edit subpaths: SubpathRecord,
        edit ops: u8, out out: DecodedRecord, out state: u32, out found: bool);
    fn vmsk_written = drb_vmsk_written(
        slice subpaths: SubpathRecord, slice ops: u8, val form: u32, val state: u32, out flags: u32,
        out found: bool);
    fn vmsk_bakes = drb_vmsk_bakes(slice body: u8, slice canvas: u32, out out: bool);
    fn vmsk_bake = drb_vmsk_bake(
        slice body: u8, slice canvas: u32, edit anchors: AnchorRecord, edit subpaths: SubpathRecord,
        edit ops: u8, edit counts: usize, out state: u32, out found: bool);
    fn coverage_invert = drb_coverage_invert(edit coverage: u16);
    fn coverage_bytes = drb_coverage_bytes(slice coverage: u16, edit out: u8);
    fn spot_candidates = drb_spot_candidates(
        slice run: u8, val count: usize, val merged: bool, slice canvas: u32, val context: u64,
        val losses: u64);
    fn spot_records = drb_spot_records(
        slice resources: u8, slice composite: u8, slice head: ContainerHead, out alpha: usize,
        val context: u64, val losses: u64);
    fn spot_plane = drb_spot_plane(
        slice composite: u8, slice head: ContainerHead, val saved: usize, val wide: bool,
        edit out: u8, val refusal: u64);
    fn spot_native_end = drb_spot_native_end(slice name: u8, out out: usize);
    fn spot_limit_loss = drb_spot_limit_loss(val n: usize, val context: u64);
    fn spot_unreadable_loss = drb_spot_unreadable_loss(slice reason: u8, val context: u64);
    fn record_note = drb_record_note(
        slice bytes: u8, slice words: u64, val record: u64, val losses: u64, val observations: u64);
    fn record_names = drb_record_names(slice names: u8, slice ends: usize, edit out: Shared);
    fn record_label = drb_record_label(
        slice name: u8, val group: bool, slice shared: Shared, val context: u64);
    fn record_bullets = drb_record_bullets(slice records: u64, edit out: usize);
    fn background_decide = drb_background_decide(val form: u32, out out: u32);
    fn background_lspf = drb_background_lspf(slice keys: [u8; 4], out place: usize, out replaces: bool);

    // The layered export: `blood/psd_export_{encode,file,planes,preflight,words,plans,gray}.blood`. `fields` takes a record's
    // (`native_stream::gather`), a context a text or texts, and a record, a file and a plan are slices of one.
    fn psd_plane_worst_case = drb_psd_plane_worst_case(
        val row_bytes: u64, val height: u64, val large: bool, out out: u64);
    fn psd_count_rows = drb_psd_count_rows(
        slice samples: u8, val row_bytes: usize, val rows: usize, val large: bool, edit table: u8, out sum: usize);
    fn psd_pack_rows = drb_psd_pack_rows(slice samples: u8, val row_bytes: usize, val rows: usize, edit out: u8);
    fn psd_set_row_count = drb_psd_set_row_count(edit table: u8, val at: usize, val count: usize, val large: bool);
    fn psd_record_len = drb_psd_record_len(
        slice head: ExportRecordHead, slice ids: i16, slice data: u64, slice name: u8, val ranges: usize,
        slice keys: [u8; 4], slice bodies: u64, val large: bool, out len: usize, val refusal: u64);
    fn psd_record = drb_psd_record(
        slice head: ExportRecordHead, slice ids: i16, slice data: u64, slice name: u8, val ranges: usize,
        slice keys: [u8; 4], slice bodies: u64, val large: bool, val fields: u64, val refusal: u64);
    fn psd_record_count = drb_psd_record_count(
        val records: usize, val merged_alpha: bool, out count: i32, val refusal: u64);
    fn psd_info_padded = drb_psd_info_padded(val info: usize, out out: usize);
    fn psd_folder_section = drb_psd_folder_section(
        val divider: u32, slice blend: u8, edit body: u8, out found: bool);
    fn psd_image_resources = drb_psd_image_resources(
        val icc: usize, slice resolution: f32, slice light: f32, slice samplers: [u32; 2], slice ids: u16,
        slice names: u8, slice name_ends: usize, slice bodies: usize, val fields: u64);
    fn psd_file_checked = drb_psd_file_checked(
        slice file: ExportFileRecord, slice lens: usize, out merged_alpha: bool, val refusal: u64);
    fn psd_canvas_checked = drb_psd_canvas_checked(slice file: ExportFileRecord, val refusal: u64);
    fn psd_spots_checked = drb_psd_spots_checked(slice file: ExportFileRecord, val refusal: u64);
    fn psd_file_capacity = drb_psd_file_capacity(slice file: ExportFileRecord, out out: usize);
    fn psd_file_opening = drb_psd_file_opening(slice file: ExportFileRecord, val fields: u64, val refusal: u64);
    fn psd_file_opening32 = drb_psd_file_opening32(
        slice file: ExportFileRecord, out total: usize, out padding: usize, val fields: u64, val refusal: u64);
    fn psd_file_closing = drb_psd_file_closing(val zeros: usize, val compression: u16, val fields: u64);
    fn psd_file_fits = drb_psd_file_fits(val len: usize, val large: bool, val refusal: u64);
    // A run of pixels into one plane, or a strip: `form` is a `psd_export_encode::Form`'s bits.
    fn psd_plane8 = drb_psd_plane8(slice run: [u8; 4], val component: usize, val matted: bool, edit out: u8);
    fn psd_plane16 = drb_psd_plane16(slice run: [u16; 4], val component: usize, val form: u32, edit out: u8);
    fn psd_plane_lab = drb_psd_plane_lab(slice run: [u16; 4], val component: usize, val form: u32, edit out: u8);
    fn psd_plane_ink = drb_psd_plane_ink(slice run: [u16; 5], val component: usize, val eight: bool, edit out: u8);
    fn psd_composite_ink = drb_psd_composite_ink(
        slice run: [f32; 5], val component: usize, val eight: bool, edit out: u8);
    fn psd_plane_codes = drb_psd_plane_codes(slice run: u16, val form: u32, edit out: u8);
    fn psd_plane32 = drb_psd_plane32(slice run: [f32; 4], val component: usize, val matted: bool, edit out: u8);
    fn psd_codes32 = drb_psd_codes32(slice run: f32, edit out: u8);
    fn psd_mask32 = drb_psd_mask32(slice run: u16, edit out: u8);
    fn psd_strip16 = drb_psd_strip16(slice run: [u16; 4], edit out: u8);
    fn psd_strip32 = drb_psd_strip32(slice run: [f32; 4], edit out: u8);
    fn psd_strip_ink = drb_psd_strip_ink(slice run: [f32; 5], val eight: bool, edit out: u8);
    fn psd_strip_lab = drb_psd_strip_lab(slice run: [u16; 4], val eight: bool, edit out: u8);
    // `says` are three contexts that take a text at a time: the refusal, the losses and the observations. `mode` is an inventory's flags.
    fn psd_preflight = drb_psd_preflight(
        slice inventory: ExportInventoryRecord, slice entries: ExportEntryRecord, slice texts: u8,
        slice path_ends: usize, val paths_from: usize, slice request: ExportRequest, slice envelope: u8,
        edit report: ExportReportRecord, slice says: u64);
    fn psd_spots_written = drb_psd_spots_written(
        val mode: u32, val sample_bytes: u64, val container: u32, out out: bool);
    fn psd_spots_capacity = drb_psd_spots_capacity(val composite_planes: usize, out out: usize);
    fn psd_spot_bytes = drb_psd_spot_bytes(
        val written: u64, val name_units: u64, val row_bytes: u64, val height: u64, val large: bool, out out: u64);
    fn psd_blend_key = drb_psd_blend_key(val mode: i32, edit key: u8);
    fn psd_general_limitations = drb_psd_general_limitations(
        val container: u32, val depth: u32, val cmyk: bool, val context: u64);
    fn psd_mode_limitation = drb_psd_mode_limitation(val which: u32, val container: u32, val context: u64);
    fn psd_oversize_refusal = drb_psd_oversize_refusal(slice name: u8, val width: u64, val height: u64, val context: u64);
    fn psd_layer_refusal = drb_psd_layer_refusal(val which: u32, slice name: u8, slice word: u8, val context: u64);
    fn psd_composite_scratch = drb_psd_composite_scratch(
        val tiff: bool, val width: u32, val height: u32, val sample_bytes: u64, out out: u64);
    fn psd_working_plan = drb_psd_working_plan(slice of: ExportPlan, out out: u64);
    fn psd_lab_plan = drb_psd_lab_plan(slice of: ExportPlan, val tiff: bool, out out: u64);
    fn psd_gray_plan = drb_psd_gray_plan(slice of: ExportPlan, val duotone: bool, out out: u64);
    fn psd_cmyk_plan = drb_psd_cmyk_plan(slice of: ExportPlan, out out: u64);
    fn psd_float_plan = drb_psd_float_plan(slice of: ExportPlan, out out: u64, val refusal: u64);
    fn psd_style_bytes = drb_psd_style_bytes(
        val effects: u64, val small: u64, val ranges: u64, val ink: bool, out out: u64);
    fn psd_gray_form = drb_psd_gray_form(slice key: u8, out flags: u8, edit ranges: u8, edit body: u8);

    // The PSD imports: `blood/psd_import_{rules,tree,plans,planes,words,report}.blood`, `blood/blend_offered.blood` and `sanitize` of
    // `blood/float_document.blood`. A `kind` is an `ImportKind`'s code, a `head`, a plan's `of` and the `dividers` slices of one; `losses` and
    // `observations` take a line at a time, with its record's number (`ReportLines::hear`).
    fn import_kind = drb_import_kind(slice head: ContainerHead, out out: u32);
    fn import_fate = drb_import_fate(val facts: u32, val kind: u32, out out: u32);
    fn import_blend = drb_import_blend(val number: i32, out out: i32);
    fn import_typed_blend = drb_import_typed_blend(val mode: i32, val group: u32, out found: bool);
    fn import_blend_if = drb_import_blend_if(slice ranges: BlendIfRange, val lab: bool, edit out: u32);
    fn blend_offered = drb_blend_offered(val mode: i32, val document: u32, out out: bool);
    fn blend_lab_refusal = drb_blend_lab_refusal(val mode: i32, out refused: bool, val context: u64);
    fn import_tree = drb_import_tree(slice parents: u32, slice folders: Folder, edit out: Step, out count: usize);
    fn import_composite_plan = drb_import_composite_plan(slice of: ImportPlan, val float: bool, edit out: u64);
    fn import_layered_plan = drb_import_layered_plan(
        slice of: ImportPlan, slice layers: RasterExtent, slice masks: MaskBudget, val storage: u32, edit out: u64,
        val refusal: u64);
    fn import_place32 = drb_import_place32(slice plane: u8, val kind: i16, val gray: bool, edit out: [f32; 4]);
    fn import_composite32 = drb_import_composite32(slice planes: u8, slice head: ContainerHead, edit image: [f32; 4]);
    fn import_lab_composite = drb_import_lab_composite(
        slice planes: u8, slice head: ContainerHead, edit image: [u16; 4]);
    fn import_lab_codes8 = drb_import_lab_codes8(slice pixels: [u8; 4], edit out: [u16; 4]);
    fn import_lab_codes16 = drb_import_lab_codes16(edit samples: [u16; 4]);
    fn import_widened = drb_import_widened(slice pixels: [u8; 4], edit out: [u16; 4]);
    fn import_below_full8 = drb_import_below_full8(slice pixels: [u8; 4], out out: bool);
    fn import_below_full16 = drb_import_below_full16(slice pixels: [u16; 4], out out: bool);
    fn import_below_full32 = drb_import_below_full32(slice pixels: [f32; 4], out out: bool);
    fn import_plane_below_full = drb_import_plane_below_full(slice plane: u8, val bytes: usize, out out: bool);
    fn float_sanitize = drb_float_sanitize(
        edit samples: f32, val channels: usize, out non_finite: u64, out clamped: u64);
    fn import_words = drb_import_words(val kind: u32, val duotone: bool, val context: u64);
    fn import_duotone_worded = drb_import_duotone_worded(slice text: u8, val context: u64);
    fn import_duotone_inks = drb_import_duotone_inks(slice inks: u8, val context: u64);
    fn import_refusal = drb_import_refusal(val which: u32, slice path: u8, slice detail: u8, val context: u64);
    fn import_unsupported = drb_import_unsupported(slice path: u8, val color: u32, val depth: u32, val refusal: u64);
    fn import_float_fill = drb_import_float_fill(slice label: u8, slice kind: u8, val context: u64);
    fn import_unused_profile = drb_import_unused_profile(slice name: u8, val context: u64);
    fn import_record_lines = drb_import_record_lines(
        slice head: ContainerHead, slice layers: RecordFacts, slice groups: RecordFacts, slice bytes: u8, slice words: u64,
        slice names: u8, val split: usize, val losses: u64, val observations: u64);
    fn import_last_lines = drb_import_last_lines(
        slice dividers: FeatureMarkers, slice folders: Folder, val losses: u64, val observations: u64);
    fn import_file_lines = drb_import_file_lines(
        slice head: ContainerHead, val flags: u32, val extra: u64, slice texts: u8, val split: usize, val losses: u64,
        val observations: u64);
    fn import_last_file_lines = drb_import_last_file_lines(
        slice head: ContainerHead, val flags: u32, slice resources: u8, val losses: u64, val observations: u64);

    // The PSD styles: `blood/psd_{layer_effects,pattern_fill,patterns,fill_layer}.blood`, `blood/asl.blood` and `blood/asl_write.blood`. A `mode`
    // is the file's colour mode (`FxColours::mode`), a `table` and its `places` its patterns (`PatternTable::names`), and `bytes` and
    // `words` a `Told`.
    fn style_decode = drb_style_decode(
        slice effects: u8, slice stacked: u8, slice fill: u8, slice knockout: u8, slice interior: u8,
        slice ranges: u8, val mode: u32, slice table: u8, slice places: u64, slice reference: u8,
        slice corner: i32, val context: u64, val refusal: u64);
    fn effects_bake = drb_effects_bake(slice kinds: u32, slice sizes: f32, val refusal: u64);
    fn effect_block = drb_effect_block(
        slice bytes: u8, slice words: u64, out stacked: bool, val context: u64, val refusal: u64);
    fn blend_ranges = drb_blend_ranges(
        slice channels: u32, slice ramps: [u8; 8], val cmyk: bool, edit out: u8);
    fn fill_byte = drb_fill_byte(
        val fill_opacity: f32, val mode: i32, out byte: u8, out written: bool);
    fn knockout_blocks = drb_knockout_blocks(val knockout: u8, val interior: bool, val context: u64);
    fn reference_of = drb_reference_of(slice body: u8, edit point: f64, out found: bool);
    fn reference_body = drb_reference_body(val x: f64, val y: f64, edit out: u8);
    fn pattern_next = drb_pattern_next(
        slice body: u8, val read: usize, out at: usize, edit facts: usize, val context: u64);
    fn pattern_tile = drb_pattern_tile(
        slice bytes: u8, val colours: usize, val width: usize, val height: usize, edit rgba: u8,
        edit codes: u16, out deep: bool, val refusal: u64);
    fn pattern_record = drb_pattern_record(
        slice name: u8, slice id: u8, val width: u32, val height: u32, slice rgba: u8,
        slice codes: u16, val context: u64);
    fn pattern_record_bytes = drb_pattern_record_bytes(
        slice name: u8, val id_bytes: usize, val width: u32, val height: u32, val sample: u64,
        out out: u64);
    fn fnv1a128 = drb_fnv1a128(val first: bool, slice bytes: u8, edit hash: u64);
    fn uuid_text = drb_uuid_text(slice hash: u64, val context: u64);
    fn tail_head = drb_tail_head(
        slice key: u8, val body_bytes: usize, edit head: u8, out padding: usize);
    fn fill_record_read = drb_fill_record_read(
        val kind: u32, slice body: u8, val mode: u32, slice table: u8, slice places: u64,
        val context: u64, val refusal: u64);
    fn fill_record_write = drb_fill_record_write(
        val kind: u32, slice bytes: u8, slice words: u64, val context: u64);
    fn fill_record_rect = drb_fill_record_rect(
        val width: u32, val height: u32, slice mask: i32, val bounding: bool, edit out: i32);
    fn fill_plane_row_u8 = drb_fill_plane_row_u8(
        slice row: u8, val n: usize, val c: usize, val y: i64, slice offset: i32, slice rect: i32,
        edit plane: u8);
    fn fill_plane_row_u16 = drb_fill_plane_row_u16(
        slice row: u16, val n: usize, val c: usize, val y: i64, slice offset: i32, slice rect: i32,
        edit plane: u16);
    fn fill_plane_row_f32 = drb_fill_plane_row_f32(
        slice row: f32, val n: usize, val c: usize, val y: i64, slice offset: i32, slice rect: i32,
        edit plane: f32);
    fn asl_open = drb_asl_open(slice bytes: u8, edit head: usize, val refusal: u64);
    fn asl_style = drb_asl_style(
        slice bytes: u8, out at: usize, slice table: u8, slice places: u64, val context: u64,
        val refusal: u64);
    fn asl_record = drb_asl_record(slice bytes: u8, slice words: u64, val context: u64, val refusal: u64);
    fn asl_bytes = drb_asl_bytes(val section: usize, slice ends: usize, out out: usize, val refusal: u64);
    fn asl_write = drb_asl_write(slice section: u8, slice records: u8, slice ends: usize, edit out: u8);

    // The PSD containers: `blood/psd_{descriptor,container,zip,samplers,layer_pixels,raster_masks,feature_markers,locks}.blood`.
    // A `head` or an `inputs` is one record, a `span` a start and an end; a context takes lists.
    fn descriptor_rewritten = drb_descriptor_rewritten(
        slice body: u8, val references: bool, slice string_ids: [u8; 4], out used: usize,
        val context: u64, val refusal: u64);
    fn container_read = drb_container_read(
        slice bytes: u8, edit out: ContainerRecord, val refusal: u64);
    fn container_layer_info = drb_container_layer_info(
        slice layer_section: u8, val depth: u32, val large: bool, edit span: usize,
        val refusal: u64);
    fn container_tail_block = drb_container_tail_block(
        slice blocks: u8, val kind: u32, slice key: u8, edit span: usize, out found: bool);
    fn container_resource_entries = drb_container_resource_entries(
        slice resources: u8, val context: u64, val refusal: u64);
    fn container_resource = drb_container_resource(
        slice resources: u8, val wanted: u16, edit span: usize, out found: bool, val refusal: u64);
    fn container_support = drb_container_support(slice head: ContainerHead, val refusal: u64);
    fn container_cmyk_admission = drb_container_cmyk_admission(
        slice head: ContainerHead, val composite: bool, val refusal: u64);
    fn container_lab_admission = drb_container_lab_admission(slice head: ContainerHead, val refusal: u64);
    fn container_color_name = drb_container_color_name(val color: u32, val context: u64);
    fn container_resolution = drb_container_resolution(
        slice body: u8, edit out: f32, val refusal: u64);
    fn container_light = drb_container_light(slice body: u8, out out: f32, out found: bool);
    fn container_samplers = drb_container_samplers(
        slice resources: u8, slice side: u32, slice contexts: u64, val refusal: u64);
    fn composite_form = drb_composite_form(
        slice composite: u8, slice head: ContainerHead, val row_bytes: usize, out word: u16,
        val refusal: u64);
    fn composite_rows = drb_composite_rows(
        slice composite: u8, slice head: ContainerHead, val row_bytes: usize, edit out: u8,
        val refusal: u64);
    fn composite_pixels8 = drb_composite_pixels8(
        slice planes: u8, slice head: ContainerHead, edit image: [u8; 4]);
    fn composite_pixels16 = drb_composite_pixels16(
        slice planes: u8, slice head: ContainerHead, edit image: [u16; 4]);
    fn composite_inks = drb_composite_inks(slice planes: u8, val bytes: usize, edit out: [u16; 5]);

    // `blood/bitmap_psd.blood` and `blood/indexed_psd.blood`. A size is a width and a height; figures are the worst case and the plan.
    fn bitmap_psd_admission = drb_bitmap_psd_admission(
        slice head: ContainerHead, slice composite: u8, val refusal: u64);
    fn bitmap_psd_frames = drb_bitmap_psd_frames(
        slice head: ContainerHead, slice composite: u8, val refusal: u64);
    fn bitmap_psd_import_words = drb_bitmap_psd_import_words(
        val channels: u32, slice contexts: u64);
    fn bitmap_psd_export_refusal = drb_bitmap_psd_export_refusal(
        val kind: u32, slice size: u32, val refusal: u64);
    fn bitmap_psd_export_words = drb_bitmap_psd_export_words(
        val facts: u32, slice profile: u8, slice contexts: u64);
    fn bitmap_psd_figures = drb_bitmap_psd_figures(
        slice size: u32, val large: bool, val resources: usize, edit out: u64);
    fn bitmap_psd_opening = drb_bitmap_psd_opening(
        slice size: u32, val large: bool, val resources: usize, val fields: u64, val refusal: u64);
    fn indexed_psd_admission = drb_indexed_psd_admission(
        slice head: ContainerHead, slice composite: u8, val refusal: u64);
    fn indexed_psd_frames = drb_indexed_psd_frames(
        slice head: ContainerHead, slice composite: u8, val refusal: u64);
    fn indexed_psd_check_indices = drb_indexed_psd_check_indices(
        slice indices: u8, val colors: usize, val refusal: u64);
    fn indexed_psd_layers = drb_indexed_psd_layers(
        slice info: u8, val large: bool, out count: u32, edit name: usize, out found: u32);
    fn indexed_psd_import_words = drb_indexed_psd_import_words(
        val channels: u32, slice contexts: u64);
    fn indexed_psd_export_refusal = drb_indexed_psd_export_refusal(
        val kind: u32, slice size: u32, val refusal: u64);
    fn indexed_psd_export_words = drb_indexed_psd_export_words(
        val facts: u32, val channels: usize, slice contexts: u64);
    fn indexed_psd_figures = drb_indexed_psd_figures(
        slice size: u32, val large: bool, val resources: usize, edit out: u64,
        val refusal: u64);
    fn indexed_psd_opening = drb_indexed_psd_opening(
        slice size: u32, val large: bool, val resources: usize, slice palette: [u8; 3],
        val transparent: i32, val fields: u64, val refusal: u64);

    // `blood/base64.blood`, `blood/adjust_lut.blood` and `blood/cube_file.blood`. A `LutRecord` and a `CubeFacts` are slices of one.
    fn base64_encode = drb_base64_encode(slice bytes: u8, edit out: u8);
    fn base64_decode = drb_base64_decode(
        slice text: u8, edit out: u8, out len: usize, out found: bool);
    fn lut_precision = drb_lut_precision(slice lut: LutRecord, slice table: f32, val refusal: u64);
    fn lut_apply = drb_lut_apply(slice lut: LutRecord, slice table: f32, edit rgb: f32);
    fn lut_stored = drb_lut_stored(slice table: f32, edit out: u8);
    fn lut_read_stored = drb_lut_read_stored(slice bytes: u8, edit table: f32, out finite: bool);
    fn cube_read = drb_cube_read(
        slice source: u8, edit facts: CubeFacts, val context: u64, val refusal: u64);
    fn cube_number = drb_cube_number(slice text: u8, out out: f64, out found: bool);

    // `blood/adjustment_preset_file.blood`, `blood/cmyk_preset_file.blood` and `blood/hdr_toning_preset_file.blood`.
    fn preset_key = drb_preset_key(slice extension: u8, edit key: u8, out found: bool);
    fn preset_curves_body = drb_preset_curves_body(
        slice bytes: u8, val context: u64, val refusal: u64);
    fn cmyk_preset_levels = drb_cmyk_preset_levels(
        slice bytes: u8, edit records: [u16; 5], val refusal: u64);
    fn cmyk_preset_curves = drb_cmyk_preset_curves(
        slice bytes: u8, val context: u64, val refusal: u64);
    fn hdt_read = drb_hdt_read(
        slice bytes: u8, edit out: ToningFile, val report: u64, val refusal: u64);

    // `blood/heif_container.blood`. A matrix is -1 and a width 0 for none.
    fn heif_primary_facts = drb_heif_primary_facts(
        slice file: u8, out matrix: i32, out premultiplied: bool, val refusal: u64);
    fn heif_premultiplied_reference = drb_heif_premultiplied_reference(
        slice file: u8, out offset: usize, out width: usize, val refusal: u64);

    // `blood/zip_store.blood`.
    fn zip_entry_headers = drb_zip_entry_headers(
        slice of: WrittenEntry, slice name: u8, val context: u64, val refusal: u64);
    fn zip_end = drb_zip_end(
        val count: usize, val central: usize, val offset: u64, val context: u64, val refusal: u64);
    fn zip_check_name = drb_zip_check_name(slice name: u8, val refusal: u64);
    fn zip_shown = drb_zip_shown(slice name: u8, val context: u64);
    fn zip_directory = drb_zip_directory(
        slice bytes: u8, edit entries: ArchiveEntry, out count: usize, val names: u64,
        val refusal: u64);
    fn zip_entry_data = drb_zip_entry_data(
        slice bytes: u8, slice of: ArchiveEntry, edit span: usize, val refusal: u64);

    // `blood/raw_local_mask.blood`. `ask` is `raw_local_mask::Ask`'s.
    fn local_mask_dimensions = drb_local_mask_dimensions(
        val width: u32, val height: u32, out n: usize, val refusal: u64);
    fn local_mask_checked = drb_local_mask_checked(
        slice bytes: u8, val ask: u32, edit size: u32, out known: bool, val refusal: u64);
    fn local_mask_header = drb_local_mask_header(val width: u32, val height: u32, edit out: u8);
    fn local_mask_widen = drb_local_mask_widen(
        slice samples: u8, edit stored: u8, out covered: bool, val job: u64);
    fn local_mask_is_equal = drb_local_mask_is_equal(
        slice a: u8, slice b: u8, out equal: bool, val job: u64);
    fn local_mask_remap_exact = drb_local_mask_remap_exact(
        slice blob: u8, slice map: i64, slice from: u32, slice to: u32, edit stored: u8,
        val job: u64);

    // `blood/raw_local_coverage.blood`. `code` is a command's place in `raw_local_coverage::Command`.
    fn local_command_checked = drb_local_command_checked(
        val code: u32, slice numbers: f64, slice dabs: Dab, val w: u32, val h: u32, out work: u64,
        val refusal: u64);
    fn local_shape = drb_local_shape(
        val code: u32, slice numbers: f64, slice prior: u8, val w: u32, val h: u32,
        edit stored: u8, val job: u64);
    fn local_brush = drb_local_brush(
        slice dabs: Dab, val add: bool, slice prior: u8, val w: u32, val h: u32, edit field: f32,
        edit stored: u8, val job: u64);
    fn local_map = drb_local_map(
        slice samples: u8, slice from: u32, val w: u32, val h: u32, edit stored: u8, val job: u64);

    // `blood/open_profile.blood`. Answers 4 too, for a planar TIFF without one strip or tile set a sample.
    fn cmyk_tiff_layout = drb_cmyk_tiff_layout(
        slice size: u32, val most: u64, edit out: CmykLayout, val tiff: u64, val refusal: u64);
    fn image_tiff_limits = drb_image_tiff_limits(val most: u64, val bytes: u64, edit out: u64);
    fn gray_open_table = drb_gray_open_table(
        slice curve: CurveRecord, slice samples: u16, slice r: f64, slice g: f64, slice b: f64,
        slice r_starts: u32, slice g_starts: u32, slice b_starts: u32, edit out: u8);
    fn gray_open = drb_gray_open(val picture: u64, slice table: u8, edit out: [u8; 4]);
    fn profile_decided = drb_profile_decided(
        val kind: u32, slice space: u8, val length: usize, val device: u32, val able: bool, val source: u32, out action: u32,
        val context: u64);
    fn profile_converted = drb_profile_converted(slice kind: u8, val context: u64);
    fn untagged_cmyk = drb_untagged_cmyk(val set: bool, val context: u64);
    fn platform_sentence = drb_platform_sentence(val model: u32, val context: u64);
    fn cmyk_open_inks = drb_cmyk_open_inks(
        slice samples: [u16; 5], val eight: bool, edit keys: u64, edit device: [f64; 4],
        edit alpha: u8);
    fn cmyk_open_inks8 = drb_cmyk_open_inks8(
        slice ink: [u8; 4], edit keys: u64, edit device: [f64; 4]);

    // `blood/dr_image.blood`, `blood/cmyk_export_ink.blood` and `blood/flat_scan.blood`, whose facts are `doc_preservation`'s bits.
    // `picture` is a `codecs_picture::Picture`'s handle and `sink` a `codecs::written`'s. Three may refuse.
    fn flat_open = drb_flat_open(
        val picture: u64, val tiff: bool, slice limits: PictureLimits, slice path: u8, val refusal: u64);
    fn flat_decode = drb_flat_decode(
        val picture: u64, val associated: bool, val orientation: u32, val most: u64, slice path: u8, edit size: u32, val job: u64,
        val refusal: u64);
    fn flat_rgba8 = drb_flat_rgba8(val picture: u64, val keep: bool, out out: DrcBytes);
    fn flat_jpeg = drb_flat_jpeg(
        slice size: u32, slice pixels: [u8; 4], val quality: u32, slice icc: u8, slice exif: u8, slice dpi: f32, val stated: u32,
        val sink: u64, val refusal: u64);
    fn gray_jpeg = drb_gray_jpeg(
        slice size: u32, slice samples: u8, val quality: u32, slice icc: u8, slice exif: u8, slice dpi: f32, val stated: u32,
        val sink: u64, val refusal: u64);
    fn flat_encode = drb_flat_encode(
        val format: u32, slice size: u32, slice samples: u8, slice icc: u8, slice exif: u8, val stated: u32, val sink: u64,
        val refusal: u64);
    fn over_white = drb_over_white(slice pixels: [u8; 4], edit out: u8);
    fn jfif_header = drb_jfif_header(slice ppi: f32, val context: u64);
    fn cmyk_interleaved = drb_cmyk_interleaved(slice run: [u16; 5], val eight: bool, edit out: u16);
    fn ink_split = drb_ink_split(slice run: [u16; 5], edit inks: [u16; 4], edit black: [u16; 4]);
    fn ink_joined = drb_ink_joined(slice inks: [u16; 4], slice black: [u16; 4], edit out: [u16; 5]);
    fn flat_scan8 = drb_flat_scan8(slice run: [u8; 4], out found: u32);
    fn flat_scan16 = drb_flat_scan16(slice run: [u16; 4], out found: u32);
    fn flat_scan32 = drb_flat_scan32(slice run: [f32; 4], out found: u32);
    fn flat_scan_ink = drb_flat_scan_ink(slice run: [u16; 5], out found: u32);

    // `blood/selection_paint.blood`.
    fn selection_paint_scalar = drb_selection_paint_scalar(
        val before: u64, val gray: u64, val alpha: u64, val maximum: u64, out out: u64);
    fn selection_paint_overlay = drb_selection_paint_overlay(
        edit mask: u8, slice overlay: u8, val scale: u8, out valid: bool);
    fn selection_paint_runs = drb_selection_paint_runs(
        edit mask: u8, slice runs: u8, out valid: bool);

    fn zip_header = drb_zip_header(slice bytes: u8, val refusal: u64);
    fn zip_unpack = drb_zip_unpack(
        slice encoded: u8, edit out: u8, val row_bytes: usize, val sample_bytes: usize, val form: u32,
        val refusal: u64);
    fn zip_inflate = drb_zip_inflate(slice encoded: u8, edit out: u8, val entry: bool, val refusal: u64);
    fn zip_predict32 = drb_zip_predict32(slice samples_be: u8, val width: usize, edit out: u8);
    fn samplers_encode = drb_samplers_encode(slice samplers: [u32; 2], val context: u64);
    fn raster_dimensions = drb_raster_dimensions(
        slice bounds: i32, val large: bool, edit size: u32, val refusal: u64);
    fn raster_rectangle = drb_raster_rectangle(
        slice bounds: i32, slice kinds: i16, val color: u32, val large: bool, edit size: u32,
        val refusal: u64);
    fn raster_channel = drb_raster_channel(
        slice bytes: u8, val kind: i16, val color: u32, slice size: u32, val sample_bytes: u64,
        val large: bool, val refusal: u64);
    fn raster_admit = drb_raster_admit(
        slice layers: RasterExtent, out inputs: PeakInputs, out peak: u64, val refusal: u64);
    fn raster_peak = drb_raster_peak(slice inputs: PeakInputs, out peak: u64);
    fn plane_unpack_rows = drb_plane_unpack_rows(
        slice plane: u8, val rows: usize, val row_bytes: usize, val large: bool, edit out: u8,
        val refusal: u64);
    fn plane_place8 = drb_plane_place8(
        slice plane: u8, val kind: i16, val gray: bool, edit out: [u8; 4]);
    fn plane_place16 = drb_plane_place16(slice plane: u8, val kind: i16, edit out: [u16; 4]);
    fn plane_place_gray = drb_plane_place_gray(
        slice plane: u8, val sample_bytes: usize, val kind: i16, edit out: [u16; 4]);
    fn plane_place_ink = drb_plane_place_ink(
        slice plane: u8, val sample_bytes: usize, val kind: i16, edit out: [u16; 5]);
    fn mask_classify = drb_mask_classify(
        slice body: u8, slice channels: ChannelHead, val advanced: bool, val role: u32,
        out out: ClassifiedMask);
    fn mask_losses = drb_mask_losses(val context: u64);
    fn mask_dimensions = drb_mask_dimensions(
        slice bounds: i32, val large: bool, edit size: u32, val refusal: u64);
    fn mask_validate = drb_mask_validate(
        slice bounds: i32, slice bytes: u8, val sample_bytes: u64, val large: bool,
        val refusal: u64);
    fn mask_budget_add = drb_mask_budget_add(
        out budget: MaskBudget, val pixels: u64, val encoded: u64, val refusal: u64);
    fn mask_samples = drb_mask_samples(slice plane: u8, val sample_bytes: usize, edit out: u16);
    fn markers_flags = drb_markers_flags(out m: FeatureMarkers, val flags: u8, val raster: bool);
    fn markers_ranges = drb_markers_ranges(out m: FeatureMarkers, slice bytes: u8);
    fn markers_block = drb_markers_block(out m: FeatureMarkers, slice key: u8, slice body: u8);
    fn markers_merge = drb_markers_merge(out m: FeatureMarkers, slice other: FeatureMarkers);
    fn markers_locks = drb_markers_locks(slice m: FeatureMarkers, out out: u32);
    fn markers_background = drb_markers_background(out m: FeatureMarkers);
    fn markers_carry_adjustment = drb_markers_carry_adjustment(out m: FeatureMarkers);
    fn markers_carry_fill = drb_markers_carry_fill(out m: FeatureMarkers);
    fn markers_carry_style = drb_markers_carry_style(out m: FeatureMarkers, val carried: u32);
    fn markers_carry_knockout = drb_markers_carry_knockout(out m: FeatureMarkers, val carried: u32);
    fn markers_predicates = drb_markers_predicates(
        slice m: FeatureMarkers, val losses: u64, val observations: u64);
    fn lspf_encode = drb_lspf_encode(val locks: u32, edit body: u8, out found: bool);
    fn lspf_background_body = drb_lspf_background_body(val locks: u32, edit body: u8);
    fn lclr_body = drb_lclr_body(val label: u8, edit body: u8);

    // The PSD adjustments: `blood/psd_adjustment.blood` and its halves. Words are `psd_descriptor::Told`'s, a context takes lists.
    fn psd_adjustment_decode = drb_psd_adjustment_decode(
        slice key: u8, slice body: u8, slice companion: u8, val form: u32, slice rows: [f64; 3],
        val context: u64, val refusal: u64);
    fn psd_adjustment_encode = drb_psd_adjustment_encode(
        slice op: u8, val cmyk: bool, slice root: Held, val context: u64);
    fn psd_levels_stage = drb_psd_levels_stage(slice record: u16, val context: u64);
    fn mixer_losses = drb_mixer_losses(val context: u64);
    fn parse_color = drb_parse_color(slice text: u8, edit out: u8);
    fn color_hex = drb_color_hex(slice color: u8, edit out: u8);

    // `blood/psd_layer_records.blood`. A context takes lists (`psd_layer_records::Psd`).
    fn psd_layer_records = drb_psd_layer_records(slice bytes: u8, val context: u64, val refusal: u64);

    // `blood/psd_path_records.blood`.
    fn path_records_decode = drb_path_records_decode(
        slice bytes: u8, slice canvas: u32, edit anchors: AnchorRecord,
        edit subpaths: SubpathRecord, edit operations: i16, edit ops: u8, out out: DecodedRecord,
        val refusal: u64);
    fn path_records_uniform = drb_path_records_uniform(slice ops: u8, out out: u8, out found: bool);
    fn path_records_length = drb_path_records_length(
        val anchors: usize, val subpaths: usize, out out: usize);
    fn path_records_encode = drb_path_records_encode(
        slice anchors: AnchorRecord, slice subpaths: SubpathRecord, slice ops: u8, val form: u32,
        slice canvas: u32, edit out: u8, val refusal: u64);
    fn clipping_decode = drb_clipping_decode(slice body: u8, out end: usize, out found: bool);
    fn clipping_kept = drb_clipping_kept(slice tail: u8, out out: usize);
    fn clipping_flatness = drb_clipping_flatness(slice tail: u8, out out: f64);
    fn clipping_with_flatness = drb_clipping_with_flatness(
        slice tail: u8, val flatness: f64, edit out: u8, out length: usize, out found: bool);
    fn clipping_encode = drb_clipping_encode(
        slice name: u8, slice tail: u8, edit out: u8, out length: usize, out found: bool);
    fn vmsk_flags = drb_vmsk_flags(slice body: u8, out out: u32, out found: bool);
    fn vmsk_length = drb_vmsk_length(val records: usize, out out: usize);
    fn vmsk_head = drb_vmsk_head(val flags: u32, edit out: u8);

    // `blood/metadata_xmp.blood`, `blood/file_info.blood` and `blood/file_info_legacy.blood`. A context takes lists.
    fn xmp_attribute_value = drb_xmp_attribute_value(
        slice blob: u8, val after_name: usize, out start: usize, out end: usize, out found: bool);
    fn xmp_skip_space = drb_xmp_skip_space(slice blob: u8, val at: usize, out out: usize);
    fn xmp_find = drb_xmp_find(
        slice haystack: u8, slice needle: u8, val from: usize, out out: usize, out found: bool);
    // An edit crosses as `file_info::Laid`: its texts, where each ends, how many each field has, and which it replaces.
    fn xmp_normalized = drb_xmp_normalized(slice blob: u8, val x: f32, val y: f32, val context: u64);
    fn xmp_stamped = drb_xmp_stamped(
        slice blob: u8, slice text: u8, slice ends: usize, slice counts: usize, val replaced: u32,
        out found: bool, val context: u64);
    fn xmp_minimal = drb_xmp_minimal(
        slice text: u8, slice ends: usize, slice counts: usize, val replaced: u32, val context: u64);
    fn xmp_replaced = drb_xmp_replaced(
        slice packet: u8, slice text: u8, slice ends: usize, slice counts: usize, val replaced: u32,
        val context: u64, val refusal: u64);
    fn info_read = drb_info_read(slice xmp: u8, slice iptc: u8, slice exif: u8, val context: u64);
    fn info_fields = drb_info_fields(slice packet: u8, val which: u32, val context: u64);
    fn info_list_items = drb_info_list_items(slice body: u8, val start: usize, val context: u64);
    fn info_unescaped = drb_info_unescaped(slice raw: u8, edit out: u8, out count: usize);
    fn info_checked = drb_info_checked(
        slice text: u8, slice ends: usize, slice counts: usize, val context: u64, val refusal: u64);
    fn info_write = drb_info_write(
        slice xmp: u8, slice iptc: u8, slice exif: u8, val held: u32, slice text: u8, slice ends: usize,
        slice counts: usize, slice contexts: u64, out made: u32, val refusal: u64);
    fn info_iim_dropped = drb_info_iim_dropped(slice run: u8, out found: bool, val context: u64);
    fn info_exif_written = drb_info_exif_written(
        slice blob: u8, slice text: u8, slice ends: usize, slice counts: usize, out found: bool,
        val context: u64);

    // `blood/xmp_rdf.blood`, `blood/metadata_xmp_split.blood`, `blood/metadata_write.blood` and `blood/md5.blood`.
    fn xmp_scan = drb_xmp_scan(slice packet: u8, out found: bool, val context: u64);
    fn jpeg_xmp_segments = drb_jpeg_xmp_segments(slice packet: u8, out found: bool, val context: u64);
    fn jpeg_segment = drb_jpeg_segment(
        val marker: u8, slice id: u8, slice payload: u8, out found: bool, val context: u64);
    fn exif_normalized = drb_exif_normalized(
        slice blob: u8, val w: u32, val h: u32, slice dpi: f32, val srgb: bool, edit out: u8, out told: u32);
    fn iptc_filtered = drb_iptc_filtered(slice blob: u8, edit out: u8, out length: usize, out found: bool);
    fn jpeg_app13_iptc = drb_jpeg_app13_iptc(slice run: u8, val context: u64);
    fn png_phys = drb_png_phys(slice dpi: f32, val context: u64);
    fn png_itxt_xmp = drb_png_itxt_xmp(slice xmp: u8, val context: u64);
    fn splice_step = drb_splice_step(
        slice pending: u8, val form: u32, out step: u32, out count: usize, val refusal: u64);
    fn md5 = drb_md5(slice bytes: u8, edit out: u8);

    // `blood/metadata.blood` and `blood/metadata_tiff.blood`. A packet in the file crosses as where it lies
    // (`metadata::Record`), one that was made as a context's lists.
    fn metadata_container = drb_metadata_container(slice bytes: u8, out out: u32);
    fn metadata_scan = drb_metadata_scan(
        slice bytes: u8, val png: bool, edit out: PacketRecord, out inflated: DrcBytes, val iptc: u64, val xmp: u64,
        val warnings: u64);
    fn metadata_sane_ppi = drb_metadata_sane_ppi(val v: f32, out out: f32);
    fn metadata_crc32 = drb_metadata_crc32(slice bytes: u8, out out: u32);
    fn tiff_scan = drb_tiff_scan(
        slice bytes: u8, edit out: PacketRecord, out laid: bool, val tiff: u64, val run: u64, val warnings: u64);
    fn tiff_first_image_only = drb_tiff_first_image_only(val context: u64);
    fn tiff_relocates = drb_tiff_relocates(slice blob: u8, out out: bool);
    fn tiff_orientation = drb_tiff_orientation(slice bytes: u8, val whole: u32, out out: u8, out found: bool);
    fn tiff_associated_alpha = drb_tiff_associated_alpha(slice bytes: u8, out out: bool);
    fn tiff_exif_resolution = drb_tiff_exif_resolution(slice blob: u8, edit out: f32, out found: bool);
    fn tiff_lens_identity = drb_tiff_lens_identity(slice blob: u8, edit numbers: f64, val context: u64);

    // `blood/tiff_encode.blood` and `blood/tiff_float.blood`.
    // `tiff` is a `codecs::tiff_written`'s, and what stands before it from `icc` on a `tiff_encode::Packets`.
    fn tiff_encode = drb_tiff_encode(
        slice size: u32, val kind: u32, val alpha: bool, val sample: u32, slice samples: u8, slice color_map: u16,
        slice icc: u8, slice exif: u8, slice xmp: u8, slice iptc: u8,
        slice paths: u8, slice resources: u8, slice dpi: f32, val present: u32, val tiff: u64, val refusal: u64);
    fn tiff_encode_spots = drb_tiff_encode_spots(
        slice size: u32, val held: usize, val colour: usize, val sample_bytes: usize, slice extras: u16,
        slice planes: usize, val strip_bytes: u64, val strips: u64,
        slice icc: u8, slice exif: u8, slice xmp: u8, slice iptc: u8,
        slice paths: u8, slice resources: u8, slice dpi: f32, val present: u32, val tiff: u64, val refusal: u64);
    fn tiff_encode_bilevel = drb_tiff_encode_bilevel(
        slice size: u32, slice packed: u8, slice icc: u8, slice exif: u8, slice xmp: u8,
        slice iptc: u8, slice paths: u8, slice resources: u8, slice dpi: f32, val present: u32, val tiff: u64, val refusal: u64);
    fn tiff_spot_samples = drb_tiff_spot_samples(
        slice samples: u8, val colour: usize, val alpha: bool, val count: usize, val sample_bytes: usize, edit out: u8);
    fn tiff_spot_plane = drb_tiff_spot_plane(
        slice plane: u16, val at: usize, val count: usize, val sample_bytes: usize, edit out: u8);
    fn float_tiff_encode = drb_float_tiff_encode(
        slice size: u32, val half: bool, val premultiplied: u32, slice samples: u8,
        slice icc: u8, slice exif: u8, slice xmp: u8, slice iptc: u8,
        slice paths: u8, slice resources: u8, slice dpi: f32, val present: u32, val tiff: u64, val refusal: u64);
    fn float_tiff_admitted = drb_float_tiff_admitted(slice bytes: u8, slice label: u8, val refusal: u64);
    fn float_tiff_plan = drb_float_tiff_plan(
        val count: u64, slice label: u8, edit out: FloatPlanRecord, val tiff: u64, val refusal: u64);
    fn float_tiff_fits = drb_float_tiff_fits(
        val scratch_bytes: u64, val limit: u64, slice label: u8, val refusal: u64);
    fn float_tiff_decoded = drb_float_tiff_decoded(
        slice size: u32, val held: usize, slice label: u8, val refusal: u64);
    fn float_tiff_encodes = drb_float_tiff_encodes(slice size: u32, val held: usize, val refusal: u64);
    fn halves_widened = drb_halves_widened(slice halves: u16, edit out: f32);
    fn halves_of = drb_halves_of(slice samples: f32, edit out: u16);

    // `blood/tiff_layers_order.blood`, `blood/tiff_layers_write.blood`, `blood/tiff_paths.blood` and `blood/tiff_spot.blood`.
    fn tiff_big_endian_blocks = drb_tiff_big_endian_blocks(
        slice file: u8, slice resources: u8, val depth: u32, edit entries: u8, edit info: usize, val tail: u64, val refusal: u64);
    fn tiff_little_endian_info = drb_tiff_little_endian_info(
        edit entries: u8, edit info: usize, val context: u64, val refusal: u64);
    fn tiff_turned32 = drb_tiff_turned32(slice samples: u8, edit out: u8);
    fn layered_spot_count = drb_layered_spot_count(val count: usize, val refusal: u64);
    fn layered_strip_plan = drb_layered_strip_plan(
        slice size: u32, val depth: u32, val color: u32, val held: usize, val whole: bool, slice spots: usize,
        edit out: usize, val refusal: u64);
    fn layered_strip_row = drb_layered_strip_row(
        slice row: u8, val pixel: usize, slice stored: u16, slice ends: usize, val width: usize, val wide: bool,
        edit out: u8, val refusal: u64);
    fn layered_tiff = drb_layered_tiff(
        slice file: LayeredTiffRecord, slice keys: [u8; 4], slice bodies: usize, out total: usize, slice fields: u64,
        val refusal: u64);
    fn tiff_holds_paths = drb_tiff_holds_paths(slice run: u8, out out: bool);
    fn tiff_without_paths = drb_tiff_without_paths(slice run: u8, edit out: u8, out length: usize, out found: bool);
    fn tiff_moves_canvas = drb_tiff_moves_canvas(val edit: u32, out out: bool);
    fn tiff_path_run = drb_tiff_path_run(
        slice ids: u16, slice names: u8, slice ends: usize, slice bodies: usize, val fields: u64);
    fn tiff_spot_records = drb_tiff_spot_records(
        slice bytes: u8, slice run: u8, val held: u32, edit layout: SpotLayoutRecord, out alpha: usize,
        out found: bool, val context: u64, val losses: u64, val unread: u64);
    fn tiff_spot_read_bytes = drb_tiff_spot_read_bytes(
        slice layout: SpotLayoutRecord, val count: u64, slice size: u32, out out: u64);
    fn tiff_spot_extras = drb_tiff_spot_extras(val count: usize, val transparency: bool, edit out: u16);
    fn tiff_spot_scratch = drb_tiff_spot_scratch(
        val count: u64, val units: u64, slice size: u32, val sample_bytes: u64, val colour_samples: u64,
        val strip_bytes: u64, out out: u64);
    fn tiff_keep_checked = drb_tiff_keep_checked(
        val form: u32, val mode: u32, val sample_bytes: u64, out kept: bool, val refusal: u64);
    fn tiff_spot_widened = drb_tiff_spot_widened(edit plane: u16);
    fn tiff_spot_bytes = drb_tiff_spot_bytes(slice plane: u16, edit out: u8);
    fn transparent16 = drb_transparent16(slice run: [u16; 4], out out: bool);
    fn transparent8 = drb_transparent8(slice run: [u8; 4], out out: bool);

    // `blood/gray_profile.blood` and `blood/gray_export.blood`.
    fn gray_foreign_profile = drb_gray_foreign_profile(slice name: u8, val cmyk: bool, val context: u64);
    fn gray_op_refusal = drb_gray_op_refusal(val op: u32, val mode: bool, val context: u64);
    fn gray_duotone_checked = drb_gray_duotone_checked(val op: u32, val from: u32, val refusal: u64);
    fn gray_depth_step = drb_gray_depth_step(val from: u32, val to: u32, out step: u32, val refusal: u64);
    fn gray_eight_terms = drb_gray_eight_terms(
        val pixels: u64, val planes: u64, val per_pixel: u64, out out: u64, out found: bool);
    fn gray_plan_bytes = drb_gray_plan_bytes(
        val stage: u64, val pixels: u64, val per_pixel: u64, val float_result: bool, val profile: u64, out out: u64);
    fn gray_neutral_run = drb_gray_neutral_run(slice run: [u16; 4], val eight_bits: bool, edit out: [u16; 4]);
    fn on_eight_grid = drb_on_eight_grid(slice run: u16, edit out: u16);
    fn gray_export_checked = drb_gray_export_checked(slice format: u8, val refusal: u64);
    fn gray_export_bytes = drb_gray_export_bytes(val pixels: u64, out out: u64);
    fn gray_samples8 = drb_gray_samples8(
        slice pixels: u8, val channels: usize, val alpha: bool, edit out: u8, val job: u64);
    fn gray_samples16 = drb_gray_samples16(slice run: u16, val alpha: bool, edit out: u16);

    // `blood/sha256.blood`, `blood/tile_pool_codec.blood` and `blood/tile_pool.blood`.
    fn sha256_new = drb_sha256_new(out hasher: Sha256);
    fn sha256_update = drb_sha256_update(out hasher: Sha256, slice data: u8);
    fn sha256_finish = drb_sha256_finish(out hasher: Sha256, edit out: u8);
    fn pool_key = drb_pool_key(
        val tag: u8, val width: u32, val height: u32, slice bytes: u8, edit out: u8);
    fn pool_put_le16 = drb_pool_put_le16(slice samples: u16, edit out: u8);
    fn pool_put_le32 = drb_pool_put_le32(slice samples: f32, edit out: u8);
    fn pool_from_le16 = drb_pool_from_le16(slice bytes: u8, edit out: u16);
    fn pool_from_le32 = drb_pool_from_le32(slice bytes: u8, edit out: f32);
    fn pool_shuffle = drb_pool_shuffle(slice bytes: u8, val element: usize, edit out: u8);
    fn pool_unshuffle = drb_pool_unshuffle(slice planes: u8, val element: usize, edit out: u8);
    fn pool_header = drb_pool_header(slice magic: u8, edit out: u8);
    fn pool_put_entry = drb_pool_put_entry(slice entry: EntryRecord, edit out: u8);
    fn pool_index_whole = drb_pool_index_whole(val length: u64, out out: u64);
    fn pool_read_entries = drb_pool_read_entries(
        slice bytes: u8, slice numbers: u32, slice lengths: u64, edit entries: EntryRecord);
    fn pool_has_room = drb_pool_has_room(val length: u64, val more: u64, out out: bool);
    fn pool_sparse = drb_pool_sparse(val length: u64, val used: i64, val sealed: u32, out out: bool);

    // `blood/gray_io.blood`, `blood/png_declared.blood`, `blood/png_rows8.blood`, `blood/png_rows8_read.blood` and
    // `blood/flat_png.blood`.
    fn png_chunk = drb_png_chunk(slice head: u8, val at: usize, out size: usize, out found: bool);
    fn png_head_end = drb_png_head_end(slice bytes: u8, out end: usize, out found: bool);
    fn png_head_step = drb_png_head_step(slice first: u8, val held: usize, out count: usize, out found: bool);
    fn gray_png_facts = drb_gray_png_facts(slice head: u8, edit out: usize, out found: bool);
    fn iccp_profile = drb_iccp_profile(slice data: u8, out profile: DrcBytes, out found: bool);
    fn jpeg_frame = drb_jpeg_frame(slice bytes: u8, edit out: u8, out found: bool);
    fn gray_tiff = drb_gray_tiff(val tiff: u64, out found: bool);
    fn gray_open_scratch = drb_gray_open_scratch(
        val width: u32, val height: u32, val encoded: u64, out out: u64, val refusal: u64);
    fn codes_widened = drb_codes_widened(slice codes: u8, edit out: u16);
    fn gray_row = drb_gray_row(
        slice samples: u16, val channels: usize, slice size: usize, val orientation: u8, val y: usize,
        edit row: [u16; 4]);
    fn png_declared = drb_png_declared(
        slice png: u8, val gray: bool, out gamma: f64, edit chromaticities: [f32; 2], out has: u32,
        val refusal: u64);
    fn png_profile = drb_png_profile(slice png: u8, val gray: bool, val context: u64);
    fn png_columns = drb_png_columns(
        slice chromaticities: [f32; 2], edit columns: [i32; 3], edit chad: i32, out found: bool);
    fn png_gamma_fixed = drb_png_gamma_fixed(val gamma: f64, out out: i32);
    fn png_adaptive_filter = drb_png_adaptive_filter(
        val bpp: usize, slice previous: u8, slice current: u8, edit output: u8, out kind: u8);
    fn png_head = drb_png_head(val width: u32, val height: u32, val channels: u8, edit out: u8);
    fn png_band_scratch = drb_png_band_scratch(val width: u32, val channels: u64, out out: u64);
    fn png_writer_form = drb_png_writer_form(
        val length: u64, val channels: u8, out out: u32, val context: u64, val job: u64);
    fn png_mend_flat = drb_png_mend_flat(
        val length: u64, out at: u64, out size: u32, val context: u64, val job: u64);
    // Of a plane's decode, `png` the handle a `codecs_png::Png` lends.
    fn png_same_header = drb_png_same_header(
        val png: u64, val width: u32, val height: u32, val channels: u8, val refusal: u64);
    fn png_next_row = drb_png_next_row(val png: u64, edit row: u8, val refusal: u64);
    fn png_no_more = drb_png_no_more(val png: u64, val refusal: u64);
    fn png_stored_open = drb_png_stored_open(
        val length: u64, val width: u32, val height: u32, val channels: u8, out from: StoredAt,
        val context: u64, val refusal: u64);
    fn png_stored_run = drb_png_stored_run(out from: StoredAt, edit out: u8, val context: u64);
    fn png_around = drb_png_around(slice probe: u8, edit out: usize, out found: bool);

    // `blood/precision_png.blood`, `blood/precision_png_rows.blood`, `blood/precision_codec.blood`, `blood/gray16_import.blood`,
    // `blood/precision_clipboard_codec.blood`, and what they share: `blood/precision_image.blood`,
    // `blood/pixel_orientation.blood` and `blood/float_document.blood`'s tone map.
    fn pixel_count = drb_pixel_count(val width: u32, val height: u32, out count: usize, val refusal: u64);
    fn orientation_dimensions = drb_orientation_dimensions(
        val w: usize, val h: usize, val orientation: u8, edit out: usize);
    fn orientation_source = drb_orientation_source(
        val x: usize, val y: usize, val w: usize, val h: usize, val orientation: u8, edit out: usize);
    fn tone_map = drb_tone_map(val code: u32, val white: f32, val refusal: u64);
    fn png16_header = drb_png16_header(slice bytes: u8, val native: bool, edit out: u32, val refusal: u64);
    fn png16_contract = drb_png16_contract(slice bytes: u8, val form: u32, val refusal: u64);
    fn native_png_pixels_only = drb_native_png_pixels_only(
        val length: u64, val context: u64, val job: u64, val refusal: u64);
    fn native_png_bound = drb_native_png_bound(val width: u32, val height: u32, out out: u64, val refusal: u64);
    fn stored_zlib_bytes = drb_stored_zlib_bytes(val raw: u64, out out: u64);
    fn native_png_scratch = drb_native_png_scratch(
        val width: u32, val height: u32, edit out: u64, val refusal: u64);
    fn native_png_admitted = drb_native_png_admitted(
        val width: u32, val height: u32, val position: u64, val bound: u64, out length: u64,
        val refusal: u64);
    fn native_png_head = drb_native_png_head(val width: u32, val height: u32, val length: u64, edit out: u8);
    fn native_png_row = drb_native_png_row(slice run: [u16; 4], edit out: u8, val from: usize, val job: u64);
    fn native_png_same_header = drb_native_png_same_header(
        val png: u64, val width: u32, val height: u32, val refusal: u64);
    fn native_png_next_row = drb_native_png_next_row(
        val png: u64, edit line: u8, edit row: [u16; 4], val from: usize, val job: u64, val refusal: u64);
    fn native_png_no_more = drb_native_png_no_more(val png: u64, val refusal: u64);
    fn idat_final = drb_idat_final(val held: usize, val at_end: bool, out count: usize);
    fn idat_place = drb_idat_place(
        val base: u64, val end: u64, val start: u64, val by: i64, out at: u64, out found: bool);
    fn precision_input = drb_precision_input(val length: u64, slice label: u8, val refusal: u64);
    fn precision_channels = drb_precision_channels(val channels: u32, slice label: u8, val refusal: u64);
    fn precision_tiff = drb_precision_tiff(
        val channels: u32, slice label: u8, out associated: bool, val tiff: u64, val context: u64,
        val refusal: u64);
    fn precision_plan = drb_precision_plan(
        val width: u32, val height: u32, val orientation: u8, edit out: u32, out scratch: u64);
    fn precision_decode_fixed = drb_precision_decode_fixed(out out: u64);
    fn precision_samples = drb_precision_samples(slice bytes: u8, edit out: u16, val job: u64);
    fn precision_flat = drb_precision_flat(slice pixels: [u16; 4], edit out: u16, val from: usize, val job: u64);
    fn precision_whole = drb_precision_whole(
        val held: usize, slice size: usize, val channels: usize, val refusal: u64);
    fn precision_upright = drb_precision_upright(
        slice samples: u16, slice size: usize, val channels: usize, val orientation: u8, edit out: [u16; 4],
        val job: u64);
    fn precision_encode_scratch = drb_precision_encode_scratch(
        val width: u32, val height: u32, out out: u64, val refusal: u64);
    fn precision_packets = drb_precision_packets(
        slice lengths: usize, slice label: u8, out total: u64, val refusal: u64);
    fn precision_bytes = drb_precision_bytes(slice run: [u16; 4], edit out: u8, val from: usize, val job: u64);
    /// `doctored.native_magic`.
    fn native_magic = drb_native_magic(slice head: u8, out native: bool);
    fn source_id = drb_source_id(slice id: u8, out valid: bool);
    fn source_link = drb_source_link(slice path: u8, slice sha256: u8, val refusal: u64);
    fn source_bounds = drb_source_bounds(
        val width: u32, val height: u32, slice matrix: f64, edit place: i32, edit size: u32, val refusal: u64);
    fn source_compose = drb_source_compose(
        slice after: f64, slice before: f64, edit out: f64, out projective: bool, val refusal: u64);
    fn corner_box = drb_corner_box(slice corners: [f64; 2], edit edges: f64, out found: bool);
    fn corner_bounds = drb_corner_bounds(
        slice corners: [f64; 2], edit place: i32, edit size: u32, out found: bool);
    fn project_corners = drb_project_corners(
        slice size: u32, slice offset: i32, slice forward: f64, edit out: [f64; 2], out found: bool);
    /// `doctored.drdc`: the byte native file as it is laid out. `fields` takes a layout and `refusal` a refusal, for
    /// `native_stream::put_fields`, here and in the tables below.
    fn drdc_head = drb_drdc_head(
        slice carried: u32, val version: u32, slice size: u32, val layers: usize, slice light: f32,
        val fields: u64);
    fn drdc_layer_start = drb_drdc_layer_start(slice layer: LayerRecord, slice name: u8, val fields: u64);
    fn drdc_layer_mask = drb_drdc_layer_mask(slice layer: LayerRecord, val fields: u64, val refusal: u64);
    fn drdc_layer_meta = drb_drdc_layer_meta(val length: usize, val fields: u64, val refusal: u64);
    fn drdc_layer_style = drb_drdc_layer_style(
        slice layer: LayerRecord, val length: usize, val fields: u64, val refusal: u64);
    fn drdc_layer_end = drb_drdc_layer_end(slice layer: LayerRecord, val fields: u64);
    fn drdc_channel_list = drb_drdc_channel_list(
        val count: usize, slice canvas: u32, val fields: u64, val refusal: u64);
    fn drdc_channel_start = drb_drdc_channel_start(
        slice name: u8, slice color: u8, val opacity: f32, val selected: bool, slice plane: u32,
        slice canvas: u32, val fields: u64, val refusal: u64);
    fn drdc_tail = drb_drdc_tail(slice ppi: f32, val fields: u64);
    fn drdc_packet = drb_drdc_packet(val which: usize, val length: usize, val fields: u64, val refusal: u64);
    fn drdc_guides = drb_drdc_guides(
        slice origin: f64, slice orientations: u8, slice positions: f64, slice canvas: u32,
        val fields: u64, val refusal: u64);
    fn drdc_group_pixels = drb_drdc_group_pixels(
        slice layers: LayerRecord, val width: u32, val height: u32, out out: u64);
    fn drdc_save_plan = drb_drdc_save_plan(
        slice layers: LayerSize, slice channels: usize, slice packets: usize, slice masters: Master,
        slice counts: PlanCounts, edit out: u64, val refusal: u64);
    fn byte_png_bound = drb_byte_png_bound(
        val width: u32, val height: u32, val channels: u32, out out: u64, val refusal: u64);
    fn drdc_reopen_plan = drb_drdc_reopen_plan(
        val total: u64, slice absent: u64, slice written: u64, slice adopted: u64, slice widths: u32,
        slice channels: u32, slice assets: Master, slice bounds: u64, edit out: u64, val refusal: u64);
    /// `doctored.drdc_read`: the same file as it is read, a record at a time, through a `native_stream::NativeReads`.
    fn drdc_read_head = drb_drdc_read_head(
        val context: u64, edit cursor: u64, val last: u32, edit header: u32, edit light: f32, val words: u64,
        val refusal: u64);
    fn drdc_read_layer_start = drb_drdc_read_layer_start(
        val context: u64, edit cursor: u64, edit layer: LayerRecord, edit held: usize, val refusal: u64);
    fn drdc_read_layer_rest = drb_drdc_read_layer_rest(
        val context: u64, edit cursor: u64, val version: u32, slice canvas: u32, slice pixels: u32,
        edit totals: u64, edit layer: LayerRecord, edit held: usize, val refusal: u64);
    fn drdc_read_channel_list = drb_drdc_read_channel_list(
        val context: u64, edit cursor: u64, slice canvas: u32, out count: u32, val refusal: u64);
    fn drdc_read_channel = drb_drdc_read_channel(
        val context: u64, edit cursor: u64, edit color: u8, out opacity: f32, out selected: bool,
        edit held: usize, val refusal: u64);
    fn drdc_channel_plane = drb_drdc_channel_plane(slice plane: u32, slice canvas: u32, val refusal: u64);
    fn drdc_read_tail = drb_drdc_read_tail(
        val context: u64, edit cursor: u64, edit ppi: f32, edit packets: usize, val refusal: u64);
    fn drdc_read_guides = drb_drdc_read_guides(
        val context: u64, edit cursor: u64, slice canvas: u32, edit origin: f64, val list: u64,
        val refusal: u64);
    fn drdc_mask_pixels = drb_drdc_mask_pixels(val masks: u64, slice parts: [u32; 2], val refusal: u64);
    fn drdc_warp_capacity = drb_drdc_warp_capacity(
        val originals: u64, slice totals: u64, slice canvas: u32, val planes: usize, slice masters: Master,
        val refusal: u64);
    /// `doctored.native_words`: what a conditional word claims, and what may follow the last table.
    fn native_claim = drb_native_claim(val word: u32, val form: u32, val refusal: u64);
    fn native_ended = drb_native_ended(slice words: u32, val word: u32, val remaining: usize, val refusal: u64);
    /// What the reader and the editor both ask of a stack, a mask and a warp (`doctored.doc_group`, `doc_mask` and `warp`).
    fn group_structure = drb_group_structure(slice entries: u32, out valid: bool);
    fn group_units = drb_group_units(
        val stack: u64, val from: usize, val to: usize, val depth: u32, edit out: StackUnit, out count: usize);
    fn group_subtree = drb_group_subtree(val stack: u64, val idx: usize, out start: usize);
    fn group_parent = drb_group_parent(val stack: u64, val n: usize, val idx: usize, out group: usize);
    fn group_level = drb_group_level(val stack: u64, val n: usize, val idx: usize, out from: usize, out to: usize);
    fn group_roots = drb_group_roots(val stack: u64, val n: usize, slice idx: usize, edit roots: usize, out count: usize);
    fn mask_sigma = drb_mask_sigma(val feather: f32, out out: f32);
    fn mask_padded = drb_mask_padded(
        val feather: f32, val width: u32, val height: u32, edit out: u32, out found: bool);
    fn mask_valid = drb_mask_valid(
        val density: f32, val feather: f32, val outside: u32, val width: u32, val height: u32, out out: bool);
    fn warp_validate = drb_warp_validate(slice lattice: u32, slice displacements: [f64; 2], val refusal: u64);
    fn warp_validate_for = drb_warp_validate_for(
        slice lattice: u32, slice displacements: [f64; 2], slice size: u32, val refusal: u64);
    fn warp_identity = drb_warp_identity(slice displacements: [f64; 2], out out: bool);
    fn warp_faults = drb_warp_faults(
        slice lattice: u32, slice displacements: [f64; 2], slice size: u32, val faults: u64);
    fn warp_node_range = drb_warp_node_range(
        slice lattice: u32, edit trial: [f64; 2], slice sizes: [u32; 2], val node: usize,
        val component: usize, edit out: f64, out found: bool);
    fn warp_points = drb_warp_points(
        slice lattice: u32, slice displacements: [f64; 2], slice at: i32, slice size: u32,
        edit out: [f64; 2]);
    fn warp_bounds = drb_warp_bounds(
        slice lattice: u32, slice displacements: [f64; 2], edit at: i32, edit size: u32, val refusal: u64);
    fn guide_position = drb_guide_position(val position: f64, val extent: f64, out out: f64, out kept: bool);
    fn guides_edited = drb_guides_edited(
        slice list: GuideRecord, slice edit: GuideEdit, val width: u32, val height: u32, edit out: GuideRecord,
        out count: usize, out room: usize);
    fn guides_normalized = drb_guides_normalized(edit list: GuideRecord, out count: usize);
    fn ruler_origin_set = drb_ruler_origin_set(
        edit origin: f64, val x: f64, val y: f64, val width: u32, val height: u32, out moved: bool);
    fn guide_clamp = drb_guide_clamp(val v: f64, val extent: f64, out out: f64);
    fn ruler_origin = drb_ruler_origin(val v: f64, val extent: f64, out out: f64);
    /// The native file's small tables, each by its module's name: its size, its layout and its reading through a
    /// `native_stream::NativeReads`.
    fn evaluation_size = drb_evaluation_size(val present: bool, out out: u64);
    fn evaluation_encode = drb_evaluation_encode(val fields: u64);
    fn evaluation_parse = drb_evaluation_parse(val context: u64, edit cursor: u64, val refusal: u64);
    fn mask_outside_size = drb_mask_outside_size(val count: usize, out out: u64);
    fn mask_outside_encode = drb_mask_outside_encode(slice indices: usize, val fields: u64);
    fn mask_outside_parse = drb_mask_outside_parse(
        val context: u64, edit cursor: u64, val records: usize, val job: u64, val entries: u64,
        val refusal: u64);
    fn label_size = drb_label_size(val count: usize, out out: u64);
    fn label_encode = drb_label_encode(slice entries: [usize; 2], val fields: u64);
    fn label_parse = drb_label_parse(
        val context: u64, edit cursor: u64, val records: usize, val job: u64, val entries: u64,
        val refusal: u64);
    fn identity_size = drb_identity_size(val count: usize, out out: u64);
    fn identity_encode = drb_identity_encode(slice ids: u64, val fields: u64, val refusal: u64);
    fn identity_parse = drb_identity_parse(
        val context: u64, edit cursor: u64, val expected: usize, val job: u64, val entries: u64,
        val refusal: u64);
    fn background_size = drb_background_size(val present: bool, out out: u64);
    fn background_encode = drb_background_encode(val index: usize, val role: u32, val fields: u64);
    fn background_parse = drb_background_parse(
        val context: u64, edit cursor: u64, val records: usize, out index: usize, out role: u32,
        val refusal: u64);
    fn reference_size = drb_reference_size(val count: usize, out out: u64);
    fn reference_encode = drb_reference_encode(slice indices: usize, slice points: [i32; 2], val fields: u64);
    fn reference_parse = drb_reference_parse(
        val context: u64, edit cursor: u64, val records: usize, val job: u64, val entries: u64,
        val refusal: u64);
    fn spot_channel_size = drb_spot_channel_size(val count: usize, out out: u64);
    fn spot_channel_encode = drb_spot_channel_encode(
        slice indices: usize, slice labs: [f64; 3], slice solidities: u8, val fields: u64);
    fn spot_channel_parse = drb_spot_channel_parse(
        val context: u64, edit cursor: u64, val channels: usize, val job: u64, val entries: u64,
        val refusal: u64);
    fn sampler_size = drb_sampler_size(val count: usize, out out: u64);
    fn sampler_encode = drb_sampler_encode(slice samplers: [u32; 3], val table: u64, val refusal: u64);
    fn sampler_parse = drb_sampler_parse(
        val context: u64, edit cursor: u64, val w: u32, val h: u32, val entries: u64, val refusal: u64);
    fn source_refusal_size = drb_source_refusal_size(val count: usize, val bytes: usize, out out: u64);
    fn source_refusal_head = drb_source_refusal_head(val count: usize, val fields: u64);
    fn source_refusal_entry = drb_source_refusal_entry(
        val index: usize, val least: usize, slice text: u8, val fields: u64, val refusal: u64);
    fn source_refusal_parse = drb_source_refusal_parse(
        val context: u64, edit cursor: u64, val assets: usize, val entries: u64, val refusal: u64);
    fn profile_refusal = drb_profile_refusal(slice text: u8, val refusal: u64);
    fn source_map_size = drb_source_map_size(val count: usize, out out: u64);
    fn source_map_encode = drb_source_map_encode(
        slice indices: usize, slice matrices: [f64; 9], val table: u64, val refusal: u64);
    fn source_map_parse = drb_source_map_parse(
        val context: u64, edit cursor: u64, slice bindings: SourceBound, val records: usize, val maps: u64,
        val refusal: u64);
    fn raw_locals_claim = drb_raw_locals_claim(
        val resource_bytes: u64, val most_resources: usize, out claimed: bool);
    /// The typed file's own tables, the same way; those whose entries hold a JSON are written and read an entry at a time.
    fn clip_encode = drb_clip_encode(slice indices: usize, val fields: u64);
    fn clip_parse = drb_clip_parse(
        val context: u64, edit cursor: u64, val records: usize, val job: u64, val entries: u64,
        val refusal: u64);
    fn group_open_encode = drb_group_open_encode(slice indices: usize, val fields: u64, val refusal: u64);
    fn group_open_parse = drb_group_open_parse(
        val context: u64, edit cursor: u64, val records: usize, val job: u64, val entries: u64,
        val refusal: u64);
    fn lock_encode = drb_lock_encode(slice entries: [u32; 2], val fields: u64, val refusal: u64);
    fn lock_parse = drb_lock_parse(
        val context: u64, edit cursor: u64, val records: usize, val job: u64, val entries: u64,
        val refusal: u64);
    fn light_encode = drb_light_encode(slice light: f32, val fields: u64);
    fn light_parse = drb_light_parse(val context: u64, edit cursor: u64, edit light: f32, val refusal: u64);
    fn typed_guide_encode = drb_typed_guide_encode(
        slice origin: f64, slice orientations: u8, slice positions: f64, val fields: u64, val refusal: u64);
    fn typed_guide_parse = drb_typed_guide_parse(
        val context: u64, edit cursor: u64, slice canvas: u32, edit origin: f64, val job: u64, val list: u64,
        val refusal: u64);
    fn layer_blend_version = drb_layer_blend_version(slice records: Blended, out out: u32, out count: usize);
    fn layer_blend_head = drb_layer_blend_head(
        val version: u32, val count: usize, val fields: u64, val refusal: u64);
    fn layer_blend_entry = drb_layer_blend_entry(val index: usize, val mode: u32, val fields: u64);
    fn layer_blend_parse = drb_layer_blend_parse(
        val context: u64, edit cursor: u64, val records: usize, val version: u32, val job: u64,
        val entries: u64, val refusal: u64);
    fn layer_blend_if_head = drb_layer_blend_if_head(val multichannel: bool, val count: usize, val fields: u64);
    fn layer_blend_if_entry = drb_layer_blend_if_entry(
        val index: usize, slice ranges: BlendIfRange, val multichannel: bool, val fields: u64,
        val refusal: u64);
    fn layer_blend_if_parse = drb_layer_blend_if_parse(
        val context: u64, edit cursor: u64, val records: usize, val multichannel: bool, val job: u64,
        val entries: u64, val refusal: u64);
    fn layer_style_head = drb_layer_style_head(val count: usize, val fields: u64);
    fn layer_style_entry = drb_layer_style_entry(
        val index: usize, val length: usize, val samples: bool, val fields: u64, val refusal: u64);
    fn layer_style_open = drb_layer_style_open(
        val context: u64, edit cursor: u64, val records: usize, out count: usize, val refusal: u64);
    fn layer_style_read = drb_layer_style_read(
        val context: u64, edit cursor: u64, val least: usize, val records: usize, val samples: bool,
        out index: usize, out place: usize, val refusal: u64);
    fn layer_style_length = drb_layer_style_length(val length: usize, val samples: bool, val refusal: u64);
    fn channel_metadata_head = drb_channel_metadata_head(val count: usize, val fields: u64);
    fn channel_metadata_entry = drb_channel_metadata_entry(
        slice color: u8, val opacity: f32, val selected: bool, val provenance: usize, val fields: u64);
    fn channel_opacity_valid = drb_channel_opacity_valid(val opacity: f32, val refusal: u64);
    fn channel_metadata_open = drb_channel_metadata_open(
        val context: u64, edit cursor: u64, val count: usize, val refusal: u64);
    fn channel_metadata_read = drb_channel_metadata_read(
        val context: u64, edit cursor: u64, edit color: u8, out opacity: f32, out selected: bool,
        out place: usize, val refusal: u64);
    fn artwork_table_head = drb_artwork_table_head(val count: usize, val fields: u64);
    fn artwork_table_entry = drb_artwork_table_entry(val index: usize, val length: usize, val fields: u64);
    fn artwork_table_open = drb_artwork_table_open(
        val context: u64, edit cursor: u64, val records: usize, out count: usize, val refusal: u64);
    fn artwork_table_read = drb_artwork_table_read(
        val context: u64, edit cursor: u64, val least: usize, val records: usize, val cap: usize,
        out index: usize, out place: usize, val refusal: u64);
    /// Its documents' modes: each one's table, and what its body must be (`doctored.native_modes`).
    fn cmyk_version = drb_cmyk_version(val needs_of: u32, out out: u32);
    fn cmyk_table_encode = drb_cmyk_table_encode(val depth: u32, val length: usize, val fields: u64);
    fn cmyk_table_parse = drb_cmyk_table_parse(
        val context: u64, edit cursor: u64, out depth: u32, out place: usize, val refusal: u64);
    fn gray_table_encode = drb_gray_table_encode(val depth: u32, val length: usize, val fields: u64);
    fn gray_table_parse = drb_gray_table_parse(
        val context: u64, edit cursor: u64, out depth: u32, out place: usize, val refusal: u64);
    fn lab_table_encode = drb_lab_table_encode(val depth: u32, val fields: u64);
    fn lab_table_parse = drb_lab_table_parse(val context: u64, edit cursor: u64, out depth: u32, val refusal: u64);
    fn duotone_table_encode = drb_duotone_table_encode(
        slice names: usize, slice labs: [f64; 3], slice curves: [f64; 13], slice set: [u8; 13],
        slice overprints: [f64; 3], slice authored: u8, val fields: u64);
    fn duotone_table_parse = drb_duotone_table_parse(
        val context: u64, edit cursor: u64, val list: u64, val refusal: u64);
    fn indexed_table_encode = drb_indexed_table_encode(
        val colors: usize, val transparent: i32, val width: u32, val height: u32, val fields: u64);
    fn indexed_table_parse = drb_indexed_table_parse(
        val context: u64, edit cursor: u64, out transparent: i32, edit size: u32, edit places: usize,
        val refusal: u64);
    fn bitmap_table_encode = drb_bitmap_table_encode(val width: u32, val height: u32, val fields: u64);
    fn bitmap_table_parse = drb_bitmap_table_parse(
        val context: u64, edit cursor: u64, edit size: u32, out place: usize, val refusal: u64);
    fn float_table_encode = drb_float_table_encode(val operator: u32, val white: f32, val fields: u64);
    fn float_table_parse = drb_float_table_parse(
        val context: u64, edit cursor: u64, out operator: u32, out white: f32, val refusal: u64);
    fn native_mode_check = drb_native_mode_check(val word: u32, val failed: u32, val refusal: u64);
    /// `doctored.precision_native_write`: the typed file as it is laid out.
    fn typed_words = drb_typed_words(slice carried: u32, val part: usize, val fields: u64);
    fn typed_body_head = drb_typed_body_head(
        val sources: u32, val described: bool, val storage: u32, slice numbers: u32, val profile: usize,
        slice ppi: f32, slice packets: usize, val fields: u64);
    fn typed_record_start = drb_typed_record_start(slice record: TypedRecord, val name: usize, val fields: u64);
    fn typed_record_content = drb_typed_record_content(slice record: TypedRecord, val fields: u64);
    fn typed_channel_start = drb_typed_channel_start(val name: usize, slice size: u32, val fields: u64);
    fn typed_source_prefix = drb_typed_source_prefix(val sources: u32, val described: bool, val fields: u64);
    fn typed_pooled = drb_typed_pooled(val sources: u32, out pooled: bool);
    /// `doctored.precision_native_read`: the same file as it is read, through a `native_stream::NativeReads`.
    fn typed_read_head = drb_typed_read_head(
        val context: u64, edit cursor: u64, edit header: u32, edit ppi: f32, edit held: usize, val words: u64,
        val refusal: u64);
    fn typed_read_records = drb_typed_read_records(
        val context: u64, edit cursor: u64, slice header: u32, slice words: u32, edit plan: TypedPlan,
        edit out: TypedPending, edit order: usize, val job: u64, val refusal: u64);
    fn typed_read_channels = drb_typed_read_channels(
        val context: u64, edit cursor: u64, slice header: u32, edit plan: TypedPlan, edit after: u32, val job: u64,
        val list: u64, val refusal: u64);
    /// `doctored.precision_native_attach`: what its tables say of its records, and what its words claim of them.
    fn typed_attach = drb_typed_attach(
        val which: u32, slice indices: usize, slice values: [u32; 2], val form: u32, slice canvas: u32,
        edit nodes: TypedPending, val refusal: u64);
    fn typed_described = drb_typed_described(
        slice nodes: TypedPending, slice indices: usize, slice bound: usize, slice words: u32, val refusal: u64);
    fn typed_structured = drb_typed_structured(
        slice nodes: TypedPending, slice words: u32, val channels: usize, val refusal: u64);
    fn typed_claim = drb_typed_claim(val which: u32, slice words: u32, val carries: bool, val refusal: u64);
    fn typed_warp_capacity = drb_typed_warp_capacity(val originals: u64, edit plan: TypedPlan, val refusal: u64);
    fn typed_mask_parts = drb_typed_mask_parts(slice parts: [u32; 2], edit plan: TypedPlan, val refusal: u64);
    fn typed_sources = drb_typed_sources(
        slice nodes: TypedPending, slice places: [usize; 2], slice numbers: f64, slice ends: usize,
        slice masters: Master, slice scratch: u64, edit plan: TypedPlan, val refusal: u64);
    fn typed_finished = drb_typed_finished(
        slice plan: TypedPlan, val declared: usize, val remaining: usize, val refusal: u64);
    fn typed_retained = drb_typed_retained(
        slice plan: TypedPlan, val profile: usize, slice packets: usize, slice descriptions: usize,
        slice provenances: usize, slice held: u64, out out: u64);
    /// `doctored.precision_native` and `precision_native_plan`: what its planes are counted against, and its capacity plan.
    fn typed_capacity = drb_typed_capacity(
        val kind: u32, val width: u32, val height: u32, out total: u64, out count: u64, val refusal: u64);
    fn typed_counts_fit = drb_typed_counts_fit(
        slice canvas: u32, val rasters: usize, val masks: usize, val channels: usize, val refusal: u64);
    fn typed_header = drb_typed_header(
        slice counts: TypedCounts, slice nodes: TypedNode, slice names: usize, slice provenances: usize,
        slice packets: usize, slice styles: usize, slice descriptions: usize, slice inks: usize,
        val masks: usize, val channels: usize, out out: u64, val refusal: u64);
    fn typed_addition = drb_typed_addition(val records: usize, val name: usize, out out: u64, val refusal: u64);
    fn typed_flattened = drb_typed_flattened(
        val profile: usize, slice packets: usize, out out: u64, val refusal: u64);
    fn typed_plan = drb_typed_plan(
        slice canvas: u32, slice rasters: [u32; 2], slice originals: Master, slice masks: [u32; 2],
        val channels: usize, slice beside: u64, val storage: u32, slice limits: u64, edit out: u64,
        val refusal: u64);
    fn typed_reopen_scratch = drb_typed_reopen_scratch(
        slice held: u64, val storage: u32, val pixels: u64, out out: u64, val refusal: u64);
    /// The larger tables, by module too: their sizes and framing as they are written, and their reading.
    fn comps_size = drb_comps_size(val payload: u64, out out: u64);
    fn comps_encode = drb_comps_encode(val length: usize, val fields: u64, val refusal: u64);
    fn comps_open = drb_comps_open(
        val context: u64, edit cursor: u64, out schema: u32, out place: usize, val refusal: u64);
    fn comps_form = drb_comps_form(
        val schema: u32, val inner: u32, val identities: bool, val comps: usize, val refusal: u64);
    fn comps_check = drb_comps_check(
        slice name: u8, slice names: u8, slice ends: usize, val comment: usize, val captures: bool,
        val schema: u32, val records: usize, slice entries: CompEntry, out highest: u64, val refusal: u64);
    fn variation_caps = drb_variation_caps(slice png_lengths: u64, val refusal: u64);
    fn variation_document = drb_variation_document(val total: u64, val refusal: u64);
    fn generated_size = drb_generated_size(val entries: usize, slice pictures: Picture, out out: u64);
    fn generated_check = drb_generated_check(
        slice pictures: Picture, val selected: usize, out total: u64, val refusal: u64);
    fn generated_head = drb_generated_head(val entries: usize, val fields: u64);
    fn generated_entry = drb_generated_entry(
        slice words: u32, val ink: bool, val selected: usize, slice pictures: Picture, val fields: u64);
    fn generated_open = drb_generated_open(
        val context: u64, edit cursor: u64, val layers: usize, out count: u32, val refusal: u64);
    fn generated_read_entry = drb_generated_read_entry(
        val context: u64, edit cursor: u64, slice seen: u32, edit entry: VariationEntry, val refusal: u64);
    fn generated_check_entry = drb_generated_check_entry(
        slice entry: VariationEntry, slice offered: Offered, val ink: bool, val refusal: u64);
    fn generated_read_tag = drb_generated_read_tag(
        val context: u64, edit cursor: u64, edit size: u32, out place: usize, val refusal: u64);
    fn generated_read_png = drb_generated_read_png(
        val context: u64, edit cursor: u64, slice size: u32, out place: usize, val refusal: u64);
    fn generated_check_pictures = drb_generated_check_pictures(
        slice lengths: u64, out total: u64, val refusal: u64);
    fn path_open = drb_path_open(val context: u64, edit cursor: u64, out place: usize, val refusal: u64);
    fn path_planes = drb_path_planes(
        val context: u64, edit cursor: u64, slice named: usize, val sample_bytes: usize, val list: u64,
        val refusal: u64);
    fn path_sizes = drb_path_sizes(
        slice outline: Outline, slice planes: [u32; 2], val sample_bytes: u64, edit out: u64);
    fn path_head = drb_path_head(
        val length: usize, slice planes: [u32; 2], val sample_bytes: u64, out size: u64, val fields: u64,
        val refusal: u64);
    fn path_plane = drb_path_plane(
        slice size: u32, val sample_bytes: u64, val held: u64, val held_sample: u64, val fields: u64,
        val refusal: u64);
    fn path_plane_fits = drb_path_plane_fits(val width: u32, val height: u32, out fits: bool);
    fn warp_open = drb_warp_open(
        val context: u64, edit cursor: u64, val declared: usize, out count: u32, val refusal: u64);
    fn warp_read_entry = drb_warp_read_entry(
        val context: u64, edit cursor: u64, val least: usize, val sample_bytes: u64, val cap: u64,
        slice fallbacks: FallbackRecord, out total: u64, val entry: u64, val refusal: u64);
    fn warp_capacity = drb_warp_capacity(
        slice entries: EntrySize, val sample_bytes: u64, edit out: u64, val refusal: u64);
    fn warp_head = drb_warp_head(val count: usize, val fields: u64);
    fn warp_field = drb_warp_field(
        val layer: usize, val form: u32, val outside: u8, slice lattice: u32, slice displacements: [f64; 2],
        val fields: u64);
    fn warp_plane = drb_warp_plane(slice offset: i32, slice size: u32, val bytes: u64, val fields: u64);
    /// `doctored.native_sources`: the tables of retained sources, read through a `native_stream::NativeReads`.
    fn native_sources_parse = drb_native_sources_parse(
        val context: u64, edit cursor: u64, val records: usize, val version: u32, val form: u32,
        val assets: u64, val bindings: u64, val payloads: u64, val references: u64, val refusal: u64);
    fn native_contents_skip = drb_native_contents_skip(
        val context: u64, edit cursor: u64, val asset_count: usize, val form: u32, val assets: u64,
        out float: bool, val refusal: u64);
    fn native_stack_skip = drb_native_stack_skip(
        val context: u64, edit cursor: u64, val records: usize, val refusal: u64);
    fn native_profile_capacity = drb_native_profile_capacity(val bytes: usize, out total: u64, val refusal: u64);
    /// The records of the same tables, laid out: each hands its fields to a `Lists`, for `native_stream::put_fields`.
    fn native_sources_head = drb_native_sources_head(val assets: usize, val form: u32, val fields: u64);
    fn native_asset_header = drb_native_asset_header(
        slice lengths: usize, slice size: u32, val depth: u32, val advanced: bool, val fields: u64);
    fn native_count = drb_native_count(val count: usize, val fields: u64);
    fn native_binding = drb_native_binding(
        val layer: usize, val asset: usize, val filter: u32, slice matrix: f64, val path: usize,
        val advanced: bool, val fields: u64);
    fn native_raw_capacity = drb_native_raw_capacity(val length: u64, out total: u64, val refusal: u64);
    fn native_raw_record = drb_native_raw_record(val payload: usize, val descriptor: usize, val fields: u64);
    fn native_raw_payloads = drb_native_raw_payloads(slice lengths: usize, val fields: u64);
    fn native_resource_capacity = drb_native_resource_capacity(
        val length: u64, out total: u64, val refusal: u64);
    fn native_attachments_head = drb_native_attachments_head(val assets: usize, val fields: u64);
    fn native_attachment_record = drb_native_attachment_record(
        val length: usize, slice references: usize, val fields: u64);
    fn native_pool = drb_native_pool(slice lengths: usize, val fields: u64);
    /// `doctored.native_sources_assets`: what the sources are counted as.
    fn native_byte_source = drb_native_byte_source(
        val picture: u64, slice master: Master, val decoder: u64, val refusal: u64);
    fn native_plane_capacity = drb_native_plane_capacity(
        slice master: Master, out total: u64, val cap: u64, val decoder: u64, val refusal: u64);
    fn native_single_image = drb_native_single_image(slice master: Master, val decoder: u64, val refusal: u64);
    fn native_source_bound = drb_native_source_bound(slice master: Master, out out: u64, val refusal: u64);
    fn native_source_scratch = drb_native_source_scratch(
        val width: u32, val height: u32, out out: u64, val refusal: u64);
    fn native_sources_version = drb_native_sources_version(val form: u32, out out: u32);
    fn native_sources_pixels = drb_native_sources_pixels(slice masters: Master, edit out: u64);
    fn native_sources_preflight = drb_native_sources_preflight(
        slice masters: Master, val fallback_pixels: u64, val decoder: u64, out out: u64, val refusal: u64);
    fn native_fallback_bytes = drb_native_fallback_bytes(val pixels: u64, out out: u64, val refusal: u64);
    fn native_sources_size = drb_native_sources_size(
        val form: u32, slice names: [usize; 3], slice links: usize, slice records: [usize; 3],
        slice payloads: u64, edit out: u64);
    fn native_sources_retained = drb_native_sources_retained(
        slice names: [usize; 4], slice links: usize, slice descriptors: usize, slice payloads: usize,
        out out: u64);
    fn native_binding_check = drb_native_binding_check(
        slice source: Master, slice matrix: f64, slice place: i32, slice size: u32, val refusal: u64);
    /// `doctored.drdc_capacity`: the native formats' caps.
    fn native_canvas_size = drb_native_canvas_size(val width: u32, val height: u32, val refusal: u64);
    fn native_layer_count = drb_native_layer_count(val count: usize, val refusal: u64);
    fn native_layer_pixels = drb_native_layer_pixels(val pixels: u64, val refusal: u64);
    fn native_mask_dimensions = drb_native_mask_dimensions(val width: u32, val height: u32, val refusal: u64);
    fn native_mask_pixels = drb_native_mask_pixels(val pixels: u64, val refusal: u64);
    fn native_group_pixels = drb_native_group_pixels(val pixels: u64, val refusal: u64);
    fn native_channel_count = drb_native_channel_count(
        val count: usize, val width: u32, val height: u32, val refusal: u64);
    fn native_decoded_bytes = drb_native_decoded_bytes(val bytes: u64, val decoder: u64, val refusal: u64);
    fn native_warp_decoded = drb_native_warp_decoded(slice parts: u64, val refusal: u64);
    fn native_slot_length = drb_native_slot_length(
        val length: usize, val cap: u32, slice what: u8, val refusal: u64);
    fn native_total_pixels = drb_native_total_pixels(slice sizes: [u32; 2], out total: u64);
    fn native_layers_fit = drb_native_layers_fit(
        slice before: [u32; 2], slice after: [u32; 2], slice sources: u64, val largest: u64,
        val decoder: u64, out fit: bool);
    fn native_masks_fit = drb_native_masks_fit(
        slice before: [u32; 2], slice after: [u32; 2], val parts: u64, out fit: bool);
    fn native_edit_fits = drb_native_edit_fits(
        slice masks: u64, slice groups: u64, slice channels: u32, out fit: bool);
    fn gray_count = drb_gray_count(val held: usize, val channels: u8, out count: usize, val refusal: u64);
    fn gray_table = drb_gray_table(
        slice curve: CurveRecord, slice samples: u16, slice r: f64, slice g: f64, slice b: f64,
        slice r_starts: u32, slice g_starts: u32, slice b_starts: u32, edit out: u16);
    fn encoded_gray = drb_encoded_gray(
        slice curve: CurveRecord, slice samples: u16, slice r: f64, slice g: f64, slice b: f64,
        slice r_starts: u32, slice g_starts: u32, slice b_starts: u32, val x: f64, out out: f64);
    fn gray_to_rgba16 = drb_gray_to_rgba16(
        slice samples: u16, val channels: u8, slice table: u16, edit out: [u16; 4], val job: u64);
    fn clipboard_payload_bytes = drb_clipboard_payload_bytes(
        val width: u32, val height: u32, val bytes_per_pixel: u64, val coverage: bool, out out: u64);
    fn clipboard_head = drb_clipboard_head(slice bytes: u8, edit out: ClipboardHead, val refusal: u64);
    fn clipboard_head_bytes = drb_clipboard_head_bytes(
        slice of: ClipboardHead, val profile: usize, val section: usize, edit out: u8, val refusal: u64);
    fn clipboard_admitted8 = drb_clipboard_admitted8(
        val held: usize, val width: u32, val height: u32, val profile_len: usize, slice ppi: f32,
        edit charge: u64, val refusal: u64);
    fn clipboard_codes = drb_clipboard_codes(
        slice raw: u8, val byte_origin: bool, edit out: [u16; 4], val refusal: u64);
    fn clipboard_floats = drb_clipboard_floats(slice raw: u8, edit out: [f32; 4], val refusal: u64);
    fn clipboard_float_bytes = drb_clipboard_float_bytes(slice run: [f32; 4], edit out: u8);

    // The colour modes' clipboard streams and what their conversions are charged: `blood/cmyk_clipboard_codec.blood`,
    // `blood/gray_clipboard.blood`, `blood/lab_clipboard.blood` and `blood/indexed_clipboard.blood`.
    fn clip_version = drb_clip_version(slice bytes: u8, out version: u32, out found: bool);
    fn cmyk_clip_head = drb_cmyk_clip_head(
        slice bytes: u8, edit out: ClipboardHead, out depth: u32, val refusal: u64);
    fn cmyk_clip_head_bytes = drb_cmyk_clip_head_bytes(
        slice of: ClipboardHead, val profile: usize, val section: usize, val depth: u32, edit out: u8,
        val refusal: u64);
    fn cmyk_clip_samples = drb_cmyk_clip_samples(slice raw: u8, edit row: [u16; 5]);
    fn cmyk_clip_trimmed = drb_cmyk_clip_trimmed(
        slice offset: i32, slice window: u32, val coverage: bool, val profile: usize, edit place: i32,
        out retained: u64, val refusal: u64);
    fn gray_clip_head = drb_gray_clip_head(
        slice bytes: u8, out depth: u32, out inner_at: usize, val refusal: u64);
    fn gray_clip_inner = drb_gray_clip_inner(slice inner: u8, val refusal: u64);
    fn gray_clip_head_bytes = drb_gray_clip_head_bytes(
        val depth: u32, val profile: usize, edit out: u8, val refusal: u64);
    fn gray_clip_translucent = drb_gray_clip_translucent(slice run: [u16; 4], out out: bool);
    fn gray_clip_samples8 = drb_gray_clip_samples8(slice run: [u16; 4], val alpha: bool, edit out: u8);
    fn clip_conversion = drb_clip_conversion(
        val held: u64, val per: u64, val tables: u64, out out: u64, val refusal: u64);
    fn clip_insertion = drb_clip_insertion(val pixels: u64, val margin: u64, out out: u64, val refusal: u64);
    fn clip_holding = drb_clip_holding(
        val other: u64, val held: u64, val times: u64, out out: u64, val refusal: u64);
    fn lab_clip_head = drb_lab_clip_head(slice bytes: u8, slice twin: u8, out depth: u32, val refusal: u64);
    fn lab_clip_checked = drb_lab_clip_checked(val of: u32, val refusal: u64);
    fn lab_clip_head_bytes = drb_lab_clip_head_bytes(val depth: u32, edit out: u8);
    fn indexed_paste_scratch = drb_indexed_paste_scratch(
        val rgb: bool, val rgb_term: u64, val payload: u64, val canvas: u64, val reindex: u64, out out: u64);

    // The colour modes' flat files: `blood/flat_open.blood`, `blood/indexed_io.blood`, `blood/indexed_tiff.blood`,
    // `blood/indexed_encode.blood`, `blood/indexed_export.blood`, `blood/bitmap_io.blood`, `blood/lab_tiff_read.blood`,
    // `blood/cmyk_{source,tiff_read,jpeg,io}.blood`. A `path` names the file in a refusal; facts are a slice of one.
    fn flat_kind = drb_flat_kind(slice bytes: u8, out out: u32);
    fn flat_decoding_bytes = drb_flat_decoding_bytes(
        val width: u32, val height: u32, val per_pixel: u64, out out: u64);
    fn indexed_open_scratch = drb_indexed_open_scratch(
        val width: u32, val height: u32, val encoded: u64, out out: u64, val refusal: u64);
    fn indexed_png_facts = drb_indexed_png_facts(
        slice head: u8, edit palette: [u8; 3], edit out: IndexedFacts, out found: bool);
    fn indexed_gif_facts = drb_indexed_gif_facts(
        slice bytes: u8, edit palette: [u8; 3], edit out: IndexedFacts, out found: bool);
    fn indexed_gif_facts_read = drb_indexed_gif_facts_read(
        edit palette: [u8; 3], edit out: IndexedFacts, out found: bool, val context: u64);
    fn indexed_rows = drb_indexed_rows(
        val held: usize, val w: usize, val h: usize, val depth: usize, val line: usize);
    fn indexed_unpack = drb_indexed_unpack(
        slice packed: u8, val w: usize, val h: usize, val depth: usize, val line: usize, edit out: u8);
    fn indexed_inside = drb_indexed_inside(
        slice indices: u8, val entries: usize, slice path: u8, val refusal: u64);
    fn indexed_turned = drb_indexed_turned(
        slice stored: u8, val w: usize, val h: usize, val orientation: u8, edit out: u8, val job: u64);
    fn indexed_tiff_facts = drb_indexed_tiff_facts(
        edit palette: [u8; 3], edit out: IndexedFacts, out found: bool, val context: u64);
    fn indexed_split_alpha = drb_indexed_split_alpha(
        slice raw: u8, edit indices: u8, out transparent: i32, slice path: u8, val refusal: u64);
    fn indexed_tiff_plan = drb_indexed_tiff_plan(
        val width: u32, val height: u32, val alpha: bool, val encoded: u64, out out: u64, val refusal: u64);
    fn indexed_preview = drb_indexed_preview(
        slice indices: u8, slice palette: [u8; 3], val transparent: i32, edit out: u8, slice path: u8,
        val refusal: u64);
    fn indexed_check_plane = drb_indexed_check_plane(
        val entries: usize, val held: usize, val w: u32, val h: u32, val refusal: u64);
    fn indexed_png_form = drb_indexed_png_form(val entries: usize, val w: usize, out depth: u32, out line: usize);
    fn indexed_packed_rows = drb_indexed_packed_rows(
        slice indices: u8, val w: usize, val h: usize, val depth: usize, edit out: u8);
    fn indexed_gif_entries = drb_indexed_gif_entries(
        val entries: usize, val w: u32, val h: u32, out out: usize, val refusal: u64);
    fn indexed_color_map = drb_indexed_color_map(slice palette: [u8; 3], edit map: u16);
    fn indexed_with_alpha = drb_indexed_with_alpha(slice indices: u8, val transparent: u8, edit out: u8);
    fn indexed_export_checked = drb_indexed_export_checked(val of: u32, val bit_depth: u32, val refusal: u64);
    fn indexed_export_scratch = drb_indexed_export_scratch(
        val w: u32, val h: u32, out out: u64, val refusal: u64);
    fn bitmap_open_scratch = drb_bitmap_open_scratch(
        val width: u32, val height: u32, val encoded: u64, out out: u64, val refusal: u64);
    fn bitmap_turned = drb_bitmap_turned(
        slice stored: u8, val sw: u32, val sh: u32, val orientation: u8, edit out: u8, val job: u64);
    fn lab_tiff_facts = drb_lab_tiff_facts(edit out: LabFacts, out found: bool, val context: u64);
    fn lab_tiff_plan = drb_lab_tiff_plan(
        slice facts: LabFacts, val encoded: u64, val per_pixel: u64, out out: u64, val refusal: u64);
    fn lab_tiff_codes8 = drb_lab_tiff_codes8(slice facts: LabFacts, edit raw: u8, edit out: u16);
    fn lab_tiff_codes16 = drb_lab_tiff_codes16(slice facts: LabFacts, edit raw: u16);
    fn lab_tiff_row = drb_lab_tiff_row(
        slice codes: u16, val samples: usize, slice size: usize, val orientation: u8, val y: usize,
        edit row: [u16; 4]);
    fn jpeg_header_marker = drb_jpeg_header_marker(val first: u8, val code: u8);
    fn jpeg_header_segment = drb_jpeg_header_segment(slice field: u8, val held: usize, out count: usize);
    fn cmyk_planar_shortfall = drb_cmyk_planar_shortfall(slice bytes: u8, out out: bool);
    fn cmyk_decoded_bytes = drb_cmyk_decoded_bytes(
        val width: u32, val height: u32, val bytes: u64, val alpha: u32, out all: u64, out extra: u64);
    fn cmyk_samples8 = drb_cmyk_samples8(slice raw: u8, val alpha: u32, val planar: bool, edit out: [u16; 5]);
    fn cmyk_samples16 = drb_cmyk_samples16(
        slice raw: u16, val alpha: u32, val planar: bool, edit out: [u16; 5]);
    fn cmyk_jpeg_ink = drb_cmyk_jpeg_ink(edit samples: u8, val form: u32);
    fn cmyk_open_scratch = drb_cmyk_open_scratch(
        val width: u32, val height: u32, val per_pixel: u64, val encoded: u64, val extra: u64, out out: u64,
        val refusal: u64);
    fn cmyk_save_scratch = drb_cmyk_save_scratch(
        val pixels: u64, val width: u32, val per_pixel: u64, val stack: u64, out out: u64);
    fn cmyk_turned = drb_cmyk_turned(
        slice stored: [u16; 5], val w: usize, val h: usize, val orientation: u8, edit out: [u16; 5]);
    fn cmyk_opaque = drb_cmyk_opaque(slice ink: u8, edit out: [u16; 5]);
    fn cmyk_flat_row = drb_cmyk_flat_row(slice row: [f32; 5], val eight: bool, edit out: u16);
    fn cmyk_narrowed = drb_cmyk_narrowed(slice codes: u16, edit out: u8);
    fn cmyk_stored_plane = drb_cmyk_stored_plane(
        slice samples: u16, val ink: usize, val eight: bool, edit out: u8);

    // `blood/float_io.blood` and `blood/host_pixels.blood`. A layout, a plan and what is stored are slices of one.
    fn float_open_scratch = drb_float_open_scratch(
        val container: u32, val width: u32, val height: u32, val seam: u64, out out: u64, val refusal: u64);
    fn float_problem = drb_float_problem(
        val container: u32, slice category: u8, slice label: u8, slice error: u8, val context: u64);
    fn float_row = drb_float_row(
        slice samples: f32, slice of: FloatStored, val y: usize, edit row: [f32; 4], out clamped: u64,
        val job: u64);
    fn host_still_seam = drb_host_still_seam(
        val width: u32, val height: u32, val profile_length: usize, out out: u64, val refusal: u64);
    fn float_peak = drb_float_peak(slice run: [f32; 4], out peak: f32);
    fn pq_run = drb_pq_run(
        slice run: [f32; 4], val from: usize, slice matrix: [f64; 3], out peak: f64, edit out: [u16; 4], val job: u64);
    fn float_translucent = drb_float_translucent(slice run: [f32; 4], out out: bool);
    fn float_stored_run = drb_float_stored_run(
        slice run: [f32; 4], val from: usize, val form: u32, edit out: f32, val job: u64);
    fn host_layout = drb_host_layout(slice name: u8, edit out: HostLayout, val refusal: u64);
    fn host_plan = drb_host_plan(
        val width: u32, val height: u32, val row_bytes: usize, val held: usize, slice layout: HostLayout,
        val orientation: u32, val profile_length: usize, val profiled: bool, edit out: HostPixelPlan,
        val refusal: u64);
    fn host_byte = drb_host_byte(slice input: u8, slice plan: HostPixelPlan, edit out: u8, val job: u64);
    fn host_typed = drb_host_typed(
        slice input: u8, slice plan: HostPixelPlan, edit out: [u16; 4], val job: u64, val refusal: u64);
    fn host_linear = drb_host_linear(
        slice input: u8, slice plan: HostPixelPlan, edit out: [f32; 4], val job: u64, val refusal: u64);
    fn host_signal = drb_host_signal(
        slice input: u8, slice plan: HostPixelPlan, val hlg: bool, slice luma: f64, edit out: [f32; 4],
        val job: u64, val refusal: u64);

    // `blood/bitmap_codec.blood`, `blood/radiance_hdr.blood`, `blood/exr_float.blood` and `blood/jxl_encode.blood`.
    fn bitmap_png_facts = drb_bitmap_png_facts(slice head: u8, edit out: PngFacts, out found: bool);
    fn bitmap_tiff_facts = drb_bitmap_tiff_facts(
        edit out: TiffFacts, out found: bool, val context: u64);
    fn bitmap_bmp_head = drb_bitmap_bmp_head(slice head: u8, edit out: BmpHead, out found: bool);
    fn bitmap_ppi = drb_bitmap_ppi(val ppm: u32, out out: f32);
    fn bitmap_clear_pad_bits = drb_bitmap_clear_pad_bits(edit packed: u8, val width: u32);
    fn bitmap_flip_polarity = drb_bitmap_flip_polarity(edit packed: u8, val width: u32);
    fn bitmap_bmp_end = drb_bitmap_bmp_end(val length: usize, slice head: BmpHead);
    // `blood/tile_store.blood`, for `tile_store`: blocks and nurseries as numbers (`block`), samples as bytes. `NOTHING`
    // is an edit that changes nothing.
    fn tile_store_filled = drb_tile_store_filled(
        val nursery: u64, val width: u32, val height: u32, slice value: u8, out out: u64, val refusal: u64);
    fn tile_store_uniform_from = drb_tile_store_uniform_from(
        val nursery: u64, val width: u32, val height: u32, val size: u32, slice samples: u8, out out: u64);
    fn tile_store_from_tiles = drb_tile_store_from_tiles(
        val nursery: u64, val width: u32, val height: u32, val size: u32, slice tiles: u64, out out: u64,
        val refusal: u64);
    fn tile_store_from_contiguous = drb_tile_store_from_contiguous(
        val nursery: u64, val width: u32, val height: u32, val size: u32, slice samples: u8, val host: u64,
        out out: u64, val refusal: u64);
    fn tile_store_from_rows = drb_tile_store_from_rows(
        val nursery: u64, val width: u32, val height: u32, val size: u32, val share: bool, edit row: u8,
        val host: u64, val rows: u64, out out: u64, val refusal: u64);
    fn tile_store_uniform_sample = drb_tile_store_uniform_sample(val plane: u64, edit value: u8);
    fn tile_store_to_contiguous = drb_tile_store_to_contiguous(val plane: u64, edit out: u8, val host: u64);
    fn tile_store_read_rect = drb_tile_store_read_rect(
        val plane: u64, val x: u32, val y: u32, val w: u32, val h: u32, edit out: u8, val host: u64);
    fn tile_store_with_rect = drb_tile_store_with_rect(
        val nursery: u64, val plane: u64, val x: u32, val y: u32, val w: u32, val h: u32, slice samples: u8,
        val host: u64, out out: u64, val refusal: u64);
    fn tile_store_rebuilt_from = drb_tile_store_rebuilt_from(
        val nursery: u64, val plane: u64, slice samples: u8, val host: u64, out out: u64, val refusal: u64);
    fn tile_store_shared_tile_count = drb_tile_store_shared_tile_count(val a: u64, val b: u64, out out: usize);
    fn tile_store_unshared_rect = drb_tile_store_unshared_rect(val a: u64, val b: u64, edit out: u32);
    fn tile_store_same_bits = drb_tile_store_same_bits(val a: u64, val b: u64, out out: bool);
    fn tile_store_equals_contiguous = drb_tile_store_equals_contiguous(val plane: u64, slice samples: u8, out out: bool);
    fn tile_store_accounting = drb_tile_store_accounting(slice planes: u64, out out: TileAccounting);

    // `blood/raster.blood`, for `raster`: as the tile store's. `NOTHING` is also a raster the store would not make.
    fn raster_tiled = drb_raster_tiled(
        val nursery: u64, val width: u32, val height: u32, val size: u32, val uniform: bool, slice samples: u8,
        out out: u64);
    fn raster_filled = drb_raster_filled(val nursery: u64, val width: u32, val height: u32, slice value: u8, out out: u64);
    fn raster_of_plane = drb_raster_of_plane(val nursery: u64, val plane: u64, out out: u64);
    fn raster_of_picture = drb_raster_of_picture(val nursery: u64, val picture: u64, out out: u64);
    fn raster_reidentified = drb_raster_reidentified(val nursery: u64, val raster: u64, out out: u64);
    fn raster_rebuilt = drb_raster_rebuilt(
        val nursery: u64, val raster: u64, val width: u32, val height: u32, slice samples: u8, out out: u64);
    fn raster_with_rect = drb_raster_with_rect(
        val nursery: u64, val raster: u64, val x: u32, val y: u32, val w: u32, val h: u32, slice samples: u8,
        val host: u64, out out: u64, val refusal: u64);
    fn raster_put_rect = drb_raster_put_rect(
        edit copy: u8, val width: u32, val size: u32, val x: u32, val y: u32, val w: u32, val h: u32,
        slice samples: u8, val host: u64);
    fn raster_read_rect = drb_raster_read_rect(
        val raster: u64, val x: u32, val y: u32, val w: u32, val h: u32, edit out: u8, val host: u64);
    fn raster_to_contiguous = drb_raster_to_contiguous(val raster: u64, edit out: u8, val host: u64);
    fn raster_same_bytes = drb_raster_same_bytes(val a: u64, val b: u64, out out: bool);
    fn raster_equals = drb_raster_equals(val raster: u64, val width: u32, val height: u32, slice samples: u8, out out: bool);
    fn raster_shared_tile_count = drb_raster_shared_tile_count(val a: u64, val b: u64, out out: usize);
    fn raster_shares_samples = drb_raster_shares_samples(val a: u64, val b: u64, out out: bool);
    fn raster_alpha_facts = drb_raster_alpha_facts(val raster: u64, out found: u32);

    // `blood/document.blood`, for `doc_block`: 3 is a block refused, 4 an operation that changes nothing.
    fn document_seal = drb_document_seal(
        val nursery: u64, slice parts: DocumentParts<u64, u64>, slice record: DocumentRecord, slice layers: LayerTold,
        slice channels: ChannelTold, slice guides: GuideRecord, slice samplers: SamplerRecord, slice rooms: Room, out out: u64);
    fn document_rename = drb_document_rename(
        val nursery: u64, val document: u64, val index: usize, slice name: u8, out out: u64);
    fn document_opacity = drb_document_opacity(
        val nursery: u64, val document: u64, val index: usize, val opacity: f32, out out: u64);
    // `blood/document_setters.blood`, as the operations above; `form` is 1 for a mask that stands exposed, and 2 more for the flag on. 5: the
    // layer has a live vector mask.
    fn document_blend = drb_document_blend(val nursery: u64, val document: u64, val index: usize, val mode: i32, out out: u64);
    fn document_visible = drb_document_visible(
        val nursery: u64, val document: u64, val index: usize, val visible: bool, out out: u64);
    fn document_clipped = drb_document_clipped(
        val nursery: u64, val document: u64, val index: usize, val clipped: bool, out out: u64);
    fn document_open = drb_document_open(val nursery: u64, val document: u64, val index: usize, val open: bool, out out: u64);
    fn document_locks = drb_document_locks(val nursery: u64, val document: u64, val index: usize, val locks: u32, out out: u64);
    fn document_label = drb_document_label(val nursery: u64, val document: u64, val index: usize, val label: u32, out out: u64);
    fn document_mask_enabled = drb_document_mask_enabled(
        val nursery: u64, val document: u64, val index: usize, val form: u32, out out: u64);
    fn document_mask_properties = drb_document_mask_properties(
        val nursery: u64, val document: u64, val index: usize, val form: u32, val density: f32, val feather: f32, out out: u64);
    fn document_offset = drb_document_offset(
        val nursery: u64, val document: u64, val index: usize, val x: i32, val y: i32, val placed: bool, out out: u64);
    fn document_move_set = drb_document_move_set(
        val nursery: u64, val document: u64, slice idx: usize, val dx: i32, val dy: i32, out out: u64);
    fn document_move_each = drb_document_move_each(val nursery: u64, val document: u64, slice by: [i32; 2], out out: u64);
    fn document_link = drb_document_link(val nursery: u64, val document: u64, slice idx: usize, out out: u64);
    fn document_unlink = drb_document_unlink(val nursery: u64, val document: u64, slice idx: usize, out out: u64);
    fn document_guides = drb_document_guides(val nursery: u64, val document: u64, slice edit: GuideEdit, out out: u64);
    fn document_origin = drb_document_origin(val nursery: u64, val document: u64, val x: f64, val y: f64, out out: u64);
    fn document_samplers = drb_document_samplers(val nursery: u64, val document: u64, slice list: SamplerRecord, out out: u64);
    fn document_light = drb_document_light(val nursery: u64, val document: u64, val angle: f32, val altitude: f32, out out: u64);
    fn document_resolution = drb_document_resolution(val nursery: u64, val document: u64, val x: f32, val y: f32, out out: u64);
    fn entry_translate = drb_entry_translate(
        edit record: DocumentLayer, val masked: bool, val dx: i32, val dy: i32, out moved: bool);
    // `blood/document_checks.blood`: the checks after an edit.
    fn document_fits = drb_document_fits(val before: u64, val next: u64, val decoder: u64, out fits: bool);
    fn document_settled = drb_document_settled(val nursery: u64, val document: u64, out out: u64);
    fn document_light_is_stale = drb_document_light_is_stale(val document: u64, out stale: bool);
    // `blood/document_read.blood`; 4 where there is no answer.
    fn document_lock_block = drb_document_lock_block(val document: u64, val index: usize, val kind: u32, out blocked: u32);
    fn document_lock_owner = drb_document_lock_owner(val document: u64, val index: usize, val locks: u32, out owner: usize);
    fn document_rect = drb_document_rect(val document: u64, val index: usize, edit at: i32, edit size: u32);
    fn document_subtree = drb_document_subtree(val document: u64, val index: usize, out start: usize);
    fn document_index_by_id = drb_document_index_by_id(val document: u64, val id: u64, out index: usize);
    fn document_expanded = drb_document_expanded(val document: u64, slice idx: usize, val movable: bool, edit included: bool);
    // `blood/doc_bindings.blood`, for `doc_bindings`: each list has one, and 4 is a source that no longer holds.
    fn source_holds = drb_source_holds(slice of: Bindable, slice source: SourceFacts, slice profile: BoundProfile, out now: Moved);
    fn warp_holds = drb_warp_holds(slice of: Bindable, slice warp: WarpFacts, slice profile: BoundProfile, out holds: bool);
    fn variations_hold = drb_variations_hold(
        slice of: Bindable, slice table: VariationFacts, slice profile: BoundProfile, out hold: bool);
    fn vector_stands = drb_vector_stands(val mask: u64, val baked: u64, out stands: bool);
    // `blood/doc_lock.blood`, `blood/doc_link.blood` and `blood/doc_sampler.blood`, for both depths.
    fn lock_entry_block = drb_lock_entry_block(val locks: u32, val kind: u32, out blocked: u32);
    fn link_next = drb_link_next(slice links: u32, out id: u32);
    fn link_prune = drb_link_prune(edit links: u32);
    fn samplers_valid = drb_samplers_valid(slice list: SamplerRecord, val width: u32, val height: u32, out valid: bool);
    // `blood/document_stack.blood`, as the operations above.
    fn document_move = drb_document_move(
        val nursery: u64, val document: u64, val from: usize, val to: usize, val depth: u32, out out: u64);
    fn document_arrange = drb_document_arrange(
        val nursery: u64, val document: u64, val index: usize, val how: u32, out out: u64);
    fn document_group = drb_document_group(
        val nursery: u64, val document: u64, slice idx: usize, slice name: u8, out told: Regrouped,
        edit reordered: usize, out out: u64);
    fn document_ungroup = drb_document_ungroup(
        val nursery: u64, val document: u64, val index: usize, out told: Regrouped, out out: u64);
    fn document_remove = drb_document_remove(val nursery: u64, val document: u64, slice idx: usize, out out: u64);
    fn document_duplicate = drb_document_duplicate(val nursery: u64, val document: u64, val index: usize, out out: u64);
    /// For the tests.
    fn document_entries = drb_document_entries(val document: u64, val cut: bool, edit pixels: u64, edit facts: StackFacts);
    fn document_copied = drb_document_copied(val nursery: u64, val document: u64, out out: u64);

    fn bitmap_bmp_rows = drb_bitmap_bmp_rows(
        slice bytes: u8, slice head: BmpHead, val line: usize, edit out: u8);
    fn bitmap_bmp_layout = drb_bitmap_bmp_layout(
        val width: u32, val height: u32, out line: usize, out total: u32);
    fn bitmap_bmp_header = drb_bitmap_bmp_header(
        val width: u32, val height: u32, slice ppi: f32, edit out: u8);
    fn radiance_header = drb_radiance_header(slice bytes: u8, out start: usize, out end: usize);
    fn radiance_blank = drb_radiance_blank(slice bytes: u8, out out: usize, out found: bool);
    fn is_radiance = drb_is_radiance(slice bytes: u8, out out: bool);
    fn radiance_plan = drb_radiance_plan(
        val radiance: u64, slice bytes: u8, slice label: u8, val limit: u64, edit out: RadianceRecord, val refusal: u64);
    fn radiance_decode = drb_radiance_decode(
        val radiance: u64, slice label: u8, edit samples: u8, val refusal: u64);
    fn radiance_encodes = drb_radiance_encodes(
        val width: u32, val height: u32, val held: usize, val refusal: u64);
    fn radiance_encode = drb_radiance_encode(
        val width: u32, val height: u32, slice samples: u8, val sink: u64, val refusal: u64);
    fn is_exr = drb_is_exr(slice bytes: u8, out out: bool);
    fn exr_plan = drb_exr_plan(
        val exr: u64, slice bytes: u8, slice label: u8, val limit: u64, edit out: ExrRecord, val refusal: u64);
    fn exr_decode = drb_exr_decode(
        val exr: u64, val width: u32, val height: u32, slice label: u8, val runs: u64, val refusal: u64);
    fn exr_encodes = drb_exr_encodes(val width: u32, val height: u32, val held: usize, val refusal: u64);
    fn exr_encode = drb_exr_encode(
        val width: u32, val height: u32, val half: bool, slice chromaticities: f32, val runs: u64, val sink: u64,
        val refusal: u64);
    fn non_finite = drb_non_finite(slice samples: f32, out out: u64);
    fn jxl_opaque = drb_jxl_opaque(slice raw: u8, out out: bool);
    fn jxl_colour = drb_jxl_colour(slice raw: u8, edit out: u8);
}

/// `answer`, or a panic with the trap's message when it is 0 (module doc). Call it on the thread
/// that made the call, before another: the trap record is per thread.
fn status(answer: i32) -> i32 {
    if answer != 0 {
        return answer;
    }
    // SAFETY: both read this thread's trap record; the message is NUL-terminated or NULL and is
    // copied before any other Blood call.
    let (code, message) = unsafe {
        let message = drb_rt_last_trap_msg();
        let text = if message.is_null() {
            "no message".into()
        } else {
            CStr::from_ptr(message).to_string_lossy().into_owned()
        };
        (drb_rt_last_trap_code(), text)
    };
    panic!("blood trap {code}: {message}");
}

/// A job's context as the integer a kernel hands back to [`drb_host_checkpoint`]; the reference
/// outlives the call it is passed to.
pub(crate) fn host(job: &JobContext) -> u64 {
    std::ptr::from_ref(job) as usize as u64
}

/// The checkpoint a Blood kernel polls: 1 to go on, 0 when the job is cancelled or the check
/// panicked. `context` is the `&JobContext` the caller of the kernel passed as an integer.
#[no_mangle]
extern "C" fn drb_host_checkpoint(context: u64, _done: u64) -> i32 {
    // SAFETY: only this module passes `context`, from a reference that outlives the Blood call.
    let context = unsafe { &*(context as usize as *const JobContext) };
    catch_unwind(AssertUnwindSafe(|| i32::from(context.check().is_ok()))).unwrap_or(0)
}

/// A Blood kernel's progress along its context's range, reported without the check
/// `JobContext::report` starts with (the kernel makes it through [`drb_host_checkpoint`]). Answers 1,
/// or 0 when reporting panicked.
#[no_mangle]
extern "C" fn drb_host_report(context: u64, fraction: f64, stage: u32) -> i32 {
    // SAFETY: as in `drb_host_checkpoint`.
    let context = unsafe { &*(context as usize as *const JobContext) };
    catch_unwind(AssertUnwindSafe(|| {
        context.report_unchecked(fraction, stage);
        1
    }))
    .unwrap_or(0)
}

/// Where on the job's length the context's reports land.
#[no_mangle]
extern "C" fn drb_host_span(context: u64, start: &mut f64, end: &mut f64) -> i32 {
    // SAFETY: as in `drb_host_checkpoint`.
    let context = unsafe { &*(context as usize as *const JobContext) };
    (*start, *end) = context.span();
    1
}

/// [`drb_host_report`] at a place on the job's whole length.
#[no_mangle]
extern "C" fn drb_host_report_at(context: u64, progress: f64, stage: u32) -> i32 {
    // SAFETY: as in `drb_host_checkpoint`.
    let context = unsafe { &*(context as usize as *const JobContext) };
    catch_unwind(AssertUnwindSafe(|| {
        context.report_at_unchecked(progress, stage);
        1
    }))
    .unwrap_or(0)
}

/// `answer` of a kernel that only a cancel stops.
pub(crate) fn finished(answer: i32) -> Result<(), String> {
    if answer == CANCELLED {
        return Err(crate::job_control::CANCELLED.into());
    }
    Ok(())
}

#[doc(hidden)]
#[path = "blood_probe_sampling.rs"]
pub mod probe_sampling;

#[doc(hidden)]
#[path = "blood_probe_detail.rs"]
pub mod probe_detail;

#[doc(hidden)]
#[path = "blood_probe_edges.rs"]
pub mod probe_edges;

#[doc(hidden)]
#[path = "blood_probe_fill.rs"]
pub mod probe_fill;

#[doc(hidden)]
#[path = "blood_probe_paths.rs"]
pub mod probe_paths;

#[doc(hidden)]
#[path = "blood_probe_ops.rs"]
pub mod probe_ops;

#[doc(hidden)]
#[path = "blood_probe_stacks.rs"]
pub mod probe_stacks;

#[doc(hidden)]
#[path = "blood_probe_matting.rs"]
pub mod probe_matting;

#[doc(hidden)]
#[path = "blood_probe_select.rs"]
pub mod probe_select;

#[doc(hidden)]
#[path = "blood_probe_sky.rs"]
pub mod probe_sky;

#[doc(hidden)]
#[path = "blood_probe_styles.rs"]
pub mod probe_styles;

/// The colour modes, the display encoding and the pattern tiles, for their tests.
#[doc(hidden)]
#[path = "blood_probe_colour.rs"]
pub mod probe_colour;

/// The image files, for their tests.
#[doc(hidden)]
#[path = "blood_probe_files.rs"]
pub mod probe_files;

#[doc(hidden)]
#[path = "blood_probe_records.rs"]
pub mod probe_records;

/// A PSD's layers and groups, for their test.
#[doc(hidden)]
#[path = "blood_probe_psd.rs"]
pub mod probe_psd;

/// A PSD's records, comps, paths, spot channels and report sentences, for their tests.
#[doc(hidden)]
#[path = "blood_probe_psd_records.rs"]
pub mod probe_psd_records;

/// A PSD's styles, patterns and fill records, and the style libraries, for their tests.
#[doc(hidden)]
#[path = "blood_probe_psd_styles.rs"]
pub mod probe_psd_styles;

/// A layered export, for its tests.
#[doc(hidden)]
#[path = "blood_probe_psd_export.rs"]
pub mod probe_psd_export;

/// A PSD's import, for its tests.
#[doc(hidden)]
#[path = "blood_probe_psd_import.rs"]
pub mod probe_psd_import;

/// A layered TIFF, a flat one's spot channels and paths, and a Gray document's figures, for their tests.
#[doc(hidden)]
#[path = "blood_probe_modes.rs"]
pub mod probe_modes;

#[doc(hidden)]
#[path = "blood_probe_tiff.rs"]
pub mod probe_tiff;

/// The adjustment records, for their tests.
#[doc(hidden)]
#[path = "blood_probe_adjustments.rs"]
pub mod probe_adjustments;

/// The one-plane PSD files, the cube and preset files, and our small containers, for their tests.
#[doc(hidden)]
#[path = "blood_probe_small_files.rs"]
pub mod probe_small_files;

/// The RAW locals' shapes, the flat opens and saves and Quick Mask's strokes, for their tests.
#[doc(hidden)]
#[path = "blood_probe_picture.rs"]
pub mod probe_picture;

#[doc(hidden)]
#[path = "blood_probe_flat_open.rs"]
pub mod probe_flat_open;

/// The 16-bit PNG and TIFF codec, the gray files and the typed clipboard, for their tests.
#[doc(hidden)]
#[path = "blood_probe_codecs.rs"]
pub mod probe_codecs;

/// The codec crate's PNG, for its tests.
#[doc(hidden)]
#[path = "blood_probe_png.rs"]
pub mod probe_png;

/// The codec crate's OpenEXR and Radiance, for their tests.
#[doc(hidden)]
#[path = "blood_probe_float.rs"]
pub mod probe_float;

/// The native file's streams, its retained sources' tables and its caps, for their tests.
#[doc(hidden)]
#[path = "blood_probe_native.rs"]
pub mod probe_native;

/// The byte native file's layout, its tables' and its save plan, for their tests.
#[doc(hidden)]
#[path = "blood_probe_drdc.rs"]
pub mod probe_drdc;

/// The typed native file's own tables, its layout and its plan, for their tests.
#[doc(hidden)]
#[path = "blood_probe_typed.rs"]
pub mod probe_typed;

/// The same file's reader, for its tests.
#[doc(hidden)]
#[path = "blood_probe_typed_read.rs"]
pub mod probe_typed_read;

/// The byte file's reader, for its tests.
#[doc(hidden)]
#[path = "blood_probe_drdc_read.rs"]
pub mod probe_drdc_read;

#[doc(hidden)]
#[path = "blood_probe_metadata.rs"]
pub mod probe_metadata;

/// What writes the metadata packets and the TIFF files, for its tests.
#[doc(hidden)]
#[path = "blood_probe_writing.rs"]
pub mod probe_writing;

/// The ICC profiles, for their tests.
#[doc(hidden)]
#[path = "blood_probe_icc.rs"]
pub mod probe_icc;

#[doc(hidden)]
#[path = "blood_probe_effects.rs"]
pub mod probe_effects;

#[doc(hidden)]
#[path = "blood_probe_region.rs"]
pub mod probe_region;
#[doc(hidden)]
#[path = "blood_probe_styled.rs"]
pub mod probe_styled;

#[doc(hidden)]
#[path = "blood_probe_setters.rs"]
pub mod probe_setters;

#[doc(hidden)]
#[path = "blood_probe_stack.rs"]
pub mod probe_stack;

#[doc(hidden)]
#[path = "blood_probe_warp.rs"]
pub mod probe_warp;

/// The probes `core/tests/blood_boundary.rs` drives (`blood/boundary.blood`); no kernel or FFI
/// export reaches them.
#[doc(hidden)]
pub mod probe {
    use super::*;
    use crate::job_control::DrJobControl;

    extern "C" {
        fn drb_brush_overlay(
            coverage: *const u16,
            coverage_len: usize,
            inks: *const u8,
            inks_len: usize,
            selection: *const u8,
            selection_len: usize,
            out: *mut u8,
            out_len: usize,
        ) -> i32;
        fn drb_canary_annotated_literal() -> u32;
        fn drb_canary_suffixed_literal() -> u32;
        fn drb_canary_either_not_positive(w: f32, h: f32) -> i32;
        fn drb_canary_max_constant(x: f32) -> f32;
    }

    /// Allocates `bytes` in Blood, and traps while they are held when `trap` is set.
    pub fn allocate(bytes: u64, trap: bool) -> i32 {
        probe_allocate(bytes, trap)
    }

    /// The sum of `samples`, polling `control` every `interval` samples.
    pub fn sum(samples: &[u16], control: &DrJobControl, interval: u64) -> Result<u64, String> {
        let context = JobContext::new(control);
        let mut total = [0u64];
        let answer = probe_sum(samples, host(&context), interval, &mut total);
        if answer == CANCELLED {
            context.check()?;
        }
        debug_assert_eq!(answer, DONE);
        Ok(total[0])
    }

    /// The raw status and trap code of a NULL pointer with a length.
    pub fn null_with_length() -> (i32, i32) {
        let inks = [0u8; 4];
        let mut out = [0u8; 4];
        // SAFETY: Blood refuses a NULL with a length on entry, which is what this measures.
        unsafe {
            let answer = drb_brush_overlay(
                std::ptr::null(),
                1,
                inks.as_ptr(),
                inks.len(),
                std::ptr::null(),
                0,
                out.as_mut_ptr(),
                out.len(),
            );
            (answer, drb_rt_last_trap_code())
        }
    }

    /// `brush_overlay` through its two entries: one ink, or one per sample.
    pub fn overlay(coverage: &[u16], inks: &[[u8; 3]], selection: Option<&[u8]>, out: &mut [u8]) {
        match inks {
            [ink] => crate::brush_overlay::overlay_rgba8(coverage, *ink, selection, out),
            _ => crate::brush_overlay::overlay_rgba8_inked(coverage, |i| inks[i], selection, out),
        }
    }

    /// `blend`'s kernels, for `core/tests/blood_blend.rs`.
    pub mod blend {
        pub use crate::blend::*;

        use crate::job_control::{DrJobControl, JobContext};
        use crate::ops::CompositeMode;

        /// `composite_buffer_into` over `size` pixels at `origin`.
        pub fn buffer_into(
            acc: &mut [[f32; 4]],
            buf: &[[f32; 4]],
            size: (u32, u32),
            origin: (i32, i32),
            kind: BlendKind,
            opacity: f32,
            control: &DrJobControl,
        ) -> Result<(), String> {
            let job = JobContext::new(control);
            crate::blend::composite_buffer_into(
                acc, buf, size.0, size.1, origin, kind, opacity, job,
            )
        }

        pub fn paint(dp: &mut [u8], sp: [u8; 4], erase: bool, a: f32) {
            let mode = if erase {
                CompositeMode::Erase
            } else {
                CompositeMode::Over
            };
            crate::blend::paint_pixel(dp, sp, mode, a);
        }
    }

    /// The compositing kernels beside `blend`, for `core/tests/blood_composite.rs`.
    pub mod composite {
        pub use crate::blend_fill::*;
        pub use crate::fade::*;
        pub use crate::lab_blend::*;
        pub mod clip_unit {
            pub use crate::clip_unit::*;
        }
        pub mod cmyk {
            pub use crate::cmyk_composite::*;
        }
        pub mod opacity {
            pub use crate::opacity_byte::*;
        }
    }

    /// `adjust_levels`' kernels and its toe, for `core/tests/blood_levels.rs`.
    pub mod levels {
        pub use crate::adjust_color_balance::Toe;
        pub use crate::adjust_levels::*;
    }

    /// The adjustment kernels, for `core/tests/blood_adjust.rs`.
    pub mod adjust {
        pub use crate::adjust_color::*;
        pub use crate::adjust_color_balance::*;
        pub use crate::adjust_hue_saturation::*;
        pub use crate::adjust_math::*;
        pub use crate::adjust_mix::*;
        pub use crate::adjust_replace_color::*;
        pub use crate::adjust_tone::*;
        pub use crate::adjust_white_balance::*;
        pub use crate::oklab::*;
    }

    /// The brush and retouch kernels, with what they call, for `core/tests/blood_brush.rs` and
    /// `core/tests/blood_retouch.rs`. Those that take a job take its control here.
    pub mod brush {
        pub use crate::adjust_curves::Spline;
        pub use crate::artwork_coverage::distance;
        pub use crate::brush_colour::{check_inks, ColourDynamics};
        pub use crate::brush_dual::{DualBrush, DualStep};
        pub use crate::brush_dynamics::Dynamics;
        pub use crate::brush_texture::BrushTexture;
        pub use crate::layer_rect::{coverage_rect16, coverage_rect8, plane_clip};
        pub use crate::paint_mode::PaintBlend;
        pub use crate::pattern_tile::*;
        pub use crate::raw_local_coverage::radial;
        pub use crate::retouch_brush::{mix, mix_over};
        pub use crate::retouch_coverage::{BrushCoverage, CoveragePlane, Rect};
        pub use crate::retouch_encoding::*;
        pub use crate::retouch_smudge::{Samples, Selection};
        pub use crate::rng::SplitMix64;

        use crate::brush_coverage::BrushRequest;
        use crate::filter_kernels::SampleRange;
        use crate::job_control::{DrJobControl, JobContext};
        use crate::retouch_brush::{RetouchBrushKind, Vibrancy};
        use crate::sampling::ColorRange;

        /// What a stroke is laid with beside its request.
        pub struct Stroke<'a> {
            pub dimensions: (u32, u32),
            pub dabs: &'a [f64],
            pub shapes: Option<&'a [f64]>,
            pub texture: Option<(&'a BrushTexture, (i64, i64))>,
            pub dual: Option<(&'a BrushRequest, &'a [f64])>,
        }

        /// The stroke's coverage, dual when it has a second tip.
        pub fn rasterize(
            first: &BrushRequest,
            stroke: &Stroke,
            control: &DrJobControl,
        ) -> Result<Vec<u16>, String> {
            let job = JobContext::new(control);
            let (dabs, size) = (stroke.dabs, stroke.dimensions);
            let Some((second, dual_dabs)) = stroke.dual else {
                return first.rasterize_textured(size, dabs, stroke.shapes, stroke.texture, job);
            };
            let samples = first.plan(size, dabs)?.output_samples;
            crate::brush_dual::rasterize_dual(
                first,
                second,
                size,
                dabs,
                stroke.shapes,
                stroke.texture,
                dual_dabs,
                samples,
                job,
            )
        }

        /// The coloured stroke's coverage and its straight ink at every canvas pixel.
        #[allow(clippy::type_complexity)]
        pub fn rasterize_coloured(
            first: &BrushRequest,
            stroke: &Stroke,
            inks: &[f64],
            control: &DrJobControl,
        ) -> Result<(Vec<u16>, Vec<[f64; 3]>), String> {
            let (w, h) = stroke.dimensions;
            let samples = first.plan(stroke.dimensions, stroke.dabs)?.output_samples;
            let coloured = crate::brush_colour::rasterize_coloured(
                first,
                stroke.dimensions,
                stroke.dabs,
                stroke.shapes,
                stroke.texture,
                stroke.dual,
                inks,
                samples,
                JobContext::new(control),
            )?;
            let at = (0..h as usize).flat_map(|y| (0..w as usize).map(move |x| (x, y)));
            let inks = at.map(|(x, y)| coloured.ink_at(x, y)).collect();
            Ok((coloured.coverage, inks))
        }

        /// A request's charge for one dab, its rotation, and one dab's coverage of a pixel.
        pub fn dab(
            request: &BrushRequest,
            dimensions: (u32, u32),
            dab: &[f64],
            at: (usize, usize),
        ) -> (u64, (f64, f64), f64) {
            let rotation = request.rotation();
            let coverage = request.dab_coverage(dab, rotation, at.0, at.1);
            (request.dab_work(dimensions, dab), rotation, coverage)
        }

        pub fn quantize(request: &BrushRequest, value: f64) -> u16 {
            request.quantize(value)
        }

        /// The working range of 8 and 16 bits, or a float layer's.
        fn range(extended: bool) -> SampleRange {
            if !extended {
                return SampleRange::Unit;
            }
            let visible = ColorRange {
                min: [0.0; 3],
                max: [1.0; 3],
            };
            SampleRange::Extended { visible }
        }

        pub fn gaussian_taps(sigma: f64, extended: bool) -> Result<Vec<f64>, String> {
            crate::sampling_gaussian::gaussian_taps_in(sigma, &range(extended))
        }

        /// `retouch_brush`'s target for every pixel; `kind` is its C code, `vibrancy` its code in
        /// `blood/retouch_brush.blood` with the pivot.
        pub fn targets(
            kind: u8,
            vibrancy: (i32, f32),
            dimensions: (u32, u32),
            extended: bool,
            read: impl Fn(i64, i64) -> [f32; 4],
            control: &DrJobControl,
        ) -> Result<Vec<[f32; 3]>, String> {
            let kind = RetouchBrushKind::from_code(kind).ok_or("no such brush")?;
            let vibrancy = match vibrancy {
                (0, _) => Vibrancy::Off,
                (1, _) => Vibrancy::Encoded,
                (2, m) => Vibrancy::Gray(m),
                (_, n) => Vibrancy::Lab(n),
            };
            let job = JobContext::new(control);
            let range = range(extended);
            crate::retouch_brush::targets_in(kind, vibrancy, dimensions, &range, read, job)
        }

        pub fn selection_domain(
            stroke: CoveragePlane,
            selection: CoveragePlane,
            bbox: Rect,
            control: &DrJobControl,
        ) -> Result<Vec<u16>, String> {
            let job = JobContext::new(control);
            crate::retouch_coverage::selection_domain(stroke, selection, bbox, job)
        }

        pub fn smudge_work(
            request: &BrushRequest,
            dimensions: (u32, u32),
            dabs: &[f64],
        ) -> Result<u64, String> {
            crate::retouch_smudge::smudge_work(request, dimensions, dabs)
        }

        pub fn smudge_stage_pixels(field_pixels: u64, dabs: &[f64]) -> u64 {
            crate::retouch_smudge::smudge_stage_pixels(field_pixels, dabs)
        }

        pub fn smudge(
            field: &mut [[f32; 4]],
            rect: [usize; 4],
            request: &BrushRequest,
            dabs: &[f64],
            strength: f64,
            selection: &Selection,
            control: &DrJobControl,
        ) -> Result<(), String> {
            let job = JobContext::new(control);
            crate::retouch_smudge::smudge(field, rect, request, dabs, strength, selection, job)
        }
    }

    /// The align, lens and mesh kernels, for `core/tests/blood_align.rs` and `core/tests/blood_lens.rs`,
    /// with those only Blood calls. Those that take a job take its control here.
    pub mod align {
        pub use crate::align_distortion::{
            folds, step, DistortionFit, TOO_LITTLE_OVERLAP as TOO_LITTLE_TO_MATCH,
        };
        pub use crate::align_projection::*;
        pub use crate::align_vignette::{Radial, VignetteFit, VignetteFrame, TOO_LITTLE_OVERLAP};
        pub use crate::feature_register::{
            register, scratch_bytes, FeatureFit, Pair, MAX_FEATURES,
        };
        pub use crate::lens_model::*;
        pub use crate::puppet_mesh::{
            grid, outward_bounds, Density, MeshOptions, PuppetMesh, Rect,
        };

        use crate::job_control::{DrJobControl, JobContext};

        pub fn radial_unmap(
            center: [f64; 2],
            radius: f64,
            point: [f64; 2],
            radial: [f64; 3],
        ) -> Option<[f64; 2]> {
            let (mut out, mut found) = ([0.0; 2], false);
            super::radial_unmap(&center, radius, &point, &radial, &mut out, &mut found);
            found.then_some(out)
        }

        pub fn forward(projection: &LayerProjection, q: [f64; 2]) -> Option<[f64; 2]> {
            let (mut out, mut found) = ([0.0; 2], false);
            let one = std::slice::from_ref(projection);
            super::projection_forward(one, &q, &mut out, &mut found);
            found.then_some(out)
        }

        fn flat(pairs: &[Pair]) -> Vec<[f64; 4]> {
            let four = |&([a, b], [c, d]): &Pair| [a, b, c, d];
            pairs.iter().map(four).collect()
        }

        pub fn homography(pairs: &[Pair]) -> Option<[f64; 9]> {
            let (mut out, mut found) = ([0.0; 9], false);
            super::homography(&flat(pairs), &mut out, &mut found);
            found.then_some(out)
        }

        pub fn pair_coefficient(from: Rect, to: Rect, pairs: &[Pair]) -> Option<(f64, [f64; 9])> {
            let (mut k, mut map, mut found) = (0.0, [0.0; 9], false);
            let (from, to) = ([from.into()], [to.into()]);
            super::pair_coefficient(&from, &to, &flat(pairs), &mut k, &mut map, &mut found);
            found.then_some((k, map))
        }

        /// A frame's features: each one's place and descriptor.
        pub fn detect(samples: &[u8], width: usize, height: usize) -> Vec<([f64; 2], [f32; 64])> {
            let mut places = vec![[0.0; 2]; MAX_FEATURES];
            let mut descriptors = vec![[0.0; 64]; MAX_FEATURES];
            let mut count = 0;
            super::feature_detect(
                samples,
                width,
                height,
                &mut places,
                &mut descriptors,
                &mut count,
            );
            places.truncate(count);
            places.into_iter().zip(descriptors).collect()
        }

        /// The vignette fit's objective at `a` over `samples`: each one's two frames and its three
        /// numbers. `None` when the exposure system is singular.
        pub fn vignette_objective(
            samples: &[([u32; 2], [f64; 3])],
            frames: usize,
            a: f64,
        ) -> Option<f64> {
            let sample = |&(pair, values)| crate::align_vignette::Sample::new(pair, values);
            let samples: Vec<_> = samples.iter().map(sample).collect();
            let mut out = 0.0;
            let answer = super::vignette_objective(&samples, frames, a, &mut out);
            (answer == super::DONE).then_some(out)
        }

        pub fn feature_distance(a: &[f32; 64], b: &[f32; 64]) -> f32 {
            let mut out = 0.0;
            super::feature_distance(&[*a], &[*b], &mut out);
            out
        }

        pub fn feature_draws(count: usize, n: usize) -> u64 {
            let mut out = 0;
            super::feature_draws(count, n, &mut out);
            out
        }

        pub fn fit_vignette(
            frames: &[VignetteFrame],
            linear: impl Fn(usize, i64, i64) -> Option<[f64; 3]>,
            control: &DrJobControl,
        ) -> Result<VignetteFit, String> {
            crate::align_vignette::fit(frames, linear, JobContext::new(control))
        }

        pub fn fit_distortion(
            frames: &[VignetteFrame],
            anchors: &[usize],
            linear: impl Fn(usize, i64, i64) -> Option<[f64; 3]>,
            control: &DrJobControl,
        ) -> Result<DistortionFit, String> {
            crate::align_distortion::fit(frames, anchors, linear, JobContext::new(control))
        }

        pub fn build_mesh(
            rect: Rect,
            opaque: impl Fn(u32, u32) -> bool,
            options: &MeshOptions,
            control: &DrJobControl,
        ) -> Result<PuppetMesh, String> {
            crate::puppet_mesh::build(rect, opaque, options, JobContext::new(control))
        }

        /// `doc_select`'s contour offset, which `puppet_mesh`'s oracle calls too.
        pub fn offset_contour(
            mask: &mut [u8],
            size: (usize, usize),
            offset: f32,
            control: &DrJobControl,
        ) -> Result<(), String> {
            let job = JobContext::new(control);
            crate::doc_select::offset_contour_with_context(mask, size.0, size.1, offset, job)
        }
    }

    pub use super::probe_detail as detail;
    pub use super::probe_matting as matting;
    pub use super::probe_ops as ops;
    pub use super::probe_sampling as sampling;
    pub use super::probe_select as select;
    pub use super::probe_sky as sky;
    pub use super::probe_stacks as stacks;

    /// `poisson`'s solve under a job, with or without the u16 residual gate.
    pub fn membrane(
        region: &crate::poisson::Region,
        b: &[f32],
        max_diameter: usize,
        u: &mut [f32],
        control: &DrJobControl,
        precision: bool,
    ) -> Result<usize, String> {
        let job = JobContext::new(control);
        if precision {
            crate::poisson::solve_membrane_precision(region, b, max_diameter, u, job)
        } else {
            crate::poisson::solve_membrane_with_context(region, b, max_diameter, u, job)
        }
    }

    /// `poisson`'s bound for the solve with the residual gate.
    pub fn membrane_precision_budget(pixels: usize) -> u64 {
        crate::poisson::precision_sweep_budget(pixels)
    }

    /// The bits of one f32 literal: typed by an annotation, and by its suffix.
    pub fn literals() -> (u32, u32) {
        // SAFETY: no arguments.
        unsafe {
            (
                drb_canary_annotated_literal(),
                drb_canary_suffixed_literal(),
            )
        }
    }

    /// `w <= 0.0 || h <= 0.0`.
    pub fn either_not_positive(w: f32, h: f32) -> bool {
        // SAFETY: scalars only.
        unsafe { drb_canary_either_not_positive(w, h) == 1 }
    }

    /// `max(x, 0.5)` by Blood's `std`.
    pub fn max_constant(x: f32) -> f32 {
        // SAFETY: scalars only.
        unsafe { drb_canary_max_constant(x) }
    }

    /// Nine slots of one array literal, three of them computed.
    pub fn array_slots(w: f32, h: f32, d: f32) -> [f32; 9] {
        let mut out = [0f32; 9];
        canary_array_slots(w, h, d, &mut out);
        out
    }
}
