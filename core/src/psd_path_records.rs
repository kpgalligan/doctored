//! Adobe's PATH RECORDS (KERNEL): the 26-byte records a saved path's image
//! resource (2000–2997), the work path's (1025), the clipping path's
//! reference (2999) and a layer's vector mask (`vmsk`) are made of, both
//! directions, over `path_geometry::PathShape`. `psd_paths` is the adapter.
//!
//! Each record starts with a u16 selector: 0 / 3 a closed / open subpath's
//! length record (u16 knot count, i16 combine operation, u16 1, then zeros),
//! 1 / 2 a closed subpath's linked / unlinked Bézier knot, 4 / 5 the open
//! subpath's, 6 the path fill rule record, 7 the clipboard record, 8 the
//! initial fill rule record (u16 1: the path starts from all pixels). A knot
//! is three points — the control point that PRECEDES the anchor, the anchor,
//! the one that LEAVES it — each a vertical then a horizontal signed 8.24
//! fixed-point FRACTION of the canvas height and width. Doctored's anchor is
//! `(handle_in, point, handle_out)` in canvas pixels, `smooth` ↔ linked.
//! Evidence: the `vmsk` of `cmyk-psd-547/take1/unsupported/unsupported8.psd`'s
//! "Shape" record (`tests/psd_paths.rs` carries it).
//!
//! **Resolution.** 8.24 holds a fraction to 2⁻²⁴, so a coordinate crosses
//! within `canvas side / 2²⁴` px (under 0.02 px at the 300,000 px wall) and
//! Doctored's stored four decimals; a coordinate past ±128 canvases does not
//! fit and the path is not written ([`encode`]'s `Err`).
//!
//! **The clipping path (2999).** Its body is a Pascal string, the name of
//! the saved path it designates, then, with NO pad after the name, the
//! flatness as a 16.16 fixed-point number of device pixels (0 when none is
//! set) and a u16 1: the five files of the `authored_exchange` family, authored
//! by Photoshop 26.10.0 with names of 4 and 5 bytes and flatness none, 0.5
//! and 3, PSD and flat TIFF alike. [`decode_clipping`] hands the bytes after
//! the name back as the tail, which the caller keeps verbatim (no pad means
//! a rename never moves it) but for the no-flatness tail, kept empty as a
//! mark made in Doctored is ([`kept_clipping_tail`]); [`encode_clipping`]
//! writes a kept tail back verbatim and an empty one (also what a build that
//! wrote the name alone kept) as the authored no-flatness tail.
//! [`clipping_flatness`] reads a kept tail's flatness (none for a tail under
//! four bytes or a value of 0 or less) and [`clipping_tail_with_flatness`]
//! sets it, keeping every byte after the first four.
//!
//! **Flatness range.** Flatness is the operand of PostScript's `setflat`,
//! which that language limits to 0.2–100 device pixels, so an EDIT sets 0
//! (none) or a value in that range ([`MIN_CLIPPING_FLATNESS`],
//! [`MAX_CLIPPING_FLATNESS`]) and anything else is refused. A file's own
//! value outside it is kept and read as it is, and an edit that hands that
//! reading back (the same 16.16 word) changes nothing.
//!
//! **Fill rule and operations.** A PSD path combines its subpaths by an
//! operation word per subpath (`vector_mask_combine::op_from_word`: 0
//! exclude, 1 unite, 2 subtract, 3 intersect). Every subpath `0` reads as
//! `evenodd` and every subpath `1` (or no subpath) as `nonzero`, with no
//! `PathShape::ops`, as every such file has always read; any other list of
//! known words reads into `ops`, each subpath's own region under `nonzero`
//! (`designs/v1-paths-held-subpaths.md`, HS-6); a word outside 0–3 reads as
//! `nonzero` with no `ops` and is reported ([`Decoded::unheld`]). The writer
//! gives every subpath of a shape without `ops` the rule's word (the bytes
//! every earlier build wrote) and each subpath of a shape with `ops` its own
//! word (`vector_mask_combine.blood`), under `nonzero` only: a word names
//! the operation on a region, not the rule the region is taken under, so
//! `ops` under `evenodd` is not written ([`encode`]'s `Err`). A list of one
//! operation, every `unite` or every `exclude` ([`uniform_ops`]), is written
//! as that word on every subpath and so reads back as the fill rule with no
//! `ops`; the two differ only where a subpath's own winding cancels or
//! doubles (HS-1), so the callers (`psd_paths`) treat it as not held exactly.
//!
//! The records, the clipping path's body and the `vmsk` header are Blood's both ways (`blood/psd_path_records.blood`); the
//! shape is built from its records here.

use crate::artwork_ops_coverage::codes;
use crate::blood;
use crate::blood_host::refusable;
use crate::path_geometry::{
    Anchor, AnchorRecord, FillRule, PathShape, Records, Subpath, SubpathOp, SubpathRecord,
};

