//! Pins as the firmware's host build sees them: `P<port A-K><0-15>` names with modifiers, the 176-entry index
//! space of the bench stream (`index = port * 16 + bit`), output levels, natural input levels (pull-up or
//! pull-down) and the levels the bench forces through Input controls.

use std::cell::{Cell, RefCell};

/// Pins in the bench index space (ports A to K, 16 bits each).
pub const PIN_COUNT: usize = 176;

/// A parsed pin specification (`PA6!^`, `PB1o`, `nc`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinSpec {
    /// Bench pin index.
    pub index: u8,
    /// `!`: the logical value is the inverse of the electrical level.
    pub inverted: bool,
    /// `^` (default for inputs) or `v` or `-`.
    pub pull: Pull,
    /// `o`: open drain.
    pub open_drain: bool,
}

/// Input pull resistor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pull {
    /// `^` (inputs default to pull-up).
    Up,
    /// `v`.
    Down,
    /// `-`.
    None,
}

impl PinSpec {
    /// Parses a firmware pin name; `None` for `nc`, an empty value, a bad port or bit, or an unknown modifier
    /// (the host `Pin::from_string` fails on unknown modifiers).
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let mut chars = text.chars().peekable();
        if !matches!(chars.next(), Some('P' | 'p')) {
            return None;
        }
        let port = chars.next()?.to_ascii_uppercase();
        if !('A'..='K').contains(&port) {
            return None;
        }
        if matches!(chars.peek(), Some('.' | '_')) {
            chars.next();
        }
        let mut digits = String::new();
        while let Some(c) = chars.peek().copied().filter(char::is_ascii_digit) {
            digits.push(c);
            chars.next();
        }
        let bit: u8 = digits.parse().ok().filter(|b| *b < 16)?;
        let mut spec = PinSpec {
            index: (port as u8 - b'A') * 16 + bit,
            inverted: false,
            pull: Pull::Up,
            open_drain: false,
        };
        for modifier in chars {
            match modifier {
                '!' => spec.inverted = true,
                '^' => spec.pull = Pull::Up,
                'v' => spec.pull = Pull::Down,
                '-' => spec.pull = Pull::None,
                'o' => spec.open_drain = true,
                c if c.is_whitespace() => break,
                _ => return None,
            }
        }
        Some(spec)
    }

    /// Host `Pin::to_string`: `P<port><n>` plus `!` when inverted.
    pub fn host_name(&self) -> String {
        format!("{}{}", pin_name(self.index), if self.inverted { "!" } else { "" })
    }
}

/// `P<port><bit>` of a bench index (`pin_name` of the firmware adapter).
pub fn pin_name(index: u8) -> String {
    format!("P{}{}", char::from(b'A' + index / 16), index % 16)
}

/// Direction of a declared pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinDirection {
    /// Read by the firmware.
    Input,
    /// Driven by the firmware.
    Output,
}

#[derive(Debug, Clone, Default)]
struct PinSlot {
    direction: Option<PinDirection>,
    /// Electrical level: driven level for outputs, natural level (pull) for inputs.
    level: bool,
    /// Level forced by the bench (`Some` while forced).
    forced: Option<bool>,
    awaiting_read: Cell<bool>,
}

/// The pin table of one board.
#[derive(Debug, Clone)]
pub struct PinTable {
    slots: Vec<PinSlot>,
    reads: RefCell<Vec<u8>>,
    /// Pins allocated since the last [`PinTable::take_new_declarations`].
    new: Vec<u8>,
}

impl Default for PinTable {
    fn default() -> Self {
        Self { slots: vec![PinSlot::default(); PIN_COUNT], reads: RefCell::default(), new: Vec::new() }
    }
}

impl PinTable {
    /// Allocates an input pin (natural level from its pull resistor).
    pub fn add_input(&mut self, spec: &PinSpec) {
        let slot = &mut self.slots[usize::from(spec.index)];
        if slot.direction.is_none() {
            self.new.push(spec.index);
        }
        slot.direction = Some(PinDirection::Input);
        slot.level = spec.pull == Pull::Up;
    }

    /// Allocates an output pin at electrical level `level`.
    pub fn add_output(&mut self, index: u8, level: bool) {
        let slot = &mut self.slots[usize::from(index)];
        if slot.direction.is_none() {
            self.new.push(index);
        }
        slot.direction = Some(PinDirection::Output);
        slot.level = level;
    }

    /// Pins allocated since the last call, in allocation order, with direction (for `N` declarations).
    pub fn take_new_declarations(&mut self) -> Vec<(u8, PinDirection)> {
        let mut new = std::mem::take(&mut self.new);
        new.sort_unstable();
        new.into_iter().filter_map(|i| self.slots[usize::from(i)].direction.map(|d| (i, d))).collect()
    }

