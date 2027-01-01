//! Bounded PSD folder-record metadata, kept separate from pixel decoding.
//! Adobe's Layer records and Section divider setting (`lsct`) specify the
//! fields: https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/
//! `psd_layer_records` reverses file records, assigns group IDs on folder entry, then
//! builds groups from closing dividers, losing the folder's properties. Walk
//! the same admitted records first and verify the decoder's parent mapping.
//! Ordinary mask descriptors stay borrowed; advanced masks/styles are disclosed.
//! Original channel slices and exact
//! rectangles feed the separately admitted `psd_layer_pixels` codec seam.
//!
//! Folder opacity, visibility, recognized blend key and disclosure state correlate with verified
//! decoder parent IDs; unknown keys or ambiguous framing refuse layers without hiding a valid saved
//! composite.
//!
//! A PSB's records (`large`) differ in exactly one field of this walk: a channel's data length is
//! a u64 (`psd_framing`). Its `long_length` blocks would carry a u64 length inside the
//! record's extra data, where that reader's metadata view has a u32, so a record holding one
//! refuses the LAYERED choice with the key named; the stored composite still opens.
//!
//! The walk is `blood/psd_group_records.blood`'s, and so is the metadata view. What a record's blocks hold is decoded here, of the
//! places the walk answers, by the codecs that own it.

use crate::authored_color::AuthoredColors;
use crate::blend::BlendMode;
use crate::blood;
use crate::blood_host::refusable;
use crate::psd_adjustment::{self, AdjustmentBody, Carried};
use crate::psd_comps::CompStates;
use crate::psd_descriptor::Hear;
use crate::psd_feature_markers::FeatureMarkers;
use crate::psd_layer_effects::{self, RecordStyle, StyleBody};
use crate::psd_layer_pixels::{Channel, LayerPixels};
use crate::psd_layer_records::Psd;
use crate::psd_raster_masks::{Classified, MaskBudget, MaskRecord};

#[derive(Clone, Copy)]
pub(crate) struct Group<'a> {
    pub opacity: f32,
    pub blend: BlendMode,
    pub visible: bool,
    pub open: bool,
    parent: Option<u32>,
    pub mask: MaskRecord<'a>,
    pub clipped: bool,
    pub scene: bool,
    pub features: FeatureMarkers,
    /// Photoshop's sheet colour (`lclr`), 0..=7 — the same numbers
    /// `doc_label` uses, which is why nothing maps them.
    pub label: u8,
    /// The record's reference point (`Layer::reference`): its FIRST `fxrp`,
    /// rounded and clamped to i32, (0, 0) when it carries none.
    pub reference: (i32, i32),
    /// The record's FIRST `shmd` body, verbatim: its layer comp settings
    /// (`psd_comps`).
    pub shmd: Option<&'a [u8]>,
    /// The record's `vmsk` body when it is a vector mask Doctored carries
    /// (`vector_mask_usable`): the layer's vector mask (`psd_paths`).
    pub vmsk: Option<&'a [u8]>,
    /// The record's `vmsk` body when the import bakes it into the layer's
    /// mask instead (`VectorMaskRole::Baked`).
    pub bake: Option<&'a [u8]>,
}

/// A record's layer comp settings as `psd_comp_records::chain` reads them:
/// `None` when the record carries none, `Err` when they do not decode; each
/// state's style is its style JSON (`Ok(None)` for none) or why it does not
/// decode.
pub(crate) type CompChain = Option<Result<CompStates, String>>;

