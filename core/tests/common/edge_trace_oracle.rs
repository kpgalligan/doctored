//! `edge_trace` as the core ran it before Blood, its parsing left out, for `blood_edges.rs`; a leg also
//! answers what its path hides.

use crate::edge_map_oracle::{DrEdgeMap, EdgeSamples};
use crate::edge_trace_corridor_oracle::{
    corridor, pixel_of, trail_distance, Corridor, NONE, STEPS,
};
use crate::edge_trace_cost_oracle::{edge_terms, place, unit_costs, Placed, AXIS};
use doctored_core::pixels::RgbaImage;

/// Corridor pixels per pointer move the host fastens against before tracing
/// further (`DR_EDGE_TRACE_WORK_BUDGET` in the C header, which hosts read).
/// 2¹⁷ px: the `make cancel-bench` probe holds one trace of a corridor this
/// size through a warm edge map (the session's, once it holds the corridor's
/// samples) under its declared 16 ms (one frame), so hover tracing keeps pace.
pub const WORK_BUDGET: u64 = 131_072;
/// The largest corridor a single trace accepts: eight work budgets, room for
/// the one long segment a host may send past the budget (a straight click
/// across the image), while a runaway request refuses before allocating.
/// A looping trace (module doc, step 6) checks it per leg.
pub const REFUSAL_CAP: u64 = 8 * WORK_BUDGET;
/// The per-unit-length floor of every step's cost (see the module doc).
pub const LAMBDA: f64 = 0.05;
/// The trail-distance weight per unit length (see the module doc).
pub const TRAIL_PULL: f64 = 0.02;
/// Douglas–Peucker tolerance in pixels for a vertex at its pixel's centre
/// (module doc, step 7): the centre is only known to within half a pixel.
const SIMPLIFY_TOLERANCE: f64 = 0.5;
/// Douglas–Peucker tolerance in pixels for a located vertex: a quarter of a
/// pixel. Were a located vertex as loose as a centre, the chord from a
/// corner's centre (half a pixel off a hard side) to a vertex far along the
/// side would stand in for the side and half-cover its pixels; at a quarter
/// the side's vertex next to the corner is kept, so the chord stays at the
/// corner. Tighter costs vertices where located points follow a binary
/// staircase's steps: a radius-1000 binary disc traced in four quarters
/// (`core/tests/edge_trace.rs`) simplifies to 1,136 vertices at a quarter,
/// 2,629 at an eighth and 291 at a half.
const LOCATED_TOLERANCE: f64 = 0.25;
/// The fasten tail never needs more than this many pixels of path beyond it.
const TAIL_CAP: f64 = 32.0;

/// Where the trace ends.
pub enum TraceEnd {
    /// The strongest qualifying edge pixel near the trail's last point.
    Snap,
    /// Exactly this point's pixel.
    Point([f64; 2]),
}

/// A parsed, validated trace request.
pub struct TraceParams {
    pub from: [f64; 2],
    pub trail: Vec<[f64; 2]>,
    pub end: TraceEnd,
    pub width: f64,
    pub contrast: f64,
    pub frequency: f64,
}

/// A traced path.
pub struct EdgeTrace {
    /// Path vertices, each its pixel's located edge point or its centre and
    /// inside that pixel's half-open square, `from`'s pixel first.
    pub vertices: Vec<[f32; 2]>,
    /// The vertex the host should fasten at, if any.
    pub fasten: Option<usize>,
    /// The corridor's pixel count, the work this trace did.
    pub corridor_px: u64,
}

/// Frequency → the path length after which the tracer fastens: none at 0
/// (where only a loop's junction fastens, module doc step 6), then
/// log-linear from 800 px at 1 to 40 px at the default 57 and on to 8 px
/// at 100. Log-linear because the slider's useful range spans two orders of
/// magnitude; 8 px at 100 still leaves a few simplified vertices between
/// anchors.
pub fn fasten_distance(frequency: f64) -> Option<f64> {
    if frequency <= 0.0 {
        return None;
    }
    let lerp = |a: f64, b: f64, t: f64| (a.ln() + (b.ln() - a.ln()) * t.clamp(0.0, 1.0)).exp();
    Some(if frequency <= 57.0 {
        lerp(800.0, 40.0, (frequency - 1.0) / 56.0)
    } else {
        lerp(40.0, 8.0, (frequency - 57.0) / 43.0)
    })
}

