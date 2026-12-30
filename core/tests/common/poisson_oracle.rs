//! The Rust solver `blood/poisson.blood` replaced, kept as its oracle: the core's own code as it
//! stood, but for its job, which counts the checkpoints and can refuse one.

use std::cell::Cell;
use std::collections::VecDeque;

/// Counts checkpoints; the one numbered `refuse_at` (from 1) and every later one is refused.
#[derive(Clone, Copy)]
pub struct JobContext<'a> {
    pub seen: &'a Cell<u64>,
    pub refuse_at: u64,
}

impl JobContext<'_> {
    fn check(self) -> Result<(), String> {
        self.seen.set(self.seen.get() + 1);
        if self.seen.get() >= self.refuse_at {
            return Err("operation cancelled".into());
        }
        Ok(())
    }

    fn every(self, index: usize) -> Result<(), String> {
        if index & 4095 == 0 {
            self.check()?;
        }
        Ok(())
    }
}

/// Coarsen while the level's larger side exceeds this. 8 is small enough
/// that [`COARSE_SWEEPS`] solves it to machine accuracy and large enough
/// that the restricted geometry still resembles the region.
const COARSEST_SIDE: usize = 8;
/// Hard ceiling on the pyramid depth, so a pathological window cannot build
/// an unbounded level list. 12 levels reach a 32 768-px side.
const MAX_LEVELS: usize = 12;
/// Sweeps on the coarsest grid, where SOR at its own ω is the solver rather
/// than a smoother: at ≤ 8×8 unknowns it cuts the error by 10³ in ~10
/// sweeps, so 40 is machine accuracy for at most 40·64 = 2 560 updates.
const COARSE_SWEEPS: u32 = 40;
/// Sweeps a level during the initial cascade. The cascade only has to put
/// the V-cycles inside their asymptotic regime; 8 does that for a fraction
/// of the cost of solving each level.
const CASCADE_SWEEPS: u32 = 8;
/// Pre-smoothing sweeps in a V-cycle. (2, 2) is the standard choice for the
/// 5-point stencil with red-black Gauss-Seidel and the one measured above;
/// (1, 1) costs half as much and lands 20× worse.
const NU_PRE: u32 = 2;
/// Post-smoothing sweeps in a V-cycle. See [`NU_PRE`].
const NU_POST: u32 = 2;
/// V-cycles always run at full resolution, before the residual is consulted
/// at all. On a Dirichlet-dominated region each is worth roughly a factor of
/// 10, so four take a ~100-code-value initial error to ~0.001; on the
/// zero-flux-dominated shapes below the factor is nearer 2, which is what
/// [`MAX_V_CYCLES`] and the residual test are for.
const V_CYCLES: u32 = 4;
/// The hard ceiling on V-cycles: past [`V_CYCLES`] the loop keeps cycling
/// only while the measured residual is still above tolerance, and stops
/// either way here. Sixteen bounds the solve at four times the scheduled
/// cost — the property `sweep_budget` states and a test asserts — and no
/// geometry measured needs more than six.
const MAX_V_CYCLES: u32 = 12;
/// The residual tolerance, RELATIVE to the boundary data's own magnitude
/// (`max |b|` over the Dirichlet contour), since the solution is bounded by
/// that by the maximum principle and a bare absolute number would mean
/// something different for every image.
///
/// It is not a bound on the error — no residual is, and on a mostly-Neumann
/// region the two are far apart because the smallest eigenvalue is tiny —
/// so the number comes from measurement, not from theory: across every
/// geometry in `heal_tests`' accuracy sweep (square, disc, L, strip, a frame
/// flush with all four window edges, a U along three) a residual at this
/// tolerance came with at most 0.09 code values of error against an f64
/// reference, and the byte quantization step is 1.
const RESIDUAL_TOL: f32 = 1e-4;
/// The coarse error equation's scale: the stencil is the unscaled 5-point
/// Laplacian, which at mesh spacing 2 represents `−4Δ`. See the module doc.
const COARSE_RHS_SCALE: f32 = 4.0;
/// ω is clamped here. 1.995 is ω_opt for a ~1250-px region; below 1.0 the
/// iteration would under-relax for no reason.
const OMEGA_RANGE: (f32, f32) = (1.0, 1.995);

