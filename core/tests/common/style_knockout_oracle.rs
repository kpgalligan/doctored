//! Which entries of a byte document punch through and to what, as `style_knockout.rs` and `style_knockout_merge.rs` had it in Rust before batch 5-B4.

use doctored_core::blood::probe_styled::adjusts;
use doctored_core::doc::{BlendMode, DrDocument, Layer, LayerKind};
use doctored_core::style::Knockout;

use crate::opacity_byte_oracle::quantized;

pub struct Rules<'a> {
    pub doc: &'a DrDocument,
    pub vetoed: bool,
}

impl Rules<'_> {
    fn layers(&self) -> &[Layer] {
        &self.doc.layers
    }

    fn knockout_of(&self, i: usize) -> Knockout {
        let layer = &self.layers()[i];
        // `renders_any_style`: a group whose description parses as an adjustment renders none.
        let style = layer.style.as_deref();
        let style = style.filter(|_| layer.kind != LayerKind::Group || !adjusts(self.doc, i));
        style.map_or(Knockout::None, |style| style.knockout)
    }

    fn punches(&self, i: usize) -> bool {
        self.layers()[i].visible && self.knockout_of(i) != Knockout::None
    }

    fn all(&self) -> std::ops::Range<usize> {
        0..self.layers().len()
    }

    pub fn wants_background(&self) -> bool {
        self.all().any(|i| self.punches(i))
    }

    /// The siblings of entry `i`, in the level it is in.
    fn level(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let layers = self.layers();
        let depth = layers[i].depth;
        let group = (i + 1..layers.len()).find(|&k| layers[k].depth < depth);
        let end = group.unwrap_or(layers.len());
        let start = (0..i).rev().find(|&k| layers[k].depth < depth);
        (start.map_or(0, |k| k + 1)..end).filter(move |&k| layers[k].depth == depth)
    }

    pub fn level_wants_shallow(&self, i: usize) -> bool {
        self.level(i)
            .any(|k| self.layers()[k].visible && self.knockout_of(k) == Knockout::Shallow)
    }

    pub fn reaching(&self) -> Vec<usize> {
        let reaches = |&i: &usize| match self.knockout_of(i) {
            Knockout::Deep => true,
            Knockout::Shallow => self.layers()[i].depth == 0,
            Knockout::None => false,
        };
        let visible = self.all().filter(|&i| self.layers()[i].visible);
        visible.filter(reaches).collect()
    }

    pub fn background(&self, cut: &[bool]) -> Option<usize> {
        let layers = self.layers();
        let entry = layers.first()?;
        let refused = self.vetoed
            || entry.depth != 0
            || entry.kind != LayerKind::Raster
            || adjusts(self.doc, 0)
            || !entry.visible
            || cut.first().copied().unwrap_or(false)
            || entry.blend != BlendMode::Normal
            || quantized(entry.opacity) < 1.0
            || entry.mask_enabled && entry.mask.is_some()
            || entry.style.is_some()
            || entry.offset != (0, 0)
            || entry.pixels.dimensions() != (self.doc.width, self.doc.height)
            || layers.get(1).is_some_and(|l| l.clipped);
        (!refused).then_some(0)
    }

    pub fn snapshot_pixels(&self) -> u64 {
        if !self.wants_background() {
            return 0;
        }
        let layers = self.layers();
        let mut snapshots = u64::from(self.background(&[]).is_some());
        let shallow = |i: usize| layers[i].visible && self.knockout_of(i) == Knockout::Shallow;
        if self.all().any(shallow) {
            let groups = layers.iter().filter(|l| l.kind == LayerKind::Group);
            snapshots += groups.count() as u64;
        }
        let clipped = self.all().filter(|&i| layers[i].clipped && self.punches(i));
        snapshots += clipped.count() as u64;
        u64::from(self.doc.width) * u64::from(self.doc.height) * snapshots
    }

    pub fn merge_wants(&self, members: &[usize]) -> bool {
        let Some(&lowest) = members.first() else {
            return false;
        };
        let wants = members
            .iter()
            .any(|&i| i < self.layers().len() && self.punches(i));
        let clipped = |i: usize| self.layers()[i].clipped;
        let outside = lowest < self.layers().len()
            && clipped(lowest)
            && self.level(lowest).any(|k| k < lowest && !clipped(k));
        wants && !outside
    }
}
