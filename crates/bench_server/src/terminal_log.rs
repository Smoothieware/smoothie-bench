//! The terminal log sink of the main process: one line per event, `YYYY-MM-DD HH:mm:ss` in the host's local time
//! (the logging convention of `docs/logging.md`) then the event's rendered text, on standard error.
use bench_config::smoothie::files::utc_fields;
use bench_types::{BenchLogger, LogEvent, LogScope, ScopeGuard};
use std::io::Write;
use std::time::{Duration, SystemTime};

/// Writes rendered events to standard error.
#[derive(Debug, Default)]
pub struct TerminalLogger;

/// One terminal line for `event` at `time`, in the host's local time.
#[must_use]
pub fn line(time: SystemTime, event: &LogEvent) -> String {
    line_at_offset(time, local_offset_seconds(time), event)
}

/// One terminal line for `event` at `time` shifted by `offset_seconds` east of UTC (pure; tested directly).
#[must_use]
pub fn line_at_offset(time: SystemTime, offset_seconds: i64, event: &LogEvent) -> String {
    let shifted = if offset_seconds >= 0 {
        time + Duration::from_secs(offset_seconds.unsigned_abs())
    } else {
        time.checked_sub(Duration::from_secs(offset_seconds.unsigned_abs())).unwrap_or(time)
    };
    let (y, mo, d, h, mi, s) = utc_fields(shifted);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02} {}", event.render())
}

/// Offset of the host's local time zone from UTC at `time`, in seconds east (0 when the zone cannot be read).
#[allow(unsafe_code)]
#[must_use]
pub fn local_offset_seconds(time: SystemTime) -> i64 {
    let seconds = time.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let Ok(t) = libc::time_t::try_from(seconds) else { return 0 };
    // SAFETY: `tm` is plain data that `localtime_r` fills; both pointers are valid for the call.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: as above; `localtime_r` is the thread-safe variant and reads the zone from TZ or /etc/localtime.
    let filled = unsafe { libc::localtime_r(&raw const t, &raw mut tm) };
    if filled.is_null() {
        0
    } else {
        tm.tm_gmtoff
    }
}

impl BenchLogger for TerminalLogger {
    fn log(&self, event: LogEvent) {
        let _ = writeln!(std::io::stderr().lock(), "{}", line(SystemTime::now(), &event));
    }
    fn enter(&self, _scope: LogScope) -> ScopeGuard<'_> {
        ScopeGuard::new(self)
    }
    fn exit(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    fn event() -> LogEvent {
        LogEvent::ApiListening { address: "127.0.0.1:9000".into(), data_dir: "/d".into() }
    }

    #[test]
    fn line_has_a_european_timestamp() {
        let at = UNIX_EPOCH + Duration::from_hours(498_732);
        assert_eq!(
            line_at_offset(at, 0, &event()),
            "2026-11-23 12:00:00 API listening on http://127.0.0.1:9000 data_dir=/d"
        );
    }

    #[test]
    fn line_applies_the_local_offset_both_ways() {
        let at = UNIX_EPOCH + Duration::from_hours(498_732);
        assert!(line_at_offset(at, 3600, &event()).starts_with("2026-11-23 13:00:00 "));
        assert!(line_at_offset(at, -5 * 3600 - 1800, &event()).starts_with("2026-11-23 06:30:00 "));
        assert!(line_at_offset(at, 13 * 3600, &event()).starts_with("2026-11-24 01:00:00 "));
    }

    #[test]
    fn line_uses_the_hosts_zone() {
        let at = UNIX_EPOCH + Duration::from_hours(498_732);
        assert_eq!(line(at, &event()), line_at_offset(at, local_offset_seconds(at), &event()));
        assert!(local_offset_seconds(at).abs() <= 14 * 3600);
    }
}
