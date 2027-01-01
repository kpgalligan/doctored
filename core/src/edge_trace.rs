//! The Magnetic Lasso's live-wire edge tracer: given where the
//! last fastened anchor is (`from`), the pointer's recent positions (`trail`)
//! and the tool's Width / Contrast / Frequency options, find the cheapest
//! 8-connected pixel path from `from` to the end, preferring strong edges,
//! and say where along it the host should fasten a new anchor.
//!
//! The pipeline, each step bounded by the corridor's pixel count:
//!
//! 1. **Corridor.** Only pixels whose centre lies within `width` of the
//!    polyline `from → trail… → (explicit end)` are considered — the Width
//!    option. Each segment's capsule is stamped as one exact x-interval
//!    per pixel row it touches, then the intervals are sorted and merged per
//!    row, so the work is O(Σ(segment length + 2·width) + corridor px) and
//!    never a per-pixel × per-segment test (`edge_trace_corridor`). A corridor above [`REFUSAL_CAP`] refuses
//!    before any pixel is read.
//! 2. **Edge sample** of each corridor pixel and of its two neighbours
//!    across the edge: the winning channel's Sobel gradient `g` over R·a,
//!    G·a, B·a and A and its strength `s(q) = min(1, |g|/4)` in 0…1
//!    (`edge_trace_cost`, which holds the rule), read from the capture's
//!    `edge_map` — the host's, or one made for this call.
//! 3. **Trail distance** `d(q)`: the chamfer distance (orthogonal 1, diagonal
//!    √2) from the polyline's rasterized pixels, by a two-pass multi-source
//!    raster scan over the corridor (O(corridor px), `edge_trace_corridor`).
//!    A pixel the scan cannot reach counts as `width` away.
//! 4. **Cost.** With `t = contrast / 100` and `c_max` the strongest `s` in the
//!    corridor, a step of length ℓ (1 or √2) along lattice direction `u`
//!    into `q` costs `ℓ·(LAMBDA + 1 − A(q)·D(u,q)·C(q) + TRAIL_PULL·
//!    min(d(q), width)/width)`: the attraction `A = s(q)/c_max` where
//!    `s(q) ≥ t` (else 0), the direction term `D` (full within 22.5° of the
//!    edge's tangent, nothing from 45°) and the sub-pixel term `C` (1 where
//!    the edge runs through the pixel centre, `1 − SUBPIXEL` half a pixel
//!    off), all in `edge_trace_cost`. Normalizing by `c_max` makes the
//!    corridor's own strongest edge the cheapest, so a soft photo edge
//!    attracts as firmly as a hard synthetic one; Contrast is the floor below
//!    which a gradient is not an edge at all. `LAMBDA` keeps a perfect edge
//!    pixel from being free, so path length still matters and the path does
//!    not wander through edge clutter. `TRAIL_PULL` only breaks the octile
//!    ties of a flat stretch toward the trail: at ≤ 0.02 per step it can
//!    never pay for a detour step (≥ 1.05).
//! 5. **Dijkstra**, 8-connected inside the corridor, heap ordered by
//!    `(cost, pixel index)` so equal-cost paths resolve deterministically.
//!    The end is the explicit point's pixel, or for `"snap"` the strongest
//!    pixel with `s ≥ t` whose centre is within `width` of the trail's last
//!    point (ties: nearer, then lower pixel index), else that point's pixel.
//! 6. **Fasten.** `fasten_distance` maps Frequency to a path length `D`; the
//!    fasten pixel is the first path pixel whose cumulative length is ≥ `D`
//!    and whose remaining length is ≥ `min(width, 32)` — an anchor fastened
//!    right under the pointer would jump as the pointer moves. A trail that
//!    goes more than `2·width` from `from`, comes back within `2·width` of
//!    it and encloses an area (shoelace, `from → trail… → from`) of at
//!    least `width ×` its farthest distance — so an overshoot retraced back
//!    is not one — is a loop, at any Frequency, 0 included: the shortest
//!    path home would cut the loop off, so the trace runs as two legs — `from` to the
//!    trail point farthest from `from` (snapping there, so the junction sits
//!    on the edge), then on from the junction pixel to the end — joined
//!    there, and the junction is a fasten candidate under the same
//!    tail rule; the earlier of it and the `D` fasten wins. The host fastens
//!    against [`WORK_BUDGET`] too, from its own corridor estimate
//!    `π·width² + 2·width·trail length`; at Width ≥ ~205 the disc alone
//!    exceeds the budget, so every pointer move fastens whatever the
//!    Frequency.
//! 7. **Output.** Each path pixel's vertex is placed on the edge it locates
//!    (`edge_trace_cost.place`: a pixel at least `t` strong that is a crest
//!    of the parabola across its edge goes to the parabola's vertex, any other
//!    keeps its centre), inside its own pixel's half-open square so `floor`
//!    of a vertex is its pixel and a host can pass it back as `from`. Then
//!    collinear runs are dropped and Douglas–Peucker runs with each point's
//!    own tolerance: 0.25 px for a located vertex, so the wire keeps to the
//!    edge, and 0.5 px for a pixel centre, which is known no better —
//!    separately on `[0, fasten]` and `[fasten, end]` so the start, the end
//!    and the fasten vertex survive.
//!
//! Strict JSON `{from, trail, end, width, contrast, frequency}`; edge samples are
//! `blood/ops_filters.blood`'s `sobel_gradient` (the one Sobel, shared with Find Edges) over R·a, G·a, B·a, A; an
//! exact `(cost, pixel index)`-ordered Dijkstra (a bucket ring, not a heap — same order);
//! Frequency's fasten distance and the Douglas–Peucker output. Every numeric choice's why is in
//! this `//!` doc or `edge_trace_cost`'s. Deterministic: it reads `image` and writes only the
//! map's memo of its samples; tests `core/tests/edge_trace.rs` and `edge_trace_cost.rs` (the
//! timing probes run in `make cancel-bench`).
//!
//! The pipeline is Blood's: `blood/edge_trace.blood`, with `edge_trace_corridor.blood`,
//! `edge_trace_cost.blood` and `edge_map.blood` beside it. What stays here is the request, the caps and
//! the refusals' sentences.