/// Traces one live-wire path (module doc) over `image`, reading its edge
/// samples through `map` (which must have been made from `image`) or, with
/// none, through a map made for this call alone; the result is the same
/// either way.
pub fn trace(
    image: &RgbaImage,
    map: Option<&DrEdgeMap>,
    p: &TraceParams,
) -> Result<EdgeTrace, String> {
    let own;
    let map = match map {
        Some(map) => map,
        None => {
            own = DrEdgeMap::new(image);
            &own
        }
    };
    let mut samples = map.samples(image)?;
    // A trail that turned back toward `from` is traced as two legs joined
    // at its turning point (module doc, step 6), so the loop is not cut
    // short by the shortest way home.
    let (path, corridor_px, junction) = match loop_turn(p) {
        Some(far) => {
            // The out leg snaps near the turning point like any live wire,
            // so the junction sits on the edge rather than out on the trail;
            // the way back starts from that very pixel.
            let (mut path, out) = trace_leg(
                &mut samples,
                image,
                p,
                p.from,
                &p.trail[..=far],
                &TraceEnd::Snap,
            )?;
            let junction = path.len() - 1;
            let turn = [path[junction].0 as f64 + 0.5, path[junction].1 as f64 + 0.5];
            let (back, home) =
                trace_leg(&mut samples, image, p, turn, &p.trail[far + 1..], &p.end)?;
            path.extend(back.into_iter().skip(1));
            (path, out + home, Some(junction))
        }
        None => {
            let (path, n) = trace_leg(&mut samples, image, p, p.from, &p.trail, &p.end)?;
            (path, n, None)
        }
    };
    // Cumulative path length at each pixel after the first.
    let lengths: Vec<f64> = path
        .windows(2)
        .scan(0.0, |total, pair| {
            let diagonal = pair[0].0 != pair[1].0 && pair[0].1 != pair[1].1;
            *total += if diagonal {
                std::f64::consts::SQRT_2
            } else {
                1.0
            };
            Some(*total)
        })
        .collect();
    let total = lengths.last().copied().unwrap_or(0.0);
    // Path pixel `k` (≥ 1) leaves a tail long enough to fasten at.
    let has_tail = |k: usize| k > 0 && total - lengths[k - 1] >= p.width.min(TAIL_CAP);
    let by_frequency = fasten_distance(p.frequency).and_then(|limit| {
        let k = lengths.iter().position(|&l| l >= limit)? + 1;
        has_tail(k).then_some(k)
    });
    let fasten = by_frequency
        .into_iter()
        .chain(junction.filter(|&k| has_tail(k)))
        .min();
    // Each path pixel's vertex on the edge it locates (module doc, step 7),
    // reading only the path's own samples.
    let t = (p.contrast / 100.0) as f32;
    let placed: Vec<Placed> = path
        .iter()
        .map(|&(x, y)| place(x, y, t, |x, y| samples.gradient(x, y)))
        .collect();
    let (vertices, fasten) = match fasten {
        Some(k) => {
            let head = simplify(&placed[..=k]);
            let rest = simplify(&placed[k..]);
            let at = head.len() - 1;
            (
                head.into_iter().chain(rest.into_iter().skip(1)).collect(),
                Some(at),
            )
        }
        None => (simplify(&placed), None),
    };
    Ok(EdgeTrace {
        vertices,
        fasten,
        corridor_px,
    })
}

/// The trail index to split a looping trail at (module doc, step 6): the
/// point farthest from `from`, when it lies more than `2·width` away, the
/// trail's last point is back within `2·width` of `from`, the farthest
/// point is not the last, and the closed polygon `from → trail… → from`
/// encloses at least `width ×` that farthest distance — so a pointer that
/// overshot and backed up along its own path is not a loop.
fn loop_turn(p: &TraceParams) -> Option<usize> {
    let reach = |q: [f64; 2]| ((q[0] - p.from[0]).powi(2) + (q[1] - p.from[1]).powi(2)).sqrt();
    let (far, distance) =
        p.trail
            .iter()
            .enumerate()
            .fold((0, f64::NEG_INFINITY), |best, (i, &q)| {
                let d = reach(q);
                if d > best.1 {
                    (i, d)
                } else {
                    best
                }
            });
    let back = 2.0 * p.width;
    let last = p.trail.len() - 1;
    // Twice the shoelace area of the closed polygon `from → trail… → from`:
    // a pointer that backed up along its own path encloses next to nothing.
    let ring = || std::iter::once(&p.from).chain(&p.trail);
    let twice_area = ring()
        .zip(ring().skip(1).chain(std::iter::once(&p.from)))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        .abs();
    let encloses = twice_area / 2.0 >= p.width * distance;
    (distance > back && reach(p.trail[last]) <= back && far < last && encloses).then_some(far)
}

