//! Locally administered unicast MAC addresses.

pub type MacAddress = [u8; 6];

/// Parses `aa:bb:cc:dd:ee:ff`; only locally administered unicast addresses (low two bits of the first byte = 0b10) are accepted.
pub fn parse_local_mac(text: &str) -> Option<MacAddress> {
    let bytes = text.as_bytes();
    if bytes.len() != 17 {
        return None;
    }
    let hex = |c: u8| (c as char).to_digit(16);
    let mut mac = [0u8; 6];
    for (i, slot) in mac.iter_mut().enumerate() {
        let offset = i * 3;
        let (high, low) = (hex(bytes[offset])?, hex(bytes[offset + 1])?);
        if i < 5 && bytes[offset + 2] != b':' {
            return None;
        }
        *slot = ((high << 4) | low) as u8;
    }
    ((mac[0] & 3) == 2).then_some(mac)
}

pub fn format_mac(mac: &MacAddress) -> String {
    mac.iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(":")
}
