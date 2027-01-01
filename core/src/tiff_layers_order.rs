//! The ONE byte-order walk of a layered TIFF's tag-37724 block, in
//! both directions: `reframe_info` (the layer information — count,
//! records, channel data) and `reframe_entries` (the tagged entries after
//! the block's prefix, as key and reframed body) turn a little-endian (`II`,
//! "IBM PC") block into its big-endian form and back.
//!
//! **The little-endian form**, as Photoshop 26.10.0 writes it at every depth
//! and in every model it was measured in: its own `layered32.tif` (take1 of
//! the 32-bit study, `tests/fixtures/psd_photoshop/float32_679`), the 8- and
//! 16-bit RGB files of `tests/fixtures/psd_photoshop/tiff_little_endian`, and
//! the 8- and 16-bit CMYK, Grayscale and Lab Color files of
//! `tests/fixtures/psd_photoshop/tiff_little_endian_modes` (two takes each,
//! the second a held-out scene; the CMYK files are read from the takes'
//! receipts), each saved beside a Macintosh-order twin of the same document
//! whose every record field, block key and decoded channel plane it equals
//! (their `README`s). The layout does not depend on the model: every model
//! shows the same fields, codes and channel words.
//! Every field of the block is in the file's byte order — the record count
//! (i16), each rectangle (4 × i32), each channel id (i16) and length (u32),
//! each length field, each channel's compression word — and every
//! four-character code (an entry's or a record's `8BIM`, a blend key, a
//! block key, `lsct`'s `8BIM` and blend key) is stored as a little-endian
//! u32, i.e. byte-reversed (`MIB8`, `mron`, `ryaL`, `61rL`, `23rL`); entries
//! are still padded to 4. A record's mask body (0, 20 or 36 bytes; mask
//! parameters are refused, as `psd_raster_masks` drops them) swaps its
//! rectangles; its Pascal name, padded to 4, is verbatim; its blending ranges
//! are verbatim only when every range is Photoshop's default `00 00 ff ff`
//! (the same bytes in either order), else refused by name.
//!
//! **Block bodies** are swapped field by field where this crate knows them —
//! `luni` (u32 count and UTF-16 units), `lyid` and `lspf` (u32), `lclr`
//! (4 × u16), `lsct` (u32, then its `8BIM` and blend key, then a u32
//! sub-type), `lnsr` (one code), `fxrp` (2 × f64) and `shmd` (a u32 count,
//! then per item its `8BIM`, key, four flag and pad bytes and u32 length) —
//! and copied verbatim where they are single bytes (`iOpa`, `clbl`, `infx`,
//! `knko`) or are never read (the document-level `LMsk`, `cinf`, `CAI `,
//! `GenI`, `FMsk`, whose fields stay little-endian); a pattern table
//! (`Patt`, `Pat2`, `Pat3`), `Mt16` or `Mt32` is carried only when empty. A
//! `shmd` item's data is a descriptor and stays little-endian: a `cust` item
//! is never read, and a layer comp's `cmls` settings do not decode, which the
//! layered import names as it names any record's unreadable comp settings.
//! Any other key — every descriptor block (`lfx2`, fills, adjustments) —
//! refuses by name, in the reader's words when reading (`II` → `MM`) and the
//! writer's when writing (`MM` → `II`).
//!
//! **Channel data** is the Macintosh file's bytes but for one table, each
//! rule the takes measured: at 8 bits an RLE plane's (word 1) row byte counts
//! are little-endian u16s, re-laid big-endian before its PackBits rows,
//! while Raw (0) and ZIP with prediction (3) — and plain ZIP (2), which no
//! take showed but which holds no field either — are byte streams, passed
//! verbatim; at 16 bits Raw samples (0) and the predicted
//! deltas of word 3 are BIG-endian, as in a Macintosh file, passed verbatim,
//! and RLE and plain ZIP, which Photoshop did not write there, refuse by
//! name; at 32 bits word 3 (ZIP with its byte-plane prediction) is the same
//! bytes in either order, and every other non-empty word refuses by name. An
//! empty plane passes at every depth, its word swapped. Writing (32 bits
//! only) rewrites each non-empty Raw f32 plane as word 3
//! (`psd_zip::zip_predicted32`, row width from the record's or the mask's
//! rectangle).
//!
//! [`big_endian_form`] is the reader's entry: a little-endian layered TIFF
//! (`tiff_layers::locate_ordered`: RGB at 8, 16 or 32 bits; CMYK, gray or Lab
//! at 8 or 16) re-laid as the big-endian layer-only file the existing layered
//! reader reads (`tiff_layers::write_with`, no strip); [`reader_bytes`] is the
//! same for an open that owns the file's bytes. An 8- or 16-bit RGB or CMYK
//! file whose flat image carries described saved channels (spot or alpha,
//! `tiff_spot`, which reads them in those two models) refuses by name, so it
//! opens flat with them: the big-endian form has no strip to read them from.
//! A gray or Lab file's layered open drops them, as its big-endian one does.
//! [`layered_tiff_little_endian`] is the test and take seam:
//! one of Doctored's own big-endian 32-bit layered TIFFs written
//! little-endian, as Photoshop would; it is not an export and admits no
//! memory plan.
//!
//! The walk is Blood's (`blood/tiff_layers_order.blood`), over a copy of the block that it turns where it lies. The file, the deflate of a
//! 32-bit plane and the writer's calls are here.