    /// Every declared pin in index order.
    pub fn declared(&self) -> impl Iterator<Item = (u8, PinDirection)> + '_ {
        self.slots.iter().enumerate().filter_map(|(i, s)| s.direction.map(|d| (i as u8, d)))
    }

    /// Sets an output's electrical level; returns `true` when it changed (a Pin record is due).
    pub fn set_output(&mut self, index: u8, level: bool) -> bool {
        let slot = &mut self.slots[usize::from(index)];
        if slot.direction != Some(PinDirection::Output) || slot.level == level {
            return false;
        }
        slot.level = level;
        true
    }

    /// Forces (`Some`) or releases (`None`) an input's level as the bench asks.
    pub fn force(&mut self, index: u8, level: Option<bool>) {
        if let Some(slot) = self.slots.get_mut(usize::from(index)) {
            slot.forced = level;
            slot.awaiting_read.set(level.is_some());
        }
    }

    /// The pin's electrical level as the firmware reads it (forced level first).
    pub fn level(&self, index: u8) -> bool {
        let slot = &self.slots[usize::from(index)];
        slot.forced.unwrap_or(slot.level)
    }

    /// The pin is allocated as an input.
    pub fn is_input(&self, index: u8) -> bool {
        self.slots.get(usize::from(index)).is_some_and(|s| s.direction == Some(PinDirection::Input))
    }

    /// The pin is currently forced by the bench.
    pub fn is_forced(&self, index: u8) -> bool {
        self.slots[usize::from(index)].forced.is_some()
    }

    /// Scheduling must not consume the first firmware read of a forced input.
    pub(crate) fn awaiting_read(&self, index: u8) -> bool {
        self.slots[usize::from(index)].awaiting_read.get()
    }

    /// The logical value of `spec` (`level ^ inverted`), what `Pin::get()` returns.
    pub fn get(&self, spec: &PinSpec) -> bool {
        // Only a module read consumes the override. State bitmaps inspect
        // electrical levels without sampling the input on firmware's behalf.
        let slot = &self.slots[usize::from(spec.index)];
        if slot.direction == Some(PinDirection::Input) && slot.awaiting_read.replace(false) {
            self.reads.borrow_mut().push(spec.index);
        }
        self.level(spec.index) ^ spec.inverted
    }

    /// Drain before changing the clock or replacing any override.
    pub(crate) fn first_reads(&mut self) -> impl Iterator<Item = (u8, bool)> + '_ {
        let slots = &self.slots;
        self.reads.get_mut().drain(..).map(|pin| (pin, slots[usize::from(pin)].forced.unwrap_or(false)))
    }

    /// The 22-byte level bitmap of declared pins for State records.
    pub fn bitmap(&self) -> [u8; PIN_COUNT / 8] {
        let mut bits = [0u8; PIN_COUNT / 8];
        for (index, _) in self.declared() {
            if self.level(index) {
                bits[usize::from(index / 8)] |= 1 << (index % 8);
            }
        }
        bits
    }
}

/// Hardware PWM channel names `PWM1_1..PWM1_4`, `PWM2_1..PWM2_4` (bench channel `timer * 4 + channel`).
pub fn pwm_channel(text: &str) -> Option<u8> {
    let text = text.trim().trim_end_matches(['!', 'o']);
    let rest = text.strip_prefix("PWM").or_else(|| text.strip_prefix("pwm"))?;
    let (timer, channel) = rest.split_once('_')?;
    let timer: u8 = timer.parse().ok().filter(|t| (1..=2).contains(t))?;
    let channel: u8 = channel.parse().ok().filter(|c| (1..=4).contains(c))?;
    Some((timer - 1) * 4 + channel - 1)
}

/// Name of a PWM channel (`Pwm::to_string` of the host: `PWM1_2`).
pub fn pwm_name(channel: u8) -> String {
    format!("PWM{}_{}", channel / 4 + 1, channel % 4 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names_and_modifiers() {
        let spec = PinSpec::parse("PA6!^").expect("pin");
        assert_eq!((spec.index, spec.inverted, spec.pull), (6, true, Pull::Up));
        assert_eq!(PinSpec::parse("PK15v").expect("pin").index, 10 * 16 + 15);
        assert_eq!(PinSpec::parse("PD_2o").expect("pin").index, 3 * 16 + 2);
        assert!(PinSpec::parse("nc").is_none());
        assert!(PinSpec::parse("PL1").is_none());
        assert!(PinSpec::parse("PA16").is_none());
        assert!(PinSpec::parse("PA1x").is_none());
        assert_eq!(pin_name(17), "PB1");
        assert_eq!(PinSpec::parse("PB1!").expect("pin").host_name(), "PB1!");
    }

    #[test]
    fn levels_forcing_and_bitmap() {
        let mut table = PinTable::default();
        let input = PinSpec::parse("PA3!").expect("pin");
        table.add_input(&input);
        table.add_output(17, false);
        assert!(table.level(3), "pull-up input idles high");
        assert!(!table.get(&input), "inverted read");
        table.force(3, Some(false));
        assert!(table.get(&input));
        assert!(table.set_output(17, true));
        assert!(!table.set_output(17, true), "no change");
        assert!(!table.set_output(3, true), "inputs are not driven");
        let bits = table.bitmap();
        assert_eq!(bits[2] & 0b10, 0b10);
        assert_eq!(bits[0] & 0b1000, 0, "forced low");
        assert_eq!(table.take_new_declarations(), vec![(3, PinDirection::Input), (17, PinDirection::Output)]);
        assert!(table.take_new_declarations().is_empty());
    }

    #[test]
    fn pwm_names() {
        assert_eq!(pwm_channel("PWM1_1"), Some(0));
        assert_eq!(pwm_channel("PWM2_4"), Some(7));
        assert_eq!(pwm_channel("PWM3_1"), None);
        assert_eq!(pwm_name(5), "PWM2_2");
    }
}
