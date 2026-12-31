//! The Rust kernel `blood/hdr_transfer.blood` replaced, kept as its oracle: the core's own code as it stood, but for its names.

use doctored_core::hdr_transfer::HdrTransfer;

pub const REFERENCE_WHITE_NITS: f64 = 203.0;

pub const HLG_PEAK_NITS: f64 = 1000.0;

const PQ_PEAK_NITS: f64 = 10000.0;

const M1: f64 = 2610.0 / 16384.0;
const M2: f64 = 2523.0 / 4096.0 * 128.0;
const C1: f64 = 3424.0 / 4096.0;
const C2: f64 = 2413.0 / 4096.0 * 32.0;
const C3: f64 = 2392.0 / 4096.0 * 32.0;

const HLG_A: f64 = 0.178_832_77;
const HLG_GAMMA: f64 = 1.2;

pub fn pq_eotf_nits(signal: f64) -> f64 {
    let e = signal.clamp(0.0, 1.0).powf(1.0 / M2);
    let numerator = (e - C1).max(0.0);
    let denominator = C2 - C3 * e;
    PQ_PEAK_NITS * (numerator / denominator).powf(1.0 / M1)
}

pub fn pq_signal(nits: f64) -> f64 {
    let y = (nits / PQ_PEAK_NITS).clamp(0.0, 1.0);
    let p = y.powf(M1);
    ((C1 + C2 * p) / (1.0 + C3 * p)).powf(M2)
}

fn hlg_scene(signal: f64) -> f64 {
    let e = signal.clamp(0.0, 1.0);
    let b = 1.0 - 4.0 * HLG_A;
    let c = 0.5 - HLG_A * (4.0 * HLG_A).ln();
    if e <= 0.5 {
        e * e / 3.0
    } else {
        (((e - c) / HLG_A).exp() + b) / 12.0
    }
}

pub fn signal_to_linear(transfer: HdrTransfer, signal: [f64; 3], luma: [f64; 3]) -> [f64; 3] {
    match transfer {
        HdrTransfer::Pq => signal.map(|s| pq_eotf_nits(s) / REFERENCE_WHITE_NITS),
        HdrTransfer::Hlg => {
            let scene = signal.map(hlg_scene);
            let ys = luma[0] * scene[0] + luma[1] * scene[1] + luma[2] * scene[2];
            // At Ys = 0 every channel is 0 too (Ys is a positive mix of
            // non-negative scene light), so the factor is never needed.
            let factor = if ys > 0.0 {
                HLG_PEAK_NITS * ys.powf(HLG_GAMMA - 1.0)
            } else {
                0.0
            };
            scene.map(|e| factor * e / REFERENCE_WHITE_NITS)
        }
    }
}

pub fn linear_to_pq_signal(linear: [f64; 3]) -> [f64; 3] {
    linear.map(|v| pq_signal(v * REFERENCE_WHITE_NITS))
}
