//! Select ▸ Grow (contiguous) and Select ▸ Similar (global): colour-based
//! growth of the current selection, NOT a pixel-radius expand (that is
//! `modify_selection` grow, Select ▸ Modify ▸ Expand).
//!
//! Every pixel the selection covers is a reference. A pixel is compared on
//! its KEYS (`halved_keys`, the form `lab_select.wand_key` holds over
//! L\*, a\*, b\*, here over R, G and B): the three channels, the halved
//! cyclic differences q1 = ⌊(G − R + 255)/2⌋, q2 = ⌊(B − G + 255)/2⌋ and
//! q3 = ⌊(R − B + 255)/2⌋, and alpha. It is admitted when the channels lie
//! within the references' range widened by the tolerance t on both sides,
//! q1–q3 within theirs widened by ⌊t/2⌋ (`halved_bounds`) and alpha
//! within its own (**Resolution**). The halving is what makes a hue shift
//! count against the tolerance while a brightness shift, which moves the
//! three channels together, leaves q1–q3 where they were: from grey 100 at
//! t 15, (114,100,100) is in and (115,100,100) is out (q3 moves 8 against a
//! bound of 7), and so is every single-channel step of exactly an odd t.
//! Grow is four-connected from the references the range admits (**Grow's
//! seeds**). The result is the admitted region at full coverage, added to the
//! selection.
//!
//! **Grow's seeds.** A reference the range does not admit (a colour the trim
//! dropped, beyond the bounds) is not made full and seeds nothing: it keeps
//! its coverage through the caller's union, as every unadmitted pixel does.
//! `lab_select`'s take (`lab_similar_60_take.py`, **Partly selected and ragged
//! references** there) measured it on Lab and on this kernel's 8-bit RGB,
//! whose take1 control also met the half-selected reference rule
//! (`is_reference`). That such a reference does not bridge the flood either
//! was measured on Lab and on this kernel's 8-bit RGB by its confirming take
//! (`lab-similar-confirm-60`).
//!
//! **The reference range.** Each key's values over the N references lose
//! ⌊N/10⌋ at each end, every key on its own (`TRIM_DIVISOR`, the rule
//! `lab_select` measured on Lab), before the bounds widen what is left: a
//! value only a few references carry widens nothing. This holds on every
//! document kind; a Grayscale or Duotone pixel, a mask's or a channel's is
//! `[v, v, v, a]`, whose q1–q3 are 127 whatever v, so only v and alpha
//! decide there.
//!
//! **The takes** (Photoshop 26.10.0, exact membership on every pixel).
//! `scripts/photoshop-probe/similar_trim_61_take.py` (`similar-trim-61`)
//! measured Similar and Grow: take1 laid `lab_select_5_take.py`'s 37
//! reference rectangles and single-pixel probes on RGB, Gray and CMYK
//! scenes at 8 and 16 bits, t 15 and 25; take2, held out, its scene B (t 13
//! and 27, other counts and the rects that pin the divisor). Gray met the
//! trim on bytes on both takes at both depths, ⌊N/10⌋ alone of the shares
//! 9 %…11 % on take2. On RGB and CMYK neither the full box nor the trim met
//! on the seven projections the core then compared (R, G, B, A, R−G, G−B,
//! R−B, each within ± t); the trim on the halved keys, a refit of take1,
//! met take2 with 0 pixels off at both depths in both modes.
//! `scripts/photoshop-probe/wand_key_79_take.py` (`wand-key-79`) measured
//! the Magic Wand on RGB and CMYK and the Paint Bucket on RGB, at 8 and 16
//! bits, Contiguous off and on, t 11, 19 and 24, from fields whose cyclic
//! sums take both parities, with single-pixel probes on mixed-sign rays and
//! on each sum's ±t edge: the halved keys met every case (0 pixels), the
//! seven projections missed 674 pixels a depth on RGB and 837 on CMYK
//! (take1's wand, repeated exactly by take2, which also measured the bucket
//! cases take1 lost to the harness). `blur_wand_take.py`'s 8-bit wand and
//! bucket takes (`blur-wand-v1x`, t 0 to 100), re-scored, meet the halved
//! keys on every case too, and so do the CMYK wand's confirming take
//! (`cmyk_k_take.py`) and the 8-bit wand masks of `color_range_671_take.py`
//! (`core/tests/cmyk_select.rs`, `wand_sample_size.rs`), where the seven
//! projections left residuals. The first measurement's facts (2026-09-27)
//! hold under the halved keys: red and blue references at tolerance 0 admit
//! magenta, black and (100,0,100) and refuse grey; a grey-100 reference at
//! tolerance 10 admits ±10 and (105,95,100) and refuses ±11 and
//! (106,94,100); grey-100 and grey-120 references at tolerance 0 exclude
//! (110,100,120) and admit (110,110,110). Unmeasured, and following this
//! kernel: Indexed, float RGB's display codes, Duotone, masks and channels,
//! alpha's bound and trim (one scene only, where no alpha key met:
//! `lab_select`), the Paint Bucket on CMYK, the Sample Size mean,
//! and the Magic Eraser and the Background Eraser, which are defined by the
//! wand's admission.
//!
//! **Resolution.** Every depth compares bytes (`keys`). A byte sample is
//! its own key; a u16 sample — a 16-bit document's, an 8-bit typed
//! document's ×257 codes, a float document's R1 display codes, a mask's or a
//! channel's — is read as its nearest byte, (v + 128) / 257
//! (`precision_quantize::nearest`), R, G and B alike, and so is the host's
//! u16 tolerance (8-bit t × 257, read back to t: a fractional t counts as
//! its nearest whole step). Alpha keeps its own codes and the tolerance's
//! (`lab_select`'s choice; the one take with transparency met no alpha key).
//! A CMYK document's naive RGB is a byte at both depths (`selection_region`'s
//! **Ink**).
//! `scripts/photoshop-probe/key_resolution_80_take.py` (Photoshop 26.10.0,
//! `key-resolution-80`, two sessions, exact membership on every pixel)
//! measured it on 16-bit Gray, neutral RGB and neutral CMYK scenes: fields
//! off the ×257 grid, a checker of two codes 200 apart within one byte, and
//! single-pixel probes at 257·(b ± m) + k on both sides of every byte edge,
//! through Similar, Grow and the wand (Point Sample, Contiguous off and on)
//! at t 15 and 25, then held out at t 13 and 27 on other fields. Bytes met
//! every case of every mode on both takes (CMYK through its 15-bit product,
//! a refit of take1 that take2 confirmed); the u16 comparison (bound 257·t)
//! missed 178 to 260 pixels a tool, no u16 bound from 257·t − 300 to
//! 257·t + 300 met, and neither did truncating bytes. Photoshop's 16-bit
//! store holds a 15-bit grid, i = round(v·32768/65535): Lab's reduction of i
//! to a byte, ⌊(i·255 + 16384)/32768⌋, and (v + 128) / 257 part on 127 of
//! the 65536 u16 codes and on none the grid writes back, so the takes cannot
//! tell them apart and the nearest byte ships. An 8-bit typed document's
//! codes sit on the ×257 grid, where the reading is exact; a code paint left
//! off it reads as its nearest byte. Unmeasured, and following this
//! kernel: the Paint Bucket off the ×257 grid, masks and channels, Duotone,
//! float RGB's display codes, alpha, and a Sample Size box, whose mean is
//! taken over the bytes before they are keyed (`selection_region`'s
//! **Sample Size**).
//!
//! Not measured, and chosen here: the sample source is the flattened
//! composite (as the wand's "select what you see"), not the active layer.
//! Chosen here, and met by no take: alpha is one more key rather than a
//! special case for transparency (the one take with transparency, on one
//! scene, met no alpha key: `lab_select`).
//!
//! The Magic Wand and the Paint Bucket (`selection_region::grow`) run the
//! same predicate anchored at their one seed (`ReferenceRange.from_seed`:
//! min = max = the seed's keys), measured by `wand-key-79` (**The takes**).
//!
//! Byte `dr_doc_select_similar` samples the flattened composite; the typed `similar` kind of
//! `dr_precision_doc_select` reads the u16 selection as its planned input.
//!
//! The keys, the range, its trim and the admission are Blood's
//! (`blood/selection_similar.blood`), as is the flood (`blood/selection_region.blood`).
use crate::blood_host::{codes, Codes, Hosted};
use crate::doc::DrDocument;
use crate::job_control::JobContext;
use crate::precision_image::reserved_vec;
use crate::selection_tools::SelectionSample;