pub(crate) struct GroupRecords<'a> {
    pub groups: Vec<Group<'a>>, // index + 1 is `psd_layer_records`' top-down folder ID
    parents: Vec<Option<u32>>,  // top-down raster order
    pub layers: Vec<LayerPixels<'a>>,
    pub masks: Vec<MaskRecord<'a>>,
    pub layer_features: Vec<FeatureMarkers>,
    /// Parallel to `layers`: the decoded adjustment body of a pixel-less
    /// raster record, `Absent` for every other record.
    pub adjustments: Vec<AdjustmentBody>,
    /// Parallel to `layers`: the decoded `PtFl` or `SoCo` of a divider-0 record (RGB or CMYK) whose
    /// first adjustment key is one, in any form (`fill_candidate`), `None` for every other record.
    pub fills: Vec<Option<crate::psd_fill_layer::CarriedFill>>,
    /// Parallel to `layers` and to `groups`: the record's `lfx2`/`iOpa`/
    /// blending-ranges constructs as one Doctored style
    /// (`psd_layer_effects`). A style never travels inside `Group`, which
    /// stays `Copy`.
    pub layer_styles: Vec<StyleBody>,
    pub group_styles: Vec<StyleBody>,
    /// Parallel to `layers` and to `groups`: the record's layer comp
    /// settings (`CompChain`, `psd_comps`).
    pub layer_comps: Vec<CompChain>,
    pub group_comps: Vec<CompChain>,
    /// Parallel to `layers`: the record's `lclr` colour code, 0 when it
    /// carries none.
    pub layer_labels: Vec<u8>,
    /// Parallel to `layers`: the record's reference point (`Group::reference`'s rule).
    pub layer_references: Vec<(i32, i32)>,
    /// Parallel to `layers`: the record's first `shmd` body (`Group::shmd`).
    pub layer_shmd: Vec<Option<&'a [u8]>>,
    /// Parallel to `layers`: the record's carried `vmsk` body (`Group::vmsk`).
    pub layer_vmsk: Vec<Option<&'a [u8]>>,
    /// Parallel to `layers`: the `vmsk` body the import bakes (`Group::bake`).
    pub layer_bake: Vec<Option<&'a [u8]>>,
    pub divider_features: FeatureMarkers,
    /// FILE record 0 — the bottom entry — as the Background mark reads it
    /// (`psd_background`). `None` when there are no records at all, or when
    /// record 0 is not an ordinary layer record (divider 0).
    pub bottom: Option<BottomRecord>,
    info: &'a [u8],
    metadata: Vec<[usize; 2]>, // where in `info` each record's bytes after the channel table are
    metadata_bytes: usize,
}

/// FILE record 0, as the Background mark reads it.
pub(crate) struct BottomRecord {
    /// A true Photoshop Background record: a non-empty rectangle with NO
    /// channel id `-1` (every layered import marks it, `psd_background`).
    pub background: bool,
}

/// One record as the walk frames it (`psd_group_records.Record` of Blood, which says what each is). A place is where in the records' bytes
/// a body starts and ends, `[0, 0]` for a record without one.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RawRecord {
    bounds: [i32; 4],
    table: usize,
    channels: usize,
    data: usize,
    metadata: [usize; 2],
    ranges: [usize; 2],
    adjustment: [usize; 2],
    companion: [usize; 2],
    effects: [usize; 2],
    stacked: [usize; 2],
    fill: [usize; 2],
    knockout: [usize; 2],
    interior: [usize; 2],
    reference: [usize; 2],
    shmd: [usize; 2],
    vmsk: [usize; 2],
    bake: [usize; 2],
    mask: Classified,
    features: FeatureMarkers,
    adjustment_key: [u8; 4],
    divider: u32,
    /// 1 visible, 2 clipped, 4 scene, 8 a fill the walk decodes and 16 Photoshop's Background.
    state: u32,
    opacity: f32,
    blend: u32,
    reference_point: [i32; 2],
    parent: u32,
    flags: u8,
    label: u8,
}

impl Group<'_> {
    /// The folder this one is in.
    pub(crate) fn parent(&self) -> Option<u32> {
        self.parent
    }
}

impl RawRecord {
    fn has(&self, state: u32) -> bool {
        self.state & state != 0
    }
}

/// The body at a place of a [`RawRecord`].
fn body_at(info: &[u8], place: [usize; 2]) -> Option<&[u8]> {
    (place[0] != 0).then(|| &info[place[0]..place[1]])
}

/// One of a record's channels: its id, and where its data starts and ends.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ChannelSpan {
    kind: i64,
    start: usize,
    end: usize,
}

/// A record's channels, which the walk has framed.
fn channels_of<'a>(info: &'a [u8], raw: &RawRecord, large: bool) -> Vec<Channel<'a>> {
    let mut spans = vec![ChannelSpan::default(); raw.channels];
    blood::group_record_channels(info, std::slice::from_ref(raw), large, &mut spans);
    let channel = |span: &ChannelSpan| Channel {
        kind: span.kind as i16,
        bytes: &info[span.start..span.end],
    };
    spans.iter().map(channel).collect()
}

