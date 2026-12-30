//! The Rust kernel `blood/sampling_offset.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::{reserved_vec, JobContext};
use crate::sampling_radial_oracle::{frame_or_plane, Frame};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OffsetEdge {
    Transparent,
    Fill(f32),
    Repeat,
    Wrap,
}

pub fn offset_source(
    x: u32,
    y: u32,
    dimensions: (u32, u32),
    horizontal: i64,
    vertical: i64,
    edge: OffsetEdge,
    frame: Option<Frame>,
) -> Option<usize> {
    let f = frame_or_plane(frame, dimensions).unwrap_or(Frame {
        x: 0,
        y: 0,
        width: dimensions.0,
        height: dimensions.1,
    });
    let index = |x: i64, y: i64| y as usize * dimensions.0 as usize + x as usize;
    let (fx, fy) = (i64::from(f.x), i64::from(f.y));
    let (fw, fh) = (i64::from(f.width), i64::from(f.height));
    let (x, y) = (i64::from(x), i64::from(y));
    if x < fx || y < fy || x >= fx + fw || y >= fy + fh {
        return Some(index(x, y));
    }
    let (sx, sy) = (x - horizontal, y - vertical);
    if sx >= fx && sy >= fy && sx < fx + fw && sy < fy + fh {
        return Some(index(sx, sy));
    }
    match edge {
        OffsetEdge::Repeat => Some(index(sx.clamp(fx, fx + fw - 1), sy.clamp(fy, fy + fh - 1))),
        OffsetEdge::Wrap => Some(index(
            fx + (sx - fx).rem_euclid(fw),
            fy + (sy - fy).rem_euclid(fh),
        )),
        OffsetEdge::Transparent | OffsetEdge::Fill(_) => None,
    }
}

pub fn offset_plane(
    read: impl Fn(usize) -> [f32; 4],
    dimensions: (u32, u32),
    horizontal: i64,
    vertical: i64,
    edge: OffsetEdge,
    frame: Option<Frame>,
    job: JobContext<'_>,
) -> Result<Vec<[f32; 4]>, String> {
    frame_or_plane(frame, dimensions)?;
    let (w, h) = dimensions;
    let fill = match edge {
        OffsetEdge::Fill(v) => [v, v, v, 1.0],
        _ => [0.0; 4],
    };
    let mut out = reserved_vec(w as usize * h as usize)?;
    let mut i = 0_usize;
    for y in 0..h {
        job.check()?;
        for x in 0..w {
            job.every(i)?;
            i += 1;
            out.push(
                offset_source(x, y, dimensions, horizontal, vertical, edge, frame)
                    .map_or(fill, &read),
            );
        }
    }
    Ok(out)
}
