//! Seeded shapes, outlines and numbers for the path kernels' parity tests (`blood_{coverage,paths,path_trace,outlines}.rs`),
//! and the bits their answers are compared by.

use doctored_core::path_geometry::{Anchor, FillRule, PathShape, Subpath, SubpathOp};

use crate::path_geometry_oracle as oracle;
use crate::random_bits::{bit64, bits64, Random};

/// Numbers where a path kernel branches, rounds or loses a sign, and the ones no path should hold.
pub const EDGES: [f64; 22] = [
    0.0,
    -0.0,
    1.0,
    -1.0,
    0.5,
    0.00005,
    -0.00004,
    1e-7,
    1e-300,
    5e-324,
    -5e-324,
    999_999.999_9,
    1e6,
    -1e6,
    1_000_000.000_05,
    1e9,
    -1.000_000_1e9,
    1e305,
    f64::MAX,
    f64::INFINITY,
    f64::NEG_INFINITY,
    f64::NAN,
];

/// In [0, 1), 53 bits.
pub fn unit(random: &mut Random) -> f64 {
    (random.next() >> 11) as f64 / (1u64 << 53) as f64
}

/// How a run of points is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reach {
    /// About a canvas of `size`, on whole, half or four-decimal places as often as anywhere.
    Canvas,
    /// Far off it, to the coordinate wall.
    Wall,
    /// Any double, the ones that are not numbers among them.
    Any,
}

pub fn coordinate(random: &mut Random, size: f64, reach: Reach) -> f64 {
    let near = (unit(random) * 1.5 - 0.25) * size;
    match (reach, random.below(8)) {
        (Reach::Any, 0) => EDGES[random.below(EDGES.len())],
        (Reach::Any, 1) => f64::from_bits(random.next()),
        (Reach::Wall, 0..=3) => (unit(random) * 2.0 - 1.0) * 1e6,
        (_, 4) => near.round(),
        (_, 5) => (near * 2.0).round() / 2.0,
        (_, 6) => (near * 1e4).round() / 1e4,
        _ => near,
    }
}

pub fn point(random: &mut Random, size: f64, reach: Reach) -> [f64; 2] {
    [
        coordinate(random, size, reach),
        coordinate(random, size, reach),
    ]
}

/// An anchor after `before`: a corner, a curve's, one on the point before it, one whose handles double back, or a cusp.
fn anchor(random: &mut Random, size: f64, reach: Reach, before: Option<Anchor>) -> Anchor {
    let at = match (random.below(8), before) {
        (0, Some(b)) => b.point,
        (1, Some(b)) => [b.point[0], coordinate(random, size, reach)],
        (2, Some(b)) => [coordinate(random, size, reach), b.point[1]],
        _ => point(random, size, reach),
    };
    let mut a = Anchor::corner(at);
    let near = |random: &mut Random| {
        let away = [2.0, size * 0.3, size * 2.0][random.below(3)];
        [
            at[0] + (unit(random) - 0.5) * away,
            at[1] + (unit(random) - 0.5) * away,
        ]
    };
    match random.below(6) {
        0 | 1 => {}
        2 => a.handle_out = near(random),
        3 => a.handle_in = near(random),
        4 => {
            a.handle_in = near(random);
            a.handle_out = a.handle_in;
        }
        _ => {
            a.handle_in = near(random);
            a.handle_out = near(random);
        }
    }
    a.smooth = random.below(3) == 0;
    a
}