/// One record with what its blocks hold.
struct Record<'a> {
    pixels: LayerPixels<'a>,
    divider: u32,
    group: Group<'a>,
    adjustment: AdjustmentBody,
    /// The decoded `PtFl` or `SoCo` of a divider-0 record (RGB or CMYK) whose first
    /// adjustment key is one, in any form (`psd_fill_layer`).
    fill: Option<crate::psd_fill_layer::CarriedFill>,
    style: StyleBody,
    /// The record's layer comp settings as the chain reads them
    /// (`CompChain`).
    comps: CompChain,
}

/// How a file's records are decoded ([`GroupRecords::read`] says what each is).
struct Decode<'c> {
    large: bool,
    color: u16,
    colors: Option<&'c AuthoredColors>,
    to_document: Option<&'c AuthoredColors>,
    to_ink: Option<&'c dyn Fn([u8; 3]) -> Option<[f32; 4]>>,
    patterns: &'c crate::psd_patterns::PatternTable,
    solid_refusal: Option<&'c str>,
    gray: Option<&'c crate::gray_document::GrayPolicy>,
}

impl Decode<'_> {
    /// What the blocks of one record hold.
    fn record<'a>(&self, info: &'a [u8], raw: &RawRecord) -> Record<'a> {
        let body = |place| body_at(info, place);
        let pixels = LayerPixels {
            bounds: raw.bounds,
            channels: channels_of(info, raw, self.large),
            large: self.large,
        };
        let mask = MaskRecord::of(raw.mask, &pixels.channels, self.large);
        let mut record = Record {
            pixels,
            divider: raw.divider,
            group: Group {
                opacity: raw.opacity,
                blend: BlendMode::from_c(raw.blend as i32).unwrap_or(BlendMode::Normal),
                visible: raw.has(1),
                open: raw.divider == 1,
                parent: (raw.parent != 0).then_some(raw.parent),
                mask,
                clipped: raw.has(2),
                scene: raw.has(4),
                features: raw.features,
                label: raw.label,
                reference: (raw.reference_point[0], raw.reference_point[1]),
                shmd: body(raw.shmd),
                vmsk: body(raw.vmsk),
                bake: body(raw.bake),
            },
            adjustment: AdjustmentBody::Absent,
            fill: None,
            style: StyleBody::Absent,
            comps: None,
        };
        // Only a pixel-less raster record is an adjustment layer; the
        // same key on a raster stays a marker loss.
        let adjustment_record = record.divider == 0
            && record.pixels.is_empty()
            && record.group.features.adjustment_key().is_some();
        let key = raw.adjustment_key;
        if raw.has(8) {
            self.fill(&mut record, info, raw, adjustment_record);
        } else if adjustment_record {
            if let Some(body) = body(raw.adjustment) {
                let companion = body_at(info, raw.companion);
                // Brightness/Contrast is the one kind whose values live
                // in a second block of the same record.
                record.adjustment = if self.color == 4 {
                    psd_adjustment::decode_cmyk(key, body, companion, self.to_ink)
                } else if &key == b"brit" {
                    psd_adjustment::decode_brightness(body, companion)
                } else {
                    psd_adjustment::decode(key, body, self.to_document)
                };
                if matches!(record.adjustment, AdjustmentBody::Carried(_)) {
                    record.group.features.carry_adjustment();
                }
            }
        }
        self.style(&mut record, info, raw, adjustment_record);
        record
    }

    /// A Pattern Fill (CMYK included), Solid Color Fill or Gradient
    /// Fill layer in any of its forms (`psd_fill_layer::Form`):
    /// carried as a Doctored fill layer. A pixel-less one that does
    /// not decode is declined by name; a raster one stays a raster
    /// with its marker loss. An RGB solid or gradient the file's
    /// profile cannot render takes the same arm.
    fn fill(&self, record: &mut Record<'_>, info: &[u8], raw: &RawRecord, adjustment_record: bool) {
        let Some(body) = body_at(info, raw.adjustment) else {
            return;
        };
        let key = raw.adjustment_key;
        let colours = if self.color == 4 {
            psd_layer_effects::FxColours::Cmyk
        } else {
            psd_layer_effects::FxColours::Rgb(self.colors)
        };
        let decoded =
            crate::psd_fill_layer::decode(key, body, self.patterns, colours).and_then(|fill| {
                match self.solid_refusal {
                    Some(reason) if fill.kind.renders_in_profile() => Err(reason.to_string()),
                    _ => Ok(fill),
                }
            });
        match decoded {
            Ok(mut fill) => {
                fill.form = if record.pixels.is_empty() {
                    crate::psd_fill_layer::Form::PixelLess
                } else if raw.flags & 24 == 24 {
                    crate::psd_fill_layer::Form::Irrelevant
                } else {
                    crate::psd_fill_layer::Form::Unflagged
                };
                record.fill = Some(fill);
                record.group.features.carry_fill();
            }
            Err(reason) if adjustment_record => {
                record.adjustment = AdjustmentBody::Declined {
                    key,
                    kind: crate::psd_fill_layer::kind_of(key),
                    reason,
                }
            }
            // A raster stays its pixels, which a shape layer stores
            // already masked: its vector mask is not applied again.
            Err(_) => {
                if record.group.vmsk.take().is_some() {
                    record.group.mask = MaskRecord::dropped_vector();
                }
            }
        }
    }

    /// The record's layer comps and its style.
    fn style(
        &self,
        record: &mut Record<'_>,
        info: &[u8],
        raw: &RawRecord,
        adjustment_record: bool,
    ) {
        let body = |place| body_at(info, place);
        // A CLOSING divider's decoded style is attached to nothing
        // ([`GroupRecords::read`] discards it), so it is never offered the
        // two knockout keys and its `knko` marker loss stays.
        let carries_keys = matches!(record.divider, 0..=2);
        let colours = match (self.color, self.gray) {
            (4, _) => psd_layer_effects::FxColours::Cmyk,
            (1, Some(policy)) => psd_layer_effects::FxColours::Gray(policy),
            // A Lab file's `LbCl` colours (#1 Lab phase 3a).
            (9, _) => psd_layer_effects::FxColours::Lab,
            _ => psd_layer_effects::FxColours::Rgb(self.colors),
        };
        // The layer comps' recorded styles decode through the record's
        // own codec and colours (`psd_comps`).
        record.comps = record.group.shmd.and_then(|shmd| {
            let style = |told: Option<&mut Hear<'_>>, fill| {
                psd_layer_effects::comp_style(told, fill, colours, self.patterns)
                    .map(|style| style.map(|s| s.to_json()))
            };
            crate::psd_comp_records::chain(shmd, colours.mode(), self.patterns, style)
                .map(|states| states.map(CompStates::of))
                .transpose()
        });
        record.style = psd_layer_effects::decode(
            RecordStyle {
                effects: body(raw.effects),
                fill: body(raw.fill),
                ranges: &info[raw.ranges[0]..raw.ranges[1]],
                stacked: body(raw.stacked),
                knockout: body(raw.knockout).filter(|_| carries_keys),
                interior: body(raw.interior).filter(|_| carries_keys),
                reference: body(raw.reference),
                top_left: (record.pixels.bounds[1], record.pixels.bounds[0]),
                patterns: self.patterns,
            },
            colours,
        );
        // An adjustment or fill record the build omits carries no style
        // (P7-19): its markers stay, and the report names the discard. A
        // CARRIED adjustment record keeps its style (on CMYK too), and
        // so does a carried pattern fill, so its markers clear as a
        // raster's do.
        if adjustment_record
            && !matches!(record.adjustment, AdjustmentBody::Carried(_))
            && record.fill.is_none()
        {
            return;
        }
        if let StyleBody::Carried(carried) = &record.style {
            let features = &mut record.group.features;
            features.carry_style(!carried.effects.is_empty(), carried.fill, carried.ranges);
            if carried.knockout || carried.interior {
                features.carry_knockout(carried.knockout, carried.interior);
            }
        }
    }
}

