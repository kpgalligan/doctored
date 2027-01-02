//! Phase 5-4a: the operations that change what is in a byte document's stack (`blood/document_stack.blood`) against the Rust they replaced: every
//! field, each shared value, each list's and name's room, every report, each refusal, and the ids in the order Rust drew them.

use std::sync::atomic::{AtomicUsize, Ordering};

use doctored_core::blood::probe_stack as rules;
use doctored_core::doc::{DrDocument, Layer, LayerKind, LayerRaster};
use doctored_core::doc_structure::Arrange;

use crate::document_stack_oracle::{self as oracle, MAX_GROUP_DEPTH};
use crate::full_stacks::full_document;
use crate::random_stacks::{Draw, ADJUSTMENTS, GROUPS, KNOCKOUTS, LINEAR, MASKS, STYLES};

const ALL: u32 = MASKS | ADJUSTMENTS | STYLES | GROUPS | LINEAR | KNOCKOUTS;
const MAX_LAYERS: usize = 1024;

const ARRANGE: [Arrange; 4] = [
    Arrange::Front,
    Arrange::Forward,
    Arrange::Backward,
    Arrange::Back,
];

#[derive(Clone, Debug)]
enum Op {
    Move(usize, usize, u16),
    Arrange(usize, usize),
    Group(Vec<usize>, String),
    Ungroup(usize),
    Remove(usize),
    RemoveSet(Vec<usize>),
    Duplicate(usize),
    DuplicateSet(Vec<usize>),
}

/// What an operation answers: the document, the new group, the entries unclipped and the entries reordered.
type Answer = Option<(DrDocument, Option<usize>, Vec<usize>, Vec<usize>)>;

fn alone(made: Option<DrDocument>) -> Answer {
    Some((made?, None, vec![], vec![]))
}

fn live(d: &DrDocument, op: &Op) -> Answer {
    match op {
        Op::Move(from, to, depth) => alone(d.move_layer_to(*from, *to, *depth)),
        Op::Arrange(i, how) => alone(d.arrange_layer(*i, ARRANGE[*how])),
        Op::Group(set, name) => d
            .group_layers(set, name)
            .map(|(made, group, cleared, moved)| (made, Some(group), cleared, moved)),
        Op::Ungroup(i) => d
            .ungroup_layer(*i)
            .map(|(made, cleared)| (made, None, cleared, vec![])),
        Op::Remove(i) => alone(d.removing_layer(*i)),
        Op::RemoveSet(set) => alone(d.remove_layers(set)),
        Op::Duplicate(i) => alone(d.duplicating_layer(*i)),
        Op::DuplicateSet(set) => alone(d.duplicate_layers(set)),
    }
}

fn replaced(d: &DrDocument, op: &Op, mint: &mut dyn FnMut() -> u64) -> Answer {
    match op {
        Op::Move(from, to, depth) => alone(oracle::move_layer_to(d, *from, *to, *depth)),
        Op::Arrange(i, how) => alone(oracle::arrange_layer(d, *i, ARRANGE[*how])),
        Op::Group(set, name) => oracle::group_layers(d, set, name, mint)
            .map(|(made, group, cleared, moved)| (made, Some(group), cleared, moved)),
        Op::Ungroup(i) => {
            oracle::ungroup_layer(d, *i).map(|(made, cleared)| (made, None, cleared, vec![]))
        }
        Op::Remove(i) => alone(oracle::removing_layer(d, *i)),
        Op::RemoveSet(set) => alone(oracle::remove_layers(d, set)),
        Op::Duplicate(i) => alone(oracle::duplicating_layer(d, *i, mint)),
        Op::DuplicateSet(set) => alone(oracle::duplicate_layers(d, set, mint)),
    }
}

/// No document has an id so high: the oracle's draws, from it up.
const DRAWN: u64 = 1 << 62;