/// The region a membrane solve runs over, in WINDOW coordinates.
///
/// # The one classification rule
///
/// A **candidate** is `covered ∧ usable`. For a candidate, a 4-neighbour is
/// *skipped* when it is off-window, off-layer, or `covered ∧ ¬usable` — it
/// contributes nothing and reduces the divisor, a zero-flux (homogeneous
/// Neumann) edge. A neighbour that is `usable ∧ ¬covered` makes the
/// candidate a **Dirichlet boundary** pixel (`u = b`, fixed). Everything
/// else is a stencil neighbour. A candidate with no Dirichlet-making
/// neighbour and a divisor ≥ 1 is an **unknown**; a candidate with divisor 0
/// is **inert** and keeps `u = 0` — an isolated opaque pixel in a
/// transparent sea heals as a plain clone, which is the only defensible
/// answer when there is no neighbourhood to match.
///
/// Dividing by the actual neighbour count rather than a constant 4 is what
/// keeps a footprint that touches the canvas edge from growing a dark rim
/// there.
pub struct Region<'a> {
    /// Window width in pixels.
    pub w: usize,
    /// Window height in pixels.
    pub h: usize,
    /// Coverage ≥ [`COVERED_THRESHOLD`]. See the classification rule above.
    pub covered: &'a [bool],
    /// Inside the canvas AND inside the layer's extent AND layer alpha > 0.
    pub usable: &'a [bool],
}

/// What a window pixel is to the solve.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Takes part in nothing and keeps `u = 0`: a non-candidate, or an
    /// INERT candidate (divisor 0), which the caller then writes back as the
    /// plain clone.
    Skip,
    /// A candidate next to an uncovered usable pixel; `u = b`, fixed.
    Boundary,
    /// A candidate solved by relaxation.
    Unknown,
    /// An unknown in a component with no boundary at all: fixed at the
    /// pure-Neumann constant gauge (see [`Level::gauge`]).
    Gauge,
}

/// One grid of the multigrid hierarchy.
struct Level {
    w: usize,
    h: usize,
    kind: Vec<Kind>,
    b: Vec<f32>,
    /// Unknowns of each red-black colour, packed as `(index << 4) | stencil`
    /// — the window is capped well below 2²⁸ pixels, so the index fits in
    /// the upper 28 bits and the 4 stencil bits in the lower. Packing halves
    /// this list's memory, which at a 32-megapixel window is the difference
    /// between 128 MB and 256 MB.
    red: Vec<u32>,
    black: Vec<u32>,
    /// `(index, value)` for every pixel of a component that has no Dirichlet
    /// boundary. A pure-Neumann system has the constant as its only harmonic
    /// solution and zero as a fixed point of the iteration, so relaxing it
    /// would silently commit the RAW source; these pixels take `mean(b)` over
    /// their own component instead — the gauge that matches illumination on
    /// average — and are excluded from every sweep so the value is exact.
    gauge: Vec<(u32, f32)>,
    /// SOR factor for this level, from its hydraulic diameter.
    omega: f32,
    /// Unknowns actually solved here, gauge pixels included.
    unknowns: usize,
}

pub fn solve_membrane_with_context(
    region: &Region,
    b: &[f32],
    max_diameter: usize,
    u: &mut [f32],
    control: JobContext<'_>,
) -> Result<usize, String> {
    solve_membrane_policy(region, b, max_diameter, u, control, false)
}

/// The same multigrid algorithm with a separately bounded, measured u16
/// residual gate. Legacy callers retain their original stopping schedule.
pub fn solve_membrane_precision(
    region: &Region,
    b: &[f32],
    max_diameter: usize,
    u: &mut [f32],
    control: JobContext<'_>,
) -> Result<usize, String> {
    solve_membrane_policy(region, b, max_diameter, u, control, true)
}

