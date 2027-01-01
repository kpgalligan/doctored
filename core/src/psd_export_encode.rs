//! RGB PSD and PSB serialization at 8, 16 and 32 bits: PackBits rows, channel
//! planes, layer records, image resources and the white-matted composite
//! preview. At 32 bits (`psd_export_float`, [`write_psd32`]) every
//! plane is Raw ([`raw_plane`]), the records travel in Photoshop's `Lr32` tail
//! block after an EMPTY layer-information sub-section and the global layer
//! mask, and the composite is stored Raw. Framing follows Adobe's public file format specification:
//! https://www.adobe.com/devnet-apps/photoshop/fileformatashtml/
//! Nothing here decides WHAT is written — `psd_export` owns the record walk,
//! the refusals and the loss inventory; this module only lays bytes down.
//!
//! The bytes are Blood's: the rows, a record but for its bodies and the resources are `blood/psd_export_encode.blood`'s, the files' framing
//! `blood/psd_export_file.blood`'s, a run of pixels into a plane `blood/psd_export_planes.blood`'s. What is here holds the file, the
//! planes and the bodies, and puts each where Blood says.
//!
//! `large` is the PSB form (`psd_framing`): version 2, u64 layer-section and
//! channel lengths, u32 RLE row counts. `large == false` writes exactly the
//! bytes the classic writer always wrote. [`layer_info_counted_into`] and
//! [`image_resources`] are the two bodies a layered TIFF carries in its own
//! tags (`tiff_layers`), so all three containers share one record serializer.
//!
//! `tests/fixtures/psd_10c/*.psd` are committed goldens of the 8-bit writer's exact bytes:
//! regenerate them ONLY with an intentional 8-bit writer change, with
//! `DR_PSD_EXPORT_FIXTURES=tests/fixtures/psd_10c make t F=psd_export`.

use image::RgbaImage;

use crate::blood;
use crate::blood_host::refusable;
use crate::doc_sampler::ColorSampler;
use crate::metadata::Resolution;
use crate::native_stream::{gather, laid, put_laid};
use crate::precision_image::PrecisionImage;
use crate::style::GlobalLight;

/// Appends `len` bytes to `out`, which `write` fills.
pub(crate) fn appended(out: &mut Vec<u8>, len: usize, write: impl FnOnce(&mut [u8])) {
    let at = out.len();
    out.resize(at + len, 0);
    write(&mut out[at..]);
}

/// The bytes of one row's count in an RLE table: a u16, or a u32 in a PSB.
fn count_bytes(large: bool) -> usize {
    if large {
        4
    } else {
        2
    }
}

/// PackBits one row (`psd_export_encode.packed` has the rule and its bound).
pub(crate) fn packbits_row(row: &[u8]) -> Vec<u8> {
    let (mut count, mut len) = ([0; 4], 0);
    blood::psd_count_rows(row, row.len(), 1, true, &mut count, &mut len);
    let mut out = vec![0; len];
    blood::psd_pack_rows(row, row.len(), 1, &mut out);
    out
}

/// One channel plane: compression word 1 (RLE), a byte count per row (u16, or
/// u32 when `large`), then the rows. `samples` is exactly `row_bytes * height`
/// bytes, row 0 first. Rows are BYTES, not samples: a 16-bit plane passes
/// `width * 2`, and its big-endian pairs are packed as the byte stream Adobe's
/// format stores.
pub(crate) fn encode_plane(samples: &[u8], row_bytes: u32, height: u32, large: bool) -> Vec<u8> {
    let (row_bytes, rows) = (row_bytes as usize, height as usize);
    let mut out = vec![0; 2 + rows * count_bytes(large)];
    out[1] = 1;
    let mut len = 0;
    blood::psd_count_rows(samples, row_bytes, rows, large, &mut out[2..], &mut len);
    out.reserve_exact(len);
    appended(&mut out, len, |body| {
        blood::psd_pack_rows(samples, row_bytes, rows, body);
    });
    out
}

