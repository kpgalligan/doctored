//! What the tests of a Blood kernel over a whole plane share (`blood_{sampling,gaussian,spatial}.rs`): the
//! planes, their bits, and one run of the live side against its oracle under the same job.

use std::fmt::Debug;

use doctored_core::job_control::DrJobControl;

use crate::job_oracle::{controlled, same_job, Job, JobContext};
use crate::random_bits::{bit, bit64, Random};

/// Runs both sides to the end, then again stopped at a checkpoint of the oracle's: the values, the
/// refusals, the checkpoints and the reports are the same each time. Answers the whole run's value.
pub fn same_run<T: PartialEq + Debug + Send>(
    random: &mut Random,
    case: &str,
    live: impl Fn(&DrJobControl) -> Result<T, String> + Sync,
    want: impl Fn(JobContext) -> Result<T, String>,
) -> Option<T> {
    let job = Job::default();
    let whole = want(JobContext::new(&job));
    let (got, control) = controlled(0, &live);
    assert!(got == whole, "{case}: {}", difference(&got, &whole));
    same_job(&control, &job, case);
    let polls = job.seen.get();
    if polls > 0 {
        for at in [1 + random.below(polls as usize) as u64, polls] {
            let stopped = Job::refusing(at);
            let expected = want(JobContext::new(&stopped));
            let (got, control) = controlled(at, &live);
            let case = format!("{case}, stopped at {at} of {polls}");
            assert!(got == expected, "{case}: {}", difference(&got, &expected));
            same_job(&control, &stopped, &case);
        }
    }
    whole.ok()
}

/// The first place two answers part, short enough to read.
fn difference<T: Debug>(got: &T, want: &T) -> String {
    let (got, want) = (format!("{got:?}"), format!("{want:?}"));
    let same = got.bytes().zip(want.bytes()).take_while(|(a, b)| a == b);
    let from = same.count().saturating_sub(60);
    let near = |text: &str| text.chars().skip(from).take(160).collect::<String>();
    format!("at {from}: {} for {}", near(&got), near(&want))
}

pub fn plane_bits<const C: usize>(plane: Vec<[f32; C]>) -> Vec<[u32; C]> {
    plane.into_iter().map(|p| p.map(bit)).collect()
}

pub fn wide_bits(values: Vec<f64>) -> Vec<u64> {
    values.into_iter().map(bit64).collect()
}

/// A size of up to `most` each way, long and thin ones among them.
pub fn size(random: &mut Random, most: usize) -> (u32, u32) {
    let mut side = || match random.below(6) {
        0 => 1 + random.below(3),
        _ => 1 + random.below(most),
    } as u32;
    (side(), side())
}

/// A plane of straight or premultiplied samples: 8- or 16-bit codes with clear stretches, any unit
/// value, a float layer's light, or with NaNs, infinities and both zeros in it. Or an opaque ramp
/// through 0 at one pixel: a mean symmetric about that pixel leaves nothing there but what binary64
/// rounded, which an f32 then shows whole.
pub fn plane(random: &mut Random, size: (u32, u32)) -> Vec<[f32; 4]> {
    let kind = random.below(7);
    if kind == 6 {
        let zero = random.below(size.0 as usize * size.1 as usize) as i64;
        let (zero_x, zero_y) = (zero % i64::from(size.0), zero / i64::from(size.0));
        let slopes: [[f32; 2]; 3] =
            std::array::from_fn(|_| std::array::from_fn(|_| random.below(9) as f32 - 4.0));
        let at = |x: i64, y: i64| {
            let (x, y) = ((x - zero_x) as f32, (y - zero_y) as f32);
            let [r, g, b] = slopes.map(|[across, down]| across * x + down * y);
            [r, g, b, 1.0]
        };
        let rows = 0..i64::from(size.1);
        return rows
            .flat_map(|y| (0..i64::from(size.0)).map(move |x| (x, y)))
            .map(|(x, y)| at(x, y))
            .collect();
    }
    let sample = |random: &mut Random| -> [f32; 4] {
        let alpha = match random.below(4) {
            0 => 0.0,
            1 => 1.0,
            _ => random.unit(),
        };
        let mut p: [f32; 4] = std::array::from_fn(|_| match kind {
            0 | 1 => random.below(256) as f32 / 255.0,
            2 => random.below(65536) as f32 / 65535.0,
            3 => random.unit(),
            4 => (random.unit() * 2.0 - 0.2) * 5000.0,
            _ => match random.below(40) {
                0 => random.component(),
                _ => random.unit(),
            },
        });
        if random.below(8) > 0 {
            p[3] = alpha;
        }
        p
    };
    (0..size.0 as usize * size.1 as usize)
        .map(|_| sample(random))
        .collect()
}

/// A float layer's visible range, or `None` for 8 and 16 bits.
pub fn visible(random: &mut Random) -> Option<([f32; 3], [f32; 3])> {
    if random.below(2) == 0 {
        return None;
    }
    let mut pair = || {
        let (a, b) = (random.unit() * 9.0 - 1.0, random.unit() * 5000.0 - 1.0);
        (a.min(b), a.max(b))
    };
    let pairs = [pair(), pair(), pair()];
    Some((pairs.map(|p| p.0), pairs.map(|p| p.1)))
}