fn solve_membrane_policy(
    region: &Region,
    b: &[f32],
    max_diameter: usize,
    u: &mut [f32],
    control: JobContext<'_>,
    precision: bool,
) -> Result<usize, String> {
    control.check()?;
    let n = match region.w.checked_mul(region.h) {
        Some(n) if n > 0 => n,
        _ => return Ok(0),
    };
    if region.covered.len() < n || region.usable.len() < n || b.len() < n || u.len() < n {
        return Ok(0);
    }
    let mut levels = vec![classify(region, b, max_diameter, control)?];
    while levels.len() < MAX_LEVELS {
        let last = &levels[levels.len() - 1];
        if last.w.max(last.h) <= COARSEST_SIDE || last.unknowns == 0 {
            break;
        }
        let coarse = restrict(last, max_diameter >> levels.len(), control)?;
        levels.push(coarse);
    }
    let top = levels.len() - 1;

    // Cascade: a coarse-to-fine initial guess, SOR at each level's own ω.
    let mut coarse_u: Vec<f32> = Vec::new();
    for level in (1..levels.len()).rev() {
        control.check()?;
        let grid = &levels[level];
        let mut level_u = vec![0f32; grid.w * grid.h];
        if level < top {
            prolongate(&levels[level + 1], &coarse_u, grid, &mut level_u, control)?;
        }
        seed(grid, &mut level_u, control)?;
        let sweeps = if level == top {
            COARSE_SWEEPS
        } else {
            CASCADE_SWEEPS
        };
        smooth(grid, sweeps, grid.omega, &mut level_u, None, control)?;
        coarse_u = level_u;
    }
    let fine = &levels[0];
    if top > 0 {
        prolongate(&levels[1], &coarse_u, fine, u, control)?;
    }
    seed(fine, u, control)?;
    if top == 0 {
        // A single level IS the coarsest grid: SOR solves it outright.
        smooth(fine, COARSE_SWEEPS, fine.omega, u, None, control)?;
        if precision {
            precision_refine(&levels, u, control)?;
        }
        return Ok(fine.unknowns);
    }
    // The stopping rule: [`V_CYCLES`] cycles whatever happens, then as many
    // more as the MEASURED residual asks for, up to [`MAX_V_CYCLES`]. A
    // fixed cycle count is a cost guarantee and was mistaken here for a
    // convergence guarantee: see the module doc's zero-flux section for the
    // geometry that made a scheduled four cycles wrong by 53 code values.
    // The residual `vcycle` hands back is its own — measured after the
    // pre-smoothing of the cycle that returns it, so it describes the state
    // one post-smoothing STALE and the test is conservative by one cycle.
    let tolerance = RESIDUAL_TOL * boundary_scale(fine);
    for cycle in 0..MAX_V_CYCLES {
        control.check()?;
        let residual = vcycle(&levels, 0, u, None, control)?;
        if cycle + 1 >= V_CYCLES && residual <= tolerance {
            break;
        }
    }
    if precision {
        precision_refine(&levels, u, control)?;
    }
    Ok(fine.unknowns)
}

/// Absolute residual in stored u16 code units, distinct from a solution-error
/// bound. The 1/16-code gate stays above f32 cancellation noise at full range.
/// Independent f64 solves qualify solution accuracy over the tested geometries.
/// Work is capped at 32 additional cycles; failure publishes no pixels.
fn precision_refine(
    levels: &[Level],
    u: &mut [f32],
    control: JobContext<'_>,
) -> Result<(), String> {
    let fine = &levels[0];
    let mut r = vec![0.0; fine.w * fine.h];
    for cycle in 0..=32 {
        residual(fine, u, None, &mut r, control)?;
        let mut worst = 0.0f32;
        for (i, value) in r.iter().enumerate() {
            control.every(i)?;
            if !value.is_finite() {
                return Err("high-depth healing produced a nonfinite residual".into());
            }
            worst = worst.max(value.abs());
        }
        if worst <= 1.0 / 16.0 {
            return Ok(());
        }
        if cycle < 32 {
            vcycle(levels, 0, u, None, control)?;
        }
    }
    Err(
        "high-depth healing did not reach its residual gate within the work limit; heal a smaller area or fewer separate parts"
            .into(),
    )
}

/// Conservative bound covering the legacy initial solve, 32 extra cycles,
/// and residual scans, including the single-level forty-sweep schedule.
pub fn precision_sweep_budget(pixels: usize) -> u64 {
    sweep_budget(pixels).saturating_mul(64)
}

/// `max |b|` over the level's Dirichlet boundary — the magnitude the whole
/// solution is bounded by (the maximum principle), and so the scale
/// [`RESIDUAL_TOL`] is relative to. Floored at 1 code value so a region
/// whose mismatch is everywhere tiny cannot ask for an unreachable
/// tolerance.
fn boundary_scale(level: &Level) -> f32 {
    let mut scale = 1.0f32;
    for (i, kind) in level.kind.iter().enumerate() {
        if *kind == Kind::Boundary {
            scale = scale.max(level.b[i].abs());
        }
    }
    scale
}

