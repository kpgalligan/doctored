//! The CURSORS of the 8-bit regional compositor's resolved tree (moved out of
//! `doc_regional_tree` in 13A-4b-ii-b-1): the path of a staged guide's entry,
//! unit positions down through pass-through children, or ending in a clip
//! unit's member step, and what lies there. The walk between two cursors, and
//! every sample, is `blood/composite_region.blood` (`composite_region`). The
//! contract is `regional`'s module doc.

use crate::adjust::Adjustment;
use crate::doc_regional_tree::{ResolvedLevel, ResolvedNode, ResolvedStep, ResolvedUnit, Source};
use crate::regional_guide::PreparedGuide;

impl<'r> ResolvedLevel<'r> {
    /// Unit positions from this level down through `Source::PassThrough`
    /// children to the base whose layer index is `layer` (13A-4b-ii-a), or
    /// to a clip unit's MEMBER step `[.., u, m]` whose node is `layer`
    /// (13A-4b-ii-b-1: a member cursor is always terminal).
    pub(crate) fn path_of_layer(&self, layer: usize) -> Option<Vec<usize>> {
        for (u, unit) in self.units.iter().enumerate() {
            if self.layer_units[u] == layer {
                return Some(vec![u]);
            }
            if let Source::PassThrough(child) = &unit.base.source {
                if let Some(mut path) = child.path_of_layer(layer) {
                    path.insert(0, u);
                    return Some(path);
                }
            }
            for (m, step) in unit.steps.iter().enumerate() {
                if matches!(step, ResolvedStep::Member(node) if node.index == layer) {
                    return Some(vec![u, m]);
                }
            }
        }
        None
    }

    /// `ResolvedUnit::guided` units of this level and, recursively, of every
    /// `Source::PassThrough` base's child level, as paths, unit order — the
    /// twin of the typed `guided_paths` and `stage_node`'s guard — and
    /// (13A-4b-ii-b-1) `[u, m]` for every `ResolvedUnit::guided_member`
    /// step, after the base's own subtree paths.
    pub(crate) fn guided_paths(&self) -> Vec<Vec<usize>> {
        let mut out = Vec::new();
        for (u, unit) in self.units.iter().enumerate() {
            if unit.guided() {
                out.push(vec![u]);
            }
            if let Source::PassThrough(child) = &unit.base.source {
                out.extend(child.guided_paths().into_iter().map(|mut path| {
                    path.insert(0, u);
                    path
                }));
            }
            out.extend(
                (0..unit.steps.len())
                    .filter(|&m| unit.guided_member(m))
                    .map(|m| vec![u, m]),
            );
        }
        out
    }

    /// The unit base at `path` (unit positions through pass-through bases),
    /// or the member node of a clip unit's step `[.., u, m]` (13A-4b-ii-b-1).
    pub(crate) fn node_at(&self, path: &[usize]) -> Option<&ResolvedNode<'r>> {
        let (&u, rest) = path.split_first()?;
        let unit = self.units.get(u)?;
        match (&unit.base.source, rest) {
            (_, []) => Some(&unit.base),
            (Source::PassThrough(child), _) => child.node_at(rest),
            (_, [m]) => match unit.steps.get(*m)? {
                ResolvedStep::Member(node) => Some(node),
                ResolvedStep::ClampOnly => None,
            },
            _ => None,
        }
    }

    fn node_at_mut(&mut self, path: &[usize]) -> Option<&mut ResolvedNode<'r>> {
        let (&u, rest) = path.split_first()?;
        let unit = self.units.get_mut(u)?;
        if rest.is_empty() {
            return Some(&mut unit.base);
        }
        match (&mut unit.base.source, rest) {
            (Source::PassThrough(child), _) => child.node_at_mut(rest),
            (_, [m]) => match unit.steps.get_mut(*m)? {
                ResolvedStep::Member(node) => Some(node),
                ResolvedStep::ClampOnly => None,
            },
            _ => None,
        }
    }

    /// Whether the unit at `path` (unit positions through pass-through
    /// bases) is a CLIP unit — a non-pass-through base over a positional
    /// run — with a non-empty resolved run (13A-4b-ii-b-1).
    pub(crate) fn clip_unit_at(&self, path: &[usize]) -> bool {
        let Some((&u, rest)) = path.split_first() else {
            return false;
        };
        let Some(unit) = self.units.get(u) else {
            return false;
        };
        match (&unit.base.source, rest.is_empty()) {
            (Source::PassThrough(_), true) => false,
            (_, true) => unit.clip_run && !unit.steps.is_empty(),
            (Source::PassThrough(child), false) => child.clip_unit_at(rest),
            _ => false,
        }
    }

    /// Hands the unit base at `path` its staged guide.
    pub(crate) fn set_guide(&mut self, path: &[usize], guide: PreparedGuide) {
        if let Some(node) = self.node_at_mut(path) {
            node.guide = Some(guide);
        }
    }

    /// The adjustment of the unit base at `path`, if it is one.
    pub(crate) fn unit_adjustment(&self, path: &[usize]) -> Option<&Adjustment> {
        match &self.node_at(path)?.source {
            Source::Adjustment(adjustment) => Some(adjustment),
            _ => None,
        }
    }

    /// Whether the unit base at `path` is a pass-through node whose sample
    /// as its children began is held (`ResolvedNode::snapshot`).
    pub(crate) fn snapshot_at(&self, path: &[usize]) -> bool {
        self.node_at(path).is_some_and(|node| node.snapshot)
    }
}

impl ResolvedUnit<'_> {
    /// Whether step `step` is a GUIDED clip member (13A-4b-ii-b-1): an
    /// adjustment with a guide radius — over any base the walk admits, a
    /// styled one included since 13A-4b-ii-b-2 (a packaged base refuses) —
    /// the walk's staged predicate for a member at an admitted level.
    pub(crate) fn guided_member(&self, step: usize) -> bool {
        matches!(self.steps.get(step), Some(ResolvedStep::Member(node))
            if matches!(&node.source, Source::Adjustment(a) if a.guide_radius().is_some()))
    }
}