/// What a leg's path hides: its corridor, trail distances, unit costs, ends, final costs and predecessors, each
/// queue entry in the order it was taken, and the path.
pub struct Leg {
    pub corridor: Corridor,
    pub distance: Vec<f32>,
    pub unit: Vec<[f64; 4]>,
    pub start: usize,
    pub end: usize,
    pub dist: Vec<f64>,
    pub prev: Vec<usize>,
    pub visits: Vec<(u64, usize)>,
    pub path: Vec<usize>,
}

/// One Dijkstra leg `from → trail… → end` (module doc, steps 1–5),
/// answering the path's pixels and its corridor's pixel count.
pub fn trace_leg(
    samples: &mut EdgeSamples<'_>,
    image: &RgbaImage,
    p: &TraceParams,
    from: [f64; 2],
    trail: &[[f64; 2]],
    end: &TraceEnd,
) -> Result<(Vec<(i64, i64)>, u64), String> {
    let leg = whole_leg(samples, image, p, from, trail, end)?;
    let path = leg.path.iter().map(|&q| leg.corridor.pixels[q]).collect();
    Ok((path, leg.corridor.pixels.len() as u64))
}

pub fn whole_leg(
    samples: &mut EdgeSamples<'_>,
    image: &RgbaImage,
    p: &TraceParams,
    from: [f64; 2],
    trail: &[[f64; 2]],
    end: &TraceEnd,
) -> Result<Leg, String> {
    let (w, h) = image.dimensions();
    let mut poly = Vec::with_capacity(trail.len() + 2);
    poly.push(from);
    poly.extend_from_slice(trail);
    if let TraceEnd::Point(end) = *end {
        poly.push(end);
    }
    let c = corridor(&poly, p.width, w, h)?;
    let n = c.pixels.len();
    let terms: Vec<_> = c
        .pixels
        .iter()
        .map(|&(x, y)| edge_terms(x, y, |x, y| samples.gradient(x, y)))
        .collect();
    let s: Vec<f32> = terms.iter().map(|e| e.strength).collect();
    let d = trail_distance(&c, &poly, w, h);
    let t = (p.contrast / 100.0) as f32;
    let c_max = s.iter().copied().fold(0f32, f32::max);
    // Per pixel, the unit cost of entering it along each lattice axis.
    let unit: Vec<[f64; 4]> = terms
        .iter()
        .zip(&d)
        .map(|(e, &d)| unit_costs(e, t, c_max, f64::from(d).min(p.width) / p.width))
        .collect();
    drop(terms);

    let locate = |point: [f64; 2]| {
        let (x, y) = pixel_of(point, w, h);
        c.index(x, y)
            .ok_or_else(|| "edge trace point lies outside its corridor".to_string())
    };
    let start = locate(from)?;
    let end = match *end {
        TraceEnd::Point(point) => locate(point)?,
        TraceEnd::Snap => {
            let last = trail[trail.len() - 1];
            let reach = |q: usize| {
                let (x, y) = c.pixels[q];
                ((x as f64 + 0.5 - last[0]).powi(2) + (y as f64 + 0.5 - last[1]).powi(2)).sqrt()
            };
            // The strongest, then the nearer, then the lower index.
            let snapped = (0..n)
                .filter(|&q| s[q] >= t && reach(q) <= p.width)
                .min_by(|&a, &b| {
                    (s[b].total_cmp(&s[a]))
                        .then(reach(a).total_cmp(&reach(b)))
                        .then(a.cmp(&b))
                });
            snapped.map_or_else(|| locate(last), Ok)?
        }
    };
    let mut leg = Leg {
        corridor: c,
        distance: d,
        unit,
        start,
        end,
        dist: Vec::new(),
        prev: Vec::new(),
        visits: Vec::new(),
        path: Vec::new(),
    };
    shortest_path(&mut leg)?;
    Ok(leg)
}