/// `op` by both on `d`; what differs is said, and what the live one made answered.
fn both(d: &DrDocument, op: &Op, said: &str) -> Option<DrDocument> {
    let answer = live(d, op);
    let mut next = DRAWN;
    let expected = replaced(d, op, &mut || {
        next += 1;
        next
    });
    let said = format!("{said}: {op:?} of {} entries", d.layers.len());
    assert_eq!(answer.is_some(), expected.is_some(), "{said}");
    let (made, group, cleared, moved) = answer?;
    let (mut of, of_group, of_cleared, of_moved) = expected?;
    assert_eq!(
        (group, &cleared, &moved),
        (of_group, &of_cleared, &of_moved),
        "{said}"
    );
    assert_eq!(made.layers.len(), of.layers.len(), "{said}");
    // The ids are the process's, so what can be compared is that they are new and were drawn in the same order.
    let mut drawn = Vec::new();
    for (layer, of) in made.layers.iter().zip(&mut of.layers) {
        if of.id > DRAWN {
            drawn.push((of.id, layer.id));
            of.id = layer.id;
        }
    }
    drawn.sort_unstable();
    assert!(
        drawn.windows(2).all(|w| w[0].1 < w[1].1),
        "{said}: {drawn:?}"
    );
    assert!(
        drawn
            .iter()
            .all(|(_, id)| d.layer_index_by_id(*id).is_none()),
        "{said}"
    );
    if let Some(group) = group {
        // Its pixels and memos are its own: the same, and nobody else's.
        let (new, of) = (&made.layers[group], &mut of.layers[group]);
        assert!(new.pixels.dimensions() == (1, 1) && new.pixels.same_bytes(&of.pixels));
        assert_eq!(new.pixels.weak_count(), of.pixels.weak_count(), "{said}");
        let (a, b) = (&new.mask_properties, &of.mask_properties);
        assert_eq!(
            (a.offset, a.linked, a.density, a.feather, a.outside_coverage),
            (b.offset, b.linked, b.density, b.feather, b.outside_coverage)
        );
        of.pixels = new.pixels.clone();
        of.mask_properties = new.mask_properties.clone();
    }
    assert_eq!(of.p_differs(&made), None, "{said}");
    Some(made)
}

/// Some entries of `n`, now and then one twice, out of order, out of range or none.
fn set(r: &mut Draw, n: usize) -> Vec<usize> {
    let count = [0, 1, 2, 2, 3, 3, 4, 7][r.to(8) as usize];
    let past = u64::from(r.p(4));
    (0..count).map(|_| r.to(n as u64 + past) as usize).collect()
}

/// Some entries of one level, as a grouping wants them.
fn siblings(r: &mut Draw, layers: &[Layer]) -> Vec<usize> {
    let of = r.to(layers.len() as u64) as usize;
    let level = oracle::units(layers, oracle::level_range(layers, of), layers[of].depth);
    let share = [15, 40, 100][r.to(3) as usize];
    let mut set: Vec<usize> = level.iter().map(|u| u.idx).filter(|_| r.p(share)).collect();
    if r.p(50) {
        set.reverse();
    }
    set
}

fn name(r: &mut Draw) -> String {
    [
        "",
        "Group 1",
        "Ét\u{1F58C}",
        "a name of more than twenty-four bytes",
    ][r.to(4) as usize]
        .into()
}

/// An operation anywhere on `layers`, most of them possible.
fn any(r: &mut Draw, layers: &[Layer]) -> Op {
    let n = layers.len();
    let at = |r: &mut Draw| {
        let past = u64::from(r.p(3));
        r.to(n as u64 + past) as usize
    };
    match r.to(10) {
        0 | 1 => {
            let to = at(r);
            // The depth of what it lands beside, or one either way.
            let near = layers.get(to).map_or(0, |l| l.depth);
            let depth = [near, near + 1, near.saturating_sub(1), r.to(13) as u16][r.to(4) as usize];
            Op::Move(at(r), to, depth)
        }
        2 => Op::Arrange(at(r), r.to(4) as usize),
        3 | 4 => Op::Group(siblings(r, layers), name(r)),
        5 => Op::Group(set(r, n), name(r)),
        6 => {
            let groups: Vec<usize> = (0..n)
                .filter(|&i| layers[i].kind == LayerKind::Group)
                .collect();
            match groups.len() {
                0 => Op::Ungroup(at(r)),
                count => Op::Ungroup(groups[r.to(count as u64) as usize]),
            }
        }
        7 if r.p(50) => Op::Remove(at(r)),
        7 => Op::RemoveSet(set(r, n)),
        8 => Op::Duplicate(at(r)),
        _ => Op::DuplicateSet(set(r, n)),
    }
}

