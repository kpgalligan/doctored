//! A PSD's layers and groups, as its layer records name, flag and nest them (KERNEL): what Doctored used of the `psd` crate 0.3.5,
//! and the types it filled. The reader is Blood's (`blood/psd_layer_records.blood`), ported from that crate, whose copyright and
//! license notice stand there and in the app's acknowledgements.
//!
//! [`Psd::from_bytes`] is handed `GroupRecords::metadata_psd`'s view of a file: the records themselves, without channels or
//! rectangles, in a PSD of one pixel. It reads the header's depth and colour mode and the layer and mask section, a record's
//! channel table and its channels' framing included, so any PSD's layer section answers as the crate answered. The
//! crate also read what no caller asked for, and this does not: the image resources (the Slices alone), the stored composite and the
//! layers' pixels. Doctored reads those from the file itself (`psd_container`, `psd_layer_pixels`).
//!
//! **Its quirks are kept**, since the imports are written around them:
//! - [`Psd::layers`] is ordered TOP-to-bottom, and a group's id is its place, from 1, among the folders opened on the way
//!   down.
//! - A layer takes its name from `luni` where the record has one, whatever the Pascal name says, which is read as UTF-8 and
//!   not as Mac Roman; the last `luni` and the last `lsct` of a record count. A group takes its opening record's name.
//! - [`PsdLayer::visible`] is the record's HIDDEN flag and [`PsdLayer::is_clipping_mask`] is true of a clipping BASE.
//! - Of a divider other than 1, 2 or 3 the record is a layer. A bounding divider with no folder open closes the root, group 0.
//!
//! **Refusals.** The crate answered some malformed records with an error and panicked at the rest, which `psd_import` caught. Both
//! are its two sentences still: the error's own words after "PSD layer parser refused this file: ", and "PSD layer parser
//! refused malformed or unsupported data" for a read past the section, a text that is not UTF-16, ZIP channels,
//! channel rows that are not there and a record after the root has closed.

use std::collections::HashMap;
use std::ops::Range;

use crate::blood;
use crate::blood_host::{refusable, Lists};

/// Bits per color channel in the channels of the image
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum PsdDepth {
    One = 1,
    Eight = 8,
    Sixteen = 16,
    ThirtyTwo = 32,
}

/// The color mode of the file
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub(crate) enum ColorMode {
    Bitmap = 0,
    Grayscale = 1,
    Indexed = 2,
    Rgb = 3,
    Cmyk = 4,
    Multichannel = 7,
    Duotone = 8,
    Lab = 9,
}

/// What a PSD's header and layer records say (module doc).
#[derive(Debug)]
pub(crate) struct Psd {
    depth: PsdDepth,
    color_mode: ColorMode,
    layers: Vec<PsdLayer>,
    groups: HashMap<u32, PsdGroup>,
}

/// A layer within a PSD file
#[derive(Debug)]
pub(crate) struct PsdLayer {
    name: String,
    opacity: u8,
    visible: bool,
    clipping_mask: bool,
    blend_mode: i32,
    parent_id: Option<u32>,
}

/// A group of layers within a PSD file
#[derive(Debug)]
pub(crate) struct PsdGroup {
    name: String,
    contained_layers: Range<usize>,
    parent_id: Option<u32>,
}

/// How many counts `blood/psd_layer_records.blood` hands over before the layers, for a layer and for a group.
const HEAD: usize = 3;
const LAYER: usize = 7;
const GROUP: usize = 6;

impl Psd {
    /// The layers and groups of a PSD file's bytes, or the sentence they are refused with.
    pub(crate) fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut read = Lists::default();
        refusable(|refusal| {
            // Taking lists refuses nothing.
            let taken = Lists::taken(|context| blood::psd_layer_records(bytes, context, refusal));
            let (answer, lists) = taken.unwrap_or_default();
            read = lists;
            answer
        })?;
        let (head, rest) = read.counts.split_at(HEAD);
        let (layers, groups) = rest.split_at(head[2] * LAYER);
        let name = |start: usize, end: usize| {
            String::from_utf8_lossy(&read.bytes[start..end]).into_owned()
        };
        let parent = |id: usize| (id > 0).then_some(id as u32);
        let layer =
            |&[start, end, opacity, visible, clipping, blend, group]: &[usize; LAYER]| PsdLayer {
                name: name(start, end),
                opacity: opacity as u8,
                visible: visible != 0,
                clipping_mask: clipping != 0,
                blend_mode: blend as i32,
                parent_id: parent(group),
            };
        let group = |&[start, end, id, of, first, last]: &[usize; GROUP]| {
            let group = PsdGroup {
                name: name(start, end),
                contained_layers: first..last,
                parent_id: parent(of),
            };
            (id as u32, group)
        };
        let layers = layers.as_chunks().0.iter().map(layer).collect();
        let groups = groups.as_chunks().0.iter().map(group).collect();
        Ok(Self {
            depth: match head[0] {
                1 => PsdDepth::One,
                8 => PsdDepth::Eight,
                16 => PsdDepth::Sixteen,
                _ => PsdDepth::ThirtyTwo,
            },
            color_mode: match head[1] {
                0 => ColorMode::Bitmap,
                1 => ColorMode::Grayscale,
                2 => ColorMode::Indexed,
                3 => ColorMode::Rgb,
                4 => ColorMode::Cmyk,
                7 => ColorMode::Multichannel,
                8 => ColorMode::Duotone,
                _ => ColorMode::Lab,
            },
            layers,
            groups,
        })
    }

    /// The number of bits per channel
    pub(crate) fn depth(&self) -> PsdDepth {
        self.depth
    }

    /// The color mode of the file
    pub(crate) fn color_mode(&self) -> ColorMode {
        self.color_mode
    }

    /// Get all of the layers in the PSD, the top one first
    pub(crate) fn layers(&self) -> &[PsdLayer] {
        &self.layers
    }

    /// Get all of the groups in the PSD, by id
    pub(crate) fn groups(&self) -> &HashMap<u32, PsdGroup> {
        &self.groups
    }
}

impl PsdLayer {
    /// Get the name of the layer
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// The opacity of the layer
    pub(crate) fn opacity(&self) -> u8 {
        self.opacity
    }

    /// Whether the record's HIDDEN flag is set (module doc)
    pub(crate) fn visible(&self) -> bool {
        self.visible
    }

    /// If true, the layer is a clipping BASE (module doc)
    pub(crate) fn is_clipping_mask(&self) -> bool {
        self.clipping_mask
    }

    /// The blending mode of the layer, as `psd::map_psd_blend` numbers them
    pub(crate) fn blend_mode(&self) -> i32 {
        self.blend_mode
    }

    /// If this layer is part of a group this will return the group's ID
    pub(crate) fn parent_id(&self) -> Option<u32> {
        self.parent_id
    }
}

impl PsdGroup {
    /// Get the name of the group
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// Where in [`Psd::layers`] everything the group holds is, what its own groups hold included. An empty group's has its
    /// place too.
    pub(crate) fn contained_layers(&self) -> Range<usize> {
        self.contained_layers.clone()
    }

    /// If this group is part of another this will return that one's ID
    pub(crate) fn parent_id(&self) -> Option<u32> {
        self.parent_id
    }
}