/// The WORST-CASE pixel-update budget for a finest level with `unknowns`
/// unknowns — the schedule at its ceiling, which is what a cost bound has to
/// quote.
///
/// The hierarchy's levels shrink geometrically, so every fine sweep costs
/// `4/3` fine-level equivalents once its coarser echoes are counted: the
/// cascade contributes [`CASCADE_SWEEPS`] and each V-cycle
/// `NU_PRE + NU_POST` plus the correction's own two passes over the
/// unknowns, and the coarsest grid adds at most `COARSEST_SIDE²` cells per
/// visit. At [`MAX_V_CYCLES`] that is `106 · unknowns + 33 280`; the
/// scheduled [`V_CYCLES`] alone are 42 an unknown, and every geometry
/// measured lands between the two.
///
/// The point of this function is the SHAPE, not the constant: the budget is
/// a constant times the unknown count and never a function of the region's
/// diameter. That is what makes a residual-driven stopping rule affordable —
/// it may spend up to the ceiling, and the ceiling is still linear.
pub fn sweep_budget(unknowns: usize) -> u64 {
    // The correction step reads the prolongated field once for its energy
    // and writes it once into the solution: two passes over the unknowns,
    // costed here as two sweeps.
    let per_cycle = NU_PRE + NU_POST + 2;
    let per_unknown = u64::from(CASCADE_SWEEPS + MAX_V_CYCLES * per_cycle) * 4 / 3;
    let coarsest = u64::from(COARSE_SWEEPS)
        * (COARSEST_SIDE * COARSEST_SIDE) as u64
        * u64::from(MAX_V_CYCLES + 1);
    unknowns as u64 * per_unknown + coarsest
}

/// The finest level, straight from the caller's coverage and usability
/// planes (the [`Region`] rule).
fn classify(
    region: &Region,
    b: &[f32],
    max_diameter: usize,
    control: JobContext<'_>,
) -> Result<Level, String> {
    control.check()?;
    let (w, h) = (region.w, region.h);
    let mut kind = vec![Kind::Skip; w * h];
    for y in 0..h {
        control.check()?;
        for x in 0..w {
            let i = y * w + x;
            if !(region.covered[i] && region.usable[i]) {
                continue;
            }
            let mut divisor = 0u32;
            let mut dirichlet = false;
            for (inside, q) in neighbors(i, x, y, w, h) {
                // Off-window and unusable neighbours are both skipped: they
                // contribute nothing and reduce the divisor.
                if !inside || !region.usable[q] {
                    continue;
                }
                divisor += 1;
                if !region.covered[q] {
                    dirichlet = true;
                }
            }
            kind[i] = if divisor == 0 {
                Kind::Skip // inert: no neighbourhood to match, u stays 0
            } else if dirichlet {
                Kind::Boundary
            } else {
                Kind::Unknown
            };
        }
    }
    finish(w, h, kind, b[..w * h].to_vec(), max_diameter, control)
}

/// Halves a level by coarsening its CLASSIFICATION (see the module doc): any
/// fine boundary child makes a coarse boundary cell carrying the mean of
/// those children's `b`, so the Dirichlet ring survives coarsening at the
/// right place; otherwise two unknown children make a coarse unknown, and
/// everything else — including a whole gauge component, which is already
/// solved and touches no unknown — drops out.
fn restrict(fine: &Level, max_diameter: usize, control: JobContext<'_>) -> Result<Level, String> {
    control.check()?;
    let (cw, ch) = (fine.w.div_ceil(2), fine.h.div_ceil(2));
    let mut kind = vec![Kind::Skip; cw * ch];
    let mut b = vec![0f32; cw * ch];
    for cy in 0..ch {
        control.check()?;
        for cx in 0..cw {
            let (mut boundary, mut unknown) = (0u32, 0u32);
            let (mut boundary_sum, mut unknown_sum) = (0f32, 0f32);
            for dy in 0..2 {
                for dx in 0..2 {
                    let (fx, fy) = (cx * 2 + dx, cy * 2 + dy);
                    if fx >= fine.w || fy >= fine.h {
                        continue;
                    }
                    let j = fy * fine.w + fx;
                    match fine.kind[j] {
                        Kind::Boundary => {
                            boundary += 1;
                            boundary_sum += fine.b[j];
                        }
                        Kind::Unknown => {
                            unknown += 1;
                            unknown_sum += fine.b[j];
                        }
                        Kind::Skip | Kind::Gauge => {}
                    }
                }
            }
            let i = cy * cw + cx;
            if boundary > 0 {
                kind[i] = Kind::Boundary;
                b[i] = boundary_sum / boundary as f32;
            } else if unknown >= 2 {
                kind[i] = Kind::Unknown;
                b[i] = unknown_sum / unknown as f32;
            }
        }
    }
    finish(cw, ch, kind, b, max_diameter, control)
}