/// The largest [`encode_plane`] result for a plane of `height` rows of
/// `row_bytes` bytes each: the compression word, the row table (4 bytes a row
/// when `large`, else 2), and each row's all-literal worst case.
pub(crate) fn plane_worst_case(row_bytes: u64, height: u64, large: bool) -> u64 {
    let mut out = 0;
    blood::psd_plane_worst_case(row_bytes, height, large, &mut out);
    out
}

/// One Raw channel plane (the 32-bit form): compression word 0, then the
/// plane's bytes as they stand.
pub(crate) fn raw_plane(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + bytes.len());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(bytes);
    out
}

/// One layer record's 20-byte mask body: its rectangle, the coverage outside
/// it, and whether the mask is disabled. Placement is always absolute.
pub struct MaskBody {
    pub bounds: [i32; 4],
    pub outside: u8,
    pub disabled: bool,
}

/// One layer record. `channels` is written in order, and `mask.is_some()` iff
/// `channels` contains the user-mask id -2.
pub struct Record {
    pub bounds: [i32; 4],
    pub channels: Vec<(i16, Vec<u8>)>,
    pub blend: [u8; 4],
    pub opacity: u8,
    pub clipping: u8,
    pub flags: u8,
    pub mask: Option<MaskBody>,
    pub name: String,
    /// Section divider type: 1 open folder, 2 closed folder, 3 bounding
    /// (closing) record. `None` on an ordinary raster.
    pub divider: Option<u32>,
    /// A Photoshop adjustment block (key, even-length body from
    /// `psd_adjustment::encode`), written after `lsct`. `None` writes nothing.
    pub adjustment: Option<([u8; 4], Vec<u8>)>,
    /// Any further additional layer blocks (key, even-length body), written
    /// last: the `lfx2`/`iOpa` pair of a preserved layer style
    /// (`psd_layer_effects`).
    pub blocks: Vec<([u8; 4], Vec<u8>)>,
    /// The record's layer blending ranges, verbatim (empty = none written).
    pub ranges: Vec<u8>,
}

/// A [`Record`] but for its lists and bodies, as Blood takes it.
#[repr(C)]
pub(crate) struct RecordHead {
    bounds: [i32; 4],
    mask_bounds: [i32; 4],
    blend: [u8; 4],
    opacity: u8,
    clipping: u8,
    flags: u8,
    outside: u8,
    divider: u32,
    /// 1 when there is a mask, 2 when it is disabled, 4 when there is a divider.
    form: u32,
}

/// A record's head, its channels' ids and lengths, and its further blocks' keys and lengths, an adjustment's first.
struct ToldRecord {
    head: RecordHead,
    ids: Vec<i16>,
    data: Vec<u64>,
    keys: Vec<[u8; 4]>,
    bodies: Vec<u64>,
}

impl Record {
    /// The adjustment's block and the further ones.
    fn all_blocks(&self) -> impl Iterator<Item = &([u8; 4], Vec<u8>)> {
        self.adjustment.iter().chain(&self.blocks)
    }

    fn told(&self) -> ToldRecord {
        let mask = self.mask.as_ref();
        ToldRecord {
            head: RecordHead {
                bounds: self.bounds,
                mask_bounds: mask.map_or([0; 4], |mask| mask.bounds),
                blend: self.blend,
                opacity: self.opacity,
                clipping: self.clipping,
                flags: self.flags,
                outside: mask.map_or(0, |mask| mask.outside),
                divider: self.divider.unwrap_or(0),
                form: u32::from(mask.is_some())
                    | u32::from(mask.is_some_and(|mask| mask.disabled)) << 1
                    | u32::from(self.divider.is_some()) << 2,
            },
            ids: self.channels.iter().map(|(id, _)| *id).collect(),
            data: self.channels.iter().map(|(_, d)| d.len() as u64).collect(),
            keys: self.all_blocks().map(|(key, _)| *key).collect(),
            bodies: self.all_blocks().map(|(_, b)| b.len() as u64).collect(),
        }
    }

