//! Constants this crate relies on that `bench_wire` does not export; a test reads them back from the copied
//! firmware source so a change in the copy fails the build (plan 02 step 2.1).

/// Receive buffer size in the firmware control poll.
pub const FIRMWARE_CONTROL_PACKET_MAX: usize = 4096;
/// Maximum received packets per firmware control poll.
pub const FIRMWARE_CONTROL_PACKETS_PER_POLL: usize = 16;
/// `flush_bytes = 32 * 1024` (`v2_bench_stream.cpp:50`).
pub const FIRMWARE_FLUSH_BYTES: usize = 32 * 1024;
/// `ring_size = 1u << 16` (`v2_bench_stream.cpp:49`).
pub const RING_ENTRIES: usize = 1 << 16;
/// `pin_count = 176` (`v2_bench_stream.cpp:48`).
pub const PIN_COUNT: u8 = 176;
/// `Axis axes[6]` (`v2_bench_stream.cpp:84`).
pub const ACTUATOR_SLOTS: usize = 6;
/// Snapshot period `snapshot_ms = 2000` (`v2_bench_stream.cpp:52`).
pub const SNAPSHOT_MS: u32 = 2000;

#[cfg(test)]
mod tests {
    use super::*;

    fn source(name: &str) -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../firmware/host").join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn after<'a>(text: &'a str, prefix: &str) -> &'a str {
        let at =
            text.find(prefix).unwrap_or_else(|| panic!("{prefix:?} not found in the copied firmware source"));
        &text[at + prefix.len()..]
    }

    #[test]
    fn constants_match_the_copied_firmware_literals() {
        let s = source("v2_bench_stream.cpp");
        assert!(after(&s, "constexpr int pin_count = ").starts_with("176;"));
        assert!(after(&s, "constexpr std::size_t ring_size = ").starts_with("1u << 16;"));
        assert!(after(&s, "constexpr std::size_t flush_bytes = ").starts_with("32 * 1024;"));
        assert!(after(&s, "constexpr int snapshot_ms = ").starts_with("2000;"));
        assert!(after(&s, "Axis axes[").starts_with("6];"));
        assert_eq!(PIN_COUNT, bench_types::PinIndex::COUNT);
        assert_eq!(RING_ENTRIES, 65_536);
        assert_eq!(FIRMWARE_FLUSH_BYTES, 32_768);
        assert_eq!(FIRMWARE_CONTROL_PACKET_MAX, 4096);
        assert_eq!(FIRMWARE_CONTROL_PACKETS_PER_POLL, 16);
        assert_eq!(ACTUATOR_SLOTS, 6);
        assert_eq!(SNAPSHOT_MS, 2000);
    }

    #[test]
    fn return_writer_limits_equal_the_firmware_read_limits() {
        let inputs = source("v2_bench_inputs.inc");
        assert!(
            after(&inputs, "std::uint8_t buffer[").starts_with(&format!("{FIRMWARE_CONTROL_PACKET_MAX}];"))
        );
        assert!(
            after(&inputs, "if (received == ").starts_with(&format!("{FIRMWARE_CONTROL_PACKETS_PER_POLL})"))
        );
    }
}
