//! Indexed PNG, GIF and palette TIFF files as Indexed Color documents (#1
//! Indexed phases 1a and 1b): which files open as one
//! ([`indexed_source_at`], header work only) and the open itself
//! ([`PrecisionDocument::open_indexed`]).
//!
//! # Which files
//!
//! Exactly the files `open_indexed` accepts, decided before any pixel
//! decodes (as `gray_io::gray_source`):
//!
//! * PNG colour type 3 at bit depth 1, 2, 4 or 8, a `PLTE` of 2–256
//!   entries, a `tRNS` (if any) whose every alpha is 0 or 255 with at most
//!   one 0, no `acTL`, and the RGB profile contract the typed open applies
//!   (`precision_png::png_profile_contract`): an `iCCP` that
//!   `IccProfile::parse`s as an RGB profile, else `sRGB`, a usable bare
//!   `gAMA`/`cHRM` (`png_declared`), or nothing.
//! * GIF with exactly one image descriptor, at (0, 0), covering the logical
//!   screen, a colour table (the local one, else the global one), and no
//!   ICC application extension. A Graphic Control Extension's transparent
//!   index, when set, must lie inside that table. The walk skips every data
//!   sub-block.
//! * A palette TIFF as `indexed_tiff` states (phase 1b): Photometric 3, one
//!   1/2/4/8-bit sample or an 8-bit sample with an unassociated alpha, a
//!   ColorMap, an RGB ICC or none; its transparent index comes from the
//!   decode (the one index whose pixels are exactly the clear ones).
//!
//! Every other file answers `None` and keeps today's open (as RGB).
//!
//! # The open
//!
//! The palette and the transparent index are kept exactly, duplicate
//! entries included, and every index is kept as it is stored. The `iCCP`
//! profile, or the one a bare `gAMA`/`cHRM` describes, is kept verbatim;
//! `sRGB` and no profile are the built-in sRGB,
//! the latter disclosed by the typed open's untagged sentence. The EXIF
//! orientation is applied to the plane as `gray_io::open_gray` applies it,
//! and a TIFF's paths are read from its 8BIM run (`tiff_paths`).
//!
//! The walks, the tables, the rows, the turn and the plan are Blood's (`blood/indexed_io.blood`, `blood/indexed_tiff.blood`); the
//! containers' decoders, the profiles, the files and the document are here.

use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::sync::Arc;

use crate::blood;
use crate::blood_host::{reading, refusable};
use crate::flat_open::{kind_of, FileKind, Patch};
use crate::icc::IccProfile;
use crate::indexed_document::{IndexedPolicy, LAYER_NAME};
use crate::indexed_palette::{Rgb, MAX_COLORS};
use crate::job_control::{DrJobControl, JobContext};
use crate::precision_document::PrecisionDocument;
use crate::precision_image::{admit, filled, pixel_count};

/// `dr_path_indexed_source`'s answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IndexedSource {
    Png = 1,
    Gif = 2,
    Tiff = 3,
}

/// The typed open's sentence for a file with no profile (`precision_codec`).
pub(crate) const UNTAGGED: &str =
    "RGB input without an ICC profile is interpreted as sRGB; no pixel conversion was performed";

/// What the header walk learnt of an indexed file, its palette apart (`Facts` in `blood/indexed_io.blood`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FileFacts {
    /// Where the PNG's `iCCP` data or the TIFF's profile starts and its length, when `has_icc`.
    icc: [u64; 2],
    /// A palette TIFF's, for its decode.
    pub(crate) patch: Patch,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// PNG or TIFF bit depth (1, 2, 4 or 8); 8 for a GIF.
    pub(crate) depth: u32,
    entries: u32,
    /// The PNG `tRNS` or GIF transparent index, −1 for none; a palette TIFF's comes from
    /// its decode (`indexed_tiff::decode`).
    pub(crate) transparent: i32,
    has_icc: u32,
    /// A palette TIFF's second sample is an alpha.
    alpha: u32,
    /// A PNG `sRGB` chunk.
    srgb: u32,
}