    /// The record's own length, its channels' data not among it.
    fn len(&self, large: bool) -> Result<usize, String> {
        let (told, mut len) = (self.told(), 0);
        refusable(|refusal| {
            blood::psd_record_len(
                &[told.head],
                &told.ids,
                &told.data,
                self.name.as_bytes(),
                self.ranges.len(),
                &told.keys,
                &told.bodies,
                large,
                &mut len,
                refusal,
            )
        })?;
        Ok(len)
    }

    /// Appends the record, its channels' data not with it.
    fn append(&self, large: bool, out: &mut Vec<u8>) -> Result<(), String> {
        let told = self.told();
        let mut own = vec![self.ranges.as_slice()];
        own.extend(self.all_blocks().map(|(_, body)| body.as_slice()));
        let layout = |fields, refusal| {
            blood::psd_record(
                &[told.head],
                &told.ids,
                &told.data,
                self.name.as_bytes(),
                self.ranges.len(),
                &told.keys,
                &told.bodies,
                large,
                fields,
                refusal,
            )
        };
        gather(out, layout, &own)
    }

    /// The bytes of its channels' data.
    fn data_len(&self) -> usize {
        self.channels.iter().map(|(_, data)| data.len()).sum()
    }
}

/// Appends every record's channel data.
fn append_data(records: &[Record], out: &mut Vec<u8>) {
    for (_, data) in records.iter().flat_map(|record| &record.channels) {
        out.extend_from_slice(data);
    }
}

/// One further image resource a document carries beside the writer's own
/// ([`image_resources`]' `extra`): its id, its Pascal name — empty but for a
/// saved path's (`psd_paths`) — and its body.
pub struct ResourceBlock {
    pub id: u16,
    pub name: String,
    pub body: Vec<u8>,
}

/// One image resource: signature, id, an empty Pascal name and an even-padded
/// body.
pub(crate) fn resource(id: u16, body: &[u8]) -> Vec<u8> {
    resource_named(id, "", body)
}

/// [`resource`] with a Pascal name: its UTF-8 bytes, cut on a character
/// boundary at 255, the length byte and the name padded to an even size.
pub(crate) fn resource_named(id: u16, name: &str, body: &[u8]) -> Vec<u8> {
    gathered(
        |fields, _| blood::psd_resource(id, name.as_bytes(), body.len(), fields),
        &[body],
    )
}

/// [`gather`] of a layout that refuses nothing.
fn gathered(layout: impl FnOnce(u64, u64) -> i32, own: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    gather(&mut out, layout, own).expect("laying a resource out refuses nothing");
    out
}

/// The record count the layer information begins with (`psd_export_encode.record_count`).
fn record_count(records: &[Record], merged_alpha: bool) -> Result<i16, String> {
    let mut count = 0;
    refusable(|refusal| blood::psd_record_count(records.len(), merged_alpha, &mut count, refusal))?;
    Ok(count as i16)
}

/// The layer information all three containers carry, appended straight to
/// `out` (every writer's one-buffer file): the record count, the records,
/// then every record's channel data, padded to an even length; the number
/// of bytes appended, which is [`layer_info_len`]. The count is negative
/// when `merged_alpha` (the first alpha channel is declared the merged
/// transparency), else positive — a Grayscale file whose composite has no
/// alpha plane (#1 phase 3b, `psd_export_gray`), as Photoshop writes its
/// own. `records` is FILE order — bottom-first, with each group's closing
/// divider before its contents and its folder record after them. `large`
/// writes a PSB's u64 channel lengths; a TIFF's block is classic.
pub(crate) fn layer_info_counted_into(
    records: &[Record],
    large: bool,
    merged_alpha: bool,
    out: &mut Vec<u8>,
) -> Result<usize, String> {
    let count = record_count(records, merged_alpha)?;
    let start = out.len();
    out.extend_from_slice(&count.to_be_bytes());
    for record in records {
        record.append(large, out)?;
    }
    append_data(records, out);
    let len = info_padded(out.len() - start);
    out.resize(start + len, 0);
    Ok(len)
}