/// A well formed stack of `n` entries: each one's depth and whether it is a group, deep ones as likely as flat ones.
fn forest(r: &mut Draw, n: usize) -> Vec<(u16, bool)> {
    let steep = r.to(60);
    // From the top down: an entry is as deep as the one above, deeper if that is a group, or shallower.
    let mut out: Vec<(u16, bool)> = Vec::new();
    for _ in 0..n {
        let depth = match out.last() {
            None => 0,
            Some(&(depth, true)) if depth < MAX_GROUP_DEPTH && r.p(80) => depth + 1,
            Some(&(depth, _)) => depth - r.to(u64::from(depth) + 1).min(r.to(4)) as u16,
        };
        out.push((depth, r.p(15 + steep)));
    }
    out.reverse();
    out
}

/// A document of `shape`, its layers those of full documents in turn, some clipped, some names with room.
fn shaped(r: &mut Draw, pool: &[DrDocument], shape: &[(u16, bool)]) -> DrDocument {
    let mut d = pool[r.to(pool.len() as u64) as usize].clone();
    let base = 1_000_000 + r.to(1 << 40);
    d.layers = Vec::with_capacity(shape.len() + r.to(3) as usize);
    for (i, &(depth, group)) in shape.iter().enumerate() {
        let of = &pool[r.to(pool.len() as u64) as usize];
        let mut layer = of.layers[r.to(of.layers.len() as u64) as usize].clone();
        (layer.id, layer.depth, layer.clipped) = (base + i as u64, depth, r.p(35));
        layer.kind = if group {
            LayerKind::Group
        } else {
            LayerKind::Raster
        };
        if r.p(20) {
            layer.name.reserve_exact(r.to(30) as usize);
        }
        d.layers.push(layer);
    }
    d
}

/// Documents to take layers of; without sources, whose table knows an asset by its layers.
fn pool() -> Vec<DrDocument> {
    let plain = |d: &DrDocument| {
        let mut d = d.clone();
        for layer in &mut d.layers {
            (layer.retained_source, layer.warp, layer.generated) = (None, None, None);
        }
        d
    };
    (0..40)
        .map(|seed| plain(&full_document(seed + 120_000, ALL)))
        .collect()
}

/// `d` in a form of its own: written, only its block, or both.
fn in_a_form(d: &DrDocument, which: usize) -> DrDocument {
    let through = d.p_through();
    match which % 3 {
        0 => d.clone(),
        1 => through,
        _ => {
            assert_eq!(through.layers.len(), d.layers.len());
            through
        }
    }
}

/// Every index and one past it and far past it.
fn everywhere(n: usize) -> impl Iterator<Item = usize> + Clone {
    (0..n + 2).chain([usize::MAX])
}

/// Each operation at every index, a move to every place at every depth about it, a set of every two entries.
fn exhaust(d: &DrDocument, said: &str, seen: &mut [[usize; 2]; 8]) {
    let n = d.layers.len();
    let mut run = |k: usize, op: Op| {
        let on = in_a_form(d, k + seen[k][0] + seen[k][1]);
        let made = both(&on, &op, said).is_some();
        seen[k][usize::from(made)] += 1;
    };
    for i in everywhere(n) {
        for to in everywhere(n) {
            for depth in [0, 1, 2, 3, 9, 10, 11, u16::MAX] {
                run(0, Op::Move(i, to, depth));
            }
            run(2, Op::Group(vec![i, to], "Pair".into()));
            run(5, Op::RemoveSet(vec![i, to]));
            run(7, Op::DuplicateSet(vec![to, i]));
        }
        (0..4).for_each(|how| run(1, Op::Arrange(i, how)));
        run(2, Op::Group(vec![i], String::new()));
        run(3, Op::Ungroup(i));
        run(4, Op::Remove(i));
        run(6, Op::Duplicate(i));
    }
    run(2, Op::Group(vec![], "None".into()));
    run(2, Op::Group((0..n).collect(), "All".into()));
    run(5, Op::RemoveSet(vec![]));
    run(5, Op::RemoveSet((1..n).collect()));
    run(7, Op::DuplicateSet((0..n).rev().collect()));
}

