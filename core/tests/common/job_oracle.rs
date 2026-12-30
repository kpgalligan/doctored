//! The job the brush oracles run under: it counts checkpoints, can refuse one, and logs reports as
//! `DrJobControl::record_reports` does.

use std::cell::{Cell, RefCell};

use doctored_core::job_control::Report;

#[derive(Default)]
pub struct Job {
    pub seen: Cell<u64>,
    /// The checkpoint refused, and every later one; 0 refuses none.
    pub refuse_at: u64,
    pub reports: RefCell<Vec<Report>>,
}

impl Job {
    pub fn refusing(refuse_at: u64) -> Job {
        Job {
            refuse_at,
            ..Job::default()
        }
    }
}

#[derive(Clone, Copy)]
pub struct JobContext<'a>(pub &'a Job);

impl JobContext<'_> {
    pub fn check(self) -> Result<(), String> {
        let seen = self.0.seen.get() + 1;
        self.0.seen.set(seen);
        if self.0.refuse_at != 0 && seen >= self.0.refuse_at {
            return Err("operation cancelled".into());
        }
        Ok(())
    }

    pub fn every(self, index: usize) -> Result<(), String> {
        if index & 4095 == 0 {
            self.check()?;
        }
        Ok(())
    }

    pub fn report(self, fraction: f64, stage: u32) -> Result<(), String> {
        self.check()?;
        let mut reports = self.0.reports.borrow_mut();
        let progress = f64::from((fraction.clamp(0.0, 1.0) * 1_000_000.0) as u32) / 1_000_000.0;
        let last = reports.last().map_or(0.0, |r| r.progress);
        reports.push(Report {
            checkpoints: self.0.seen.get(),
            progress: progress.max(last),
            stage,
        });
        Ok(())
    }
}

pub fn reserved_vec<T>(count: usize) -> Result<Vec<T>, String> {
    Ok(Vec::with_capacity(count))
}
