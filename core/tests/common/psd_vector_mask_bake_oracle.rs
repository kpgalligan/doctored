//! What `core/src/psd_vector_mask_bake.rs` drew before Blood read and folded it (`blood/psd_vector_mask_bake.blood`): the parity tests'
//! oracle.

use doctored_core::blood::probe_psd_records::shape_coverage;
use doctored_core::path_geometry::{
    FillRule, PathShape, Subpath, SubpathOp, MAX_PATH_ANCHORS, MAX_SUBPATHS,
};

fn op_from_word(word: i16) -> Option<SubpathOp> {
    match word {
        0 => Some(SubpathOp::Exclude),
        1 => Some(SubpathOp::Unite),
        2 => Some(SubpathOp::Subtract),
        3 => Some(SubpathOp::Intersect),
        _ => None,
    }
}

/// A `vmsk` body as the bake draws it: `shape` holds its subpaths of two or
/// more anchors with their operations (one per subpath, nonzero), its head
/// rewritten ([`folded`]), or is empty, which is the constant `full`;
/// whether the mask starts from all pixels; whether its flags invert it
/// last.
pub struct Bake {
    pub shape: PathShape,
    pub full: bool,
    pub invert: bool,
}

impl Bake {
    /// `None` for a body that does not decode, names an unknown operation
    /// or is disabled (flag bit 2: it masks nothing). The counts are the
    /// file's subpaths and anchors, a skipped subpath among them.
    pub fn read(body: &[u8], canvas: (u32, u32)) -> Option<(Self, usize, usize)> {
        let (decoded, flags) = crate::psd_path_records_oracle::decode_vmsk(body, canvas).ok()?;
        if flags & 4 != 0 {
            return None;
        }
        // The file's words, never `decoded.shape.ops`, which a file whose
        // every word is 0 or every word is 1 does not hold.
        let operations: Vec<SubpathOp> = decoded
            .operations
            .iter()
            .map(|&word| op_from_word(word))
            .collect::<Option<_>>()?;
        let counts = (decoded.shape.subpaths.len(), decoded.shape.anchor_count());
        // From all pixels for an initial fill of 1, or a first subpath (of
        // any anchor count) that subtracts (`vector_mask_combine`).
        let full = decoded.inverted || operations.first() == Some(&SubpathOp::Subtract);
        let kept = decoded
            .shape
            .subpaths
            .into_iter()
            .zip(operations)
            .filter(|(subpath, _)| subpath.anchors.len() >= 2)
            .collect();
        let bake = Self {
            shape: folded(full, kept),
            full,
            invert: flags & 1 != 0,
        };
        Some((bake, counts.0, counts.1))
    }

    /// Its coverage over the whole `canvas` (module doc). The rows and
    /// columns the outline misses are the routine's own fold with every
    /// subpath outside (`artwork_ops_coverage::holds_outside`), so no second
    /// fill is written.
    fn draw(self, canvas: (u32, u32)) -> Result<Vec<u16>, String> {
        let mut coverage = if self.shape.subpaths.is_empty() {
            vec![if self.full { u16::MAX } else { 0 }; canvas.0 as usize * canvas.1 as usize]
        } else {
            shape_coverage(&self.shape, canvas)?
        };
        if self.invert {
            for c in &mut coverage {
                *c = u16::MAX - *c;
            }
        }
        Ok(coverage)
    }
}

/// The fold from `full` (all pixels, or none) over `subpaths` in order, as
/// one shape whose own start (`artwork_ops_coverage`: everything exactly
/// when its first subpath subtracts) gives the same region. Only the head is
/// rewritten, by identities of regions. From all pixels a leading unite is
/// dropped (all ∪ S is all) and the rule repeats on the next; a subtract
/// stays; an intersect becomes a unite (all ∩ S is S); an exclude becomes a
/// subtract (all ⊕ S is all \ S). From none a leading subtract or intersect
/// is dropped (none \ S and none ∩ S are none) and the rule repeats; a unite
/// or an exclude stays (none ∪ S and none ⊕ S are S, and the routine starts
/// from none). Every subpath after the first kept is unchanged. When none is
/// kept the shape is empty and the mask the constant `full`.
fn folded(full: bool, subpaths: Vec<(Subpath, SubpathOp)>) -> PathShape {
    let mut rest = subpaths.into_iter().skip_while(|(_, op)| {
        if full {
            *op == SubpathOp::Unite
        } else {
            matches!(op, SubpathOp::Subtract | SubpathOp::Intersect)
        }
    });
    let Some((first, op)) = rest.next() else {
        return PathShape::default();
    };
    let head = match (full, op) {
        (true, SubpathOp::Intersect) => SubpathOp::Unite,
        (true, SubpathOp::Exclude) => SubpathOp::Subtract,
        (_, op) => op,
    };
    let (subpaths, ops): (Vec<Subpath>, Vec<SubpathOp>) =
        std::iter::once((first, head)).chain(rest).unzip();
    PathShape {
        subpaths,
        fill_rule: FillRule::NonZero,
        ops: Some(ops),
    }
}

/// Whether a `vmsk` body bakes ([`vmsk_coverage`]): it decodes, is enabled
/// (flag bit 2 clear), names only known operations and is within one
/// shape's caps (`path_geometry::MAX_SUBPATHS`, `MAX_PATH_ANCHORS`), counted
/// over the file's subpaths, a skipped one among them. Nothing else is
/// checked: the one window is the canvas (the assert above), and the row
/// work the rasterizer may refuse is known only by drawing it.
pub fn bakes(body: &[u8], canvas: (u32, u32)) -> bool {
    Bake::read(body, canvas).is_some_and(|(_, subpaths, anchors)| {
        subpaths <= MAX_SUBPATHS && anchors <= MAX_PATH_ANCHORS
    })
}

/// The coverage over the whole `canvas` of a `vmsk` body Doctored does not
/// hold as a live vector mask: one coverage of the shape with its
/// operations, from the start its initial fill and first subpath name,
/// inverted last when its flags say so (module doc), for an import that
/// keeps the picture as a raster mask. `None` for a body that does not
/// decode, names an unknown operation or is disabled (flag bit 2: it masks
/// nothing); `Some(Err)` is the rasterizer's refusal (its work budget and
/// edge cap, which the whole mask shares) or a cancellation.
pub fn vmsk_coverage(body: &[u8], canvas: (u32, u32)) -> Option<Result<Vec<u16>, String>> {
    let (bake, _, _) = Bake::read(body, canvas)?;
    Some(bake.draw(canvas))
}