/// Completes a level from its kind plane: the stencil masks, the red and
/// black unknown lists, the pure-Neumann gauge and ω.
fn finish(
    w: usize,
    h: usize,
    mut kind: Vec<Kind>,
    b: Vec<f32>,
    max_diameter: usize,
    control: JobContext<'_>,
) -> Result<Level, String> {
    control.check()?;
    let mut masks = vec![0u8; w * h];
    let (mut area, mut perimeter) = (0usize, 0usize);
    for y in 0..h {
        control.check()?;
        for x in 0..w {
            let i = y * w + x;
            if kind[i] == Kind::Skip {
                continue;
            }
            area += 1;
            if kind[i] == Kind::Boundary {
                perimeter += 1;
            }
            let mut mask = 0u8;
            for (bit, (inside, q)) in neighbors(i, x, y, w, h).into_iter().enumerate() {
                if inside && kind[q] != Kind::Skip {
                    mask |= 1 << bit;
                }
            }
            masks[i] = mask;
        }
    }
    let gauge = gauge_components(&mut kind, &masks, &b, w, h, control)?;
    let (mut red, mut black) = (Vec::new(), Vec::new());
    for y in 0..h {
        control.check()?;
        for x in 0..w {
            let i = y * w + x;
            if kind[i] != Kind::Unknown || masks[i] == 0 {
                continue;
            }
            let packed = (i as u32) << 4 | u32::from(masks[i]);
            if (x + y) % 2 == 0 {
                red.push(packed);
            } else {
                black.push(packed);
            }
        }
    }
    let unknowns = red.len() + black.len() + gauge.len();
    Ok(Level {
        w,
        h,
        kind,
        b,
        red,
        black,
        gauge,
        omega: omega_for(area, perimeter, max_diameter),
        unknowns,
    })
}

/// The four 4-neighbours of `i` as `(inside the window, index)`, in the
/// order the stencil mask's bits run: left, right, up, down. An
/// out-of-window neighbour's index is meaningless and must not be used —
/// every caller tests the flag first.
fn neighbors(i: usize, x: usize, y: usize, w: usize, h: usize) -> [(bool, usize); 4] {
    [
        (x > 0, i.wrapping_sub(1)),
        (x + 1 < w, i + 1),
        (y > 0, i.wrapping_sub(w)),
        (y + 1 < h, i + w),
    ]
}

/// Young's optimal ω for a square of side `4A/P` (the hydraulic diameter,
/// clamped to `[2, max_diameter]`), itself clamped to [`OMEGA_RANGE`].
fn omega_for(area: usize, perimeter: usize, max_diameter: usize) -> f32 {
    let ceiling = max_diameter.max(2);
    let diameter = (4 * area)
        .checked_div(perimeter)
        .map_or(ceiling, |d| d.clamp(2, ceiling));
    let rho = (std::f32::consts::PI / (diameter as f32 + 1.0)).cos();
    let omega = 2.0 / (1.0 + (1.0 - rho * rho).max(0.0).sqrt());
    omega.clamp(OMEGA_RANGE.0, OMEGA_RANGE.1)
}

