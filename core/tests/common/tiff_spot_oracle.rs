//! The Rust `tiff_spot` as it was before `blood/tiff_spot.blood` replaced it, but for what reads a document: its records, and its figures
//! over what a document answered them.

use crate::psd_container_oracle::resource_in;
use crate::psd_spot_oracle::{planes_unreadable_loss, spot_candidates, SpotRecords};
use crate::psd_spot_records_oracle::DISPLAY_INFO;
use crate::tiff_spot_samples_oracle::{
    saved_chunks_held, TiffSpotLayout, SPOT_EXTRA_SAMPLE, TRANSPARENCY_EXTRA_SAMPLE,
};

/// `tiff_encode::SPOT_STRIP_BYTES`.
const SPOT_STRIP_BYTES: u64 = 8 << 20;

/// The file's layout and its saved channels' reading (module doc): `None`
/// when the bytes are not an RGB or CMYK TIFF with saved channels described
/// by a DisplayInfo in `run` (the file's 8BIM run, `metadata::scan`'s
/// `iptc`). The import report, both opens and the layered container read
/// these records, so none names a spot channel as opened from image data
/// the file no longer holds ([`saved_chunks_held`]). No sample is decoded.
pub fn tiff_spot_records(
    bytes: &[u8],
    run: Option<&[u8]>,
) -> Option<(TiffSpotLayout, SpotRecords)> {
    let (layout, mut out) = described_spot_records(bytes, run)?;
    if !out.kept.is_empty() {
        if let Err(e) = saved_chunks_held(bytes, &layout) {
            out.losses.push(planes_unreadable_loss(&e));
            out.alpha += out.kept.len();
            out.kept.clear();
        }
    }
    Some((layout, out))
}

/// [`tiff_spot_records`] from the file's description alone: what its
/// resources and layout keep, before the image data is checked.
fn described_spot_records(
    bytes: &[u8],
    run: Option<&[u8]>,
) -> Option<(TiffSpotLayout, SpotRecords)> {
    let layout = TiffSpotLayout::of(bytes)?;
    let count = layout.saved();
    let run = run?;
    if count == 0 {
        return None;
    }
    resource_in(run, DISPLAY_INFO).ok().flatten()?;
    let mut out = SpotRecords {
        kept: Vec::new(),
        alpha: count,
        losses: Vec::new(),
    };
    // LEAD L1 (take2): with a transparency, every list leads with its entry.
    let candidates = spot_candidates(
        |id| resource_in(run, id).ok().flatten(),
        count,
        layout.transparency.is_some(),
        (layout.width, layout.height),
        &mut out,
    );
    if candidates.is_empty() {
        return Some((layout, out));
    }
    let reason = if layout.planar {
        Some("its samples are planar".to_string())
    } else if !layout.upright {
        let orientation =
            crate::metadata_tiff_oracle::orientation_of_file(bytes).map_or(0, |o| o.to_exif());
        Some(format!("it is stored rotated (Orientation {orientation})"))
    } else if !layout.compression_read {
        Some("its compression is not one Doctored reads".to_string())
    } else {
        None
    };
    if let Some(reason) = reason {
        out.losses.push(format!(
            "Spot channels in this TIFF are not read: {reason}."
        ));
        return Some((layout, out));
    }
    out.alpha = count - candidates.len();
    out.kept = candidates;
    Some((layout, out))
}

/// True when the file's every extra sample past its transparency is
/// described as a kept spot channel ([`described_spot_records`]): the one
/// case `precision_codec` admits a 16-bit RGB TIFF with extra samples. The
/// description alone decides, so a file cut short is admitted and its
/// decode reports the decoder's own error, not a refusal of samples the
/// file does declare.
pub fn tiff_spot_extras_accounted(bytes: &[u8], run: Option<&[u8]>) -> bool {
    described_spot_records(bytes, run)
        .is_some_and(|(layout, records)| layout.saved() > 0 && records.kept.len() == layout.saved())
}

/// `spot_planes`' ExtraSamples.
pub fn extra_samples(inks: usize, transparency: bool) -> Vec<u16> {
    transparency
        .then_some(TRANSPARENCY_EXTRA_SAMPLE)
        .into_iter()
        .chain(std::iter::repeat_n(SPOT_EXTRA_SAMPLE, inks))
        .collect()
}

/// What `adopt_tiff_spots` admitted.
pub fn read_bytes(layout: &TiffSpotLayout, n: usize, (w, h): (u32, u32)) -> u64 {
    let planes_bytes = (n as u64)
        .saturating_mul(u64::from(w) * u64::from(h))
        .saturating_mul(2);
    layout.read_bytes().saturating_add(planes_bytes)
}

/// `tiff_spot_scratch_bytes` of a document with `count` spot channels whose names take `units`.
pub fn scratch_bytes(
    (count, units): (u64, u64),
    (w, h): (u32, u32),
    sample_bytes: u64,
    colour_samples: u64,
) -> u64 {
    let pixels = u64::from(w) * u64::from(h);
    if count == 0 {
        return 0;
    }
    let strip = pixels
        .saturating_mul(colour_samples + 1 + count)
        .saturating_mul(sample_bytes)
        .min(SPOT_STRIP_BYTES)
        .saturating_mul(3);
    count
        .saturating_mul(pixels)
        .saturating_mul(2 + sample_bytes)
        .saturating_add(strip)
        .saturating_add(count.saturating_mul(512))
        .saturating_add(units.saturating_mul(2))
}