use crate::blood;
use crate::blood_host::{Hosted, Points};
use crate::edge_map::DrEdgeMap;
use crate::pixels::RgbaImage;
use crate::selection_tools::{number, object};
use serde_json::Value;
use std::cell::RefCell;

/// Corridor pixels per pointer move the host fastens against before tracing
/// further (`DR_EDGE_TRACE_WORK_BUDGET` in the C header, which hosts read).
/// 2¹⁷ px: the `make cancel-bench` probe holds one trace of a corridor this
/// size through a warm edge map (the session's, once it holds the corridor's
/// samples) under its declared 16 ms (one frame), so hover tracing keeps pace.
pub(crate) const WORK_BUDGET: u64 = 131_072;
/// The largest corridor a single trace accepts: eight work budgets, room for
/// the one long segment a host may send past the budget (a straight click
/// across the image), while a runaway request refuses before allocating.
/// A looping trace (module doc, step 6) checks it per leg.
pub(crate) const REFUSAL_CAP: u64 = 8 * WORK_BUDGET;
/// Trail points per request, the `dr_selection_quick` seed bound.
const MAX_TRAIL: usize = 4096;
/// Where the trace ends.
pub(crate) enum TraceEnd {
    /// The strongest qualifying edge pixel near the trail's last point.
    Snap,
    /// Exactly this point's pixel.
    Point([f64; 2]),
}

/// A parsed, validated trace request.
pub(crate) struct TraceParams {
    pub(crate) from: [f64; 2],
    pub(crate) trail: Vec<[f64; 2]>,
    pub(crate) end: TraceEnd,
    pub(crate) width: f64,
    pub(crate) contrast: f64,
    pub(crate) frequency: f64,
}

/// A traced path.
pub(crate) struct EdgeTrace {
    /// Path vertices, each its pixel's located edge point or its centre and
    /// inside that pixel's half-open square, `from`'s pixel first.
    pub(crate) vertices: Vec<[f32; 2]>,
    /// The vertex the host should fasten at, if any.
    pub(crate) fasten: Option<usize>,
    /// The corridor's pixel count, the work this trace did.
    pub(crate) corridor_px: u64,
}

