//! The WRITE half of metadata preservation: what an encoder is asked to
//! attach ([`EncodeSidecar`]), the packets that are rewritten on the way out
//! ([`exif_normalized`] and [`iptc_filtered`] here, the XMP packet in
//! `metadata_xmp`), the JPEG segments and PNG chunks the `image` crate's
//! encoders cannot write, and the streaming [`MetadataInjector`] that
//! splices them into the encoded byte stream. The container walk that
//! captured the packets in the first place is `metadata`.
//!
//! # The orientation reset is mandatory
//!
//! `dr_image::open_bytes` bakes the camera's rotation into the pixels, so a
//! preserved `Orientation: 6` written back out would double-rotate the image
//! in every viewer. [`exif_normalized`] therefore rewrites IFD0's
//! Orientation to 1, and while it is there it also brings the resolution,
//! colour-space and dimension tags into line with the document and **cuts
//! the link to IFD1**.
//!
//! The argument applies to every OTHER copy of the same property the file
//! carries, which is why `metadata_xmp::xmp_normalized` gives the XMP
//! packet's `tiff:Orientation` and `tiff:*Resolution` the same treatment:
//! XMP's own reconciliation rules make the XMP copy the authority for a
//! property present twice, so resetting only the EXIF one leaves an
//! XMP-aware reader rotating the picture exactly as before.
//!
//! Every one of those edits is made **in place, moving no offset**: an EXIF
//! block is full of offsets measured from its own header, and inserting an
//! entry would grow an IFD by 12 bytes and shift every out-of-line datum
//! after it — silently corrupting MakerNotes, many of which store absolute
//! offsets into the same block and cannot be relocated. So an ABSENT tag is
//! never inserted; the container's own density (JFIF, `pHYs`) carries the
//! ppi in that case. Any malformation in IFD0 or the Exif sub-IFD makes the
//! whole packet absent — including a value offset that reaches into an
//! entry table, which would have one edit overwrite another: a blob we
//! could not verify is never written. A
//! malformation PAST them costs nothing, because the normalizer stops at
//! IFD0 — see [`exif_normalized`].
//!
//! IFD1's thumbnail is the pre-rotation, pre-edit picture, so a camera JPEG
//! exported after the open-time rotation — or after any crop or resize —
//! would carry a thumbnail of the wrong image, which is the same defect the
//! orientation reset exists to prevent. Zeroing the link is a pure in-place
//! patch; the thumbnail's bytes stay in the packet as legal unreferenced
//! data, which costs a few kilobytes and keeps the "never move an offset"
//! discipline absolute.
//!
//! # Why the 8BIM run may be filtered but a TIFF IFD may not
//!
//! An 8BIM image-resource block is fully self-describing — `'8BIM'`, a u16
//! id, a Pascal name whose WHOLE field (length byte included) is padded to
//! an even length, a u32 size, and data padded to an even length — and the
//! blocks carry **no cross-block offsets**, so dropping one cannot
//! invalidate another. That is what makes [`iptc_filtered`] safe in a way
//! that editing an IFD is not. It drops exactly the four resources that
//! would contradict what this save just wrote (`0x03ED` ResolutionInfo,
//! `0x040F` ICC profile, `0x0422` Exif, `0x0424` XMP) — Photoshop reads
//! `0x03ED` in PREFERENCE to JFIF and EXIF, so leaving it would reopen a
//! 300 ppi export at the source file's old ppi. Filtering happens on WRITE,
//! never on capture, so the stored packet stays byte-exact and the DRDC
//! round trip stays byte-identical.
//!
//! the segment and chunk builders, the streaming injector, the in-place EXIF normalizer
//! (orientation reset, resolution — corrected, else the packet is refused whole, since IFD0
//! outranks the container density in every reader — colour-space and dimension tags, IFD1 unlinked)
//! and the 8BIM filter (out).
//!
//! All of them are Blood's (`blood/metadata_write.blood`), as is where in the encoded stream the segments and chunks go. What an
//! encoder is asked to attach, their order and the stream with its writes are here.

use std::cell::RefCell;
use std::io::{self, Seek, SeekFrom, Write};

use crate::blood;
use crate::blood_host::{refusable, Hosted, Lists, TakeLists};
use crate::metadata::Resolution;

/// Largest payload a JPEG marker segment can carry: the 16-bit length field
/// includes its own two bytes.
pub(crate) const JPEG_MAX_PAYLOAD: usize = 65533;

/// The `Exif\0\0` prefix `image`'s JPEG encoder adds back around the packet
/// this crate stores without it, which is why an EXIF block has six fewer
/// bytes than a segment to live in. The export's EXIF filter
/// (`doc_color::image_sidecar_with_policy`) and File Info's EXIF edit
/// (`blood/file_info_legacy.blood`) both measure against it.
pub(crate) const JPEG_EXIF_PREFIX: usize = 6;

