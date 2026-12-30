//! The Rust kernel `blood/lens_db.blood` replaced, kept as its oracle: the ranking's and the frame check's numbers
//! as the core's `match_request` had them, on the word counts and mounts it worked out itself.

const FOCAL_SLACK_MM: f64 = 0.5;
const FRAME_TOLERANCE: f64 = 0.01;

pub struct Lens {
    pub shared: usize,
    pub union: usize,
    /// Named by the EXIF's words and on the camera's mount.
    pub named: bool,
    pub focal: [f64; 2],
    pub crop: f64,
}

pub fn rank(lenses: &[Lens], focal_length: Option<f64>, crop: Option<f64>) -> Vec<usize> {
    let mut ranked: Vec<(f64, f64, usize)> = lenses
        .iter()
        .enumerate()
        .filter(|(_, lens)| {
            let focal = focal_length.is_none_or(|f| {
                f >= lens.focal[0] - FOCAL_SLACK_MM && f <= lens.focal[1] + FOCAL_SLACK_MM
            });
            lens.named && focal
        })
        .map(|(i, lens)| {
            let crop_distance = crop.map_or(0.0, |c| (lens.crop / c).ln().abs());
            (lens.shared as f64 / lens.union as f64, crop_distance, i)
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.cmp(&b.2))
    });
    ranked.into_iter().map(|(_, _, i)| i).collect()
}

pub fn off_frame((pw, ph): (f64, f64), (ew, eh): (f64, f64)) -> bool {
    let aspect = |w: f64, h: f64| w.max(h) / w.min(h);
    (aspect(pw, ph) / aspect(ew, eh)).ln().abs() > FRAME_TOLERANCE
}
