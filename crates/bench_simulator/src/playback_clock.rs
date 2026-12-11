//! Measured simulated seconds per wall second over a rolling two-second window.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(2);
const SAMPLE_EVERY: Duration = Duration::from_millis(25);

#[derive(Default)]
pub(crate) struct PlaybackClock {
    samples: VecDeque<(Instant, u64)>,
    generation: (u32, Option<u32>),
}

impl PlaybackClock {
    pub(crate) fn observe(&mut self, now: Instant, time_us: u64, generation: (u32, Option<u32>)) -> f64 {
        if self.generation != generation || self.samples.back().is_some_and(|&(_, time)| time > time_us) {
            self.generation = generation;
            self.samples.clear();
        }
        if self.samples.back().is_none_or(|&(at, _)| now.duration_since(at) >= SAMPLE_EVERY) {
            self.samples.push_back((now, time_us));
        }
        while self.samples.get(1).is_some_and(|&(at, _)| now.duration_since(at) >= WINDOW) {
            self.samples.pop_front();
        }
        let (start, start_time) = self.samples[0];
        let elapsed = now.duration_since(start);
        if elapsed.is_zero() {
            return 0.0;
        }
        let mut progress_us = (time_us - start_time) as f64;
        if elapsed > WINDOW {
            let (next, next_time) = self.samples.get(1).copied().unwrap_or((now, time_us));
            let fraction =
                elapsed.saturating_sub(WINDOW).as_secs_f64() / next.duration_since(start).as_secs_f64();
            progress_us -= fraction * (next_time - start_time) as f64;
        }
        progress_us / (1_000_000.0 * elapsed.min(WINDOW).as_secs_f64())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::float_cmp)] // exact clock positions
    #[test]
    fn rate_uses_the_past_two_seconds_and_discards_a_previous_generation() {
        let start = Instant::now();
        let mut clock = PlaybackClock::default();
        let previous = (1, Some(1));
        let mut observe =
            |ms, time, generation| clock.observe(start + Duration::from_millis(ms), time, generation);
        assert_eq!(observe(0, 0, previous), 0.0);
        assert_eq!(observe(1000, 500_000, previous), 0.5);
        assert_eq!(observe(1900, 950_000, previous), 0.5);
        assert_eq!(observe(2500, 1_250_000, previous), 0.5);
        assert_eq!(observe(4500, 1_250_000, previous), 0.0);
        assert_eq!(observe(4600, 2_000_000, (1, Some(2))), 0.0);
        assert_eq!(observe(5100, 2_500_000, (1, Some(2))), 1.0);
        assert_eq!(observe(5200, 0, (1, Some(2))), 0.0);
    }
}
