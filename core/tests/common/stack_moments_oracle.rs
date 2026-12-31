//! The Rust kernel `blood/stack_moments.blood` replaced, kept as its oracle: the core's own code as it stood.

use doctored_core::stack_stat::StackMode;

pub fn integer_statistic(
    mode: StackMode,
    members: &mut Vec<[u64; 4]>,
    order: &mut Vec<u64>,
    full: u64,
) -> [u64; 4] {
    if members.is_empty() {
        return [0; 4];
    }
    let alpha = members.iter().map(|m| m[3]).max().unwrap_or(0);
    let mut out = [0, 0, 0, alpha];
    if mode == StackMode::Mean {
        let den: u64 = members.iter().map(|m| m[3]).sum();
        for (c, slot) in out.iter_mut().take(3).enumerate() {
            let num: u64 = members.iter().map(|m| m[3] * m[c]).sum();
            *slot = (2 * num + den) / (2 * den);
        }
        return out;
    }
    if members.iter().any(|m| 2 * m[3] >= full) {
        members.retain(|m| 2 * m[3] >= full);
    }
    let n = members.len();
    for (c, slot) in out.iter_mut().take(3).enumerate() {
        order.clear();
        order.extend(members.iter().map(|m| m[c]));
        let low = order.iter().copied().min().unwrap_or(0);
        let high = order.iter().copied().max().unwrap_or(0);
        *slot = match mode {
            StackMode::Mean => unreachable!("answered above"),
            StackMode::Median => {
                order.sort_unstable();
                if n % 2 == 1 {
                    order[n / 2]
                } else {
                    (order[n / 2 - 1] + order[n / 2]).div_ceil(2)
                }
            }
            StackMode::Minimum => low,
            StackMode::Maximum => high,
            StackMode::Range => high - low,
            StackMode::StandardDeviation => {
                // σ = √(n·Σv² − (Σv)²) / n: the radicand is an exact integer,
                // so the only rounding is the square root's and the final one.
                let sigma = (radicand(order) as f64).sqrt() / n as f64;
                (sigma + 0.5).floor() as u64
            }
            StackMode::Summation => order.iter().sum::<u64>().min(full),
            StackMode::Variance => {
                // m₂ / F = (n·Σv² − (Σv)²) / (n²·F), half up through the
                // quotient: exact, with no f64 step.
                let den = n as u128 * n as u128 * u128::from(full);
                let quotient = (2 * radicand(order) + den) / (2 * den);
                (quotient as u64).min(full)
            }
            StackMode::Skewness | StackMode::Kurtosis => {
                let values = order.iter().map(|&v| v as f64);
                let fraction = shape_fraction(mode, n, low == high, values);
                code(full as f64 * fraction, full)
            }
            StackMode::Entropy => {
                // The bin of a code: ⌊v·256/(F + 1)⌋, the code at 8 bits.
                for v in order.iter_mut() {
                    *v = *v * 256 / (full + 1);
                }
                order.sort_unstable();
                code(full as f64 * entropy_fraction(order), full)
            }
            StackMode::Majority => {
                order.sort_unstable();
                let (lo, hi) = majority(order);
                (lo + hi).div_ceil(2)
            }
        };
    }
    out
}

