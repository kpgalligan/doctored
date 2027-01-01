//! The layered-TIFF writer (`tiff_layers`' module doc, "What is written"):
//! a flat TIFF plus Photoshop's three private tags (34377 resources, 34675
//! ICC, 37724 the layer block), laid into ONE buffer of the file's exact
//! size. [`write_with`] plans every offset before any byte is written and
//! has its caller append the layer information and the flat strip straight
//! into that buffer (the 32-bit float TIFF, `psd_export_float`, and
//! `tiff_layers_order`'s two re-lays); [`write`] is the big-endian form every
//! 8- and 16-bit writer calls with its records and its strip ([`Strip`]),
//! both appended in place, so the records and the file are the only copies of
//! the planes it holds. Split out of `tiff_layers` (the reader) when the
//! 32-bit form took it past its size.
//!
//! The plan, every offset, entry and byte but the host's own buffers are Blood's (`blood/tiff_layers_write.blood`); the one buffer, the
//! planes and what is appended to it are here.

use crate::blood;
use crate::blood_host::{refusable, Lists};
use crate::metadata::Resolution;
use crate::native_stream::put_laid;
use crate::psd_export_encode::{appended, layer_info_counted_into, layer_info_len, Record};
use crate::tiff_layers::ByteOrder;
use crate::tiff_spot_samples::SpotCoverage;

/// [`Strip::Rows`]' row source: appends row `y` to the Vec.
pub(crate) type AppendRow<'a> = dyn Fn(u32, &mut Vec<u8>) -> Result<(), String> + 'a;

/// A big-endian layered TIFF's flat picture, interleaved, row 0 first,
/// samples big-endian at the file's depth ([`write`]).
pub(crate) enum Strip<'a> {
    /// Colour and alpha samples, interleaved, big-endian, the whole canvas.
    Samples(&'a [u8]),
    /// Appends row `y`'s colour and alpha samples, big-endian, to the Vec.
    Rows(&'a AppendRow<'a>),
}

/// A complete big-endian layered TIFF, [`write_with`] with `records` (FILE
/// order, `psd_export_encode::layer_info_counted_into`'s) appended as the layer
/// information a classic PSD would carry (the block's body, its count
/// negative when `merged_alpha`) and `strip` as the flat picture: straight
/// RGBA for `color` 3, straight CMYK ink and alpha (five samples,
/// Photometric 5, InkSet 1) for `color` 4, the white-matted gray (one sample,
/// Photometric 1, no ExtraSamples) for `color` 1, the CIELab samples of the
/// composite matted over Lab white (three samples, Photometric 8, no
/// ExtraSamples, a\*/b\* signed; `psd_export_lab::strip_row_lab`) for
/// `color` 9. `resources` is a PSD image-resource section (tag 34377); an
/// empty `icc` writes no tag 34675. `Err` as [`write_with`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn write(
    width: u32,
    height: u32,
    depth: u16,
    color: u16,
    icc: &[u8],
    resolution: Resolution,
    resources: &[u8],
    records: &[Record],
    merged_alpha: bool,
    strip: Strip<'_>,
    tail: &[crate::psd_layer_effects::Block],
) -> Result<Vec<u8>, String> {
    write_spots(
        width,
        height,
        depth,
        color,
        icc,
        resolution,
        resources,
        records,
        merged_alpha,
        strip,
        tail,
        &[],
    )
}