/// Parses the strict JSON request `{from, trail, end, width, contrast,
/// frequency}` against a `dims` image. Unknown keys, out-of-range numbers,
/// a trail outside 1…4096 points and coordinates outside `[0,w]×[0,h]`
/// refuse.
pub(crate) fn parse(json: &str, dims: (u32, u32)) -> Result<TraceParams, String> {
    let map = object(
        json,
        &["from", "trail", "end", "width", "contrast", "frequency"],
    )?;
    if dims.0 == 0 || dims.1 == 0 {
        return Err("edge trace source is empty".into());
    }
    let (w, h) = (f64::from(dims.0), f64::from(dims.1));
    let point = |value: &Value, what: &str| -> Result<[f64; 2], String> {
        let pair = value
            .as_array()
            .filter(|pair| pair.len() == 2)
            .ok_or_else(|| format!("{what} must be an [x, y] pair"))?;
        let (x, y) = match (pair[0].as_f64(), pair[1].as_f64()) {
            (Some(x), Some(y)) => (x, y),
            _ => return Err(format!("{what} must be an [x, y] pair of numbers")),
        };
        if !((0.0..=w).contains(&x) && (0.0..=h).contains(&y)) {
            return Err(format!(
                "{what} ({x}, {y}) lies outside the {}×{} image",
                dims.0, dims.1
            ));
        }
        Ok([x, y])
    };
    let from = point(map.get("from").ok_or("from is required")?, "from")?;
    let trail = map
        .get("trail")
        .and_then(Value::as_array)
        .ok_or("trail must be an array of [x, y] pairs")?;
    if trail.is_empty() || trail.len() > MAX_TRAIL {
        return Err(format!(
            "trail must hold 1 to {MAX_TRAIL} points, not {}",
            trail.len()
        ));
    }
    let trail = trail
        .iter()
        .map(|p| point(p, "trail point"))
        .collect::<Result<Vec<_>, _>>()?;
    let end = match map.get("end") {
        Some(Value::String(s)) if s == "snap" => TraceEnd::Snap,
        Some(value @ Value::Array(_)) => TraceEnd::Point(point(value, "end")?),
        _ => return Err("end must be \"snap\" or an [x, y] pair".into()),
    };
    Ok(TraceParams {
        from,
        trail,
        end,
        width: f64::from(number(&map, "width", 10.0, 1.0, 256.0)?),
        contrast: f64::from(number(&map, "contrast", 10.0, 1.0, 100.0)?),
        frequency: f64::from(number(&map, "frequency", 57.0, 0.0, 100.0)?),
    })
}

/// Traces one live-wire path (module doc) over `image`, reading its edge
/// samples through `map` (which must have been made from `image`) or, with
/// none, through a map made for this call alone; the result is the same
/// either way.
pub(crate) fn trace(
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
    let end = match &p.end {
        TraceEnd::Snap => &[],
        TraceEnd::Point(end) => std::slice::from_ref(end),
    };
    let vertices = RefCell::new(Vec::new());
    let take = |points: &[[f32; 2]]| *vertices.borrow_mut() = points.to_vec();
    let host = Hosted::<Points>::new(&take);
    let (mut fasten, mut corridor_px) = (-1, 0);
    let answer = samples.lend(|map| {
        blood::edge_trace(
            map.raw,
            &map.size,
            map.slots,
            map.samples,
            map.used,
            &p.from,
            &p.trail,
            end,
            &[p.width, p.contrast, p.frequency],
            REFUSAL_CAP,
            host.context(),
            &mut fasten,
            &mut corridor_px,
        )
    });
    refusal(host.settle(answer)?, corridor_px)?;
    Ok(EdgeTrace {
        vertices: vertices.into_inner(),
        fasten: usize::try_from(fasten).ok(),
        corridor_px,
    })
}

/// The sentence of the tracer's `answer`, if it is a refusal; `count` is the corridor's pixels.
pub(crate) fn refusal(answer: i32, count: u64) -> Result<(), String> {
    match answer {
        3 => Err(format!(
            "the edge trace corridor covers {count} pixels, over the {REFUSAL_CAP}-pixel limit; \
             narrow the width or shorten the trail"
        )),
        4 => Err("edge trace point lies outside its corridor".into()),
        5 => Err("edge trace found no path inside its corridor".into()),
        6 => Err("internal error: edge trace path is broken".into()),
        _ => Ok(()),
    }
}
