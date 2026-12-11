//! Reduced pick and place (spec 05 5.9): feeders hold point parts, a vacuum nozzle picks the part at a
//! feeder's pick position and releasing the vacuum places it at the nozzle tip. Parts have no shape, mass or
//! collision; placement is compared only with the gripper's declared targets.
use crate::machine::Machine;
use crate::state::PeripheralData;
use bench_config::definition::PeripheralDefinition;
use bench_types::warning::WarningSeverity;
use bench_types::SimTime;
use glam::{DQuat, DVec3};

/// Lateral pick tolerance, mm.
pub const PICK_TOLERANCE_MM: f64 = 1.0;
/// Vertical pick tolerance, mm.
pub const PICK_HEIGHT_TOLERANCE_MM: f64 = 0.5;

/// A release within this lateral distance of a target is judged against it, mm.
pub const TARGET_SEARCH_MM: f64 = 5.0;

/// Overlap below this is a touch, not a collision, mm.
pub const BODY_TOUCH_MM: f64 = 0.01;

/// One feeder's content.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FeederStock {
    /// Feeder peripheral id.
    pub feeder_id: String,
    /// Parts left.
    pub remaining: u32,
    /// From when the next part is at the pick position; `None` until the feeder is advanced.
    pub ready_at: Option<SimTime>,
    /// Advance pulses already taken into account.
    pub advances_seen: u64,
}

/// A released part.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PlacedPart {
    /// Feeder it came from.
    pub feeder_id: String,
    /// Where the nozzle tip was at release, machine frame, mm.
    pub position_mm: DVec3,
    /// Rotation about Z since the pick, degrees.
    pub yaw_deg: f64,
    /// When it was released.
    pub at: SimTime,
}

/// Parts of the machine.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct PartsState {
    /// Every feeder.
    pub feeders: Vec<FeederStock>,
    /// Per gripper id: the feeder of the part held.
    pub held: Vec<(String, String)>,
    /// Per gripper id: the tool orientation when its part was picked.
    pub picked_at: Vec<(String, DQuat)>,
    /// Released parts in release order.
    pub placed: Vec<PlacedPart>,
    /// Grippers whose vacuum was on at the last update.
    pub vacuum: Vec<String>,
    /// Grippers whose held part currently overlaps a released one.
    pub colliding: Vec<String>,
}

impl PartsState {
    /// Full feeders, empty nozzles.
    #[must_use]
    pub fn new(peripherals: &[PeripheralDefinition]) -> Self {
        let feeders = peripherals
            .iter()
            .filter_map(|p| match p {
                PeripheralDefinition::Feeder(f) => Some(FeederStock {
                    feeder_id: f.peripheral_id.clone(),
                    remaining: f.part_count,
                    ready_at: Some(SimTime(0)),
                    advances_seen: 0,
                }),
                _ => None,
            })
            .collect();
        Self { feeders, ..Self::default() }
    }
}

impl Machine {
    /// Follows feeder advance and vacuum changes at `time`.
    pub(crate) fn update_parts(&mut self, time: SimTime) {
        let mut vacuum_changes = Vec::new();
        for peripheral in &self.state.peripherals {
            match peripheral.data {
                PeripheralData::Feeder { advances } => {
                    let advances = u64::from(advances);
                    let delay = self.def.peripherals.iter().find_map(|p| match p {
                        PeripheralDefinition::Feeder(f) if f.peripheral_id == peripheral.peripheral_id => {
                            Some((f.advance_s.max(0.0) * 1e6) as u64)
                        }
                        _ => None,
                    });
                    let stock = self.state.parts.feeders.iter_mut();
                    if let Some(stock) = stock.into_iter().find(|s| s.feeder_id == peripheral.peripheral_id) {
                        if advances > stock.advances_seen {
                            stock.advances_seen = advances;
                            stock.ready_at = Some(SimTime(time.0 + delay.unwrap_or(0)));
                        }
                    }
                }
                PeripheralData::Gripper { vacuum_on }
                    if vacuum_on != self.state.parts.vacuum.contains(&peripheral.peripheral_id) =>
                {
                    vacuum_changes.push((peripheral.peripheral_id.clone(), vacuum_on));
                }
                _ => {}
            }
        }
        for (gripper, on) in vacuum_changes {
            if on {
                self.state.parts.vacuum.push(gripper.clone());
                self.pick(&gripper, time);
            } else {
                self.state.parts.vacuum.retain(|g| *g != gripper);
                self.release(&gripper, time);
            }
        }
    }