impl<'a> GroupRecords<'a> {
    /// `colors` converts a DOCUMENT colour back to the sRGB every authored
    /// style colour is stored in, and `to_document` is its reverse, the one a
    /// decoded `phfl` Lab colour takes into the document's space; the sole
    /// caller is `psd_import::parse`, which builds both from
    /// `container.profile()`.
    ///
    /// `info` is the body `Container::layer_info` located — the ordinary
    /// layer-information section at 8 bits, or the `Lr16` tail block a
    /// Photoshop 16-bit file keeps its records in, or a TIFF's block.
    /// `sample_bytes` is the container's 1, 2 or 4; every compression word
    /// is admitted at each depth, and with `color` it decides only whether a
    /// `vmsk` over a fill record is carried (`vector_mask_usable`), which
    /// `room` (the canvas and the file's path anchors, `psd_paths::MaskRoom`)
    /// bounds.
    /// `large` is a PSB: channel lengths are u64, and a record
    /// holding a `long_length` block refuses. `color` is the
    /// container's colour mode: a CMYK file (4) admits channel id 3, its
    /// black plane, and decodes its adjustment bodies through
    /// `psd_adjustment::decode_cmyk` (#1 phase 3) — with its `CgEd`
    /// companion and `to_ink`, the file's sRGB → ink conversion (the styles
    /// batch) — and its layer styles with `FxColours::Cmyk`; every other mode
    /// keeps the −3…2 id range, so a stray id 3 on an RGB or gray record
    /// refuses. `solid_refusal` is `psd_fill_layer::solid_refusal` of the
    /// file's profile: when set, a decoded RGB `SoCo` is declined with it
    /// (pixel-less: omitted; a raster: kept as its pixels with its marker
    /// loss), so the report and the byte walk's render agree. `gray` is a
    /// gray file's policy (#1 phase 3a, `psd_import::parse_with`): with
    /// colour mode 1 and `Some`, its layer styles decode with
    /// `FxColours::Gray` (a `Grsc` colour through that Gray profile); its
    /// fills keep `FxColours::Rgb`. A Lab file (colour mode 9, #1 Lab phase
    /// 3a) decodes its layer styles with `FxColours::Lab` (an `LbCl` colour
    /// as its sRGB hex); its fills keep `FxColours::Rgb` too.
    #[allow(clippy::too_many_arguments)]
    pub fn read(
        info: &'a [u8],
        sample_bytes: u64,
        room: crate::psd_paths::MaskRoom,
        large: bool,
        color: u16,
        colors: Option<&AuthoredColors>,
        to_document: Option<&AuthoredColors>,
        to_ink: Option<&dyn Fn([u8; 3]) -> Option<[f32; 4]>>,
        patterns: &crate::psd_patterns::PatternTable,
        solid_refusal: Option<&str>,
        gray: Option<&crate::gray_document::GrayPolicy>,
    ) -> Result<Self, String> {
        let mut out = Self {
            groups: Vec::new(),
            parents: Vec::new(),
            layers: Vec::new(),
            masks: Vec::new(),
            layer_features: Vec::new(),
            adjustments: Vec::new(),
            fills: Vec::new(),
            layer_styles: Vec::new(),
            group_styles: Vec::new(),
            layer_comps: Vec::new(),
            group_comps: Vec::new(),
            layer_labels: Vec::new(),
            layer_references: Vec::new(),
            layer_shmd: Vec::new(),
            layer_vmsk: Vec::new(),
            layer_bake: Vec::new(),
            divider_features: FeatureMarkers::default(),
            bottom: None,
            info,
            metadata: Vec::new(),
            metadata_bytes: 0,
        };
        if info.is_empty() {
            return Ok(out);
        }
        let mut count = 0;
        refusable(|refusal| blood::group_records_count(info, &mut count, refusal))?;
        let mut raws = vec![RawRecord::default(); count];
        refusable(|refusal| {
            blood::group_records_read(
                info,
                sample_bytes,
                large,
                u32::from(color),
                &[room.canvas.0, room.canvas.1],
                room.path_anchors,
                &mut raws,
                refusal,
            )
        })?;
        out.metadata = raws.iter().map(|raw| raw.metadata).collect();
        out.metadata_bytes = out.metadata.iter().map(|[from, to]| to - from).sum();
        out.bottom = raws
            .first()
            .filter(|raw| raw.divider == 0)
            .map(|raw| BottomRecord {
                background: raw.has(16),
            });
        let decode = Decode {
            large,
            color,
            colors,
            to_document,
            to_ink,
            patterns,
            solid_refusal,
            gray,
        };
        // Top-down, as the walk has paired the folders.
        for raw in raws.iter().rev() {
            let record = decode.record(info, raw);
            match record.divider {
                1 | 2 => {
                    out.groups.push(record.group);
                    out.group_styles.push(record.style);
                    out.group_comps.push(record.comps);
                }
                3 => out.divider_features.merge(record.group.features),
                _ => {
                    out.parents.push(record.group.parent);
                    out.masks.push(record.group.mask);
                    out.layer_features.push(record.group.features);
                    out.adjustments.push(record.adjustment);
                    out.fills.push(record.fill);
                    out.layer_styles.push(record.style);
                    out.layer_comps.push(record.comps);
                    out.layer_labels.push(record.group.label);
                    out.layer_references.push(record.group.reference);
                    out.layer_shmd.push(record.group.shmd);
                    out.layer_vmsk.push(record.group.vmsk);
                    out.layer_bake.push(record.group.bake);
                    out.layers.push(record.pixels);
                }
            }
        }
        Ok(out)
    }

