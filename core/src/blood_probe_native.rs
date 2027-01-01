//! The native file's streams, its retained sources' tables and its caps, for `core/tests/blood_native_{sources,sizes}.rs`: each
//! through its own adapter under plain types.

use std::sync::Arc;

use crate::drdc::capacity as caps;
use crate::job_control::{DrJobControl, JobContext};
use crate::native_sources::{self as sources, Binding, PendingSources, SourceTable};
use crate::native_stream::{NativeFile, NativeSink, Payload, Reader};
use crate::precision_sampling::GeometryFilter;
use crate::source_asset::{SourceAsset, SourceLink, SourcePixels};
use crate::source_attachment::AttachmentDescriptor;
use crate::source_transform::{bounds, SourceTransform};

pub const MAX_NATIVE_BYTES: u64 = crate::precision_native::MAX_NATIVE_BYTES;
pub const MAX_DECODED_BYTES: u64 = crate::drdc::MAX_DRDC_DECODED_BYTES;

pub fn is_native_magic(head: &[u8]) -> bool {
    crate::native_magic::is_native_magic(head)
}

pub fn file_is_native(path: &str) -> bool {
    crate::native_magic::file_is_native(path)
}

// ----------------------------------------------------------- the tables read --

/// Where a table is read from: bytes in memory, or a file opened by the typed reader under a limit, or by the byte one. `cut`
/// shortens the file once it is open.
#[derive(Clone, Copy, Debug)]
pub enum Input<'a> {
    Bytes(&'a [u8]),
    Typed {
        path: &'a str,
        limit: u64,
        cut: Option<u64>,
    },
    Byte {
        path: &'a str,
        cut: Option<u64>,
    },
}

/// What a table is asked with: how many layers the file has, the table's version, and words 67's (or 72's) and 78's claims.
#[derive(Clone, Copy, Debug)]
pub struct Question {
    /// The bytes passed over first.
    pub from: u64,
    pub records: usize,
    pub version: u32,
    pub claims: [bool; 2],
}

/// The reader after a table: what is left and what it holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct After {
    pub remaining: usize,
    pub held: u64,
}

/// What a table is read as, with the reader after it. Beside it goes how many positional reads of a file were made.
pub type Read<T> = Result<(T, After), String>;

