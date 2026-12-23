//! Constrained travel between the seat and the end of the jaws or pull stud.
//! Axis signs here are in programmed rack coordinates, after carrier motion.
use super::{first, Machine, ToolChangerDefinition, WarningSeverity, SLOT_TOLERANCE_MM};
use glam::DVec3;

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Engagement {
    pub(crate) slot: usize,
    constraint: Constraint,
    blocked: bool,
    previous: DVec3,
}

// Postcard encodes these first two discriminants as the former false/true
// withdrawal flag, preserving existing checkpoints.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
enum Constraint {
    Jaws,
    Stud,
    Approach,
}

/// Clip a complete motion interval to the open interior of a clearance box.
/// A tangent on the clearance plane itself is safe.
fn crossing(a: DVec3, b: DVec3, half: DVec3) -> Option<(DVec3, DVec3)> {
    let (mut enter, mut exit) = (0.0_f64, 1.0_f64);
    for i in 0..3 {
        let travel = b[i] - a[i];
        if travel == 0.0 {
            if a[i].abs() >= half[i] {
                return None;
            }
            continue;
        }
        let start = (-half[i] - a[i]) / travel;
        let end = (half[i] - a[i]) / travel;
        enter = enter.max(start.min(end));
        exit = exit.min(start.max(end));
        if enter >= exit {
            return None;
        }
    }
    Some((a.lerp(b, enter), a.lerp(b, exit)))
}

impl Machine {
    pub(crate) fn fork_position(&self) -> Option<DVec3> {
        let rack = first(&self.def.peripherals)?;
        rack.fork?;
        self.rack_point(rack)
    }

    /// The pilot has an upward-facing pull stud and jaws open towards -Y.
    /// Use the same clear planes on entry as on exit, in the moving rack frame.
    fn approach_fork(&mut self, from: DVec3, to: DVec3) {
        let Some(rack) = first(&self.def.peripherals) else { return };
        let Some(fork) = rack.fork else { return };
        let loaded = self.state.active_tool.is_some();
        let radial = rack.slot_tolerance_mm.unwrap_or(SLOT_TOLERANCE_MM);
        let mut hit = None;
        for (index, slot) in rack.slots.iter().enumerate() {
            let stored = self.atc.slots[index].is_some();
            if !stored && !loaded {
                continue;
            }
            let seat = DVec3::from_array(slot.position_mm);
            let start = from - seat;
            let end = to - seat;
            // A stored assembly extends above the jaws. A bare fork only
            // constrains the flange as it passes the groove height.
            let height = if stored { fork.withdraw_mm } else { fork.axial_mm + 5.0 };
            let half = DVec3::new(fork.escape_mm, fork.escape_mm, height);
            let Some((a, b)) = crossing(start, end, half) else { continue };
            let aligned = |p: DVec3| {
                if stored {
                    !loaded && self.atc.open && self.atc.stroke.is_none() && p.x.hypot(p.y) <= radial + 1e-9 && p.z >= -fork.axial_mm
                } else {
                    p.x.abs() <= radial + 1e-9 && p.z.abs() <= fork.axial_mm + 1e-9 && p.y <= radial
                }
            };
            if aligned(a) && aligned(b) && !self.spindle_on() {
                continue;
            }
            let distance = start.distance_squared(a);
            if hit.is_none_or(|(nearest, _, _)| distance < nearest) {
                hit = Some((distance, index, start));
            }
        }
        if let Some((_, slot, previous)) = hit {
            let id = rack.peripheral_id.clone();
            let message = format!("{}: obstructed approach. Stop and back out along the entry path", rack.slots[slot].slot_id);
            self.atc.engagement = Some(Engagement { slot, constraint: Constraint::Approach, blocked: true, previous });
            self.update_tool_state(self.state.time);
            self.atc_warn("ATC_INTERFERENCE", WarningSeverity::Problem, &id, message);
        }
    }

    pub(super) fn engage_fork(&mut self, rack: &ToolChangerDefinition, slot: usize, withdrawing: bool) {
        if rack.fork.is_none() {
            return;
        }
        let Some(tip) = self.rack_point(rack) else { return };
        self.atc.engagement = Some(Engagement {
            slot,
            constraint: if withdrawing { Constraint::Stud } else { Constraint::Jaws },
            blocked: false,
            previous: tip - DVec3::from_array(rack.slots[slot].position_mm),
        });
    }