/// A shape of up to `most` subpaths, some of one anchor, closed or open, some on others' edges, and with `gaps` some of
/// none. Its operations, where it holds any, are one per subpath.
pub fn shape(random: &mut Random, size: f64, reach: Reach, most: usize, gaps: bool) -> PathShape {
    let mut subpaths: Vec<Subpath> = Vec::new();
    for _ in 0..random.below(most + 1) {
        let copied = random.below(8) == 0 && !subpaths.is_empty();
        let mut path = if copied {
            // The same edges again, some the other way round.
            let mut twin = subpaths[random.below(subpaths.len())].clone();
            if random.below(2) == 0 {
                twin.anchors.reverse();
                for a in &mut twin.anchors {
                    std::mem::swap(&mut a.handle_in, &mut a.handle_out);
                }
            }
            twin
        } else {
            let count = match random.below(8) {
                0 if gaps => 0,
                0 | 1 => 1,
                2 => 2,
                _ => 3 + random.below(8),
            };
            let mut anchors: Vec<Anchor> = Vec::new();
            for _ in 0..count {
                let next = anchor(random, size, reach, anchors.last().copied());
                anchors.push(next);
            }
            Subpath {
                anchors,
                closed: true,
            }
        };
        path.closed = random.below(3) > 0;
        subpaths.push(path);
    }
    let ops = (random.below(2) == 0).then(|| operations(random, subpaths.len()));
    PathShape {
        subpaths,
        fill_rule: [FillRule::NonZero, FillRule::EvenOdd][random.below(2)],
        ops,
    }
}

pub fn operations(random: &mut Random, count: usize) -> Vec<SubpathOp> {
    let all = [
        SubpathOp::Unite,
        SubpathOp::Subtract,
        SubpathOp::Intersect,
        SubpathOp::Exclude,
    ];
    // One operation throughout as often as any.
    let one = all[random.below(4)];
    let mixed = random.below(4) > 0;
    let op = |random: &mut Random| if mixed { all[random.below(4)] } else { one };
    (0..count).map(|_| op(random)).collect()
}

/// An outline of moves, lines, quadratics, cubics and closes, not always well made.
pub fn outline(random: &mut Random, size: f64, reach: Reach) -> (Vec<u8>, Vec<[f64; 2]>) {
    let (mut commands, mut points) = (Vec::new(), Vec::new());
    let broken = random.below(12);
    for k in 0..random.below(24) {
        let verb = match random.below(10) {
            _ if k == 0 && broken > 0 => 0,
            0 => 0,
            1..=4 => 1,
            5 => 2,
            6 | 7 => 3,
            8 => 4,
            _ if broken == 1 => random.below(256) as u8,
            _ => 1,
        };
        commands.push(verb);
        for _ in 0..[1, 1, 2, 3, 0][usize::from(verb).min(4)] {
            let again = !points.is_empty() && random.below(8) == 0;
            points.push(if again {
                points[random.below(points.len())]
            } else {
                point(random, size, reach)
            });
        }
    }
    match broken {
        2 => points.push([1.0, 2.0]),
        3 => {
            points.pop();
        }
        _ => {}
    }
    (commands, points)
}

/// An outline's or a polyline's points by their bits.
pub fn point_bits(points: &[[f64; 2]]) -> Vec<[u64; 2]> {
    points.iter().map(|&p| bits64(p)).collect()
}

pub fn number_bits(numbers: &[f64]) -> Vec<u64> {
    numbers.iter().map(|&v| bit64(v)).collect()
}

/// An anchor's three points and its `smooth`.
type AnchorBits = ([u64; 6], bool);

/// Every number and flag of a shape.
#[derive(Debug, PartialEq)]
pub struct ShapeBits {
    subpaths: Vec<(bool, Vec<AnchorBits>)>,
    fill_rule: oracle::FillRule,
    ops: Option<Vec<oracle::SubpathOp>>,
}

impl From<&oracle::PathShape> for ShapeBits {
    fn from(shape: &oracle::PathShape) -> Self {
        let anchor = |a: &oracle::Anchor| {
            let ([a0, a1], [b0, b1], [c0, c1]) = (a.point, a.handle_in, a.handle_out);
            (bits64([a0, a1, b0, b1, c0, c1]), a.smooth)
        };
        let subpath =
            |s: &oracle::Subpath| (s.closed, s.anchors.iter().map(anchor).collect::<Vec<_>>());
        ShapeBits {
            subpaths: shape.subpaths.iter().map(subpath).collect(),
            fill_rule: shape.fill_rule,
            ops: shape.ops.clone(),
        }
    }
}

impl From<&PathShape> for ShapeBits {
    fn from(shape: &PathShape) -> Self {
        ShapeBits::from(&oracle::PathShape::from(shape))
    }
}
