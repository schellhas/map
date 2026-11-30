//! A pass over blocks that can stop at chunk boundaries and continue from there.
//!
//! The blocks are visited in chunks. Between chunks every result so far has been consumed, so
//! the caller can make its output durable and record how many blocks are done; a later run
//! passes that number as [`Sweep::from`] and the finished blocks are not visited again.

use std::path::Path;
use std::time::{Duration, Instant};

use osmpbf::PrimitiveBlock;

use crate::blocks::{Blocks, par_blocks};
use crate::meter::Meter;
use crate::reader::ReadError;

/// Decides when a checkpoint is due: once per interval, however many passes run in between.
pub struct Pacer {
    every: Duration,
    last: Instant,
}

impl Pacer {
    #[must_use]
    pub fn new(every: Duration) -> Self {
        Self {
            every,
            last: Instant::now(),
        }
    }

    /// `true` (and restarts the interval) if the last checkpoint is at least one interval old.
    pub fn due(&mut self) -> bool {
        let due = self.last.elapsed() >= self.every;
        if due {
            self.last = Instant::now();
        }
        due
    }

    /// Restarts the interval after a checkpoint that was taken for another reason.
    pub fn reset(&mut self) {
        self.last = Instant::now();
    }
}

/// What to visit and how.
pub struct Sweep<'a> {
    pub path: &'a Path,
    /// Offsets of the blocks, in a fixed order (see `BlockIndex::offsets`).
    pub offsets: &'a [u64],
    /// Number of leading blocks of `offsets` that are done already.
    pub from: usize,
    pub workers: usize,
    /// Blocks per chunk.
    pub chunk_blocks: usize,
}

/// Progress reporting and checkpoint timing of one sweep.
pub struct Tracker<'a, 'l> {
    pub meter: Meter<'l>,
    pub pacer: &'a mut Pacer,
}

/// Runs `work` on every block of the sweep (see [`par_blocks`]) and hands the results to
/// `consume` together with `context`.
///
/// After a chunk, if the pacer says a checkpoint is due and blocks remain, `checkpoint` is
/// called with the number of blocks done in total; everything consumed so far belongs to those
/// blocks and nothing else does.
///
/// # Errors
/// Read errors, or the first error of `work`, `consume` or `checkpoint`.
pub fn par_chunks<S, T, E, C>(
    sweep: &Sweep<'_>,
    tracker: &mut Tracker<'_, '_>,
    make_state: impl Fn() -> S + Sync,
    work: impl Fn(&mut S, &PrimitiveBlock) -> Result<T, E> + Sync,
    context: &mut C,
    mut consume: impl FnMut(&mut C, T) -> Result<(), E>,
    mut checkpoint: impl FnMut(&mut C, usize) -> Result<(), E>,
) -> Result<(), E>
where
    T: Send,
    E: From<ReadError> + Send,
{
    let total = sweep.offsets.len();
    let chunk = sweep.chunk_blocks.max(1);
    let mut done = sweep.from.min(total);
    while done < total {
        let end = (done + chunk).min(total);
        par_blocks(
            sweep.path,
            Blocks::At(&sweep.offsets[done..end]),
            sweep.workers,
            &make_state,
            &work,
            |_, value| {
                consume(context, value)?;
                tracker.meter.advance(1);
                Ok(())
            },
        )?;
        done = end;
        if done < total && tracker.pacer.due() {
            checkpoint(context, done)?;
        }
    }
    tracker.meter.finish();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zero_interval_is_always_due_and_a_long_one_is_not() {
        assert!(Pacer::new(Duration::ZERO).due());
        let mut slow = Pacer::new(Duration::from_hours(1));
        assert!(!slow.due());
        slow.reset();
        assert!(!slow.due());
    }
}