/// The sums of what four threads saw, `work` told which of the four it is.
fn in_four(work: impl Fn(u64, &mut [[usize; 2]; 8]) + Sync) -> [[usize; 2]; 8] {
    let mut all = [[0; 2]; 8];
    std::thread::scope(|scope| {
        let start = |t: u64| {
            let work = &work;
            scope.spawn(move || {
                let mut seen = [[0; 2]; 8];
                work(t, &mut seen);
                seen
            })
        };
        let started: Vec<_> = (0..4).map(start).collect();
        for thread in started {
            let seen = thread.join().unwrap();
            for (sum, seen) in all.iter_mut().zip(seen) {
                (sum[0], sum[1]) = (sum[0] + seen[0], sum[1] + seen[1]);
            }
        }
    });
    all
}

#[test]
fn every_operation_at_every_index_of_full_documents() {
    let seen = in_four(|t, seen| {
        for seed in (t..400).step_by(4) {
            let d = full_document(seed + 130_000, ALL);
            exhaust(&d, &format!("seed {seed}"), seen);
        }
    });
    println!("refused and made: {seen:?}");
    assert!(seen.iter().all(|[a, b]| *a > 100 && *b > 100), "{seen:?}");
}

/// Where the depths make no forest an operation refuses or not, as the Rust did; and where they make one.
#[test]
fn every_operation_at_every_index_of_any_depths() {
    let pool = pool();
    let malformed = AtomicUsize::new(0);
    let seen = in_four(|t, seen| {
        let mut r = Draw(0x5bd1_e995 + t);
        for k in 0..400 {
            let n = 1 + r.to(7) as usize;
            let shape: Vec<(u16, bool)> = if k % 3 == 0 {
                forest(&mut r, n)
            } else {
                let any = |r: &mut Draw| {
                    let odd = [10, 11, u16::MAX - 1, u16::MAX][r.to(4) as usize];
                    (if r.p(8) { odd } else { r.to(3) as u16 }, r.p(50))
                };
                (0..n).map(|_| any(&mut r)).collect()
            };
            let d = shaped(&mut r, &pool, &shape);
            malformed.fetch_add(
                usize::from(!oracle::well_formed(&d.layers)),
                Ordering::Relaxed,
            );
            exhaust(&d, &format!("{t}.{k} {shape:?}"), seen);
        }
    });
    println!("refused and made: {seen:?}, {malformed:?} malformed");
    assert!(seen.iter().all(|[a, b]| *a > 100 && *b > 100), "{seen:?}");
    assert!(malformed.into_inner() > 100);
}

/// Long sequences, each step on what an earlier one made, with undo and redo, from a few entries up to the cap and ten deep.
#[test]
fn long_sequences_with_undo() {
    let pool = pool();
    let (most, deepest) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let seen = in_four(|t, seen| {
        let mut r = Draw(0x9e37_79b9 + t);
        for k in 0..7 {
            let n = [3, 20, 90, 400, 1000, MAX_LAYERS, MAX_LAYERS + 6][k];
            let shape = forest(&mut r, n);
            let mut states = vec![shaped(&mut r, &pool, &shape)];
            let mut at = 0usize;
            for step in 0..[3000, 2000, 1500, 400, 200, 200, 100][k] {
                match r.to(8) {
                    0 => at = at.saturating_sub(1 + r.to(3) as usize),
                    1 => at = (at + 1).min(states.len() - 1),
                    _ => {
                        let op = any(&mut r, &states[at].layers);
                        let which = match op {
                            Op::Move(..) => 0,
                            Op::Arrange(..) => 1,
                            Op::Group(..) => 2,
                            Op::Ungroup(_) => 3,
                            Op::Remove(_) => 4,
                            Op::RemoveSet(_) => 5,
                            Op::Duplicate(_) => 6,
                            Op::DuplicateSet(_) => 7,
                        };
                        let made = both(&states[at], &op, &format!("{t}.{k}.{step}"));
                        seen[which][usize::from(made.is_some())] += 1;
                        if let Some(made) = made {
                            most.fetch_max(made.layers.len(), Ordering::Relaxed);
                            let depth = made.layers.iter().map(|l| l.depth).max().unwrap();
                            deepest.fetch_max(depth.into(), Ordering::Relaxed);
                            states.truncate(at + 1);
                            states.push(made);
                            at += 1;
                        }
                    }
                }
            }
        }
    });
    println!("refused and made: {seen:?}, {most:?} entries, {deepest:?} deep");
    assert!(seen.iter().all(|[_, made]| *made > 50), "{seen:?}");
    assert!(most.into_inner() > MAX_LAYERS && deepest.into_inner() == 10);
}