/// A layer information's length with its padding.
pub(crate) fn info_padded(unpadded: usize) -> usize {
    let mut len = 0;
    blood::psd_info_padded(unpadded, &mut len);
    len
}

/// The same without it: the count, every record's header and every channel's data.
fn info_unpadded(records: &[Record], large: bool) -> Result<usize, String> {
    let mut len = 2;
    for record in records {
        len += record.len(large)? + record.data_len();
    }
    Ok(len)
}

/// The length [`layer_info_counted_into`] appends for `records`, without
/// copying a plane: the count, every record's header and every channel's
/// data, padded to an even length.
pub(crate) fn layer_info_len(records: &[Record], large: bool) -> Result<usize, String> {
    record_count(records, false)?;
    Ok(info_padded(info_unpadded(records, large)?))
}

/// The image-resource section: the ICC profile (1039) whenever `icc` is not
/// empty (a CMYK save without its profile passes none) and print resolution
/// (1005) always; `global_light` writes 1037/1049 and is `Some` exactly when
/// a record carries an `lfx2` block; `color_samplers` writes 1073
/// (`psd_samplers`) when it is non-empty; `extra` is every further
/// `(id, body)` the caller's document carries (layer comps' 1065,
/// `psd_comps`), written last and in order, so an empty slice keeps the prior
/// writer's bytes.
pub(crate) fn image_resources(
    icc: &[u8],
    resolution: Resolution,
    global_light: Option<GlobalLight>,
    color_samplers: &[ColorSampler],
    extra: &[ResourceBlock],
) -> Vec<u8> {
    let light = global_light.map(|light| [light.angle, light.altitude]);
    let samplers: Vec<[u32; 2]> = color_samplers.iter().map(|s| [s.x, s.y]).collect();
    let ids: Vec<u16> = extra.iter().map(|block| block.id).collect();
    let (mut names, mut ends) = (Vec::new(), Vec::new());
    for block in extra {
        names.extend_from_slice(block.name.as_bytes());
        ends.push(names.len());
    }
    let bodies: Vec<usize> = extra.iter().map(|block| block.body.len()).collect();
    let mut own = Vec::new();
    if !icc.is_empty() {
        own.push(icc);
    }
    own.extend(extra.iter().map(|block| block.body.as_slice()));
    let layout = |fields, _| {
        blood::psd_image_resources(
            icc.len(),
            &[resolution.x, resolution.y],
            light.as_ref().map_or(&[], |light| light.as_slice()),
            &samplers,
            &ids,
            &names,
            &ends,
            &bodies,
            fields,
        )
    };
    gathered(layout, &own)
}

/// What Blood frames a whole file from: its header's numbers and its parts' lengths (`psd_export_file.FileRecord`).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct FileRecord {
    width: u32,
    height: u32,
    depth: u32,
    color: u32,
    large: u32,
    gray: u32,
    planes: u64,
    inks: u64,
    spot_rows: u64,
    spot_bytes: u64,
    records: u64,
    /// The layer information's length without its padding.
    info: u64,
    resources: u64,
    tail: u64,
}

impl FileRecord {
    /// TEST SEAM: a file of `[width, height, depth, color]` whose records, their bytes, resources, tail and spot rows are only said, for
    /// lengths no test can hold.
    pub(crate) fn said(
        [width, height, depth, color]: [u32; 4],
        planes: u64,
        [records, info, resources, tail, spot_bytes]: [u64; 5],
        large: bool,
    ) -> Self {
        FileRecord {
            width,
            height,
            depth,
            color,
            large: large.into(),
            planes,
            records,
            info,
            resources,
            tail,
            spot_bytes,
            ..FileRecord::default()
        }
    }
}