use crate::blood;
use crate::psd_descriptor::listed;
use crate::psd_export_encode::{appended, info_padded};
use crate::psd_zip::zip_predicted32;
use crate::tiff_layers::{locate, locate_ordered, write_with, ByteOrder, LayeredTiff, Tail};

/// The big-endian, layer-only form of a little-endian layered TIFF — what
/// `psd_import::report` and the layered opens read in its place (module doc)
/// — or `None` for every other file, which reads as before. `Err` names what
/// this walk does not read; such a file opens flat.
pub(crate) fn big_endian_form(bytes: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let Some((ByteOrder::Little, layers)) = locate_ordered(bytes) else {
        return Ok(None);
    };
    // One byte more, for the padding of a layer information that ends them.
    let mut blocks = Vec::with_capacity(layers.blocks.len() + 1);
    blocks.extend_from_slice(layers.blocks);
    blocks.push(0);
    let mut info = [0; 2];
    let others = listed(|context, refusal| {
        let (resources, depth) = (layers.resources, layers.depth.into());
        blood::tiff_big_endian_blocks(
            bytes,
            resources,
            depth,
            &mut blocks,
            &mut info,
            context,
            refusal,
        )
    })?;
    let keys = others.bytes.as_chunks::<4>().0.iter();
    let tail: Vec<Tail<'_>> = keys
        .zip(others.counts.as_chunks::<2>().0)
        .map(|(key, &[start, end])| (*key, &blocks[start..end]))
        .collect();
    let info = &blocks[info[0]..info[1]];
    write_with(
        &LayeredTiff {
            width: layers.width,
            height: layers.height,
            depth: layers.depth,
            color: layers.color,
            icc: layers.icc.unwrap_or(&[]),
            resolution: layers.resolution.unwrap_or_default(),
            resources: layers.resources,
            tail: &tail,
            order: ByteOrder::Big,
            spots: 0,
        },
        info.len(),
        &|out| {
            out.extend_from_slice(info);
            Ok(())
        },
        None,
        &|_| Ok(()),
    )
    .map(Some)
}

/// The bytes a layered open reads for the file whose bytes are `bytes`:
/// [`big_endian_form`]'s when the file is a little-endian layered TIFF, the
/// original dropped there so the open holds only the bytes its admission
/// counts; `bytes` themselves otherwise. `Err` as [`big_endian_form`]. The
/// caller checks the fingerprint of the file's own bytes first.
pub(crate) fn reader_bytes(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    Ok(match big_endian_form(&bytes)? {
        Some(converted) => {
            drop(bytes);
            converted
        }
        None => bytes,
    })
}

/// One of Doctored's own big-endian 32-bit layered TIFFs written
/// little-endian, as Photoshop writes byte order IBM PC (module doc): the
/// layer information through `reframe_info`, every flat-image f32
/// byte-reversed, the resources and profile verbatim. A test and Photoshop
/// take seam (`examples/tiff32_little.rs`), not an export: no admission.
/// `Err` for any other file, and by name for a record or document-level
/// block the little-endian form does not carry (an empty pattern table or
/// `Mt32` is dropped).
#[doc(hidden)]
pub fn layered_tiff_little_endian(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let layers = locate(bytes)
        .filter(|layers| layers.depth == 32)
        .ok_or("not a big-endian 32-bit layered TIFF")?;
    let strip = layers
        .strip
        .ok_or("the 32-bit layered TIFF's flat image is not one strip")?;
    let info = little_endian_info(layers.blocks)?;
    write_with(
        &LayeredTiff {
            width: layers.width,
            height: layers.height,
            depth: 32,
            color: 3,
            icc: layers.icc.unwrap_or(&[]),
            resolution: layers.resolution.unwrap_or_default(),
            resources: layers.resources,
            tail: &[],
            order: ByteOrder::Little,
            spots: 0,
        },
        info.len(),
        &|out| {
            out.extend_from_slice(&info);
            Ok(())
        },
        Some(strip.len()),
        &|out| {
            appended(out, strip.len() / 4 * 4, |out| {
                blood::tiff_turned32(strip, out);
            });
            Ok(())
        },
    )
}

/// The layer information of a big-endian file's `blocks` in its little-endian form: each Raw plane Blood told deflated
/// ([`zip_predicted32`]), its channel's length after it, and the whole padded to an even length.
fn little_endian_info(blocks: &[u8]) -> Result<Vec<u8>, String> {
    let (mut blocks, mut info) = (blocks.to_vec(), [0; 2]);
    let planes = listed(|context, refusal| {
        blood::tiff_little_endian_info(&mut blocks, &mut info, context, refusal)
    })?;
    let [first, end] = info;
    let (mut out, mut from) = (Vec::with_capacity(end - first), first);
    for &[start, stop, field, width] in planes.counts.as_chunks::<4>().0 {
        out.extend_from_slice(&blocks[from..start]);
        let zipped = zip_predicted32(&blocks[start..stop], width);
        // A plane that takes the file past its format's limit is the writer's to refuse.
        let length = u32::try_from(zipped.len() + 2).unwrap_or(u32::MAX);
        out[field - first..field - first + 4].copy_from_slice(&length.to_le_bytes());
        out.extend_from_slice(&zipped);
        from = stop;
    }
    out.extend_from_slice(&blocks[from..end]);
    let length = info_padded(out.len());
    out.resize(length, 0);
    Ok(out)
}
