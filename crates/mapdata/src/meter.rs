//! Progress lines for long passes: percentage, rate-based time left, at most one line a minute.

use std::time::{Duration, Instant};

use crate::stream::Log;

/// Minimum time between two progress lines of one pass.
const REPORT_EVERY: Duration = Duration::from_secs(60);

/// Counts finished items of one pass and logs how far it is.
pub struct Meter<'a> {
    label: String,
    unit: &'static str,
    total: u64,
    /// Items that were already done when this run started (a resumed pass).
    resumed_at: u64,
    done: u64,
    began: Instant,
    last_report: Instant,
    log: &'a Log<'a>,
}

impl<'a> Meter<'a> {
    /// A pass over `total` items of kind `unit` (e.g. "blocks"), of which `resumed_at` are done
    /// already. Logs a first line right away.
    pub fn new(
        log: &'a Log<'a>,
        label: impl Into<String>,
        unit: &'static str,
        total: u64,
        resumed_at: u64,
    ) -> Self {
        let now = Instant::now();
        let meter = Self {
            label: label.into(),
            unit,
            total,
            resumed_at,
            done: resumed_at,
            began: now,
            last_report: now,
            log,
        };
        log(&describe(&meter.label, unit, resumed_at, total, None));
        meter
    }

    /// Records `by` more finished items.
    pub fn advance(&mut self, by: u64) {
        self.set(self.done + by);
    }

    /// Records that `done` items (counted from the start of the pass) are finished.
    pub fn set(&mut self, done: u64) {
        self.done = done;
        if self.last_report.elapsed() >= REPORT_EVERY {
            self.last_report = Instant::now();
            (self.log)(&describe(
                &self.label,
                self.unit,
                self.done,
                self.total,
                self.rate(),
            ));
        }
    }

    /// Logs the closing line.
    pub fn finish(&self) {
        (self.log)(&format!(
            "{}: done in {}",
            self.label,
            format_duration(self.began.elapsed())
        ));
    }

    /// Items per second since this run began, `None` while nothing was measured yet.
    fn rate(&self) -> Option<f64> {
        let seconds = self.began.elapsed().as_secs_f64();
        let items = self.done.saturating_sub(self.resumed_at);
        (items > 0 && seconds > 0.0).then(|| items as f64 / seconds)
    }
}

/// One progress line, e.g. `way group 1/4, resolving: 12.3 % (1234 of 10000 blocks), about 2 h
/// 15 min left`.
#[must_use]
pub fn describe(label: &str, unit: &str, done: u64, total: u64, rate: Option<f64>) -> String {
    let percent = if total == 0 {
        100.0
    } else {
        done as f64 * 100.0 / total as f64
    };
    let left = rate
        .filter(|rate| *rate > 0.0)
        .map(|rate| total.saturating_sub(done) as f64 / rate)
        .map_or_else(
            || "estimating the time left".to_owned(),
            |seconds| {
                format!(
                    "about {} left",
                    format_duration(Duration::from_secs_f64(seconds))
                )
            },
        );
    format!("{label}: {percent:.1} % ({done} of {total} {unit}), {left}")
}

/// `45 s`, `7 min` or `2 h 15 min`: coarse on purpose, these are estimates.
#[must_use]
pub fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    match seconds {
        0..=59 => format!("{seconds} s"),
        60..=3599 => format!("{} min", seconds.div_ceil(60)),
        _ => format!("{} h {} min", seconds / 3600, seconds % 3600 / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_coarse_and_readable() {
        let text = |s| format_duration(Duration::from_secs(s));
        assert_eq!(text(0), "0 s");
        assert_eq!(text(59), "59 s");
        assert_eq!(text(60), "1 min");
        assert_eq!(text(61), "2 min");
        assert_eq!(text(3600), "1 h 0 min");
        assert_eq!(text(2 * 3600 + 15 * 60 + 40), "2 h 15 min");
    }

    #[test]
    fn a_line_shows_percent_counts_and_time_left() {
        let line = describe("ways", "blocks", 250, 1000, Some(2.0));
        assert_eq!(line, "ways: 25.0 % (250 of 1000 blocks), about 7 min left");
    }

    #[test]
    fn without_a_rate_the_line_says_so_and_empty_passes_are_complete() {
        assert!(describe("x", "blocks", 0, 10, None).ends_with("estimating the time left"));
        assert!(describe("x", "blocks", 0, 10, Some(0.0)).ends_with("estimating the time left"));
        assert!(describe("x", "blocks", 0, 0, None).contains("100.0 %"));
    }

    #[test]
    fn the_meter_logs_at_start_and_finish() {
        use std::sync::Mutex;
        let lines = Mutex::new(Vec::new());
        let log = |line: &str| lines.lock().unwrap().push(line.to_owned());
        let mut meter = Meter::new(&log, "pass", "blocks", 4, 1);
        meter.advance(3);
        meter.finish();
        let lines = lines.into_inner().unwrap();
        assert_eq!(lines.len(), 2, "no periodic line within the first minute");
        assert!(lines[0].starts_with("pass: 25.0 %"), "{}", lines[0]);
        assert!(lines[1].starts_with("pass: done in "), "{}", lines[1]);
    }
}