/// Dijkstra over the corridor from `start` to `end` (module doc, step 5),
/// answering the corridor indices along the path.
///
/// The queue pops exactly in `(cost, corridor index)` order — corridor
/// indices run in raster order, so ties resolve by pixel index — but is a
/// ring of cost buckets `BUCKET` wide rather than a binary heap, with which
/// the `make cancel-bench` probe's trace measured slower. It is an exact
/// replacement: every step costs at least `LAMBDA = 2·BUCKET`, so nothing is
/// ever pushed into the bucket being drained, each bucket is sorted by
/// `(cost bits, index)` (finite non-negative costs order like their IEEE
/// bits) before it drains, and a step costs at most
/// `√2·(LAMBDA + 1 + TRAIL_PULL)` < `RING` buckets. `unit[q][axis]` is the
/// cost of entering `q` along a lattice axis (`edge_trace_cost::AXIS`).
fn shortest_path(leg: &mut Leg) -> Result<(), String> {
    let (c, unit, start, end) = (&leg.corridor, &leg.unit, leg.start, leg.end);
    let mut visits = Vec::new();
    const BUCKET: f64 = LAMBDA / 2.0;
    const RING: usize = 128;
    // Multiplying by the reciprocal is monotone too, and every step still
    // moves at least one bucket on (it is ≥ 2·BUCKET).
    let key = |cost: f64| (cost * (1.0 / BUCKET)) as u64;
    let n = c.pixels.len();
    let mut dist = vec![f64::INFINITY; n];
    let mut prev = vec![usize::MAX; n];
    let mut ring: Vec<Vec<(u64, usize)>> = vec![Vec::new(); RING];
    dist[start] = 0.0;
    ring[0].push((0f64.to_bits(), start));
    let (mut current, mut pending) = (0u64, 1usize);
    'drain: while pending > 0 {
        let slot = (current % RING as u64) as usize;
        let mut batch = std::mem::take(&mut ring[slot]);
        pending -= batch.len();
        batch.sort_unstable();
        for &(bits, idx) in &batch {
            visits.push((bits, idx));
            if idx == end {
                break 'drain;
            }
            let cost = f64::from_bits(bits);
            if cost > dist[idx] {
                continue;
            }
            for ((&q, &step), &axis) in c.neighbours[idx].iter().zip(&STEPS).zip(&AXIS) {
                if q == NONE {
                    continue;
                }
                let q = q as usize;
                let next = cost + step * unit[q][axis];
                if next < dist[q] {
                    dist[q] = next;
                    prev[q] = idx;
                    ring[(key(next) % RING as u64) as usize].push((next.to_bits(), q));
                    pending += 1;
                }
            }
        }
        batch.clear();
        ring[slot] = batch;
        current += 1;
    }
    if !dist[end].is_finite() {
        return Err("edge trace found no path inside its corridor".into());
    }
    let mut path = vec![end];
    while let Some(&last) = path.last() {
        if last == start {
            break;
        }
        match prev.get(last) {
            Some(&before) if before != usize::MAX => path.push(before),
            _ => return Err("internal error: edge trace path is broken".into()),
        }
    }
    path.reverse();
    (leg.dist, leg.prev, leg.visits, leg.path) = (dist, prev, visits, path);
    Ok(())
}

/// Drops collinear runs (an exactly zero cross product, which the placed
/// points of a pixel-aligned step or of flat ground have), then runs
/// Douglas–Peucker with each point's own tolerance ([`LOCATED_TOLERANCE`]
/// for a located vertex, [`SIMPLIFY_TOLERANCE`] for a pixel centre): a span
/// keeps the point that most exceeds its tolerance, until none does. The
/// first and last points always survive, bit for bit.
fn simplify(path: &[Placed]) -> Vec<[f32; 2]> {
    let mut bent: Vec<&Placed> = Vec::with_capacity(path.len());
    for (i, p) in path.iter().enumerate() {
        if i == 0 || i + 1 == path.len() {
            bent.push(p);
            continue;
        }
        let [px, py] = wide(p.point);
        let ([ax, ay], [bx, by]) = (wide(path[i - 1].point), wide(path[i + 1].point));
        if (px - ax) * (by - py) != (py - ay) * (bx - px) {
            bent.push(p);
        }
    }
    let mut keep = vec![false; bent.len()];
    keep[0] = true;
    keep[bent.len() - 1] = true;
    let mut stack = vec![(0, bent.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let mut far = (0.0, 0);
        for k in a + 1..b {
            let tolerance = if bent[k].located {
                LOCATED_TOLERANCE
            } else {
                SIMPLIFY_TOLERANCE
            };
            let excess = segment_distance(bent[k].point, bent[a].point, bent[b].point) - tolerance;
            if excess > far.0 {
                far = (excess, k);
            }
        }
        if far.0 > 0.0 {
            keep[far.1] = true;
            stack.push((a, far.1));
            stack.push((far.1, b));
        }
    }
    bent.into_iter()
        .zip(keep)
        .filter_map(|(p, kept)| kept.then_some(p.point))
        .collect()
}

fn wide(p: [f32; 2]) -> [f64; 2] {
    [f64::from(p[0]), f64::from(p[1])]
}

pub fn segment_distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f64 {
    let ([px, py], [ax, ay], [bx, by]) = (wide(p), wide(a), wide(b));
    let (dx, dy) = (bx - ax, by - ay);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((px - ax) * dx + (py - ay) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ((px - ax - t * dx).powi(2) + (py - ay - t * dy).powi(2)).sqrt()
}
