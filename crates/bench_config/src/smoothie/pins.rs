//! SmoothieV2 pin syntax (re-exported from [`crate::pin_syntax`]) and the Prime board pin catalogue read from the
//! pinned firmware's `pins.md` (shipped as `crates/bench_config/data/pins.md`, spec 08 8.11).
//!
//! The catalogue lists the pins a snippet placeholder may take: the ADC1 thermistor channels and hardware PWM
//! channels of the first table, the "Prime Board builtins" (SSRs, heaters, fans, endstops, probe, stepper pins)
//! and the gadgeteer header GPIOs. ADC3 channels are board voltages the emulation does not support (spec 13.8).
pub use crate::pin_syntax::{PinSignal, Pull, SmoothiePin};

use super::reader::ConfigDocument;
use super::typed::pin_identity;
use serde::Serialize;

const PINS_MD: &str = include_str!("../../data/pins.md");

/// What a catalogue pin can be used as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PinCapability {
    /// A GPIO (`PE0`).
    Gpio,
    /// A hardware PWM channel (`PWM1_1`).
    Pwm,
    /// An ADC1 thermistor channel (`ADC1_1`).
    Adc,
}

/// One pin of the Prime board catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CataloguePin {
    /// The name to write in `config.ini` (`PE0`, `PWM1_2`, `ADC1_1`).
    pub name: String,
    /// The GPIO behind a PWM or ADC channel (`PE11` for `PWM1_2`).
    pub gpio: Option<String>,
    /// Function or header position from `pins.md` (`Hotend1`, `GD 7`).
    pub function: String,
    /// Capability.
    pub capability: PinCapability,
}

fn cells(line: &str) -> Option<Vec<&str>> {
    let inner = line.trim().strip_prefix('|')?.strip_suffix('|')?;
    Some(inner.split('|').map(str::trim).collect())
}

fn gpio_name(text: &str) -> Option<String> {
    let name = text.split_whitespace().next()?;
    let pin = SmoothiePin::parse(name).ok()?;
    matches!(pin.signal, PinSignal::Gpio { .. }).then(|| pin.identity())
}

/// The Prime board catalogue, in `pins.md` order, without duplicates by name.
#[must_use]
pub fn prime_catalogue() -> Vec<CataloguePin> {
    let mut out: Vec<CataloguePin> = Vec::new();
    let mut heading = "";
    let mut first_table = true;
    for line in PINS_MD.lines() {
        if let Some(title) = line.strip_prefix('#') {
            heading = title.trim_start_matches('#').trim();
            first_table = false;
            continue;
        }
        let Some(row) = cells(line) else { continue };
        if row.len() < 3 || row[0].starts_with('-') || row.iter().all(|c| c.is_empty()) {
            continue;
        }
        let entry = if first_table {
            let capability = if row[0].starts_with("ADC1_") {
                PinCapability::Adc
            } else if row[0].starts_with("PWM") {
                PinCapability::Pwm
            } else {
                continue;
            };
            let gpio = gpio_name(row[1].split('_').next().unwrap_or_default());
            CataloguePin { name: row[0].to_owned(), gpio, function: row[2].to_owned(), capability }
        } else if heading == "Prime Board builtins" {
            let Some(name) = gpio_name(row[1]) else { continue };
            CataloguePin { name, gpio: None, function: row[0].to_owned(), capability: PinCapability::Gpio }
        } else if heading.len() == 2 && heading.starts_with('G') {
            let Some(name) = gpio_name(row[1]) else { continue };
            CataloguePin {
                name,
                gpio: None,
                function: format!("{heading} {} {}", row[0], row[2]).trim().to_owned(),
                capability: PinCapability::Gpio,
            }
        } else {
            continue;
        };
        if !out.iter().any(|known| known.name == entry.name) {
            out.push(entry);
        }
    }
    out
}

/// One pin-typed value of a config document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigPinUse {
    /// Comparison identity of the pin.
    pub pin: String,
    /// Section, with the instance for instanced sections (`switch spindle`).
    pub section: String,
    /// Key.
    pub key: String,
}

/// Every pin-typed effective value of a section the bench reads.
#[must_use]
pub fn pin_uses(document: &ConfigDocument) -> Vec<ConfigPinUse> {
    let mut out = Vec::new();
    for spec in super::keys::KNOWN_SECTIONS {
        let maps: Vec<_> = if spec.instanced {
            document
                .sub_sections(spec.name)
                .into_iter()
                .map(|(instance, map)| (format!("{} {instance}", spec.name), map))
                .collect()
        } else {
            document.section(spec.name).into_iter().map(|map| (spec.name.to_owned(), map)).collect()
        };
        for (section, map) in maps {
            for (key, located) in &map {
                let is_pin = spec
                    .keys
                    .iter()
                    .chain(spec.common_keys)
                    .any(|(known, kind)| known == key && *kind == super::keys::KeyType::Pin);
                if let Some(pin) = is_pin.then(|| pin_identity(&located.value)).flatten() {
                    out.push(ConfigPinUse { pin, section: section.clone(), key: key.clone() });
                }
            }
        }
    }
    out
}

/// Pin identities `document` allocates.
#[must_use]
pub fn allocated_pins(document: &ConfigDocument) -> Vec<String> {
    let mut out = Vec::new();
    for used in pin_uses(document) {
        if !out.contains(&used.pin) {
            out.push(used.pin);
        }
    }
    out
}

/// Catalogue pins with `capability` that `document` does not allocate (directly or through a PWM/ADC channel's
/// GPIO) and that are not in `also_taken` (for example pins from `Declare` records).
#[must_use]
pub fn free_pins(
    document: &ConfigDocument,
    capability: PinCapability,
    also_taken: &[String],
) -> Vec<CataloguePin> {
    let catalogue = prime_catalogue();
    let mut taken = allocated_pins(document);
    taken.extend(also_taken.iter().cloned());
    let via_channel: Vec<String> =
        catalogue.iter().filter(|pin| taken.contains(&pin.name)).filter_map(|pin| pin.gpio.clone()).collect();
    taken.extend(via_channel);
    catalogue
        .into_iter()
        .filter(|pin| pin.capability == capability)
        .filter(|pin| {
            !taken.contains(&pin.name) && !pin.gpio.as_ref().is_some_and(|gpio| taken.contains(gpio))
        })
        .collect()
}