/// What the encoder is asked to attach to one file. Everything here has
/// already been filtered by the format's capability row and the per-format
/// size limits — `doc_color::save_image` decides, this module writes.
pub(crate) struct EncodeSidecar<'a> {
    /// The ICC profile, embedded through the encoder's own writer.
    pub icc: Option<&'a [u8]>,
    /// The EXIF packet, already normalized by [`exif_normalized`].
    pub exif: Option<Vec<u8>>,
    /// The XMP packet, already normalized by
    /// `metadata_xmp::xmp_normalized`.
    pub xmp: Option<Vec<u8>>,
    /// The same packet as complete JPEG APP1 segments — one, or a standard
    /// packet and its ExtendedXMP chunks (`metadata_xmp_split`) — filled
    /// only for a JPEG save. Empty everywhere else.
    pub jpeg_xmp: Vec<Vec<u8>>,
    /// The 8BIM run, already filtered by [`iptc_filtered`].
    pub iptc: Option<Vec<u8>>,
    /// The document's print resolution.
    pub dpi: Option<Resolution>,
    /// The spot channels a flat RGB or CMYK TIFF keeps (#1 1c-2a,
    /// `tiff_spot`); `None` for every other file.
    pub spots: Option<crate::tiff_encode::TiffSpotPlanes>,
    /// The path resources a flat TIFF writes after the inherited run
    /// (`tiff_paths::attach`, which also drops the run's own); empty for
    /// every other file.
    pub paths: Vec<u8>,
}

impl EncodeSidecar<'_> {
    /// Attach nothing — what a bare `dr_image_save` passes, so a plain image
    /// save produces exactly the bytes it always did.
    pub(crate) const NONE: EncodeSidecar<'static> = EncodeSidecar {
        icc: None,
        exif: None,
        xmp: None,
        jpeg_xmp: Vec::new(),
        iptc: None,
        dpi: None,
        spots: None,
        paths: Vec::new(),
    };

    /// The segments or chunks the `image` encoders cannot write themselves,
    /// ready for [`MetadataInjector`]. Empty for every format but JPEG and
    /// PNG, and empty for those two when there is nothing extra to say. The
    /// XMP is [`jpeg_xmp`](Self::jpeg_xmp) as built: the standard APP1, then
    /// any ExtendedXMP chunks. An 8BIM run too large for one segment is
    /// every APP13 of [`jpeg_app13_iptc`], appended in order after the XMP
    /// so they stay consecutive — the form a reader joins back into one run.
    pub(crate) fn jpeg_segments(&self) -> Vec<Vec<u8>> {
        let mut out = self.jpeg_xmp.clone();
        if let Some(iptc) = &self.iptc {
            out.extend(jpeg_app13_iptc(iptc));
        }
        out
    }

    /// The PNG chunks, in the order they are injected after `IHDR`.
    pub(crate) fn png_chunks(&self) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        if let Some(dpi) = self.dpi {
            out.push(png_phys(dpi));
        }
        if let Some(xmp) = &self.xmp {
            out.push(png_itxt_xmp(xmp));
        }
        out
    }
}

// ------------------------------------------------------- EXIF normalizer --

/// A packet ready to be written, and whether it STATES the document's print
/// resolution — which the resolution trio is only sometimes able to say
/// (`patch_resolution` in `blood/metadata_write.blood`).
///
/// The flag exists because a format with no density slot of its own can
/// still carry the ppi inside this packet: WebP writes an EXIF chunk and
/// nothing else, so what the file says about resolution is exactly what
/// this packet says. The save reports `DR_CARRIES_RESOLUTION` from the two
/// together rather than from the format table alone, so the report and the
/// file cannot disagree.
///
/// It is never true of a packet that states a DIFFERENT resolution: such a
/// packet is refused whole, because Exif/DCF makes
/// IFD0 the authority over a JFIF or `pHYs` density, so a stale pair here
/// would outrank the correct number beside it.
pub(crate) struct NormalizedExif {
    pub bytes: Vec<u8>,
    pub states_resolution: bool,
}

/// The EXIF packet as it should be written: IFD0's Orientation set to 1, its
/// resolution and dimension tags brought into line with the document, and
/// its next-IFD link zeroed so the stale thumbnail is unreferenced. `None`
/// when the packet is malformed in any way, or states an orientation or a resolution that cannot
/// be corrected in place — the caller then drops it and
/// reports the EXIF as not carried.
pub(crate) fn exif_normalized(
    blob: &[u8],
    w: u32,
    h: u32,
    dpi: Resolution,
    srgb: bool,
) -> Option<NormalizedExif> {
    let (mut bytes, mut told) = (blob.to_vec(), 0);
    blood::exif_normalized(blob, w, h, &[dpi.x, dpi.y], srgb, &mut bytes, &mut told);
    (told != 0).then_some(NormalizedExif {
        bytes,
        states_resolution: told & 2 != 0,
    })
}

