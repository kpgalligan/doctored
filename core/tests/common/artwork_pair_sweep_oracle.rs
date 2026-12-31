//! `artwork_pair_sweep` as the core ran it before Blood, for `blood_coverage.rs`.

use crate::artwork_coverage_oracle::{add_break, charge, max_y, min_y, x_at, Edge};
use crate::job_oracle::JobContext;

/// The stage's buffers, reused across clusters and rows: the open partial
/// edges, the full edges (cluster indices, in `min y` order and then sorted),
/// the merge sort's other buffer, and each full edge's `x0` and `x1` by
/// cluster index. Each holds at most one entry per edge of the outline
/// (`MAX_PATH_EDGES`), which `dr_artwork_path_coverage` reserves.
pub struct PairScratch {
    open: Vec<u32>,
    fulls: Vec<u32>,
    merge: Vec<u32>,
    x0: Vec<f64>,
    x1: Vec<f64>,
}

impl PairScratch {
    pub fn new(edges: usize) -> Self {
        Self {
            open: Vec::with_capacity(edges),
            fulls: Vec::with_capacity(edges),
            merge: Vec::with_capacity(edges),
            x0: Vec::with_capacity(edges),
            x1: Vec::with_capacity(edges),
        }
    }
}

/// The pair-test counter: polls every 4096 tests (module doc).
struct Tests<'a> {
    count: usize,
    job: JobContext<'a>,
}

impl Tests<'_> {
    fn next(&mut self) -> Result<(), String> {
        self.count += 1;
        self.job.every(self.count)
    }
}

/// The reference's crossing of `a` and `b` inside the row `[top, bottom)`,
/// pushed when it lies strictly inside the pair's shared span.
fn cross(a: Edge, b: Edge, top: f64, bottom: f64, breaks: &mut Vec<f64>) -> Result<(), String> {
    let low = top.max(a[0][1].min(a[1][1])).max(b[0][1].min(b[1][1]));
    let high = bottom.min(a[0][1].max(a[1][1])).min(b[0][1].max(b[1][1]));
    if high <= low {
        return Ok(());
    }
    let d0 = x_at(a, low) - x_at(b, low);
    let d1 = x_at(a, high) - x_at(b, high);
    if d0 != d1 {
        add_break(breaks, low - d0 * (high - low) / (d1 - d0), low, high)?;
    }
    Ok(())
}

/// Pushes every crossing of two of `edges` (one x-cluster, SORTED BY `min y`,
/// ties in any order) strictly inside the row `[top, top + 1)` into `breaks`,
/// charging `work` (module doc).
pub fn pair_breaks(
    top: f64,
    edges: &[Edge],
    scratch: &mut PairScratch,
    breaks: &mut Vec<f64>,
    work: &mut u64,
    job: JobContext<'_>,
) -> Result<(), String> {
    let bottom = top + 1.0;
    let PairScratch {
        open,
        fulls,
        merge,
        x0,
        x1,
    } = scratch;
    open.clear();
    fulls.clear();
    x0.clear();
    x0.resize(edges.len(), 0.0);
    x1.clear();
    x1.resize(edges.len(), 0.0);
    let mut tests = Tests { count: 0, job };
    for (i, &b) in edges.iter().enumerate() {
        job.every(i)?;
        let full = min_y(&b) <= top && max_y(&b) >= bottom;
        let walked = if full {
            open.len()
        } else {
            open.len() + fulls.len()
        };
        charge(work, 2 * walked as u64 + 1)?;
        let floor = min_y(&b).max(top);
        open.retain(|&a| max_y(&edges[a as usize]).min(bottom) > floor);
        if !full {
            for &a in fulls.iter() {
                tests.next()?;
                cross(edges[a as usize], b, top, bottom, breaks)?;
            }
        }
        for &a in open.iter() {
            tests.next()?;
            cross(edges[a as usize], b, top, bottom, breaks)?;
        }
        if full {
            x0[i] = x_at(b, top);
            x1[i] = x_at(b, bottom);
            fulls.push(i as u32);
        } else {
            open.push(i as u32);
        }
    }
    let sweep = FullSweep { edges, top, x0, x1 };
    sweep.inversions(fulls, merge, breaks, work, &mut tests)
}

/// The inversion sweep's fixed inputs (module doc).
struct FullSweep<'a> {
    edges: &'a [Edge],
    top: f64,
    x0: &'a [f64],
    x1: &'a [f64],
}

impl FullSweep<'_> {
    /// Sorts `fulls` by `(x0, x1)`, then merge-sorts it on `x1` through
    /// `merge`, crossing every strictly inverted pair (module doc).
    fn inversions(
        &self,
        fulls: &mut Vec<u32>,
        merge: &mut Vec<u32>,
        breaks: &mut Vec<f64>,
        work: &mut u64,
        tests: &mut Tests<'_>,
    ) -> Result<(), String> {
        let count = fulls.len();
        if count < 2 {
            return Ok(());
        }
        let (x0, x1) = (self.x0, self.x1);
        let bottom = self.top + 1.0;
        fulls.sort_unstable_by(|&a, &b| {
            x0[a as usize]
                .total_cmp(&x0[b as usize])
                .then(x1[a as usize].total_cmp(&x1[b as usize]))
        });
        merge.clear();
        merge.resize(count, 0);
        let (mut from, mut to) = (fulls, merge);
        let mut run = 1;
        while run < count {
            let mut start = 0;
            while start < count {
                let mid = (start + run).min(count);
                let end = (start + 2 * run).min(count);
                let (mut i, mut j, mut k) = (start, mid, start);
                while i < mid && j < end {
                    let right = from[j];
                    if x1[right as usize] < x1[from[i] as usize] {
                        charge(work, 2 * (mid - i) as u64)?;
                        for &left in &from[i..mid] {
                            tests.next()?;
                            let (a, b) = (self.edges[left as usize], self.edges[right as usize]);
                            cross(a, b, self.top, bottom, breaks)?;
                        }
                        to[k] = right;
                        j += 1;
                    } else {
                        to[k] = from[i];
                        i += 1;
                    }
                    k += 1;
                }
                to[k..k + (mid - i)].copy_from_slice(&from[i..mid]);
                k += mid - i;
                to[k..k + (end - j)].copy_from_slice(&from[j..end]);
                start = end;
            }
            std::mem::swap(&mut from, &mut to);
            run *= 2;
        }
        Ok(())
    }
}