/// The refusal of Grow and Similar (and the Lab forms in `lab_select`) when
/// no pixel is a reference (at least half selected).
pub(crate) const NO_REFERENCE: &str =
    "No pixel is more than half selected, so there is no colour to match.";

/// The status of a Similar or Grow without a reference.
pub(crate) const NOT_FOUND: i32 = 3;

/// The admitted region at full coverage (the caller adds it to the current
/// selection): global, or flooded four-connected from every reference pixel
/// the range admits when `contiguous` (module doc, **Grow's seeds**). A partly
/// covered pixel that is admitted comes back full; one that is not, a
/// reference included, keeps its own coverage through the caller's union.
pub(crate) fn similar<T: SelectionSample>(
    dimensions: (u32, u32),
    pixel: impl Fn(usize) -> [T; 4],
    coverage: &[T],
    tolerance: T,
    contiguous: bool,
    job: JobContext<'_>,
) -> Result<Vec<T>, String> {
    let (w, h) = dimensions;
    if coverage.len() != w as usize * h as usize {
        return Err("selection mask length does not match the canvas".into());
    }
    // A count per value of each key: the six colour keys in 0…255, alpha in 0…MAX.
    let size = 6 * 256 + T::MAX as usize + 1;
    let mut counts = reserved_vec(size)?;
    counts.resize(size, 0u64);
    let mut out = vec![T::zero(); coverage.len()];
    let read = codes(pixel);
    let host = Hosted::<Codes<[T; 4]>>::new(&read);
    let answer = T::similar(
        dimensions,
        coverage,
        tolerance,
        contiguous,
        &mut counts,
        &mut out,
        &host,
        job,
    );
    match host.settle(answer)? {
        NOT_FOUND => Err(NO_REFERENCE.into()),
        _ => Ok(out),
    }
}

impl DrDocument {
    /// Select ▸ Grow / Similar on the flattened composite ("select what you
    /// see", like `magic_wand`): the canvas-sized 0/255 region `similar`
    /// admits from the canvas-sized coverage `mask` (module doc). Err with
    /// the refusal sentence when no pixel is at least half selected, or when
    /// `mask` is not canvas-sized.
    pub fn select_similar(
        &self,
        mask: &[u8],
        tolerance: u8,
        contiguous: bool,
    ) -> Result<Vec<u8>, String> {
        let composite = self.flattened()?;
        let raw = composite.as_raw();
        similar(
            composite.dimensions(),
            |i| [raw[i * 4], raw[i * 4 + 1], raw[i * 4 + 2], raw[i * 4 + 3]],
            mask,
            tolerance,
            contiguous,
            JobContext::NONE,
        )
    }
}