/// Finds the connected components of the solve domain (walking stencil
/// neighbours) and, for every component with no Dirichlet boundary, returns
/// `mean(b)` over it for each of its pixels — retagging them [`Kind::Gauge`]
/// so no sweep touches them again. The BFS mirrors
/// `doc_select::grow_region`, the master copy of this walk; it differs only
/// in its predicate (stencil adjacency instead of colour similarity).
fn gauge_components(
    kind: &mut [Kind],
    masks: &[u8],
    b: &[f32],
    w: usize,
    h: usize,
    control: JobContext<'_>,
) -> Result<Vec<(u32, f32)>, String> {
    control.check()?;
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let mut component: Vec<u32> = Vec::new();
    let mut queue: VecDeque<u32> = VecDeque::new();
    for start in 0..w * h {
        control.every(start)?;
        if seen[start] || !matches!(kind[start], Kind::Boundary | Kind::Unknown) {
            continue;
        }
        seen[start] = true;
        queue.push_back(start as u32);
        component.clear();
        let mut has_boundary = false;
        let mut sum = 0f64;
        while let Some(i) = queue.pop_front() {
            control.every(component.len())?;
            let i = i as usize;
            component.push(i as u32);
            has_boundary |= kind[i] == Kind::Boundary;
            sum += f64::from(b[i]);
            let mask = masks[i];
            for (bit, (_, q)) in neighbors(i, i % w, i / w, w, h).into_iter().enumerate() {
                if mask & (1 << bit) != 0 && !seen[q] {
                    seen[q] = true;
                    queue.push_back(q as u32);
                }
            }
        }
        if has_boundary {
            continue;
        }
        let mean = (sum / component.len() as f64) as f32;
        for &i in &component {
            kind[i as usize] = Kind::Gauge;
            out.push((i, mean));
        }
    }
    Ok(out)
}

/// Writes the fixed values: `b` at every Dirichlet boundary pixel and the
/// constant gauge over every boundary-free component.
fn seed(level: &Level, u: &mut [f32], control: JobContext<'_>) -> Result<(), String> {
    control.check()?;
    for (i, k) in level.kind.iter().enumerate() {
        if *k == Kind::Boundary {
            u[i] = level.b[i];
        }
    }
    for &(i, value) in &level.gauge {
        u[i as usize] = value;
    }
    Ok(())
}

/// `sweeps` red-black sweeps of `u_p ← u_p + ω·((Σ u_q + rhs_p)/d_p − u_p)`.
/// Each colour reads only the other, so the result is independent of the
/// order within a colour — bit-identical under any scheduling. `rhs` is the
/// coarse error equation's right-hand side, `None` at the finest level
/// (where the membrane's own right-hand side is zero).
fn smooth(
    level: &Level,
    sweeps: u32,
    omega: f32,
    u: &mut [f32],
    rhs: Option<&[f32]>,
    control: JobContext<'_>,
) -> Result<(), String> {
    control.check()?;
    // Reciprocals of the only divisors a stencil mask can produce.
    let inv = [0.0f32, 1.0, 0.5, 1.0 / 3.0, 0.25];
    let w = level.w;
    for _ in 0..sweeps {
        control.check()?;
        for list in [&level.red, &level.black] {
            for (checkpoint_index, packed) in list.iter().enumerate() {
                control.every(checkpoint_index)?;
                let i = (packed >> 4) as usize;
                let mask = packed & 15;
                let mut sum = rhs.map_or(0.0, |r| r[i]);
                if mask & 1 != 0 {
                    sum += u[i - 1];
                }
                if mask & 2 != 0 {
                    sum += u[i + 1];
                }
                if mask & 4 != 0 {
                    sum += u[i - w];
                }
                if mask & 8 != 0 {
                    sum += u[i + w];
                }
                let average = sum * inv[mask.count_ones() as usize];
                u[i] += omega * (average - u[i]);
            }
        }
    }
    Ok(())
}

/// `r = rhs − (d·u − Σ u_q)` at the unknowns, zero everywhere else.
fn residual(
    level: &Level,
    u: &[f32],
    rhs: Option<&[f32]>,
    out: &mut [f32],
    control: JobContext<'_>,
) -> Result<(), String> {
    control.check()?;
    out.iter_mut().for_each(|v| *v = 0.0);
    let w = level.w;
    for list in [&level.red, &level.black] {
        for (checkpoint_index, packed) in list.iter().enumerate() {
            control.every(checkpoint_index)?;
            let i = (packed >> 4) as usize;
            let mask = packed & 15;
            let mut sum = rhs.map_or(0.0, |r| r[i]);
            if mask & 1 != 0 {
                sum += u[i - 1];
            }
            if mask & 2 != 0 {
                sum += u[i + 1];
            }
            if mask & 4 != 0 {
                sum += u[i - w];
            }
            if mask & 8 != 0 {
                sum += u[i + w];
            }
            out[i] = sum - mask.count_ones() as f32 * u[i];
        }
    }
    Ok(())
}