/// What the header walk learnt of an indexed file.
pub(crate) struct Facts {
    pub(crate) file: FileFacts,
    pub(crate) palette: Vec<Rgb>,
    /// The PNG `iCCP` (or the profile its bare `gAMA`/`cHRM` describes) or
    /// TIFF ICC profile; never for a GIF.
    pub(crate) icc: Option<Vec<u8>>,
}

impl Facts {
    /// The facts `walk` finds, with the profile `icc` reads of those that have one; `None` for a file that does not open, or whose
    /// profile is not RGB's (`indexed_document::is_rgb_profile`).
    pub(crate) fn found(
        walk: impl FnOnce(&mut [Rgb], &mut [FileFacts], &mut bool),
        icc: impl FnOnce(u64, usize) -> Option<Vec<u8>>,
    ) -> Option<Self> {
        let (mut palette, mut file, mut found) =
            ([Rgb::default(); MAX_COLORS], [FileFacts::default()], false);
        walk(&mut palette, &mut file, &mut found);
        let [file] = file;
        if !found {
            return None;
        }
        let icc = if file.has_icc != 0 {
            let icc = icc(file.icc[0], file.icc[1] as usize)?;
            if !crate::indexed_document::is_rgb_profile(&IccProfile::parse(&icc)?) {
                return None;
            }
            Some(icc)
        } else {
            None
        };
        Some(Facts {
            file,
            palette: palette[..file.entries as usize].to_vec(),
            icc,
        })
    }

    /// A palette TIFF's second sample is an alpha.
    pub(crate) fn has_alpha(&self) -> bool {
        self.file.alpha != 0
    }
}

/// Which indexed container `bytes` is and what its header says (module
/// doc); `None` for every other file.
pub(crate) fn facts(bytes: &[u8]) -> Option<(IndexedSource, Facts)> {
    match kind_of(bytes) {
        FileKind::Png => {
            png_facts(crate::gray_io::png_head(bytes)?).map(|f| (IndexedSource::Png, f))
        }
        FileKind::Gif => Facts::found(
            |palette, out, found| {
                blood::indexed_gif_facts(bytes, palette, out, found);
            },
            |_, _| None,
        )
        .map(|f| (IndexedSource::Gif, f)),
        FileKind::Tiff => {
            crate::indexed_tiff::palette_tiff_of(bytes).map(|t| (IndexedSource::Tiff, t))
        }
        FileKind::Bmp | FileKind::Other => None,
    }
}

/// Which indexed container the file at `path` is (module doc), header work only. `Err` only
/// when the file cannot be opened.
pub(crate) fn indexed_source_at(path: &str) -> Result<Option<IndexedSource>, String> {
    let mut file = File::open(path).map_err(|e| format!("failed to read {path}: {e}"))?;
    let mut magic = [0u8; 8];
    if file.read_exact(&mut magic).is_err() {
        return Ok(None);
    }
    let kind = kind_of(&magic);
    if kind == FileKind::Tiff {
        drop(file);
        let mut read = crate::tiff_directory::file_reader(path)?;
        return Ok(crate::indexed_tiff::palette_tiff(&mut read).map(|_| IndexedSource::Tiff));
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|e| format!("failed to read {path}: {e}"))?;
    let mut reader = BufReader::new(file);
    Ok(match kind {
        FileKind::Png => crate::gray_io::png_head_from(&mut reader)
            .and_then(|head| png_facts(&head))
            .map(|_| IndexedSource::Png),
        FileKind::Gif => gif_facts_read(&mut reader).map(|_| IndexedSource::Gif),
        _ => None,
    })
}

/// The head's facts when it is an indexed PNG `open_indexed` accepts.
fn png_facts(head: &[u8]) -> Option<Facts> {
    let mut facts = Facts::found(
        |palette, out, found| {
            blood::indexed_png_facts(head, palette, out, found);
        },
        |start, length| crate::gray_io::iccp_profile(&head[start as usize..][..length]),
    )?;
    if facts.icc.is_none() {
        facts.icc = crate::png_declared::profile(head, false);
    }
    crate::precision_png::png_profile_contract(head, facts.icc.is_some(), false).ok()?;
    Some(facts)
}