/// TEST SEAM: the length of a nameless record whose channels' data is only said to be `data` long.
pub(crate) fn said_record_len(data: &[u64], large: bool) -> Result<usize, String> {
    let blank = Record {
        bounds: [0; 4],
        channels: Vec::new(),
        blend: *b"norm",
        opacity: 255,
        clipping: 0,
        flags: 0,
        mask: None,
        name: String::new(),
        divider: None,
        adjustment: None,
        blocks: Vec::new(),
        ranges: Vec::new(),
    };
    let (ids, mut len) = (vec![0; data.len()], 0);
    let head = [blank.told().head];
    refusable(|refusal| {
        blood::psd_record_len(
            &head,
            &ids,
            data,
            &[],
            0,
            &[],
            &[],
            large,
            &mut len,
            refusal,
        )
    })?;
    Ok(len)
}

/// Serializes a complete PSD (`large == false`, version 1) or PSB (`large`,
/// version 2) at `depth` (8 or 16) in `color_mode` (3 RGB, 4 CMYK — #1's
/// flattened CMYK save, `cmyk_io` —, 1 Grayscale, #1 phase 3b, or 9 Lab,
/// #1 Lab phase 3b). `records`, `global_light` and `color_samplers` are
/// [`layer_info_counted_into`]'s and [`image_resources`]'s; a Grayscale file with ONE
/// composite plane and a Lab file with THREE write a positive record count
/// (`layer_info_counted_into`), every other file a negative one.
/// `composite` is the canvas-sized preview as row-major byte planes, one per
/// channel the header declares: for RGB four ALREADY-MATTED planes in R, G,
/// B, A order (`composite_planes8`/`composite_planes16`), stored white-matted
/// the way every classic writer stores it; for CMYK the four ink planes as
/// stored (`max − ink`); for Grayscale the one white-matted gray plane
/// (`psd_export_gray::composite_plane_gray`); for Lab the L, a and b planes
/// matted over Lab white (`psd_export_lab::composite_planes_lab`). A 32-bit
/// file is [`write_psd32`]'s. `spots` (`psd_spot`, #1 1b-1) are declared
/// after the composite: their planes' rows follow its rows in the RLE table
/// and body, and their resources (`psd_spot_records::encode_resources`)
/// follow the others, leading with the merged transparency's entry when the
/// count is negative. `extra_resources` are [`image_resources`]' `extra`.
/// The file is laid into ONE buffer reserved at its exact prefix plus the
/// composite's RLE worst case and the spot rows, the records' channel data
/// copied straight into it ([`write_psd32`]'s pattern).
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_psd(
    width: u32,
    height: u32,
    depth: u16,
    color_mode: u16,
    icc: &[u8],
    resolution: Resolution,
    global_light: Option<GlobalLight>,
    color_samplers: &[ColorSampler],
    records: &[Record],
    composite: &[Vec<u8>],
    large: bool,
    tail: &[crate::psd_layer_effects::Block],
    spots: &crate::psd_spot::SpotPlanes,
    extra_resources: &[ResourceBlock],
) -> Result<Vec<u8>, String> {
    let mut file = FileRecord {
        width,
        height,
        depth: depth.into(),
        color: color_mode.into(),
        large: large.into(),
        planes: composite.len() as u64,
        inks: spots.inks.len() as u64,
        spot_rows: spots.rows.len() as u64,
        records: records.len() as u64,
        ..FileRecord::default()
    };
    let lens: Vec<usize> = composite.iter().map(Vec::len).collect();
    let mut merged_alpha = false;
    refusable(|refusal| blood::psd_file_checked(&[file], &lens, &mut merged_alpha, refusal))?;
    let info_len = layer_info_len(records, large)?;
    refusable(|refusal| blood::psd_spots_checked(&[file], refusal))?;
    let mut resources = image_resources(
        icc,
        resolution,
        global_light,
        color_samplers,
        extra_resources,
    );
    let inks: Vec<(&str, [f64; 3], u8)> = spots
        .inks
        .iter()
        .map(|(name, lab, solidity)| (name.as_str(), *lab, *solidity))
        .collect();
    // The count is negative only when some record is written.
    let transparency = merged_alpha && !records.is_empty();
    resources.extend_from_slice(&crate::psd_spot_records::encode_resources(
        &inks,
        transparency,
    ));
    let tail = crate::psd_patterns::encode_tail(tail);
    file.info = info_len as u64;
    file.resources = resources.len() as u64;
    file.tail = tail.len() as u64;
    file.spot_bytes = spots.rows.iter().map(|row| row.len() as u64).sum();
    // The file in ONE buffer (`write_psd32`'s pattern): the exact prefix,
    // the composite's RLE worst case and the spot rows as encoded, so the
    // records and this buffer are the only copies of the planes it holds.
    let mut capacity = 0;
    blood::psd_file_capacity(&[file], &mut capacity);
    let mut out = Vec::new();
    out.try_reserve_exact(capacity)
        .map_err(|_| "PSD export cannot hold its file in memory".to_string())?;
    let opening = |fields, refusal| blood::psd_file_opening(&[file], fields, refusal);
    gather(&mut out, opening, &[&resources])?;
    drop(resources);

    if layer_info_counted_into(records, large, merged_alpha, &mut out)? != info_len {
        return Err("internal error: the PSD layer information changed length".into());
    }
    // No global layer mask, the tail, and RLE.
    let closing = |fields, _| blood::psd_file_closing(4, 1, fields);
    gather(&mut out, closing, &[&tail])?;
    // The row-count table is reserved as zeros, and each plane's counts are set as its
    // rows are counted, before they are packed behind it.
    let (rows, width) = (height as usize, count_bytes(large));
    let row_bytes = lens.first().map_or(0, |len| len / rows);
    let mut at = out.len();
    out.resize(at + (composite.len() * rows + spots.rows.len()) * width, 0);
    for plane in composite {
        let (table, mut len) = (&mut out[at..at + rows * width], 0);
        blood::psd_count_rows(plane, row_bytes, rows, large, table, &mut len);
        at += rows * width;
        appended(&mut out, len, |body| {
            blood::psd_pack_rows(plane, row_bytes, rows, body);
        });
    }
    for (index, row) in spots.rows.iter().enumerate() {
        blood::psd_set_row_count(&mut out[at..], index * width, row.len(), large);
        out.extend_from_slice(row);
    }
    refusable(|refusal| blood::psd_file_fits(out.len(), large, refusal))?;
    Ok(out)
}