    /// The folder layer `index` is in.
    pub(crate) fn layer_parent(&self, index: usize) -> Option<u32> {
        self.parents[index]
    }

    /// The exact framed record metadata this walk measured, the input the
    /// shared peak forecast charges its wrapper/parser copies against.
    pub(crate) fn metadata_byte_count(&self) -> usize {
        self.metadata_bytes
    }

    /// A pixel-less record whose adjustment body decoded
    /// (`psd_adjustment`): it imports as a Doctored adjustment layer.
    pub fn carried(&self, index: usize) -> Option<&Carried> {
        if !self.layers.get(index).is_some_and(LayerPixels::is_empty) {
            return None;
        }
        match self.adjustments.get(index) {
            Some(AdjustmentBody::Carried(carried)) => Some(carried),
            _ => None,
        }
    }

    /// A record whose `PtFl`, `SoCo` or `GdFl` decoded (`psd_fill_layer`), in
    /// any of its forms: it imports as a Doctored pattern, solid color or
    /// gradient fill layer.
    pub fn fill(&self, index: usize) -> Option<&crate::psd_fill_layer::CarriedFill> {
        self.fills.get(index)?.as_ref()
    }

    /// THE one predicate for "this retained record imports as a canvas-sized
    /// raster at the origin", which admission charges as the canvas, never
    /// as its rectangle: a pixel-less record that is not omitted (an empty
    /// transparent raster, or a carried adjustment), and a carried fill layer
    /// whatever its rectangle (`psd_fill_layer`; Photoshop's own form has
    /// the mask's): a Pattern Fill, a Solid Color Fill or a Gradient
    /// Fill (`GdFl`); a fill kind carried later is charged here too.
    pub fn canvas_raster(&self, index: usize) -> bool {
        !self.omitted(index)
            && (self.layers.get(index).is_some_and(LayerPixels::is_empty)
                || self.fill(index).is_some())
    }