/// [`write`] with `spots` as the composite's trailing extra samples (#1
/// 1c-2b, the flat TIFF's rule, `tiff_spot`): each pixel's samples are its
/// colour and alpha samples from `strip`, then every spot's sample as
/// `SpotCoverage::stored_row` reads its row in place, big-endian at `depth`,
/// each declared ExtraSamples 0 after the alpha's 2. `resources` must already
/// hold their resources. No spot writes exactly [`write`]'s bytes. `Err` for
/// spots in a file other than RGB or CMYK at 8 or 16 bits, a spot plane that
/// does not match the canvas, and as [`write_with`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_spots(
    width: u32,
    height: u32,
    depth: u16,
    color: u16,
    icc: &[u8],
    resolution: Resolution,
    resources: &[u8],
    records: &[Record],
    merged_alpha: bool,
    strip: Strip<'_>,
    tail: &[crate::psd_layer_effects::Block],
    spots: &[SpotCoverage<'_>],
) -> Result<Vec<u8>, String> {
    refusable(|refusal| blood::layered_spot_count(spots.len(), refusal))?;
    // The layer information appended in place: no copy of the records.
    let info_len = layer_info_len(records, false)?;
    let append_info =
        |out: &mut Vec<u8>| layer_info_counted_into(records, false, merged_alpha, out).map(|_| ());
    let held = match strip {
        Strip::Samples(samples) => Some(samples.len()),
        Strip::Rows(_) => None,
    };
    let planes: Vec<usize> = spots.iter().map(SpotCoverage::pixels).collect();
    let mut plan = [0; 2];
    refusable(|refusal| {
        let (size, whole) = ([width, height], held.is_some());
        blood::layered_strip_plan(
            &size,
            depth.into(),
            color.into(),
            held.unwrap_or(0),
            whole,
            &planes,
            &mut plan,
            refusal,
        )
    })?;
    let [pixel, strip_len] = plan;
    let tail = tails(tail);
    let file = LayeredTiff {
        width,
        height,
        depth,
        color,
        icc,
        resolution,
        resources,
        tail: &tail,
        order: ByteOrder::Big,
        spots: spots.len() as u16,
    };
    write_with(&file, info_len, &append_info, Some(strip_len), &|out| {
        append_strip(out, (width, height), depth, pixel, &strip, spots)
    })
}

/// [`write_spots`]' strip, appended to `out` a row at a time: the row's
/// colour and alpha samples (`pixel` bytes a pixel) from `strip`, straight
/// into the file when there is no spot; else interleaved per pixel with
/// each spot's stored samples of that row.
fn append_strip(
    out: &mut Vec<u8>,
    (width, height): (u32, u32),
    depth: u16,
    pixel: usize,
    strip: &Strip<'_>,
    spots: &[SpotCoverage<'_>],
) -> Result<(), String> {
    if let (Strip::Samples(samples), true) = (strip, spots.is_empty()) {
        out.extend_from_slice(samples);
        return Ok(());
    }
    let row_bytes = width as usize * pixel;
    let (mut colour, mut stored, mut ends) = (Vec::new(), Vec::new(), Vec::new());
    for y in 0..height {
        let row: &[u8] = match strip {
            Strip::Samples(samples) => {
                let at = y as usize * row_bytes;
                samples.get(at..at + row_bytes).unwrap_or(&[])
            }
            Strip::Rows(append) => {
                colour.clear();
                append(y, &mut colour)?;
                &colour
            }
        };
        stored.clear();
        ends.clear();
        for spot in spots {
            spot.stored_row(y, depth, &mut stored);
            ends.push(stored.len());
        }
        let sample = usize::from(depth / 8);
        let length = width as usize * (pixel + spots.len() * sample);
        let mut laid = Ok(0);
        appended(out, length, |out| {
            laid = refusable(|refusal| {
                let width = width as usize;
                blood::layered_strip_row(
                    row,
                    pixel,
                    &stored,
                    &ends,
                    width,
                    depth != 8,
                    out,
                    refusal,
                )
            });
        });
        laid?;
    }
    Ok(())
}

/// A document-level block: its key and its body.
pub(crate) type Tail<'a> = ([u8; 4], &'a [u8]);

/// The blocks a document made, each body borrowed.
pub(crate) fn tails(blocks: &[crate::psd_layer_effects::Block]) -> Vec<Tail<'_>> {
    blocks
        .iter()
        .map(|(key, body)| (*key, body.as_slice()))
        .collect()
}

/// Everything about a layered TIFF but its layer information and its strip,
/// which [`write_with`] has its caller append straight into the file.
pub(crate) struct LayeredTiff<'a> {
    pub width: u32,
    pub height: u32,
    /// 8, 16 or 32; 32 is `color` 3 only, IEEE float (SampleFormat 3 on every
    /// sample) and the block key `Lr32`.
    pub depth: u16,
    pub color: u16,
    /// Empty writes no tag 34675.
    pub icc: &'a [u8],
    pub resolution: Resolution,
    /// A PSD image-resource section (tag 34377), always big-endian.
    pub resources: &'a [u8],
    /// The document-level blocks after the layers (the `Patt` table),
    /// big-endian: must be empty when `order` is little.
    pub tail: &'a [Tail<'a>],
    /// [`ByteOrder::Little`] at depth 32 only.
    pub order: ByteOrder,
    /// The spot channels' trailing extra samples after the alpha, ExtraSamples
    /// 0 each ([`write_spots`]); 0 for every file without spot channels.
    pub spots: u16,
}