pub fn real_statistic(
    mode: StackMode,
    members: &mut Vec<[f64; 4]>,
    order: &mut Vec<f64>,
) -> [f64; 4] {
    if members.is_empty() {
        return [0.0; 4];
    }
    let alpha = members.iter().map(|m| m[3]).fold(0.0, f64::max);
    let mut out = [0.0, 0.0, 0.0, alpha];
    if mode == StackMode::Mean {
        let den: f64 = members.iter().map(|m| m[3]).sum();
        for (c, slot) in out.iter_mut().take(3).enumerate() {
            let num: f64 = members.iter().map(|m| m[3] * m[c]).sum();
            *slot = num / den;
        }
        return out;
    }
    if members.iter().any(|m| 2.0 * m[3] >= 1.0) {
        members.retain(|m| 2.0 * m[3] >= 1.0);
    }
    let n = members.len();
    for (c, slot) in out.iter_mut().take(3).enumerate() {
        order.clear();
        order.extend(members.iter().map(|m| m[c]));
        let low = order.iter().copied().fold(f64::INFINITY, f64::min);
        let high = order.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        *slot = match mode {
            StackMode::Mean => unreachable!("answered above"),
            StackMode::Median => {
                order.sort_unstable_by(f64::total_cmp);
                if n % 2 == 1 {
                    order[n / 2]
                } else {
                    (order[n / 2 - 1] + order[n / 2]) / 2.0
                }
            }
            StackMode::Minimum => low,
            StackMode::Maximum => high,
            StackMode::Range => high - low,
            StackMode::StandardDeviation => central_moments(order.iter().copied()).0.sqrt(),
            StackMode::Summation => order.iter().sum(),
            // m₂ / F with F = 1.
            StackMode::Variance => central_moments(order.iter().copied()).0,
            StackMode::Skewness | StackMode::Kurtosis => {
                shape_fraction(mode, n, low == high, order.iter().copied())
            }
            StackMode::Entropy => {
                for v in order.iter_mut() {
                    // The clamp is for binning only (module doc).
                    *v = (v.clamp(0.0, 1.0) * 256.0).floor().min(255.0);
                }
                order.sort_unstable_by(f64::total_cmp);
                entropy_fraction(order)
            }
            StackMode::Majority => {
                order.sort_unstable_by(f64::total_cmp);
                let (lo, hi) = majority(order);
                (lo + hi) / 2.0
            }
        };
    }
    out
}

fn radicand(values: &[u64]) -> u128 {
    let sum: u128 = values.iter().map(|&v| u128::from(v)).sum();
    let squares: u128 = values.iter().map(|&v| u128::from(v) * u128::from(v)).sum();
    (values.len() as u128 * squares).saturating_sub(sum * sum)
}

fn code(x: f64, full: u64) -> u64 {
    (x + 0.5).floor().clamp(0.0, full as f64) as u64
}

fn central_moments(values: impl Iterator<Item = f64> + Clone) -> (f64, f64, f64) {
    let (count, sum) = values
        .clone()
        .fold((0usize, 0.0), |(k, s), v| (k + 1, s + v));
    if count == 0 {
        return (0.0, 0.0, 0.0);
    }
    let n = count as f64;
    let mean = sum / n;
    let (m2, m3, m4) = values.fold((0.0, 0.0, 0.0), |(a, b, c), v| {
        let d = v - mean;
        let d2 = d * d;
        (a + d2, b + d2 * d, c + d2 * d2)
    });
    (m2 / n, m3 / n, m4 / n)
}

fn shape_fraction(
    mode: StackMode,
    n: usize,
    flat: bool,
    values: impl Iterator<Item = f64> + Clone,
) -> f64 {
    let skew = mode == StackMode::Skewness;
    let symmetric = if skew { 0.5 } else { 0.0 };
    if n <= 2 || flat {
        return symmetric;
    }
    let (m2, m3, m4) = central_moments(values);
    if m2 <= 0.0 {
        return symmetric;
    }
    let count = n as f64;
    if skew {
        let s = m3 / m2.powf(1.5);
        let s_max = (count - 2.0) / (count - 1.0).sqrt();
        0.5 * (1.0 + s / s_max)
    } else {
        let k = m4 / (m2 * m2);
        let k_max = (count * count - 3.0 * count + 3.0) / (count - 1.0);
        (k - 1.0) / (k_max - 1.0)
    }
}

fn entropy_fraction<T: PartialEq + Copy>(bins: &[T]) -> f64 {
    let n = bins.len();
    if n <= 1 {
        return 0.0;
    }
    let total = n as f64;
    let mut entropy = 0.0;
    for run in bins.chunk_by(|a, b| a == b) {
        let p = run.len() as f64 / total;
        entropy -= p * p.log2();
    }
    entropy / (n.min(256) as f64).log2()
}

fn majority<T: PartialEq + Copy>(sorted: &[T]) -> (T, T) {
    let most = sorted
        .chunk_by(|a, b| a == b)
        .map(<[T]>::len)
        .max()
        .unwrap_or(0);
    let tied = sorted
        .chunk_by(|a, b| a == b)
        .filter(|run| run.len() == most);
    let count = tied.clone().count();
    let mut pick = tied.map(|run| run[0]).skip((count - 1) / 2);
    let lo = pick.next().unwrap_or(sorted[0]);
    let hi = if count % 2 == 1 {
        lo
    } else {
        pick.next().unwrap_or(lo)
    };
    (lo, hi)
}
