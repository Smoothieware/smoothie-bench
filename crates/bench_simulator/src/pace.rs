//! Grant policy hook of the simulator loop (plan 03 step 3.11; the full pacing policy is phases 02, 12 and 13).
//!
//! A board is granted `window_us` past the board time of its latest pace report, capped by the playback clock
//! at every live playback speed, never while the session is paused or the board's declarations are incomplete, and
//! never beyond the time of an input override that is not yet written (spec 01 section 1.8: inputs precede the
//! grant that lets the firmware run past them).

/// Default grant window of plan 13 AB-13b: 100 ms past the reported board time.
pub const GRANT_AHEAD_US: u64 = 100_000;

/// Smallest increase of a grant that only the playback clock limits, µs. At real-time speed the clock cap moves a
/// few microseconds per loop turn; granting each increment made the firmware answer every grant with a pace
/// report and the simulator answer that with the next grant, a ping-pong of hundreds of rounds per second on an
/// idle board. Ten milliseconds keeps the firmware at least 90 ms ahead of real time and cuts the rounds ten-fold
/// or more; motion is displayed at most 10 ms late, below one screen frame.
pub const MIN_CLOCK_STEP_US: u64 = 10_000;

/// Inputs of one grant decision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrantInputs {
    /// Actual board time at its latest pace report (`None`: no report yet).
    pub reported_at_us: Option<u64>,
    /// Limit of the last grant sent.
    pub granted_us: u64,
    /// The board's declarations are complete and its initial overrides written.
    pub board_ready: bool,
    /// Grants are withheld by the user.
    pub paused: bool,
    /// Earliest time of an override not yet written.
    pub pending_override_us: Option<u64>,
    /// Simulated time allowed by the playback clock.
    pub speed_cap_us: Option<u64>,
    /// Smallest increase worth a grant when the report window or playback clock is what limits it (0: grant any increase).
    pub clock_step_min_us: u64,
}

/// The grant policy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PacePolicy {
    /// Window granted past the reported board time, µs.
    pub window_us: u64,
}

impl Default for PacePolicy {
    fn default() -> Self {
        Self { window_us: GRANT_AHEAD_US }
    }
}

impl PacePolicy {
    /// The new grant limit, or `None` when nothing is to be sent.
    #[must_use]
    pub fn next_grant(&self, inputs: &GrantInputs) -> Option<u64> {
        if inputs.paused || !inputs.board_ready {
            return None;
        }
        let reported_at_us = inputs.reported_at_us?;
        let mut limit = reported_at_us.saturating_add(self.window_us);
        // Window and clock limits both rise a few microseconds at a time while the board runs, so both are stepped;
        // only an override deadline is granted exactly.
        let mut is_clock_bound = true;
        if let Some(cap) = inputs.speed_cap_us {
            if cap < limit {
                limit = cap;
            }
        }
        if let Some(pending) = inputs.pending_override_us {
            if pending < limit {
                limit = pending;
                is_clock_bound = false;
            }
        }
        if limit <= inputs.granted_us {
            return None;
        }
        // A board that has used up (or nearly used up) its grant is waiting for more simulated time: it must get any
        // increase at once, whatever its size, or it would wait forever for a limit that rises by less than a step.
        let is_starved = reported_at_us.saturating_add(inputs.clock_step_min_us) >= inputs.granted_us;
        (!is_clock_bound || is_starved || limit - inputs.granted_us >= inputs.clock_step_min_us).then_some(limit)
    }
}

/// Wall-clock anchor for live playback.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeedClock {
    /// Playback speed (0.1 to 1).
    pub speed: f64,
    /// Wall time of the anchor, µs on any monotonic clock.
    pub wall_anchor_us: u64,
    /// Simulated time at the anchor.
    pub sim_anchor_us: u64,
}