/// An open or closed folder record's `lsct` in Photoshop's own 16-byte form
/// (#1 phase 3b, M4; Lab phase 3b, L3): the divider type, `8BIM`, the
/// blend key and the sub-type (0, normal), moved to the head of `blocks` —
/// the byte position the record's own `divider` gave it — where the writer's
/// default form is 12 bytes. A closing divider and every other record are
/// untouched.
pub(crate) fn photoshop_folder_lsct(record: &mut Record) {
    let Some(divider) = record.divider else {
        return;
    };
    let (mut body, mut folder) = (vec![0; 16], false);
    blood::psd_folder_section(divider, &record.blend, &mut body, &mut folder);
    if folder {
        record.divider = None;
        record.blocks.insert(0, (*b"lsct", body));
    }
}

/// A complete 32-bit RGB PSD (`large == false`) or PSB, written in
/// Photoshop's 32-bit form as Photoshop 26.10.0 writes its own:
/// header depth 32, four channels, `PHOTOSHOP_HDR_COLOR_MODE_DATA` of `psd_export_file.blood` as the
/// color-mode data, [`image_resources`] (`icc` is the caller's: the
/// document profile's linear twin, `icc_builtin::linear_twin`), an EMPTY
/// layer-information sub-section, no global layer mask, an empty `Mt32` tail
/// block (the merged-transparency declaration), then the records in an
/// `Lr32` tail block — [`layer_info_counted_into`]'s body with a POSITIVE count, since
/// `Mt32` declares the merged alpha — zero-padded to a multiple of four (both
/// blocks' lengths u64 in a PSB, `psd_framing::long_length`), then
/// `tail`; the composite is Raw, its four planes (R, G, B, A, each
/// `width · height` big-endian f32) appended by `composite`.
///
/// The file is laid into ONE buffer of its exact final size, the records'
/// channel data copied straight into it: the record list and the file are
/// the only two copies of the planes this ever holds, which is what the
/// float save's admission charges (`psd_export_float`'s module doc).
///
/// `gray` (#1 phase 3c) writes Photoshop's 32-bit Grayscale form instead,
/// as its `layers32.psd` (take2): header channels 1 and colour mode 1, the
/// same color-mode data, NO `Mt32` block (Photoshop's gray files carry no
/// merged alpha, phase 3b's M1), the `Lr32` count positive as before, and a
/// composite of ONE Raw plane (`width · height` big-endian f32).
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_psd32(
    width: u32,
    height: u32,
    icc: &[u8],
    resolution: Resolution,
    global_light: Option<GlobalLight>,
    color_samplers: &[ColorSampler],
    records: &[Record],
    large: bool,
    tail: &[crate::psd_layer_effects::Block],
    gray: bool,
    composite: &dyn Fn(&mut Vec<u8>) -> Result<(), String>,
    extra_resources: &[ResourceBlock],
) -> Result<Vec<u8>, String> {
    let mut file = FileRecord {
        width,
        height,
        depth: 32,
        large: large.into(),
        gray: gray.into(),
        planes: if gray { 1 } else { 4 },
        records: records.len() as u64,
        ..FileRecord::default()
    };
    refusable(|refusal| blood::psd_canvas_checked(&[file], refusal))?;
    record_count(records, false)?;
    file.info = info_unpadded(records, large)? as u64;
    let tail = crate::psd_patterns::encode_tail(tail);
    let resources = image_resources(
        icc,
        resolution,
        global_light,
        color_samplers,
        extra_resources,
    );
    file.resources = resources.len() as u64;
    file.tail = tail.len() as u64;
    let (mut total, mut padding) = (0, 0);
    let opening = laid(|fields, refusal| {
        blood::psd_file_opening32(&[file], &mut total, &mut padding, fields, refusal)
    })?;
    let mut out = Vec::with_capacity(total);
    put_laid(&mut out, &opening, &[&resources])?;
    for record in records {
        record.append(large, &mut out)?;
    }
    append_data(records, &mut out);
    let closing = |fields, _| blood::psd_file_closing(padding, 0, fields);
    gather(&mut out, closing, &[&tail])?;
    composite(&mut out)?;
    if out.len() != total {
        return Err("internal error: the 32-bit PSD composite does not match the canvas".into());
    }
    Ok(out)
}

