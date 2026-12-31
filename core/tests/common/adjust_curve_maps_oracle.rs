//! The Rust kernel `blood/adjust_curves.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::adjust_color_balance_oracle::round_ratio;

pub const STAGE_NODES: usize = 4096;

pub fn stage15(map: &[u8; 256]) -> [u16; STAGE_NODES + 1] {
    let q: [i64; 256] = std::array::from_fn(|i| round_ratio(32768 * i64::from(map[i]), 255));
    let nodes = STAGE_NODES as i64;
    std::array::from_fn(|j| {
        let j = j as i64;
        let i = (255 * j / nodes).min(254);
        let i_at = i as usize;
        let step = (q[i_at + 1] - q[i_at]) * (255 * j - nodes * i);
        (q[i_at] + round_ratio(step, nodes)) as u16
    })
}

pub fn composed_map_table(master: &[u8; 256], channel: &[u8; 256]) -> [u16; STAGE_NODES + 1] {
    let master = stage15(master);
    let stage = stage15(channel);
    std::array::from_fn(|j| read15(&master, u32::from(stage[j])))
}

pub fn read_map_table(table: &[u16; STAGE_NODES + 1], v: f32) -> f32 {
    unit16(read15(table, code15(v)))
}

pub fn read15(table: &[u16; STAGE_NODES + 1], code: u32) -> u16 {
    let x = i64::from(code.min(32768));
    let i = (x / 8).min(STAGE_NODES as i64 - 1);
    let low = i64::from(table[i as usize]);
    let high = i64::from(table[i as usize + 1]);
    (low + round_ratio((high - low) * (x - 8 * i), 8)) as u16
}

pub fn code15(v: f32) -> u32 {
    let u = (v.clamp(0.0, 1.0) * 65535.0).round();
    let u = if u.is_finite() { u as i64 } else { 0 };
    round_ratio(32768 * u, 65535) as u32
}

pub fn unit16(code: u16) -> f32 {
    round_ratio(65535 * i64::from(code), 32768) as f32 / 65535.0
}
