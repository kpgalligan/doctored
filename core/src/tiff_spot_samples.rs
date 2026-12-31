//! KERNEL (#1 spot channels 1c-2a): a flat TIFF's spot channel samples —
//! the layout test, the read of the saved extra samples and their polarity.
//! `tiff_spot` adapts it to the resources and the two document types;
//! nothing here names a document.
//!
//! The layout is Photoshop 26.10.0's own, measured by
//! `scripts/photoshop-probe/spot_tiff_take.py` take2 (five flat files: RGB at
//! 8 and 16 bits, one with a transparency, and CMYK at 8 and 16 bits):
//!
//! - A spot channel is an EXTRA SAMPLE of the one image: chunky
//!   (PlanarConfiguration 1), its ExtraSamples value 0 (unspecified), the
//!   saved channels the TRAILING samples after the colour samples and the
//!   transparency (PLACE held on every file). Photoshop tags its
//!   transparency 1 (associated); this writer tags its own 2, the straight
//!   alpha every Doctored TIFF declares, and the reader takes either.
//! - Their names and inks are the PSD resources 1006/1045/1077/1053 in tag
//!   34377 (`psd_spot_records`), leading with "Transparency" when the file
//!   has one (LEAD L1).
//! - THE POLARITY (`psd_spot_records.blood`'s `stored`): H1 on every file, RGB and CMYK — the
//!   plane is stored `max − coverage`, the PSD's rule, even though a CMYK
//!   TIFF stores its own inks as they are. One function reads and writes it.
//!
//! The samples are read by laying a Photometric of 1 (BlackIsZero) over the
//! directory through `tiff_directory::Overlay` (the Lab and palette
//! pattern), which makes the `tiff` decoder hand back every sample of a
//! pixel as one Multiband image in each of its lossless compressions; the
//! file is never copied.
//!
//! Whether the file still holds the image data that decode reads is
//! [`saved_chunks_held`]'s answer, from the directory alone, so the records
//! the import report and every open read can say a cut-short file's planes
//! are unreadable without decoding a sample. Whether a compressed chunk that
//! starts inside the file decodes is [`saved_planes_decode`]'s answer, the
//! open's own decode a chunk at a time, which only the layered import report
//! asks (`tiff_spot`'s LAYERED paragraph).
//!
//! The layout, that answer and the samples both ways are Blood's (`blood/tiff_spot_samples.blood`); the `tiff` decoder is
//! called here.

use tiff::decoder::{ChunkType, Decoder, DecodingResult, Limits};

use crate::blood;
use crate::tiff_directory::{bytes_reader, Directory, Overlay};

/// The ExtraSamples value this writer gives a spot channel's sample
/// (take2: Photoshop's on every saved channel, "unspecified").
pub(crate) const SPOT_EXTRA_SAMPLE: u16 = 0;
/// The ExtraSamples value of the transparency this writer writes: straight
/// (unassociated) alpha, every Doctored TIFF's.
pub(crate) const TRANSPARENCY_EXTRA_SAMPLE: u16 = 2;

const COMPRESSION: u16 = 259;
const PHOTOMETRIC: u16 = 262;

/// A flat RGB or CMYK TIFF's samples as the spot reader sees them (module
/// doc): `colour` 3 or 4, `bytes` 1 or 2 a sample, `samples` a pixel, the
/// first ExtraSamples value when it is a transparency (1 or 2), whether the
/// samples are planar, whether the image is upright (Orientation absent or
/// 1), and whether its compression is one the decoder reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TiffSpotLayout {
    pub width: u32,
    pub height: u32,
    pub colour: usize,
    pub bytes: usize,
    pub samples: usize,
    pub transparency: Option<u16>,
    pub planar: bool,
    pub upright: bool,
    pub compression_read: bool,
}

/// A [`TiffSpotLayout`] as Blood holds it; a transparency of 0 is none.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct LayoutRecord {
    width: u32,
    height: u32,
    colour: u32,
    bytes: u32,
    samples: u32,
    transparency: u32,
    planar: u32,
    upright: u32,
    compression_read: u32,
}

impl TiffSpotLayout {
    /// The first directory's layout: `None` for anything but a classic TIFF
    /// in RGB (Photometric 2) or CMYK (5, InkSet absent or 1) with more
    /// samples than colour samples, all 8 or all 16 bits, unsigned.
    pub(crate) fn of(bytes: &[u8]) -> Option<Self> {
        let (mut record, mut found) = ([LayoutRecord::default()], false);
        blood::spot_layout(bytes, &mut record, &mut found);
        let [r] = record;
        found.then(|| TiffSpotLayout {
            width: r.width,
            height: r.height,
            colour: r.colour as usize,
            bytes: r.bytes as usize,
            samples: r.samples as usize,
            transparency: (r.transparency != 0).then_some(r.transparency as u16),
            planar: r.planar != 0,
            upright: r.upright != 0,
            compression_read: r.compression_read != 0,
        })
    }

