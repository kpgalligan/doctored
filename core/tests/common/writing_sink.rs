//! A file in memory for the parity tests of what writes one: it keeps every call made on it and may take only part of a write,
//! refuse from some call on, or do something else at one call.

use std::io::{self, Seek, SeekFrom, Write};

/// What a sink does at one call, and is as it was after it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Odd {
    Refuses,
    /// Asks for the call again, which a write is given and a seek is not.
    Interrupted,
    /// Takes nothing of a write; a seek is as ever.
    Full,
    Panics,
}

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
    /// The call, counted from 1, at which it does so.
    pub odd: Option<(usize, Odd)>,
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
        match self.odd {
            Some((at, Odd::Refuses)) if at == self.calls.len() => {
                return Err(io::Error::other("the disk is away for a moment"));
            }
            Some((at, Odd::Interrupted)) if at == self.calls.len() => {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "again, please"));
            }
            Some((at, Odd::Panics)) if at == self.calls.len() => panic!("the disk is gone"),
            _ => {}
        }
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
            _ if self.odd == Some((self.calls.len(), Odd::Full)) => 0,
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
