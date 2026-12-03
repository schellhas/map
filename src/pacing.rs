//! Frame pacing: how long to wait before the next picture so that the frame rate limit holds, and
//! which frame rate to show.

use std::time::Duration;

/// How much longer to wait before painting, `since_last` after the previous picture. Zero when
/// there is no limit or the time is up.
pub fn wait_for_next_frame(limit: Option<u32>, since_last: Duration) -> Duration {
    match limit {
        Some(limit) if limit > 0 => Duration::from_secs_f64(1.0 / f64::from(limit)).saturating_sub(since_last),
        _ => Duration::ZERO,
    }
}

/// The frame rate to show: what the pictures could do (`1 / average time`), but never more than
/// the limit, because the game waits for it.
pub fn shown_fps(average_frame: Duration, limit: Option<u32>) -> u32 {
    let capacity = (1.0 / average_frame.as_secs_f32().max(1e-4)).round() as u32;
    limit.map_or(capacity, |l| capacity.min(l))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn without_a_limit_there_is_no_waiting() {
        assert_eq!(wait_for_next_frame(None, Duration::ZERO), Duration::ZERO);
        assert_eq!(wait_for_next_frame(Some(0), Duration::ZERO), Duration::ZERO);
    }

    #[test]
    fn with_a_limit_the_rest_of_the_frame_time_is_waited() {
        let wait = wait_for_next_frame(Some(100), MS(4));
        assert!((wait.as_secs_f64() - 0.006).abs() < 1e-6, "{wait:?}");
        assert_eq!(wait_for_next_frame(Some(100), MS(10)), Duration::ZERO);
        assert_eq!(wait_for_next_frame(Some(100), MS(50)), Duration::ZERO);
        assert!((wait_for_next_frame(Some(30), Duration::ZERO).as_secs_f64() - 1.0 / 30.0).abs() < 1e-6);
    }

    #[test]
    fn the_shown_frame_rate_follows_the_time_but_not_beyond_the_limit() {
        assert_eq!(shown_fps(MS(10), None), 100);
        assert_eq!(shown_fps(MS(2), None), 500);
        assert_eq!(shown_fps(MS(2), Some(60)), 60);
        assert_eq!(shown_fps(MS(50), Some(60)), 20);
        assert_eq!(shown_fps(Duration::ZERO, None), 10_000);
    }
}