    fn record(&self) -> LayoutRecord {
        LayoutRecord {
            width: self.width,
            height: self.height,
            colour: self.colour as u32,
            bytes: self.bytes as u32,
            samples: self.samples as u32,
            transparency: self.transparency.map_or(0, u32::from),
            planar: self.planar.into(),
            upright: self.upright.into(),
            compression_read: self.compression_read.into(),
        }
    }

    /// The first saved channel's sample: after the colour samples and the
    /// transparency (PLACE).
    pub(crate) fn first_saved(&self) -> usize {
        self.colour + usize::from(self.transparency.is_some())
    }

    /// The saved channels: every sample after [`Self::first_saved`].
    pub(crate) fn saved(&self) -> usize {
        self.samples.saturating_sub(self.first_saved())
    }

    /// The bytes [`read_saved_planes`]' decode holds: every sample of every
    /// pixel at the file's depth.
    pub(crate) fn read_bytes(&self) -> u64 {
        u64::from(self.width)
            .saturating_mul(u64::from(self.height))
            .saturating_mul((self.samples * self.bytes) as u64)
    }
}

/// A spot channel's coverage plane as a layered TIFF writer reads it in
/// place (#1 1c-2b, `tiff_layers_write::write_spots`): the document's own
/// stored plane, canvas-sized, row 0 top, at its channel depth (a byte
/// document's 8 bits, a typed one's 16), read a row at a time and never
/// copied.
pub(crate) enum SpotCoverage<'a> {
    Eight(&'a crate::gray_raster::GrayRaster),
    Sixteen(&'a crate::precision_mask::PrecisionPlane),
}

impl SpotCoverage<'_> {
    /// The plane's sample count: width · height.
    pub(crate) fn pixels(&self) -> usize {
        let (width, height) = match self {
            SpotCoverage::Eight(plane) => plane.dimensions(),
            SpotCoverage::Sixteen(plane) => plane.dimensions(),
        };
        width as usize * height as usize
    }

    /// Row `y` as a TIFF of `depth` (8 or 16) bits stores it ([`stored_run8`]),
    /// appended to `out`: the plane's own runs of that row, read in place
    /// (`row_segments`, which `GrayRaster::row` and `PrecisionPlane::row`
    /// read through). A row past the plane appends nothing.
    pub(crate) fn stored_row(&self, y: u32, depth: u16, out: &mut Vec<u16>) {
        match self {
            SpotCoverage::Eight(plane) => {
                for (_, run) in plane.row_segments(y, 0, plane.width()) {
                    stored_run8(run, depth, out);
                }
            }
            SpotCoverage::Sixteen(plane) => {
                for (_, run) in plane.row_segments(y, 0, plane.width()) {
                    stored_run16(run, depth, out);
                }
            }
        }
    }
}

/// Appends 8-bit coverage samples as a TIFF of `depth` (8 or 16) bits stores them, at the PSD's polarity
/// (`tiff_spot_samples.blood`, `stored_sample`).
pub(crate) fn stored_run8(run: &[u8], depth: u16, out: &mut Vec<u16>) {
    let from = out.len();
    out.resize(from + run.len(), 0);
    blood::spot_stored8(run, depth.into(), &mut out[from..]);
}

/// [`stored_run8`] of 16-bit coverage.
pub(crate) fn stored_run16(run: &[u16], depth: u16, out: &mut Vec<u16>) {
    let from = out.len();
    out.resize(from + run.len(), 0);
    blood::spot_stored16(run, depth.into(), &mut out[from..]);
}

/// `Err` when `bytes` end before image data [`read_saved_planes`]' decode
/// must read (module doc): the first directory's strips or tiles, chunky,
/// checked against the file's length without decoding. It errs only on a
/// failure that decode is certain to meet, so a file it passes is left to
/// the decoder and a file the decoder reads always passes:
///
/// - An uncompressed chunk needs `(rows − 1)` whole chunk rows plus its last
///   row's samples from its offset. The `tiff` decoder (0.11) reads each row
///   with `read_exact` and only skips an edge tile's right padding, so that
///   is the least it reads; StripByteCounts and TileByteCounts are never
///   read, as the decoder ignores them here and a file that understates
///   them still decodes.
/// - A compressed chunk errs only when it starts at or past the end: its
///   stream may end before its declared count, so a count that passes the
///   end is not certain to fail, but a stream with no byte always does.
///
/// A table this cannot read, or one whose length is not the geometry's
/// chunk count, is the decoder's to judge (`Ok`).
pub(crate) fn saved_chunks_held(bytes: &[u8], layout: &TiffSpotLayout) -> Result<(), String> {
    let mut held = true;
    blood::spot_chunks_held(bytes, &[layout.record()], &mut held);
    if !held {
        return Err("the file ends inside its image data".into());
    }
    Ok(())
}