    /// Reports a held part entering a released one. A part is a cube of its feeder's `part_width_mm` centred on
    /// the nozzle tip; parts of unknown width never collide.
    pub(crate) fn check_held_collisions(&mut self) {
        if self.state.parts.held.is_empty() {
            self.state.parts.colliding.clear();
            return;
        }
        let tip = self.state.tool_pose.translation;
        let width = |feeder: &str| {
            self.def.peripherals.iter().find_map(|p| match p {
                PeripheralDefinition::Feeder(f) if f.peripheral_id == feeder => f.part_width_mm,
                _ => None,
            })
        };
        let hits: Vec<String> = self
            .state
            .parts
            .held
            .iter()
            .filter(|(_, feeder)| {
                let Some(held) = width(feeder) else { return false };
                self.state.parts.placed.iter().any(|part| {
                    let Some(other) = width(&part.feeder_id) else { return false };
                    let reach = f64::midpoint(held, other) - BODY_TOUCH_MM;
                    (tip - part.position_mm).abs().max_element() < reach
                })
            })
            .map(|(gripper, _)| gripper.clone())
            .collect();
        for gripper in &hits {
            if !self.state.parts.colliding.contains(gripper) {
                let message = "the held part hit a released part".to_owned();
                self.warn("PNP_BODY_COLLISION", WarningSeverity::Caution, Some(gripper.clone()), message);
            }
        }
        self.state.parts.colliding = hits;
    }

    fn pick(&mut self, gripper: &str, time: SimTime) {
        let tip = self.state.tool_pose.translation;
        let feeder = self.def.peripherals.iter().find_map(|p| match p {
            PeripheralDefinition::Feeder(f) => {
                let off = tip - DVec3::from_array(f.pick_position_mm);
                (off.truncate().length() <= PICK_TOLERANCE_MM && off.z.abs() <= PICK_HEIGHT_TOLERANCE_MM)
                    .then(|| (f.peripheral_id.clone(), f.advance_pin.is_some(), f.part_width_mm))
            }
            _ => None,
        });
        let subject = Some(gripper.to_owned());
        let jaws = self.def.peripherals.iter().find_map(|p| match p {
            PeripheralDefinition::Gripper(g) if g.peripheral_id == gripper => g.jaw_range_mm,
            _ => None,
        });
        let fits = |width: Option<f64>| {
            jaws.zip(width).is_none_or(|([min, max], width)| (min..=max).contains(&width))
        };
        let Some((id, needs_advance, _)) = feeder.filter(|(_, _, width)| fits(*width)) else {
            let (code, message) = if jaws.is_some() {
                ("PNP_GRIPPER_EMPTY_CLOSE", "gripper closed with no part its jaws can hold")
            } else {
                ("PNP_PICK_MISSED", "vacuum on with no part below the nozzle")
            };
            self.warn(code, WarningSeverity::Caution, subject, message.to_owned());
            return;
        };
        let Some(stock) = self.state.parts.feeders.iter_mut().find(|s| s.feeder_id == id) else { return };
        if stock.remaining == 0 {
            let message = format!("feeder {id} is empty");
            self.warn("PNP_FEEDER_EMPTY", WarningSeverity::Problem, subject, message);
        } else if stock.ready_at.is_none_or(|ready| ready > time) {
            let message = format!("feeder {id} has not advanced to the next part");
            self.warn("PNP_FEEDER_NOT_ADVANCED", WarningSeverity::Caution, subject, message);
        } else {
            stock.remaining -= 1;
            if needs_advance {
                stock.ready_at = None;
            }
            let rotation = self.state.tool_pose.rotation;
            self.state.parts.picked_at.retain(|(g, _)| g != gripper);
            self.state.parts.picked_at.push((gripper.to_owned(), rotation));
            self.state.parts.held.push((gripper.to_owned(), id));
        }
    }