// ---------------------------------------------------------- 8BIM filter --

/// The 8BIM run minus the resources that would contradict what this save
/// wrote. `None` when the run is malformed; an EMPTY result means "write no
/// APP13", which the caller reports by leaving the IPTC bit clear.
pub(crate) fn iptc_filtered(blob: &[u8]) -> Option<Vec<u8>> {
    let (mut out, mut length, mut found) = (vec![0; blob.len()], 0, false);
    blood::iptc_filtered(blob, &mut out, &mut length, &mut found);
    out.truncate(length);
    found.then_some(out)
}

/// The 8BIM run `blob` without the resources whose id is in one of the ranges `dropped`, each its first id and its last; the
/// others verbatim: [`iptc_filtered`]'s walk, and `tiff_paths::attach`'s.
/// `None` when the run is malformed.
pub(crate) fn filtered_run(blob: &[u8], dropped: &[[u16; 2]]) -> Option<Vec<u8>> {
    let (mut out, mut length, mut found) = (vec![0; blob.len()], 0, false);
    blood::filtered_run(blob, dropped, &mut out, &mut length, &mut found);
    out.truncate(length);
    found.then_some(out)
}

// ------------------------------------------------------------- builders --

/// Consecutive APP13 segments, each `FF ED` + length + `Photoshop 3.0\0` + the next
/// 65519 or fewer bytes of `run`, in order; every segment but the last is full.
/// Empty Vec for an empty run.
pub(crate) fn jpeg_app13_iptc(run: &[u8]) -> Vec<Vec<u8>> {
    let segments = RefCell::new(Vec::new());
    let take = |given: Lists| segments.borrow_mut().push(given.bytes);
    let host = Hosted::<TakeLists>::new(&take);
    let answer = blood::jpeg_app13_iptc(run, host.context());
    // Taking a list refuses nothing.
    let _ = host.settle(answer);
    segments.into_inner()
}

/// The PNG `pHYs` chunk for a resolution: pixels per metre on both axes,
/// unit 1 (the metre).
pub(crate) fn png_phys(dpi: Resolution) -> Vec<u8> {
    Lists::bytes(|context| blood::png_phys(&[dpi.x, dpi.y], context))
}

/// The PNG `iTXt` chunk Adobe's XMP convention uses: keyword
/// `XML:com.adobe.xmp`, uncompressed, no language and no translated
/// keyword.
pub(crate) fn png_itxt_xmp(xmp: &[u8]) -> Vec<u8> {
    Lists::bytes(|context| blood::png_itxt_xmp(xmp, context))
}

// ------------------------------------------------------------- injector --

/// How much of one `write` call is taken into the prefix buffer before it is
/// drained again. Together with the largest single JPEG segment this bounds
/// the buffer at about 128 KB however the encoder chooses to write, so a
/// 100 MP save never doubles its peak memory.
const MAX_PREFIX_CHUNK: usize = 1 << 16;

/// The steps of `drain` that are not an injection.
const WAIT: u32 = 0;
const EMIT: u32 = 1;

enum Mode {
    /// Inject nothing — the only mode a SEEKING encoder may receive.
    Passthrough,
    /// Pass the whole leading APPn/COM run through, then inject.
    Jpeg,
    /// Pass the signature and `IHDR` through, then inject.
    Png,
}

/// Wraps the file writer and splices the segments or chunks the `image`
/// encoders cannot write, streaming — the encoded bytes are never buffered
/// whole.
///
/// `W: Write + Seek` because `TiffEncoder` is `impl<W: Write + Seek>` (the
/// `tiff` crate seeks to backpatch IFD offsets) while PNG, JPEG, BMP, GIF
/// and WebP are `Write` only. That is honest only because the sole mode a
/// seeking encoder is ever given is [`Mode::Passthrough`], which injects
/// nothing, so the inner writer's offsets are the encoder's offsets — and
/// the [`Seek`] impl below asserts it rather than trusting it.
pub(crate) struct MetadataInjector<W: Write + Seek> {
    inner: W,
    mode: Mode,
    extra: Vec<Vec<u8>>,
    pending: Vec<u8>,
    /// Whether the JPEG's SOI is behind us.
    saw_signature: bool,
    /// True once the injection point is behind us and writes go straight
    /// through.
    done: bool,
}