/// One record's size.
const RECORD: usize = 26;

/// A decoded path and what Doctored's model could not hold.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Decoded {
    pub shape: PathShape,
    /// The initial fill record says the path starts from all pixels.
    pub inverted: bool,
    /// Some subpath's operation word is outside 0–3: the shape is its
    /// outline under `nonzero` with no `ops` (module doc).
    pub unheld: bool,
    /// Each subpath's operation word, in order (`vector_mask_combine`).
    pub operations: Vec<i16>,
}

/// The lists a path's records are read into, one for each record at most, and the shape that is made of them.
pub(crate) struct Lent {
    pub anchors: Vec<AnchorRecord>,
    pub subpaths: Vec<SubpathRecord>,
    pub ops: Vec<u8>,
}

impl Lent {
    /// Room for the records of `bytes`.
    pub(crate) fn of(bytes: usize) -> Self {
        let records = bytes / RECORD;
        Self {
            anchors: vec![AnchorRecord::default(); records],
            subpaths: vec![SubpathRecord::default(); records],
            ops: vec![0; records],
        }
    }

    /// The first `anchors` and `subpaths` as a shape, with their operations when it `holds` any.
    pub(crate) fn shape(
        &self,
        (anchors, subpaths): (usize, usize),
        fill_rule: FillRule,
        holds: bool,
    ) -> PathShape {
        let mut from = self.anchors[..anchors].iter();
        let subpath = |cut: &SubpathRecord| Subpath {
            anchors: from
                .by_ref()
                .take(cut.count as usize)
                .map(Anchor::from)
                .collect(),
            closed: cut.closed != 0,
        };
        let op = |&op: &u8| SubpathOp::from_code(op);
        PathShape {
            subpaths: self.subpaths[..subpaths].iter().map(subpath).collect(),
            fill_rule,
            ops: holds
                .then(|| self.ops[..subpaths].iter().map(op).collect())
                .flatten(),
        }
    }

    /// The shape Blood read into them.
    pub(crate) fn read(&self, read: &DecodedRecord) -> PathShape {
        // 0 is even-odd, 1 nonzero, 2 known words and 3 an unknown one.
        let fill_rule = match read.reading {
            0 => FillRule::EvenOdd,
            _ => FillRule::NonZero,
        };
        self.shape((read.anchors, read.subpaths), fill_rule, read.reading == 2)
    }
}

/// What `psd_path_records.blood` says of a path beside its lists, which it counts.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct DecodedRecord {
    anchors: usize,
    subpaths: usize,
    inverted: u32,
    reading: u32,
}

/// The records of `bytes` (a whole number of 26-byte records; a trailing
/// part record, Photoshop's padding, is ignored) as a shape on a `canvas`.
pub(crate) fn decode(bytes: &[u8], canvas: (u32, u32)) -> Result<Decoded, String> {
    let mut lent = Lent::of(bytes.len());
    let mut operations = vec![0_i16; lent.ops.len()];
    let mut read = DecodedRecord::default();
    refusable(|refusal| {
        blood::path_records_decode(
            bytes,
            &[canvas.0, canvas.1],
            &mut lent.anchors,
            &mut lent.subpaths,
            &mut operations,
            &mut lent.ops,
            &mut read,
            refusal,
        )
    })?;
    operations.truncate(read.subpaths);
    Ok(Decoded {
        shape: lent.read(&read),
        inverted: read.inverted != 0,
        unheld: read.reading == 3,
        operations,
    })
}

/// The one operation every subpath of `shape` holds when it is `unite` or
/// `exclude`: the list [`encode`] writes as every word 1 or every word 0,
/// which [`decode`] reads back as a fill rule with no `ops` (module doc).
/// `None` for a shape without `ops`, an empty list and any other list.
pub(crate) fn uniform_ops(shape: &PathShape) -> Option<SubpathOp> {
    let (mut code, mut found) = (0, false);
    blood::path_records_uniform(&codes(shape.ops.as_ref()?), &mut code, &mut found);
    found.then(|| SubpathOp::from_code(code))?
}

/// The records of `shape` on a `canvas`, `inverted` the initial fill. `Err`
/// for a coordinate past the fixed-point range and for a shape holding
/// per-subpath operations under the even-odd rule (module doc).
pub(crate) fn encode(
    shape: &PathShape,
    canvas: (u32, u32),
    inverted: bool,
) -> Result<Vec<u8>, String> {
    let records = Records::from(shape);
    let ops = shape.ops.as_deref().map(codes);
    let form = u32::from(shape.fill_rule == FillRule::EvenOdd)
        | u32::from(inverted) << 1
        | u32::from(ops.is_some()) << 2;
    let mut length = 0;
    blood::path_records_length(records.anchors.len(), records.subpaths.len(), &mut length);
    let mut out = vec![0; length];
    refusable(|refusal| {
        blood::path_records_encode(
            &records.anchors,
            &records.subpaths,
            &ops.unwrap_or_default(),
            form,
            &[canvas.0, canvas.1],
            &mut out,
            refusal,
        )
    })?;
    Ok(out)
}

