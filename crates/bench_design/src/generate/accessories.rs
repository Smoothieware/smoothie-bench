//! Accessories that the generator writes as board wiring: fans and switched relay loads. Both become a
//! firmware `[switch]` on their own output pin. Every other accessory is only drawn.
use super::DesignFinding;
use crate::CatalogueMapping;
use bench_config::definition::design::AccessoryPlacement;
use bench_config::definition::{FanDefinition, PeripheralDefinition, RelayDefinition, RelayPurpose};
use bench_config::MachineDefinition;
use bench_types::LinkId;

/// Full-duty speed assumed for a fan; the catalogue records no fan curve.
const FAN_MAX_RPM: f64 = 3000.0;

/// One accessory that needs an output pin.
pub(super) struct Output<'a> {
    pub placement: &'a AccessoryPlacement,
    pub name: String,
    pub mapping: CatalogueMapping,
}

impl Output<'_> {
    /// Whether accessories of this mapping are wired by the generator.
    pub(super) fn handles(mapping: CatalogueMapping) -> bool {
        matches!(mapping, CatalogueMapping::Fan | CatalogueMapping::Relay)
    }

    /// Key of the output pin in the design wiring.
    pub(super) fn pin_key(&self) -> String {
        format!("accessory.{}.output", self.placement.instance_id)
    }
}

fn purpose(catalogue_id: &str) -> RelayPurpose {
    match catalogue_id {
        "coolant_tank_pump" => RelayPurpose::Coolant,
        "vacuum_pump" => RelayPurpose::VacuumPump,
        "dust_collector" => RelayPurpose::DustCollector,
        "led_strips" => RelayPurpose::Lights,
        _ => RelayPurpose::Other,
    }
}

/// Adds a fan or relay peripheral for every output that received a pin; a missing pin was already reported
/// by the pin solver.
pub(super) fn install(
    definition: &mut MachineDefinition,
    outputs: &[Output<'_>],
    wiring: &super::electronics::DesignWiring,
    findings: &mut Vec<DesignFinding>,
) {
    for output in outputs {
        let Some(pin) = wiring.pin_assignments.get(&output.pin_key()) else { continue };
        let peripheral_id = output.placement.instance_id.clone();
        let name = output.name.clone();
        let link = LinkId::new(output.placement.parent_link.as_str());
        let attached_to = definition.tree.links.iter().any(|row| row.link_id == link).then_some(link);
        if definition.peripherals.iter().any(|row| row.peripheral_id() == peripheral_id) {
            findings.push(super::blocking(
                "WIZ_ACCESSORY_ID",
                "accessories",
                &peripheral_id,
                format!("Another part of the machine is already called {peripheral_id}."),
            ));
            continue;
        }
        definition.peripherals.push(if output.mapping == CatalogueMapping::Fan {
            PeripheralDefinition::Fan(FanDefinition {
                peripheral_id,
                name,
                attached_to,
                pwm_pin: pin.clone(),
                max_rpm: FAN_MAX_RPM,
            })
        } else {
            PeripheralDefinition::Relay(RelayDefinition {
                peripheral_id,
                name,
                attached_to,
                output_pin: pin.clone(),
                purpose: purpose(&output.placement.catalogue_id),
            })
        });
    }
}