impl<W: Write + Seek> MetadataInjector<W> {
    /// The JPEG encoder never seeks: it streams SOI, APP0, APP1, APP2xN,
    /// SOF0, and so on.
    pub(crate) fn jpeg(inner: W, segments: Vec<Vec<u8>>) -> Self {
        MetadataInjector {
            inner,
            mode: Mode::Jpeg,
            extra: segments,
            pending: Vec::new(),
            saw_signature: false,
            done: false,
        }
    }

    /// The PNG encoder never seeks.
    pub(crate) fn png(inner: W, chunks: Vec<Vec<u8>>) -> Self {
        MetadataInjector {
            inner,
            mode: Mode::Png,
            extra: chunks,
            pending: Vec::new(),
            saw_signature: false,
            done: false,
        }
    }

    /// Injects nothing and forwards everything, seeks included.
    pub(crate) fn passthrough(inner: W) -> Self {
        MetadataInjector {
            inner,
            mode: Mode::Passthrough,
            extra: Vec::new(),
            pending: Vec::new(),
            saw_signature: true,
            done: true,
        }
    }

    /// Finishes the splice and hands the inner writer back so the caller can
    /// flush it. An error means the encoder never produced the marker the
    /// injection point is defined by, which would be a defect in this crate
    /// rather than anything the file could cause; the bytes written so far
    /// are in a temporary file the atomic save discards.
    pub(crate) fn finish(mut self) -> Result<W, String> {
        if !self.done {
            let pending = std::mem::take(&mut self.pending);
            self.inner
                .write_all(&pending)
                .map_err(|e| format!("encoding failed: {e}"))?;
            return Err(match self.mode {
                Mode::Jpeg => {
                    "encoding failed: the JPEG stream carried no frame header".to_string()
                }
                _ => "encoding failed: the PNG stream carried no IHDR chunk".to_string(),
            });
        }
        Ok(self.inner)
    }

    /// Writes everything decidable out of `pending`, injecting once the
    /// point is reached. What comes next is Blood's to say (`Step` in `blood/metadata_write.blood`).
    fn drain(&mut self) -> io::Result<()> {
        let png = match self.mode {
            Mode::Passthrough => return Ok(()),
            Mode::Jpeg => 0,
            Mode::Png => 1,
        };
        loop {
            let form = png | u32::from(self.saw_signature) << 1;
            let (mut step, mut count) = (0, 0);
            refusable(|refusal| {
                blood::splice_step(&self.pending, form, &mut step, &mut count, refusal)
            })
            .map_err(io::Error::other)?;
            if count > 0 {
                self.emit(count)?;
                self.saw_signature = true;
            }
            match step {
                WAIT => return Ok(()),
                EMIT => {}
                _ => return self.inject(),
            }
        }
    }

    /// Moves the first `n` pending bytes to the inner writer.
    fn emit(&mut self, n: usize) -> io::Result<()> {
        self.inner.write_all(&self.pending[..n])?;
        self.pending.drain(..n);
        Ok(())
    }

    /// Writes the extra segments/chunks, then everything still pending, and
    /// switches to straight pass-through.
    fn inject(&mut self) -> io::Result<()> {
        for block in &self.extra {
            self.inner.write_all(block)?;
        }
        let pending = std::mem::take(&mut self.pending);
        self.inner.write_all(&pending)?;
        self.done = true;
        Ok(())
    }
}

impl<W: Write + Seek> Write for MetadataInjector<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.done {
            return self.inner.write(buf);
        }
        // The whole buffer is always consumed — a short return would be
        // legal `Write` but silently loses bytes for any caller that uses
        // `write` rather than `write_all`. Memory stays bounded because only
        // [`MAX_PREFIX_CHUNK`] is added to the prefix buffer before draining
        // it again, so `pending` never exceeds one segment plus that.
        let mut rest = buf;
        while !rest.is_empty() && !self.done {
            let take = rest.len().min(MAX_PREFIX_CHUNK);
            self.pending.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            self.drain()?;
        }
        // The injection point was reached part-way through this buffer; the
        // remainder is ordinary payload.
        if !rest.is_empty() {
            self.inner.write_all(rest)?;
        }
        Ok(buf.len())
    }

    /// Flushes the inner writer. Bytes still held for the splice stay held:
    /// where they belong is not known until the injection point is found,
    /// and no encoder here depends on a mid-header flush reaching the file.
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<W: Write + Seek> Seek for MetadataInjector<W> {
    /// Only a pass-through injector may seek. A spliced stream's offsets are
    /// not the encoder's — that is the whole point of the splice — so an
    /// encoder that seeks must not be given one, and saying so loudly beats
    /// corrupting the file.
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        match self.mode {
            Mode::Passthrough => self.inner.seek(pos),
            _ => Err(io::Error::other(
                "MetadataInjector: the encoder for this format seeks, so it must not be spliced",
            )),
        }
    }
}