/// The cap on layers: a copy that reaches it, one that passes it, and a stack that is past it already.
#[test]
fn a_copy_stops_at_the_cap() {
    let (pool, mut r) = (pool(), Draw(77));
    for (n, k, fits) in [
        (1023, 1, true),
        (1024, 1, false),
        (1022, 3, false),
        (1021, 3, true),
    ] {
        let mut shape = vec![(0, false); n];
        for entry in &mut shape[..k - 1] {
            *entry = (1, false);
        }
        shape[k - 1] = (0, true);
        let d = shaped(&mut r, &pool, &shape);
        let made = both(&d, &Op::Duplicate(k - 1), "cap");
        assert_eq!(made.is_some(), fits, "{n} and {k}");
        assert!(both(&d, &Op::Remove(k - 1), "cap").is_some());
    }
}

/// Six threads work on from one document that has a block and no view, and the document stays as it was.
#[test]
fn threads_share_one_document() {
    let pool = pool();
    for seed in 0..24 {
        let mut r = Draw(seed + 31);
        let shape = forest(&mut r, [4, 30, 200][seed as usize % 3]);
        let written = shaped(&mut r, &pool, &shape).clone();
        let shared = written.p_through();
        std::thread::scope(|scope| {
            for t in 0..6 {
                let shared = &shared;
                scope.spawn(move || {
                    let mut r = Draw(seed * 64 + t + 1);
                    for round in 0..6 {
                        let mut d = None;
                        for _ in 0..8 {
                            let on = d.as_ref().unwrap_or(shared);
                            let op = any(&mut r, &on.layers);
                            d = both(on, &op, &format!("{seed}.{t}.{round}")).or(d);
                        }
                    }
                });
            }
        });
        assert_eq!(written.p_differs(&shared), None, "{seed}");
    }
}

/// An entry that stays as it was is one block in both states, and its raster's handles are as many as a clone's.
#[test]
fn what_stays_is_shared() {
    let (pool, mut r) = (pool(), Draw(5));
    for _ in 0..40 {
        let shape = forest(&mut r, 30);
        let d = shaped(&mut r, &pool, &shape).clone();
        let op = any(&mut r, &d.layers);
        let Some(made) = both(&d, &op, "shared") else {
            continue;
        };
        for layer in &made.layers {
            let Some(i) = d.layer_index_by_id(layer.id) else {
                continue;
            };
            assert!(LayerRaster::ptr_eq(&layer.pixels, &d.layers[i].pixels));
        }
    }
}

/// `doc_group`'s rules as Rust's own readers ask them, at every index, level and set.
#[test]
fn the_rules_of_a_stack_are_one() {
    let (pool, mut r) = (pool(), Draw(9));
    let mut groups = 0;
    for k in 0..400 {
        let n = r.to([8, 40][k % 2]) as usize;
        let shape: Vec<(u16, bool)> = if k % 4 < 2 {
            forest(&mut r, n)
        } else {
            (0..n).map(|_| (r.to(4) as u16, r.p(50))).collect()
        };
        let d = shaped(&mut r, &pool, &shape);
        let layers = &d.layers[..];
        for i in everywhere(n) {
            assert_eq!(rules::subtree(layers, i), oracle::subtree(layers, i));
            let parent = rules::parent(layers, i);
            groups += usize::from(parent.is_some());
            assert_eq!(parent, oracle::parent(layers, i), "{shape:?} {i}");
            let level = rules::level_range(layers, i);
            assert_eq!(level, oracle::level_range(layers, i), "{shape:?} {i}");
            for depth in 0..4 {
                let units = oracle::units(layers, level.clone(), depth);
                let units: Vec<_> = units.iter().map(|u| (u.start, u.idx)).collect();
                assert_eq!(rules::units(layers, level.clone(), depth), units);
            }
        }
        for _ in 0..20 {
            let set = set(&mut r, n.max(1));
            assert_eq!(
                rules::independent_roots(layers, &set),
                oracle::independent_roots(layers, &set),
                "{shape:?} {set:?}"
            );
        }
    }
    assert!(groups > 1000, "{groups}");
}
