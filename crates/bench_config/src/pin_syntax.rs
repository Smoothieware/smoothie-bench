//! SmoothieV2 pin-name grammar (spec 08 8.3.1), copied from the firmware's parsers rather than from
//! `bench_types::PinId`, which also accepts V1 names:
//!
//! - GPIO (`Pin::parse_pin`, `Pin.cpp`): `P`, a port letter `A` to `K` (case-insensitive), an optional `.` or `_`,
//!   a pin number 0 to 15, then modifiers in any order: `!` inverting, `o` open drain, `^` pull-up, `v` pull-down,
//!   `-` no pull.
//! - Hardware PWM (`Pwm.cpp`): exactly `PWM<timer>_<channel>`, timer 1 or 2, channel 1 to 4, no modifiers.
//! - Analog (`Adc.cpp`): exactly `ADC1_<channel>`, one digit; only ADC1 is accepted by the firmware.
//! - `nc`: not connected.
//!
//! The firmware tolerates trailing garbage after the number (`strtol`); the bench is strict and rejects it.

/// Electrical pull configured by a GPIO modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pull {
    /// `^`.
    Up,
    /// `v`.
    Down,
    /// `-`.
    Floating,
}

/// What a pin name designates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PinSignal {
    /// A GPIO line.
    Gpio {
        /// Port letter, upper case `A` to `K`.
        port: char,
        /// Line number 0 to 15.
        number: u8,
    },
    /// A hardware PWM channel.
    Pwm {
        /// Timer 1 or 2.
        timer: u8,
        /// Channel 1 to 4.
        channel: u8,
    },
    /// An ADC1 channel (thermistors).
    Adc {
        /// Channel 0 to 9.
        channel: u8,
    },
    /// `nc`: configured but not connected.
    NotConnected,
}

/// A parsed SmoothieV2 pin name with its modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SmoothiePin {
    /// The designated line, channel or `nc`.
    pub signal: PinSignal,
    /// `!` present.
    pub inverted: bool,
    /// `o` present.
    pub open_drain: bool,
    /// Last pull modifier, if any (the firmware's input default is pull-up).
    pub pull: Option<Pull>,
}

impl SmoothiePin {
    /// Parses `text`; the error says why the name is not SmoothieV2 syntax.
    ///
    /// # Errors
    /// Returns a message for V1 names (`2.4`), unknown ports, out-of-range numbers and stray characters.
    pub fn parse(text: &str) -> Result<Self, String> {
        let plain = Self { signal: PinSignal::NotConnected, inverted: false, open_drain: false, pull: None };
        if text.eq_ignore_ascii_case("nc") {
            return Ok(plain);
        }
        let upper = text.to_ascii_uppercase();
        if let Some(rest) = upper.strip_prefix("PWM") {
            let (timer, channel) =
                two_digits(rest).ok_or_else(|| format!("`{text}` is not PWM<timer>_<channel>"))?;
            if !(1..=2).contains(&timer) || !(1..=4).contains(&channel) {
                return Err(format!("`{text}`: PWM timer must be 1 or 2 and channel 1 to 4"));
            }
            return Ok(Self { signal: PinSignal::Pwm { timer, channel }, ..plain });
        }
        if let Some(rest) = upper.strip_prefix("ADC") {
            let (unit, channel) =
                two_digits(rest).ok_or_else(|| format!("`{text}` is not ADC1_<channel>"))?;
            if unit != 1 {
                return Err(format!("`{text}`: only ADC1 channels are supported"));
            }
            return Ok(Self { signal: PinSignal::Adc { channel }, ..plain });
        }
        parse_gpio(text)
            .map(|(port, number, modifiers)| Self { signal: PinSignal::Gpio { port, number }, ..modifiers })
    }

    /// Like [`Self::parse`], but also accepts the `P<port>.<pin>` names of the LPC1768 boards (Makera
    /// controllers), numbered `port * 32 + pin` like the records of their firmware.
    ///
    /// # Errors
    /// Returns a message for anything neither form accepts.
    pub fn parse_any(text: &str) -> Result<Self, String> {
        let Some((port, rest)) = text.strip_prefix('P').and_then(|r| r.split_once('.')) else {
            return Self::parse(text);
        };
        let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        match (port.parse::<u8>(), rest[..digits].parse::<u8>()) {
            (Ok(port), Ok(pin)) if port < 5 && pin < 32 => {
                let index = port * 32 + pin;
                Self::parse(&format!("P{}{}{}", char::from(b'A' + index / 16), index % 16, &rest[digits..]))
            }
            _ => Self::parse(text),
        }
    }

    /// Comparison identity: upper-case name without modifiers and without the `.`/`_` separator (`PA_6` is `PA6`).
    #[must_use]
    pub fn identity(&self) -> String {
        match self.signal {
            PinSignal::Gpio { port, number } => format!("P{port}{number}"),
            PinSignal::Pwm { timer, channel } => format!("PWM{timer}_{channel}"),
            PinSignal::Adc { channel } => format!("ADC1_{channel}"),
            PinSignal::NotConnected => "nc".to_owned(),
        }
    }
}

/// `<digit>_<digit>` exactly (the firmware requires six characters in total).
fn two_digits(rest: &str) -> Option<(u8, u8)> {
    let bytes = rest.as_bytes();
    (bytes.len() == 3 && bytes[0].is_ascii_digit() && bytes[1] == b'_' && bytes[2].is_ascii_digit())
        .then(|| (bytes[0] - b'0', bytes[2] - b'0'))
}

fn parse_gpio(text: &str) -> Result<(char, u8, SmoothiePin), String> {
    let mut chars = text.chars();
    if !matches!(chars.next(), Some('P' | 'p')) {
        return Err(format!("`{text}` is not a SmoothieV2 pin (expected PA0..PK15, PWMt_c, ADC1_n or nc; V1 names like 2.4 are not valid)"));
    }
    let port = chars.next().map(|c| c.to_ascii_uppercase()).filter(|c| ('A'..='K').contains(c));
    let Some(port) = port else {
        return Err(format!("`{text}`: port letter must be A to K"));
    };
    let rest = chars.as_str();
    let rest = rest.strip_prefix(['.', '_']).unwrap_or(rest);
    let digits_end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    let number: u8 = rest[..digits_end]
        .parse()
        .ok()
        .filter(|n| *n < 16)
        .ok_or_else(|| format!("`{text}`: pin number must be 0 to 15"))?;
    let mut pin =
        SmoothiePin { signal: PinSignal::NotConnected, inverted: false, open_drain: false, pull: None };
    for modifier in rest[digits_end..].chars() {
        match modifier {
            '!' => pin.inverted = true,
            'o' => pin.open_drain = true,
            '^' => pin.pull = Some(Pull::Up),
            'v' => pin.pull = Some(Pull::Down),
            '-' => pin.pull = Some(Pull::Floating),
            other => return Err(format!("`{text}`: unknown pin modifier `{other}` (allowed: ! o ^ v -)")),
        }
    }
    Ok((port, number, pin))
}
