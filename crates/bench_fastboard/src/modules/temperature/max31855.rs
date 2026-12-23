//! `MAX31855` thermocouple sensor as the host build runs it. The host `SPI` simulation answers only for a
//! registered thermocouple and the bench registers none, so every transfer fails: each read stores infinity in
//! the 4-reading ring, the first three reads keep the initial average of 0 °C and from the fourth on the average
//! is infinity (an unreliable reading).

use crate::cfg::{self, Keys};
use crate::pins::PinSpec;

/// `SPI::get_n_channels` of the host build.
const SPI_CHANNELS: i64 = 2;

/// One `MAX31855` sensor.
#[derive(Debug, Clone)]
pub struct Max31855 {
    /// Chip-select pin (an output, idle high).
    pub cs: PinSpec,
    readings: [f32; 4],
    cnt: u32,
    average: f32,
}

impl Max31855 {
    /// `MAX31855::configure`: the first sensor sets up the shared bus in `spi`, later ones must name the same
    /// channel; then the chip-select pin. `None` (after the firmware's error line) on failure.
    pub fn configure(
        keys: &Keys,
        allocated: &dyn Fn(u8) -> bool,
        spi: &mut Option<i64>,
        log: &mut Vec<String>,
    ) -> Option<Self> {
        let channel = cfg::int(keys, "spi_channel", -1);
        match *spi {
            None if !(0..SPI_CHANNELS).contains(&channel) => {
                log.push(format!("ERROR: MAX31855 illegal SPI channel {channel}\n"));
                return None;
            }
            None => *spi = Some(channel),
            Some(c) if c != channel => {
                log.push("ERROR: MAX31855 must use the same SPI channel for all max31855 sensors\n".into());
                return None;
            }
            Some(_) => {}
        }
        let text = cfg::string(keys, "spi_select_pin", "nc");
        let Some(cs) = PinSpec::parse(&text).filter(|s| !allocated(s.index)) else {
            log.push(format!("ERROR: config_MAX31855: spi cs pin is invalid: {text}\n"));
            return None;
        };
        log.push(format!("DEBUG: configure-MAX31855: spi cs pin: {}\n", cs.host_name()));
        Some(Max31855 { cs, readings: [0.0; 4], cnt: 0, average: 0.0 })
    }

    /// `do_read` (a failed transfer) followed by `get_temperature`.
    pub fn read(&mut self) -> f32 {
        self.readings[(self.cnt & 3) as usize] = f32::INFINITY;
        self.cnt = self.cnt.wrapping_add(1);
        if self.cnt >= 4 {
            let finite: Vec<f32> = self.readings.iter().copied().filter(|t| !t.is_infinite()).collect();
            self.average = if finite.is_empty() {
                f32::INFINITY
            } else {
                finite.iter().sum::<f32>() / finite.len() as f32
            };
        }
        self.average
    }

    /// The temperature a `get_temperature` would return now, without a new read.
    pub fn last(&self) -> f32 {
        self.average
    }
}

/// `get_raw` when the transfer fails.
pub const RAW_TEXT: &str = "error reading from spi\n";
