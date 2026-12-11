//! Spindle speed model (spec 05 5.4.3 "Spindle spin-up"): the board's commanded speed is the target; the
//! effective speed ramps linearly from its value at the change to the target over `spin_up_s`.
use bench_types::SimTime;

/// Spindle state seen by the milling process.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SpindleState {
    target_rpm: f64,
    start_rpm: f64,
    since: SimTime,
    spin_up_s: f64,
}

impl SpindleState {
    /// A stopped spindle ramping over `spin_up_s` seconds.
    #[must_use]
    pub fn new(spin_up_s: f64) -> Self {
        Self { target_rpm: 0.0, start_rpm: 0.0, since: SimTime(0), spin_up_s: spin_up_s.max(0.0) }
    }

    /// Records the commanded speed at `time` (a change starts a new ramp from the current effective speed).
    pub fn command(&mut self, time: SimTime, rpm: f64) {
        let rpm = rpm.max(0.0);
        if (rpm - self.target_rpm).abs() > 1e-6 {
            self.start_rpm = self.effective(time);
            self.target_rpm = rpm;
            self.since = time;
        }
    }

    /// Commanded speed, rpm.
    #[must_use]
    pub fn target(&self) -> f64 {
        self.target_rpm
    }

    /// Whether the spindle is commanded on.
    #[must_use]
    pub fn on(&self) -> bool {
        self.target_rpm > 0.0
    }

    /// Effective speed at `time`, rpm.
    #[must_use]
    pub fn effective(&self, time: SimTime) -> f64 {
        if self.spin_up_s <= 0.0 {
            return self.target_rpm;
        }
        #[allow(clippy::cast_precision_loss)]
        let elapsed = time.0.saturating_sub(self.since.0) as f64 * 1e-6;
        let f = (elapsed / self.spin_up_s).clamp(0.0, 1.0);
        self.start_rpm + (self.target_rpm - self.start_rpm) * f
    }

    /// Whether the effective speed at `time` is at least 90 percent of the target (and the spindle is on).
    #[must_use]
    pub fn at_speed(&self, time: SimTime) -> bool {
        self.on() && self.effective(time) >= 0.9 * self.target_rpm
    }
}