    fn release(&mut self, gripper: &str, time: SimTime) {
        let held = &mut self.state.parts.held;
        let Some(index) = held.iter().position(|(g, _)| g == gripper) else { return };
        let (_, feeder_id) = held.remove(index);
        let pose = &self.state.tool_pose;
        let (position_mm, rotation) = (pose.translation, pose.rotation);
        let picked = self.state.parts.picked_at.iter().find(|(g, _)| g == gripper);
        let yaw_deg = picked.map_or(0.0, |(_, at_pick)| yaw_since(*at_pick, rotation));
        self.state.parts.placed.push(PlacedPart { feeder_id, position_mm, yaw_deg, at: time });
        self.judge_placement(gripper, position_mm, yaw_deg);
    }

    /// Compares a release with the nearest declared target of the gripper (spec 05 5.9).
    fn judge_placement(&mut self, gripper: &str, released: DVec3, yaw_deg: f64) {
        let Some(declared) = self.def.peripherals.iter().find_map(|p| match p {
            PeripheralDefinition::Gripper(g) if g.peripheral_id == gripper => Some(g),
            _ => None,
        }) else {
            return;
        };
        let (tolerance, max_drop) = (declared.place_tolerance_mm, declared.max_drop_mm);
        let nearest = declared
            .place_targets_mm
            .iter()
            .map(|target| released - DVec3::from_array(*target))
            .enumerate()
            .min_by(|a, b| a.1.truncate().length().total_cmp(&b.1.truncate().length()));
        let Some((index, off)) = nearest.filter(|(_, off)| off.truncate().length() <= TARGET_SEARCH_MM)
        else {
            return;
        };
        let turned = declared.place_target_yaws_deg.get(index).map(|wanted| angle_error(yaw_deg, *wanted));
        let turned = turned.filter(|error| *error > declared.place_yaw_tolerance_deg);
        let lateral = off.truncate().length();
        if lateral > tolerance {
            let message = format!("part released {lateral:.3} mm beside its target");
            self.warn("PNP_PLACE_OFFSET", WarningSeverity::Caution, Some(gripper.to_owned()), message);
        }
        if let Some(error) = turned {
            let message = format!("part released {error:.2} degrees off its target rotation");
            self.warn("PNP_PLACE_OFFSET", WarningSeverity::Caution, Some(gripper.to_owned()), message);
        }
        if off.z > max_drop {
            let message = format!("part released {:.2} mm above its target", off.z);
            self.warn("PNP_DROP_HEIGHT", WarningSeverity::Caution, Some(gripper.to_owned()), message);
        }
    }
}

/// Rotation about Z between two tool orientations, degrees in -180 to 180.
fn yaw_since(from: DQuat, to: DQuat) -> f64 {
    let x = (to * from.inverse()) * DVec3::X;
    x.y.atan2(x.x).to_degrees()
}

/// Smallest angle between two rotations about Z, degrees.
fn angle_error(actual: f64, wanted: f64) -> f64 {
    let difference = (actual - wanted).rem_euclid(360.0);
    difference.min(360.0 - difference)
}

#[cfg(test)]
mod tests {
    use super::{angle_error, yaw_since};
    use glam::DQuat;

    #[test]
    fn rotation_error_wraps_around_the_circle() {
        let from = DQuat::from_rotation_z(170_f64.to_radians());
        let to = DQuat::from_rotation_z(-170_f64.to_radians());
        assert!((yaw_since(from, to) - 20.0).abs() < 1e-9);
        assert!((angle_error(-179.0, 179.0) - 2.0).abs() < 1e-9);
        assert!(angle_error(360.0, 0.0) < 1e-9);
    }
}
