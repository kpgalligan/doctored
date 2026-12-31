//! `core/src/png_rows8.rs` as it was before Blood took the filters (`blood/png_rows8.blood`): the parity tests' oracle.

/// png's row filters, by their filter-type byte.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RowFilter {
    Sub = 1,
    Up = 2,
    Avg = 3,
    Paeth = 4,
}

/// png 0.18.1's `adaptive_filter` with its `sum_buffer` cost (module doc):
/// leaves the chosen filter's output in `output` and answers its byte.
pub fn adaptive_filter(bpp: usize, previous: &[u8], current: &[u8], output: &mut [u8]) -> u8 {
    let mut min_cost = u64::MAX;
    let mut choice = RowFilter::Up;
    for filter in [
        RowFilter::Up,
        RowFilter::Sub,
        RowFilter::Avg,
        RowFilter::Paeth,
    ] {
        filter_row(filter, bpp, previous, current, output);
        let cost = output
            .iter()
            .map(|&b| u64::from((b as i8).unsigned_abs()))
            .sum::<u64>();
        if cost <= min_cost {
            min_cost = cost;
            choice = filter;
            if cost == 0 {
                return choice as u8;
            }
        }
    }
    if choice != RowFilter::Paeth {
        filter_row(choice, bpp, previous, current, output);
    }
    choice as u8
}

/// png 0.18.1's `filter_internal` for one filter: `output[i]` is
/// `current[i]` less the filter's prediction, wrapping. Where a prediction
/// reads `current[i - bpp]` or `previous[i - bpp]`, the whole slice is zipped
/// against the `[bpp..]` ones; the first `bpp` bytes predict from zero.
fn filter_row(filter: RowFilter, bpp: usize, previous: &[u8], current: &[u8], output: &mut [u8]) {
    match filter {
        RowFilter::Up => {
            for ((o, &x), &b) in output.iter_mut().zip(current).zip(previous) {
                *o = x.wrapping_sub(b);
            }
        }
        RowFilter::Sub => {
            let (head, tail) = output.split_at_mut(bpp);
            head.copy_from_slice(&current[..bpp]);
            for ((o, &x), &a) in tail.iter_mut().zip(&current[bpp..]).zip(current) {
                *o = x.wrapping_sub(a);
            }
        }
        RowFilter::Avg => {
            let (head, tail) = output.split_at_mut(bpp);
            for ((o, &x), &b) in head.iter_mut().zip(current).zip(previous) {
                *o = x.wrapping_sub(b / 2);
            }
            let rest = tail
                .iter_mut()
                .zip(&current[bpp..])
                .zip(current)
                .zip(&previous[bpp..]);
            for (((o, &x), &a), &b) in rest {
                // The bitwise average png uses: ⌊(a + b) / 2⌋ without widening.
                *o = x.wrapping_sub((a & b) + ((a ^ b) >> 1));
            }
        }
        RowFilter::Paeth => {
            let (head, tail) = output.split_at_mut(bpp);
            for ((o, &x), &b) in head.iter_mut().zip(current).zip(previous) {
                *o = x.wrapping_sub(paeth(0, b, 0));
            }
            let rest = tail
                .iter_mut()
                .zip(&current[bpp..])
                .zip(current)
                .zip(&previous[bpp..])
                .zip(previous);
            for ((((o, &x), &a), &b), &c) in rest {
                *o = x.wrapping_sub(paeth(a, b, c));
            }
        }
    }
}

/// png 0.18.1's `filter_paeth_fpnge`: the PNG Paeth predictor on unsigned
/// bytes (`pc` is only exact when `c` lies between `a` and `b`; otherwise it
/// exceeds both `pa` and `pb`, so 255 decides the same).
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let pa = b.max(c) - c.min(b);
    let pb = a.max(c) - c.min(a);
    let pc = if (a < c) == (c < b) {
        pa.max(pb) - pa.min(pb)
    } else {
        255
    };
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}