#[derive(Clone, Debug, PartialEq)]
pub struct AssetRead {
    pub id: String,
    pub revision: String,
    pub depth: u8,
    pub profile: Vec<u8>,
    pub dimensions: (u32, u32),
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BindingRead {
    pub layer: usize,
    pub asset: usize,
    pub transform: [u64; 6],
    pub filter: u8,
    pub link: Option<(String, String)>,
    pub dropped: bool,
}

/// Everything a parsed table says.
#[derive(Clone, Debug, PartialEq)]
pub struct Tables {
    pub assets: Vec<AssetRead>,
    pub bindings: Vec<BindingRead>,
    /// The bindings that are left once the dropped ones are gone, by layer, with their links.
    pub kept: Vec<(usize, Option<(String, String)>)>,
    /// Each camera original's bytes with its descriptor, and each attachment's descriptor with its resources.
    pub originals: Result<Vec<Original>, String>,
    pub descriptors: Result<(), String>,
    /// What it holds, its float masters' pixels, its pool's bytes and its largest attachment.
    pub sizes: [u64; 4],
    pub float_original: bool,
}

/// An asset's camera original and attachment: the bytes with the descriptor's JSON.
pub type Original = (Option<(Vec<u8>, String)>, Option<(Vec<Vec<u8>>, String)>);

/// `work` over the reader of `input`, past the first `from` bytes, and the reader after it.
pub(super) fn over<T>(
    input: Input<'_>,
    from: u64,
    work: impl FnOnce(&mut Reader<'_>) -> Result<T, String>,
) -> (Read<T>, u64) {
    let run = |mut reader: Reader<'_>| {
        reader.take_payload(from)?;
        let made = work(&mut reader)?;
        let after = After {
            remaining: reader.remaining(),
            held: reader.held_bytes(),
        };
        Ok((made, after))
    };
    let (file, path, cut) = match input {
        Input::Bytes(bytes) => return (run(Reader::new(bytes)), 0),
        Input::Typed { path, limit, cut } => (NativeFile::open(path, limit, 0), path, cut),
        Input::Byte { path, cut } => (NativeFile::open_byte(path), path, cut),
    };
    let file = match file {
        Ok(file) => file,
        Err(why) => return (Err(why), 0),
    };
    if let Some(length) = cut {
        let file = std::fs::OpenOptions::new().write(true).open(path);
        file.and_then(|file| file.set_len(length))
            .expect("the file is the test's own");
    }
    (run(Reader::over_file(&file)), file.reads())
}

fn payload(payload: &Payload<'_>) -> Result<Vec<u8>, String> {
    payload.head(payload.len() as usize)
}

fn link(link: &Option<Arc<SourceLink>>) -> Option<(String, String)> {
    link.as_ref()
        .map(|link| (link.path.clone(), link.sha256.clone()))
}

fn tables(read: &PendingSources<'_>) -> Result<Tables, String> {
    let assets = read.assets.iter().map(|a| {
        Ok(AssetRead {
            id: a.id.into(),
            revision: a.revision_id.into(),
            depth: a.depth,
            profile: a.profile.to_vec(),
            dimensions: a.dimensions,
            pixels: payload(&a.png)?,
        })
    });
    let assets = assets.collect::<Result<_, String>>()?;
    let (pool, most) = read.raw_locals_claim();
    let descriptors = read.validate_raw_descriptors();
    let originals = read.originals(JobContext::NONE).and_then(|made| {
        let each = made.into_iter().map(|(raw, attachment)| {
            let raw = raw
                .map(|raw| Ok::<_, String>((raw.encoded.to_vec(), raw.descriptor.to_json()?)))
                .transpose()?;
            let attachment = attachment
                .map(|a| {
                    let resources = a.resources.iter().map(|r| r.to_vec()).collect();
                    Ok::<_, String>((resources, a.descriptor.to_json()?))
                })
                .transpose()?;
            Ok((raw, attachment))
        });
        each.collect()
    });
    Ok(Tables {
        assets,
        kept: (read.materialize_bindings().iter())
            .map(|b| (b.layer, link(&b.link)))
            .collect(),
        bindings: (read.bindings.iter().zip(read.links()))
            .map(|(b, link)| BindingRead {
                layer: b.layer,
                asset: b.asset,
                transform: match b.transform {
                    SourceTransform::Affine(matrix) => matrix.map(f64::to_bits),
                    SourceTransform::Projective(_) => [0; 6],
                },
                filter: b.filter as u8,
                link: link.map(|(path, sha256)| (path.into(), sha256.into())),
                dropped: b.dropped,
            })
            .collect(),
        originals,
        descriptors,
        sizes: [
            read.nonpixel_retained_bound(),
            read.float_master_pixels(),
            pool,
            most as u64,
        ],
        float_original: read.float_raw_master_present(),
    })
}

/// The parse alone, then everything it says.
pub fn parse(input: Input<'_>, q: Question) -> (Read<Tables>, u64) {
    over(input, q.from, |reader| {
        let [float, float_raw] = q.claims;
        let read = PendingSources::parse(reader, q.records, q.version, float, float_raw)?;
        tables(&read)
    })
}

/// The parse with nothing copied out of it: how many assets and what the table holds.
pub fn parse_alone(input: Input<'_>, q: Question) -> (Read<(usize, u64)>, u64) {
    over(input, q.from, |reader| {
        let [float, float_raw] = q.claims;
        let read = PendingSources::parse(reader, q.records, q.version, float, float_raw)?;
        Ok((read.assets.len(), read.nonpixel_retained_bound()))
    })
}

/// The payloads' copies under a job.
pub fn copies(input: &[u8], q: Question, control: &DrJobControl) -> Result<usize, String> {
    let (made, _) = over(Input::Bytes(input), q.from, |reader| {
        let [float, float_raw] = q.claims;
        let read = PendingSources::parse(reader, q.records, q.version, float, float_raw)?;
        Ok(read.originals(JobContext::new(control))?.len())
    });
    made.map(|(count, _)| count)
}

pub fn skip_contents(
    input: Input<'_>,
    assets: usize,
    float: bool,
    aliases: bool,
) -> (Read<(Vec<usize>, bool)>, u64) {
    over(input, 0, |reader| {
        sources::skip_contents_table(reader, assets, float, aliases)
    })
}

pub fn skip_stack(input: Input<'_>, records: usize) -> (Read<()>, u64) {
    over(input, 0, |reader| {
        sources::skip_stack_mode_table(reader, records)
    })
}

/// `raw_local_attachment`'s check of a descriptor against its resources.
pub fn local_masks(
    descriptor: &AttachmentDescriptor,
    resources: &[&[u8]],
    has_raw: bool,
    dimensions: (u32, u32),
) -> Result<(), String> {
    let resources = resources.iter().copied();
    crate::raw_local_attachment::validate(descriptor, resources, has_raw, dimensions)
}

// -------------------------------------------------------- the tables written --

/// A layer's hold on a master.
#[derive(Clone)]
pub struct Bound {
    pub layer: usize,
    pub asset: Arc<SourceAsset>,
    pub transform: SourceTransform,
    pub filter: GeometryFilter,
    pub link: Option<Arc<SourceLink>>,
}

/// A sink in memory that keeps every call made on it and may refuse from one of them on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trace {
    pub bytes: Vec<u8>,
    /// Each put's length, each payload announced, each patch's place and each cut's.
    pub calls: Vec<(char, u64)>,
    /// The calls that succeed; none for all.
    pub good: Option<usize>,
    /// Whether it has room.
    pub full: bool,
}

