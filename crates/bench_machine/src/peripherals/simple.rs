//! State holders for the peripherals whose behaviour belongs to later phases (spec 03 3.11): the tool changer
//! keeps its drawbar output (the change sequence is `ToolChangeProcess`, M9), the gripper its vacuum output, the
//! servo its angle from the calibration table, the feeder its advance pulses (rising edges), the sensor its
//! level.
use super::binding::PinRole;
use super::{PeripheralModel, PinValue};
use crate::state::PeripheralData;
use bench_config::definition::PeripheralDefinition;
use bench_types::SimTime;

/// State of a tool changer, gripper, servo, feeder or sensor.
#[derive(Debug, Clone)]
pub struct SimpleModel {
    id: String,
    data: PeripheralData,
    servo_table: Vec<(f64, f64)>,
    feeder_level: bool,
}

impl SimpleModel {
    /// The power-on state of `definition`.
    #[must_use]
    pub fn new(definition: &PeripheralDefinition) -> Self {
        let mut servo_table = match definition {
            PeripheralDefinition::Servo(s) => s.angle_at_duty.clone(),
            _ => Vec::new(),
        };
        servo_table.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self {
            id: definition.peripheral_id().to_owned(),
            data: PeripheralData::initial(definition),
            servo_table,
            feeder_level: false,
        }
    }
}

impl PeripheralModel for SimpleModel {
    fn save_state(&self) -> Option<Vec<u8>> {
        postcard::to_stdvec(&(&self.data, &self.feeder_level)).ok()
    }

    fn load_state(&mut self, bytes: &[u8]) -> bool {
        let Ok((data, feeder_level)) = postcard::from_bytes(bytes) else { return false };
        self.data = data;
        self.feeder_level = feeder_level;
        true
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn on_pin(&mut self, role: PinRole, value: PinValue, _now: SimTime) -> bool {
        let before = self.data.clone();
        match (role, &mut self.data) {
            (PinRole::Drawbar, PeripheralData::ToolChanger { drawbar_open, .. }) => {
                *drawbar_open = value.is_on();
            }
            (PinRole::Vacuum, PeripheralData::Gripper { vacuum_on }) => *vacuum_on = value.is_on(),
            (PinRole::ServoPwm, PeripheralData::Servo { angle_deg, duty }) => {
                #[allow(clippy::cast_possible_truncation)]
                let fraction = value.fraction() as f32;
                *duty = fraction;
                *angle_deg = interpolate(&self.servo_table, value.fraction() * 100.0);
            }
            (PinRole::FeederAdvance, PeripheralData::Feeder { advances }) => {
                let level = value.is_on();
                if level && !self.feeder_level {
                    *advances = advances.saturating_add(1);
                }
                self.feeder_level = level;
            }
            _ => {}
        }
        self.data != before
    }

    fn snapshot(&self) -> PeripheralData {
        self.data.clone()
    }
}

/// Piecewise-linear interpolation of sorted `(x, y)` points; clamps outside the range, 0 when empty.
fn interpolate(sorted: &[(f64, f64)], x: f64) -> f64 {
    let (Some(first), Some(last)) = (sorted.first(), sorted.last()) else { return 0.0 };
    if x <= first.0 {
        return first.1;
    }
    if x >= last.0 {
        return last.1;
    }
    for pair in sorted.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        if x <= x1 {
            let span = x1 - x0;
            return if span > 0.0 { y0 + (y1 - y0) * (x - x0) / span } else { y1 };
        }
    }
    last.1
}