impl SpeedClock {
    /// The simulated time allowed at `wall_now_us`, including one grant window.
    #[must_use]
    pub fn cap(&self, wall_now_us: u64, window_us: u64) -> u64 {
        let elapsed = wall_now_us.saturating_sub(self.wall_anchor_us) as f64;
        self.sim_anchor_us.saturating_add((elapsed * self.speed) as u64).saturating_add(window_us)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs() -> GrantInputs {
        GrantInputs {
            reported_at_us: Some(1_000),
            granted_us: 0,
            board_ready: true,
            paused: false,
            pending_override_us: None,
            speed_cap_us: None,
            clock_step_min_us: 0,
        }
    }

    #[test]
    fn grants_a_window_past_the_report() {
        let policy = PacePolicy::default();
        assert_eq!(policy.next_grant(&inputs()), Some(101_000));
        assert_eq!(policy.next_grant(&GrantInputs { granted_us: 101_000, ..inputs() }), None, "nothing new");
        assert_eq!(policy.next_grant(&GrantInputs { reported_at_us: None, ..inputs() }), None);
    }

    #[test]
    fn steps_the_report_window_in_coarse_grants() {
        let policy = PacePolicy::default();
        let steady = GrantInputs { granted_us: 101_000, clock_step_min_us: MIN_CLOCK_STEP_US, ..inputs() };
        assert_eq!(policy.next_grant(&GrantInputs { reported_at_us: Some(3_000), ..steady }), None, "a 2 ms window increase waits");
        assert_eq!(policy.next_grant(&GrantInputs { reported_at_us: Some(11_000), ..steady }), Some(111_000));
    }

    #[test]
    fn a_board_waiting_at_its_grant_gets_even_a_tiny_increase() {
        let policy = PacePolicy::default();
        // The clock cap is 3 ms past the grant and the board has reported exactly at the grant: it waits, so it is granted.
        let waiting = GrantInputs { reported_at_us: Some(50_000), granted_us: 50_000, speed_cap_us: Some(53_000), clock_step_min_us: MIN_CLOCK_STEP_US, ..inputs() };
        assert_eq!(policy.next_grant(&waiting), Some(53_000), "a starved board is not left waiting for a 10 ms step");
        // The same increase is withheld while the board still has 90 ms of headroom.
        let running = GrantInputs { reported_at_us: Some(10_000), ..waiting };
        assert_eq!(policy.next_grant(&running), None);
    }

    #[test]
    fn withholds_while_paused_or_declaring() {
        let policy = PacePolicy::default();
        assert_eq!(policy.next_grant(&GrantInputs { paused: true, ..inputs() }), None);
        assert_eq!(policy.next_grant(&GrantInputs { board_ready: false, ..inputs() }), None);
    }

    #[test]
    fn never_past_a_pending_override_or_the_speed_cap() {
        let policy = PacePolicy::default();
        assert_eq!(
            policy.next_grant(&GrantInputs { pending_override_us: Some(5_000), ..inputs() }),
            Some(5_000)
        );
        assert_eq!(policy.next_grant(&GrantInputs { speed_cap_us: Some(20_000), ..inputs() }), Some(20_000));
        let coarse = GrantInputs { speed_cap_us: Some(20_000), granted_us: 15_000, clock_step_min_us: MIN_CLOCK_STEP_US, ..inputs() };
        assert_eq!(policy.next_grant(&coarse), None, "a 5 ms clock increment waits");
        assert_eq!(policy.next_grant(&GrantInputs { speed_cap_us: Some(25_000), ..coarse }), Some(25_000));
        assert_eq!(
            policy.next_grant(&GrantInputs { pending_override_us: Some(16_000), speed_cap_us: Some(20_000), ..coarse }),
            Some(16_000),
            "an override deadline is granted exactly"
        );
        let clock = SpeedClock { speed: 0.5, wall_anchor_us: 0, sim_anchor_us: 1_000 };
        assert_eq!(clock.cap(10_000, 100), 6_100);
        assert_eq!(SpeedClock { speed: 1.0, ..clock }.cap(10_000, 100), 11_100);
    }
}