/// The GIF header walk over a file, whose bytes it asks for one run after another.
pub(crate) fn gif_facts_read(reader: &mut impl Read) -> Option<Facts> {
    let mut next = |_: u64, length: usize| {
        let mut out = vec![0u8; length];
        reader.read_exact(&mut out).ok()?;
        Some(out)
    };
    Facts::found(
        |palette, out, found| {
            reading(&mut next, |context| {
                blood::indexed_gif_facts_read(palette, out, found, context)
            });
        },
        |_, _| None,
    )
}

/// The open's working memory: `OPEN_BYTES_PER_PIXEL` (`blood/indexed_io.blood`) a pixel, the encoded
/// file and bookkeeping.
pub(crate) fn open_scratch(width: u32, height: u32, encoded: u64) -> Result<u64, String> {
    let mut out = 0;
    refusable(|refusal| blood::indexed_open_scratch(width, height, encoded, &mut out, refusal))?;
    Ok(out)
}

/// A PNG's stored indices, one byte a pixel, rows of 1/2/4-bit samples
/// unpacked (most significant bits first).
fn png_indices(bytes: &[u8], facts: &Facts, path: &str) -> Result<Vec<u8>, String> {
    let fail = |what: String| format!("failed to decode {path}: {what}");
    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: usize::MAX / 2,
        },
    );
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(|e| fail(e.to_string()))?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| fail("the image is too large".into()))?;
    let mut packed = crate::precision_image::reserved_vec(size)?;
    packed.resize(size, 0u8);
    let info = reader
        .next_frame(&mut packed)
        .map_err(|e| fail(e.to_string()))?;
    let (w, h) = (facts.file.width, facts.file.height);
    if (info.width, info.height) != (w, h) {
        return Err(fail("the decoded size differs from the header".into()));
    }
    unpack_rows(
        packed,
        w as usize,
        h as usize,
        facts.file.depth,
        info.line_size,
    )
    .ok_or_else(|| fail("the decoded size differs from the header".into()))
}

/// Rows of `line` bytes holding `depth`-bit samples (1, 2, 4 or 8, most
/// significant bits first) as one byte a pixel; `None` when `packed` is
/// short. The PNG and palette TIFF decodes' one unpacking.
pub(crate) fn unpack_rows(
    mut packed: Vec<u8>,
    w: usize,
    h: usize,
    depth: u32,
    line: usize,
) -> Option<Vec<u8>> {
    let depth = depth as usize;
    match blood::indexed_rows(packed.len(), w, h, depth, line) {
        blood::DONE => {
            packed.truncate(w * h);
            Some(packed)
        }
        4 => {
            let mut out = filled(w * h, 0).ok()?;
            blood::indexed_unpack(&packed, w, h, depth, line, &mut out);
            Some(out)
        }
        _ => None,
    }
}

/// A GIF's one frame as indices.
fn gif_indices(bytes: &[u8], facts: &Facts, path: &str) -> Result<Vec<u8>, String> {
    let fail = |what: String| format!("failed to decode {path}: {what}");
    let (w, h) = (facts.file.width, facts.file.height);
    let pixels = pixel_count(w, h)? as u64;
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::Indexed);
    let limit = std::num::NonZeroU64::new(pixels.max(1)).ok_or("empty GIF")?;
    options.set_memory_limit(gif::MemoryLimit::Bytes(limit));
    let mut decoder = options
        .read_info(Cursor::new(bytes))
        .map_err(|e| fail(e.to_string()))?;
    let frame = decoder
        .read_next_frame()
        .map_err(|e| fail(e.to_string()))?
        .ok_or_else(|| fail("the GIF holds no image".into()))?;
    if (u32::from(frame.width), u32::from(frame.height)) != (w, h)
        || frame.buffer.len() as u64 != pixels
    {
        return Err(fail("the frame differs from the logical screen".into()));
    }
    Ok(frame.buffer.to_vec())
}