/// A plane's samples at 8 bits, `round(v / 257)`, else big-endian: [`form`]'s first bit.
pub(crate) const EIGHT: u32 = 1;
/// A composite's, matted over white (`psd_export_planes.matte`, Lab's over Lab white); or, of one plane's own samples, `max − v`.
pub(crate) const MATTED: u32 = 2;
pub(crate) const INVERTED: u32 = 2;

/// The bits a run of samples crosses with.
pub(crate) fn form(eight: bool, second: u32) -> u32 {
    if eight {
        EIGHT | second
    } else {
        second
    }
}

/// `N` planes of `pixels` samples, `bytes` each, from ONE walk of `runs`: each is sized for them up front, and `write(k, run, out)` puts a
/// run's samples in plane `k`.
pub(crate) fn planes_of<'a, P: 'a, const N: usize>(
    pixels: usize,
    bytes: usize,
    runs: impl Iterator<Item = &'a [P]>,
    write: impl Fn(usize, &[P], &mut [u8]),
) -> [Vec<u8>; N] {
    let mut planes: [Vec<u8>; N] = std::array::from_fn(|_| Vec::with_capacity(pixels * bytes));
    for run in runs {
        for (k, plane) in planes.iter_mut().enumerate() {
            appended(plane, run.len() * bytes, |out| write(k, run, out));
        }
    }
    planes
}