/// A [`LayeredTiff`] as Blood takes it, with the lengths of what is put beside it.
#[repr(C)]
pub(crate) struct FileRecord {
    width: u32,
    height: u32,
    depth: u32,
    color: u32,
    little: u32,
    spots: u32,
    flat: u32,
    resolution: [f32; 2],
    strip: u64,
    info: u64,
    resources: u64,
    icc: u64,
}

/// A complete layered TIFF (`tiff_layers`' module doc) laid into ONE buffer
/// of its exact size. `append_info` appends the layer information (exactly
/// `info_len` bytes, in `file.order`) and `append_strip` the flat picture
/// (exactly `strip_len` bytes, interleaved, row 0 first, samples in
/// `file.order`: straight RGBA for `color` 3 — IEEE f32 at depth 32 —,
/// straight CMYK ink and alpha for 4, the white-matted gray for 1, the CIELab
/// composite over Lab white for 9). `strip_len` `None` writes no
/// StripOffsets, RowsPerStrip or StripByteCounts: the layer-only form
/// `tiff_layers_order::big_endian_form` hands the layered reader, never a
/// file on disk. `Err` for a depth other than 8, 16 or 32, a colour other
/// than 1, 3, 4 or 9 (3 only at 32), a little-endian file at another depth or
/// with a `tail`, a strip that does not match the canvas, an append of the
/// wrong length, or a file past the classic format's 4 GiB.
pub(crate) fn write_with(
    file: &LayeredTiff<'_>,
    info_len: usize,
    append_info: &dyn Fn(&mut Vec<u8>) -> Result<(), String>,
    strip_len: Option<usize>,
    append_strip: &dyn Fn(&mut Vec<u8>) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    let record = FileRecord {
        width: file.width,
        height: file.height,
        depth: file.depth.into(),
        color: file.color.into(),
        little: u32::from(file.order == ByteOrder::Little),
        spots: file.spots.into(),
        flat: strip_len.is_some().into(),
        resolution: [file.resolution.x, file.resolution.y],
        strip: strip_len.unwrap_or(0) as u64,
        info: info_len as u64,
        resources: file.resources.len() as u64,
        icc: file.icc.len() as u64,
    };
    let keys: Vec<[u8; 4]> = file.tail.iter().map(|(key, _)| *key).collect();
    let bodies: Vec<usize> = file.tail.iter().map(|(_, body)| body.len()).collect();
    let (mut total, mut fields): (usize, [Lists; 3]) = Default::default();
    refusable(|refusal| {
        // Taking lists refuses nothing.
        let taken = Lists::taken_by(|contexts: [u64; 3]| {
            blood::layered_tiff(&[record], &keys, &bodies, &mut total, &contexts, refusal)
        });
        let (answer, lists) = taken.unwrap_or_default();
        fields = lists;
        answer
    })?;
    let [opening, middle, closing] = fields;
    let mut out = Vec::with_capacity(total);
    put_laid(&mut out, &opening, &[])?;
    if let Some(strip) = strip_len {
        let start = out.len();
        append_strip(&mut out)?;
        if out.len() - start != strip {
            return Err("internal error: the layered TIFF strip does not match the canvas".into());
        }
    }
    put_laid(&mut out, &middle, &[file.resources, file.icc])?;
    let start = out.len();
    append_info(&mut out)?;
    if out.len() - start != info_len {
        return Err("internal error: the layered TIFF layer information changed length".into());
    }
    let own: Vec<&[u8]> = file.tail.iter().map(|(_, body)| *body).collect();
    put_laid(&mut out, &closing, &own)?;
    if out.len() != total {
        return Err("internal error: the layered TIFF does not match its plan".into());
    }
    Ok(out)
}
