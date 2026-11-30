//! A counting budget for memory that concurrent jobs reserve before they start.

use std::sync::{Condvar, Mutex, PoisonError};

/// Hands out up to `total` units at a time. A job asking for more than `total` is granted
/// the whole budget once nothing else runs, so oversized jobs still make progress (alone).
pub struct MemoryBudget {
    total: usize,
    used: Mutex<usize>,
    freed: Condvar,
}

/// Returns its units to the budget when dropped.
pub struct Reservation<'a> {
    budget: &'a MemoryBudget,
    units: usize,
}

impl MemoryBudget {
    #[must_use]
    pub fn new(total: usize) -> Self {
        Self {
            total,
            used: Mutex::new(0),
            freed: Condvar::new(),
        }
    }

    /// Blocks until `units` (capped at the total) fit next to the running reservations.
    pub fn reserve(&self, units: usize) -> Reservation<'_> {
        let units = units.min(self.total);
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        while *used > 0 && *used + units > self.total {
            used = self
                .freed
                .wait(used)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *used += units;
        Reservation {
            budget: self,
            units,
        }
    }
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        *self
            .budget
            .used
            .lock()
            .unwrap_or_else(PoisonError::into_inner) -= self.units;
        self.budget.freed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn reservations_fit_side_by_side_until_the_total_is_reached() {
        let budget = MemoryBudget::new(10);
        let a = budget.reserve(4);
        let b = budget.reserve(6);
        assert_eq!(*budget.used.lock().unwrap(), 10);
        drop((a, b));
        assert_eq!(*budget.used.lock().unwrap(), 0);
    }

    #[test]
    fn oversized_requests_run_alone_instead_of_deadlocking() {
        let budget = MemoryBudget::new(10);
        let big = budget.reserve(1000);
        assert_eq!(*budget.used.lock().unwrap(), 10);
        drop(big);
    }

    #[test]
    fn concurrent_jobs_never_exceed_the_total() {
        let budget = MemoryBudget::new(10);
        let (running, peak) = (AtomicUsize::new(0), AtomicUsize::new(0));
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..20 {
                        let _guard = budget.reserve(4);
                        let now = running.fetch_add(4, Ordering::SeqCst) + 4;
                        peak.fetch_max(now, Ordering::SeqCst);
                        std::thread::yield_now();
                        running.fetch_sub(4, Ordering::SeqCst);
                    }
                });
            }
        });
        assert!(
            peak.load(Ordering::SeqCst) <= 8,
            "at most two jobs of 4 fit"
        );
    }
}
