//! The job the oracles run under: it counts checkpoints, can refuse one, and logs reports as
//! `DrJobControl::record_reports` does. `controlled` runs the live side under a control cancelled at the same
//! checkpoint, and `same_job` compares the two.

use std::cell::{Cell, RefCell};

use std::time::Duration;

use doctored_core::job_control::{DrJobControl, Report};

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

/// A job and the part of its length reports land in.
#[derive(Clone, Copy)]
pub struct JobContext<'a> {
    job: &'a Job,
    start: f64,
    end: f64,
}

impl<'a> JobContext<'a> {
    pub fn new(job: &'a Job) -> Self {
        JobContext {
            job,
            start: 0.0,
            end: 1.0,
        }
    }

    pub fn range(self, start: f64, end: f64) -> Self {
        JobContext {
            job: self.job,
            start: self.start + (self.end - self.start) * start,
            end: self.start + (self.end - self.start) * end,
        }
    }

    pub fn check(self) -> Result<(), String> {
        let seen = self.job.seen.get() + 1;
        self.job.seen.set(seen);
        if self.job.refuse_at != 0 && seen >= self.job.refuse_at {
            return Err("operation cancelled".into());
        }
        Ok(())
    }

    /// Whether a checkpoint has been refused.
    pub fn cancelled(self) -> bool {
        self.job.refuse_at != 0 && self.job.seen.get() >= self.job.refuse_at
    }

    /// `DrJobControl::reserve` without a limit.
    pub fn reserve(self, _bytes: u64) -> Result<(), String> {
        self.check()
    }

    pub fn every(self, index: usize) -> Result<(), String> {
        if index & 4095 == 0 {
            self.check()?;
        }
        Ok(())
    }

    pub fn report(self, fraction: f64, stage: u32) -> Result<(), String> {
        self.check()?;
        let mut reports = self.job.reports.borrow_mut();
        let fraction = self.start + (self.end - self.start) * fraction;
        let progress = f64::from((fraction.clamp(0.0, 1.0) * 1_000_000.0) as u32) / 1_000_000.0;
        let last = reports.last().map_or(0.0, |r| r.progress);
        reports.push(Report {
            checkpoints: self.job.seen.get(),
            progress: progress.max(last),
            stage,
        });
        Ok(())
    }
}

pub fn reserved_vec<T>(count: usize) -> Result<Vec<T>, String> {
    Ok(Vec::with_capacity(count))
}

/// Runs `work` under a control cancelled exactly at checkpoint `at` (0: never), and answers the
/// control beside its result.
pub fn controlled<T: Send>(
    at: u64,
    work: impl FnOnce(&DrJobControl) -> T + Send,
) -> (T, DrJobControl) {
    let control = DrJobControl::default();
    control.record_reports();
    if at == 0 {
        let answer = work(&control);
        return (answer, control);
    }
    control.park_at(at);
    let answer = std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            let answer = work(&control);
            control.release();
            answer
        });
        control.wait_parked(Duration::from_secs(60));
        control.cancel();
        control.release();
        worker.join().expect("the kernel does not panic")
    });
    (answer, control)
}

/// The live control saw what the oracle's job did.
pub fn same_job(control: &DrJobControl, job: &Job, case: &str) {
    assert_eq!(control.checkpoints(), job.seen.get(), "{case}: checkpoints");
    assert_eq!(control.reports(), *job.reports.borrow(), "{case}: reports");
}