/// The pixel component a record's `k`-th channel holds: ids -1, 0, 1, 2 are alpha, red, green and blue.
pub(crate) const RECORD_ORDER: [usize; 4] = [3, 0, 1, 2];

/// The four white-matted composite planes of an 8-bit canvas, row-major bytes
/// in R, G, B, A order. Alpha is stored straight.
pub(crate) fn composite_planes8(composite: &RgbaImage) -> [Vec<u8>; 4] {
    let samples = composite.as_raw().as_chunks::<4>().0;
    std::array::from_fn(|component| {
        let mut plane = vec![0; samples.len()];
        blood::psd_plane8(samples, component, true, &mut plane);
        plane
    })
}

/// The same four planes for a 16-bit canvas, each sample big-endian.
pub(crate) fn composite_planes16(
    composite: &PrecisionImage,
    width: u32,
    height: u32,
) -> Result<[Vec<u8>; 4], String> {
    if composite.dimensions() != (width, height) {
        return Err("PSD composite preview does not match the canvas".into());
    }
    let runs = composite
        .runs_rgba16()
        .ok_or("16-bit PSD export requires an RGBA16 UNORM projection")?;
    let count = width as usize * height as usize;
    Ok(planes_of(count, 2, runs, |k, run, out| {
        blood::psd_plane16(run, k, MATTED, out);
    }))
}

/// [`flattened_planes16`]'s answer: the Composite record's `(id, encoded
/// plane)` channels and the image data's four raw planes.
pub(crate) type FlattenedPlanes16 = (Vec<(i16, Vec<u8>)>, [Vec<u8>; 4]);

/// A flattened 16-bit PSD or PSB's two forms of `projection` from ONE walk of
/// its runs (`runs_rgba16`), each pixel's alpha read once: the Composite
/// record's channels, exactly what `psd_export16::channels16` answers (ids
/// -1, 0, 1, 2, each [`encode_plane`]d), and the image data's planes,
/// exactly what [`composite_planes16`] answers (R, G, B matted, A straight). The walk fills seven raw planes, each sized
/// for the canvas up front (A, R, G, B, matted R, G, B: 14 bytes a pixel);
/// then the record's R, G and B are encoded and each raw plane dropped in
/// turn, and A is encoded and its raw plane moved into the composite's
/// alpha slot, so the peak is the seven raw planes beside one encoded
/// plane, inside `rgb16_save_plan`. The same two refusals as
/// [`composite_planes16`].
pub(crate) fn flattened_planes16(
    projection: &PrecisionImage,
    width: u32,
    height: u32,
    large: bool,
) -> Result<FlattenedPlanes16, String> {
    if projection.dimensions() != (width, height) {
        return Err("PSD composite preview does not match the canvas".into());
    }
    let runs = projection
        .runs_rgba16()
        .ok_or("16-bit PSD export requires an RGBA16 UNORM projection")?;
    let count = width as usize * height as usize;
    // A, R, G, B, then matted R, G, B.
    let planes = planes_of(count, 2, runs, |k, run, out| match k {
        0..4 => {
            blood::psd_plane16(run, RECORD_ORDER[k], 0, out);
        }
        _ => {
            blood::psd_plane16(run, k - 4, MATTED, out);
        }
    });
    let [a, r, g, b, mr, mg, mb] = planes;
    let row = width * 2;
    let encoded = |plane: Vec<u8>| encode_plane(&plane, row, height, large);
    let (r, g, b) = (encoded(r), encoded(g), encoded(b));
    let alpha = encode_plane(&a, row, height, large);
    Ok((vec![(-1, alpha), (0, r), (1, g), (2, b)], [mr, mg, mb, a]))
}
