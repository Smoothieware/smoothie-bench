//! Maps firmware console lines to bench warnings (spec 13.13). Unmatched `ERROR:` lines become `board.firmware_error`.
use bench_types::warning::{
    Warning, WarningSeverity, BOARD_FIRMWARE_ERROR, BOARD_UNSUPPORTED_ADC3, BOARD_UNSUPPORTED_MODULE,
    BOARD_UNSUPPORTED_UART, BOARD_UNSUPPORTED_USB, FASTBOARD_UNSUPPORTED_COMMAND,
};

/// Warning for one firmware line, if it maps to one.
#[must_use]
pub fn warning_for_line(board: &str, line: &str) -> Option<Warning> {
    let lower = line.to_ascii_lowercase();
    let (code, severity) = if line.contains(FASTBOARD_UNSUPPORTED_COMMAND) {
        (FASTBOARD_UNSUPPORTED_COMMAND, WarningSeverity::Caution)
    } else if lower.contains("unsupported module") || lower.contains("not supported by the bench") {
            (BOARD_UNSUPPORTED_MODULE, WarningSeverity::Problem)
        } else if lower.contains("adc3") && lower.contains("unsupported") {
            (BOARD_UNSUPPORTED_ADC3, WarningSeverity::Info)
        } else if lower.contains("uart") && lower.contains("unsupported") {
            (BOARD_UNSUPPORTED_UART, WarningSeverity::Caution)
        } else if lower.contains("usb") && lower.contains("unsupported") {
            (BOARD_UNSUPPORTED_USB, WarningSeverity::Info)
        } else if line.starts_with("ERROR:") {
            (BOARD_FIRMWARE_ERROR, WarningSeverity::Caution)
        } else {
            return None;
        };
    Some(Warning {
        code: code.to_owned(),
        severity,
        subject: Some(board.to_owned()),
        message: line.trim().to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_line_maps() {
        assert_eq!(
            warning_for_line("board0", "ERROR: Configure failed").map(|w| w.code),
            Some("board.firmware_error".into())
        );
        assert!(warning_for_line("board0", "INFO: fine").is_none());
    }
}