    /// THE one predicate for "this record is dropped by Import Layers": a
    /// pixel-less record carrying an adjustment or fill key whose body is not
    /// carried. Photoshop's adjustment and fill layers are exactly that.
    pub fn omitted(&self, index: usize) -> bool {
        self.layers.get(index).is_some_and(LayerPixels::is_empty)
            && self
                .layer_features
                .get(index)
                .is_some_and(|features| features.adjustment_key().is_some())
            && self.carried(index).is_none()
            && self.fill(index).is_none()
    }

    /// True when a layered import would retain no record at all — every record
    /// is omitted and there is no folder. The empty layer section satisfies it
    /// too, so it subsumes the old "no layers and no groups" test.
    pub fn retains_nothing(&self) -> bool {
        self.groups.is_empty() && (0..self.layers.len()).all(|index| self.omitted(index))
    }

    /// The scratch a carried RGB solid's or gradient's render adds to a
    /// layered import: one high-depth encoder
    /// (`authored_color::wide_scratch_bytes`) when a carried fill holds a
    /// wide `linear` colour (`FillKind::is_wide`), plus the sRGB → profile
    /// transform's (`PrecisionTransform::prepare_scratch_bytes`) when any
    /// carried fill renders in the profile (`FillKind::renders_in_profile`)
    /// and `profile` has a matrix model. 0 when none is carried.
    pub fn fill_scratch_bytes(&self, profile: Option<&crate::icc::IccProfile>) -> u64 {
        let fills = || self.fills.iter().flatten().map(|fill| &fill.kind);
        let wide = if fills().any(crate::psd_fill_layer::FillKind::is_wide) {
            crate::authored_color::wide_scratch_bytes()
        } else {
            0
        };
        let in_profile = fills().find(|kind| kind.renders_in_profile());
        let transform = match (in_profile, profile.and_then(|p| p.model())) {
            (Some(_), Some(model)) => crate::icc::IccProfile::srgb().model().map_or(0, |srgb| {
                crate::icc_transform::PrecisionTransform::prepare_scratch_bytes(srgb, model)
            }),
            _ => 0,
        };
        wide.saturating_add(transform)
    }

