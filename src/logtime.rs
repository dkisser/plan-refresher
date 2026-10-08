//! Timestamps rendered in the config's cron timezone instead of UTC.
//!
//! The default `tracing-subscriber` timer writes RFC 3339 in UTC (trailing
//! `Z`), which reads confusingly next to a cron schedule that fires in local
//! time: a `11:00 +08:00` job logs as `03:00Z`. `LogClock` renders the same
//! instant in the configured offset so log lines line up with the schedule.

use chrono::{DateTime, FixedOffset, Utc};
use std::fmt;
use std::time::SystemTime;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::FormatTime;

/// Format an instant in `offset`, RFC 3339 with a numeric offset suffix
/// (`+08:00`) rather than `Z`. Sub-second precision is kept so slow-request
/// warnings stay comparable with the previous UTC-based logs.
fn format_at(dt: DateTime<Utc>, offset: &FixedOffset) -> String {
    dt.with_timezone(offset)
        .to_rfc3339_opts(chrono::SecondsFormat::Micros, false)
}

/// A `FormatTime` that stamps events in a fixed offset.
#[derive(Clone, Copy)]
pub struct LogClock {
    offset: FixedOffset,
}

impl LogClock {
    pub fn new(offset: FixedOffset) -> Self {
        Self { offset }
    }
}

impl FormatTime for LogClock {
    fn format_time(&self, w: &mut Writer<'_>) -> fmt::Result {
        let dt = DateTime::<Utc>::from(SystemTime::now());
        w.write_str(&format_at(dt, &self.offset))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-10-08T03:00:02.778411Z — the instant that fired the `11:00 +08:00` job.
    fn sample() -> DateTime<Utc> {
        "2026-10-08T03:00:02.778411Z"
            .parse::<DateTime<Utc>>()
            .expect("valid sample timestamp")
    }

    fn offset(hours: i32) -> FixedOffset {
        FixedOffset::east_opt(hours * 3600).expect("valid offset")
    }

    #[test]
    fn renders_in_configured_offset() {
        assert_eq!(
            format_at(sample(), &offset(8)),
            "2026-10-08T11:00:02.778411+08:00"
        );
    }

    #[test]
    fn renders_utc_as_plus_zero_not_z() {
        // A `Z` suffix here would reintroduce the ambiguity we are removing.
        assert_eq!(
            format_at(sample(), &offset(0)),
            "2026-10-08T03:00:02.778411+00:00"
        );
    }

    #[test]
    fn renders_negative_offset() {
        assert_eq!(
            format_at(sample(), &offset(-5)),
            "2026-10-07T22:00:02.778411-05:00"
        );
    }

    #[test]
    fn preserves_instant_across_offsets() {
        // The wall clock differs but both must denote the same moment, so
        // ordering log lines by timestamp stays correct.
        let a = sample().with_timezone(&offset(8));
        let b = sample().with_timezone(&offset(-5));
        assert_eq!(a.timestamp(), b.timestamp());
    }

    #[test]
    fn keeps_microsecond_precision() {
        assert!(format_at(sample(), &offset(8)).contains(".778411"));
    }
}