/// The coarse grid's right-hand side: [`COARSE_RHS_SCALE`] times the mean of
/// the fine residual over each coarse cell's children.
fn restrict_residual(
    fine: &Level,
    r: &[f32],
    coarse: &Level,
    control: JobContext<'_>,
) -> Result<Vec<f32>, String> {
    control.check()?;
    let mut out = vec![0f32; coarse.w * coarse.h];
    for cy in 0..coarse.h {
        control.check()?;
        for cx in 0..coarse.w {
            let i = cy * coarse.w + cx;
            if coarse.kind[i] != Kind::Unknown {
                continue;
            }
            let (mut count, mut sum) = (0u32, 0f32);
            for dy in 0..2 {
                for dx in 0..2 {
                    let (fx, fy) = (cx * 2 + dx, cy * 2 + dy);
                    if fx >= fine.w || fy >= fine.h {
                        continue;
                    }
                    sum += r[fy * fine.w + fx];
                    count += 1;
                }
            }
            if count > 0 {
                out[i] = COARSE_RHS_SCALE * sum / count as f32;
            }
        }
    }
    Ok(out)
}

/// Bilinearly interpolates a coarse field into the fine level's unknowns
/// (only — boundary and gauge pixels are fixed and must not be disturbed).
/// The one caller that does not replace what it finds is the V-cycle's
/// correction, which needs the interpolated field itself and so walks
/// [`sample_coarse`] on its own.
fn prolongate(
    coarse: &Level,
    coarse_u: &[f32],
    fine: &Level,
    u: &mut [f32],
    control: JobContext<'_>,
) -> Result<(), String> {
    control.check()?;
    for y in 0..fine.h {
        control.check()?;
        for x in 0..fine.w {
            let i = y * fine.w + x;
            if fine.kind[i] != Kind::Unknown {
                continue;
            }
            u[i] = sample_coarse(coarse, coarse_u, x, y);
        }
    }
    Ok(())
}