impl PrecisionDocument {
    /// An indexed PNG, GIF or palette TIFF as an Indexed Color document (module doc).
    /// `Err` for every file [`indexed_source_at`] does not answer for.
    pub fn open_indexed(
        path: &str,
        limit: u64,
        other: u64,
        control: Option<&DrJobControl>,
    ) -> Result<Self, String> {
        let _run = control.map(DrJobControl::begin).transpose()?;
        let job = control.map_or(JobContext::NONE, JobContext::new);
        let bytes = crate::precision_codec::read_regular(path, limit, other, job)?;
        let (source, facts) = facts(&bytes).ok_or_else(|| {
            format!("failed to decode {path}: the file is not an indexed PNG, GIF or TIFF")
        })?;
        let FileFacts { width, height, .. } = facts.file;
        let scratch = match source {
            IndexedSource::Tiff => crate::indexed_tiff::open_plan(&facts, bytes.len() as u64)?,
            IndexedSource::Png | IndexedSource::Gif => {
                open_scratch(width, height, bytes.len() as u64)?
            }
        };
        admit(0, scratch, other, limit)?;
        job.reserve(scratch)?;
        job.check()?;
        let stated = u8::try_from(facts.file.transparent).ok();
        let (stored, transparent) = match source {
            IndexedSource::Png => (png_indices(&bytes, &facts, path)?, stated),
            IndexedSource::Gif => (gif_indices(&bytes, &facts, path)?, stated),
            IndexedSource::Tiff => crate::indexed_tiff::decode(&bytes, &facts, path)?,
        };
        job.check()?;
        refusable(|refusal| {
            blood::indexed_inside(&stored, facts.palette.len(), path.as_bytes(), refusal)
        })?;
        let (scan, mut warnings) = crate::metadata::scan_report(&bytes);
        let profile = match &facts.icc {
            Some(icc) => Arc::new(
                IccProfile::parse(icc)
                    .ok_or_else(|| format!("failed to decode {path}: the profile is unusable"))?,
            ),
            None => {
                // A PNG's sRGB chunk says what none is taken for.
                if facts.file.srgb == 0 {
                    warnings.push(UNTAGGED.into());
                }
                IccProfile::srgb()
            }
        };
        let orientation = crate::metadata_tiff::orientation_of_file(&bytes)
            .or_else(|| {
                scan.metadata
                    .exif
                    .as_deref()
                    .and_then(crate::metadata_tiff::orientation)
            })
            .map_or(1, |o| o.to_exif());
        let (sw, sh) = (width as usize, height as usize);
        let (w, h) = crate::pixel_orientation::dimensions(sw, sh, orientation);
        let indices = if orientation == 1 {
            stored
        } else {
            let mut out = filled(w * h, 0)?;
            let host = blood::host(&job);
            blood::finished(blood::indexed_turned(
                &stored,
                sw,
                sh,
                orientation,
                &mut out,
                host,
            ))?;
            out
        };
        let policy = IndexedPolicy::new(facts.palette, transparent, indices, w as u32, h as u32)?;
        let image = policy.render(&profile, job)?;
        let quarter = (5..=8).contains(&orientation);
        let resolution = scan
            .resolution
            .map(|r| r.transposed_if(quarter))
            .unwrap_or_default();
        let document =
            PrecisionDocument::from_image_named(image, scan.metadata, resolution, LAYER_NAME)?
                .with_import_warnings(warnings)?
                .with_indexed(Arc::new(policy))?;
        // A TIFF's paths (`tiff_paths`).
        let document = match source {
            IndexedSource::Tiff => document.with_tiff_paths(&bytes)?,
            IndexedSource::Png | IndexedSource::Gif => document,
        };
        job.report(1.0, 5)?;
        Ok(document)
    }
}
