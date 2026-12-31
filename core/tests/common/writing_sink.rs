//! A file in memory for the parity tests of what writes one: it keeps every call made on it and may take only part of a write, or
//! refuse from some call on.

use std::io::{self, Seek, SeekFrom, Write};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sink {
    pub bytes: Vec<u8>,
    pub at: usize,
    /// Each write's length as asked and each seek's place, in order.
    pub calls: Vec<(char, u64)>,
    /// The most bytes one write takes; 0 for any number.
    pub short: usize,
    /// The number of calls that succeed; none for all.
    pub good: Option<usize>,
}

impl Sink {
    pub fn failing(good: usize) -> Sink {
        Sink {
            good: Some(good),
            ..Sink::default()
        }
    }

    fn called(&mut self, what: char, number: u64) -> io::Result<()> {
        self.calls.push((what, number));
        if self.good.is_some_and(|good| self.calls.len() > good) {
            return Err(io::Error::other(format!(
                "the disk is full at call {}",
                self.calls.len()
            )));
        }
        Ok(())
    }
}

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.called('w', bytes.len() as u64)?;
        let taken = match self.short {
            0 => bytes.len(),
            most => bytes.len().min(most),
        };
        let end = self.at + taken;
        if self.bytes.len() < end {
            self.bytes.resize(end, 0);
        }
        self.bytes[self.at..end].copy_from_slice(&bytes[..taken]);
        self.at = end;
        Ok(taken)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.called('f', 0)
    }
}

impl Seek for Sink {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => at as i64,
            SeekFrom::End(by) => self.bytes.len() as i64 + by,
            SeekFrom::Current(by) => self.at as i64 + by,
        };
        self.called('s', at as u64)?;
        self.at = at as usize;
        Ok(at as u64)
    }
}
