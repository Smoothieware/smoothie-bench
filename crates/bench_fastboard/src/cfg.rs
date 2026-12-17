//! `config.ini` lookups with the firmware's `ConfigReader` semantics: missing keys give the call site's default,
//! `get_bool` is true only for `true`, `t` or `1`, numbers parse like `strtof` / `strtol` (leading number, else 0).
use bench_config::smoothie::reader::{firmware_bool, ConfigDocument};
use std::collections::BTreeMap;

/// Key map of one section or sub-section.
pub type Keys = BTreeMap<String, String>;

/// The parsed board configuration.
pub struct Cfg {
    doc: ConfigDocument,
}

impl Cfg {
    /// Parses `config.ini` bytes.
    pub fn parse(bytes: &[u8]) -> Self {
        Self { doc: ConfigDocument::parse(bytes) }
    }

    /// The underlying document (for the motion module).
    pub fn document(&self) -> &ConfigDocument {
        &self.doc
    }

    /// Keys of a plain section (empty when absent).
    pub fn section(&self, name: &str) -> Keys {
        self.doc
            .section(name)
            .map(|map| map.into_iter().map(|(k, v)| (k, v.value)).collect())
            .unwrap_or_default()
    }

    /// The section exists.
    pub fn has_section(&self, name: &str) -> bool {
        self.doc.has_section(name)
    }

    /// Sub-sections (`[switch]` `fan.enable = true`, or `[switch.fan]`) in name order.
    pub fn sub_sections(&self, name: &str) -> Vec<(String, Keys)> {
        self.doc
            .sub_sections(name)
            .into_iter()
            .map(|(instance, map)| (instance, map.into_iter().map(|(k, v)| (k, v.value)).collect()))
            .collect()
    }

    /// One value of a plain section.
    pub fn value(&self, section: &str, key: &str) -> Option<String> {
        self.doc.value(section, key).map(|v| v.value)
    }
}

/// `get_string`.
pub fn string(keys: &Keys, key: &str, default: &str) -> String {
    keys.get(key).cloned().unwrap_or_else(|| default.to_owned())
}

/// `get_bool`.
pub fn boolean(keys: &Keys, key: &str, default: bool) -> bool {
    keys.get(key).map_or(default, |v| firmware_bool(v))
}

/// `get_float` (`strtof`: the leading number, 0 when none).
pub fn float(keys: &Keys, key: &str, default: f32) -> f32 {
    keys.get(key).map_or(default, |v| strtof(v))
}

/// `get_int` (`strtol(.., 0)`).
pub fn int(keys: &Keys, key: &str, default: i64) -> i64 {
    keys.get(key).map_or(default, |v| strtol(v))
}

/// C `strtof` on the leading part of `text`.
pub fn strtof(text: &str) -> f32 {
    let text = text.trim_start();
    let bytes = text.as_bytes();
    let mut end = 0;
    let mut seen_digit = false;
    let mut seen_dot = false;
    let mut seen_exp = false;
    while end < bytes.len() {
        let c = bytes[end];
        let ok = match c {
            b'0'..=b'9' => {
                seen_digit = true;
                true
            }
            b'+' | b'-' => end == 0 || matches!(bytes[end - 1], b'e' | b'E'),
            b'.' if !seen_dot && !seen_exp => {
                seen_dot = true;
                true
            }
            b'e' | b'E' if seen_digit && !seen_exp => {
                seen_exp = true;
                true
            }
            _ => false,
        };
        if !ok {
            break;
        }
        end += 1;
    }
    while end > 0 && !text[..end].ends_with(|c: char| c.is_ascii_digit() || c == '.') {
        end -= 1;
    }
    text[..end].parse::<f32>().unwrap_or(0.0)
}

/// C `strtol(text, 0)` (decimal, `0x` hex, leading-0 octal).
pub fn strtol(text: &str) -> i64 {
    let text = text.trim_start();
    let (negative, rest) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let (radix, digits) = if let Some(hex) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
        (16, hex)
    } else if rest.len() > 1 && rest.starts_with('0') {
        (8, &rest[1..])
    } else {
        (10, rest)
    };
    let end = digits.find(|c: char| !c.is_digit(radix)).unwrap_or(digits.len());
    let value = i64::from_str_radix(&digits[..end], radix).unwrap_or(0);
    if negative {
        -value
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c_number_parsing() {
        assert!((strtof("12.5mm") - 12.5).abs() < 1e-6);
        assert!((strtof(" -3e2 ") + 300.0).abs() < 1e-3);
        assert_eq!(strtof("abc").to_bits(), 0.0f32.to_bits());
        assert!((strtof("1.") - 1.0).abs() < 1e-6);
        assert!((strtof("2e") - 2.0).abs() < 1e-6);
        assert_eq!(strtol("0x10"), 16);
        assert_eq!(strtol("010"), 8);
        assert_eq!(strtol("-42abc"), -42);
        assert_eq!(strtol("0"), 0);
    }

    #[test]
    fn sections_and_sub_sections() {
        let cfg =
            Cfg::parse(b"[switch]\nfan.enable = true\nfan.output_pin = PE1\n[general]\ngrbl_mode = t\n");
        let subs = cfg.sub_sections("switch");
        assert_eq!(subs.len(), 1);
        assert!(boolean(&subs[0].1, "enable", false));
        assert!(boolean(&cfg.section("general"), "grbl_mode", false));
        assert!(!boolean(&cfg.section("missing"), "x", false));
    }
}