impl Trace {
    fn called(&mut self, what: char, number: u64) -> Result<(), String> {
        self.calls.push((what, number));
        match self.good {
            Some(good) if self.calls.len() > good => {
                Err(format!("the disk is full at call {}", self.calls.len()))
            }
            _ => Ok(()),
        }
    }

    // `NativeSink`'s, for an oracle that writes to the same.

    pub fn position(&self) -> u64 {
        self.bytes.len() as u64
    }

    pub fn put(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.called('p', bytes.len() as u64)?;
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    pub fn reserve(&mut self, _additional: usize) -> bool {
        !self.full
    }

    pub fn begin_blob(&mut self, len: u64) -> Result<(), String> {
        self.called('b', len)
    }
}

impl NativeSink for Trace {
    fn position(&self) -> u64 {
        Trace::position(self)
    }
    fn put(&mut self, bytes: &[u8]) -> Result<(), String> {
        Trace::put(self, bytes)
    }
    fn reserve(&mut self, additional: usize) -> bool {
        Trace::reserve(self, additional)
    }
    fn begin_blob(&mut self, len: u64) -> Result<(), String> {
        Trace::begin_blob(self, len)
    }
    fn patch(&mut self, at: u64, bytes: &[u8]) -> Result<(), String> {
        self.called('w', at)?;
        self.bytes.patch(at, bytes)
    }
    fn truncate(&mut self, at: u64) -> Result<(), String> {
        self.called('t', at)?;
        NativeSink::truncate(&mut self.bytes, at)
    }
}

/// The version, the header's bytes, what is held past it, the pixels, and the byte writer's check of them.
pub type TableSizes = (u32, u64, u64, u64, Result<u64, String>);

fn table(depth: u8, bound: &[Bound]) -> Result<SourceTable, String> {
    let mut table = SourceTable::new(depth);
    for b in bound {
        let binding = Binding {
            layer: b.layer,
            asset: 0,
            transform: b.transform,
            filter: b.filter,
            link: b.link.clone(),
            dropped: false,
        };
        table.push(b.asset.clone(), binding)?;
    }
    Ok(table)
}

pub fn table_sizes(depth: u8, bound: &[Bound], fallback: u64) -> Result<TableSizes, String> {
    let table = table(depth, bound)?;
    Ok((
        table.version(),
        table.header_bytes(),
        table.extra_nonpixel_retained(),
        table.pixel_count(),
        table.preflight(fallback),
    ))
}

pub fn encode(
    depth: u8,
    bound: &[Bound],
    out: &mut Trace,
    most: u64,
    control: &DrJobControl,
) -> Result<(), String> {
    table(depth, bound)?.encode(out, most, JobContext::new(control))
}

/// The writer of one master's pixels, which is no part of the table's own code.
pub fn put_pixels(
    out: &mut Trace,
    asset: &SourceAsset,
    most: u64,
    control: &DrJobControl,
) -> Result<(), String> {
    let job = JobContext::new(control);
    match &asset.pixels {
        SourcePixels::Rgba16(image) => {
            crate::precision_codec::put_native_png(out, image, most, job)
        }
        SourcePixels::Rgba32F(image) => crate::float_native::put_samples(out, image, most, job),
        SourcePixels::Rgba8 { pixels, .. } => {
            let mut rows = crate::drdc::rgba_rows(|y| pixels.row_segments(y, 0, u32::MAX));
            sources::put_source_png8(out, pixels.dimensions(), &mut rows, job)
        }
    }
}

// ------------------------------------------------------------ sizes and caps --

/// A plane added to `total`: the answer and the total after it.
pub fn plane_capacity(
    dimensions: (u32, u32),
    depth: u8,
    mut total: u64,
    cap: u64,
) -> (Result<(), String>, u64) {
    let made = sources::source_plane_capacity(dimensions, depth, &mut total, cap);
    (made, total)
}

/// What one image may be, its most bytes in the file and the charge for its encode.
pub fn image_sizes(
    dimensions: (u32, u32),
    depth: u8,
) -> (Result<(), String>, Result<u64, String>, Result<u64, String>) {
    (
        sources::single_image_capacity(dimensions, depth),
        sources::source_png_encoded_bound(dimensions, depth),
        sources::byte_source_png_encode_scratch(dimensions),
    )
}

/// The same with a decoder that allocates at most `decoder`, as no build's does.
pub fn small_image(dimensions: (u32, u32), depth: u32, decoder: u64) -> Result<(), String> {
    let master = [sources::Master::new(dimensions, depth)];
    let check = |refusal| super::native_single_image(&master, decoder, refusal);
    crate::blood_host::refusable(check).map(|_| ())
}

pub fn profile_capacity(bytes: usize, mut total: u64) -> (Result<(), String>, u64) {
    let made = sources::profile_capacity(bytes, &mut total);
    (made, total)
}

pub fn raw_capacity(bytes: u64, mut total: u64) -> (Result<(), String>, u64) {
    let made = sources::raw_capacity(bytes, &mut total);
    (made, total)
}

pub fn validate_id(id: &str) -> Result<(), String> {
    crate::retained_source::validate_id(id)
}

/// A map's canvas box.
pub fn source_bounds(
    dimensions: (u32, u32),
    transform: SourceTransform,
) -> Result<(i32, i32, u32, u32), String> {
    bounds(dimensions, transform)
}

pub fn validate_binding(
    transform: SourceTransform,
    source: (u32, u32),
    fallback: (u32, u32),
    offset: (i32, i32),
) -> Result<(), String> {
    let binding = Binding {
        layer: 0,
        asset: 0,
        transform,
        filter: GeometryFilter::Nearest,
        link: None,
        dropped: false,
    };
    sources::validate_binding(&binding, source, fallback, offset)
}

type Corners = [(f64, f64); 4];

pub fn corner_box(corners: Corners) -> Option<(f64, f64, f64, f64)> {
    crate::doc_transform::corner_box(corners)
}

pub fn bounds_of_corners(corners: Corners) -> Option<(i32, i32, u32, u32)> {
    crate::doc_transform::bounds_of_corners(corners)
}

pub fn project_corners(
    size: (u32, u32),
    offset: (i32, i32),
    forward: &[f64; 9],
) -> Option<Corners> {
    crate::doc_perspective::project_corners(size, offset, forward)
}

/// One of the caps' checks by name, over the numbers it takes.
pub fn cap(what: &str, count: u64, width: u32, height: u32) -> Result<(), String> {
    match what {
        "canvas" => caps::canvas_size(width, height),
        "layers" => caps::layer_count(count as usize).map(|n| assert_eq!(u64::from(n), count)),
        "layer pixels" => caps::layer_pixels(count),
        "mask" => caps::mask_dimensions((width, height)),
        "mask pixels" => caps::mask_pixels(count),
        "group pixels" => caps::group_pixels(count),
        "channels" => caps::channel_count(count as usize, width, height).map(|_| ()),
        "decoded" => caps::decoded_bytes(count),
        "slot" => caps::slot_length(count as usize, width, "a slot é").map(|_| ()),
        _ => unreachable!(),
    }
}

pub fn layers_fit(
    before: &[[u32; 2]],
    after: &[[u32; 2]],
    sources: [u64; 2],
    largest: u64,
    decoder: u64,
) -> bool {
    let mut fit = false;
    super::native_layers_fit(before, after, &sources, largest, decoder, &mut fit);
    fit
}

pub fn masks_fit(before: &[[u32; 2]], after: &[[u32; 2]], parts: u64) -> bool {
    let mut fit = false;
    super::native_masks_fit(before, after, parts, &mut fit);
    fit
}

pub fn edit_fits(masks: [u64; 2], groups: [u64; 2], channels: [u32; 6]) -> bool {
    let mut fit = false;
    super::native_edit_fits(&masks, &groups, &channels, &mut fit);
    fit
}

pub fn total_pixels(sizes: &[[u32; 2]]) -> u64 {
    let mut total = 0;
    super::native_total_pixels(sizes, &mut total);
    total
}