/// The bilinear sample of `coarse_u` under fine pixel `(x, y)` — the ONE
/// interpolation the cascade and the V-cycle's correction share. Cell
/// centres map as `xc = x/2 − 1/4`; samples that fall outside the coarse
/// solve domain are dropped and the weights renormalized, so a fine unknown
/// near the region's edge is not dragged toward the zero sitting outside it.
/// With no usable sample at all the answer is 0, which leaves the caller's
/// field as it was.
fn sample_coarse(coarse: &Level, coarse_u: &[f32], x: usize, y: usize) -> f32 {
    let xc = x as f32 * 0.5 - 0.25;
    let yc = y as f32 * 0.5 - 0.25;
    let x0 = xc.floor();
    let y0 = yc.floor();
    let (fx, fy) = (xc - x0, yc - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let (mut acc, mut weight) = (0f32, 0f32);
    for (dx, dy, wx, wy) in [
        (0i64, 0i64, 1.0 - fx, 1.0 - fy),
        (1, 0, fx, 1.0 - fy),
        (0, 1, 1.0 - fx, fy),
        (1, 1, fx, fy),
    ] {
        let (sx, sy) = (x0 + dx, y0 + dy);
        if sx < 0 || sy < 0 || sx >= coarse.w as i64 || sy >= coarse.h as i64 {
            continue;
        }
        let j = sy as usize * coarse.w + sx as usize;
        if coarse.kind[j] == Kind::Skip {
            continue;
        }
        let k = wx * wy;
        acc += k * coarse_u[j];
        weight += k;
    }
    if weight > 0.0 {
        acc / weight
    } else {
        0.0
    }
}

/// One V-cycle: pre-smooth, restrict the residual, solve the coarse error
/// equation (recursively, with zero as its Dirichlet data — the error is 0
/// wherever the value is fixed), add the interpolated correction back at the
/// step length that minimizes the error's energy, and post-smooth.
///
/// Returns `max |r|` over this level's unknowns, measured between the pre-
/// smoothing and the correction. At the finest level that is the number the
/// stopping rule reads.
fn vcycle(
    levels: &[Level],
    level: usize,
    u: &mut [f32],
    rhs: Option<&[f32]>,
    control: JobContext<'_>,
) -> Result<f32, String> {
    control.check()?;
    let fine = &levels[level];
    if level + 1 >= levels.len() || fine.unknowns == 0 {
        smooth(fine, COARSE_SWEEPS, fine.omega, u, rhs, control)?;
        return Ok(0.0);
    }
    smooth(fine, NU_PRE, 1.0, u, rhs, control)?;
    let mut r = vec![0f32; fine.w * fine.h];
    residual(fine, u, rhs, &mut r, control)?;
    let worst = r.iter().fold(0f32, |m, v| m.max(v.abs()));
    let coarse = &levels[level + 1];
    let coarse_rhs = restrict_residual(fine, &r, coarse, control)?;
    let mut error = vec![0f32; coarse.w * coarse.h];
    vcycle(levels, level + 1, &mut error, Some(&coarse_rhs), control)?;
    correct(fine, coarse, &error, &mut r, u, control)?;
    smooth(fine, NU_POST, 1.0, u, rhs, control)?;
    Ok(worst)
}

/// Adds the coarse level's correction to `u` at the step length that
/// minimizes the remaining error's energy: `α = ⟨e, r⟩ / ⟨e, Ae⟩`, the
/// stationary point of `‖e_err − α·e‖²_A`.
///
/// **This is what keeps the cycle from diverging**, and it replaces a
/// tuning constant with a measurement. [`COARSE_RHS_SCALE`] is the right
/// factor for a smooth residual in the interior; it is not the right factor
/// for the near-null-space direction of a coarse grid whose boundary is
/// mostly zero-flux, where `A⁻¹` is enormous and a 4x-overdriven right-hand
/// side produced a correction bigger than the error it was meant to remove.
/// Measured on a 161 px window healed over a 40 px frame flush with all four
/// edges, the residual GREW by 2.2x a cycle and four cycles landed 53 code
/// values from the exact discrete solution. With α the same geometry lands
/// at 0.24, and — the property that matters — no geometry can diverge at
/// all: A is symmetric positive definite over the unknowns, so the energy
/// cannot increase along the minimizing step whatever the coarse grid says.
///
/// `r` arrives holding the residual and LEAVES holding the correction: it
/// has done its job by then, and a second window-sized buffer per level is
/// exactly what [`doctored_core::doc_heal::MAX_SOLVE_WINDOW_PIXELS`] is a bound on.
fn correct(
    fine: &Level,
    coarse: &Level,
    error: &[f32],
    r: &mut [f32],
    u: &mut [f32],
    control: JobContext<'_>,
) -> Result<(), String> {
    control.check()?;
    let w = fine.w;
    // Pass one: interpolate the correction over `r`, accumulating ⟨e, r⟩
    // before each residual is overwritten.
    let mut numerator = 0f64;
    for list in [&fine.red, &fine.black] {
        for (checkpoint_index, packed) in list.iter().enumerate() {
            control.every(checkpoint_index)?;
            let i = (packed >> 4) as usize;
            let e = sample_coarse(coarse, error, i % w, i / w);
            numerator += f64::from(e) * f64::from(r[i]);
            r[i] = e;
        }
    }
    // Pass two: ⟨e, Ae⟩, with `r` now the correction and zero everywhere it
    // is not an unknown — so the stencil sum is the operator restricted to
    // the unknowns, which is the positive definite block.
    let mut denominator = 0f64;
    for list in [&fine.red, &fine.black] {
        for (checkpoint_index, packed) in list.iter().enumerate() {
            control.every(checkpoint_index)?;
            let i = (packed >> 4) as usize;
            let mask = packed & 15;
            let mut sum = 0f32;
            if mask & 1 != 0 {
                sum += r[i - 1];
            }
            if mask & 2 != 0 {
                sum += r[i + 1];
            }
            if mask & 4 != 0 {
                sum += r[i - w];
            }
            if mask & 8 != 0 {
                sum += r[i + w];
            }
            let ae = mask.count_ones() as f32 * r[i] - sum;
            denominator += f64::from(r[i]) * f64::from(ae);
        }
    }
    // A zero denominator means the correction is identically zero (or has
    // underflowed): there is no step to take, and dividing would invent one.
    // A NaN falls through to the finite test on `alpha` below.
    if denominator < f64::MIN_POSITIVE {
        return Ok(());
    }
    let alpha = (numerator / denominator) as f32;
    if !alpha.is_finite() {
        return Ok(());
    }
    for list in [&fine.red, &fine.black] {
        for (checkpoint_index, packed) in list.iter().enumerate() {
            control.every(checkpoint_index)?;
            let i = (packed >> 4) as usize;
            u[i] += alpha * r[i];
        }
    }
    Ok(())
}