/// The decoder [`read_saved_planes`] and [`saved_planes_decode`] both read
/// through, handed to `read`: the saved channels' range, the Photometric
/// overlay (module doc), the limits and the stored dimensions checked
/// first, so the two answer every failure but the decode itself in the
/// same words.
fn with_saved_decoder<T>(
    bytes: &[u8],
    layout: &TiffSpotLayout,
    saved: &[usize],
    read: impl FnOnce(&mut Decoder<Overlay<'_>>) -> Result<T, String>,
) -> Result<T, String> {
    if layout.planar {
        return Err("planar samples are not read".into());
    }
    if saved
        .iter()
        .any(|&index| layout.first_saved() + index >= layout.samples)
    {
        return Err("the saved channel is out of range".into());
    }
    let mut reader = bytes_reader(bytes);
    let directory = Directory::first(&mut reader).ok_or("the TIFF directory is not readable")?;
    let photometric = directory
        .entry(PHOTOMETRIC)
        .ok_or("the TIFF has no Photometric")?;
    let patches = vec![(photometric.at, directory.short_bytes(1))];
    let decoder =
        Decoder::new(Overlay::new(bytes, &patches)).map_err(|e| format!("TIFF samples: {e}"))?;
    let mut limits = Limits::default();
    limits.decoding_buffer_size = usize::try_from(layout.read_bytes())
        .map_err(|_| "the TIFF samples are too large".to_string())?
        .max(crate::drdc::MAX_DRDC_BLOB_LEN as usize);
    limits.ifd_value_size = crate::drdc::MAX_DRDC_BLOB_LEN as usize;
    let mut decoder = decoder.with_limits(limits);
    let stored_dimensions = decoder
        .dimensions()
        .map_err(|e| format!("TIFF samples: {e}"))?;
    if stored_dimensions != (layout.width, layout.height) {
        return Err("the TIFF's dimensions disagree".into());
    }
    read(&mut decoder)
}

/// Refuses samples that are not at the layout's depth.
fn layout_depth(raw: &DecodingResult, bytes: usize) -> Result<(), String> {
    match (raw, bytes) {
        (DecodingResult::U8(_), 1) | (DecodingResult::U16(_), 2) => Ok(()),
        _ => Err("the TIFF's samples are not the layout's depth".into()),
    }
}

/// [`read_saved_planes`]' verdict on `saved`, holding one strip or tile at a
/// time: the same decoder over the same bytes (`with_saved_decoder`), each
/// compressed chunk decoded and dropped. A compressed chunk that starts
/// inside the file but does not decode passes [`saved_chunks_held`] and
/// fails here, as it fails the open's whole-image read: both expand every
/// chunk through the decoder's one per-chunk reader, and the whole-image
/// buffer limit is the image's own size. Uncompressed samples are
/// [`saved_chunks_held`]'s to judge, from the directory: decoding them would
/// copy the whole image (Doctored's own layered TIFF is one uncompressed
/// strip) to learn what the file's length already says. The layered import
/// report asks it (`tiff_spot::layered_report_records`), so the report names
/// the planes an open cannot read; an open never does, as it reads them.
pub(crate) fn saved_planes_decode(
    bytes: &[u8],
    layout: &TiffSpotLayout,
    saved: &[usize],
) -> Result<(), String> {
    let uncompressed = Directory::first(&mut bytes_reader(bytes))
        .is_some_and(|directory| directory.scalar(COMPRESSION).unwrap_or(1) == 1);
    with_saved_decoder(bytes, layout, saved, |decoder| {
        if uncompressed {
            return Ok(());
        }
        let chunks = match decoder.get_chunk_type() {
            ChunkType::Strip => decoder.strip_count(),
            ChunkType::Tile => decoder.tile_count(),
        }
        .map_err(|e| format!("TIFF samples: {e}"))?;
        for chunk in 0..chunks {
            let raw = decoder
                .read_chunk(chunk)
                .map_err(|e| format!("TIFF samples: {e}"))?;
            layout_depth(&raw, layout.bytes)?;
        }
        Ok(())
    })
}

/// The saved channels `saved` (indices from [`TiffSpotLayout::first_saved`])
/// as coverage at the file's depth (0..=255 or 0..=65535), row 0 top, the
/// polarity undone. `Err` for a planar layout, a file the decoder refuses,
/// or samples that do not match the layout.
pub(crate) fn read_saved_planes(
    bytes: &[u8],
    layout: &TiffSpotLayout,
    saved: &[usize],
) -> Result<Vec<Vec<u16>>, String> {
    let raw = with_saved_decoder(bytes, layout, saved, |decoder| {
        decoder
            .read_image()
            .map_err(|e| format!("TIFF samples: {e}"))
    })?;
    let pixels = layout.width as usize * layout.height as usize;
    let first = layout.first_saved();
    layout_depth(&raw, layout.bytes)?;
    let mut out = Vec::with_capacity(saved.len());
    for &index in saved {
        let sample = first + index;
        let mut plane = vec![0; pixels];
        let answer = match &raw {
            DecodingResult::U8(v) => blood::spot_plane8(v, layout.samples, sample, &mut plane),
            DecodingResult::U16(v) => blood::spot_plane16(v, layout.samples, sample, &mut plane),
            _ => return Err("the TIFF's samples are not the layout's depth".into()),
        };
        if answer != blood::DONE {
            return Err("the TIFF's samples are shorter than the layout".into());
        }
        out.push(plane);
    }
    Ok(out)
}
