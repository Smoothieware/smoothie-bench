//! Grant policy hook of the simulator loop (plan 03 step 3.11; the full pacing policy is phases 02, 12 and 13).
//!
//! A board is granted `window_us` past the board time of its latest pace report, capped by the playback clock
//! at every live playback speed, never while the session is paused or the board's declarations are incomplete, and
//! never beyond the time of an input override that is not yet written (spec 01 section 1.8: inputs precede the
//! grant that lets the firmware run past them).

/// Default grant window of plan 13 AB-13b: 100 ms past the reported board time.
pub const GRANT_AHEAD_US: u64 = 100_000;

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
        if let Some(cap) = inputs.speed_cap_us {
            limit = limit.min(cap);
        }
        if let Some(pending) = inputs.pending_override_us {
            limit = limit.min(pending);
        }
        (limit > inputs.granted_us).then_some(limit)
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
        let clock = SpeedClock { speed: 0.5, wall_anchor_us: 0, sim_anchor_us: 1_000 };
        assert_eq!(clock.cap(10_000, 100), 6_100);
        assert_eq!(SpeedClock { speed: 1.0, ..clock }.cap(10_000, 100), 11_100);
    }
}