    /// Admission precedes both metadata-wrapper copies and any pixel codec.
    /// `profile` is the file's own, for [`GroupRecords::fill_scratch_bytes`].
    pub fn admit(
        &self,
        container: &crate::psd_container::Container<'_>,
        source_bytes: usize,
        profile: Option<&crate::icc::IccProfile>,
    ) -> Result<(), String> {
        let mut masks = MaskBudget::default();
        let canvas_pixels = u64::from(container.width) * u64::from(container.height);
        for mask in self.masks.iter().chain(self.groups.iter().map(|g| &g.mask)) {
            masks.add(*mask, canvas_pixels)?;
        }
        let omitted: Vec<bool> = (0..self.layers.len()).map(|i| self.omitted(i)).collect();
        let canvas: Vec<bool> = (0..self.layers.len())
            .map(|i| self.canvas_raster(i))
            .collect();
        crate::psd_layer_pixels::admit(
            &self.layers,
            &omitted,
            &canvas,
            self.groups.len(),
            source_bytes,
            self.metadata_bytes,
            u64::from(container.width) * u64::from(container.height),
            masks,
            container.sample_bytes(),
            if container.color == 4 { 5 } else { 4 },
            self.fill_scratch_bytes(profile),
        )?;
        for layer in &self.layers {
            layer.validate(container.color, container.sample_bytes())?;
        }
        for mask in self.masks.iter().chain(self.groups.iter().map(|g| &g.mask)) {
            mask.validate(container.sample_bytes())?;
        }
        Ok(())
    }

    /// Keep the existing decoder's names/properties/tree interpretation while
    /// removing all original channel data. Its signed-bound conversion and u16
    /// row count cannot corrupt raw-channel framing. Each admitted record keeps
    /// its ordinal and exact metadata bytes; channels=0, rectangle=0. The tiny
    /// RGB canvas/composite belong only to this metadata view, never the document.
    pub fn metadata_psd(&self) -> Vec<u8> {
        let mut length = 0;
        blood::group_view_length(self.metadata.len(), self.metadata_bytes, &mut length);
        let mut bytes = vec![0; length];
        blood::group_view(self.info, &self.metadata, &mut bytes);
        bytes
    }

    pub fn verify(&self, psd: &Psd) -> Result<(), String> {
        let groups_match = self.groups.len() == psd.groups().len()
            && self.groups.iter().enumerate().all(|(i, g)| {
                psd.groups()
                    .get(&(i as u32 + 1))
                    .is_some_and(|parsed| parsed.parent_id() == g.parent)
            });
        let layers_match = self.parents.len() == psd.layers().len()
            && self
                .parents
                .iter()
                .zip(psd.layers())
                .all(|(parent, layer)| *parent == layer.parent_id());
        if !groups_match || !layers_match {
            return Err("PSD layer decoder disagrees with bounded group record framing".into());
        }
        Ok(())
    }
}

/// `psd_layer_records`' blend numbers as file keys, in
/// `crate::psd::map_psd_blend` order (index + 1 is that number). The export side reads the same table backwards
/// (`psd_export::blend_key`), so there is exactly one key table here; the reader of a layer's own key
/// has Blood's (`blood/psd_layer_records.blood`, `pass` in front).
pub(crate) const PSD_BLEND_KEYS: [[u8; 4]; 27] = [
    *b"norm", *b"diss", *b"dark", *b"mul ", *b"idiv", *b"lbrn", *b"dkCl", *b"lite", *b"scrn",
    *b"div ", *b"lddg", *b"lgCl", *b"over", *b"sLit", *b"hLit", *b"vLit", *b"lLit", *b"pLit",
    *b"hMix", *b"diff", *b"smud", *b"fsub", *b"fdiv", *b"hue ", *b"sat ", *b"colr", *b"lum ",
];
