//! The firmware sigma-delta modulator. While the output direction stays the
//! same the accumulator is linear, so a switch can schedule its next edge
//! without waking the board clock at every 2 kHz tick.
pub const PERIOD_US: u64 = 500;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SdState {
    acc: i32,
    dir: bool,
    pub out: bool,
}

impl SdState {
    /// Number of ticks before the next possible output transition.
    pub fn ticks_to_change(self, pwm: i32) -> Option<i32> {
        match pwm {
            0 => self.out.then_some(1),
            255 => (!self.out).then_some(1),
            1..=254 if self.dir != self.out => Some(1),
            1..=254 => {
                let (distance, speed) = if self.dir { (self.acc, 256 - pwm) } else { (128 - self.acc, pwm) };
                Some((distance.max(1) + speed - 1) / speed)
            }
            _ => None,
        }
    }

    /// Advance up to and including the first transition. Callers split longer intervals at that edge.
    pub fn advance(&mut self, pwm: i32, ticks: i32) {
        match pwm {
            0 => self.out = false,
            255 => self.out = true,
            1..=254 => {
                if self.dir {
                    self.acc -= ticks * (256 - pwm);
                    self.dir = self.acc > 0;
                } else {
                    self.acc += ticks * pwm;
                    self.dir = self.acc >= 128;
                }
                self.out = self.dir;
            }
            _ => {}
        }
    }
}