    pub(super) fn fork_recovery(&self) -> Option<&'static str> {
        let contact = self.atc.engagement.filter(|contact| contact.blocked)?;
        Some(match contact.constraint {
            Constraint::Approach => "Stop the spindle and back out along the entry path before cycling the drawbar",
            Constraint::Stud | Constraint::Jaws => "Stop the spindle and return to the seat before cycling the drawbar",
        })
    }

    pub(crate) fn follow_fork(&mut self, previous: Option<DVec3>) {
        let Some(mut contact) = self.atc.engagement else {
            if let Some(from) = previous {
                if let Some(to) = self.fork_position().filter(|to| *to != from) {
                    self.approach_fork(from, to);
                }
            }
            return;
        };
        let Some(rack) = first(&self.def.peripherals) else { return };
        let Some(fork) = rack.fork else { return };
        let Some(tip) = self.rack_point(rack) else { return };
        let slot = &rack.slots[contact.slot];
        let offset = tip - DVec3::from_array(slot.position_mm);
        let radial = rack.slot_tolerance_mm.unwrap_or(SLOT_TOLERANCE_MM);
        let centred = |p: DVec3| p.x.hypot(p.y) <= radial + 1e-9;
        let level = |p: DVec3| p.z.abs() <= fork.axial_mm + 1e-9;
        if contact.constraint == Constraint::Approach {
            // Return samples need not land exactly on the previous sample.
            // Check the whole retreat against the last unobstructed point.
            let start = previous.unwrap_or(tip) - DVec3::from_array(slot.position_mm);
            let step = offset - start;
            let length = step.length_squared();
            let along = if length > 0.0 {
                ((contact.previous - start).dot(step) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            if !self.spindle_on() && (start + step * along).distance(contact.previous) <= 1e-8 {
                self.atc.engagement = None;
                self.update_tool_state(self.state.time);
            }
            return;
        }
        if contact.blocked {
            // Recover only by backing up to the original seat. Passing through
            // an obstruction cannot turn a failed exchange into a usable tool.
            if centred(offset) && level(offset) && !self.spindle_on() {
                contact.blocked = false;
                contact.previous = offset;
                self.atc.engagement = Some(contact);
            }
            return;
        }
        let travel = |p: DVec3| if contact.constraint == Constraint::Stud { p.z } else { -p.y };
        let limit = if contact.constraint == Constraint::Stud { fork.withdraw_mm } else { fork.escape_mm };
        // Clip at the first clear point, even when a Fast move ends beyond it.
        // Each allowed corridor is convex, so checking both endpoints suffices.
        let clear = travel(offset) >= limit;
        let end = if clear {
            let from = travel(contact.previous);
            contact.previous.lerp(offset, (limit - from) / (travel(offset) - from))
        } else {
            offset
        };
        let aligned = if contact.constraint == Constraint::Stud {
            centred(end) && end.z >= -fork.axial_mm
        } else {
            level(end) && end.x.abs() <= radial && end.y <= radial
        };
        contact.previous = offset;
        if !aligned {
            let id = rack.peripheral_id.clone();
            let obstacle = if contact.constraint == Constraint::Stud { "pull stud" } else { "fork jaws" };
            let message = format!("{}: motion crosses the {obstacle}. Stop and reseat before continuing", slot.slot_id);
            contact.blocked = true;
            self.atc.engagement = Some(contact);
            self.atc_warn("ATC_INTERFERENCE", WarningSeverity::Problem, &id, message);
        } else if clear {
            self.atc.engagement = None;
            self.update_tool_state(self.state.time);
        } else {
            self.atc.engagement = Some(contact);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_traverse_crossing_a_pocket_with_both_ends_clear() {
        let half = DVec3::new(35.0, 35.0, 49.0);
        let x = DVec3::X * 80.0;
        let (entry, exit) = crossing(-x, x, half).unwrap();
        assert_eq!((entry.x, exit.x), (-35.0, 35.0));
        let clear = DVec3::Z * half.z;
        assert!(crossing(clear - x, clear + x, half).is_none());
    }
}
