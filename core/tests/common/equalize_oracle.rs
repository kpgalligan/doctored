//! The Rust kernel `blood/equalize.blood` replaced, kept as its oracle: the core's own code as it stood, but for its request.

pub struct Histogram {
    pub bins: Vec<f64>,
}

impl Histogram {
    pub fn new(levels: usize) -> Result<Self, String> {
        if levels != 256 && levels != 65536 {
            return Err("an equalize histogram has 256 or 65536 levels".into());
        }
        Ok(Self {
            bins: vec![0.0; levels],
        })
    }

    pub fn add(&mut self, level: usize, weight: f64) {
        if !(weight.is_finite() && weight > 0.0) {
            return;
        }
        let top = self.bins.len() - 1;
        self.bins[level.min(top)] += weight;
    }

    pub fn quantile(&self, fraction: f64) -> Option<usize> {
        let total: f64 = self.bins.iter().sum();
        if total <= 0.0 {
            return None;
        }
        let target = fraction * total;
        let mut cdf = 0.0;
        for (level, &weight) in self.bins.iter().enumerate() {
            cdf += weight;
            if weight > 0.0 && cdf >= target {
                return Some(level);
            }
        }
        self.bins.iter().rposition(|&w| w > 0.0)
    }

    pub fn lut(&self) -> Option<Vec<u16>> {
        let first = self.bins.iter().position(|&w| w > 0.0)?;
        let last = self.bins.iter().rposition(|&w| w > 0.0)?;
        if first == last {
            return None;
        }
        let total: f64 = self.bins.iter().sum();
        let floor = self.bins[first];
        let span = total - floor;
        if span <= 0.0 {
            return None;
        }
        let max = (self.bins.len() - 1) as f64;
        let mut cdf = 0.0;
        Some(
            self.bins
                .iter()
                .map(|&w| {
                    cdf += w;
                    let t = ((cdf - floor) / span).clamp(0.0, 1.0);
                    (max * t).round() as u16
                })
                .collect(),
        )
    }
}
