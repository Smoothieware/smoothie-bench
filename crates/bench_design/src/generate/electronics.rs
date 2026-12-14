//! Single-board Prime pin allocation for the router generator.
use super::{blocking, DesignFinding};
use bench_config::definition::design::{ElectronicsChoice, EndstopChoice, ToolChoice};
use bench_config::definition::{AxisEnd, PinRef};
use bench_config::smoothie::{prime_catalogue, CataloguePin, PinCapability};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use ts_rs::TS;

/// Canonical wiring assignments for the active router components.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct DesignWiring {
    /// Device and signal keys to board pins.
    pub pin_assignments: BTreeMap<String, PinRef>,
}

pub(super) fn endstop_key(axis: &str, end: AxisEnd) -> String {
    format!("endstop.{axis}.{}", if end == AxisEnd::Min { "min" } else { "max" })
}

pub(super) fn spindle_key(tool: &ToolChoice, signal: &str) -> String {
    format!("tool.{}.{signal}", tool.tool_instance_id)
}

/// The board signals one head tool needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DeviceWiring {
    /// Enable and speed (or power) outputs.
    Powered,
    /// A heater output and a thermistor input.
    Extruder,
    /// Nothing: the tool is only drawn.
    None,
}

struct Need {
    key: String,
    capability: PinCapability,
    /// Empty when any free pin of the capability will do.
    preferred: &'static str,
}

pub(super) fn solve(
    electronics: &ElectronicsChoice,
    axes: &[(&str, EndstopChoice, EndstopChoice)],
    tools: (&[(&ToolChoice, DeviceWiring)], Option<&ToolChoice>),
    motion_actuators: usize,
    outputs: &[super::accessories::Output<'_>],
    findings: &mut Vec<DesignFinding>,
) -> DesignWiring {
    let mut needs = Vec::new();
    for &(axis, ref min, ref max) in axes {
        let pins = match axis {
            "x" => ["PD0", "PI3"],
            "y" => ["PI1", "PA9"],
            "z" => ["PI0", "PH15"],
            _ => continue,
        };
        for (end, choice, preferred) in [(AxisEnd::Min, min, pins[0]), (AxisEnd::Max, max, pins[1])] {
            if *choice != EndstopChoice::None {
                needs.push(Need { key: endstop_key(axis, end), capability: PinCapability::Gpio, preferred });
            }
        }
    }
    let (devices, probe) = tools;
    let mut extruders = 0;
    for &(device, wiring) in devices {
        match wiring {
            DeviceWiring::Extruder => {
                // Later extruders prefer the next heater output and thermistor channel.
                let (heater, sensor) = match extruders {
                    0 => ("PE0", "ADC1_1"),
                    1 => ("PE1", "ADC1_2"),
                    _ => ("PE2", "ADC1_3"),
                };
                extruders += 1;
                needs.extend([
                    Need { key: spindle_key(device, "heater"), capability: PinCapability::Gpio, preferred: heater },
                    Need { key: spindle_key(device, "sensor"), capability: PinCapability::Adc, preferred: sensor },
                ]);
            }
            DeviceWiring::Powered => needs.extend([
                Need { key: spindle_key(device, "enable"), capability: PinCapability::Gpio, preferred: "PI4" },
                Need { key: spindle_key(device, "speed"), capability: PinCapability::Pwm, preferred: "PWM1_2" },
            ]),
            DeviceWiring::None => {}
        }
    }
    if let Some(probe) = probe {
        needs.push(Need {
            key: spindle_key(probe, "trigger"),
            capability: PinCapability::Gpio,
            preferred: "PH6",
        });
        if super::touch_probe::is_deployable(&probe.catalogue_id) {
            needs.push(Need { key: spindle_key(probe, "deploy"), capability: PinCapability::Gpio, preferred: "" });
        }
    }

    needs.extend(outputs.iter().map(|output| Need {
        key: output.pin_key(),
        capability: PinCapability::Gpio,
        preferred: "",
    }));

    let catalogue = prime_catalogue();
    let mut taken: BTreeSet<_> = ["PH13", "PH12", "PD6", "PD5"].into_iter().map(str::to_owned).collect();
    for (step, dir) in
        bench_config::smoothie::generate::ACTUATOR_PINS.into_iter().take(motion_actuators + extruders)
    {
        taken.extend([step.to_owned(), dir.to_owned()]);
    }
    let mut pin_assignments = BTreeMap::new();
    for need in &needs {
        if let Some(pin) = electronics.pin_assignments.get(&need.key) {
            let identity = pin.parse_name().ok().map(|name| name.identity());
            let entry = catalogue.iter().find(|entry| Some(&entry.name) == identity.as_ref());
            // Preserve a board prefix only if it denotes the selected single board; the generated definition
            // keeps relative pins so it can also be saved before the board exists.
            let valid_board =
                pin.board.as_ref().is_none_or(|board| electronics.board_ids.first() == Some(board));
            let valid = valid_board && entry.is_some_and(|entry| available(entry, need, &taken));
            if valid {
                if let Some(entry) = entry {
                    reserve(entry, &mut taken);
                    pin_assignments.insert(need.key.clone(), PinRef::new(&pin.pin));
                }
            } else {
                findings.push(blocking(
                    "WIZ_PIN_INVALID",
                    "electronics",
                    &need.key,
                    format!(
                        "Pin {} is incompatible, reserved or already in use for {}.",
                        pin.to_text(),
                        need.key
                    ),
                ));
            }
        }
    }
    if electronics.auto_assign {
        for need in needs.iter().filter(|need| !electronics.pin_assignments.contains_key(&need.key)) {
            let entry = catalogue
                .iter()
                .find(|entry| entry.name == need.preferred && available(entry, need, &taken))
                .or_else(|| {
                    catalogue.iter().find(|entry| {
                        (entry.capability != PinCapability::Gpio || entry.function.starts_with('G'))
                            && available(entry, need, &taken)
                    })
                });
            if let Some(entry) = entry {
                reserve(entry, &mut taken);
                pin_assignments.insert(need.key.clone(), PinRef::new(&entry.name));
            }
        }
    }
    for need in needs {
        if !pin_assignments.contains_key(&need.key) && !electronics.pin_assignments.contains_key(&need.key) {
            findings.push(blocking(
                "WIZ_PIN_UNASSIGNED",
                "electronics",
                &need.key,
                format!("Assign a compatible Prime board pin for {}.", need.key),
            ));
        }
    }
    DesignWiring { pin_assignments }
}

fn available(pin: &CataloguePin, need: &Need, taken: &BTreeSet<String>) -> bool {
    pin.capability == need.capability
        && !taken.contains(&pin.name)
        && pin.gpio.as_ref().is_none_or(|gpio| !taken.contains(gpio))
}

fn reserve(pin: &CataloguePin, taken: &mut BTreeSet<String>) {
    taken.insert(pin.name.clone());
    if let Some(gpio) = &pin.gpio {
        taken.insert(gpio.clone());
    }
}
