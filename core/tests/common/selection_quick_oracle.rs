//! The hole fill `blood/selection_quick.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::JobContext;

pub trait SelectionSample: Copy {
    fn code(self) -> f32;
}
impl SelectionSample for u8 {
    fn code(self) -> f32 {
        f32::from(self)
    }
}
impl SelectionSample for u16 {
    fn code(self) -> f32 {
        f32::from(self)
    }
}

pub fn fill_holes<T: SelectionSample>(
    out: &mut [T],
    (w, h): (usize, usize),
    alpha_at: &impl Fn(usize) -> T,
    cap: usize,
    list: &mut Vec<(u32, u32)>,
    job: JobContext<'_>,
) -> Result<(), String> {
    let n = w * h;
    let mut visited = vec![0_u8; n.div_ceil(8)];
    let open = |out: &[T], i: usize| out[i].code() == 0. && alpha_at(i).code() > 0.;
    for start in 0..n {
        job.every(start)?;
        if visited[start / 8] & (1 << (start % 8)) != 0 || !open(out, start) {
            continue;
        }
        list.clear();
        list.push((start as u32, 0));
        visited[start / 8] |= 1 << (start % 8);
        let mut hole = true;
        let mut head = 0;
        while head < list.len() {
            job.every(head)?;
            let index = list[head].0 as usize;
            head += 1;
            let (x, y) = (index % w, index / w);
            if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                hole = false;
            }
            for (nx, ny) in [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ] {
                if nx >= w || ny >= h {
                    continue;
                }
                let next = ny * w + nx;
                if out[next].code() != 0. {
                    continue;
                }
                if alpha_at(next).code() == 0. {
                    // A transparent neighbour: an island, not a hole.
                    hole = false;
                    continue;
                }
                if visited[next / 8] & (1 << (next % 8)) == 0 {
                    visited[next / 8] |= 1 << (next % 8);
                    list.push((next as u32, 0));
                }
            }
        }
        if hole && list.len() <= cap {
            for &(index, _) in list.iter() {
                out[index as usize] = alpha_at(index as usize);
            }
        }
    }
    list.clear();
    Ok(())
}