/// Resource 2999's body as `(name bytes, tail)` (module doc). `None` for a
/// body that ends inside its Pascal string.
pub(crate) fn decode_clipping(body: &[u8]) -> Option<(&[u8], &[u8])> {
    let (mut end, mut found) = (0, false);
    blood::clipping_decode(body, &mut end, &mut found);
    found.then(|| (&body[1..end], &body[end..]))
}

/// The tail a document keeps for a file's `tail`: empty for the authored
/// no-flatness tail, the form a mark made in Doctored keeps (so a mark's
/// round trip through a file is itself), else the bytes verbatim.
pub(crate) fn kept_clipping_tail(tail: &[u8]) -> Vec<u8> {
    let mut kept = 0;
    blood::clipping_kept(tail, &mut kept);
    tail[..kept].to_vec()
}

/// The smallest flatness an edit sets besides 0, in device pixels (module
/// doc).
pub(crate) const MIN_CLIPPING_FLATNESS: f64 = 0.2;
/// The largest (module doc).
pub(crate) const MAX_CLIPPING_FLATNESS: f64 = 100.0;

/// A kept `tail`'s flatness in device pixels, 0 for none: its 16.16 word
/// rounded to four decimals when that decimal converts back to the same word
/// (0.3 reads 0.3, not 0.3000030517578125), else the word's exact value. So
/// a reading handed back always converts to the word it came from.
pub(crate) fn clipping_flatness(tail: &[u8]) -> f64 {
    let mut out = 0.0;
    blood::clipping_flatness(tail, &mut out);
    out
}

/// A kept `tail` with its flatness set to `flatness` device pixels: the
/// 16.16 word, then every byte after the tail's first four, or the authored
/// `u16 1` for a tail under four bytes, kept as [`kept_clipping_tail`]
/// keeps a file's (so flatness 0 with that remainder is the empty tail). A
/// value whose word is the tail's own is a reading handed back and returns
/// the tail unchanged. `Err` is the range's sentence for a value that is not
/// a finite 0 or within the range (module doc), unless it hands back a
/// file's own out-of-range reading.
pub(crate) fn clipping_tail_with_flatness(tail: &[u8], flatness: f64) -> Result<Vec<u8>, String> {
    let mut out = vec![0; tail.len().max(6)];
    let (mut length, mut found) = (0, false);
    blood::clipping_with_flatness(tail, flatness, &mut out, &mut length, &mut found);
    if !found {
        return Err(format!(
            "a clipping path's flatness must be 0 (none) or from {MIN_CLIPPING_FLATNESS} to {MAX_CLIPPING_FLATNESS} device pixels"
        ));
    }
    out.truncate(length);
    Ok(out)
}

/// [`decode_clipping`]'s inverse: `name` as a Pascal string, then `tail`, or
/// the no-flatness tail for an empty one (module doc). `None` for a name past
/// the Pascal string's 255 bytes.
pub(crate) fn encode_clipping(name: &[u8], tail: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![0; 1 + name.len() + tail.len().max(6)];
    let (mut length, mut found) = (0, false);
    blood::clipping_encode(name, tail, &mut out, &mut length, &mut found);
    out.truncate(length);
    found.then_some(out)
}

/// A vector mask's `vmsk` body: version 3, the flags word, the records.
/// `flags` bit 0 inverted, bit 1 not linked, bit 2 disabled.
pub(crate) fn decode_vmsk(body: &[u8], canvas: (u32, u32)) -> Result<(Decoded, u32), String> {
    let (mut flags, mut found) = (0, false);
    blood::vmsk_flags(body, &mut flags, &mut found);
    if !found {
        return Err("the vector mask is not version 3".into());
    }
    Ok((decode(&body[8..], canvas)?, flags))
}

/// [`decode_vmsk`]'s inverse, padded to a multiple of four as Photoshop's
/// own is.
pub(crate) fn encode_vmsk(
    shape: &PathShape,
    canvas: (u32, u32),
    flags: u32,
) -> Result<Vec<u8>, String> {
    let records = encode(shape, canvas, flags & 1 != 0)?;
    let mut length = 0;
    blood::vmsk_length(records.len(), &mut length);
    let mut out = vec![0; length];
    blood::vmsk_head(flags, &mut out);
    out[8..8 + records.len()].copy_from_slice(&records);
    Ok(out)
}
