//! Declaration text parsing (spec 02 section 2.7.1).
use crate::event::{
    ActuatorDeclaration, BenchEventKind, PinDeclaration, PinDirection, PwmChannel, ThermalChannelDeclaration,
    ThermalChannelIndex,
};
use bench_types::{ActuatorId, PinIndex};

/// Result of parsing one `Declare` record.
#[derive(Debug, Default)]
pub struct Declared {
    /// Events for the lines that parsed, in order.
    pub events: Vec<BenchEventKind>,
    /// Lines that did not parse (text kept for the warning).
    pub bad: Vec<String>,
    /// Lines with an unknown letter (counted and ignored).
    pub unknown: u32,
}

/// Parses `text`; a text that does not end in a line end is entirely bad.
#[must_use]
pub fn parse(text: &str, thermal_count: &mut u8) -> Declared {
    let mut out = Declared::default();
    if !text.ends_with('\n') {
        out.bad.push(text.to_string());
        return out;
    }
    for line in text.lines() {
        let fields: Vec<&str> = line.split(' ').collect();
        let parsed = match fields.first().copied() {
            Some("R") if fields.len() == 1 => {
                *thermal_count = 0;
                Some(BenchEventKind::DeclarationsReset)
            }
            Some("A") => actuator(&fields),
            Some("N") => pin(&fields),
            Some("C") if fields.len() == 3 => {
                let channel = ThermalChannelIndex(*thermal_count);
                *thermal_count = thermal_count.saturating_add(1);
                Some(BenchEventKind::ThermalChannelDeclared(Box::new(ThermalChannelDeclaration {
                    channel,
                    sensor: fields[1].into(),
                    heater_pin: fields[2].into(),
                })))
            }
            Some("W") if fields.len() == 3 => fields[1]
                .parse::<u8>()
                .ok()
                .filter(|c| *c < 8)
                .map(|c| BenchEventKind::PwmDeclared { channel: PwmChannel(c), name: fields[2].into() }),
            Some("R" | "C" | "W") => None,
            Some(_) if line.is_empty() => continue,
            Some(_) => {
                out.unknown += 1;
                continue;
            }
            None => continue,
        };
        match parsed {
            Some(event) => out.events.push(event),
            None => out.bad.push(line.to_string()),
        }
    }
    out
}

fn actuator(fields: &[&str]) -> Option<BenchEventKind> {
    if fields.len() != 7 {
        return None;
    }
    let letter = fields[1].chars().next().filter(|_| fields[1].len() == 1)?;
    let slot = "xyzabc".find(letter)?;
    let dir_inverted = match fields[5] {
        "0" => false,
        "1" => true,
        _ => return None,
    };
    Some(BenchEventKind::ActuatorDeclared(Box::new(ActuatorDeclaration {
        actuator: ActuatorId(u8::try_from(slot).ok()?),
        axis_letter: letter,
        name: fields[2].into(),
        step_pin: pin_index(fields[3])?,
        dir_pin: pin_index(fields[4])?,
        dir_inverted,
        steps_per_mm: fields[6].parse().ok().filter(|v: &f64| v.is_finite())?,
    })))
}

/// `PA0` to `PK15`, or `P<port>.<pin>` (LPC1768 boards), numbered `port * 32 + pin`.
fn pin_index(text: &str) -> Option<PinIndex> {
    let Some((port, pin)) = text.strip_prefix('P').and_then(|r| r.split_once('.')) else {
        return PinIndex::from_name(text);
    };
    let (port, pin): (u8, u8) = (port.parse().ok()?, pin.parse().ok()?);
    (port < 5 && pin < 32).then(|| PinIndex(port * 32 + pin))
}

fn pin(fields: &[&str]) -> Option<BenchEventKind> {
    if fields.len() != 4 {
        return None;
    }
    let number: u8 = fields[1].parse().ok().filter(|n| *n < PinIndex::COUNT)?;
    let direction = match fields[3] {
        "in" => PinDirection::In,
        "out" => PinDirection::Out,
        _ => return None,
    };
    Some(BenchEventKind::PinDeclared(Box::new(PinDeclaration {
        pin: PinIndex(number),
        name: fields[2].into(),
        direction,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_kind_parses() {
        let mut thermal = 0;
        let d = parse("R\nA x alpha PA0 PA1 0 80\nA c zeta PB3 PB4 1 1e+06\nN 37 PC5 in\nC ADC1_0 PD0\nC ADC1_1 PD1\nW 4 PWM2_1\nZ whatever\n", &mut thermal);
        assert_eq!(d.events.len(), 7);
        assert_eq!(d.unknown, 1);
        assert!(d.bad.is_empty());
        assert_eq!(thermal, 2);
        assert!(
            matches!(&d.events[1], BenchEventKind::ActuatorDeclared(a) if (a.steps_per_mm - 80.0).abs() < f64::EPSILON && a.dir_pin == PinIndex(1))
        );
        assert!(
            matches!(&d.events[2], BenchEventKind::ActuatorDeclared(a) if (a.steps_per_mm - 1e6).abs() < 1.0 && a.dir_inverted && a.actuator == ActuatorId(5))
        );
        assert!(
            matches!(&d.events[5], BenchEventKind::ThermalChannelDeclared(c) if c.channel == ThermalChannelIndex(1))
        );
    }

    #[test]
    fn lpc_pin_names_declare_axes() {
        let d = parse("A x alpha P1.28 P1.29 0 80\n", &mut 0);
        assert!(matches!(&d.events[0], BenchEventKind::ActuatorDeclared(a) if a.step_pin == PinIndex(60)));
    }

    #[test]
    fn bad_lines_are_reported_and_skipped() {
        let mut thermal = 0;
        let d = parse("A q alpha PA0 PA1 0 80\nN 200 PZ9 in\nN 3 PA3 sideways\nW 9 X\nA x alpha PA0 PA1 2 80\nN 5 PA5 out\n", &mut thermal);
        assert_eq!(d.bad.len(), 5);
        assert_eq!(d.events.len(), 1);
        let d = parse("N 5 PA5 out", &mut thermal);
        assert_eq!((d.events.len(), d.bad.len()), (0, 1), "text without a final line end is bad");
    }

    #[test]
    fn reset_clears_the_thermal_numbering() {
        let mut thermal = 0;
        let _ = parse("C A PD0\nC B PD1\n", &mut thermal);
        let d = parse("R\nC A PD0\n", &mut thermal);
        assert!(
            matches!(&d.events[1], BenchEventKind::ThermalChannelDeclared(c) if c.channel == ThermalChannelIndex(0))
        );
    }

    #[test]
    fn pin_names_round_trip() {
        for n in 0..176u8 {
            assert_eq!(PinIndex::from_name(&PinIndex(n).name().unwrap()), Some(PinIndex(n)));
        }
        assert_eq!(PinIndex::from_name("PC5"), Some(PinIndex(37)));
        assert_eq!(PinIndex(176).name(), None);
        assert_eq!(PinIndex::from_name("PL0"), None);
        assert_eq!(PinIndex::from_name("PA16"), None);
    }
}
