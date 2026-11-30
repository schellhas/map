//! Progress lines on stdout and resource figures of the running process.

use std::time::{Duration, Instant};

/// Prints `[hh:mm:ss] message` lines relative to its creation.
pub struct Progress {
    start: Instant,
}

impl Progress {
    #[must_use]
    pub fn start() -> Self {
        Self {
            start: Instant::now(),
        }
    }

    pub fn say(&self, message: &str) {
        println!("[{}] {message}", format_elapsed(self.start.elapsed()));
    }

    #[must_use]
    pub fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }
}

#[must_use]
pub fn format_elapsed(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

/// Peak resident memory of this process in bytes (Linux only).
#[must_use]
pub fn peak_rss_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    parse_kib_field(&status, "VmHWM:").map(|kib| kib * 1024)
}

fn parse_kib_field(status: &str, field: &str) -> Option<u64> {
    status
        .lines()
        .find_map(|line| line.strip_prefix(field))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_is_formatted_as_clock_time() {
        assert_eq!(format_elapsed(Duration::from_secs(0)), "00:00:00");
        assert_eq!(
            format_elapsed(Duration::from_secs(3 * 3600 + 25 * 60 + 9)),
            "03:25:09"
        );
        assert_eq!(format_elapsed(Duration::from_hours(100)), "100:00:00");
    }

    #[test]
    fn kib_fields_are_parsed_from_proc_status() {
        let status = "Name:\tx\nVmHWM:\t  12345 kB\nVmRSS:\t 1 kB\n";
        assert_eq!(parse_kib_field(status, "VmHWM:"), Some(12345));
        assert_eq!(parse_kib_field(status, "VmSwap:"), None);
    }
}
