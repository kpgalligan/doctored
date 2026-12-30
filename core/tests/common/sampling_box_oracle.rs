//! The Rust kernel `blood/sampling_box.blood` replaced, kept as its oracle: the core's own code as it stood.

use crate::job_oracle::{reserved_vec, JobContext};

pub struct BoxRows {
    w: usize,
    h: usize,
    before: usize,
    after: usize,
    slots: usize,
    ring: Vec<f64>,
    column: Vec<f64>,
    pushed: usize,
    emitted: usize,
}

impl BoxRows {
    pub fn new(w: usize, h: usize, r: usize) -> Result<Self, String> {
        Self::window(w, h, r, r)
    }

    pub fn window(w: usize, h: usize, before: usize, after: usize) -> Result<Self, String> {
        if w == 0 || h == 0 {
            return Err("box sum needs a non-empty plane".into());
        }
        let slots = before.saturating_add(after).saturating_add(2).min(h);
        let len = slots
            .checked_mul(w)
            .ok_or("could not allocate precision output")?;
        let mut ring: Vec<f64> = reserved_vec(len)?;
        ring.resize(len, 0.0);
        let mut column: Vec<f64> = reserved_vec(w)?;
        column.resize(w, 0.0);
        Ok(Self {
            w,
            h,
            before,
            after,
            slots,
            ring,
            column,
            pushed: 0,
            emitted: 0,
        })
    }

    pub fn bytes(w: u64, h: u64, r: u64) -> u64 {
        r.saturating_mul(2)
            .saturating_add(2)
            .min(h)
            .saturating_add(1)
            .saturating_mul(w)
            .saturating_mul(8)
    }

    pub fn ready(&self) -> bool {
        self.emitted < self.h && self.pushed > (self.emitted + self.after).min(self.h - 1)
    }

    fn lowest_needed(&self) -> usize {
        if self.emitted == 0 {
            0
        } else {
            (self.emitted - 1).saturating_sub(self.before)
        }
    }

    pub fn push(&mut self, read: impl Fn(usize) -> f64, job: JobContext<'_>) -> Result<(), String> {
        if self.pushed >= self.h {
            return Err("box sum received more rows than its plane holds".into());
        }
        if self.pushed >= self.slots
            && self.emitted < self.h
            && self.pushed - self.slots >= self.lowest_needed()
        {
            return Err("box sum row pushed before the row it replaces was emitted".into());
        }
        job.check()?;
        let (w, wi) = (self.w, self.w as i64);
        let (bi, ai) = (self.before as i64, self.after as i64);
        let row = self.pushed * w;
        let slot = (self.pushed % self.slots) * w;
        let out = &mut self.ring[slot..slot + w];
        let mut acc = 0.0;
        for dx in -bi..=ai {
            acc += read(row + dx.clamp(0, wi - 1) as usize);
        }
        out[0] = acc;
        for (x, value) in out.iter_mut().enumerate().skip(1) {
            job.every(x)?;
            let xi = x as i64;
            acc -= read(row + (xi - 1 - bi).clamp(0, wi - 1) as usize);
            acc += read(row + (xi + ai).clamp(0, wi - 1) as usize);
            *value = acc;
        }
        self.pushed += 1;
        Ok(())
    }

    pub fn emit(&mut self, job: JobContext<'_>) -> Result<&[f64], String> {
        if !self.ready() {
            return Err("box sum row emitted before its input rows".into());
        }
        job.check()?;
        let (w, hi) = (self.w, self.h as i64);
        let (bi, ai) = (self.before as i64, self.after as i64);
        let slot = |row: usize| (row % self.slots) * w;
        let y = self.emitted;
        if y == 0 {
            for dy in -bi..=ai {
                let at = slot(dy.clamp(0, hi - 1) as usize);
                for (x, value) in self.column.iter_mut().enumerate() {
                    *value += self.ring[at + x];
                }
            }
        } else {
            let drop = slot((y as i64 - 1 - bi).clamp(0, hi - 1) as usize);
            let add = slot((y as i64 + ai).clamp(0, hi - 1) as usize);
            for (x, value) in self.column.iter_mut().enumerate() {
                *value += self.ring[add + x] - self.ring[drop + x];
            }
        }
        self.emitted += 1;
        Ok(&self.column)
    }
}

pub fn box_sum(
    read: impl Fn(usize) -> f64,
    w: usize,
    h: usize,
    r: usize,
    job: JobContext<'_>,
) -> Result<Vec<f64>, String> {
    box_sum_window(read, w, h, r, r, job)
}

pub fn box_sum_window(
    read: impl Fn(usize) -> f64,
    w: usize,
    h: usize,
    before: usize,
    after: usize,
    job: JobContext<'_>,
) -> Result<Vec<f64>, String> {
    window_rows(read, w, h, before, after, job, false)
}

fn window_rows(
    read: impl Fn(usize) -> f64,
    w: usize,
    h: usize,
    before: usize,
    after: usize,
    job: JobContext<'_>,
    report: bool,
) -> Result<Vec<f64>, String> {
    let mut rows = BoxRows::window(w, h, before, after)?;
    let mut out: Vec<f64> = reserved_vec(w * h)?;
    let mut emitted = 0usize;
    for _ in 0..h {
        rows.push(&read, job)?;
        while rows.ready() {
            out.extend_from_slice(rows.emit(job)?);
            emitted += 1;
            if report {
                job.report(emitted as f64 / h as f64, 6)?;
            }
        }
    }
    Ok(out)
}

pub fn box_pair(
    read: impl Fn(usize) -> f64,
    w: usize,
    h: usize,
    width: u32,
    job: JobContext<'_>,
) -> Result<Vec<f64>, String> {
    let half = (width / 2) as usize;
    let (first, second) = if width % 2 == 1 {
        ((half, half), (half, half))
    } else {
        ((half, half - 1), (half - 1, half))
    };
    let area = f64::from(width) * f64::from(width);
    let (a, b) = (job.range(0.0, 0.5), job.range(0.5, 1.0));
    let mut pass = window_rows(read, w, h, first.0, first.1, a, true)?;
    pass.iter_mut().for_each(|v| *v /= area);
    job.check()?;
    let mut out = window_rows(|i| pass[i], w, h, second.0, second.1, b, true)?;
    out.iter_mut().for_each(|v| *v /= area);
    Ok(out)
}
